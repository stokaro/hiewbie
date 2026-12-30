#!/usr/bin/env python3
"""Replay #1660 on our three fixtures. This is not a disassembler or an importer."""

from dataclasses import dataclass
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import sys
import unittest

GPU = Path(__file__).resolve().parents[1] / "tests" / "fixtures" / "gpu"
SM90 = (GPU / "sass-sm90.cubin").read_bytes()
IMAGE = "70cf0c44f96b69634e9e8319315e2322092110777123c59160a1e4d07c45a9fd"
LISTING = "2e3a87dd0f153cb7b890f21f245f789b60bb2d1dd14ac9f4ee87decdd13faeb7"
SLOT = 16


@dataclass(frozen=True)
class Section:
    name: str
    index: int
    symbol: int
    offset: int
    size: int
    digest: str

    def position(self, pc):
        if pc < 0 or pc % SLOT or pc + SLOT > self.size:
            raise ValueError("outside the selected code section")
        return self.offset + pc


TILE = Section("tile", 13, 16, 0x880, 0x180,
               "a663efb09926153a37185984629b5317f5ec8f7586014122c8f840675a732bef")
PATHS = Section("paths", 14, 17, 0xA00, 0x300,
                "6389c0e68f5778a476aee69fa424041f25c7dd09c84284aeccfa93bb9efbf4d8")

# A few observations on our source, each keyed by its section and slot.
# No other byte sequence is assigned an instruction.
OBSERVED = {
    (TILE, 6): ("3c720404080000000c18000000f64f00", "", "HMMA.16816.F32"),
    (PATHS, 10): ("86890004090400000419100c00e22300", "@!P0", "STG.E"),
    (PATHS, 15): ("817906040400000000591f0c00a82e00", "", "LDG.E.STRONG.SYS"),
    (PATHS, 23): ("4719dc00fcffffffffff830300ea0f00", "@P1", "BRA"),
    (PATHS, 24): ("0c780000010000007042f20300da0f00", "", "ISETP.GT.AND"),
}


def bind(image, section, listing_digest=LISTING):
    """Check a captured association before using any slot. Only one image qualifies."""
    if sha256(image).hexdigest() != IMAGE or listing_digest != LISTING:
        raise ValueError("wrong or stale capture")
    shoff = struct.unpack_from("<Q", image, 40)[0]
    header = struct.unpack_from("<IIQQQQIIQQ", image, shoff + 64 * section.index)
    strings = struct.unpack_from("<Q", image, shoff + 64 + 24)[0]
    name = image[strings + header[0]:].split(b"\0", 1)[0]
    symbol = struct.unpack_from("<IBBHQQ", image, 0x348 + 24 * section.symbol)
    code = image[section.offset:section.offset + section.size]
    if (name != b".text." + section.name.encode("ascii")
            or header[1:8] != (1, 6, 0, section.offset, section.size, 3, section.symbol)
            or symbol[1:] != (0x12, 0x10, section.index, 0, section.size)
            or len(code) != section.size or sha256(code).hexdigest() != section.digest):
        raise ValueError("wrong code section")
    return code


class Evidence(unittest.TestCase):
    def test_positions(self):
        for (section, slot), (raw, _, _) in OBSERVED.items():
            code = bind(SM90, section)
            self.assertEqual(code[slot * SLOT:(slot + 1) * SLOT].hex(), raw)
        self.assertEqual(TILE.position(6 * SLOT), 0x8E0)
        self.assertEqual(PATHS.position(10 * SLOT), 0xAA0)
        # Both JSON starts are zero. The branch operand is local to paths.
        self.assertEqual(PATHS.position(23 * SLOT), 0xB70)
        self.assertEqual(PATHS.position(24 * SLOT), 0xB80)
        self.assertEqual(PATHS.position(0xF0), 0xAF0)
        for pc in (-16, 1, 0x2FF, 0x300):
            self.assertRaises(ValueError, PATHS.position, pc)

    def test_profile_collision(self):
        other = (GPU / "sass-sm90a.cubin").read_bytes()
        sm80 = (GPU / "sass-sm80.cubin").read_bytes()
        self.assertEqual(SM90[:9], b"\x7fELF\x02\x01\x01\x41\x08")
        self.assertEqual(struct.unpack_from("<HH", SM90, 16), (1, 190))
        self.assertEqual(struct.unpack_from("<I", SM90, 48)[0], 0x06005A04)
        self.assertEqual(struct.unpack_from("<I", sm80, 48)[0], 0x06005004)
        self.assertEqual(SM90[:64], other[:64])
        self.assertEqual(SM90[0x704:0x708], b"\x02\x09\x00\x00")
        self.assertEqual(other[0x704:0x708], b"\x02\x09\x01\x00")
        for section in (TILE, PATHS):
            code = bind(SM90, section)
            self.assertEqual(code, other[section.offset:section.offset + section.size])
            for mismatch in (other, sm80):
                self.assertRaises(ValueError, bind, mismatch, section)

    def test_reject_stale_unknown_and_short(self):
        unknown = bytearray(SM90)
        unknown[0xAB0:0xAC0] = b"\xff" * SLOT
        truncated = bytearray(SM90)
        struct.pack_into("<Q", truncated, 4408 + 14 * 64 + 32, 0x2FF)
        for damaged in (unknown, truncated, SM90[:0xCFF]):
            self.assertRaises(ValueError, bind, damaged, PATHS)
        self.assertRaises(ValueError, bind, SM90, PATHS, "stale")
        wrong = Section("paths", 13, 16, TILE.offset, TILE.size, TILE.digest)
        self.assertRaises(ValueError, bind, SM90, wrong)


def read_capture(path):
    with Path(path).open("rb") as stream:
        data = stream.read(131073)
    if len(data) > 131072:
        raise ValueError("unexpected capture size")
    return data


def compare_reference(json_file, hex_file):
    """Optional offline replay using locally supplied nvdisasm output from the same run."""
    raw = read_capture(json_file)
    capture = sha256(raw).hexdigest()
    sections = {s.name: bind(SM90, s, capture) for s in (TILE, PATHS)}
    metadata, functions = json.loads(raw)
    check = unittest.TestCase()
    check.assertEqual(metadata["SchemaVersion"], {"major": 13, "minor": 1, "revision": 0})
    check.assertEqual(metadata["SM"]["version"], {"major": 9, "minor": 0})
    check.assertEqual([f["function-name"] for f in functions], ["tile", "paths"])
    dump = read_capture(hex_file).decode('utf-8')
    for section, function in zip((TILE, PATHS), functions):
        check.assertEqual((function["start"], function["length"]), (0, section.size))
        rows = function["sass-instructions"]
        check.assertEqual(len(rows) * SLOT, section.size)
        body = dump.split(f".text.{section.name}:\n", 1)[1].split("\n.text.", 1)[0]
        words = re.findall(
            r"/\*([0-9a-f]+)\*/[^\n]*?/\* 0x([0-9a-f]{16}) \*/\s+/\* 0x([0-9a-f]{16}) \*/",
            body,
        )
        check.assertEqual(len(words), len(rows))
        for slot, (pc, low, high) in enumerate(words):
            check.assertEqual(int(pc, 16), slot * SLOT)
            position = section.position(int(pc, 16))
            check.assertEqual(struct.pack("<QQ", int(low, 16), int(high, 16)),
                              SM90[position:position + SLOT])
            if (section, slot) in OBSERVED:
                _, predicate, opcode = OBSERVED[section, slot]
                check.assertEqual(rows[slot].get("predicate", ""), predicate)
                check.assertEqual(rows[slot]["opcode"], opcode)
        if section == PATHS:
            branch = rows[23]
            check.assertEqual(branch["other-attributes"]["control-flow"], "True")
            check.assertEqual(section.position(int(branch["operands"], 16)), 0xAF0)
    print(f"Matched {sum(map(len, sections.values())) // SLOT} slots in both sections.")


if __name__ == "__main__":
    if sys.argv[1:2] == ["--reference"] and len(sys.argv) == 4:
        compare_reference(*sys.argv[2:])
    else:
        unittest.main()
