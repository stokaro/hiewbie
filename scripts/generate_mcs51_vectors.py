#!/usr/bin/env python3
"""Generate known-answer vectors for the mcs51 plugin.

    scripts/generate_mcs51_vectors.py --mame mame-mame0264/src --s51 s51 \\
        --output tests/fixtures/mcs51-decode.tsv

The text comes from other disassemblers and not from the hiewbie decoder:

- MAME 0.264, src/devices/cpu/mcs51/mcs51dasm.cpp, BSD-3-Clause. --mame names
  its `src` directory, for example from the source package of Ubuntu. The script
  compiles the unchanged disassembler with a small program of its own, because
  the mame-tools package of Debian and Ubuntu has no unidasm.
- uCsim 0.6.4, the program s51 of the sdcc-ucsim package. It has to agree on the
  address, the length, the mnemonic and the value of every operand of each row.

The script writes the text in the syntax of the Intel manual, with all digits of
a number and `h`, and gives the pins of the ports 1 and 3 their numbers instead
of the names that MAME takes from their other use.

Every opcode has a row, and one with operand bytes has three. Every direct address
and every bit address has a row too, for the 8051 and for the 8052.
"""

import argparse
import pathlib
import re
import subprocess
import tempfile

# The rows lie in two 2 KiB blocks, and none is at the end of one. There AJMP and
# ACALL take the block of the next instruction, which MAME gets wrong for ACALL
# and uCsim for both, so only the tests of the plugin check that rule.
BASE = 0x0700
PROFILES = ("8051", "8052")
TAILS = ((0x30, 0x05), (0x90, 0x80), (0xD7, 0xFE))
RESERVED = 0xA5
# The room of an instruction while the script reads its length.
SLOT = 8

# Names of MAME for pins, which the plugin shows with their port.
RENAMED = dict(zip(("RXD", "TXD", "INT0", "INT1", "T0", "T1", "WR", "RD"),
                   (f"P3.{bit}" for bit in range(8))))
RENAMED.update({"T2": "P1.0", "T2EX": "P1.1"})
# MAME names the registers of the four banks.
RENAMED.update({f"RB{bank}R{number}": f"{bank * 8 + number:02X}h"
                for bank in range(4) for number in range(8)})

# The addresses of the names, from the tables of the Intel manual, to compare the
# text with the numbers of uCsim.
REGISTERS = {
    "P0": 0x80, "SP": 0x81, "DPL": 0x82, "DPH": 0x83, "PCON": 0x87, "TCON": 0x88,
    "TMOD": 0x89, "TL0": 0x8A, "TL1": 0x8B, "TH0": 0x8C, "TH1": 0x8D, "P1": 0x90,
    "SCON": 0x98, "SBUF": 0x99, "P2": 0xA0, "IE": 0xA8, "P3": 0xB0, "IP": 0xB8,
    "T2CON": 0xC8, "RCAP2L": 0xCA, "RCAP2H": 0xCB, "TL2": 0xCC, "TH2": 0xCD,
    "PSW": 0xD0, "ACC": 0xE0, "B": 0xF0,
}
BITS = {
    "IT0": 0x88, "IE0": 0x89, "IT1": 0x8A, "IE1": 0x8B, "TR0": 0x8C, "TF0": 0x8D,
    "TR1": 0x8E, "TF1": 0x8F, "RI": 0x98, "TI": 0x99, "RB8": 0x9A, "TB8": 0x9B,
    "REN": 0x9C, "SM2": 0x9D, "SM1": 0x9E, "SM0": 0x9F, "EX0": 0xA8, "ET0": 0xA9,
    "EX1": 0xAA, "ET1": 0xAB, "ES": 0xAC, "ET2": 0xAD, "EA": 0xAF, "PX0": 0xB8,
    "PT0": 0xB9, "PX1": 0xBA, "PT1": 0xBB, "PS": 0xBC, "PT2": 0xBD, "CPRL2": 0xC8,
    "CT2": 0xC9, "TR2": 0xCA, "EXEN2": 0xCB, "TCLK": 0xCC, "RCLK": 0xCD,
    "EXF2": 0xCE, "TF2": 0xCF, "P": 0xD0, "OV": 0xD2, "RS0": 0xD3, "RS1": 0xD4,
    "F0": 0xD5, "AC": 0xD6, "CY": 0xD7,
}
PLAIN = {"A", "C", "AB", "DPTR", "@DPTR", "@A+DPTR", "@A+PC", "@R0", "@R1",
         *(f"R{number}" for number in range(8))}

EMU = """\
// The part of MAME's emu.h that mcs51dasm.cpp uses.
#pragma once
#include <cstdint>
#include <string>
#include "disasmintf.h"
#include "strformat.h"
using u8 = std::uint8_t;
using u16 = std::uint16_t;
using u32 = std::uint32_t;
using offs_t = std::uint32_t;
"""

MAIN = """\
// Print the address, length and text of each instruction of a file.
#include "emu.h"
#include "mcs51dasm.h"
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <sstream>
#include <vector>

struct Bytes : util::disasm_interface::data_buffer {
    std::vector<unsigned char> data;
    offs_t base = 0;
    u8 r8(offs_t pc) const override { return pc - base < data.size() ? data[pc - base] : 0; }
    u16 r16(offs_t pc) const override { return r8(pc) | r8(pc + 1) << 8; }
    u32 r32(offs_t pc) const override { return r16(pc) | u32(r16(pc + 2)) << 16; }
    std::uint64_t r64(offs_t pc) const override { return r32(pc) | std::uint64_t(r32(pc + 4)) << 32; }
};

int main(int argc, char **argv)
{
    if (argc != 4)
        return 2;
    Bytes bytes;
    bytes.base = std::strtoul(argv[3], nullptr, 16);
    std::FILE *file = std::fopen(argv[2], "rb");
    if (!file)
        return 2;
    for (int c; (c = std::fgetc(file)) != EOF;)
        bytes.data.push_back(c);
    std::fclose(file);
    i8051_disassembler i8051;
    i8052_disassembler i8052;
    util::disasm_interface &disassembler = std::strcmp(argv[1], "8052")
        ? static_cast<util::disasm_interface &>(i8051) : i8052;
    for (offs_t pc = bytes.base; pc < bytes.base + bytes.data.size();) {
        std::ostringstream text;
        const auto length = disassembler.disassemble(text, pc, bytes, bytes)
            & util::disasm_interface::LENGTHMASK;
        std::printf("%04x %u %s\\n", unsigned(pc), unsigned(length), text.str().c_str());
        pc += length;
    }
}
"""


def build_mame(source, compiler, directory):
    """Compile MAME's disassembler and the program above."""
    source = pathlib.Path(source)
    cpu, util = source / "devices/cpu/mcs51", source / "lib/util"
    pathlib.Path(directory, "emu.h").write_text(EMU)
    pathlib.Path(directory, "main.cpp").write_text(MAIN)
    program = pathlib.Path(directory, "dis8051")
    subprocess.run(
        [compiler, "-std=c++17", "-O1", "-I", directory, "-I", util, "-I", source / "osd", "-I", cpu,
         "-o", program, pathlib.Path(directory, "main.cpp"), cpu / "mcs51dasm.cpp",
         util / "disasmintf.cpp", util / "strformat.cpp"],
        check=True,
    )
    return program


def of_mame(program, profile, data, base, directory):
    """The address, length and text of each instruction."""
    path = pathlib.Path(directory, "code.bin")
    path.write_bytes(data)
    output = subprocess.run([program, profile, path, f"{base:x}"], check=True, capture_output=True, text=True).stdout
    found = []
    for line in output.splitlines():
        address, length, text = line.split(" ", 2)
        found.append((int(address, 16), int(length), text))
    return found


def number(digits):
    return ("0" if digits[0] in "ABCDEF" else "") + digits + "h"


def intel(text):
    """A row of MAME in the syntax of the plugin."""
    name, _, rest = text.partition(" ")
    operands = []
    for operand in filter(None, (part.strip() for part in rest.split(","))):
        complement = "/" if operand.startswith("/") else ""
        operand = operand.removeprefix("/").upper()
        operand = RENAMED.get(operand, operand)
        operand = re.sub(r"\$([0-9A-F]+)", lambda found: number(found[1]), operand)
        operands.append(complement + operand)
    return f"{name.upper()} {','.join(operands)}".strip()


def value(operand):
    """What an operand of the plugin's syntax stands for, as a number."""
    if operand.startswith("/"):
        return ("not", value(operand[1:]))
    if operand in PLAIN:
        return operand
    if operand.startswith("#"):
        return ("immediate", int(operand[1:-1], 16))
    if operand in REGISTERS:
        return REGISTERS[operand]
    if operand in BITS:
        return BITS[operand]
    place, dot, bit = operand.partition(".")
    address = REGISTERS[place] if place in REGISTERS else int(place[:-1], 16)
    if dot:
        # The first 128 bit addresses are the bits of the RAM from 20h on.
        return (address - 0x20) * 8 + int(bit) if address < 0x80 else address + int(bit)
    return address


def of_ucsim(program, data, base, last, directory):
    """The address, bytes, mnemonic and operand values of each instruction."""

    def record(address, kind, part):
        row = bytes([len(part), address >> 8, address & 255, kind]) + part
        return f":{row.hex().upper()}{-sum(row) & 255:02X}\n"

    path = pathlib.Path(directory, "code.hex")
    rows = [record(base + at, 0, data[at:at + 16]) for at in range(0, len(data), 16)]
    path.write_text("".join(rows) + record(0, 1, b""))
    output = subprocess.run(
        [program, "-t", "52", "-b", path], input=f"dc {base:#x} {last:#x}\nquit\n",
        check=True, capture_output=True, text=True, timeout=120,
    ).stdout
    found = []
    for line in output.splitlines():
        row = re.match(r"0x([0-9a-f]{4}) +\??\s*((?:[0-9a-f]{2} )+) *(\S+) *(.*)", line)
        if not row:
            continue
        operands = []
        for operand in filter(None, row[4].strip().split(",")):
            complement = operand.startswith("/")
            operand = operand.removeprefix("/")
            if operand.startswith("#"):
                found_value = ("immediate", int(operand[1:], 16))
            elif operand.startswith("0x"):
                # A bit of a register is its address followed by that of the register.
                found_value = int(re.match(r"0x[0-9a-f]+?(?=0x|\s|$)", operand)[0], 16)
            else:
                found_value = operand
            operands.append(("not", found_value) if complement else found_value)
        found.append((int(row[1], 16), bytes.fromhex(row[2]), row[3], operands))
    return found


def encodings(mame, profile, directory):
    """The bytes of each row."""
    slots = b"".join(bytes([opcode]) + bytes(SLOT - 1) for opcode in range(256))
    lengths = {address: length for address, length, _ in of_mame(mame, profile, slots, 0, directory)}
    for opcode in range(256):
        length = lengths[opcode * SLOT]
        for tail in TAILS[:1] if length == 1 else TAILS:
            yield bytes([opcode, *tail[: length - 1]])
    # MOV A,direct and SETB bit.
    for opcode in (0xE5, 0xD2):
        for address in range(256):
            yield bytes([opcode, address])


def vectors(mame, s51, profile, directory):
    wanted = list(encodings(mame, profile, directory))
    data = b"".join(wanted)
    listed = of_mame(mame, profile, data, BASE, directory)
    checked = of_ucsim(s51, data, BASE, listed[-1][0], directory)
    assert len(listed) == len(checked) == len(wanted), (len(listed), len(checked), len(wanted))
    address = BASE
    for code, (at, length, text), (other_at, other, name, operands) in zip(wanted, listed, checked):
        place = f"{profile} {address:04X} {code.hex()} {text!r} {name} {operands}"
        assert at == other_at == address and length == len(code) and other == code, place
        if code[0] == RESERVED:
            assert text == "ill/rsv" and name == "-", place
            text = "?"
        else:
            text = intel(text)
            mnemonic, _, rest = text.partition(" ")
            assert mnemonic == name, place
            assert [value(operand) for operand in rest.split(",") if operand] == operands, place
        yield f"{profile}\t{code.hex().upper()}\t{text}\n"
        address += length


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--mame", required=True, help="the src directory of MAME 0.264")
    parser.add_argument("--s51", default="s51")
    parser.add_argument("--cxx", default="g++")
    parser.add_argument("--output", required=True)
    arguments = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        mame = build_mame(arguments.mame, arguments.cxx, directory)
        rows = [row for profile in PROFILES for row in vectors(mame, arguments.s51, profile, directory)]
    header = (
        "# Profile, bytes and text of 8051 instructions from the address 0700h, from\n"
        "# MAME 0.264 and uCsim 0.6.4. scripts/generate_mcs51_vectors.py writes this file.\n"
    )
    pathlib.Path(arguments.output).write_text(header + "".join(rows), newline="\n")
    print(f"{arguments.output}: {len(rows)} rows")


if __name__ == "__main__":
    main()
