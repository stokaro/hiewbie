#!/usr/bin/env python3
"""Generate known-answer vectors for the cosmac plugin.

    scripts/generate_cosmac_vectors.py --unidasm unidasm \\
        --output tests/fixtures/cosmac-decode.tsv

The mnemonics, operands and addresses come from unidasm of MAME 0.276 and not
from the hiewbie decoder. This script writes the bytes, reads the listing and
turns each line into the text of hiewbie:

- `#1234` is `1234h`, with a `0` in front of a letter, and R10 to R15 are RA to
  RF, the digits of the opcode.
- unidasm writes the address behind a skip as an operand. The RCA manual
  (MPM-201A, "Short skip" and "Long skip") writes the mnemonic alone, and the
  address is the target in the last column.
- The rows of 6820h to 682Fh come from the data sheet of the CDP1805AC, which has
  them as `DBNZ`, "decrement reg N and long branch if not equal 0", with an
  address of two bytes. unidasm reads a short branch with one byte, `DJNZ`.
- `68h` is `?` on the CDP1802, where unidasm writes `illegal`.

The mnemonics were compared with MPM-201A for the CDP1802 and with the data
sheet of the CDP1805AC and CDP1806AC (March 1997) for the opcodes behind 68h.

The table has every opcode with two operands, one after the other. A test of the
plugin has the short branch in the last byte of a page, whose operand is in the
next page and decides.
"""

import argparse
import pathlib
import re
import subprocess
import tempfile

BASE = 0x1000
# The profile and the name of unidasm for the processor.
PROCESSORS = {"1802": "cdp1802", "1805": "cdp1805"}
JUMPS = {"BR", "LBR", "SKP", "LSKP"}
BRANCHES = {
    "BQ", "BZ", "BDF", "B1", "B2", "B3", "B4", "BNQ", "BNZ", "BNF", "BN1", "BN2", "BN3", "BN4", "LBQ", "LBZ", "LBDF",
    "LBNQ", "LBNZ", "LBNF", "LSNQ", "LSNZ", "LSNF", "LSIE", "LSQ", "LSZ", "LSDF", "DBNZ", "BCI", "BXI",
}
CALLS = {"SCAL"}


def number(digits):
    return ("0" if digits[0] in "ABCDEF" else "") + digits + "h"


def convert(line):
    """The text and the targets of one line of unidasm."""
    if line == "illegal":
        return "?", ""
    name, _, operands = line.partition(" ")
    shown, target = [], None
    for part in filter(None, (part.strip() for part in operands.split(","))):
        if found := re.fullmatch(r"R(\d+)", part):
            shown.append(f"R{int(found[1]):X}")
        elif found := re.fullmatch(r"#?([0-9A-Fa-f]{2}|[0-9A-Fa-f]{4})", part):
            digits = found[1].upper()
            if not part.startswith("#"):
                target = int(digits, 16)
            shown.append(number(digits))
        elif re.fullmatch(r"\d", part):
            shown.append(part)
        else:
            raise SystemExit(f"unknown operand {part!r} in {line!r}")
    kind = "jump" if name in JUMPS else "branch" if name in BRANCHES else "call" if name in CALLS else None
    if (kind is None) != (target is None):
        raise SystemExit(f"no target or no kind: {line!r}")
    if re.fullmatch(r"L?SKP|LS\w+", name):
        shown.pop()
    text = name + (" " + ",".join(shown) if shown else "")
    return text, "" if kind is None else f"{kind}:{target:x}"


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
        rows[int(found[1], 16)] = (bytes.fromhex(found[2]), found[3])
    return rows


def codes(profile):
    """Every opcode with each operand."""
    opcodes = [bytes([op]) for op in range(256) if op != 0x68]
    opcodes += [bytes([0x68, op]) for op in range(256)] if profile == "1805" else [b"\x68"]
    for opcode in opcodes:
        for operand in (b"\xC5\x3A", b"\x12\xEF"):
            yield opcode + operand


def long_loop(code):
    """The register of DBNZ, or None for another instruction."""
    return code[1] & 15 if code[0] == 0x68 and code[1:2] and code[1] >> 4 == 2 else None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--unidasm", default="unidasm")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    arguments = parser.parse_args()
    lines = [
        "# unidasm of MAME 0.276",
        f"# scripts/generate_cosmac_vectors.py; the first address of a profile is {BASE:#x}",
        "# profile\tbytes\ttext, or ? for an opcode without an instruction\ttargets",
    ]
    for profile, processor in PROCESSORS.items():
        # The length of each instruction, in a slot of its own, and then the
        # instructions as one file. NOP stands for the bytes of DBNZ.
        slots = [code.ljust(8, b"\xC4") for code in codes(profile)]
        rows = listing(arguments.unidasm, processor, b"".join(slots))
        found = [slot[: 4 if long_loop(slot) is not None else len(rows[BASE + 8 * index][0])] for index, slot in enumerate(slots)]
        data = b"".join(b"\xC4" * 4 if long_loop(code) is not None else code for code in found)
        rows = listing(arguments.unidasm, processor, data)
        address = BASE
        for code in found:
            if (register := long_loop(code)) is not None:
                digits = code[2:].hex()
                text, targets = f"DBNZ R{register:X},{number(digits.upper())}", f"branch:{int(digits, 16):x}"
            else:
                shown, line = rows[address]
                if shown != code:
                    raise SystemExit("the rows of the file are not those of the opcodes")
                text, targets = convert(line)
            lines.append(f"{profile}\t{code.hex()}\t{text}\t{targets}")
            address += len(code)
    arguments.output.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
