#!/usr/bin/env python3
"""Generate known-answer vectors for the mos6502 plugin.

    scripts/generate_mos6502_vectors.py --da65 da65 \\
        --output tests/fixtures/mos6502-decode.tsv

GNU objdump has no 6502. The text comes from da65, the disassembler of cc65, and
not from the hiewbie decoder. Every opcode has a row for each processor.

- da65 has one set for the 65C02, with the instructions of Rockwell and with WAI
  and STP. The R65C02 data sheet lacks the last two, so they are unknown there.
- da65 gives names to the seven opcodes whose result depends on the chip. They
  are unknown here (docs/cpu-encodings.md).
- An unknown opcode of a 65C02 takes the bytes that table 7-1 of the W65C02S
  data sheet gives.
"""

import argparse
import pathlib
import re
import subprocess
import tempfile

BASE = 0x0800
PROFILES = {"6502": "6502", "6502x": "6502X", "65c02": "65SC02", "r65c02": "65C02", "w65c02s": "65C02"}
UNSTABLE = {0x8B, 0x93, 0x9B, 0x9C, 0x9E, 0x9F, 0xAB}
WDC_ONLY = {0xCB, 0xDB}
RESERVED = {**dict.fromkeys((0x02, 0x22, 0x42, 0x62, 0x82, 0xC2, 0xE2, 0x44, 0x54, 0xD4, 0xF4), 2),
            **dict.fromkeys((0x5C, 0xDC, 0xFC), 3)}
# No branch leads into its own bytes, where da65 would show data.
OPERANDS = (b"\x12\x05", b"\xFE\x80", b"\x80\xC0")
# `L0800: bne L0800 ; 0800 D0 FE ...`, and the label is there only for a target.
ROW = re.compile(r"^(?:L[0-9A-F]{4}:)?\s*(.*?)\s*; ([0-9A-F]{4}) ((?:[0-9A-F]{2} )+)")


def disassemble(da65, processor, data, address):
    """The length and the text of the first instruction of `data`."""
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "one.bin")
        path.write_bytes(data)
        command = [da65, "--cpu", processor, "--start-addr", f"${address:04X}", "--comments", "4", str(path)]
        output = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    for line in output.splitlines():
        row = ROW.match(line)
        if row and int(row[2], 16) == address:
            if row[1].startswith(".byte"):
                return 1, None
            # `a:` says that a small address has two bytes, and L0512 is $0512.
            text = re.sub(r"\ba:", "", " ".join(row[1].split()))
            text = re.sub(r"\bL([0-9A-F]{4})\b", r"$\1", text)
            return len(row[3].split()), text.upper()
    raise SystemExit(f"no row for {data.hex()} at {address:#x}:\n{output}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--da65", default="da65")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    arguments = parser.parse_args()
    version = subprocess.run([arguments.da65, "--version"], check=True, capture_output=True, text=True)
    lines = [
        f"# {(version.stdout + version.stderr).split(' - ')[0].strip()} of cc65",
        f"# scripts/generate_mos6502_vectors.py; the first address of a profile is {BASE:#x}",
        "# profile\tbytes\ttext, or ? for an encoding without an instruction",
    ]
    for profile, processor in PROFILES.items():
        address = BASE
        for opcode in range(256):
            for operand in OPERANDS:
                data = bytes([opcode]) + operand
                length, text = disassemble(arguments.da65, processor, data + b"\xEA\xEA", address)
                excluded = UNSTABLE if profile == "6502x" else WDC_ONLY if profile == "r65c02" else ()
                if text is None or opcode in excluded:
                    length, text = RESERVED.get(opcode, 1) if "c02" in profile else 1, "?"
                lines.append(f"{profile}\t{data[:length].hex()}\t{text}")
                address += length
                if length == 1:
                    break
    arguments.output.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
