#!/usr/bin/env python3
"""Generate known-answer vectors for the tms9900 plugin.

    scripts/generate_tms9900_vectors.py --unidasm unidasm \\
        --output tests/fixtures/tms9900-decode.tsv

The mnemonics, operands and addresses come from unidasm of MAME 0.276 and not
from the hiewbie decoder. This script reads every 16-bit word with unidasm,
groups the words by their text without its numbers, and takes the first, a middle
and the last word of each group. It writes them as one file and turns each line
of the listing into the text of hiewbie:

- The mnemonics are in capitals, as the assembler of Texas Instruments writes
  them.
- `RT` is `B *R11`, and `NOP` is a jump to the next word. The assembler has these
  two names.
- The distance of `SBO`, `SBZ` and `TB` is a decimal number with a sign.
- `data` is `?`.

unidasm ignores the bits that an instruction does not use on the TMS9900 and not
on the TMS9995. The TMS9995 data manual, section 4.5.15, lists the words with an
interrupt for an illegal opcode. They are the `?` words of this processor.

The last column has the targets: those of `B`, `BL` and the jumps, and the
address of an operand such as `@>1234` without an index.
"""

import argparse
import pathlib
import re
import subprocess
import tempfile

BASE = 0x1000
PROCESSORS = {"9900": "tms9900", "9995": "tms9995"}
# Section 4.5.15 of the TMS9995 data manual.
ILLEGAL = (
    "0000-007F 00A0-017F 0210-021F 0230-023F 0250-025F 0270-027F 0290-029F 02B0-02BF 02D0-02DF 02E1-02FF 0301-033F "
    "0341-035F 0361-037F 0381-039F 03A1-03BF 03C1-03DF 03E1-03FF 0780-07FF 0C00-0FFF"
)
WORDS = 65536
# Room for an instruction and the words behind it.
SLOT = 16
READS = {"X", "BLWP", "MPYS", "DIVS", "COC", "CZC", "XOR", "XOP", "LDCR", "MPY", "DIV"}


def listing(unidasm, processor, data):
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "code.bin")
        path.write_bytes(data)
        command = [unidasm, str(path), "-arch", processor, "-basepc", f"{BASE:x}"]
        output = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    rows = {}
    for line in output.splitlines():
        found = re.fullmatch(r"([0-9a-f]+): ((?:[0-9a-f]{4} )+) *(.*)", line)
        if not found:
            raise SystemExit(f"unknown line {line!r}")
        rows[int(found[1], 16)] = (bytes.fromhex(found[2]), " ".join(found[3].split()))
    return rows


def convert(code, line):
    """The text and the targets of one line of unidasm."""
    name, _, operands = line.partition(" ")
    name, operands = name.upper(), operands.upper()
    if name == "DATA":
        return "?", ""
    if name == "B" and operands == "*R11":
        return "RT", ""
    if code == b"\x10\x00":
        return "NOP", ""
    if name in ("SBO", "SBZ", "TB"):
        distance = int(operands[1:], 16) & 0xFFFF
        return f"{name} {distance - (distance >> 15 << 16)}", ""
    targets = []
    if name[0] == "J":
        targets.append(("jump" if name == "JMP" else "branch", operands[1:]))
    # The commas inside an operand such as `@>1234(R1)` do not exist.
    for place, operand in enumerate(operands.split(",")):
        found = re.fullmatch(r"@>([0-9A-F]{4})", operand)
        if not found:
            continue
        if name in ("B", "BL"):
            kind = "jump" if name == "B" else "call"
        elif name in READS or name in ("C", "CB") or (place == 0 and "," in operands and name != "STCR"):
            kind = "read"
        else:
            kind = "write"
        targets.append((kind, found[1]))
    text = f"{name} {operands}" if operands else name
    return text, ",".join(f"{kind}:{int(address, 16):x}" for kind, address in targets)


def every_word(unidasm, processor):
    """The bytes and the line of every word, read in parts of the address
    space."""
    size = 2048
    for first in range(0, WORDS, size):
        words = range(first, first + size)
        data = b"".join(word.to_bytes(2, "big") + b"\xA2\x34\x56\x78" + b"\x10\x00" * 5 for word in words)
        rows = listing(unidasm, processor, data)
        for word in words:
            yield word, rows[BASE + SLOT * (word - first)]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--unidasm", default="unidasm")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    arguments = parser.parse_args()
    lines = [
        "# unidasm of MAME 0.276",
        f"# scripts/generate_tms9900_vectors.py; the first address of a profile is {BASE:#x}",
        "# profile\tbytes\ttext, or ? for a word without an instruction\ttargets",
    ]
    for profile, processor in PROCESSORS.items():
        groups, illegal = {}, []
        for word, (code, line) in every_word(arguments.unidasm, processor):
            if line.startswith("data"):
                illegal.append(word)
            form = re.sub(r">[0-9A-Fa-f]+", ">#", re.sub(r"R\d+", "R", line))
            form = re.sub(r",\d+", ",#", form)
            groups.setdefault(form, []).append((word, code))
        if profile == "9995":
            manual = []
            for part in ILLEGAL.split():
                first, _, last = part.partition("-")
                manual += range(int(first, 16), int(last, 16) + 1)
            if illegal != manual:
                raise SystemExit("the illegal words of unidasm are not those of the data manual")
        kept = dict(group[at] for group in groups.values() for at in (0, len(group) // 2, len(group) - 1))
        # The words around the names that the assembler has.
        kept |= {word: word.to_bytes(2, "big") for word in (0x045B, 0x045A, 0x1000, 0x1001, 0x10FF)}
        kept |= {word: word.to_bytes(2, "big") for word in illegal[:: max(1, len(illegal) // 40)]}
        codes = [code for _, code in sorted(kept.items())]
        rows, address = listing(arguments.unidasm, processor, b"".join(codes)), BASE
        for code in codes:
            shown, line = rows[address]
            if shown != code:
                raise SystemExit("the rows of the file are not those of the words")
            text, targets = convert(code, line)
            lines.append(f"{profile}\t{code.hex()}\t{text}\t{targets}")
            address += len(code)
    arguments.output.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
