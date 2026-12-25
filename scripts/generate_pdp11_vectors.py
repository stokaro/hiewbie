#!/usr/bin/env python3
"""Generate known-answer vectors for the pdp11 plugin.

    scripts/generate_pdp11_vectors.py --objdump pdp11-aout-objdump \\
        --simh pdp11 --output tests/fixtures/pdp11-decode.tsv

The text comes from other disassemblers and from the documents below, and not
from the hiewbie decoder. GNU objdump for pdp11-aout and `examine -m` of SIMH
read every instruction of the table at its address in the table, and the script
stops where they disagree. Vectors were made with binutils 2.42 and SIMH 3.8.1.

The script writes the text of both in the notation of MACRO-11 and handles these
differences. All other differences stop it.

- objdump 2.42 defect: it has TSTSET and WRTLCK at 0071DD and 0072DD, not at
  0072DD and 0073DD. The script gives objdump the word 0100 lower, so it still
  checks the operand, and the reserved word 000010 for 0071DD.
- SIMH 3.8.1 defect: it prints AC,fsrc for the FP11 instructions that load an
  accumulator (MULF MODF ADDF LDF SUBF CMPF DIVF LDCDF LDEXP LDCIF).
- SIMH names 177400 LDCFD, which is its name in double mode. The table has
  LDCDF, the name in the mode of the other FP11 instructions here.
- SIMH prints combined condition codes as "CLV CLC" and shows 000260 as NOP.
- SIMH 3.8.1 defect: it gives 000256 and 000276, which have the codes N, Z and
  V, the names of 000255 and 000275, with C in place of V.
- objdump calls TRAP `sys`, STCFD `stcff` and LDCDF `ldcff`, and writes combined
  condition codes as `cl_` or `se_` and the mask.
- Neither tool marks the immediate of a floating operand. MACRO-11 writes such a
  number with ^O. Which operand is floating is from the FP11 instruction set.

Each name of the list of DEC instructions below must be the name that both tools
give at its opcode. The profiles are those of issue #986. Their groups are the
classes of include/opcode/pdp11.h of binutils (BASIC, LEIS, EIS, FIS, FPP, MXPS
and the single-model ones), except that MFPI, MTPI, MFPD and MTPD, which it
counts as basic, are only in the profile with all instructions. JMP, JSR, TSTSET
and WRTLCK with a register, and a floating operand AC6 or AC7, are illegal,
although the tools print them. CIS, MED, XFC and the FP11 maintenance
instructions have no text in the plugin.

No tool checks the instructions of the K1801 HALT mode (K1801_VM1 and K1801_VM2
below). Neither objdump nor SIMH knows them. The groups of codes are from the PLA
of the processors as reverse-engineered in https://github.com/1801BM1/cpu11
(vm1_plm.v, vm2_plm.v), the codes of the VM2 from its test program
vm2/tst/pcbug.mac and from the emulator UKNCBTL, and START and STEP of the VM1
from the emulator BKBTL. The names are spelled as in UKNCBTL. The other codes of
these groups are undocumented aliases, which the plugin does not name.
"""

import argparse
import itertools
import pathlib
import re
import struct
import subprocess
import tempfile

BASE = 0x200
REGISTERS = ("R0", "R1", "R2", "R3", "R4", "R5", "SP", "PC")


def words_of(*names_and_opcodes):
    """Pairs of name and opcode from "NAME octal" strings."""
    return [(name, int(code, 8)) for name, code in (item.split() for item in names_and_opcodes)]


# The instructions of DEC by the form of their operands.
ALONE = words_of("HALT 0", "WAIT 1", "RTI 2", "BPT 3", "IOT 4", "RESET 5", "RTT 6", "MFPT 7",
                 "CFCC 170000", "SETF 170001", "SETI 170002", "SETD 170011", "SETL 170012")
SINGLE = words_of("JMP 000100", "SWAB 000300", "CLR 005000", "COM 005100", "INC 005200", "DEC 005300",
                  "NEG 005400", "ADC 005500", "SBC 005600", "TST 005700", "ROR 006000", "ROL 006100",
                  "ASR 006200", "ASL 006300", "MFPI 006500", "MTPI 006600", "SXT 006700", "CSM 007000",
                  "TSTSET 007200", "WRTLCK 007300", "CLRB 105000", "COMB 105100", "INCB 105200",
                  "DECB 105300", "NEGB 105400", "ADCB 105500", "SBCB 105600", "TSTB 105700", "RORB 106000",
                  "ROLB 106100", "ASRB 106200", "ASLB 106300", "MTPS 106400", "MFPD 106500", "MTPD 106600",
                  "MFPS 106700")
DOUBLE = words_of("MOV 010000", "CMP 020000", "BIT 030000", "BIC 040000", "BIS 050000", "ADD 060000",
                  "MOVB 110000", "CMPB 120000", "BITB 130000", "BICB 140000", "BISB 150000", "SUB 160000")
# A register in bits 6 to 8 and an operand in the low six bits.
REGISTER_FIRST = words_of("JSR 004000", "XOR 074000")
OPERAND_FIRST = words_of("MUL 070000", "DIV 071000", "ASH 072000", "ASHC 073000")
BRANCHES = words_of("BR 000400", "BNE 001000", "BEQ 001400", "BGE 002000", "BLT 002400", "BGT 003000",
                    "BLE 003400", "BPL 100000", "BMI 100400", "BHI 101000", "BLOS 101400", "BVC 102000",
                    "BVS 102400", "BCC 103000", "BCS 103400")
TRAPS = words_of("EMT 104000", "TRAP 104400")
FIS = words_of("FADD 075000", "FSUB 075010", "FMUL 075020", "FDIV 075030")
FP_FLOAT = words_of("CLRF 170400", "TSTF 170500", "ABSF 170600", "NEGF 170700")
FP_INTEGER = words_of("LDFPS 170100", "STFPS 170200", "STST 170300")
# FP11 instructions with an accumulator in bits 6 and 7.
FP_LOAD = words_of("MULF 171000", "MODF 171400", "ADDF 172000", "LDF 172400", "SUBF 173000", "CMPF 173400",
                   "DIVF 174400", "LDCDF 177400")
FP_STORE = words_of("STF 174000", "STCFD 176000")
FP_TO_INTEGER = words_of("STEXP 175000", "STCFI 175400")
FP_FROM_INTEGER = words_of("LDEXP 176400", "LDCIF 177000")
FP_AC = FP_LOAD + FP_STORE + FP_TO_INTEGER + FP_FROM_INTEGER
MARK = 0o006400
SOB = 0o077000
RTS = 0o000200
SPL = 0o000230

# The instructions of the K1801 HALT mode. No tool checks them.
K1801_VM1 = {0o12: "START", 0o16: "STEP"}
K1801_VM2 = {**K1801_VM1, 0o20: "RSEL", 0o21: "MFUS", 0o22: "RCPC", 0o24: "RCPS", 0o31: "MTUS",
             0o32: "WCPC", 0o34: "WCPS"}

LOADS = {name for name, _ in FP_LOAD + FP_FROM_INTEGER}
# The position of the floating operand.
FLOATING = {**{name: 0 for name, _ in FP_LOAD + FP_FLOAT}, **{name: 1 for name, _ in FP_STORE}}
NEEDS_ADDRESS = {"JMP", "JSR", "TSTSET", "WRTLCK"}

EIS = {name for name, _ in OPERAND_FIRST}
FIS_NAMES = {name for name, _ in FIS}
FP11 = {name for name, _ in FP_FLOAT + FP_INTEGER + FP_AC} | {"CFCC", "SETF", "SETI", "SETD", "SETL"}
PSW = {"MTPS", "MFPS"}
SYSTEM = {"SPL", "MFPT", "MFPI", "MTPI", "MFPD", "MTPD", "CSM", "TSTSET", "WRTLCK"}
ALL = ({name for name, _ in ALONE + SINGLE + DOUBLE + REGISTER_FIRST + BRANCHES + TRAPS}
       | EIS | FIS_NAMES | FP11 | {"MARK", "SOB", "RTS", "SPL", "CC"})
BASIC = ALL - EIS - FIS_NAMES - FP11 - PSW - SYSTEM
PROFILES = {
    "all": (ALL, {}),
    "base": (BASIC, {}),
    "eis": (BASIC | EIS, {}),
    "fis": (BASIC | EIS | FIS_NAMES, {}),
    "fp11": (BASIC | EIS | FP11, {}),
    "vm1": (BASIC | PSW, K1801_VM1),
    "vm1g": (BASIC | PSW | {"MUL"}, K1801_VM1),
    "vm2": (BASIC | EIS | FIS_NAMES | PSW, K1801_VM2),
}
HEX = "pdphex."

# Instructions that the plugin does not know: CIS, MED, XFC and FP maintenance.
UNKNOWN = ((0o076020, 0o076177), (0o076600, 0o076600), (0o076700, 0o076777), (0o170003, 0o170007))
RESERVED = (0o10, 0o17, 0o40, 0o77, 0o210, 0o227, 0o7100, 0o7177, 0o7400, 0o7777, 0o75040, 0o75777,
            0o76000, 0o76017, 0o76200, 0o76577, 0o76601, 0o76677, 0o107000, 0o107377, 0o107777, 0o170010,
            0o170013, 0o170017, 0o170040, 0o170077)

DISPLACEMENTS = (0, 2, 0o177776, 1, 0o177777, 0o77777, 0o100000, 0o100001, 0o1234, 0o177700, 6, 0o10000)
IMMEDIATES = (0, 1, 5, 0o177777, 0o100000, 0o77777, 0o101401, 0o101, 0o1000, 0o40200, 7, 0o177400)
ABSOLUTES = (0, 4, 0o1000, 0o177560, 0o177776, 0o44, 0o100000, 0o1014)
RELATIVES = (0, 2, 0o177776, 0o1000, 0o177000, 0o20, 0o77776, 0o100000, 0o177774, 6)


class Operands:
    """The words behind an opcode, taken in turn from the lists above."""

    def __init__(self):
        self.lists = {name: itertools.cycle(values) for name, values in (
            ("displacement", DISPLACEMENTS), ("immediate", IMMEDIATES), ("absolute", ABSOLUTES),
            ("relative", RELATIVES))}

    def word(self, spec):
        """The extension word of a six-bit operand, or None."""
        mode, register = spec >> 3, spec & 7
        if register == 7 and mode in (2, 3, 6, 7):
            return next(self.lists[{2: "immediate", 3: "absolute"}.get(mode, "relative")])
        return next(self.lists["displacement"]) if mode >= 6 else None

    def instruction(self, name, opcode, *specs):
        """An item of a block: the name from the lists and the words."""
        words = (self.word(spec) for spec in specs)
        return name, [opcode, *(word for word in words if word is not None)]


def to(target):
    """A word that makes a PC-relative operand point at the target."""
    return lambda address: (target - address - 2) & 0xFFFF


def pc_forms():
    return [mode << 3 | 7 for mode in range(8)]


def modes(start):
    """Each addressing mode with a register other than PC."""
    return [mode << 3 | (start + mode) % 7 for mode in range(8)]


def everything():
    """The items of the profile with all instructions of DEC."""
    make = Operands().instruction
    for name, opcode in ALONE:
        yield name, [opcode]
    for opcode in range(0o240, 0o300):
        yield "CC", [opcode]
    for register in range(8):
        yield "RTS", [RTS | register]
        yield "SPL", [SPL | register]
    # Forward and backward. No branch of a profile can wrap around 64 KiB, as a
    # profile starts at 0x200 and is short.
    for name, opcode in BRANCHES:
        for offset in (0, 1, 0o377, 0o376, 0o177, 0o200):
            yield name, [opcode | offset]
    for name, opcode in TRAPS:
        for number in (0, 1, 7, 0o10, 0o177, 0o200, 0o377):
            yield name, [opcode | number]
    for number in (0, 1, 7, 0o10, 0o37, 0o40, 0o77):
        yield "MARK", [MARK | number]
    for register in range(8):
        for offset in (0, 1 + register, 0o77 - register):
            yield "SOB", [SOB | register << 6 | offset]

    for index, (name, opcode) in enumerate(SINGLE):
        pc = pc_forms()
        for spec in modes(index) + [pc[2 * index % 8], pc[(2 * index + 1) % 8]]:
            yield make(name, opcode | spec, spec)
    for name, opcode in SINGLE:
        if name in ("JMP", "CLR", "TSTB"):
            for spec in range(64):
                yield make(name, opcode | spec, spec)

    pairs = [(0o27, 0o37), (0o37, 0o67), (0o67, 0o77), (0o77, 0o27), (0o07, 0o47), (0o17, 0o57)]
    for index, (name, opcode) in enumerate(DOUBLE):
        mixed = zip(modes(index), modes(index + 2)[3:] + modes(index + 2)[:3])
        for source, target in list(mixed) + pairs:
            yield make(name, opcode | source << 6 | target, source, target)
    codes = dict(DOUBLE)
    for spec in range(64):
        yield make("MOV", codes["MOV"] | spec << 6 | spec % 6, spec, spec % 6)
        yield make("MOV", codes["MOV"] | (1 + spec % 6) << 6 | spec, 1 + spec % 6, spec)
    for source, target in itertools.product(range(8), repeat=2):
        first, second = source << 3 | (source + target) % 7, target << 3 | (source + 2 * target + 1) % 7
        yield make("CMPB", codes["CMPB"] | first << 6 | second, first, second)
    for source, target in itertools.product(pc_forms(), repeat=2):
        yield make("ADD", codes["ADD"] | source << 6 | target, source, target)

    for name, opcode in REGISTER_FIRST:
        for spec in range(64):
            yield make(name, opcode | (spec % 8) << 6 | spec, spec)
        for register in range(8):
            yield make(name, opcode | register << 6 | 0o67, 0o67)
    for name, opcode in OPERAND_FIRST:
        specs = range(64) if name == "MUL" else modes(len(name)) + pc_forms()
        for index, spec in enumerate(specs):
            yield make(name, opcode | (index % 8) << 6 | spec, spec)
        for register in range(8):
            yield make(name, opcode | register << 6 | 0o27, 0o27)
    for name, opcode in FIS:
        for register in range(8):
            yield name, [opcode | register]

    for name, opcode in FP_FLOAT + FP_INTEGER:
        for spec in modes(len(name)) + pc_forms() + [0o00, 0o05, 0o06]:
            yield make(name, opcode | spec, spec)
    for index, (name, opcode) in enumerate(FP_AC):
        for accumulator in range(4):
            for spec in (accumulator + index % 3, 0o27):
                yield make(name, opcode | accumulator << 6 | spec, spec)
        for spec in modes(index)[1:] + [0o37, 0o67, 0o77, 0o07, 0o04, 0o05, 0o06]:
            yield make(name, opcode | (index % 4) << 6 | spec, spec)
    fp = dict(FP_AC)
    for name in ("LDF", "STF", "LDCIF", "STEXP"):
        for spec in range(64):
            yield make(name, fp[name] | (spec % 4) << 6 | spec, spec)

    # Signed displacements, immediates of words and bytes, and addresses.
    for value in DISPLACEMENTS:
        yield "CLR", [0o005061, value]
        yield "INCB", [0o105276, value]
        yield "MOV", [0o016665, value, value ^ 0o100000]
    for value in IMMEDIATES:
        yield "MOV", [0o012700, value]
        yield "MOVB", [0o112701, value]
        yield "LDF", [0o172427, value]
        yield "LDCIF", [0o177027, value]
    for value in ABSOLUTES:
        yield "MOV", [0o013737, value, value]
    # PC-relative operands whose addresses wrap around 64 KiB.
    for target in (0, 2, 0o100, 0o776, 0o100000, 0o177000, 0o177560, 0o177776):
        yield "MOV", [0o016700, to(target)]
        yield "JMP", [0o000177, to(target)]
        yield "JSR", [0o004767, to(target)]


def halt_mode(codes):
    """Words of the HALT mode of the K1801. The tools have no name for them."""
    for opcode in codes:
        yield None, [opcode]


def a_few_not_instructions():
    """One word of each kind without an instruction."""
    for opcode in (0o77, 0o210, 0o7100, 0o75040, 0o170010, 0o076020, 0o076600, 0o076700, 0o170003):
        yield None, [opcode]
    yield "JMP", [0o000100]
    yield "JSR", [0o004705]
    yield "TSTSET", [0o007201]
    yield "WRTLCK", [0o007302]
    yield "CLRF", [0o170406]
    yield "LDF", [0o172407]


def not_instructions():
    """Reserved and unknown words and illegal forms."""
    for opcode in RESERVED:
        yield None, [opcode]
    for start, end in UNKNOWN:
        for opcode in sorted({start, (start + end) // 2, end}):
            yield None, [opcode]
    for register in range(8):
        yield "JMP", [0o000100 | register]
        yield "JSR", [0o004000 | (7 - register) << 6 | register]
        yield "TSTSET", [0o007200 | register]
        yield "WRTLCK", [0o007300 | register]
    for name, opcode in FP_FLOAT + FP_LOAD + FP_STORE:
        for register in (6, 7):
            yield name, [opcode | register]


def every_name():
    """One item for each name, with the longest operands it can have."""
    for name, opcode in ALONE:
        yield name, [opcode]
    for name, opcode in SINGLE:
        yield name, [opcode | 0o37, 0o1000]
    for name, opcode in DOUBLE:
        yield name, [opcode | 0o2737, 0o101401, 0o177560]
    for name, opcode in REGISTER_FIRST:
        yield name, [opcode | 0o567, 0o100]
    for name, opcode in OPERAND_FIRST:
        yield name, [opcode | 0o227, 5]
    for name, opcode in BRANCHES:
        yield name, [opcode | 0o376]
    for name, opcode in TRAPS:
        yield name, [opcode | 0o55]
    for name, opcode in FIS:
        yield name, [opcode | 3]
    for name, opcode in FP_FLOAT + FP_AC:
        yield name, [opcode | 0o27, 0o40200]
    for name, opcode in FP_INTEGER:
        yield name, [opcode | 0o27, 0o17]
    yield "MARK", [MARK | 2]
    yield "SOB", [SOB | 0o501]
    yield "RTS", [RTS | 7]
    yield "SPL", [SPL | 7]
    for opcode in (0o240, 0o241, 0o257, 0o260, 0o277):
        yield "CC", [opcode]


def limited(profile):
    """The items of a profile with fewer instructions."""
    yield from every_name()
    yield from a_few_not_instructions()
    make = Operands().instruction
    halt = PROFILES[profile][1]
    # Each code where the processor has the HALT mode, and else its names.
    yield from halt_mode(range(0o10, 0o40) if halt else (0o10, *K1801_VM2))
    if halt:
        codes = dict(SINGLE)
        for name in ("MTPS", "MFPS"):
            for spec in modes(1) + pc_forms():
                yield make(name, codes[name] | spec, spec)
    if profile == "vm2":
        for name, opcode in OPERAND_FIRST:
            for spec in pc_forms():
                yield make(name, opcode | (spec // 8 % 6) << 6 | spec, spec)
        for name, opcode in FIS:
            for register in range(8):
                yield name, [opcode | register]


def hex_subset():
    """A part of each group for the decoder with hexadecimal numbers."""
    make = Operands().instruction
    yield from every_name()
    yield from a_few_not_instructions()
    yield from halt_mode((0o10, *K1801_VM2))
    for opcode in (0o242, 0o243, 0o254, 0o256, 0o265, 0o273, 0o276):
        yield "CC", [opcode]
    codes = dict(SINGLE + DOUBLE + REGISTER_FIRST + FP_AC + BRANCHES + TRAPS)
    for spec in range(64):
        yield make("CLR", codes["CLR"] | spec, spec)
    for source, target in zip(pc_forms() * 2, pc_forms() + pc_forms()[3:] + pc_forms()[:3]):
        yield make("BIS", codes["BIS"] | source << 6 | target, source, target)
    for value in DISPLACEMENTS:
        yield "MOV", [0o016665, value, value ^ 0o100000]
    for value in IMMEDIATES:
        yield "MOV", [0o012702, value]
        yield "LDF", [0o172427, value]
        yield "LDCDF", [0o177527, value]
        yield "LDCIF", [0o177127, value]
    for value in ABSOLUTES:
        yield "MOV", [0o013737, value, value]
    for name in ("BR", "BCC"):
        for offset in (0, 0o377, 0o177, 0o200):
            yield name, [codes[name] | offset]
    for register in range(8):
        yield "SOB", [SOB | register << 6 | register]
        yield "SPL", [SPL | register]
        yield "RTS", [RTS | register]
    for number in (0, 1, 0o17, 0o20, 0o377):
        yield "EMT", [codes["EMT"] | number]
        yield "TRAP", [codes["TRAP"] | number]
    for number in (0, 0o17, 0o20, 0o77):
        yield "MARK", [MARK | number]
    for target in (0, 0o100, 0o177776):
        yield "MOV", [0o016700, to(target)]
        yield "JSR", [0o004777, to(target)]


def number(digits):
    return int(digits, 8) & 0xFFFF


def targeted(name):
    """Whether the address of an instruction is part of its opcode."""
    return name == "SOB" or name in dict(BRANCHES)


def of_objdump(text):
    """The instruction of a row of objdump as a name and operands, or None."""
    name, _, rest = " ".join(text.split()).partition(" ")
    if name == ".word":
        return None
    flags = re.fullmatch(r"(cl|se)_([0-9a-f])", name)
    if flags:
        return "CC", (flags[1] == "se", int(flags[2], 16))
    if name in ("nop", "ccc", "scc") or re.fullmatch(r"(cl|se)[cvzn]", name):
        return "CC", flag_set([name.upper()])
    name = {"sys": "TRAP", "stcff": "STCFD", "ldcff": "LDCDF"}.get(name, name.upper())
    operands = []
    for item in rest.split(",") if rest else []:
        item = item.strip()
        deferred, item = item.startswith("*"), item.lstrip("*")
        item = re.sub(r"\b(r[0-5]|sp|pc)\b", lambda found: found[1].upper(), item)
        if item in REGISTERS and not deferred:
            operand = ("register", item)
        elif found := re.fullmatch(r"fr([0-7])", item):
            operand = ("accumulator", int(found[1]))
        elif found := re.fullmatch(r"(-?)\((\w\w)\)(\+?)", item):
            operand = ("memory", "@" * deferred + f"{found[1]}({{}}){found[3]}", found[2])
        elif found := re.fullmatch(r"(-?[0-7]+)\((\w\w)\)", item):
            operand = ("index", deferred, number(found[1]), found[2])
        elif found := re.fullmatch(r"\$?0x([0-9a-f]+)", item):
            # A branch, or a PC-relative operand. JMP and JSR show no `$`.
            target = int(found[1], 16) & 0xFFFF
            operand = ("target", target) if targeted(name) else ("relative", deferred, target)
        elif found := re.fullmatch(r"\$(-?[0-7]+)", item):
            operand = ("absolute" if deferred else "immediate", number(found[1]))
        else:
            operand = ("number", number(item))
        operands.append(operand)
    return name, tuple(operands)


def flag_set(names):
    """Whether condition codes are set, and which, from their names."""
    if names == ["NOP"]:
        return None, 0
    mask, kinds = 0, set()
    for name in names:
        kinds.add(name[:2] == "SE" or name == "SCC")
        mask |= 15 if name in ("CCC", "SCC") else {"C": 1, "V": 2, "Z": 4, "N": 8}[name[2]]
    if len(kinds) != 1:
        raise SystemExit(f"condition codes that set and clear: {names}")
    return kinds.pop(), mask


def of_simh(text):
    """The instruction of a row of SIMH in the same form."""
    if re.fullmatch(r"[0-7]{6}", text):
        return None
    words = text.split()
    if all(re.fullmatch(r"(CL|SE)[CVZN]|NOP|CCC|SCC", word) for word in words):
        return "CC", flag_set(words)
    name, _, rest = text.partition(" ")
    name = {"LDCFD": "LDCDF"}.get(name, name)
    numbered = name in ("EMT", "TRAP", "MARK", "SPL")
    operands = []
    for item in rest.strip().split(",") if rest else []:
        deferred, item = item.startswith("@"), item.removeprefix("@")
        if item in REGISTERS and not deferred:
            operand = ("register", item)
        elif found := re.fullmatch(r"[F?]([0-7])", item):
            # SIMH writes the missing accumulators 6 and 7 as ?6 and ?7.
            operand = ("accumulator", int(found[1]))
        elif found := re.fullmatch(r"(-?)\((\w\w)\)(\+?)", item):
            operand = ("memory", "@" * deferred + f"{found[1]}({{}}){found[3]}", found[2])
        elif found := re.fullmatch(r"(-?[0-7]+)\((\w\w)\)", item):
            operand = ("index", deferred, number(found[1]), found[2])
        elif found := re.fullmatch(r"#(-?[0-7]+)", item):
            operand = ("absolute" if deferred else "immediate", number(found[1]))
        elif numbered:
            operand = ("number", number(item))
        elif targeted(name):
            operand = ("target", number(item))
        else:
            operand = ("relative", deferred, number(item))
        operands.append(operand)
    if name in LOADS:
        operands.reverse()
    return name, tuple(operands)


def agreed(word, first, second):
    """The instruction on which objdump and SIMH agree."""
    if first == second:
        return first
    # SIMH 3.8.1 gives these two the codes of the word before them.
    if word in (0o256, 0o276) and second == ("CC", (first[1][0], 13)):
        return first
    # SIMH does not tell 000240 from 000260.
    if first and second and first[0] == second[0] == "CC" and first[1][1] == 0 == second[1][1]:
        return first
    raise SystemExit(f"{word:06o}: objdump has {first}, and SIMH has {second}")


def for_objdump(word):
    """The word that objdump 2.42 decodes as SIMH decodes this one."""
    if 0o007200 <= word <= 0o007377:
        return word - 0o100
    return 0o000010 if 0o007100 <= word <= 0o007177 else word


def run_objdump(program, data, directory):
    """The length and text of each instruction by its address."""
    path = pathlib.Path(directory, "code.bin")
    path.write_bytes(data)
    command = [program, "-D", "-z", "-b", "binary", "-m", "pdp11", f"--adjust-vma={BASE:#x}", str(path)]
    output = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    found = {}
    for line in output.splitlines():
        row = re.match(r"\s*([0-9a-f]+):\t((?:[0-9a-f]{4} )+)\s*\t(.*)", line)
        if row:
            found[int(row[1], 16)] = 2 * len(row[2].split()), row[3]
    return found


def run_simh(program, words, addresses, directory):
    """The length and text of the instruction at each of the addresses."""
    commands = ["set cpu 11/70"]
    commands += [f"deposit {BASE + 2 * index:o} {word:o}" for index, word in enumerate(words)]
    for address in addresses:
        # The row of address 0 ends the answer for one instruction.
        commands += [f"examine -m {address:o}-{address + 7:o}", "examine 0"]
    # SIMH does not stop at the end of its input.
    commands.append("exit")
    path = pathlib.Path(directory, "commands.do")
    path.write_text("\n".join(commands) + "\n")
    output = subprocess.run([program, str(path)], check=True, capture_output=True, text=True,
                            stdin=subprocess.DEVNULL, cwd=directory, timeout=600).stdout
    found, answer = {}, []
    for line in output.splitlines():
        row = re.match(r"([0-7]+):\t(.*)", line)
        if not row:
            continue
        if int(row[1], 8):
            answer.append((int(row[1], 8), row[2].strip()))
        else:
            found[answer[0][0]] = answer[1][0] - answer[0][0], answer[0][1]
            answer = []
    return found


def signed(value):
    return value - 0x10000 if value & 0x8000 else value


def written(instruction, hexadecimal):
    """The text of an instruction in the notation of MACRO-11."""
    name, operands = instruction

    def plain(value, width=4):
        return f"0x{value:0{width}X}" if hexadecimal else f"{value:o}"

    def address(value):
        return plain(value) if hexadecimal else f"{value:06o}"

    if name == "CC":
        clear_or_set, mask = operands
        if not mask:
            return f".WORD {plain(0o260)}" if clear_or_set else "NOP"
        prefix = "SE" if clear_or_set else "CL"
        if mask == 15:
            return "SCC" if clear_or_set else "CCC"
        return "!".join(prefix + flag for bit, flag in enumerate("CVZN") if mask >> bit & 1)
    texts = []
    for position, operand in enumerate(operands):
        kind, *value = operand
        if kind == "register":
            text = value[0]
        elif kind == "accumulator":
            text = f"AC{value[0]}"
        elif kind == "memory":
            text = value[0].format(value[1])
        elif kind == "index":
            deferred, offset, register = value
            offset = signed(offset)
            text = "@" * deferred + "-" * (offset < 0) + plain(abs(offset)) + f"({register})"
        elif kind == "relative":
            text = "@" * value[0] + address(value[1])
        elif kind == "absolute":
            text = "@#" + address(value[0])
        elif kind == "immediate":
            floating = FLOATING.get(name) == position and not hexadecimal
            text = "#" + "^O" * floating + plain(value[0])
        elif kind == "target":
            text = address(value[0])
        else:
            text = plain(value[0], 1 if name == "SPL" else 2)
        texts.append(text)
    return f"{name} {','.join(texts)}" if texts else name


def illegal(instruction):
    """Whether the processor traps on a form that the tools print."""
    name, operands = instruction
    if name in NEEDS_ADDRESS and operands[-1][0] == "register":
        return True
    position = FLOATING.get(name)
    return position is not None and operands[position][0] == "accumulator" and operands[position][1] > 5


def block(arguments, profile, items, directory):
    """The rows of one profile, from the address of the first one."""
    rows, words, address = [], [], BASE
    for name, item in items:
        # A function makes its word from the address of that word.
        item = [word(address + 2 * index) if callable(word) else word for index, word in enumerate(item)]
        rows.append((address, name, item))
        words += item
        address += 2 * len(item)
    if address > 0x10000:
        raise SystemExit(f"{profile}: more than 64 KiB")
    image = list(words)
    for start, _, item in rows:
        image[(start - BASE) // 2] = for_objdump(item[0])
    first = run_objdump(arguments.objdump, struct.pack(f"<{len(image)}H", *image), directory)
    second = run_simh(arguments.simh, words, [start for start, _, _ in rows], directory)

    decoder = profile.removeprefix(HEX)
    names, halt = PROFILES[decoder]
    lines, seen = [], set()
    for start, name, item in rows:
        word, length = item[0], 2 * len(item)
        place = f"{profile} {start:#x} {word:06o}"
        if any(low <= word <= high for low, high in UNKNOWN):
            instruction = None
        else:
            sizes = [found.get(start, (0, ""))[0] for found in (first, second)]
            if sizes != [length, length]:
                raise SystemExit(f"{place}: {length} bytes, but objdump and SIMH have {sizes}")
            instruction = agreed(word, of_objdump(first[start][1]), of_simh(second[start][1]))
            if name != (instruction and instruction[0]):
                raise SystemExit(f"{place}: the list has {name}, and the tools have {instruction}")
        if instruction is None:
            text = halt.get(word, "?")
            seen.add(text)
        elif illegal(instruction) or instruction[0] not in names:
            text = "?"
        else:
            text = written(instruction, profile.startswith(HEX))
            seen.add(instruction[0])
        data = struct.pack(f"<{len(item)}H", *item)
        lines.append(f"{profile}\t{data.hex()}\t{text}")
    missing = (names | set(halt.values())) - seen
    if missing:
        raise SystemExit(f"{profile}: no row for {sorted(missing)}")
    return lines


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--objdump", default="pdp11-aout-objdump")
    parser.add_argument("--simh", default="pdp11")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    arguments = parser.parse_args()
    version = subprocess.run([arguments.objdump, "--version"], check=True, capture_output=True, text=True).stdout
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "version.do")
        path.write_text("exit\n")
        banner = subprocess.run([arguments.simh, str(path)], check=True, capture_output=True, text=True,
                                stdin=subprocess.DEVNULL, timeout=60).stdout
        simh = re.search(r"simulator (\S+)", banner)[1]
        lines = [
            f"# {version.splitlines()[0]} and SIMH {simh}; the K1801 HALT mode has no tool",
            f"# scripts/generate_pdp11_vectors.py; the first address of a profile is {BASE:#x}",
            "# profile\tbytes\ttext, or ? for an illegal, reserved or unknown encoding or one outside the profile",
        ]
        items = itertools.chain(everything(), halt_mode(range(0o10, 0o40)), not_instructions())
        lines += block(arguments, "all", items, directory)
        for profile in PROFILES:
            if profile != "all":
                lines += block(arguments, profile, limited(profile), directory)
        lines += block(arguments, HEX + "all", hex_subset(), directory)
    arguments.output.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
