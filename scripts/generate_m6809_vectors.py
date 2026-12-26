#!/usr/bin/env python3
"""Generate known-answer vectors for the m6809 plugin.

    scripts/generate_m6809_vectors.py --unidasm unidasm \\
        --output tests/fixtures/m6809-decode.tsv

The mnemonics, operands and addresses come from unidasm of MAME 0.276 and not
from the hiewbie decoder. This script writes the bytes, reads the listing and
turns each line into the text of hiewbie:

- `$12` is `12h`, with a `0` in front of a letter. A byte has two digits, and an
  address four, so an extended operand needs no `>`.
- A distance of 16 bits is often the address of a table, so `-$65CC,X` is
  `9A34h,X`, the number that the instruction holds.
- unidasm separates the two operands of `OIM` and its kin with a semicolon.
- A push or pull of no register has the operand `#00h`.

unidasm also reads what the manuals leave out. These rows are `?`:

- For the 6809 the opcodes that are not in appendix D of the MC6809 programming
  manual (M6809PM/AD, 1981), the indexed modes with E, F and W, and registers
  that `EXG` and `TFR` do not have. `DOCUMENTED` is the list of that appendix.
- The post bytes BFh, DFh and FFh. The manual has 9Fh alone for `[1234h]`.

The HD63B09EP Technical Reference Guide (Simpson and DeKok, 1994) lets `TFM` use
the register that is always zero, which unidasm calls invalid. Its rows are here.

The last column has the targets: those of branches, and the static addresses of
extended, `PCR` and indirect operands. An operand in the direct page has none,
because its page is in the register DP.
"""

import argparse
import pathlib
import re
import subprocess
import tempfile

BASE = 0x1000
PROCESSORS = {"6809": "m6809", "6309": "hd6309"}


def spans(text):
    """The opcodes of a list such as `12-13 19`."""
    found = set()
    for part in text.split():
        first, _, last = part.partition("-")
        found |= set(range(int(first, 16), int(last or first, 16) + 1))
    return found


# Appendix D of the programming manual, by the prefix.
DOCUMENTED = {
    None: spans(
        "00 03-04 06-0A 0C-0F 12-13 16-17 19-1A 1C-37 39-3D 3F-40 43-44 46-4A 4C-4D 4F-50 53-54 56-5A 5C-5D 5F-60 "
        "63-64 66-6A 6C-70 73-74 76-7A 7C-86 88-8E 90-C6 C8-CC CE D0-FF"
    ),
    0x10: spans("21-2F 3F 83 8C 8E 93 9C 9E-9F A3 AC AE-AF B3 BC BE-BF CE DE-DF EE-EF FE-FF"),
    0x11: spans("3F 83 8C 93 9C A3 AC B3 BC"),
}
MASKED = {"OIM", "AIM", "EIM", "TIM"}
BITS = {"BAND", "BIAND", "BOR", "BIOR", "BEOR", "BIEOR", "LDBT", "STBT"}
STACK = {"PSHS", "PULS", "PSHU", "PULU"}
READS = re.compile(r"TST|LEA|SUB|CMP|SBC|AND|BIT|LD|EOR|ADC|OR|ADD|DIV|MUL")


def number(digits, width):
    digits = digits.upper().rjust(width, "0")
    return ("0" if digits[0] in "ABCDEF" else "") + digits + "h"


def parts(code):
    """The prefix or None, the opcode and what follows it."""
    if code[0] in (0x10, 0x11) and len(code) > 1:
        return code[0], code[1], code[2:]
    return None, code[0], code[1:]


def convert(processor, code, line):
    """The text and the targets of one line of unidasm, or `?`."""
    prefix, op, rest = parts(code)
    name, _, operands = line.partition(" ")
    operands = operands.strip().replace(";", ",").replace(">", "")
    if name == "FCB" or "Illegal" in line:
        return "?", ""
    if processor == "6809" and op not in DOCUMENTED[prefix]:
        return "?", ""
    if name == "TFM" and "inv" in operands:
        numbers = (rest[0] >> 4, rest[0] & 15)
        if any(5 <= each <= 11 or each > 13 for each in numbers):
            return "?", ""
        operands = operands.replace("inv", "0")
    if "inv" in operands:
        return "?", ""
    indexed = op >> 4 in (6, 0xA, 0xE) or op >> 4 == 3 and prefix is None and op < 0x34
    post = rest[name in MASKED] if indexed else 0
    if indexed and post & 0x80:
        newer = post & 15 in (7, 10, 14) or post in (0x8F, 0x90, 0xAF, 0xB0, 0xCF, 0xD0, 0xEF, 0xF0)
        if processor == "6809" and newer or post in (0xBF, 0xDF, 0xFF):
            return "?", ""
    if name in STACK and not operands:
        operands = "#$00"
    target = None
    if indexed and post & 0x80 and (post & 15 == 9 or post in (0xAF, 0xB0)):
        operands = re.sub(r"-\$([0-9A-Fa-f]+)", lambda found: f"${0x10000 - int(found[1], 16):X}", operands)

    def write(found):
        nonlocal target
        before, digits, behind = operands[: found.start()], found[1], operands[found.end() :]
        if before.endswith("#"):
            return number(digits, 2 if name in MASKED else 2 * len(rest) if name not in STACK else 2)
        if behind.startswith(",") and "PCR" not in behind:
            return number(digits, 4 if post & 0x80 and post & 15 in (9, 15, 0) else 2)
        if name in BITS or op >> 4 in (0, 9, 0xD):
            return number(digits, 2)
        target = int(digits, 16)
        return number(digits, 4)

    shown = re.sub(r"\$([0-9A-Fa-f]+)", write, operands)
    text = f"{name} {shown}" if shown else name
    if target is None:
        return text, ""
    if name in ("BRA", "LBRA", "JMP"):
        kind = "jump"
    elif name in ("BSR", "LBSR", "JSR"):
        kind = "call"
    elif re.fullmatch(r"L?B[A-Z]{2}", name) and op >> 4 == 2:
        kind = "branch"
    else:
        kind = "read" if READS.match(name) and name not in MASKED else "write"
    if "[" in shown:
        kind = "vector" if kind in ("jump", "call") else "read"
    return text, f"{kind}:{target:x}"


def listing(unidasm, processor, data):
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "code.bin")
        path.write_bytes(data)
        command = [unidasm, str(path), "-arch", processor, "-basepc", f"{BASE:x}"]
        output = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    rows = {}
    for line in output.splitlines():
        found = re.fullmatch(r"([0-9a-f]+): ((?:[0-9a-f]{2} )+) *(.*)", line)
        if not found:
            raise SystemExit(f"unknown line {line!r}")
        rows[int(found[1], 16)] = (bytes.fromhex(found[2]), " ".join(found[3].split()))
    return rows


def codes():
    """Each opcode with some second bytes. `LDA`, `TFR` and the pushes and pulls
    have all of them, and so have the instructions of the 6309 that name bits or
    registers in that byte."""
    whole = {(None, 0xA6), (None, 0x1F), (None, 0x34), (None, 0x35), (0x11, 0x38), (0x11, 0x30)}
    some = [0x05, 0x1F, 0x84, 0x89, 0x9D, 0x9F, 0xC5, 0xF8]
    for prefix in (None, 0x10, 0x11):
        for op in range(256):
            if op in (0x10, 0x11):
                continue
            head = bytes([op]) if prefix is None else bytes([prefix, op])
            for second in range(256) if (prefix, op) in whole else some:
                yield head + bytes([second, 0x9A, 0x34, 0x56])


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--unidasm", default="unidasm")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    arguments = parser.parse_args()
    lines = [
        "# unidasm of MAME 0.276",
        f"# scripts/generate_m6809_vectors.py; the first address of a profile is {BASE:#x}",
        "# profile\tbytes\ttext, or ? for an opcode without an instruction\ttargets",
    ]
    for profile, processor in PROCESSORS.items():
        # The length of each instruction, in a slot of its own.
        slots = [code.ljust(8, b"\x12") for code in codes()]
        rows = listing(arguments.unidasm, processor, b"".join(slots))
        kept = {}
        for index, slot in enumerate(slots):
            code, line = rows[BASE + 8 * index]
            text, _ = convert(profile, code, line)
            prefix, op, _ = parts(slot)
            if text == "?":
                # The row ends with the byte that says so: the opcode, or the
                # one that names registers or an indexed mode.
                length = 1 if prefix is None else 2
                known = op in DOCUMENTED[prefix] if profile == "6809" else not line.startswith("FCB")
                code = slot[: length + known * (2 if line.split()[0] in MASKED else 1)]
            kept[code] = text == "?"
        # The instructions as one file. NOP stands for the bytes of a `?`, which
        # unidasm could read with another length.
        data = b"".join(b"\x12" * len(code) if unknown else code for code, unknown in kept.items())
        rows, address = listing(arguments.unidasm, processor, data), BASE
        for code, unknown in kept.items():
            text, targets = "?", ""
            if not unknown:
                shown, line = rows[address]
                if shown != code:
                    raise SystemExit("the rows of the file are not those of the opcodes")
                text, targets = convert(profile, code, line)
            lines.append(f"{profile}\t{code.hex()}\t{text}\t{targets}")
            address += len(code)
    arguments.output.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
