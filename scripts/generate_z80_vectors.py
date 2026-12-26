#!/usr/bin/env python3
"""Generate known-answer vectors for the z80 plugin.

    scripts/generate_z80_vectors.py --objdump z80-unknown-coff-objdump \\
        --unidasm unidasm --output tests/fixtures/z80-decode.tsv

The text comes from other disassemblers and not from the hiewbie decoder:

- Z80: GNU objdump. unidasm of MAME has to agree on each instruction, and gives
  the name of the ED opcodes that repeat NEG, RETN and IM, which objdump shows as
  data. It calls ED 5D, 6D and 7D RETI. "The Undocumented Z80 Documented" of Sean
  Young has RETN for them, because the peripherals know only ED 4D as RETI.
- 8085: unidasm, which marks the undocumented instructions.
- 8080: the same without the instructions of the 8085. The undocumented opcodes
  of the 8080 repeat other instructions. The table at
  https://pastraiser.com/cpu/i8080/i8080_opcodes.html lists them.

Every opcode of every prefix has a row, and one with an operand has three.
"""

import argparse
import pathlib
import re
import subprocess
import tempfile

BASE = 0x0800
# The slot of an instruction in the first pass, with room for zeros behind it.
SLOT = 12
TAILS = (b"\x12\x05\x34", b"\xFE\x80\x01", b"\x80\xC0\xFF")
# Opcodes of the 8080 that repeat others: NOP, JMP, RET and CALL.
REPEATED = {**dict.fromkeys(range(0x08, 0x40, 8), 0x00), 0xCB: 0xC3, 0xD9: 0xC9,
            **dict.fromkeys((0xDD, 0xED, 0xFD), 0xCD)}
NAMES_8085 = {"rstv 8": "RSTV", "shlx d": "SHLX", "lhlx d": "LHLX"}


def rows(command, pattern, data):
    """The length and text of each row by its offset."""
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "code.bin")
        path.write_bytes(data)
        output = subprocess.run([*command, str(path)], check=True, capture_output=True, text=True).stdout
    found = {}
    for line in output.splitlines():
        row = re.match(pattern, line)
        if row:
            found[int(row[1], 16) - BASE] = len(row[2].split()), " ".join(row[3].split())
    return found


def objdump(program, data):
    command = [program, "-D", "-b", "binary", "-m", "z80", f"--adjust-vma={BASE:#x}"]
    return rows(command, r"\s*([0-9a-f]+):\t((?:[0-9a-f]{2} )+)\s*\t(.*)", data)


def unidasm(program, processor, data):
    # The file name is the last argument here and the first one there.
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "code.bin")
        path.write_bytes(data)
        command = [program, str(path), "-arch", processor, "-basepc", f"{BASE:x}"]
        output = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    found = {}
    for line in output.splitlines():
        row = re.match(r"([0-9a-f]+): ((?:[0-9a-f]{2} )+)\s*(.*)", line)
        found[int(row[1], 16) - BASE] = len(row[2].split()), " ".join(row[3].split())
    return found


def number(digits):
    return ("0" if digits[0] in "ABCDEF" else "") + digits + "h"


def zilog(text):
    """The text of objdump with the numbers of the manual."""
    text = text.replace("sli", "sll").upper()
    text = re.sub(r"(I[XY][+-])(\d+)", lambda found: found[1] + f"{int(found[2]):02X}h", text)
    return re.sub(r"0X([0-9A-F]+)", lambda found: number(found[1]), text)


def of_unidasm(text):
    """The text of unidasm in the same form."""
    text = re.sub(r"\$([0-9A-Fa-f]+)", lambda found: number(found[1].upper()), re.sub(r"\s*\*$", "", text))
    # Capitals, except for the `h` of a number.
    return re.sub(r"\b([0-9][0-9A-F]*)H\b", r"\1h", text.upper())


def same(text, other):
    """Whether unidasm names the instruction of objdump."""
    other = of_unidasm(other).replace("IN 0,(C)", "IN F,(C)")
    other = re.sub(r"^(R[RL]D) \(HL\)$", r"\1", other)
    copied = re.fullmatch(r"(\w+) ([A-Z])=(?:(\d),)?(.*)", other)
    if copied:
        name, register, bit, place = copied.groups()
        other = f"{name} {bit + ',' if bit else ''}{place}" + ("" if name == "BIT" else f",{register}")
    return text == other


def undocumented(data, text):
    """Whether the Zilog manual lacks the encoding. The names tell it."""
    if re.search(r"\bI[XY][HL]\b|^SLL|^IN F,|^OUT \(C\),0$", text):
        return True
    # A copy of the result in a register, and BIT with a register field.
    return len(data) == 4 and data[1] == 0xCB and data[3] & 7 != 6


def z80_encodings():
    prefixes = (0xCB, 0xDD, 0xED, 0xFD)
    for prefix in (b"", b"\xCB", b"\xED", b"\xDD", b"\xFD"):
        for opcode in range(256):
            # Behind ED these bytes are opcodes, and no prefixes.
            if prefix in (b"", b"\xDD", b"\xFD") and opcode in prefixes:
                continue
            yield prefix + bytes([opcode]), b""
    for prefix in (b"\xDD\xCB", b"\xFD\xCB"):
        for opcode in range(256):
            yield prefix, bytes([opcode])
    # A prefix behind a prefix.
    for data in (b"\xDD\xDD\x21", b"\xDD\xFD\x21", b"\xFD\xDD\x7E", b"\xFD\xED\x44"):
        yield data, b""


def z80(arguments):
    """The rows of both Z80 profiles."""
    encodings = []
    for start, end in z80_encodings():
        for tail in TAILS:
            encodings.append(start + (tail[:1] + end if end else tail))
    # The rows of each slot give the length. A prefix without effect has a row
    # of its own in front of the instruction.
    slots = objdump(arguments.objdump, b"".join(data.ljust(SLOT, b"\0") for data in encodings))
    code = []
    for index, data in enumerate(encodings):
        length = 0
        while True:
            size, text = slots[index * SLOT + length]
            length += size
            if text != "defb 0x" + data[length - size : length].hex():
                break
        if data[:length] not in code:
            code.append(data[:length])
    data = b"".join(code)
    listing, second = objdump(arguments.objdump, data), unidasm(arguments.unidasm, "z80", data)
    offsets, at = set(), 0
    for item in code:
        offsets.add(at)
        at += len(item)
    if not offsets <= listing.keys():
        raise SystemExit("an instruction does not start where the slots say")
    documented, full = [], []
    for offset, (size, text) in sorted(listing.items()):
        item = data[offset : offset + size]
        other = second.get(offset, (0, "none"))
        if text.startswith("defb"):
            # Both ways to say that it is no instruction.
            named = size == 2 and other[0] == 2
            text = of_unidasm(other[1]).replace("RETI", "RETN") if named else "?"
            hidden = True
        else:
            text = zilog(text)
            if other[0] != size or not same(text, other[1]):
                raise SystemExit(f"{item.hex()}: objdump has {text}, and unidasm has {other[1]}")
            hidden = undocumented(item, text)
        documented.append((item, "?" if hidden else text))
        full.append((item, text))
    return [("z80", documented), ("z80x", full)]


def intel(arguments):
    """The rows of the profiles of the 8080 and the 8085."""
    encodings = [bytes([opcode]) + tail for opcode in range(256) for tail in TAILS]
    slots = unidasm(arguments.unidasm, "i8085", b"".join(data.ljust(SLOT, b"\0") for data in encodings))

    def listing(processor):
        code = []
        for index, data in enumerate(encodings):
            size = slots[index * SLOT][0]
            if processor == "8080" and data[0] in REPEATED:
                size = slots[REPEATED[data[0]] * len(TAILS) * SLOT][0]
            if data[:size] not in code:
                code.append(data[:size])
        shown = [bytes([REPEATED[item[0]]]) + item[1:] if processor == "8080" and item[0] in REPEATED else item
                 for item in code]
        found = unidasm(arguments.unidasm, "i8085", b"".join(shown))
        documented, full, at = [], [], 0
        for item, code in zip(code, shown):
            size, text = found[at]
            if size != len(item):
                raise SystemExit(f"{item.hex()}: the length is not certain")
            hidden = "(*)" in text or item != code
            text = text.replace(" (*)", "")
            text = NAMES_8085.get(text) or of_unidasm(text).replace("JNX5", "JNK").replace("JX5", "JK")
            documented.append((item, "?" if hidden else text))
            full.append((item, text))
            at += size
        return documented, full

    old, old_full = listing("8080")
    new, new_full = listing("8085")
    return [("8080.8080", old), ("8080.8080x", old_full), ("8080.8085", new), ("8080.8085x", new_full)]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--objdump", default="z80-unknown-coff-objdump")
    parser.add_argument("--unidasm", default="unidasm")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    arguments = parser.parse_args()
    version = subprocess.run([arguments.objdump, "--version"], check=True, capture_output=True, text=True).stdout
    lines = [
        f"# {version.splitlines()[0]} and unidasm of MAME",
        f"# scripts/generate_z80_vectors.py; the first address of a profile is {BASE:#x}",
        "# profile\tbytes\ttext, or ? for an encoding without an instruction",
    ]
    for profile, items in z80(arguments) + intel(arguments):
        lines += [f"{profile}\t{data.hex()}\t{text}" for data, text in items]
    arguments.output.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
