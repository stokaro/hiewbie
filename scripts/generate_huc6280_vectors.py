#!/usr/bin/env python3
"""Generate known-answer vectors for the huc6280 plugin.

    scripts/generate_huc6280_vectors.py --da65 da65 --mame mame \\
        --output tests/fixtures/huc6280-decode.tsv

GNU objdump has no HuC6280. The text comes from da65, the disassembler of cc65,
and not from the hiewbie decoder. The debugger of MAME has to agree on each
instruction. MAME needs no BIOS for its `pce` driver: the code is the card.

- Every opcode has a row, and one with an operand has three.
- da65 drops the leading zeros of a 16-bit address below $100 in a block
  transfer and in TST. The debugger of MAME writes all four digits, as here.
- An opcode that neither tool names is `?`.
- The 65c02 profile of the plugin is the 65C02 of the mos6502 plugin, so its
  vectors are the 65c02 rows of tests/fixtures/mos6502-decode.tsv.
"""

import argparse
import os
import pathlib
import re
import subprocess
import tempfile

# The first bank of a card, where the processor starts.
BASE = 0xE000
BANK = 0x2000
# The bytes behind an opcode. No branch leads into its own bytes, where da65
# would show data.
OPERANDS = (b"\x12\x05\x34\x56\x07\x09", b"\xFE\x80\xFF\xFF\x00\x00", b"\x80\xC0\x00\x21\x00\x20")
# `LE000: bne LE000 ; E000 D0 FE ...`, and the label is there only for a target.
ROW = re.compile(r"^(?:L[0-9A-F]{4}:)?\s*(.*?)\s*; ([0-9A-F]{4}) ((?:[0-9A-F]{2} )+)")
# TII, TDD, TIN, TIA and TAI have three 16-bit operands.
BLOCK = {0x73, 0xC3, 0xD3, 0xE3, 0xF3}
# TST #,abs and TST #,abs,X have a 16-bit address behind the mask.
TST_ABSOLUTE = {0x93, 0xB3}


def da65(program, data, address):
    """The length and the text of the first instruction of `data`."""
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "one.bin")
        path.write_bytes(data)
        command = [program, "--cpu", "huc6280", "--start-addr", f"${address:04X}", "--comments", "4", str(path)]
        output = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    for line in output.splitlines():
        row = ROW.match(line)
        if row and int(row[2], 16) == address:
            if row[1].startswith(".byte"):
                return 1, "?"
            # `a:` says that a small address has two bytes, and LE012 is $E012.
            text = re.sub(r"\ba:", "", " ".join(row[1].split()))
            text = re.sub(r"\bL([0-9A-F]{4})\b", r"$\1", text)
            return len(row[3].split()), text.upper()
    raise SystemExit(f"no row for {data.hex()} at {address:#x}:\n{output}")


def all_digits(opcode, text):
    """The text of da65 with the four digits of each 16-bit operand."""
    if opcode not in BLOCK | TST_ABSOLUTE:
        return text
    # The mask of TST has `#` in front, and it keeps its two digits.
    return re.sub(r"(?<!#)\$([0-9A-F]+)", lambda found: "$" + found[1].zfill(4), text)


def mame(program, code):
    """The length and the text of each instruction of `code` by its address."""
    card = bytearray(BANK)
    card[: len(code)] = code
    card[-2:] = BASE.to_bytes(2, "little")
    with tempfile.TemporaryDirectory() as directory:
        pathlib.Path(directory, "code.pce").write_bytes(card)
        pathlib.Path(directory, "dasm.lua").write_text(
            f'manager.machine.debugger:command("dasm dasm.txt,{BASE:x},{len(code):x},1")\n'
            "manager.machine:exit()\n"
        )
        command = [program, "pce", "-cart", "code.pce", "-debug", "-debugger", "none",
                   "-autoboot_script", "dasm.lua", "-autoboot_delay", "0", "-video", "none",
                   "-sound", "none", "-midiprovider", "none", "-nothrottle", "-seconds_to_run", "3"]
        environment = dict(os.environ, SDL_VIDEODRIVER="dummy", SDL_AUDIODRIVER="dummy",
                           XDG_RUNTIME_DIR=directory)
        subprocess.run(command, check=True, capture_output=True, cwd=directory, env=environment, timeout=120)
        listing = pathlib.Path(directory, "dasm.txt").read_text()
    found = {}
    for line in listing.splitlines():
        row = re.match(r"([0-9A-F]{4}): ((?:[0-9A-F]{2} )+)\s*(.*)", line)
        if row:
            found[int(row[1], 16)] = len(row[2].split()), row[3]
    return found


def of_mame(opcode, text):
    """The text of MAME in the form of da65."""
    text = " ".join(text.split()).upper()
    if text.startswith("ILL "):
        return "?"
    text = {"INA": "INC A", "DEA": "DEC A"}.get(text, text)
    name, _, operands = text.partition(" ")
    # MAME puts a space between operands where da65 puts a comma.
    operands = ",".join(operands.split())
    # JMP (abs,X): MAME writes the index behind the parenthesis.
    if opcode == 0x7C:
        operands = operands.replace("),X", ",X)")
    return f"{name} {operands}".strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--da65", default="da65")
    parser.add_argument("--mame", default="mame")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    arguments = parser.parse_args()
    versions = []
    for command in ([arguments.da65, "--version"], [arguments.mame, "-version"]):
        version = subprocess.run(command, check=True, capture_output=True, text=True)
        versions.append((version.stdout + version.stderr).strip())
    items, address = [], BASE
    for opcode in range(256):
        for operand in OPERANDS:
            data = bytes([opcode]) + operand
            length, text = da65(arguments.da65, data + b"\xEA\xEA", address)
            items.append((data[:length], address, all_digits(opcode, text)))
            address += length
            if length == 1:
                break
    code = b"".join(data for data, _, _ in items)
    # The last bytes of the card are the vector of the reset.
    if len(code) > BANK - 16:
        raise SystemExit("the code does not fit in one bank")
    second = mame(arguments.mame, code)
    for data, address, text in items:
        size, other = second.get(address, (0, "none"))
        if size != len(data) or of_mame(data[0], other) != text:
            raise SystemExit(f"{data.hex()} at {address:#x}: da65 has {text}, and MAME has {size} bytes {other}")
    lines = [
        f"# {versions[0].split(' - ')[0]} of cc65 and the debugger of MAME {versions[1].split()[0]}",
        f"# scripts/generate_huc6280_vectors.py; the first address is {BASE:#x}",
        "# profile\tbytes\ttext, or ? for an encoding without an instruction",
    ]
    lines += [f"huc6280\t{data.hex()}\t{text}" for data, _, text in items]
    arguments.output.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
