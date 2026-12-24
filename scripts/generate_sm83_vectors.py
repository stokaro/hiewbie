#!/usr/bin/env python3
"""Generate known-answer vectors for the decoder of the gameboy plugin.

    scripts/generate_sm83_vectors.py --objdump z80-unknown-coff-objdump \\
        --output tests/fixtures/sm83-decode.tsv

The text comes from GNU objdump with the machine gbz80 (Debian and Ubuntu have it
in binutils-z80), and not from the hiewbie decoder. Every opcode has a row for
each operand, and so has every byte behind the prefix CB.

The script changes the notation, not the instruction:

- Upper case, and $12 for 0x12. The address of LDH is complete, $FF12.
- Distances from SP are hexadecimal, and `ldhl sp,5` is LD HL,SP+$05, the name in
  Pan Docs.
- objdump shows the second byte of STOP as an instruction of its own. Pan Docs
  gives STOP two bytes, so the row here has both, with the byte when it is not 0.
"""

import argparse
import pathlib
import re
import subprocess
import tempfile

BASE = 0x0150
OPERANDS = (b"\x34\x12", b"\xFE\xC0", b"\x80\x40")
ROW = re.compile(r"^\s*([0-9a-f]+):\t((?:[0-9a-f]{2} )+)\s*\t?(.*)$")


def disassemble(objdump, data, address):
    """The length and the text of the first instruction of `data`."""
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "one.bin")
        path.write_bytes(data)
        command = [objdump, "-D", "-b", "binary", "-m", "gbz80", f"--adjust-vma={address:#x}", str(path)]
        output = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    for line in output.splitlines():
        row = ROW.match(line)
        if row and int(row[1], 16) == address:
            return len(row[2].split()), " ".join(row[3].split())
    raise SystemExit(f"no row for {data.hex()} at {address:#x}:\n{output}")


def signed(value, plus):
    number = int(value)
    return f"{'-' if number < 0 else plus}${abs(number):02X}"


def notation(text):
    text = re.sub(r"^ldh (.*)\(0x([0-9a-f]{2})\)", r"ldh \1(0xff\2)", text)
    text = re.sub(r"^add sp,(-?\d+)$", lambda row: "add sp," + signed(row[1], ""), text)
    text = re.sub(r"^ldhl sp,(-?\d+)$", lambda row: "ld hl,sp" + signed(row[1], "+"), text)
    return text.replace("0x", "$").upper()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--objdump", default="z80-unknown-coff-objdump")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    arguments = parser.parse_args()
    version = subprocess.run([arguments.objdump, "--version"], check=True, capture_output=True, text=True)
    lines = [
        f"# {version.stdout.splitlines()[0]}, machine gbz80",
        f"# scripts/generate_sm83_vectors.py; the first address is {BASE:#x}",
        "# profile, - for none\tbytes\ttext, or ? for an encoding without an instruction",
    ]
    address = BASE
    codes = [bytes([opcode]) + operand for opcode in range(256) if opcode not in (0x10, 0xCB) for operand in OPERANDS]
    codes += [bytes([0x10, second, 0]) for second in (0, 0x34)]
    codes += [bytes([0xCB, second, 0]) for second in range(256)]
    seen = set()
    for data in codes:
        length, text = disassemble(arguments.objdump, data + bytes(4), address)
        if data[0] == 0x10:
            length, text = 2, "stop" if data[1] == 0 else f"stop 0x{data[1]:02x}"
        if data[:length] in seen:
            continue
        seen.add(data[:length])
        text = "?" if text.startswith("defb") else notation(text)
        lines.append(f"-\t{data[:length].hex()}\t{text}")
        address += length
    arguments.output.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
