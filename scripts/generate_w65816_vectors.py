#!/usr/bin/env python3
"""Generate known-answer vectors for the w65816 plugin.

    scripts/generate_w65816_vectors.py --da65 da65 --ca65 ca65 \\
        --wla wla-spc700 --wlalink wlalink --output tests/fixtures/w65816-decode.tsv

Nothing here comes from the hiewbie decoder. Every opcode has rows for each
profile.

- The text of the 65C816 comes from da65, the disassembler of cc65, which takes
  the widths of M and X as an option. It gives BRK one byte and shows COP and WDM
  without their operand, so these three follow the W65C816S data sheet: two bytes.
- cc65 has no SPC700, and GNU objdump neither. The list below has the 256
  instructions of https://snes.nesdev.org/wiki/SPC-700_instruction_set, and WLA DX
  assembles each of them. The script stops when a byte is different.
- ca65, the assembler of cc65, does the same with the rows of the 65C816.
"""

import argparse
import pathlib
import re
import subprocess
import tempfile

BASE = 0x8000
# A capital letter is a flag with the value 1, which means 8 bits.
PROFILES = {"m8x8": "MX", "m8x16": "Mx", "m16x8": "mX", "m16x16": "mx"}
SIGNATURE = {0x00: "BRK", 0x02: "COP", 0x42: "WDM"}
# REP and SEP change the widths of the rows behind them, so they are the last.
OPCODES = [opcode for opcode in range(256) if opcode not in (0xC2, 0xE2)] + [0xC2, 0xE2]
OPERANDS = (b"\x12\x05\x7E", b"\xFE\x80\x00", b"\x80\xC0\x01")
# `L8000: bne L8000 ; 8000 D0 FE ...`, and the label is there only for a target.
ROW = re.compile(r"^(?:L[0-9A-F]{4}:)?\s*(.*?)\s*; ([0-9A-F]{4}) [0-9A-F]{2} ")

RELATIVE = {"BRA", "BEQ", "BNE", "BCS", "BCC", "BVS", "BVC", "BMI", "BPL", "BRL", "PER", "CBNE", "DBNZ", "BBS", "BBC"}
# d: direct page, a: address, b: address and bit, i: immediate, r: branch, u: PCALL.
SPC700 = """
E8 MOV A,i|E6 MOV A,(X)|BF MOV A,(X)+|E4 MOV A,d|F4 MOV A,d+X|E5 MOV A,!a|F5 MOV A,!a+X|F6 MOV A,!a+Y
E7 MOV A,[d+X]|F7 MOV A,[d]+Y|CD MOV X,i|F8 MOV X,d|F9 MOV X,d+Y|E9 MOV X,!a|8D MOV Y,i|EB MOV Y,d
FB MOV Y,d+X|EC MOV Y,!a|C6 MOV (X),A|AF MOV (X)+,A|C4 MOV d,A|D4 MOV d+X,A|C5 MOV !a,A|D5 MOV !a+X,A
D6 MOV !a+Y,A|C7 MOV [d+X],A|D7 MOV [d]+Y,A|D8 MOV d,X|D9 MOV d+Y,X|C9 MOV !a,X|CB MOV d,Y|DB MOV d+X,Y
CC MOV !a,Y|7D MOV A,X|DD MOV A,Y|5D MOV X,A|FD MOV Y,A|9D MOV X,SP|BD MOV SP,X|FA MOV d,d|8F MOV d,i
C8 CMP X,i|3E CMP X,d|1E CMP X,!a|AD CMP Y,i|7E CMP Y,d|5E CMP Y,!a
BC INC A|AB INC d|BB INC d+X|AC INC !a|3D INC X|FC INC Y|9C DEC A|8B DEC d|9B DEC d+X|8C DEC !a|1D DEC X
DC DEC Y|1C ASL A|0B ASL d|1B ASL d+X|0C ASL !a|5C LSR A|4B LSR d|5B LSR d+X|4C LSR !a|3C ROL A|2B ROL d
3B ROL d+X|2C ROL !a|7C ROR A|6B ROR d|7B ROR d+X|6C ROR !a|9F XCN A|BA MOVW YA,d|DA MOVW d,YA|3A INCW d
1A DECW d|7A ADDW YA,d|9A SUBW YA,d|5A CMPW YA,d|CF MUL YA|9E DIV YA,X|DF DAA A|BE DAS A
2F BRA r|F0 BEQ r|D0 BNE r|B0 BCS r|90 BCC r|70 BVS r|50 BVC r|30 BMI r|10 BPL r
2E CBNE d,r|DE CBNE d+X,r|6E DBNZ d,r|FE DBNZ Y,r|5F JMP !a|1F JMP [!a+X]|3F CALL !a|4F PCALL u
0F BRK|6F RET|7F RETI|2D PUSH A|4D PUSH X|6D PUSH Y|0D PUSH PSW|AE POP A|CE POP X|EE POP Y|8E POP PSW
0E TSET1 !a|4E TCLR1 !a|4A AND1 C,b|6A AND1 C,/b|0A OR1 C,b|2A OR1 C,/b|8A EOR1 C,b|EA NOT1 b
AA MOV1 C,b|CA MOV1 b,C|60 CLRC|80 SETC|ED NOTC|E0 CLRV|20 CLRP|40 SETP|A0 EI|C0 DI|00 NOP|EF SLEEP|FF STOP
"""


def run(command):
    done = subprocess.run([str(part) for part in command], capture_output=True, text=True)
    if done.returncode:
        raise SystemExit(f"{command[0]}: {done.stderr}{done.stdout}")
    return done.stdout


def disassemble(da65, widths, data, address):
    """The length and the text of the first instruction of `data`."""
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "one.bin")
        path.write_bytes(data)
        info = pathlib.Path(directory, "one.info")
        info.write_text(
            f'GLOBAL {{ CPU "65816"; STARTADDR ${address:04X}; COMMENTS 4; INPUTNAME "{path}"; }};\n'
            f"RANGE {{ START ${address:04X}; END ${address + len(data) - 1:04X}; TYPE CODE; "
            f'ADDRMODE "{widths}"; }};\n'
        )
        output = run([da65, "-i", info])
    rows = [row for row in map(ROW.match, output.splitlines()) if row]
    if len(rows) > 1 and int(rows[0][2], 16) == address:
        # `a:` and `f:` say how many bytes a small address has, and L0512 is $0512.
        text = re.sub(r"\b[af]:", "", " ".join(rows[0][1].split())).replace(", ", ",")
        text = re.sub(r"\bL([0-9A-F]{4,6})\b", r"$\1", text)
        # The pointer has three bytes, as the one of `[$12]`. ca65 takes both forms.
        text = re.sub(r"^jml \((.*)\)$", r"jml [\1]", text)
        # The bytes in the comment lack the second one of a wide immediate.
        return int(rows[1][2], 16) - address, text.upper()
    raise SystemExit(f"no row for {data.hex()} at {address:#x}:\n{output}")


def wdc_rows(da65, profile, widths):
    address = BASE
    for opcode in OPCODES:
        for operand in OPERANDS:
            data = bytes([opcode]) + operand
            length, text = disassemble(da65, widths, data + b"\xEA\xEA", address)
            if opcode in SIGNATURE:
                length, text = 2, f"{SIGNATURE[opcode]} #${operand[0]:02X}"
            # A long address with the bank 0 has six digits too.
            if length == 4:
                text = re.sub(r"\$[0-9A-F]+", f"${operand[2]:02X}{operand[1]:02X}{operand[0]:02X}", text)
            yield profile, address, data[:length], text
            address += length
            if length == 1:
                break


def instructions():
    """The opcode and the pattern of each instruction of the SPC700."""
    found = {}
    for entry in SPC700.replace("\n", "|").split("|"):
        if entry:
            opcode, text = entry.split(" ", 1)
            found[int(opcode, 16)] = text
    for index, name in enumerate(("OR", "AND", "EOR", "CMP", "ADC", "SBC")):
        first = index << 5
        for opcode, operands in {
            0x04: "A,d", 0x05: "A,!a", 0x06: "A,(X)", 0x07: "A,[d+X]", 0x08: "A,i", 0x09: "d,d",
            0x14: "A,d+X", 0x15: "A,!a+X", 0x16: "A,!a+Y", 0x17: "A,[d]+Y", 0x18: "d,i", 0x19: "(X),(Y)",
        }.items():
            found[first + opcode] = f"{name} {operands}"
    for number in range(16):
        found[number << 4 | 1] = f"TCALL {number}"
    for bit in range(8):
        for opcode, text in {0x02: "SET1 d.{}", 0x12: "CLR1 d.{}", 0x03: "BBS d.{},r", 0x13: "BBC d.{},r"}.items():
            found[bit << 5 | opcode] = text.format(bit)
    assert sorted(found) == list(range(256))
    return found


def sony_rows():
    address = BASE
    for opcode, pattern in sorted(instructions().items()):
        name, _, operands = pattern.partition(" ")
        letters = re.findall("[a-z]", operands)
        length = 1 + sum(2 if letter in "ab" else 1 for letter in letters)
        for data in OPERANDS:
            data = data[: length - 1]
            # The source of two bytes comes first, and the distance of a branch last.
            at = 0
            places = []
            for letter in letters:
                places.append(at)
                at += 2 if letter in "ab" else 1
            if operands in ("d,d", "d,i"):
                places.reverse()

            def write(match):
                place = places.pop(0)
                byte = data[place]
                word = int.from_bytes(data[place : place + 2], "little")
                match match[0]:
                    case "d" | "u":
                        return f"${byte:02X}"
                    case "i":
                        return f"#${byte:02X}"
                    case "a":
                        return f"${word:04X}"
                    case "b":
                        return f"${word & 0x1FFF:04X}.{word >> 13}"
                    case "r":
                        return f"${(address + length + (byte ^ 0x80) - 0x80) & 0xFFFF:04X}"

            text = f"{name} {re.sub('[a-z]', write, operands)}".strip()
            yield "spc700.", address, bytes([opcode]) + data, text
            address += length
            if length == 1:
                break


def check(rows, source, assemble):
    """Assemble the rows in one file and compare the bytes."""
    expected = b"".join(data for _, _, data, _ in rows)
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "all.s")
        path.write_text(source(rows))
        found = assemble(pathlib.Path(directory), path)[: len(expected)]
    at = 0
    for _, address, data, text in rows:
        if found[at : at + len(data)] != data:
            raise SystemExit(f"{address:04X} {text}: {data.hex()}, but the assembler has {found[at : at + len(data)].hex()}")
        at += len(data)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    for tool in ("da65", "ca65", "wla", "wlalink"):
        parser.add_argument(f"--{tool}", default={"wla": "wla-spc700"}.get(tool, tool))
    parser.add_argument("--output", required=True, type=pathlib.Path)
    arguments = parser.parse_args()

    def ca65(directory, path):
        binary = directory / "all.bin"
        config = directory / "all.cfg"
        config.write_text(f"MEMORY {{ M: start = ${BASE:04X}, size = $8000; }} SEGMENTS {{ CODE: load = M; }}\n")
        run([arguments.ca65, "--cpu", "65816", "-o", directory / "all.o", path])
        linker = pathlib.Path(arguments.ca65).with_name("ld65") if "/" in arguments.ca65 else "ld65"
        run([linker, "-C", config, "-o", binary, directory / "all.o"])
        return binary.read_bytes()

    def wla(directory, path):
        binary = directory / "all.bin"
        run([arguments.wla, "-o", directory / "all.o", path])
        (directory / "link").write_text(f"[objects]\n{directory / 'all.o'}\n")
        run([arguments.wlalink, directory / "link", binary])
        return binary.read_bytes()[BASE:]

    def ca65_source(widths):
        header = [f".{'a8' if 'M' in widths else 'a16'}", f".{'i8' if 'X' in widths else 'i16'}"]

        def source(rows):
            lines = list(header)
            for _, address, data, text in rows:
                name, _, operand = text.partition(" ")
                if name in RELATIVE:
                    operand = f"*{int(operand[1:], 16) - address:+d}"
                elif re.match(r"\$[0-9A-F]{4}", operand):
                    # The size of an address is not in its text.
                    operand = {3: "a:", 4: "f:"}[len(data)] + operand
                lines.append(f" {name} {operand}")
            return "\n".join(lines) + "\n"

        return source

    def wla_source(rows):
        lines = [".MEMORYMAP", "DEFAULTSLOT 0", "SLOTSIZE $10000", "SLOT 0 $0", ".ENDME", ".ROMBANKSIZE $10000",
                 ".ROMBANKS 1", ".BANK 0 SLOT 0", f".ORG ${BASE:04X}"]
        labels = []
        for index, (_, _, _, text) in enumerate(rows):
            # A branch takes a label, and not an address.
            if text.split()[0] in RELATIVE:
                labels += [f".ORG {text[-5:]}", f"to{index}:"]
                text = f"{text[:-5]}to{index}"
            lines.append(f" {text}")
        return "\n".join(lines + labels) + "\n"

    versions = []
    # WLA DX prints its version when it gets no file.
    for command, version in (
        ([arguments.da65, "--version"], r"da65 V[^\n]+"),
        ([arguments.wla], r"WLA SPC700 Macro Assembler v[0-9.a-z]+"),
    ):
        shown = subprocess.run(command, capture_output=True, text=True)
        found = re.search(version, shown.stdout + shown.stderr)
        versions.append(found[0] if found else "unknown version")
    lines = [
        f"# 65C816: {versions[0]} of cc65; SPC700: {versions[1]} of WLA DX",
        f"# scripts/generate_w65816_vectors.py; the first address of a profile is {BASE:#x}",
        "# profile, or decoder.profile\tbytes\ttext",
    ]
    for profile, widths in PROFILES.items():
        rows = list(wdc_rows(arguments.da65, profile, widths))
        check(rows, ca65_source(widths), ca65)
        lines += [f"{name}\t{data.hex()}\t{text}" for name, _, data, text in rows]
    rows = list(sony_rows())
    check(rows, wla_source, wla)
    lines += [f"{name}\t{data.hex()}\t{text}" for name, _, data, text in rows]
    arguments.output.write_text("\n".join(lines) + "\n")
    print(f"{len(lines) - 3} rows")


if __name__ == "__main__":
    main()
