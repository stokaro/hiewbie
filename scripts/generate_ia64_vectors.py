#!/usr/bin/env python3
"""Generate known-answer vectors for the IA-64 plugin.

    scripts/generate_ia64_vectors.py --objdump ia64-linux-gnu-objdump \
        --output tests/fixtures/ia64-decode.tsv

The script writes generated instructions of each unit into bundles, lets GNU
objdump decode them and keeps a few for each mnemonic. It packs these into
bundles of every template, and GNU objdump decodes the result again, because
the targets of branches depend on the place. No text comes from a hiewbie
decoder. The instructions use a fixed seed, so a run with the same objdump
gives the same file.
"""

import argparse
import pathlib
import random
import re
import subprocess
import tempfile

BASE = 0x10000
SEED = 914
# objdump writes the slots of a bundle at these offsets.
SHOWN = (0, 6, 12)
# A row of hiewbie starts at the byte with the first bit of its slot.
ROWS = ((0, 5), (5, 10), (10, 16))

# The units of the templates; the lowest bit is a stop at the end.
TEMPLATES = {
    0x00: "MII", 0x02: "MII", 0x04: "MLX", 0x08: "MMI", 0x0A: "MMI", 0x0C: "MFI", 0x0E: "MMF",
    0x10: "MIB", 0x12: "MBB", 0x16: "BBB", 0x18: "MMB", 0x1C: "MFB",
}
RESERVED = (0x06, 0x07, 0x14, 0x15, 0x1A, 0x1B, 0x1E, 0x1F)
# Where the first pass tests an instruction of a unit: template and slot.
PLACES = {"M": (0x00, 0), "I": (0x00, 1), "F": (0x0C, 1), "B": (0x10, 2), "X": (0x04, 2)}
NOP = {"M": 1 << 27, "I": 1 << 27, "F": 1 << 27, "B": 2 << 37, "X": 1 << 27, "L": 0}

WITHOUT_PREDICATE = set(
    "loadrs flushrs cover clrrrb clrrrb.pr rfi bsw.0 bsw.1 epc vmsw.0 vmsw.1".split()
)


def bundle(template, slots):
    value = template | slots[0] << 5 | slots[1] << 46 | slots[2] << 87
    return value.to_bytes(16, "little")


def words(source):
    """Instructions over all opcodes and opcode extensions. Zero and all ones
    are frequent in the other fields, because short forms depend on them."""

    def field(bits):
        kind = source.random()
        return 0 if kind < 0.35 else (1 << bits) - 1 if kind < 0.4 else source.getrandbits(bits)

    for number in range(1 << 18):
        low = field(6) | field(6) << 6 | source.getrandbits(1) << 12 | field(7) << 13 | field(7) << 20
        yield (number & 15) << 37 | (number >> 4 & 0x3FF) << 27 | low


def disassemble(objdump, data):
    """The text of each row, by its offset. `None` is an unknown encoding."""
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "code.bin")
        path.write_bytes(data)
        command = [objdump, "-D", "-z", "-b", "binary", "-m", "ia64", f"--adjust-vma={BASE:#x}", str(path)]
        listing = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    rows = {}
    for line in listing.splitlines():
        found = re.match(r"\s*([0-9a-f]+):\t[0-9a-f ]+\t(?:\[...\])?\s*(.*)", line)
        if found:
            text = found.group(2).strip()
            rows[int(found.group(1), 16) - BASE] = None if "data8" in text else text
    return rows


def differs(unit, word, text):
    """Encodings that hiewbie shows in another way, see plugins/ia64/README.md."""
    opcode, group, extended = word >> 37, word >> 33 & 7, word >> 27 & 0x3F
    predicate, r2, r3 = word & 63, word >> 13 & 127, word >> 20 & 127
    prediction = word & 0x1000 or word >> 9 & 7
    if text is None:
        # The hints of the Specification Update for the forms with an update.
        hint = word >> 28 & 3
        if unit == "M" and opcode in (4, 5, 6, 7):
            return hint in (1, 2)
        return False
    name = re.sub(r"^\(p\d+\) ", "", text).split(" ")[0]
    if name == "alloc":
        frame, local, rotating = r2, r3, (word >> 27 & 15) * 8
        return bool(predicate) or frame > 96 or local > frame or rotating > frame
    # Fields that must be 0.
    if name in ("popcnt", "clz") or re.match(r"cmp4?\.(gt|ge|lt|le)\.(and|or)", name):
        return r2 != 0
    if name.startswith("tf."):
        return r3 != 0
    if name in WITHOUT_PREDICATE or name.startswith(("br.cloop", "br.cexit", "br.ctop")):
        return predicate != 0
    # Reserved values of a field.
    if name in ("pshladd2", "pshradd2"):
        return word >> 27 & 3 == 3
    if name == "mux1":
        return "@" not in text
    # The registers of the first Itanium that the manual does not have.
    if "msr[" in text:
        return True
    # Prediction hints that objdump leaves out.
    if name.startswith("brp"):
        return bool(word >> 5 & 1 or word & 7)
    if unit == "I" and opcode == 0 and group == 7:
        return bool(prediction) or (word >> 20 & 15 == 1 and word >> 24 & 0x1FF != 0)
    return unit == "M" and opcode == 1 and group == 0 and extended in (0x06, 0x16)


def keep(objdump, source):
    """A few instructions of each unit for each mnemonic, then some unknown
    encodings."""
    kept = {}
    for unit, (template, slot) in PLACES.items():
        candidates = list(words(source))
        data = bytearray()
        for word in candidates:
            slots = [NOP[kind] for kind in TEMPLATES[template]]
            slots[slot] = word
            if unit == "X":
                slots[1] = word * 0x9E3779B97F4A7C15 & (1 << 41) - 1 if word & 0x4000 else 0
            data += bundle(template, slots)
        rows = disassemble(objdump, bytes(data))
        counts, chosen = {}, []
        for number, word in enumerate(candidates):
            offset = 16 * number + (SHOWN[1] if unit == "X" else SHOWN[slot])
            text = rows[offset]
            if differs(unit, word, text):
                continue
            if text is None:
                name, limit = word >> 37, 3
            else:
                plain = re.sub(r"^\(p\d+\) ", "", text)
                name = plain.split(" ")[0]
                limit = 1 if re.search(r"\.(nt[12a]|d\d|few|many|clr|s[1-3])$", name) else 3
                if name in ("mov", "mov.m", "mov.i"):
                    # One for each kind of register and each name.
                    name = re.sub(r"\b[rfb]\d+|-?0x[0-9a-f]+|-?\b\d+\b", "", plain)
                    limit = 1
            if counts.get(name, 0) < limit:
                counts[name] = counts.get(name, 0) + 1
                extra = int.from_bytes(data[16 * number:][:16], "little") >> 46 & (1 << 41) - 1
                chosen.append((word, extra))
        kept[unit] = chosen
    return kept


def pack(kept):
    """Bundles of all templates with the instructions that were kept."""
    # The instructions of both units are the same for these opcodes.
    kept["I"] = [entry for entry in kept["I"] if not 8 <= entry[0] >> 37 <= 14] or kept["I"]
    data = bytearray()
    left = {unit: list(reversed(entries)) for unit, entries in kept.items()}
    number = 0
    while any(left.values()):
        used = False
        for template, units in TEMPLATES.items():
            if number and not any(left[unit] for unit in units if unit != "L"):
                continue
            used, slots = True, []
            for slot, unit in enumerate(units):
                if unit == "L":
                    slots.append(left["X"][-1][1] if left["X"] else 0)
                else:
                    slots.append(left[unit].pop()[0] if left[unit] else NOP[unit])
            data += bundle(template | number & 1, slots)
        number += 1
        assert used
    for template in RESERVED:
        data += bundle(template, (NOP["M"], NOP["I"], NOP["I"]))
    return bytes(data)


def vectors(objdump, data):
    rows = disassemble(objdump, data)
    for offset in range(0, len(data), 16):
        template = data[offset] & 31
        if template in RESERVED:
            yield data[offset:][:16], None
            continue
        units = TEMPLATES[template & 30]
        for slot, (start, end) in enumerate(ROWS):
            if units[slot] == "L":
                end = 16
            elif units[slot] == "X":
                continue
            unit = "X" if units[slot] == "L" else units[slot]
            text = rows[offset + SHOWN[slot]]
            if text is not None:
                # hiewbie has a space in front of a stop, and a hexadecimal
                # number in `hint.m` as in the other hints.
                text = re.sub(r"\s*;;$", " ;;", text)
                text = re.sub(r"(hint\.m) (\d+)\b(?!x)", lambda found: f"{found[1]} {int(found[2]):#x}", text)
                text = f"{unit} {text}"
            yield data[offset + start : offset + end], text


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--objdump", required=True, help="GNU objdump with support for IA-64")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    arguments = parser.parse_args()
    version = subprocess.run([arguments.objdump, "--version"], check=True, capture_output=True, text=True)
    data = pack(keep(arguments.objdump, random.Random(SEED)))
    lines = [
        f"# {version.stdout.splitlines()[0]}",
        f"# scripts/generate_ia64_vectors.py, seed {SEED}; the first address is {BASE:#x}",
        "# profile\tbytes\ttext, or ? for an encoding without an instruction",
    ]
    for row, text in vectors(arguments.objdump, data):
        lines.append(f"itanium\t{row.hex()}\t{text or '?'}")
    arguments.output.write_text("\n".join(lines) + "\n", encoding="ascii")


if __name__ == "__main__":
    main()
