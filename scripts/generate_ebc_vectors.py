#!/usr/bin/env python3
"""Generate known-answer vectors for the EFI Byte Code plugin.

    scripts/generate_ebc_vectors.py --answers mod.rs \\
        --output tests/fixtures/ebc-decode.tsv

GNU objdump and LLVM have no disassembler for EFI Byte Code. The vectors come
from two other sources, and no text comes from the hiewbie decoder:

- The known answers in the tests of the disassembler Spore 0.1.1, the file
  src/tests/mod.rs of the crate spore-disassembler. The script reads the file
  and does not run it.
- An assembler for each syntax line of the UEFI Specification 2.11, chapter
  "EFI Byte Code Virtual Machine". It builds the bytes from the encoding tables.

An encoding that no syntax line produces is unknown. `--all` writes one row for
each of the 65,536 pairs of the first two bytes. The numbers use a fixed seed.
"""

import argparse
import pathlib
import random
import re

BASE = 0x10000
PROFILE = "vm1"

OPERATIONS = {
    "NOT": 0x0A, "NEG": 0x0B, "ADD": 0x0C, "SUB": 0x0D, "MUL": 0x0E, "MULU": 0x0F, "DIV": 0x10,
    "DIVU": 0x11, "MOD": 0x12, "MODU": 0x13, "AND": 0x14, "OR": 0x15, "XOR": 0x16, "SHL": 0x17,
    "SHR": 0x18, "ASHR": 0x19, "EXTNDB": 0x1A, "EXTNDW": 0x1B, "EXTNDD": 0x1C,
}
COMPARE = {"eq": 0x05, "lte": 0x06, "gte": 0x07, "ulte": 0x08, "ugte": 0x09}
COMPARE_IMMEDIATE = {"eq": 0x2D, "lte": 0x2E, "gte": 0x2F, "ulte": 0x30, "ugte": 0x31}
MOVES = {
    "MOVbw": 0x1D, "MOVww": 0x1E, "MOVdw": 0x1F, "MOVqw": 0x20, "MOVbd": 0x21, "MOVwd": 0x22,
    "MOVdd": 0x23, "MOVqd": 0x24, "MOVsnw": 0x25, "MOVsnd": 0x26, "MOVqq": 0x28, "MOVnw": 0x32,
    "MOVnd": 0x33,
}
OTHER = {
    "BREAK": 0x00, "JMP": 0x01, "JMP8": 0x02, "CALL": 0x03, "RET": 0x04, "LOADSP": 0x29,
    "STORESP": 0x2A, "PUSH": 0x2B, "POP": 0x2C, "PUSHn": 0x35, "POPn": 0x36, "MOVI": 0x37,
    "MOVIn": 0x38, "MOVREL": 0x39,
}
OPCODES = {
    **OPERATIONS, **{f"CMP{name}": code for name, code in COMPARE.items()},
    **{f"CMPI{name}": code for name, code in COMPARE_IMMEDIATE.items()}, **MOVES, **OTHER,
}
SIZES = {"b": 1, "w": 2, "d": 4, "q": 8}
WIDTHS = {"w": 1, "d": 2, "q": 3}


def hexadecimal(value, size):
    """An immediate with its sign extended to `size` bytes."""
    return f"{value % (1 << 8 * size):#x}"


def move_name(name, indexed):
    """The letter for the size of the index is there only with an index."""
    return name if indexed or name == "MOVqq" else name[:-1]


class Assembler:
    def __init__(self):
        self.random = random.Random(974)

    def register(self):
        return self.random.randrange(8)

    def index(self, size):
        """The bytes and the text of a natural index."""
        room = 8 * size - 4
        negative = self.random.randrange(2)
        width = self.random.randrange(room // size + 1)
        natural = self.random.getrandbits(self.random.randint(0, width * size))
        constant = self.random.getrandbits(self.random.randint(0, room - width * size))
        value = negative << 8 * size - 1 | width << room | constant << width * size | natural
        sign = "-" if negative else "+"
        return value.to_bytes(size, "little"), f"({sign}{natural},{sign}{constant})"

    def number(self, size, signed=True):
        """The bytes and the value of an immediate."""
        value = self.random.getrandbits(self.random.randint(1, 8 * size - 1))
        if signed and self.random.randrange(2):
            value = ~value
        elif not signed and self.random.randrange(2):
            value += 1 << 8 * size - 1
        return value.to_bytes(size, "little", signed=signed), value

    def operand(self, register, indirect, size, index=None, signed=True):
        """`{@}R1 {Index|Immed}`: an index of an indirect operand, or a number
        that the machine adds to a direct one. `index` overrides that."""
        name = f"{'@' if indirect else ''}R{register}"
        if not size:
            return b"", name
        if indirect if index is None else index:
            data, text = self.index(size)
            return data, name + text
        data, value = self.number(size, signed)
        return data, f"{name}({value:+})"

    def two_operands(self):
        """`{@}R1, {@}R2 {Index16|Immed16}`"""
        lines = [(name, name, "", code, True) for name, code in OPERATIONS.items()]
        lines += [("CMP", "CMP", name, code, False) for name, code in COMPARE.items()]
        for operation, name, condition, code, first_indirect in lines:
            for wide in range(2):
                for one in range(1 + first_indirect):
                    for two in range(2):
                        for present in range(2):
                            r1, r2 = self.register(), self.register()
                            signed = operation not in ("DIVU", "MODU")
                            data, second = self.operand(r2, two, 2 * present, signed=signed)
                            head = bytes([present << 7 | wide << 6 | code, two << 7 | r2 << 4 | one << 3 | r1])
                            text = f"{name}{64 if wide else 32}{condition} {'@' * one}R{r1},{second}"
                            yield head + data, text

    def moves(self):
        """`{@}R1 {Index}, {@}R2 {Index|Immed}`"""
        for name, code in MOVES.items():
            size = SIZES[name[-1]]
            for one in range(2):
                for two in range(2):
                    for index1 in range(1 + one):
                        for index2 in range(2):
                            r1, r2 = self.register(), self.register()
                            first = self.operand(r1, one, size * index1)
                            # MOVsn adds a number to a direct operand 2, and
                            # the others an index.
                            second = self.operand(r2, two, size * index2, index=None if "sn" in name else True)
                            head = bytes([index1 << 7 | index2 << 6 | code, two << 7 | r2 << 4 | one << 3 | r1])
                            mnemonic = move_name(name, index1 or index2)
                            yield head + first[0] + second[0], f"{mnemonic} {first[1]},{second[1]}"

    def stack(self):
        """`{@}R1 {Index16|Immed16}`"""
        for name, wide, text in (
            ("PUSH", 0, "PUSH32"), ("PUSH", 1, "PUSH64"), ("POP", 0, "POP32"), ("POP", 1, "POP64"),
            ("PUSHn", 0, "PUSHn"), ("POPn", 0, "POPn"),
        ):
            for one in range(2):
                for present in range(2):
                    r1 = self.register()
                    data, first = self.operand(r1, one, 2 * present)
                    yield bytes([present << 7 | wide << 6 | OTHER[name], one << 3 | r1]) + data, f"{text} {first}"

    def immediates(self):
        """`{@}R1 {Index16}, Immed`"""
        forms = [(one, index) for one in range(2) for index in range(1 + one)]
        for one, index in forms:
            def first(present):
                r1 = self.register()
                data, text = self.operand(r1, one, 2 * index)
                return index * present | one << 3 | r1, data, text

            for condition, code in COMPARE_IMMEDIATE.items():
                for wide in range(2):
                    for long in range(2):
                        operands, data, text = first(0x10)
                        raw, value = self.number(4 if long else 2)
                        name = f"CMPI{64 if wide else 32}{'d' if long else 'w'}{condition}"
                        number = hexadecimal(value, 8 if wide else 4)
                        yield bytes([long << 7 | wide << 6 | code, operands]) + data + raw, f"{name} {text},{number}"
            for letter, width in WIDTHS.items():
                size = SIZES[letter]
                for position, (move, bytes_moved) in enumerate(SIZES.items()):
                    operands, data, text = first(0x40)
                    raw, value = self.number(size)
                    number = hexadecimal(value, max(size, bytes_moved))
                    head = bytes([width << 6 | OTHER["MOVI"], position << 4 | operands])
                    yield head + data + raw, f"MOVI{move}{letter} {text},{number}"
                operands, data, text = first(0x40)
                raw, number = self.index(size)
                yield bytes([width << 6 | OTHER["MOVIn"], operands]) + data + raw, f"MOVIn{letter} {text},{number}"
                operands, data, text = first(0x40)
                raw, value = self.number(size)
                head = bytes([width << 6 | OTHER["MOVREL"], operands])
                yield head + data + raw, lambda after, letter=letter, text=text, value=value: (
                    f"MOVREL{letter} {text},{hexadecimal(after + value, 8)}")

    def branches(self):
        """JMP, JMP8 and CALL. R0 without `@` stands for the number 0."""
        for condition, bits in (("", 0), ("", 1), ("cc", 2), ("cs", 3)):
            for _ in range(2):
                data, value = self.number(1)
                yield bytes([bits << 6 | OTHER["JMP8"]]) + data, lambda after, condition=condition, value=value: (
                    f"JMP8{condition} {hexadecimal(after + 2 * value, 8)}")
        names = [("JMP", bits << 6, "32", condition) for condition, bits in (("", 0), ("", 1), ("cc", 2), ("cs", 3))]
        names += [("CALL", 0, "32", ""), ("CALL", 0x20, "32", "EX")]
        for name, flags, _, suffix in names:
            for relative in range(2):
                kind = flags | relative << 4
                absolute = "" if relative else "a"
                for one in range(2):
                    for present in range(2):
                        for r1 in (0, self.random.randrange(1, 8)):
                            head = bytes([present << 7 | OTHER[name], kind | one << 3 | r1])
                            if present and not one and not r1:
                                data, value = self.number(4)
                                yield head + data, self.destination(f"{name}32{suffix}{absolute}", relative, value)
                            else:
                                data, text = self.operand(r1, one, 4 * present)
                                yield head + data, f"{name}32{suffix}{absolute} {text}"
                # The machine ignores the operand, and CALL64 is absolute.
                data, value = self.number(8)
                head = bytes([0xC0 | OTHER[name], kind | self.random.randrange(16)])
                relative = relative and name == "JMP"
                absolute = "" if relative else "a"
                yield head + data, self.destination(f"{name}64{suffix}{absolute}", relative, value)

    @staticmethod
    def destination(name, relative, value):
        return lambda after: f"{name} {hexadecimal(value + after * relative, 8)}"

    def other(self):
        for code in (0, 1, 3, 4, 5, 6):
            yield bytes([OTHER["BREAK"], code]), f"BREAK {code}"
        yield bytes([OTHER["RET"], 0]), "RET"
        for register in range(8):
            yield bytes([OTHER["LOADSP"], register << 4]), f"LOADSP Flags,R{register}"
            for number, name in enumerate(("Flags", "IP")):
                yield bytes([OTHER["STORESP"], number << 4 | register]), f"STORESP R{register},{name}"

    def lines(self):
        for form in (self.two_operands, self.moves, self.stack, self.immediates, self.branches, self.other):
            yield from form()


def shapes(data):
    """All first bytes that differ from `data` only in register numbers."""
    code, operands = data[0] & 0x3F, data[1]
    if code in (OTHER["BREAK"], OTHER["JMP8"], OTHER["RET"], OTHER["LOADSP"], OTHER["STORESP"]):
        return [data[1]]
    both = code in (*OPERATIONS.values(), *COMPARE.values(), *MOVES.values())
    return [operands & (0x88 if both else 0xF8) | r2 << 4 * both | r1 for r1 in range(8) for r2 in range(8)]


def heads(assembler):
    """An instruction for each pair of first bytes that has one."""
    known = {}
    for data, _ in assembler.lines():
        for operands in shapes(data):
            known[data[0], operands] = len(data)
    for distance in range(256):
        for bits in range(4):
            known[bits << 6 | OTHER["JMP8"], distance] = 2
    # The machine ignores the operand of the 64-bit forms.
    for name, unused in (("JMP", 0x20), ("CALL", 0xC0)):
        for operands in range(256):
            if not operands & unused:
                known[0xC0 | OTHER[name], operands] = 10
    return known


def answers(path):
    """The bytes and the text of the known answers of Spore."""
    pattern = r'assert_eq!\(\s*"([^"]*)",\s*dis\(\s*opts,\s*cur,\s*(.*?)\s*\)\s*\);'
    token = r"byte\((\d), (\d), OpCode::(\w+)\)|OpCode::(\w+)\.to\(\)|0b([01_]+)|\((-?\d+)([iu])(\d+)\)\.to_le_bytes"
    for text, body in re.findall(pattern, path.read_text(), re.DOTALL):
        data = b""
        for high, low, name, plain, binary, number, sign, bits in re.findall(token, body):
            if name:
                data += bytes([int(high) << 7 | int(low) << 6 | OPCODES[name]])
            elif plain:
                data += bytes([OPCODES[plain]])
            elif binary:
                data += bytes([int(binary, 2)])
            else:
                data += int(number).to_bytes(int(bits) // 8, "little", signed=sign == "i")
        yield data, text


def answer(data, text):
    """Spore's text in the syntax of the plugin, or None for a difference that
    plugins/ebc/README.md describes."""
    text, _, comment = text.partition("  ;; ")
    name, _, rest = text.partition(" ")
    operands = [part.strip() for part in re.split(r",(?![^(]*\))", rest)] if rest else []
    if name == "RET":
        # Spore leaves out the second byte.
        return data + b"\0", text
    if name in ("LOADSP", "STORESP"):
        return None if "LOADSP IP" in text else (data, f"{name} {','.join(operands)}".replace("FLAGS", "Flags"))
    if match := re.fullmatch(r"CMP(\D+)(32|64)", name):
        name = f"CMP{match[2]}{match[1]}"
    # Spore reads operand 1 of CMP as indirect, which the specification
    # reserves, the number of DIVU and MODU as a signed one, and the index of
    # MOVn as a number.
    if re.match(r"CMP\d", name) and operands[0][0] == "@":
        return None
    # It also accepts JMP64 without the bit for the immediate.
    if data[0] == 0x40 | OTHER["JMP"]:
        return None
    if re.match(r"(DIVU|MODU)\S* @?R\d, R\d -\d", text) or re.match(r"MOVn[wd] .* -\d+$", text):
        return None
    operands = [re.sub(r"\((.)(\d+), (.)(\d+)\)", r"(\1\2,\3\4)", part) for part in operands]
    operands = [re.sub(r"^(@?R\d) (-?\d+)$", lambda part: f"{part[1]}({int(part[2]):+})", part) for part in operands]
    if comment.startswith("Absolute"):
        name += "a"
    if name.startswith(("JMP", "CALL")) and re.fullmatch(r"-?\d+", operands[0]):
        scale = 2 if name.startswith("JMP8") else 1
        return data, Assembler.destination(name, not name.endswith("a"), scale * int(operands[0]))
    if name.startswith("MOVREL"):
        return data, lambda after: f"{name} {operands[0]},{hexadecimal(after + int(operands[1]), 8)}"
    if match := re.fullmatch(r"CMPI(32|64)([wd])\w+", name):
        operands[1] = hexadecimal(int(operands[1]), int(match[1]) // 8)
    if match := re.fullmatch(r"MOVI([bwdq])([wdq])", name):
        operands[1] = hexadecimal(int(operands[1]), max(SIZES[match[1]], SIZES[match[2]]))
    return data, f"{name} {','.join(operands)}"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--answers", type=pathlib.Path, help="src/tests/mod.rs of Spore 0.1.1")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    parser.add_argument("--all", action="store_true", help="the length for each pair of first bytes")
    arguments = parser.parse_args()
    assembler = Assembler()
    if arguments.all:
        known = heads(assembler)
        rows = [f"{first:02x}{second:02x}\t{known.get((first, second), 0)}"
                for first in range(256) for second in range(256)]
        arguments.output.write_text("\n".join(rows) + "\n")
        return
    if not arguments.answers:
        parser.error("--answers is required")
    read = [answer(data, text) for data, text in answers(arguments.answers)]
    first = [row for row in read if row]
    second = list(assembler.lines())
    known = heads(assembler)
    unknown = [bytes(head) for head in ((a, b) for a in range(256) for b in range(256)) if head not in known]
    # Evenly spaced, and one for each first byte without an instruction.
    unknown = [head for at, head in enumerate(unknown) if at % (len(unknown) // 60) == 30]
    lines = [
        f"# {len(first)} known answers of Spore 0.1.1, src/tests/mod.rs, Copyright (C) 2021 Samuel Wilder, zlib License;",
        f"# then {len(second)} instructions assembled from the UEFI Specification 2.11 and unknown encodings",
        f"# scripts/generate_ebc_vectors.py; the first address is {BASE:#x}",
        "# profile\tbytes\ttext, or ? for an encoding without an instruction",
    ]
    address = BASE
    for data, text in first + second + [(head, "?") for head in unknown]:
        address += len(data)
        lines.append(f"{PROFILE}\t{data.hex()}\t{text if isinstance(text, str) else text(address)}")
    arguments.output.write_text("\n".join(lines) + "\n")
    print(f"{len(read)} answers, {len(read) - len(first)} left out, {len(second)} assembled, {len(unknown)} unknown")


if __name__ == "__main__":
    main()
