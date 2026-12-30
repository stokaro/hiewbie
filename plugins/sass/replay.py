#!/usr/bin/env python3
"""Optional offline reproduction of the direct sm_90 SASS decoder checks.

Run capture and compare in a scratch directory. Only capture uses CUDA.
No vendor output is a plugin input.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import subprocess
from tempfile import TemporaryDirectory
import unittest

HERE = Path(__file__).resolve().parent
SAMPLE = HERE.parents[1] / "tests" / "fixtures" / "gpu" / "sass-sm90.cubin"
FIXTURE = HERE / "sass.hxe"
# Input identity, raw reference identity, slots, recognized, direct branches.
CASES = {
    "sm90": ("70cf0c44f96b69634e9e8319315e2322092110777123c59160a1e4d07c45a9fd",
             "f15a3d666453da382a603e08a19c756684ba323ec39f907336a9b53957da7ed7",
             72, 72, 6),
    "checks": ("e96abecc0f0edd5850b4a65390b83e6206712cebe1572db5c440d35708deb7bd",
               "6d087a3d0cca9c52ce74b7dfd154e5cc5bc8770651d0a6e7e1f6f25454b18fab",
               728, 728, 33),
    "sample": ("be401342afcf5628b0b65ff112698190cbec3e3f1164b33d8183ecf54ea47405",
               "700c9ad46817e47721d9c2ad3e98114eb720c76e4aa94d393bc18a7be14ca894",
               56, 56, 3),
    "arrays": ("cb493614d61ee0cc67497de06a2b4e871d97307f2ff5e829d7705e37218178ee",
               "3ee8358e3e873b903a7698664b910ae34184861bb576267a9c55b40ca93ebad2",
               56, 56, 2),
    "lanes": ("c1d3c2518f28da7fe112f19b8962e11245b678364672a4b07bbb87d9722c653e",
              "5544784d5f3b72b8c25dafc5114127188a9f49bcc12dae8e9892614b8418956d",
              160, 160, 9),
    "operands": ("ed6c8b9c6d17b7a6a6361f9c71c7b80e00a0ca35367e4629d2686dce6f8716f7",
                 "2dd0acb248531696d8a1b4c73437fce9dd1b6ba6e51a45c27aa3b373c1e7a5b0",
                 1545, 1545, 0),
}


def additional_kernels():
    lines = [".version 8.0", ".target sm_90", ".address_size 64"]
    for k, n in enumerate((1, 2, 4, 8, 20, 72, 131)):
        lines += [f".visible .entry sum{k}(.param .u64 p, .param .u32 count)", "{",
                  ".reg .b64 addr;", ".reg .b32 n, r, v;", ".reg .pred valid;",
                  "ld.param.u64 addr, [p];", "ld.param.u32 n, [count];",
                  "mov.u32 r, %tid.x;", "setp.ge.s32 valid, n, 3;", "@!valid bra done;",
                  '.pragma "nounroll";', "again:"]
        for i in range(n):
            lines += [f"ld.volatile.global.u32 v, [addr+{4*i}];", "add.u32 r, r, v;"]
        lines += ["sub.u32 n, n, 1;", "setp.gt.s32 valid, n, 0;", "@valid bra again;",
                  "done:", f"st.global.u32 [addr+{4*n+8}], r;", "ret;", "}"]
    return "\n".join(lines) + "\n"


def operand_variants():
    """Vary the fields observed in lanes.cubin independently of the compiler."""
    forms = []
    schedule = 0xfe200
    for guard in range(16):
        for pred in (0, 1, 6, 7):
            registers = 0x07020000 | (guard << 12)
            for control in (schedule, schedule | (1 << 26)):
                for op, b, c in (
                    (0x210, 4, 0x07ffe0ff),
                    (0xc10, 6, 0x0ff1e0ff | (pred << 17)),
                    (0xc10, 11, 0x087fe4ff | (pred << 23)),
                    (0x812, 16, 0x0780c0ff | (pred << 17)),
                    (0x824, 1, 0x078e0206),
                    (0x824, 1 << (pred + 1), 0x078e00ff),
                    (0x827, 1 << (pred + 1), 0x078e00ff),
                    (0x819, pred + 1, 0x6ff),
                ):
                    forms.append((registers | op, b, c, control))
    for n in (0, 1, 2, 3, 7, 8, 15, 16, 30, 31, 32, 63, 254, 255):
        for pred in range(8):
            for a, b, c in (
                (0x0000720c, n, 0x03f06070 | (pred << 17)),
                (0x0100780c, n, 0x03f04270 | (pred << 17)),
                (0x0400780c, n, 0x03f06270 | (pred << 17)),
                (0x03017810, n, 0x07f1e0ff | (pred << 17)),
                (0xff017224, 255, 0x000e0600 | (pred << 23) | n),
                (0xff017224, 255, 0x078e0000 | n),
                (0x00017202, n, 0xf00),
                (0x04027221, n | ((pred >> 2) << 31), (pred & 3) << 8),
                (0x04027c20, n & 63, 0x08400000),
            ):
                forms.append((a, b, c, schedule))
    return b"".join(struct.pack("<4I", *form) for form in dict.fromkeys(forms))


def checked(path, digest):
    limit = 512 * 1024
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    if len(data) > limit or sha256(data).hexdigest() != digest:
        raise ValueError(f"{path} differs from the measured input")
    return data


def sections(name, image):
    if name == "operands":
        yield 0, len(image)
        return
    # Only called after validating a complete generated ELF64 object.
    table = struct.unpack_from("<Q", image, 40)[0]
    count = struct.unpack_from("<H", image, 60)[0]
    for index in range(count):
        fields = struct.unpack_from("<IIQQQQ", image, table + index * 64)
        if fields[1] == 1 and fields[2] & 4:
            yield fields[4], fields[5]


def source_file(name, directory=Path(".")):
    if name == "operands":
        return directory / "operands.raw"
    if name == "checks":
        return directory / "checks.cubin"
    return SAMPLE if name == "sm90" else SAMPLE.with_name(f"{name}.cubin")


def capture():
    with TemporaryDirectory() as work:
        root = Path(work)
        (root / "checks.ptx").write_text(additional_kernels(), encoding="ascii")
        subprocess.run(["ptxas", "-arch=sm_90", "-c", "checks.ptx", "-o", "checks.cubin"],
                       cwd=root, check=True, timeout=30)
        (root / "operands.raw").write_bytes(operand_variants())
        for name, (digest, listing, *_) in CASES.items():
            source = source_file(name, root)
            image = checked(source, digest)
            raw = bytearray()
            for offset, size in sections(name, image):
                (root / "code.raw").write_bytes(image[offset:offset + size])
                raw += subprocess.check_output(
                    ["nvdisasm", "-b", "SM90", "-base", hex(offset), "-ndf", "-hex", "code.raw"],
                    cwd=root, timeout=30)
            if sha256(raw).hexdigest() != listing:
                raise ValueError(f"{name} reference differs from the recorded tool output")
            with Path(name + ".raw.txt").open("xb") as file:
                file.write(raw)
        for name in ("checks", "operands"):
            with source_file(name).open("xb") as file:
                file.write(checked(source_file(name, root), CASES[name][0]))


def compare(editor):
    check = unittest.TestCase()
    for name, (digest, listing, slots, recognized, branches) in CASES.items():
        path = source_file(name)
        image = checked(path, digest)
        dump = checked(Path(name + ".raw.txt"), listing).decode("ascii")
        expected = {}
        for address, text, low, high in re.findall(
            r"/\*([0-9a-f]+)\*/\s*([^;\n]+);\s*/\* 0x([0-9a-f]{16}) \*/\s*/\* 0x([0-9a-f]{16}) \*/",
            dump,
        ):
            offset = int(address, 16)
            check.assertNotIn(offset, expected)
            check.assertEqual(struct.pack("<QQ", int(low, 16), int(high, 16)), image[offset:offset+16])
            expected[offset] = " ".join(text.split()).replace(", ", ",")
        check.assertEqual(len(expected), slots)
        decoded = followed = 0
        for offset, size in sections(name, image):
            for start in range(offset, offset + size, 512):
                count = min(32, (offset + size - start) // 16)
                reply = subprocess.check_output(
                    [editor, "--json", "--run-extension", FIXTURE, "--contribution", "decoder",
                     "--offset", f"{start:X}", "--count", str(count), path], timeout=30)
                rows = json.loads(reply)["instructions"]
                check.assertEqual(len(rows), count)
                for index, row in enumerate(rows):
                    pc = start + 16 * index
                    instruction = expected.pop(pc)
                    check.assertEqual((int(row["offset"]), int(row["address"]), row["length"]),
                                      (pc, pc, 16))
                    check.assertEqual(bytes.fromhex(row["bytes"]), image[pc:pc+16])
                    check.assertEqual(row["status"], "ok")
                    check.assertEqual(row["text"], instruction, f"{pc:X}")
                    decoded += 1
                    if "BRA " in instruction:
                        target = int(instruction.split()[-1], 16)
                        check.assertIn(target, range(offset, offset + size, 16))
                        kind = "branch" if instruction.startswith("@") else "jump"
                        check.assertEqual(row["targets"], [{"kind": kind, "address": str(target)}])
                        followed += 1
                    else:
                        check.assertEqual(row["targets"], [])
        check.assertFalse(expected)
        check.assertEqual((decoded, followed), (recognized, branches))
        suffix = f" including all {followed} branches" if followed else ""
        print(f"{name} matched {decoded}/{slots} slots{suffix}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--capture", action="store_true")
    mode.add_argument("--compare", type=Path, metavar="HIEWBIE")
    args = parser.parse_args()
    if args.capture:
        capture()
    else:
        compare(args.compare.resolve())
