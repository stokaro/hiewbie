#!/usr/bin/env python3
"""Generate known-answer vectors for the msp430 plugin.

    scripts/generate_msp430_vectors.py --objdump msp430-objdump \\
        --mspdebug mspdebug --output tests/fixtures/msp430-decode.tsv

The text comes from other disassemblers and not from the hiewbie decoder:

- GNU objdump for the MSP430 (Debian and Ubuntu have it in binutils-msp430)
  gives the text.
- MSPDebug reads the same bytes on its own and has to agree on each
  instruction. A difference that no rule below names stops the script.

The script writes the instructions from the formats that TI's MSP430x5xx and
MSP430x6xx Family User's Guide (SLAU208) has in chapter CPUX, and changes the
notation of the tools: upper case, `$` never, numbers as 0C000h, no suffix for words, the
resolved address for the symbolic mode and for jumps.

Where a tool is wrong, or has no way to show a form, a function says so and
gives the reason. The functions with @rule before `class Objdump`, and the methods
of that class, repair the text of objdump. The functions `mspdebug_...` say how
MSPDebug differs from it. `RESERVED` names each kind of bytes that has no
instruction. The script fails when one of the rules is no longer used.

The guide could only be read in quotes of a web search. The rows of `RESERVED` are
not compared with the tools. Behind an extension word the tools show 20 bits for the
immediate of a word or byte instruction, and `immediate` keeps the 16 bits that the
instruction uses.

The profile msp430 has the same instructions of the 16-bit CPU, and the mark ?
with the full length for those of the CPUX.
"""

import argparse
import collections
import pathlib
import re
import subprocess
import tempfile

BASE = 0x1000
REGISTERS = ["PC", "SP", "SR", "R3"] + [f"R{number}" for number in range(4, 16)]
PC, SP, SR, CG = 0, 1, 2, 3
# Format I by the opcode in bits 15:12, format II by bits 9:7.
DOUBLE = dict(zip("MOV ADD ADDC SUBC SUB CMP DADD BIT BIC BIS XOR AND".split(), range(4, 16)))
SINGLE = dict(zip("RRC SWPB RRA SXT PUSH CALL".split(), range(6)))
JUMPS = "JNZ JZ JNC JC JN JGE JL JMP".split()
ADDRESS = "MOVA CMPA ADDA SUBA".split()
ROTATES = "RRCM RRAM RLAM RRUM".split()
# The constant generator: the As bits and the register of each constant.
CONSTANTS = {0: (0, CG), 1: (1, CG), 2: (2, CG), -1: (3, CG), 4: (2, SR), 8: (3, SR)}
# The sizes of an extended instruction: bit A/L of the extension word and bit
# B/W of the instruction. SWPBX and SXTX have their own for .A.
SIZES = {"": (1, 0), ".B": (1, 1), ".A": (0, 1)}
WIDE_SIZES = {"": (1, 0), ".A": (0, 0)}

RESERVED = {
    "byte form": "SWPB, SXT and CALL have no byte form (10C0, 11C0, 12C0).",
    "reti": "RETI is the word 1300 alone; 1301 to 133F are not assigned.",
    "calla": "13A0 to 13AF and 13C0 to 13FF are not assigned.",
    "constant": "RRA, RRC, SWPB and SXT write their operand, and a constant or an immediate "
    "is no place to write to.",
    "range": "PUSHM and POPM name registers that do not exist.",
    "size": "A/L=0 with B/W=0 is reserved, except for SWPBX and SXTX.",
    "bits": "Bits 5:4 of an extension word, and bits 10:9 of one for registers, are 0.",
    "extension": "No extension word extends this: a jump, an address instruction, CALL, "
    "RETI, CALLA, PUSHM, POPM, another extension word or bytes without an instruction.",
    "cpux": "An instruction of the CPUX, which the 16-bit CPU does not have.",
}
DOCUMENTED = (
    "ADC ADD ADDC AND BIC BIS BIT BR CALL CLR CLRC CLRN CLRZ CMP DADC DADD DEC DECD DINT "
    "EINT INC INCD INV JC JGE JL JMP JN JNC JNZ JZ MOV NOP POP PUSH RET RETI RLA RLC RRA "
    "RRC SBC SETC SETN SETZ SUB SUBC SWPB SXT TST XOR"
).split()
DOCUMENTED_X = (
    "ADCX ADDA ADDCX ADDX ANDX BICX BISX BITX BRA CALLA CLRA CLRX CMPA CMPX DADCX DADDX "
    "DECDA DECDX DECX INCDA INCDX INCX INVX MOVA MOVX POPM POPX PUSHM PUSHX RETA RLAM RLAX "
    "RLCX RRAM RRAX RRCM RRCX RRUM RRUX SBCX SUBA SUBCX SUBX SWPBX SXTX TSTA TSTX XORX"
).split()

used = collections.Counter()


def rule(function):
    """Count the rows that a rule changes."""

    def counted(*arguments):
        result = function(*arguments)
        if result is not None:
            used[function.__name__] += 1
        return result

    counted.__name__ = function.__name__
    rules.append(counted)
    return counted


rules = []


# The instruction formats.


def words(*values):
    return b"".join(value.to_bytes(2, "little") for value in values)


def double(name, source, destination, byte=False):
    """Format I. `source` is (As, register[, word]), `destination` the same with Ad."""
    (mode, register, *first), (target, other, *second) = source, destination
    opcode = DOUBLE[name] << 12 | register << 8 | target << 7 | byte << 6 | mode << 4 | other
    return words(opcode, *first, *second)


def single(name, source, byte=False):
    mode, register, *extra = source
    return words(0x1000 | SINGLE[name] << 7 | byte << 6 | mode << 4 | register, *extra)


def jump(condition, offset):
    return words(0x2000 | condition << 10 | offset & 0x3FF)


def address(source, mode, destination, *extra):
    return words(source << 8 | mode << 4 | destination, *extra)


def rotate(name, count, register, word):
    return address((count - 1) << 2 | ROTATES.index(name), 4 + word, register)


def calla(mode, register, *extra):
    return words(0x1300 | mode << 4 | register, *extra)


def stack(pop, word, count, register):
    """PUSHM has its highest register in the word, POPM its lowest."""
    return words(0x1400 | pop << 9 | word << 8 | (count - 1) << 4 | register)


def for_registers(al, zero=0, by_register=0, count=0):
    """The extension word of an instruction on registers."""
    return words(0x1800 | zero << 8 | by_register << 7 | al << 6 | count)


def for_memory(al, source=0, destination=0):
    """The extension word with bits 19:16 of the two operands."""
    return words(0x1800 | source << 7 | al << 6 | destination)


def extended(name, source, destination, size="", high=(0, 0), repeat=None):
    """An instruction of format I with an extension word. `repeat` is (ZC, #, count)."""
    al, byte = SIZES[size]
    memory = destination[0] or (source[0] and source[1] != CG and source[:2] != (2, SR) and source[:2] != (3, SR))
    prefix = for_memory(al, *high) if memory else for_registers(al, *(repeat or ()))
    return prefix + double(name, source, destination, byte)


def extended_single(name, source, size="", high=0, repeat=None):
    al, byte = (WIDE_SIZES if name in ("SWPB", "SXT") else SIZES)[size]
    memory = source[0] and source[1] != CG and source[:2] != (2, SR) and source[:2] != (3, SR)
    prefix = for_memory(al, 0, high) if memory else for_registers(al, *(repeat or ()))
    return prefix + single(name, source, byte)


# The fields of the bytes, for the notation and for the rules.


def constant(mode, register):
    """The constant of the generator, or None."""
    if register == CG:
        return (0, 1, 2, -1)[mode]
    if register == SR and mode >= 2:
        return (4, 8)[mode - 2]
    return None


def source_mode(mode, register):
    if constant(mode, register) is not None:
        return "cg"
    if mode == 1:
        return {PC: "sym", SR: "abs"}.get(register, "idx")
    if mode == 3 and register == PC:
        return "imm"
    return ("reg", None, "ind", "inc")[mode]


class Code:
    """The fields of one instruction at `at`."""

    def __init__(self, data, at):
        self.data, self.at = data, at
        values = [data[index] | data[index + 1] << 8 for index in range(0, len(data), 2)]
        self.extension = values.pop(0) if 0x1800 <= values[0] < 0x2000 else None
        self.word = values[0]
        self.rest = values[1:]
        self.start = 2 if self.extension is not None else 0
        self.byte = bool(self.word & 0x40)
        # The operand slots in the order of the text.
        self.slots = []
        self.build()

    def slot(self, role, mode, register=None, high=0, value=None):
        item = {"role": role, "mode": mode, "register": register, "value": value, "high": high}
        if mode in ("idx", "sym", "abs", "imm"):
            item["word"] = self.rest[self.taken]
            item["place"] = self.at + self.start + 2 + 2 * self.taken
            self.taken += 1
        self.slots.append(item)

    def build(self):
        word, self.taken = self.word, 0
        first, second = word >> 8 & 15, word & 15
        ext = self.extension or 0
        if word >= 0x4000:
            self.kind = "double"
            mode = word >> 4 & 3
            self.slot("source", source_mode(mode, first), first, ext >> 7 & 15, constant(mode, first))
            if word & 0x80:
                self.slot("destination", {PC: "sym", SR: "abs"}.get(second, "idx"), second, ext & 15)
            else:
                self.slot("destination", "reg", second)
        elif word >= 0x2000:
            self.kind = "jump"
        elif word >= 0x1400:
            self.kind = "stack"
            self.slot("source", "count", value=(word >> 4 & 15) + 1)
            self.slot("destination", "reg", second)
        elif word >= 0x1340:
            self.kind = "calla"
            mode = word >> 4 & 15
            kinds = {4: "reg", 5: "idx", 6: "ind", 7: "inc", 8: "abs", 9: "sym", 11: "imm"}
            kind = kinds.get(mode)
            if kind == "idx" and second == PC:
                kind = "sym"
            if kind is not None:
                register = second if mode < 8 else None
                self.slot("source", kind, register, second if mode >= 8 else 0)
        elif word >= 0x1000:
            self.kind = "single"
            if word < 0x1300:
                mode = word >> 4 & 3
                self.slot("single", source_mode(mode, second), second, ext & 15, constant(mode, second))
        else:
            self.kind = "address"
            mode = word >> 4 & 15
            if mode in (4, 5):
                self.slot("source", "count", value=(word >> 10) + 1)
                self.slot("destination", "reg", second)
            elif mode == 6:
                self.slot("source", "reg", first)
                self.slot("destination", "abs", None, second)
            elif mode == 7:
                self.slot("source", "reg", first)
                self.slot("destination", "sym" if second == PC else "idx", second)
            else:
                kind = {0: "ind", 1: "inc", 2: "abs", 3: "sym" if first == PC else "idx"}.get(mode)
                kind = kind or ("imm" if mode < 12 else "reg")
                self.slot("source", kind, first, first if kind in ("abs", "imm") else 0)
                self.slot("destination", "reg", second)

    @property
    def wide(self):
        """Whether the operands of the extended instruction are 20-bit."""
        return self.extension is not None and not self.on_registers

    @property
    def on_registers(self):
        """Whether the extension word has a repetition: As, and Ad of format I, are 0.
        The operands are registers then, or the constant 0."""
        written = 0xB0 if self.kind == "double" else 0x30
        return self.extension is not None and not self.word & written

    @property
    def suffix(self):
        if self.extension is None:
            return ".B" if self.byte and self.kind in ("double", "single") else ""
        al = self.extension >> 6 & 1
        return {(1, 0): "", (1, 1): ".B", (0, 1): ".A", (0, 0): ".A"}[al, int(self.byte)]

    @property
    def repeat(self):
        """(ZC, by register, count) of an extension word for registers."""
        if not self.on_registers:
            return 0, 0, 0
        return self.extension >> 8 & 1, self.extension >> 7 & 1, self.extension & 15

    def sibling(self, word, *rest):
        """The same instruction with other words."""
        prefix = b"" if self.extension is None else words(self.extension)
        return Code(prefix + words(word, *rest), self.at)


# The notation.


def number(value):
    digits = f"{value:04X}"
    return ("0" if digits[0] in "ABCDEF" else "") + digits + "h"


def operand(item):
    kind, value, register = item[0], item[1], item[2] if len(item) > 2 else None
    if kind == "reg":
        return REGISTERS[value]
    if kind == "ind":
        return "@" + REGISTERS[value]
    if kind == "inc":
        return "@" + REGISTERS[value] + "+"
    if kind in ("cg", "count"):
        return f"#{value}"
    if kind == "imm":
        return "#" + number(value)
    if kind == "abs":
        return "&" + number(value)
    if kind == "addr":
        return number(value)
    # An index, and 16 or 20 bits.
    offset, bits = value
    if offset >= (1 << bits) - 256:
        return f"-{number((1 << bits) - offset)}({REGISTERS[register]})"
    return f"{number(offset)}({REGISTERS[register]})"


class Text:
    def __init__(self, name, suffix="", operands=(), repeat=""):
        self.name, self.suffix, self.repeat = name, suffix, repeat
        self.operands = list(operands)

    def __str__(self):
        shown = ",".join(operand(item) for item in self.operands)
        return f"{self.repeat}{self.name}{self.suffix}" + (f" {shown}" if shown else "")

    def change(self, **changes):
        values = {"name": self.name, "suffix": self.suffix, "operands": self.operands, "repeat": self.repeat}
        return Text(**{**values, **changes})


def register_of(name):
    return REGISTERS.index(name.upper()) if name.upper() in REGISTERS else int(name[1:])


def slots_of(code, name, count):
    """The slot of each operand. An emulated instruction shows one of two."""
    if count == 1 and len(code.slots) == 2:
        return [code.slots[0 if name.startswith("BR") else 1]]
    return code.slots


def immediate(code, slot, value):
    """The number behind #. A word or byte instruction uses 16 bits of it."""
    if slot["mode"] == "cg":
        return ("cg", slot["value"])
    if slot["mode"] == "count":
        return ("count", value)
    twenty = code.kind in ("address", "calla") or (code.extension is not None and code.suffix == ".A")
    return ("imm", value & (0xFFFFF if twenty else 0xFFFF))


def index(code, slot, value):
    bits = 20 if code.wide else 16
    return ("idx", (value & ((1 << bits) - 1), bits), slot["register"])


# GNU objdump.


def run_objdump(program, data, at):
    """The bytes and the text of the first instruction of `data`, or None."""
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "one.bin")
        path.write_bytes(data + bytes(8))
        command = [program, "-D", "-b", "binary", "-m", "msp430", "-M", "msp430x", f"--adjust-vma={at:#x}"]
        output = subprocess.run([*command, str(path)], check=True, capture_output=True, text=True).stdout
    size, body = 0, ""
    for line in output.splitlines():
        row = re.match(r"\s*([0-9a-f]+):\t((?:[0-9a-f]{2} )*)\s*(.*)$", line)
        if not row:
            continue
        if int(row[1], 16) == at:
            size, body = len(row[2].split()), row[3]
        elif size and not row[3] and int(row[1], 16) == at + size:
            size += len(row[2].split())
        elif size:
            break
    return (size, body) if body else None


def parse_objdump(code, body):
    body, _, comment = body.partition(";")
    found = re.match(r"(?:(rpt \S+) \{ )?(\S+)\s*(.*)$", " ".join(body.split()))
    repeat, mnemonic, rest = found[1], found[2], found[3]
    name, _, suffix = mnemonic.upper().partition(".")
    if name == "":
        raise SystemExit(f"{code.data.hex()}: objdump has {body}")
    if repeat:
        times = repeat.split()[1]
        repeat = f"RPT {times if times.startswith('#') else REGISTERS[register_of(times)]} {{ "
    repeat = repeat or ""
    suffix = {"": "", "W": "", "B": ".B", "A": ".A"}.get(suffix, "." + suffix)
    tokens = [token.strip() for token in rest.split(",") if token.strip()]
    targets = [int(value, 16) for value in re.findall(r"(?:PC rel\. abs addr|PC rel\.|abs) 0x([0-9a-f]+)", comment)]
    mask = 0xFFFFF if code.wide or code.kind in ("address", "calla") else 0xFFFF
    operands = []
    for place, token in enumerate(tokens):
        slot = slots_of(code, name, len(tokens))
        slot = slot[place] if place < len(slot) else None
        if token.startswith("$"):
            operands.append(("addr", targets.pop(0) & mask))
        elif found := re.fullmatch(r"r(\d+)", token):
            operands.append(("reg", int(found[1])))
        elif found := re.fullmatch(r"@r(\d+)(\+?)", token):
            operands.append(("inc" if found[2] else "ind", int(found[1])))
        elif found := re.fullmatch(r"#(-?\w+)", token):
            operands.append(immediate(code, slot, int(found[1], 0)))
        elif found := re.fullmatch(r"&(\w+)", token):
            operands.append(("abs", int(found[1], 0) & mask))
        elif slot and slot["mode"] == "sym":
            operands.append(("addr", targets.pop(0) & mask if targets else None))
        elif found := re.fullmatch(r"(-?\d+)\((?:r\d+|PC)\)", token):
            operands.append(index(code, slot, int(found[1])))
        else:
            raise SystemExit(f"{code.data.hex()}: objdump has the operand {token}")
    return Text(name, suffix, operands, repeat)


# Where objdump differs from SLAU208. Each takes the fields and the text, and
# returns the text of the guide or None.


@rule
def jump_to_minus_512(code, text):
    """objdump shows the jump with the offset -512 as data. The format of the
    jumps gives the target: PC + 2 + 2 * offset."""
    if code.kind == "jump" and code.word & 0x3FF == 0x200:
        return Text(JUMPS[code.word >> 10 & 7], "", [("addr", code.at + 2 - 1024)])
    return None


@rule
def word_of_zeros(code, text):
    """objdump calls the word 0000 `beq`. It is MOVA @PC,PC, and MOVA to PC is BRA."""
    if code.data == words(0):
        return Text("BRA", "", [("ind", PC)])
    return None


@rule
def symbolic_without_a_target(code, text):
    """objdump gives no address for some symbolic operands with the index 0. The
    address is then that of the word."""
    operands = list(text.operands)
    for place, slot in enumerate(slots_of(code, text.name, len(operands))[: len(operands)]):
        if operands[place] == ("addr", None) and slot["word"] == 0 and slot["high"] == 0:
            operands[place] = ("addr", slot["place"])
    return text.change(operands=operands) if operands != text.operands else None


@rule
def twenty_bits_of_a_written_operand(code, text):
    """objdump extends the sign of the low word of a destination, and of the
    operand of format II, over bits 19:16, which the extension word gives."""
    if not code.wide or len(text.operands) == 0:
        return None
    operands, changed = list(text.operands), False
    for place, slot in enumerate(slots_of(code, text.name, len(operands))[: len(operands)]):
        if slot["role"] == "source" or "word" not in slot or slot["word"] < 0x8000:
            continue
        value = slot["high"] << 16 | slot["word"]
        if slot["mode"] == "idx":
            new = index(code, slot, value)
        elif slot["mode"] == "abs":
            new = ("abs", value)
        elif slot["mode"] == "imm":
            new = immediate(code, slot, value)
        else:
            new = ("addr", slot["place"] + value & 0xFFFFF)
        changed |= new != operands[place]
        operands[place] = new
    return text.change(operands=operands) if changed else None


@rule
def symbolic_calla(code, text):
    """objdump extends the sign of the low word of CALLA with a 20-bit distance
    from PC. The distance is the 20 bits, from the address of the word."""
    if code.kind != "calla" or code.word >> 4 & 15 != 9:
        return None
    slot = code.slots[0]
    target = ("addr", slot["place"] + (slot["high"] << 16 | slot["word"]) & 0xFFFFF)
    return text.change(operands=[target]) if text.operands != [target] else None


@rule
def repeated_constant(code, text):
    """objdump and GNU as repeat an instruction with a constant from As=01, 10 or 11.
    MSPDebug has a repetition only for As=00, the register mode, and an MSP430F5359
    ran such an instruction once: https://e2e.ti.com/support/microcontrollers/
    msp-low-power-microcontrollers-group/msp430/f/
    msp-low-power-microcontroller-forum/758996/"""
    if text.repeat and not code.on_registers:
        return text.change(repeat="")
    return None


@rule
def zero_carry(code, text):
    """objdump drops the bit ZC of the extension word. The repetition is then
    RPTZ, once as well. RRC has the name RRUX instead."""
    zero, by_register, count = code.repeat
    if not zero or text.name == "RRUX":
        return None
    times = REGISTERS[count] if by_register else f"#{count + 1}"
    return text.change(repeat=f"RPTZ {times} {{ ")


@rule
def address_emulations(code, text):
    """objdump does not have all of BRA, CLRA, TSTA, INCDA and DECDA. MOVA to PC
    is BRA with any source. R3 as the source is the constant 2 for ADDA and SUBA,
    and 0 for MOVA and CMPA: the assembler of mspgcc writes INCDA and the others
    so, and an MSP430FR5969 adds 2. objdump shows the register: https://e2e.ti.com/
    support/microcontrollers/msp-low-power-microcontrollers-group/msp430/f/
    msp-low-power-microcontroller-forum/1489338/"""
    if code.kind != "address" or len(text.operands) != 2:
        return None
    source, destination = text.operands
    if text.name == "MOVA" and destination == ("reg", PC):
        return text.change(name="BRA", operands=[source])
    names = {("MOVA", 0): "CLRA", ("CMPA", 0): "TSTA", ("ADDA", 2): "INCDA", ("SUBA", 2): "DECDA"}
    value = source[1] if source[0] == "imm" else None
    if source == ("reg", CG):
        value = 2 if text.name in ("ADDA", "SUBA") else 0
    if (text.name, value) in names:
        return text.change(name=names[text.name, value], operands=[destination])
    return None


@rule
def clear_test_and_invert(code, text):
    """objdump has no TST, and it keeps the constant of MOV #0 to memory and of
    XOR #-1 to memory or with .B. These are CLR and INV."""
    names = {("MOV", 0): "CLR", ("CMP", 0): "TST", ("XOR", -1): "INV"}
    extension = "X" if code.extension is not None else ""
    name = text.name.removesuffix(extension)
    if len(text.operands) != 2 or text.operands[0][0] != "cg" or (name, text.operands[0][1]) not in names:
        return None
    return text.change(name=names[name, text.operands[0][1]] + extension, operands=text.operands[1:])


@rule
def branch_before_clear(code, text):
    """MOV #0,PC is BR #0 and not CLR PC: BR takes every source."""
    if text.name == "CLR" and not text.suffix and text.operands == [("reg", PC)]:
        return Text("BR", "", [("cg", 0)])
    return None


@rule
def no_byte_branch(code, text):
    """BR is a word instruction. objdump shows MOV.B to PC as BR."""
    if text.name == "BR" and code.byte:
        return Text("MOV", ".B", [*text.operands, ("reg", PC)])
    return None


@rule
def no_extended_emulations_of_these(code, text):
    """SLAU208 has no RETX, NOPX, and no extended CLRC, CLRN, CLRZ, SETC,
    SETN, SETZ, DINT or EINT. MOVX #0 is CLRX and MOVX @SP+ is POPX."""
    flags = {"CLRCX": ("BICX", 1), "CLRZX": ("BICX", 2), "CLRNX": ("BICX", 4), "DINTX": ("BICX", 8),
             "SETCX": ("BISX", 1), "SETZX": ("BISX", 2), "SETNX": ("BISX", 4), "EINTX": ("BISX", 8)}
    if text.name == "NOPX":
        return text.change(name="CLRX", suffix=code.suffix, operands=[("reg", CG)])
    if text.name == "RETX":
        return text.change(name="POPX", suffix=code.suffix, operands=[("reg", PC)])
    if text.name in flags:
        name, value = flags[text.name]
        return text.change(name=name, suffix=code.suffix, operands=[("cg", value), ("reg", SR)])
    return None


class Objdump:
    """The text of objdump with the rules above."""

    def __init__(self, program):
        self.program, self.cache = program, {}

    def run(self, data, at):
        if (data, at) not in self.cache:
            self.cache[data, at] = run_objdump(self.program, data, at)
        return self.cache[data, at]

    def text(self, code):
        # The first rules give a text where objdump has none.
        given = jump_to_minus_512(code, None) or word_of_zeros(code, None)
        if given:
            return given
        found = self.run(code.data, code.at)
        if found is None:
            return self.register_three(code)
        size, body = found
        if size != len(code.data):
            wrong = self.two_memory_operands(code)
            if wrong:
                return wrong
            raise SystemExit(f"{code.data.hex()}: objdump reads {size} bytes: {body}")
        if body.startswith("brx"):
            return self.no_extended_branch(code)
        text = parse_objdump(code, body)
        for repair in (symbolic_without_a_target, twenty_bits_of_a_written_operand, symbolic_calla,
                       repeated_constant, zero_carry, address_emulations, no_extended_emulations_of_these,
                       clear_test_and_invert, branch_before_clear, no_byte_branch):
            text = repair(code, text) or text
        return self.two_memory_operands(code, text) or text

    def register_three(self, code):
        """objdump stops without a word at some destinations R3. The same bytes
        with another destination give the text."""
        if code.kind == "double" and not code.word & 0x80 and code.word & 15 == CG:
            register = 7 if code.word >> 8 & 15 == 6 else 6
            other = code.sibling(code.word & ~15 | register, *code.rest)
            text = self.text(other)
            if text.operands[-1:] == [("reg", register)]:
                used["register_three"] += 1
                return text.change(operands=[*text.operands[:-1], ("reg", CG)])
        raise SystemExit(f"{code.data.hex()}: objdump has no text")

    def no_extended_branch(self, code):
        """SLAU208 has no BRX, and objdump shows it without bits 19:16 of the
        source. MOVX of the same source to a register shows them."""
        if code.kind != "double" or code.word & 0x8F != PC:
            raise SystemExit(f"{code.data.hex()}: objdump has BRX")
        register = 7 if code.word >> 8 & 15 == 6 else 6
        text = self.text(code.sibling(code.word | register, *code.rest))
        if text.operands[-1:] != [("reg", register)]:
            raise SystemExit(f"{code.data.hex()}: no text in place of BRX")
        used["no_extended_branch"] += 1
        return text.change(operands=[*text.operands[:-1], ("reg", PC)])

    def two_memory_operands(self, code, text=None):
        """objdump shows ADD and ADDC between two places in memory as RLA and RLC
        with the first operand, without a comparison of the two. MOV with the
        same operands shows both. It also reads ADDC #1,X(R3) as 6 bytes."""
        if code.kind != "double" or not code.word & 0x80:
            return None
        source = code.slots[0]["mode"]
        if source == "cg" and code.word & 15 == CG and code.word >> 12 != DOUBLE["MOV"]:
            if text is not None:
                return None
            other = code.sibling(code.word & ~15 | 7, *code.rest)
            shown = self.text(other)
            last = shown.operands[-1]
            used["two_memory_operands"] += 1
            return shown.change(operands=[*shown.operands[:-1], ("idx", last[1], CG)])
        if source not in ("idx", "sym", "abs") or code.word >> 12 not in (DOUBLE["ADD"], DOUBLE["ADDC"]):
            return None
        other = self.text(code.sibling(code.word & 0x0FFF | DOUBLE["MOV"] << 12, *code.rest))
        first, second = other.operands
        name = "ADD" if code.word >> 12 == DOUBLE["ADD"] else "ADDC"
        extension = "X" if code.extension is not None else ""
        repeat = text.repeat if text else ""
        if operand(first) == operand(second):
            shift = "RLA" if name == "ADD" else "RLC"
            result = Text(shift + extension, code.suffix, [first], repeat)
        else:
            result = Text(name + extension, code.suffix, [first, second], repeat)
        if text is not None and str(result) == str(text):
            return None
        used["two_memory_operands"] += 1
        return result


# MSPDebug.


def run_mspdebug(program, items):
    """The bytes and the text of each (address, data) in one image from BASE."""
    image = bytearray()
    for at, data in items:
        image += bytes(at - BASE - len(image)) + data
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "code.bin")
        path.write_bytes(image)
        commands = [f"load_raw {path} {BASE:#x}"] + [f"dis {at:#x} {len(data):#x}" for at, data in items]
        output = subprocess.run([program, "-q", "sim", *commands], check=True, capture_output=True, text=True).stdout
    found = collections.defaultdict(list)
    for line in output.splitlines():
        row = re.match(r" {4}([0-9a-f]{5}): ((?:[0-9a-f]{2} )+)\s*(.*)$", line)
        if row:
            found[int(row[1], 16)].append((bytes.fromhex(row[2]), row[3]))
    result = []
    for at, data in items:
        lines = found.get(at, [])
        # One line with all the bytes, or MSPDebug has no instruction there.
        whole = len(lines) == 1 and lines[0][0] == data and lines[0][1]
        result.append(" ".join(lines[0][1].split()) if whole else None)
    return result


def parse_mspdebug(code, body):
    repeat = ""
    if found := re.search(r" \[repeat (\w+)\]$", body):
        repeat = f"RPT {'#' if found[1].isdigit() else ''}{found[1]} {{ "
        body = body[: found.start()]
    mnemonic, _, rest = body.partition(" ")
    name, _, suffix = mnemonic.partition(".")
    suffix = f".{suffix}" if suffix and suffix != "W" else ""
    tokens = [token.strip() for token in rest.split(",") if token.strip()]
    operands = []
    for place, token in enumerate(tokens):
        slot = slots_of(code, name, len(tokens))
        slot = slot[place] if place < len(slot) else {"mode": None, "register": None}
        if token in REGISTERS:
            operands.append(("reg", register_of(token)))
        elif found := re.fullmatch(r"@(\w+)(\+?)", token):
            operands.append(("inc" if found[2] else "ind", register_of(found[1])))
        elif found := re.fullmatch(r"#0x([0-9a-f]+)", token):
            value = int(found[1], 16)
            if code.kind == "stack" or slot["mode"] == "count":
                operands.append(("count", value))
            elif slot["mode"] == "cg" and value in (slot["value"], 0xFF, 0xFFFF, 0xFFFFF):
                operands.append(("cg", slot["value"]))
            elif slot["mode"] is None:
                operands.append(("imm", value))
            else:
                operands.append(immediate(code, slot, value))
        elif found := re.fullmatch(r"&0x([0-9a-f]+)", token):
            operands.append(("abs", int(found[1], 16)))
        elif found := re.fullmatch(r"0x([0-9a-f]+)\((\w+)\)", token):
            bits = 20 if code.wide else 16
            operands.append(("idx", (int(found[1], 16), bits), register_of(found[2])))
        elif found := re.fullmatch(r"0x([0-9a-f]+)", token):
            operands.append(("addr", int(found[1], 16)))
        else:
            raise SystemExit(f"{code.data.hex()}: MSPDebug has {body}")
    return Text(name, suffix, operands, repeat)


# Where MSPDebug differs. Each takes the fields, the text of MSPDebug and the
# text of objdump, and returns the text of MSPDebug without the difference, or
# None. What a rule does not name is still compared.


@rule
def mspdebug_calla_suffix(code, text, expected):
    """CALLA has no suffix in SLAU208."""
    if text.name == "CALLA" and text.suffix:
        return text.change(suffix="")
    return None


@rule
def mspdebug_byte_suffix(code, text, expected):
    """MSPDebug drops .B of format II, with and without an extension word."""
    if code.kind == "single" and code.byte and expected.suffix == ".B" and not text.suffix:
        return text.change(suffix=".B")
    return None


@rule
def mspdebug_extended_suffix(code, text, expected):
    """MSPDebug has no name for the size .A of an extended format II."""
    format_two = code.extension is not None and code.slots and code.slots[0]["role"] == "single"
    if format_two and text.suffix in (".?", "") and expected.suffix == ".A" and not code.extension & 0x40:
        return text.change(suffix=".A")
    return None


@rule
def mspdebug_low_byte(code, text, expected):
    """MSPDebug shows only the low byte of an immediate word of a .B instruction."""
    operands = list(text.operands)
    if code.suffix != ".B":
        return None
    for place, (got, wanted) in enumerate(zip(operands, expected.operands)):
        if got[0] == wanted[0] == "imm" and got[1] != wanted[1] and got[1] == wanted[1] & 0xFF:
            operands[place] = wanted
            return text.change(operands=operands)
    return None


@rule
def mspdebug_symbolic_format_two(code, text, expected):
    """MSPDebug adds 2 to the symbolic address of format II."""
    if code.kind != "single" or not code.slots or code.slots[0]["mode"] != "sym":
        return None
    if text.operands[0][0] == "addr":
        value = text.operands[0][1] - 2 & (0xFFFFF if code.wide else 0xFFFF)
        if ("addr", value) == expected.operands[0]:
            return text.change(operands=[("addr", value)])
    return None


@rule
def mspdebug_unresolved_index(code, text, expected):
    """MSPDebug shows the symbolic mode of the address instructions and of CALLA
    as an index of PC, or as the 20 bits of the word and the extension."""
    operands, changed = list(text.operands), False
    if code.kind not in ("address", "calla") or len(text.operands) != len(expected.operands):
        return None
    for place, slot in enumerate(slots_of(code, expected.name, len(operands))[: len(operands)]):
        if slot["mode"] != "sym":
            continue
        got = operands[place]
        if got[0] == "idx" and got[2] == PC and got[1][0] == slot["word"]:
            distance = slot["word"] - (slot["word"] >> 15 << 16)
        elif got == ("addr", slot["high"] << 16 | slot["word"]):
            distance = slot["high"] << 16 | slot["word"]
        else:
            continue
        operands[place] = ("addr", slot["place"] + distance & 0xFFFFF)
        changed = True
    return text.change(operands=operands) if changed else None


@rule
def mspdebug_lowest_register(code, text, expected):
    """POPM names the highest register. MSPDebug names the lowest."""
    if text.name == "POPM" and text.operands[0][1] > 1:
        count, register = text.operands[0][1], text.operands[1][1]
        return text.change(operands=[text.operands[0], ("reg", register + count - 1)])
    return None


@rule
def mspdebug_address_names(code, text, expected):
    """MSPDebug writes CLRA as CLRX.A, and the others with .A. It calls
    MOVA @SP+ POPX.A."""
    if code.kind == "address" and text.suffix == ".A" and text.name == "POPX":
        return text.change(name="MOVA", suffix="", operands=[("inc", SP), *text.operands])
    if code.kind == "address" and text.suffix == ".A" and text.name in ("CLRX", "TSTA", "INCDA", "DECDA"):
        return text.change(name={"CLRX": "CLRA"}.get(text.name, text.name), suffix="")
    return None


@rule
def mspdebug_address_constant(code, text, expected):
    """MSPDebug reads R2 and R3, and bits 19:16 of an address that are 3, as the
    constant generator in the address instructions and CALLA. They name the
    registers there, and R3 in ADDA and SUBA is 2, where MSPDebug has 0. Only the
    other operand is compared."""
    if code.kind not in ("address", "calla") or not code.slots:
        return None
    first = code.slots[0]
    registers = first["register"] in (SR, CG) and first["mode"] in ("reg", "ind", "inc", "idx")
    high = first["mode"] == "abs" and first["high"] == CG
    if not (registers or high) or str(text) == str(expected):
        return None
    other = len(expected.operands) > 1 or expected.name in ("INCDA", "DECDA")
    if other and text.operands and text.operands[-1] != expected.operands[-1]:
        return None
    return expected


# The emulated instructions of one operand: the instruction and the constant.
EMULATED = {"ADC": ("ADDC", 0), "DADC": ("DADD", 0), "SBC": ("SUBC", 0), "CLR": ("MOV", 0),
            "TST": ("CMP", 0), "INC": ("ADD", 1), "INCD": ("ADD", 2), "DEC": ("SUB", 1), "DECD": ("SUB", 2),
            "INV": ("XOR", -1)}
FLAGS = {"CLRC": ("BIC", 1), "CLRZ": ("BIC", 2), "CLRN": ("BIC", 4), "DINT": ("BIC", 8),
         "SETC": ("BIS", 1), "SETZ": ("BIS", 2), "SETN": ("BIS", 4), "EINT": ("BIS", 8)}


def meaning(code, text):
    """The instruction without the names of the emulated instructions."""
    name, operands = text.name, list(text.operands)
    if name == "SECX":
        name = "SBCX"
    extension = "X" if name.endswith("X") and name != "SXTX" else ""
    stem = name[: len(name) - len(extension)]
    if stem in EMULATED:
        stem, value = EMULATED[stem]
        operands = [("cg", value), *operands]
    elif stem in FLAGS:
        stem, value = FLAGS[stem]
        operands = [("cg", value), ("reg", SR)]
    elif stem == "NOP":
        stem, operands = "MOV", [("cg", 0), ("reg", CG)]
    elif stem in ("RET", "POP"):
        stem, operands = "MOV", [("inc", SP), *(operands or [("reg", PC)])]
    elif stem == "BR":
        stem, operands = "MOV", [*operands, ("reg", PC)]
    width = {".B": 0xFF, ".A": 0xFFFFF}.get(text.suffix, 0xFFFF)
    operands = [("constant", item[1] & width) if item[0] in ("cg", "imm") else item for item in operands]
    return text.repeat, stem + extension, text.suffix, operands


@rule
def mspdebug_other_names(code, text, expected):
    """MSPDebug chooses emulated names in its own way: for immediate words as
    well as for constants, for bytes of BR, RET, NOP and the status bits, not for
    every extended instruction, and SECX for SBCX. The instruction without the
    names has to be the same."""
    if code.kind != "double" or str(text) == str(expected):
        return None
    if meaning(code, text) != meaning(code, expected):
        return None
    immediate_word = code.slots[0]["mode"] == "imm"
    byte_name = code.suffix == ".B" and text.name in ("NOP", "BR", "RET", *FLAGS)
    if immediate_word or byte_name or code.extension is not None:
        return expected
    return None


@rule
def mspdebug_no_zero_carry(code, text, expected):
    """MSPDebug has no instruction for an extension word with ZC, except for
    RRC. It reads the same instruction without ZC, and the two have to agree on
    everything but the repetition, which is that of the rule zero_carry."""
    if text is None and code.repeat[0]:
        other = Code(words(code.extension & ~0x100, code.word, *code.rest), code.at)
        once = "RPTZ #1 { "
        repeat = "" if expected.repeat == once else expected.repeat.replace("RPTZ", "RPT")
        return other, expected.change(repeat=repeat)
    return None


def check(programs, code, text, expected):
    """Compare the text of MSPDebug with `expected`."""
    if without := mspdebug_no_zero_carry(code, text, expected):
        other, expected = without
        return check(programs, other, run_mspdebug(programs, [(other.at, other.data)])[0], expected)
    if text is None:
        raise SystemExit(f"{code.data.hex()}: objdump has {expected}, and MSPDebug nothing")
    got = parse_mspdebug(code, text)
    got = mspdebug_symbolic_by_an_index(programs, code, got, expected) or got
    for repair in rules:
        if repair.__name__.startswith("mspdebug_") and repair is not mspdebug_no_zero_carry:
            got = repair(code, got, expected) or got
    if str(got) != str(expected):
        raise SystemExit(f"{code.at:05x} {code.data.hex()}: objdump has {expected}, and MSPDebug {text} ({got})")


def mspdebug_symbolic_by_an_index(programs, code, text, expected):
    """MSPDebug and the 20 bits of a symbolic address of an extended instruction:
    the sum is wrong from 8000h on. The same word as an index of R5 shows the
    20 bits, and the address is that of the word with them."""
    if not code.wide or code.kind not in ("double", "single") or len(text.operands) != len(expected.operands):
        return None
    operands, changed = list(text.operands), False
    for place, slot in enumerate(slots_of(code, expected.name, len(operands))[: len(operands)]):
        if slot["mode"] != "sym" or slot["word"] < 0x8000:
            continue
        shift = 8 if slot["role"] == "source" else 0
        other = code.sibling(code.word | 5 << shift, *code.rest)
        shown = run_mspdebug(programs, [(other.at, other.data)])[0]
        indexes = re.findall(r"0x([0-9a-f]+)\(R5\)", shown or "")
        if len(indexes) != 1:
            continue
        operands[place] = ("addr", slot["place"] + int(indexes[0], 16) & 0xFFFFF)
        changed |= operands[place] != text.operands[place]
    if not changed:
        return None
    used["mspdebug_symbolic_by_an_index"] += 1
    return text.change(operands=operands)


# The instructions of the table. Each is bytes, or (bytes, a key of RESERVED).


def sources():
    """Each source operand: register, constant generator, memory and immediate."""
    yield from [(0, 4), (0, 15), (0, PC), (0, SP), (0, SR)]
    yield from [CONSTANTS[value] for value in (0, 1, 2, 4, 8, -1)]
    yield from [(1, 4, 0x0002), (1, SP, 0xFFFE), (1, PC, 0x0010), (1, SR, 0x0200)]
    yield from [(2, 5), (2, PC), (2, SP), (3, 5), (3, SP), (3, PC, 0x1234)]


TO_REGISTERS = [(0, 6), (0, PC), (0, SP), (0, SR), (0, CG), (0, 15)]
TO_MEMORY = [(1, 7, 0x0004), (1, PC, 0x0020), (1, SR, 0x0202), (1, SP, 0xFF00), (1, CG, 0x0006)]
# One of each kind, for the emulated instructions.
PLACES = [(0, 5), (0, PC), (0, SP), (0, SR), (0, CG), (0, 15), (1, 5, 0x0002), (1, PC, 0x0100), (1, SR, 0x0200)]


def base_instructions():
    """The instructions of the 16-bit CPU, which both profiles have."""
    turn = 0
    for name in DOUBLE:
        for byte in (False, True):
            for source in sources():
                for places in (TO_REGISTERS, TO_MEMORY):
                    turn += 1
                    yield double(name, source, places[turn % len(places)], byte)
    # The emulated instructions on every kind of destination.
    emulations = [("ADDC", 0), ("MOV", 0), ("DADD", 0), ("SUB", 1), ("SUB", 2), ("ADD", 1), ("ADD", 2),
                  ("XOR", -1), ("SUBC", 0), ("CMP", 0)]
    for name, value in emulations:
        for byte in (False, True):
            for place in PLACES:
                yield double(name, CONSTANTS[value], place, byte)
    for byte in (False, True):
        for place in PLACES:
            yield double("MOV", (3, SP), place, byte)  # POP and RET
        for source in sources():
            yield double("MOV", source, (0, PC), byte)  # BR
        yield double("MOV", CONSTANTS[0], (0, CG), byte)  # NOP
        for name in ("BIC", "BIS"):
            for value in (1, 2, 4, 8, -1, 0):
                yield double(name, CONSTANTS[value], (0, SR), byte)
                yield double(name, CONSTANTS[value], (0, 5), byte)
        # RLA and RLC are one operand twice. The symbolic word of the same
        # address is 2 less in the destination.
        for name in ("ADD", "ADDC"):
            for register in (4, 15, PC, SP, SR):
                yield double(name, (0, register), (0, register), byte)
            yield double(name, (0, 4), (0, 5), byte)
            for source, destination in [
                ((1, 5, 0x0004), (1, 5, 0x0004)), ((1, 5, 0x0004), (1, 5, 0x0002)),
                ((1, 5, 0x0004), (1, 6, 0x0004)), ((1, SR, 0x0200), (1, SR, 0x0200)),
                ((1, SR, 0x0200), (1, SR, 0x0202)), ((1, SR, 0xFFFE), (1, SR, 0xFFFE)),
                ((1, PC, 0x0010), (1, PC, 0x000E)), ((1, PC, 0x0010), (1, PC, 0x0010)),
                ((1, PC, 0x0010), (1, 5, 0x0010)),
                ((1, 5, 0x0200), (1, SR, 0x0200)), ((2, 5), (1, 5, 0x0000)), ((3, 5), (1, 5, 0x0000)),
                ((0, 5), (1, 5, 0x0000)), (CONSTANTS[1], (1, 5, 0x0001)),
            ]:
                yield double(name, source, destination, byte)
        # A constant from a word of the instruction is no emulated instruction.
        for name, value, place in [
            ("ADDC", 0, (0, 5)), ("MOV", 0, (0, 5)), ("MOV", 0, (0, CG)), ("DADD", 0, (0, 5)), ("SUB", 1, (0, 5)),
            ("SUB", 2, (0, 5)), ("ADD", 1, (0, 5)), ("ADD", 2, (0, 5)), ("XOR", 0xFFFF, (0, 5)), ("SUBC", 0, (0, 5)),
            ("CMP", 0, (0, 5)), ("BIC", 1, (0, SR)), ("BIC", 8, (0, SR)), ("BIS", 1, (0, SR)), ("BIS", 8, (0, SR)),
        ]:
            yield double(name, (3, PC, value), place, byte)
        for value in (0x0000, 0x0008, 0x00A0, 0x7FFF, 0x8000, 0xABCD, 0xC000, 0xFFFF, 0x12FF):
            yield double("MOV", (3, PC, value), (0, 5), byte)
        # Both sides of the indexes that show as negative.
        for value in (0x0000, 0x00FF, 0x0100, 0x7FFF, 0x8000, 0xC000, 0xFEFF, 0xFF00, 0xFFFF):
            yield double("MOV", (1, 5, value), (0, 6), byte)
            yield double("MOV", (0, 6), (1, 5, value), byte)
            yield double("CMP", (1, SR, value), (1, SR, value ^ 2), byte)
        # Symbolic addresses wrap at 64 KiB.
        for value in (0x0000, 0x0100, 0x7FFE, 0x8000, 0xC000, 0xF000, 0xFFFE):
            yield double("MOV", (1, PC, value), (0, 6), byte)
            yield double("MOV", (0, 6), (1, PC, value), byte)
            yield double("MOV", (1, PC, value), (1, PC, value), byte)
    yield from format_two()
    for condition in range(8):
        for offset in (0, 1, -1, -2, 3, 255, 511, -256, -511, -512):
            yield jump(condition, offset)


def format_two():
    memory = [(1, 5, 0x0004), (1, SP, 0xFFFE), (1, PC, 0x0010), (1, PC, 0xF000), (1, SR, 0x0200), (2, 5), (2, SP),
              (2, PC), (3, 5), (3, SP)]
    registers = [(0, 5), (0, 15), (0, PC), (0, SP), (0, SR)]
    for name in SINGLE:
        for byte in (False, True) if name in ("RRC", "RRA", "PUSH") else (False,):
            for source in registers + memory:
                yield single(name, source, byte)
            constants = [CONSTANTS[value] for value in (0, 1, 2, 4, 8, -1)]
            for source in constants:
                data = single(name, source, byte)
                yield data if name in ("PUSH", "CALL") else (data, "constant")
            for value in (0x1234, 0xC000):
                if name in ("PUSH", "CALL"):
                    yield single(name, (3, PC, value), byte)
            if name not in ("PUSH", "CALL"):
                # The word behind it is the next instruction, NOP.
                yield single(name, (3, PC), byte), "constant"
                yield words(0x4303)
    yield words(0x1300)
    for word in (0x10C0, 0x10C4, 0x10FF, 0x11C0, 0x11C5, 0x11FF, 0x12C0, 0x12C5, 0x12FF):
        yield words(word), "byte form"
    for word in (0x1301, 0x1304, 0x1310, 0x1330, 0x133F):
        yield words(word), "reti"
    for word in (0x13A0, 0x13A5, 0x13AF, 0x13C0, 0x13C4, 0x13FF):
        yield words(word), "calla"


def address_instructions():
    some = [PC, SP, SR, CG, 4, 15]
    for mode in (0, 1):
        for source in some:
            for destination in (PC, SP, 4, 15):
                yield address(source, mode, destination)
    for high in (0, 1, 2, CG, 5, 15):
        for value in (0x0000, 0x0200, 0x2345, 0x8000, 0xFFFE):
            yield address(high, 2, 4, value)
            yield address(4, 6, high, value)
        yield address(high, 2, PC, 0x2345)
    for source in (PC, SP, 4, 15):
        yield address(source, 6, 2, 0x2345)
    indexes = (0x0000, 0x0010, 0x7FFE, 0x8000, 0xFEFF, 0xFF00, 0xFFF0)
    for register in [*some, 5]:
        for value in indexes:
            yield address(register, 3, 4, value)
            yield address(4, 7, register, value)
        yield address(register, 3, PC, 0x0010)
    for operation in range(4):
        for destination in (PC, SP, 4, 15):
            for value in (0, 1, 2, 4, 8, 0x2345, 0xFFFF):
                yield address(0, 8 + operation, destination, value)
            for high in (1, 5, 15):
                yield address(high, 8 + operation, destination, 0x8000)
        for source in some:
            for destination in (PC, SP, 4, 15):
                yield address(source, 12 + operation, destination)
    for name in ROTATES:
        for word in (0, 1):
            for count in (1, 2, 3, 4):
                for register in (4, 5 + count, 15):
                    yield rotate(name, count, register, word)


def calls():
    for register in range(16):
        yield calla(4, register)
    for register in (PC, SP, SR, CG, 4, 15):
        for value in (0x0000, 0x0010, 0x7FFE, 0x8000, 0xFEFF, 0xFF00, 0xFFFE):
            yield calla(5, register, value)
        yield calla(6, register)
        yield calla(7, register)
    for high in (0, 1, 2, 5, 7, 8, 15):
        for value in (0x0000, 0x0010, 0x0200, 0x7FFF, 0x8000, 0xFFF0, 0xFFFF):
            for mode in (8, 9, 11):
                yield calla(mode, high, value)


def stacks():
    for word in (0, 1):
        for count in (1, 2, 3, 4, 8, 15, 16):
            for highest in sorted({count - 1, min(count + 4, 15), 15}):
                yield stack(0, word, count, highest)
                yield stack(1, word, count, highest - count + 1)
        for count in (2, 8, 16):
            yield stack(0, word, count, count - 2), "range"
            yield stack(1, word, count, 17 - count), "range"


def extended_double():
    """Every instruction of format I, in every size and mode."""
    turn = 0
    for name in DOUBLE:
        for size in SIZES:
            turn += 1
            high = (turn % 15 + 1, (turn * 7) % 16)
            yield extended(name, (0, 5), (0, 6), size)
            yield extended(name, (1, 5, 0x0004), (0, 6), size, high)
            yield extended(name, (0, 5), (1, 7, 0x0002), size, high)
            yield extended(name, (1, SR, 0x2345), (1, SR, 0x789A), size, high)
            yield extended(name, (1, PC, 0x0100), (1, PC, 0x0200), size, high)
            yield extended(name, (3, PC, 0x2345), (0, 8), size, high)
            yield extended(name, (2, 5), (0, 9), size)
            yield extended(name, (3, 5), (1, 10, 0xFFFE), size, (0, 15))
            yield extended(name, CONSTANTS[(1, 2, 4, 8, -1)[turn % 5]], (1, 4, 0x0006), size, (0, turn % 3))
            yield extended(name, CONSTANTS[(4, 8, -1, 1, 2)[turn % 5]], (0, 11), size)
            yield extended(name, (0, 12), (0, CG), size)


# Bits 19:16 and the low word of 20-bit values around the limits.
LIMITS = (0x00000, 0x000FF, 0x08000, 0x0FF00, 0x0FFFF, 0x10000, 0x18000, 0x7FFFF, 0x80000, 0xF8000, 0xFFEFF, 0xFFF00,
          0xFFFF0, 0xFFFFF)


def extended_values():
    for value in LIMITS:
        high, low = value >> 16, value & 0xFFFF
        for size in SIZES:
            yield extended("MOV", (1, 5, low), (0, 6), size, (high, 0))
            yield extended("MOV", (0, 6), (1, 5, low), size, (0, high))
            yield extended("MOV", (3, PC, low), (0, 6), size, (high, 0))
            yield extended("MOV", (1, SR, low), (0, 6), size, (high, 0))
            yield extended("MOV", (0, 6), (1, SR, low), size, (0, high))
            yield extended("MOV", (1, PC, low), (0, 6), size, (high, 0))
            yield extended("MOV", (0, 6), (1, PC, low), size, (0, high))
        yield extended("MOV", (3, PC, low), (1, PC, low), ".A", (high, high))
        yield extended_single("PUSH", (3, PC, low), ".A", high)
        yield extended_single("PUSH", (1, 5, low), ".A", high)
        yield extended_single("RRC", (1, SR, low), "", high)
        yield extended_single("RRA", (1, PC, low), "", high)


def extended_one_operand():
    for name in ("RRC", "RRA", "PUSH", "SWPB", "SXT"):
        for size in WIDE_SIZES if name in ("SWPB", "SXT") else SIZES:
            for register in (5, 15, SP):
                yield extended_single(name, (0, register), size)
            yield extended_single(name, (1, 6, 0x0004), size, 1)
            yield extended_single(name, (1, PC, 0x0100), size, 2)
            yield extended_single(name, (1, SR, 0x2345), size, 3)
            yield extended_single(name, (2, 7), size)
            yield extended_single(name, (3, 8), size)
    for size in SIZES:
        yield extended_single("PUSH", (3, PC, 0x2345), size, 1)
        for value in (0, 1, 2, 4, 8, -1):
            yield extended_single("PUSH", CONSTANTS[value], size)
    for al, byte in SIZES.values():
        for register in (5, 15):
            yield for_registers(al, 1) + single("RRC", (0, register), byte)  # RRUX
            for count in (1, 3, 15):
                yield for_registers(al, 1, 0, count) + single("RRC", (0, register), byte)
            for times in (6, 15):
                yield for_registers(al, 1, 1, times) + single("RRC", (0, register), byte)


def repetitions():
    on_two = [("ADD", (0, 5), (0, 5)), ("ADDC", (0, 6), (0, 6)), ("ADD", (0, 5), (0, 6)), ("SUB", (0, 7), (0, 8)),
              ("MOV", (0, 9), (0, 10)), ("XOR", (0, 11), (0, 12)), ("DADD", (0, 13), (0, 14)),
              ("ADDC", CONSTANTS[0], (0, 5)), ("SUBC", CONSTANTS[0], (0, 5)), ("ADD", CONSTANTS[1], (0, 5)),
              ("SUB", CONSTANTS[2], (0, 5))]
    for name, source, destination in on_two:
        for al, byte in SIZES.values():
            code = double(name, source, destination, byte)
            for count, by_register in ((1, 0), (3, 0), (15, 0), (6, 1), (15, 1)):
                yield for_registers(al, 0, by_register, count) + code
            for count, by_register in ((0, 0), (3, 0), (6, 1)):
                yield for_registers(al, 1, by_register, count) + code
    for name in ("RRC", "RRA", "PUSH", "SWPB", "SXT"):
        for size in WIDE_SIZES if name in ("SWPB", "SXT") else SIZES:
            al, byte = (WIDE_SIZES if name in ("SWPB", "SXT") else SIZES)[size]
            for count, by_register in ((1, 0), (15, 0), (6, 1)):
                yield for_registers(al, 0, by_register, count) + single(name, (0, 5), byte)
    for name in ("RRA", "PUSH"):
        yield for_registers(1, 1, 0, 2) + single(name, (0, 9))
    # The constants: the same bits in front of #0 are a repetition, and in front of
    # the others they are bits 19:16 of addresses that the instruction does not have.
    for value in (0, 1, 2, 4, 8, -1):
        for prefix in (for_registers(1, 0, 0, 3), for_registers(1, 0, 1, 6), for_registers(1, 1, 0, 3)):
            yield prefix + double("ADD", CONSTANTS[value], (0, 5))
            yield prefix + single("PUSH", CONSTANTS[value])
        if value:
            yield for_memory(1, 15, 3) + double("ADD", CONSTANTS[value], (0, 5))


def extended_emulations():
    places = [(0, 5), (0, 15), (0, SP), (0, CG), (1, 5, 0x0002), (1, PC, 0x0100), (1, SR, 0x0200)]
    emulations = [("ADDC", 0), ("DADD", 0), ("SUBC", 0), ("MOV", 0), ("CMP", 0), ("ADD", 1), ("ADD", 2),
                  ("SUB", 1), ("SUB", 2), ("XOR", -1)]
    for name, value in emulations:
        for size in SIZES:
            for place in places:
                yield extended(name, CONSTANTS[value], place, size, (0, 1 if place[0] else 0))
    for size in SIZES:
        for name in ("ADD", "ADDC"):
            for register in (4, 15, PC):
                yield extended(name, (0, register), (0, register), size)
            for source, destination, high in [
                ((1, 5, 0x0004), (1, 5, 0x0004), (0, 0)), ((1, 5, 0x0004), (1, 5, 0x0004), (1, 1)),
                ((1, 5, 0x0004), (1, 5, 0x0004), (1, 2)), ((1, SR, 0x0200), (1, SR, 0x0200), (3, 3)),
                ((1, SR, 0x0200), (1, SR, 0x0202), (0, 0)), ((1, PC, 0x0010), (1, PC, 0x000E), (0, 0)),
                ((1, PC, 0x0010), (1, PC, 0x0010), (0, 0)),
            ]:
                yield extended(name, source, destination, size, high)
        for place in places:
            yield extended("MOV", (3, SP), place, size, (0, 1 if place[0] else 0))  # POPX
        yield extended("MOV", (3, SP), (0, PC), size)
        yield extended("MOV", (3, SP), (0, SR), size)
        for source in [(0, 5), (1, 5, 0x0002), (3, PC, 0x2345), (2, 5), (3, 5), CONSTANTS[0], CONSTANTS[2]]:
            yield extended("MOV", source, (0, PC), size, (1, 0))  # no BRX
        yield extended("MOV", CONSTANTS[0], (0, CG), size)  # no NOPX
        for name in ("BIC", "BIS"):
            for value in (1, 2, 4, 8):
                yield extended(name, CONSTANTS[value], (0, SR), size)
        # A constant from a word is no emulated instruction.
        for name, value in (("ADD", 1), ("MOV", 0), ("CMP", 0), ("ADDC", 0), ("XOR", 0xFFFF)):
            yield extended(name, (3, PC, value), (0, 5), size)


def bad_extensions():
    """Extension words that extend nothing. Each is one word, and what follows is
    decoded by itself."""
    plain = [double("MOV", (0, 5), (0, 4), True), double("MOV", (1, 5, 0x0002), (0, 4))]
    # A/L=0 and B/W=0.
    for follow in [double("MOV", (0, 5), (0, 4)), double("ADD", (1, 5, 0x0002), (0, 4)), single("RRC", (0, 4)),
                   single("RRA", (0, 4)), single("PUSH", (0, 4))]:
        yield for_registers(0), "size"
        yield follow
    # Bits that are 0.
    for prefix in (0x1810, 0x1820, 0x1870, 0x1A00, 0x1C40, 0x1E40):
        yield words(prefix), "bits"
        yield double("MOV", (0, 5), (0, 4))
    yield words(0x1850), "bits"
    yield plain[1]
    for follow in [jump(7, -1), jump(0, 4), address(4, 0, 4), address(4, 12, 5), address(0, 8, 5, 0x1234),
                   single("CALL", (0, 5)), single("CALL", (3, PC, 0xC000)), words(0x1300), calla(4, 5),
                   calla(11, 1, 0x2345), stack(0, 1, 2, 7), stack(1, 0, 2, 6)]:
        yield for_registers(1), "extension"
        yield follow
    for follow, reason in [(words(0x10C4), "byte form"), (words(0x13C0), "calla")]:
        yield for_registers(1), "extension"
        yield follow, reason
    yield for_registers(1), "extension"
    yield extended("MOV", (0, 5), (0, 4))


def cpux_in_the_16_bit_cpu():
    """The instructions of the CPUX, each with its length."""
    yield from [
        address(PC, 0, PC), address(4, 0, 4), address(5, 1, 15), address(SP, 1, PC), address(1, 2, 4, 0x2345),
        address(4, 3, 4, 0x0010), address(4, 6, 1, 0x2345), address(4, 7, 5, 0x0010), rotate("RRCM", 2, 4, 0),
        rotate("RLAM", 4, 7, 1), rotate("RRAM", 1, 15, 0), rotate("RRUM", 3, 5, 1),
        address(1, 8, 5, 0x2345), address(0, 9, 5, 0), address(0, 10, 5, 2), address(0, 11, 5, 2),
        address(4, 12, 5), address(4, 13, 5), address(4, 14, 5), address(4, 15, 5), address(0, 0, 4),
        calla(4, 5), calla(5, 5, 0x0010), calla(6, 5), calla(7, 5), calla(8, 1, 0x2345), calla(9, 0, 0x0010),
        calla(11, 1, 0x2345), stack(0, 0, 4, 7), stack(0, 1, 4, 7), stack(1, 0, 4, 4), stack(1, 1, 16, 0),
    ]
    yield from [
        extended("MOV", (0, 5), (0, 4)), extended("ADD", (0, 5), (0, 5), ".A"), extended("XOR", (0, 5), (0, 4), ".B"),
        extended("MOV", (1, 5, 0x0002), (0, 4)), extended("MOV", (3, PC, 0x2345), (0, 4), ".A", (1, 0)),
        extended("MOV", (1, SR, 0x2345), (1, SR, 0x789A), ".A", (1, 6)),
        extended("CMP", (0, 5), (1, PC, 0x0010)), extended("MOV", (3, SP), (0, 4)),
        extended("ADD", (0, 5), (0, 5), repeat=(0, 0, 3)), extended("ADD", (0, 5), (0, 5), repeat=(1, 1, 6)),
        extended_single("RRC", (0, 4)), extended_single("RRA", (0, 4), ".A"), extended_single("SWPB", (0, 4)),
        extended_single("SXT", (0, 4), ".A"), extended_single("PUSH", (1, 4, 0x0002)),
        extended_single("PUSH", (3, PC, 0x2345), ".A", 1), for_registers(1, 1) + single("RRC", (0, 4)),
    ]


def profiles():
    base = list(base_instructions())
    cpux = [*address_instructions(), *calls(), *stacks(), *extended_double(), *extended_values(),
            *extended_one_operand(), *repetitions(), *extended_emulations(), *bad_extensions()]
    others = [(data, "cpux") for data in cpux_in_the_16_bit_cpu()]
    return [("msp430", base + others), ("msp430x", base + cpux)]


def rows(programs, objdump, items):
    """(bytes, text) of each instruction of one profile."""
    codes, at, seen = [], BASE, set()
    for item in items:
        data, reason = item if isinstance(item, tuple) else (item, None)
        # One row is enough for the same bytes, except where a row has to follow
        # an extension word without effect.
        follows = codes and codes[-1][1] in ("size", "bits", "extension", "constant")
        if reason is None and data in seen and not follows:
            continue
        seen.add(data)
        codes.append((Code(data, at) if reason is None or reason == "cpux" else data, reason, at, data))
        at += len(data)
    if at > 0x10000:
        raise SystemExit("the instructions do not fit below 10000h")
    checked = [(at, data) for _, reason, at, data in codes if reason in (None, "cpux")]
    second = dict(zip((at for at, _ in checked), run_mspdebug(programs, checked)))
    result = []
    for code, reason, at, data in codes:
        if reason is None:
            text = objdump.text(code)
            check(programs, code, second[at], text)
            result.append((data, str(text)))
            continue
        if reason not in RESERVED:
            raise SystemExit(f"{data.hex()}: {reason} is no reason")
        if reason == "cpux":
            # Both tools read the instruction of the CPUX to its end.
            found = objdump.run(data, at) if data != words(0) else (2, "")
            if found is None or found[0] != len(data) or second[at] is None and not code.repeat[0]:
                raise SystemExit(f"{data.hex()}: the length is not certain")
        result.append((data, "?"))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--objdump", default="msp430-objdump")
    parser.add_argument("--mspdebug", default="mspdebug")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    arguments = parser.parse_args()
    version = subprocess.run([arguments.objdump, "--version"], check=True, capture_output=True, text=True).stdout
    second = subprocess.run([arguments.mspdebug, "--version"], check=True, capture_output=True, text=True).stdout
    objdump = Objdump(arguments.objdump)
    lines = [
        f"# {version.splitlines()[0]} and {second.splitlines()[0].split(' - ')[0]}",
        f"# scripts/generate_msp430_vectors.py; the first address of a profile is {BASE:#x}",
        "# profile\tbytes\ttext, or ? for an encoding without an instruction",
    ]
    for profile, items in profiles():
        table = rows(arguments.mspdebug, objdump, items)
        names = {re.sub(r"^.*\{ ", "", text).split()[0].split(".")[0] for _, text in table}
        wanted = DOCUMENTED + (DOCUMENTED_X if profile == "msp430x" else [])
        if missing := sorted(set(wanted) - names):
            raise SystemExit(f"{profile} has no row for {' '.join(missing)}")
        lines += [f"{profile}\t{data.hex()}\t{text}" for data, text in table]
        print(f"{profile}: {len(table)} rows")
    idle = [function.__name__ for function in rules if not used[function.__name__]]
    methods = ("register_three", "no_extended_branch", "two_memory_operands", "mspdebug_symbolic_by_an_index")
    idle += [name for name in methods if not used[name]]
    if idle:
        raise SystemExit(f"no row needs: {' '.join(idle)}")
    for name, count in sorted(used.items()):
        print(f"{count:6} rows: {name}")
    arguments.output.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
