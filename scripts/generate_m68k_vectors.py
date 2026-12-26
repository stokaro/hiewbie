#!/usr/bin/env python3
"""Generate known-answer vectors for the m68k plugin.

    scripts/generate_m68k_vectors.py --objdump m68k-linux-gnu-objdump \\
        --assembler m68k-linux-gnu-as --mame mame/src/devices/cpu/m68000 \\
        --output tests/fixtures/m68k-decode.tsv

The text comes from GNU objdump and not from the hiewbie decoder. The script
builds each instruction from the encodings of the M68000 Family Programmer's
Reference Manual (M68000PM/AD, "PRM" below), lets objdump decode it and turns
the MIT syntax of objdump into the Motorola syntax of the plugin. Each row is
checked four times, and the script stops at a disagreement:

- The text from objdump has to be the text that the operands of the encoding
  have. A difference is allowed only for a defect of binutils that
  `objdump_defect` names.
- GNU as has to assemble the text back to the same bytes, or to bytes that
  objdump decodes to the same text. `GAS_EXCEPTIONS` lists the other cases.
- Capstone 5.0.7 (`pip install capstone==5.0.7`) has to give the same length
  and instruction where it knows the encoding, and so has the disassembler of
  MAME with `--mame`. `SECOND_EXCEPTIONS` lists the other cases. MAME only
  checks: the output does not depend on it.
- A `?` row has to be data for objdump with the machine of the profile, or
  `LENIENT` says why objdump takes it.

`--mame` names the directory of m68kdasm.cpp and m68kdasm.h (BSD-3-Clause),
src/devices/cpu/m68000 of MAME at commit
6065dea60b64442a9a64076c61c2093893e6d400. The script compiles the unchanged
disassembler with a program of its own and with the part of emu.h that the file
uses, so that no build of MAME is needed.

The rows of a profile are one file at BASE. A `?` row is one 16-bit word: an
instruction of a later processor or an undefined encoding. When only a later
word tells it, the rows behind it start with that word.
"""

import argparse
import collections
import itertools
import pathlib
import re
import subprocess
import sys
import tempfile

BASE = 0x10000
PROFILES = ("68000", "68010", "68020", "68030", "68040", "cpu32")
ADDRESS = 0xFFFFFFFF
BITS = {"b": 8, "w": 16, "l": 32, "s": 32, "d": 64, "x": 96, "p": 96}

# The conditions of the integer unit, the FPU and the 68851 by their number.
CONDITIONS = "t f hi ls cc cs ne eq vc vs pl mi ge lt gt le".split()
FPU_CONDITIONS = (
    "f eq ogt oge olt ole ogl or un ueq ugt uge ult ule ne t "
    "sf seq gt ge lt le gl gle ngle ngl nle nlt nge ngt sne st"
).split()
MMU_CONDITIONS = "bs bc ls lc ss sc as ac ws wc is ic gs gc cs cc".split()

# The control registers of MOVEC with the profiles that have them (PRM MOVEC).
MOVEC = {
    "sfc": (0x000, "68010 68020 68030 68040 cpu32"),
    "dfc": (0x001, "68010 68020 68030 68040 cpu32"),
    "usp": (0x800, "68010 68020 68030 68040 cpu32"),
    "vbr": (0x801, "68010 68020 68030 68040 cpu32"),
    "cacr": (0x002, "68020 68030 68040"),
    "caar": (0x802, "68020 68030"),
    "msp": (0x803, "68020 68030 68040"),
    "isp": (0x804, "68020 68030 68040"),
    "tc": (0x003, "68040"),
    "itt0": (0x004, "68040"),
    "itt1": (0x005, "68040"),
    "dtt0": (0x006, "68040"),
    "dtt1": (0x007, "68040"),
    "mmusr": (0x805, "68040"),
    "urp": (0x806, "68040"),
    "srp": (0x807, "68040"),
}

# Addressing modes and their categories (PRM table 2-4).
ALL = "dn an ind post pre disp idx absw absl pc pcx imm".split()
DATA = [mode for mode in ALL if mode != "an"]
MEMORY = [mode for mode in DATA if mode != "dn"]
CONTROL = "ind disp idx absw absl pc pcx".split()
ALTERABLE = [mode for mode in ALL if mode not in ("pc", "pcx", "imm")]
DATA_ALTERABLE = [mode for mode in ALTERABLE if mode != "an"]
MEMORY_ALTERABLE = [mode for mode in DATA_ALTERABLE if mode != "dn"]
CONTROL_ALTERABLE = "ind disp idx absw absl".split()


def signed(value, bits):
    value &= (1 << bits) - 1
    return value - (1 << bits) if value >> bits - 1 else value


def hexed(value):
    return f"-${-value:x}" if value < 0 else f"${value:x}"


def for_as(value):
    return f"-{-value:#x}" if value < 0 else f"{value:#x}"


def split_words(value, count):
    return [value >> 16 * (count - 1 - index) & 0xFFFF for index in range(count)]


class Mismatch(Exception):
    """The text of objdump does not have the form of the operands."""


def expect(condition, token):
    if not condition:
        raise Mismatch(token)


def register(token):
    expect(token.startswith("%"), token)
    name = token[1:]
    return {"fp": "a6", "sp": "a7"}.get(name, name)


def number(token, decimal=False):
    """A number of objdump. Inside an indexed or full-format address it writes
    64-bit hexadecimal digits without a prefix."""
    if token.startswith("0x"):
        return int(token, 16)
    expect(re.fullmatch(r"-?\d+" if decimal else r"[0-9a-f]+", token), token)
    return int(token) if decimal else signed(int(token, 16), 64)


# Operands. Each one has its extension words, its text, the same text read from
# the operand of objdump, and its form for GNU as.


class Operand:
    here = pc = 0

    def place(self, here):
        self.here = here

    def words(self):
        return []

    def text(self):
        raise NotImplementedError

    def read(self, tokens):
        token = tokens.popleft()
        expect(register(token) == self.text(), token)
        return register(token)

    def gas(self):
        return self.text()


class Name(Operand):
    """A register, or a name that stands for one."""

    def __init__(self, name, alias=None):
        # The name for objdump and GNU as, when it is another one.
        self.name, self.alias = name, alias

    @property
    def ea(self):
        return "da".index(self.name[0]) << 3 | int(self.name[1])

    def text(self):
        return self.name

    def read(self, tokens):
        token = tokens.popleft()
        # objdump writes no `%` before the caches of CINV and CPUSH.
        found = token if token in ("nc", "dc", "ic", "bc") else register(token)
        expect(found == (self.alias or self.name), token)
        return self.name

    def gas(self):
        return self.alias or self.name


def D(n):
    return Name(f"d{n & 7}")


def A(n):
    return Name(f"a{n & 7}")


class Indirect(Operand):
    """(An), (An)+ and -(An)."""

    FORMS = {"": (2, "({})", "%{}@"), "+": (3, "({})+", "%{}@+"), "-": (4, "-({})", "%{}@-")}

    def __init__(self, n, step=""):
        self.n, self.step = n, step
        self.ea = self.FORMS[step][0] << 3 | n

    def text(self):
        return self.FORMS[self.step][1].format(f"a{self.n}")

    def read(self, tokens):
        token = tokens.popleft()
        found = re.fullmatch(r"(%\w+)@([+-]?)", token)
        expect(found and found[2] == self.step, token)
        return self.FORMS[found[2]][1].format(register(found[1]))


class Disp(Operand):
    def __init__(self, n, value):
        self.n, self.value = n, value
        self.ea = 0x28 | n

    def words(self):
        return [self.value & 0xFFFF]

    def text(self):
        return f"({hexed(self.value)},a{self.n})"

    def read(self, tokens):
        token = tokens.popleft()
        found = re.fullmatch(r"(%\w+)@\((-?\d+)\)", token)
        expect(found, token)
        return f"({hexed(number(found[2], True))},{register(found[1])})"

    def gas(self):
        return f"({for_as(self.value)}.w,a{self.n})"


class Absolute(Operand):
    def __init__(self, size, value):
        self.size = size
        self.value = value & (0xFFFF if size == "w" else ADDRESS)
        self.ea = 0x38 if size == "w" else 0x39

    def words(self):
        return split_words(self.value, 1 if self.size == "w" else 2)

    def address(self):
        return signed(self.value, 16) & ADDRESS if self.size == "w" else self.value

    def text(self):
        return f"(${self.address():x}).{self.size}"

    def read(self, tokens):
        token = tokens.popleft()
        expect(token.startswith("0x"), token)
        return f"(${int(token, 16) & ADDRESS:x}).{self.size}"

    def gas(self):
        value = signed(self.value, 16) if self.size == "w" else self.value
        return f"({for_as(value)}).{self.size}"


def relative(distance):
    """An address for GNU as as a distance from the instruction."""
    return f".{'-' if distance < 0 else '+'}{abs(distance):#x}"


class PcDisp(Operand):
    ea = 0x3A

    def __init__(self, value):
        self.value = value

    def words(self):
        return [self.value & 0xFFFF]

    def text(self):
        return f"(${self.pc + self.value & ADDRESS:x},pc)"

    def read(self, tokens):
        token = tokens.popleft()
        found = re.fullmatch(r"%pc@\((0x[0-9a-f]+)\)", token)
        expect(found, token)
        return f"(${int(found[1], 16) & ADDRESS:x},pc)"

    def gas(self):
        return f"({relative(self.pc - self.here + self.value)}.w,pc)"


class Index:
    def __init__(self, name, size="w", scale=1):
        self.name, self.size, self.scale = name, size, scale

    def bits(self):
        kind, n = "da".index(self.name[0]), int(self.name[1])
        return kind << 15 | n << 12 | (self.size == "l") << 11 | (1, 2, 4, 8).index(self.scale) << 9

    def text(self):
        return f"{self.name}.{self.size}" + (f"*{self.scale}" if self.scale > 1 else "")

    @staticmethod
    def read(token):
        found = re.fullmatch(r"(%\w+):([wl])(?::([248]))?", token)
        expect(found, token)
        return f"{register(found[1])}.{found[2]}" + (f"*{found[3]}" if found[3] else "")


class Brief(Operand):
    """(d8,An,Xn) and (d8,PC,Xn); `n` is None for the program counter."""

    def __init__(self, n, index, value):
        self.n, self.index, self.value = n, index, value
        self.ea = 0x3B if n is None else 0x30 | n

    def words(self):
        return [self.index.bits() | self.value & 0xFF]

    def text(self):
        if self.n is None:
            return f"(${self.pc + self.value & ADDRESS:x},pc,{self.index.text()})"
        return f"({hexed(self.value)},a{self.n},{self.index.text()})"

    def read(self, tokens):
        token = tokens.popleft()
        found = re.fullmatch(r"(%\w+)@\((\w+),(%[^,()]+)\)", token)
        expect(found, token)
        base = register(found[1])
        value = number(found[2])
        first = f"${value & ADDRESS:x}" if base == "pc" else hexed(value)
        return f"({first},{base},{Index.read(found[3])})"

    def gas(self):
        if self.n is None:
            # GNU as takes a zero byte displacement only without a size.
            size = ".b" if self.value else ""
            return f"({relative(self.pc - self.here + self.value)}{size},pc,{self.index.text()})"
        return f"({for_as(self.value)}.b,a{self.n},{self.index.text()})"


def full_form(outer_base, index, indirect, od):
    """The text of a full-format address from the texts of its parts."""
    if indirect is None:
        return f"({','.join(outer_base + index) or '$0'})"
    inside = outer_base + (index if indirect == "pre" else [])
    after = (index if indirect == "post" else []) + od
    return f"([{','.join(inside) or '$0'}]" + "".join(f",{part}" for part in after) + ")"


class Full(Operand):
    """A full extension word (PRM 2.2). `n` is None for the program counter,
    `bd` and `od` are None or (size, value), `indirect` is None, "pre" or
    "post", and `index` is None when it is suppressed."""

    def __init__(self, n, index, bd=None, indirect=None, od=None, suppressed=False):
        self.n, self.index, self.bd, self.indirect, self.od = n, index, bd, indirect, od
        self.suppressed = suppressed
        self.ea = 0x3B if n is None else 0x30 | (0 if suppressed else n)

    def words(self):
        sizes = {None: 1, "w": 2, "l": 3}
        choice = 0
        if self.indirect:
            choice = sizes[self.od and self.od[0]] + (4 if self.indirect == "post" else 0)
        first = (self.index.bits() if self.index else 0) | 0x100 | self.suppressed << 7
        first |= (self.index is None) << 6 | sizes[self.bd and self.bd[0]] << 4 | choice
        words = [first]
        for part in (self.bd, self.od):
            if part:
                words += split_words(part[1] & (0xFFFF if part[0] == "w" else ADDRESS), 1 if part[0] == "w" else 2)
        return words

    def displacement(self, part):
        return signed(part[1], 16 if part[0] == "w" else 32) if part else 0

    def render(self, bd, od, index):
        """`bd` and `od` are numbers, and `index` is a text or None."""
        base = []
        if self.n is None and not self.suppressed:
            base = [f"${bd & ADDRESS:x}", "pc"]
        else:
            if self.bd:
                base.append(f"${bd & ADDRESS:x}" if self.suppressed else hexed(bd))
            if self.n is None:
                base.append("zpc")
            elif not self.suppressed:
                base.append(f"a{self.n}")
        return full_form(base, [index] if index else [], self.indirect, [hexed(od)] if self.od else [])

    def text(self):
        bd = self.displacement(self.bd)
        if self.n is None and not self.suppressed:
            bd += self.pc
        return self.render(bd, self.displacement(self.od), self.index and self.index.text())

    def read(self, tokens):
        token = tokens.popleft()
        found = re.fullmatch(r"(%\w+)?@\(([^()]*)\)(?:@\(([^()]*)\))?", token)
        expect(found, token)
        base = register(found[1]) if found[1] else None
        if self.n is None:
            expect(base == ("zpc" if self.suppressed else "pc"), token)
        else:
            expect(base == (None if self.suppressed else f"a{self.n}"), token)
        first = found[2].split(",")
        second = found[3].split(",") if found[3] is not None else []
        expect(bool(second) == bool(self.indirect), token)
        group = second if self.indirect == "post" else first
        index = group.pop() if len(group) == 2 else None
        expect((index is None) == (self.index is None), token)
        expect(len(first) == 1 and len(second) <= 1, token)
        bd = number(first[0])
        od = number(second[0]) if second else 0
        # objdump writes 0 for a null displacement.
        expect(self.bd or bd == 0 or (self.n is None and not self.suppressed), token)
        expect(self.od or od == 0, token)
        return self.render(bd, od, index and Index.read(index))

    def gas(self):
        base = []
        bd = self.displacement(self.bd)
        if self.n is None and not self.suppressed:
            base = [relative(self.pc - self.here + bd) + (f".{self.bd[0]}" if self.bd else ""), "pc"]
        else:
            if self.bd:
                base.append(f"{for_as(bd)}.{self.bd[0]}")
            if self.n is None:
                base.append("zpc")
            elif not self.suppressed:
                base.append(f"a{self.n}")
        od = [f"{for_as(self.displacement(self.od))}.{self.od[0]}"] if self.od else []
        index = [self.index.text()] if self.index else []
        if self.indirect is None:
            return f"({','.join(base + index) or '0x0'})"
        inside = base + (index if self.indirect == "pre" else [])
        after = (index if self.indirect == "post" else []) + od
        return f"([{','.join(inside)}]" + "".join(f",{part}" for part in after) + ")"


class Immediate(Operand):
    """The immediate addressing mode. `kind` is "data" for an unsigned value
    of the integer unit and "bytes" for an operand of a coprocessor, whose text
    is its bytes."""

    ea = 0x3C

    def __init__(self, size, value, kind="data"):
        self.size, self.kind = size, kind
        self.value = value & (1 << BITS[size]) - 1

    def words(self):
        return split_words(self.value, {"b": 1, "w": 1, "l": 2, "s": 2, "d": 4, "x": 6, "p": 6}[self.size])

    def text(self):
        return f"#${self.value:x}"

    def read(self, tokens):
        token = tokens.popleft()
        expect(token.startswith("#"), token)
        # objdump writes a floating-point or a 64-bit operand as a value, and
        # the plugin writes its bytes.
        if self.size in "sdxp":
            return self.text()
        return f"#${int(token[1:]) & (1 << BITS[self.size]) - 1:x}"

    def gas(self):
        return f"#{self.value:#x}"


class Longwords(Operand):
    """The immediate of FMOVEM into several control registers: one longword for
    each, FPCR first (PRM FMOVEM control registers). The text is all the bytes,
    as for an FPU immediate."""

    ea = 0x3C

    def __init__(self, values):
        self.values = values

    def words(self):
        return [word for value in self.values for word in split_words(value, 2)]

    def text(self):
        return f"#${int.from_bytes(b''.join(value.to_bytes(4, 'big') for value in self.values), 'big'):x}"

    def read(self, tokens):
        # objdump takes one longword and writes it as a decimal number.
        return f"#${int(tokens.popleft()[1:]):x}"

    def gas(self):
        return f"#0x{self.text()[2:]}"


class Number(Operand):
    """A number that is a part of the instruction: decimal or hexadecimal."""

    def __init__(self, value, style="decimal", bits=16, prefix="#"):
        self.value, self.style, self.bits, self.prefix = value, style, bits, prefix

    def shown(self, value):
        if self.style == "decimal":
            return f"#{value}"
        return "#" + (hexed(signed(value, self.bits)) if self.style == "signed" else f"${value & (1 << self.bits) - 1:x}")

    def text(self):
        return self.shown(self.value)

    def read(self, tokens):
        token = tokens.popleft()
        expect(token.startswith(self.prefix) and re.fullmatch(r"-?\d+", token[len(self.prefix) :]), token)
        return self.shown(int(token[len(self.prefix) :]))

    def gas(self):
        value = signed(self.value, self.bits) if self.style == "signed" else self.value
        return f"#{for_as(value)}"


class Target(Operand):
    """A branch target: `distance` from the displacement at `offset`."""

    def __init__(self, distance, offset=2):
        self.distance, self.offset = distance, offset

    def text(self):
        return f"${self.here + self.offset + self.distance & ADDRESS:x}"

    def read(self, tokens):
        token = tokens.popleft()
        expect(token.startswith("0x"), token)
        return f"${int(token, 16) & ADDRESS:x}"

    def gas(self):
        return relative(self.offset + self.distance)


def register_runs(names):
    """`d0-d2/d5` of the numbers in `names` for one kind of register."""
    runs = []
    for n in sorted(names):
        if runs and runs[-1][1] == n - 1:
            runs[-1][1] = n
        else:
            runs.append([n, n])
    return runs


def register_list(prefixes, members):
    parts = []
    for kind, prefix in enumerate(prefixes):
        for first, last in register_runs(n & 7 for n in members if n >> 3 == kind):
            parts.append(f"{prefix}{first}" + (f"-{prefix}{last}" if last != first else ""))
    return "/".join(parts)


class RegisterList(Operand):
    """MOVEM: `members` are 0 to 7 for d0 to d7 and 8 to 15 for a0 to a7."""

    ORDER = [f"d{n}" for n in range(8)] + [f"a{n}" for n in range(8)]

    def __init__(self, members):
        self.members = sorted(set(members))

    def text(self):
        return register_list("da", self.members) or "#$0"

    def read(self, tokens):
        token = tokens.popleft()
        if token == "#0":
            return "#$0"
        members = []
        for part in token.split("/"):
            ends = [self.ORDER.index(register(name)) for name in part.split("-")]
            members += range(ends[0], ends[-1] + 1)
        return register_list("da", members) or "#$0"

    def gas(self):
        return register_list("da", self.members) or "#0x0"


class FpList(Operand):
    def __init__(self, members):
        self.members = sorted(set(members))

    def text(self):
        return register_list(["fp"], self.members) or "#$0"

    def read(self, tokens):
        token = tokens.popleft()
        if token == "#0":
            return "#$0"
        members = []
        for part in token.split("/"):
            ends = [int(re.fullmatch(r"%fp([0-7])", name)[1]) for name in part.split("-")]
            members += range(ends[0], ends[-1] + 1)
        return register_list(["fp"], members)

    def gas(self):
        return register_list(["fp"], self.members) or "#0x0"


class ControlList(Operand):
    """The control registers of the FPU: 4 FPCR, 2 FPSR, 1 FPIAR."""

    NAMES = ((4, "fpcr"), (2, "fpsr"), (1, "fpiar"))

    def __init__(self, select):
        self.select = select

    def text(self):
        return "/".join(name for bit, name in self.NAMES if self.select & bit)

    def read(self, tokens):
        token = tokens.popleft()
        names = [register(part) for part in token.split("/")]
        return "/".join(name for _, name in self.NAMES if name in names)


class Pair(Operand):
    def __init__(self, first, second):
        self.first, self.second = first, second

    def place(self, here):
        self.first.place(here)
        self.second.place(here)

    def text(self):
        return f"{self.first.text()}:{self.second.text()}"

    def read(self, tokens):
        first = self.first.read(tokens)
        return f"{first}:{self.second.read(tokens)}"

    def gas(self):
        return f"{self.first.gas()}:{self.second.gas()}"


class Pointer(Operand):
    """(Rn) of CAS2, which objdump writes as `@(%d0)` or `%a0@`."""

    def __init__(self, name):
        self.name = name

    def text(self):
        return f"({self.name})"

    def read(self, tokens):
        token = tokens.popleft()
        found = re.fullmatch(r"@\((%d[0-7])\)|(%\w+)@", token)
        expect(found, token)
        return f"({register(found[1] or found[2])})"


class BitField(Operand):
    def __init__(self, ea, offset, width):
        self.ea_operand, self.offset, self.width = ea, offset, width

    def place(self, here):
        self.ea_operand.place(here)

    def text(self):
        return f"{self.ea_operand.text()}{{{self.offset}:{self.width}}}"

    def read(self, tokens):
        ea = self.ea_operand.read(tokens)
        offset, width = tokens.popleft(), tokens.popleft()
        offset = register(offset) if offset[0] == "%" else str(int(offset))
        # binutils prints the width field: 0 means 32 (PRM BFTST).
        width = register(width) if width[0] == "%" else str(int(width) or 32)
        return f"{ea}{{{offset}:{width}}}"

    def gas(self):
        return f"{self.ea_operand.gas()}{{{self.offset}:{self.width}}}"


class KFactor(Operand):
    """The destination of FMOVE.P with a static or dynamic k-factor."""

    def __init__(self, ea, k):
        self.ea_operand, self.k = ea, k

    def place(self, here):
        self.ea_operand.place(here)

    def suffix(self, k):
        return "{" + (k if isinstance(k, str) else f"#{k}") + "}"

    def text(self):
        return self.ea_operand.text() + self.suffix(self.k)

    def read(self, tokens):
        if isinstance(self.k, str):
            ea = self.ea_operand.read(tokens)
            return ea + self.suffix(register(tokens.popleft()))
        found = re.fullmatch(r"(.*)\{#(-?\d+)\}", tokens.popleft())
        expect(found, "k-factor")
        return self.ea_operand.read(collections.deque([found[1]])) + self.suffix(int(found[2]))

    def gas(self):
        return self.ea_operand.gas() + self.suffix(self.k)


class Ins:
    """An instruction: its mnemonic, the operands in the order of the text, and
    its words, where an operand stands for its extension words."""

    def __init__(self, name, operands, code):
        self.name, self.operands, self.code = name, operands, code

    def encode(self, here):
        self.here = here
        words = []
        for operand in self.operands:
            operand.place(here)
        for part in self.code:
            if isinstance(part, int):
                words.append(part)
            else:
                part.place(here)
                part.pc = here + 2 * len(words)
                words += part.words()
        self.data = b"".join(word.to_bytes(2, "big") for word in words)
        return self.data

    def text(self):
        return f"{self.name} {','.join(operand.text() for operand in self.operands)}".rstrip()


class Unknown:
    """A word that is no instruction of the profile; `full` adds the words that
    tell it, for the check with objdump."""

    def __init__(self, word, why, extension=()):
        self.word, self.why, self.extension = word, why, list(extension)

    def encode(self, here):
        self.data = self.word.to_bytes(2, "big")
        self.full = self.data + b"".join(word.to_bytes(2, "big") for word in self.extension)
        return self.data

    def text(self):
        return "?"


# The mnemonics of objdump have no dot, and no `.w` for some branches.

NAME_SIZES = {}
BRANCHES = set()


def sized(sizes, *names):
    for name in names:
        NAME_SIZES[name] = sizes


sized("bwl", "ori", "andi", "subi", "addi", "eori", "cmpi", "move", "negx", "clr", "neg", "not", "tst")
sized("bwl", "addq", "subq", "add", "sub", "or", "and", "eor", "cmp", "addx", "subx", "cmpm", "moves")
sized("bwl", "asl", "asr", "lsl", "lsr", "rol", "ror", "roxl", "roxr", "cas", "chk2", "cmp2")
sized("wl", "movea", "adda", "suba", "cmpa", "movem", "movep", "ext", "link", "cas2", "chk")
sized("b", "extb")
sized("wl", "muls", "mulu", "divs", "divu")
sized("bwl", "tblu", "tbls", "tblun", "tblsn")
NAME_SIZES["extb"] = "l"
sized("swl", "bra", "bsr", *(f"b{cc}" for cc in CONDITIONS[2:]))
for cc in CONDITIONS:
    sized(("", "w", "l"), f"trap{cc}")
for cc in FPU_CONDITIONS:
    sized(("", "w", "l"), f"ftrap{cc}")
for cc in MMU_CONDITIONS:
    sized(("", "w", "l"), f"ptrap{cc}")
BRANCHES.update(f"fb{cc}" for cc in FPU_CONDITIONS)
BRANCHES.update(f"pb{cc}" for cc in MMU_CONDITIONS)

FPU_MONADIC = {
    "fint": 0x01, "fsinh": 0x02, "fintrz": 0x03, "fsqrt": 0x04, "flognp1": 0x06, "fetoxm1": 0x08, "ftanh": 0x09,
    "fatan": 0x0A, "fasin": 0x0C, "fatanh": 0x0D, "fsin": 0x0E, "ftan": 0x0F, "fetox": 0x10, "ftwotox": 0x11,
    "ftentox": 0x12, "flogn": 0x14, "flog10": 0x15, "flog2": 0x16, "fabs": 0x18, "fcosh": 0x19, "fneg": 0x1A,
    "facos": 0x1C, "fcos": 0x1D, "fgetexp": 0x1E, "fgetman": 0x1F,
}
FPU_DYADIC = {
    "fmove": 0x00, "fdiv": 0x20, "fmod": 0x21, "fadd": 0x22, "fmul": 0x23, "fsgldiv": 0x24, "frem": 0x25,
    "fscale": 0x26, "fsglmul": 0x27, "fsub": 0x28, "fcmp": 0x38,
}
# The instructions of the 68040 that round to single or double precision.
FPU_ROUNDED = {
    "fsmove": 0x40, "fssqrt": 0x41, "fdmove": 0x44, "fdsqrt": 0x45, "fsabs": 0x58, "fsneg": 0x5A, "fdabs": 0x5C,
    "fdneg": 0x5E, "fsdiv": 0x60, "fsadd": 0x62, "fsmul": 0x63, "fddiv": 0x64, "fdadd": 0x66, "fdmul": 0x67,
    "fssub": 0x68, "fdsub": 0x6C,
}
# The source formats of the FPU by their number.
FORMATS = "lsxpwdb"
for name in (*FPU_MONADIC, *FPU_DYADIC, *FPU_ROUNDED, "ftst"):
    sized("lsxpwdb", name)
sized("x", "fsincos", "fmovecr")
NAME_SIZES["fsincos"] = "lsxpwdb"
sized("xl", "fmovem")


def mnemonic(name, operands):
    """The mnemonic of the plugin for the one of objdump."""
    found = re.fullmatch(r"(div[us])(l?)l", name)
    if found:
        # objdump: `divul` is 64 by 32 bits and `divull` 32 by 32.
        parts = split_operands(operands)
        short = found[2] and len(parts) == 3 and parts[1] != parts[2]
        return found[1] + ("l.l" if short else ".l")
    special = {"mulul": "mulu.l", "mulsl": "muls.l", "extbl": "extb.l"}
    if name in special:
        return special[name]
    if name in ("pmove", "pmovefd"):
        sizes = {"srp": "d", "crp": "d", "drp": "d", "cal": "b", "val": "b", "scc": "b", "tc": "l", "tt0": "l", "tt1": "l"}
        registers = re.findall(r"%([a-z]+[0-9]?)\b", operands)
        named = [each for each in registers if not re.fullmatch(r"[da][0-7]|fp|sp|pc|zpc", each)]
        return f"{name}.{sizes.get(named[-1], 'w')}"
    if name in BRANCHES:
        return f"{name}.w"
    if name[:-1] in BRANCHES and name[-1] == "l":
        return f"{name[:-1]}.l"
    if name not in NAME_SIZES or "" not in NAME_SIZES[name]:
        base, size = name[:-1], name[-1]
        if base in NAME_SIZES and size in NAME_SIZES[base]:
            return f"{base}.{size}"
    return name


def split_operands(text):
    parts, depth, start = [], 0, 0
    for at, char in enumerate(text):
        depth += (char in "({") - (char in ")}")
        if char == "," and not depth:
            parts.append(text[start:at])
            start = at + 1
    return [*parts, text[start:]] if text else []


def convert(ins, line):
    """The text of objdump in the syntax of the plugin."""
    name, _, operands = line.partition(" ")
    operands = operands.strip()
    tokens = collections.deque(split_operands(operands))
    # objdump writes the one register of a 32 by 32 division twice (PRM DIVU:
    # equal registers give the quotient only).
    if name in ("divsll", "divull") and len(tokens) == 3 and tokens[1] == tokens[2]:
        tokens.pop()
    try:
        parts = [operand.read(tokens) for operand in ins.operands]
    except IndexError as error:
        raise Mismatch("too few operands") from error
    expect(not tokens, line)
    shown = mnemonic(name, operands)
    # objdump writes both sizes of a PBcc alike.
    if re.fullmatch(r"pb\w\w\.w", shown) and len(ins.data) == 6:
        shown = shown[:-1] + "l"
    return f"{shown} {','.join(parts)}".rstrip()


# The instructions of each profile.


class Profile:
    def __init__(self, name):
        self.name = name
        self.m010 = name != "68000"
        self.m020 = name in ("68020", "68030", "68040")
        # What the 68020 and CPU32 added to the integer unit.
        self.long = self.m020 or name == "cpu32"
        self.counts = collections.Counter()

    def turn(self, key, values):
        """The values in turn, one sequence for each key."""
        self.counts[key] += 1
        return values[(self.counts[key] - 1) % len(values)]

    def d(self):
        return D(self.turn("d", range(8)))

    def a(self):
        return A(self.turn("a", [1, 2, 3, 4, 5, 6, 7, 0]))

    def an(self):
        return self.turn("base", [0, 1, 2, 3, 4, 5, 6, 7])

    def index(self):
        plain = [("d1", "w", 1), ("d0", "l", 1), ("a2", "w", 1), ("a7", "l", 1), ("d6", "l", 1), ("a6", "w", 1)]
        scaled = [("d5", "w", 2), ("a3", "l", 4), ("d7", "l", 8), ("d2", "w", 1), ("a0", "w", 8), ("d4", "l", 2)]
        return Index(*self.turn("index", plain[:3] + scaled + plain[3:] if self.long else plain))

    def indexed(self, pc=False):
        """One form of the indexed mode, the brief ones in turn with the full
        ones of the processors that have them."""
        n = None if pc else self.an()
        kind = self.turn(f"indexed{pc}", range(8)) if self.long else 0
        if kind in (0, 1, 3, 5):
            return Brief(n, self.index(), self.turn("d8", [4, 0, -2, 0x7F, -0x80, 0x10]))
        forms = [
            {"bd": ("w", 0x1000)},
            {"bd": ("l", 0x12345678)},
            {"bd": ("w", -8), "suppressed": True},
            {"index": None, "bd": ("l", 0x8000)},
        ]
        if self.m020:
            forms += [
                {"bd": ("w", 0x10), "indirect": "pre", "od": ("w", 4)},
                {"indirect": "post", "od": ("l", -0x10000)},
                {"index": None, "bd": ("w", -4), "indirect": "pre"},
                {"bd": ("l", 0x20000), "indirect": "post"},
            ]
        form = dict(self.turn(f"full{pc}", forms))
        index = form.pop("index") if "index" in form else self.index()
        return Full(n, index, **form)

    def immediate(self, size):
        values = {
            "b": [0xA, 0, 0xFF, 0x7F, 0x80, 0x12],
            "w": [0xFFFF, 0x1234, 0x8000, 0x7FFF, 0x100, 0x2700],
            "l": [0x12345678, 0x80000000, 0x7FFFFFFF, 0x100, 0xFFFFFF00, 0x10000],
        }
        return Immediate(size, self.turn(f"imm{size}", values[size]))

    def ea(self, mode, size="w"):
        if mode == "dn":
            return self.d()
        if mode == "an":
            return self.a()
        if mode in ("ind", "post", "pre"):
            return Indirect(self.an(), {"ind": "", "post": "+", "pre": "-"}[mode])
        if mode == "disp":
            return Disp(self.an(), self.turn("d16", [0x10, -4, 0, 0x7FFF, -0x8000, 0x1234, -1, 0x200]))
        if mode in ("idx", "pcx"):
            return self.indexed(mode == "pcx")
        if mode == "absw":
            return Absolute("w", self.turn("absw", [0x1234, 0, 0x7FFF, 0x8000, 0x400, 0xFFFC]))
        if mode == "absl":
            return Absolute("l", self.turn("absl", [0xDFF000, 0x1000, 0, 0x12345678, 0x8000, 0xFFFFFFFE]))
        if mode == "pc":
            return PcDisp(self.turn("pc16", [0x10, -0x20, 0x1234, 0, -2, 0x7FF0, -0x8000]))
        return self.immediate(size)


def full_extension_words(p):
    """Every combination of the fields of the full extension word (PRM 2.2),
    with LEA: the base and the index suppressed or not, the three sizes of the
    base displacement, and every memory indirection with every size of the
    outer displacement. CPU32 has no memory indirection."""
    if not p.long:
        return
    outer = [None, ("w", 0), ("l", 0)]
    words = [0, -4, 0x1234, -0x8000, 0x7FFF]
    longs = [0, 0x12345678, -0x10000, 0x7FFFFFFF, -4]
    for pc, suppressed, indexed, base_size in itertools.product((False, True), (False, True), (True, False), (None, "w", "l")):
        kinds = [(None, None)]
        if p.m020:
            kinds += [("pre", od) for od in outer]
            if indexed:
                kinds += [("post", od) for od in outer]
        for indirect, od in kinds:
            n = None if pc else p.an()
            bd = base_size and (base_size, p.turn(f"grid{base_size}", words if base_size == "w" else longs))
            if od:
                od = (od[0], p.turn(f"outer{od[0]}", words if od[0] == "w" else longs))
            address = Full(n, p.index() if indexed else None, bd, indirect, od, suppressed)
            address.degenerate = True
            an = p.a()
            yield Ins("lea", [address, an], [0x41C0 | int(an.name[1]) << 9 | address.ea, address])


def arithmetic(p):
    """Immediate operations, MOVE and the dyadic instructions."""
    for name, code in (("ori", 0x0000), ("andi", 0x0200), ("subi", 0x0400), ("addi", 0x0600), ("eori", 0x0A00), ("cmpi", 0x0C00)):
        for bits, size in enumerate("bwl"):
            modes = DATA_ALTERABLE + (["pc", "pcx"] if name == "cmpi" and p.long else [])
            for mode in modes:
                source, ea = p.immediate(size), p.ea(mode, size)
                yield Ins(f"{name}.{size}", [source, ea], [code | bits << 6 | ea.ea, source, ea])
    for name, code in (("ori", 0x003C), ("andi", 0x023C), ("eori", 0x0A3C)):
        for size, register_name, value in (("b", "ccr", 0x1F), ("w", "sr", 0x2700)):
            for each in (value, value ^ (0xFF if size == "b" else 0xF8FF)):
                source = Immediate(size, each)
                yield Ins(f"{name}.{size}", [source, Name(register_name)], [code | (size == "w") << 6, source])
    for size, top in (("b", 1), ("w", 3), ("l", 2)):
        sources = [mode for mode in ALL if size != "b" or mode != "an"]
        for place in range(max(len(sources), len(DATA_ALTERABLE))):
            source = p.ea(sources[place % len(sources)], size)
            target = p.ea(DATA_ALTERABLE[(place * 3 + 1) % len(DATA_ALTERABLE)], size)
            yield move(size, top, source, target)
        for place, mode in enumerate(DATA_ALTERABLE):
            source = p.ea(sources[(place * 5 + 2) % len(sources)], size)
            yield move(size, top, source, p.ea(mode, size))
    for size, top in (("w", 3), ("l", 2)):
        for mode in ALL:
            source, target = p.ea(mode, size), p.a()
            yield Ins(f"movea.{size}", [source, target], [top << 12 | int(target.name[1]) << 9 | 0x40 | source.ea, source])
    for name, code, data_only in (("or", 0x8000, True), ("sub", 0x9000, False), ("cmp", 0xB000, False), ("and", 0xC000, True), ("add", 0xD000, False)):
        for bits, size in enumerate("bwl"):
            for mode in DATA if data_only else [mode for mode in ALL if size != "b" or mode != "an"]:
                ea, dn = p.ea(mode, size), p.d()
                yield Ins(f"{name}.{size}", [ea, dn], [code | int(dn.name[1]) << 9 | bits << 6 | ea.ea, ea])
            if name != "cmp":
                for mode in MEMORY_ALTERABLE:
                    dn, ea = p.d(), p.ea(mode, size)
                    yield Ins(f"{name}.{size}", [dn, ea], [code | int(dn.name[1]) << 9 | (4 + bits) << 6 | ea.ea, ea])
    for bits, size in enumerate("bwl"):
        for mode in DATA_ALTERABLE:
            dn, ea = p.d(), p.ea(mode, size)
            yield Ins(f"eor.{size}", [dn, ea], [0xB100 | int(dn.name[1]) << 9 | bits << 6 | ea.ea, ea])
    for name, code in (("suba", 0x90C0), ("cmpa", 0xB0C0), ("adda", 0xD0C0)):
        for size in "wl":
            for mode in ALL:
                source, target = p.ea(mode, size), p.a()
                word = code | int(target.name[1]) << 9 | (size == "l") << 8 | source.ea
                yield Ins(f"{name}.{size}", [source, target], [word, source])
    for name, code in (("addq", 0x5000), ("subq", 0x5100)):
        for bits, size in enumerate("bwl"):
            for mode in ALTERABLE:
                if mode == "an" and size == "b":
                    continue
                value, ea = p.turn("quick", range(1, 9)), p.ea(mode, size)
                yield Ins(f"{name}.{size}", [Number(value), ea], [code | (value & 7) << 9 | bits << 6 | ea.ea, ea])
    for value in (0, 1, 0x7F, -0x80, -1, 0x12, -0x12, 4):
        dn = p.d()
        yield Ins("moveq", [Number(value, "signed", 8), dn], [0x7000 | int(dn.name[1]) << 9 | value & 0xFF])


def move(size, top, source, target):
    mode, reg = target.ea >> 3, target.ea & 7
    return Ins(f"move.{size}", [source, target], [top << 12 | reg << 9 | mode << 6 | source.ea, source, target])


def pairs(p):
    """Instructions with two registers or two addresses of one kind."""
    for name, code, sizes, step in (("addx", 0xD100, "bwl", "-"), ("subx", 0x9100, "bwl", "-"), ("abcd", 0xC100, "", "-"), ("sbcd", 0x8100, "", "-"), ("cmpm", 0xB108, "bwl", "+")):
        for bits, size in enumerate(sizes or " "):
            full = f"{name}.{size}" if sizes else name
            forms = (1,) if name == "cmpm" else (0, 1)
            for memory in forms:
                for x, y in ((0, 1), (7, 6), (3, 3)):
                    make = (lambda n: Indirect(n, step)) if memory else D
                    word = code | y << 9 | (bits << 6 if sizes else 0) | x
                    if memory and name != "cmpm":
                        word |= 8
                    yield Ins(full, [make(x), make(y)], [word])
    for code, first, second in ((0xC140, D, D), (0xC148, A, A), (0xC188, D, A)):
        for x, y in ((0, 1), (7, 6), (5, 0)):
            yield Ins("exg", [first(x), second(y)], [code | x << 9 | y])


def unary(p):
    """The instructions of line 4."""
    for name, code in (("negx", 0x4000), ("clr", 0x4200), ("neg", 0x4400), ("not", 0x4600)):
        for bits, size in enumerate("bwl"):
            for mode in DATA_ALTERABLE:
                ea = p.ea(mode, size)
                yield Ins(f"{name}.{size}", [ea], [code | bits << 6 | ea.ea, ea])
    for bits, size in enumerate("bwl"):
        modes = DATA_ALTERABLE
        if p.long:
            # An, PC and immediate operands of TST came with the 68020.
            modes = ALL if size != "b" else DATA
        for mode in modes:
            ea = p.ea(mode, size)
            yield Ins(f"tst.{size}", [ea], [0x4A00 | bits << 6 | ea.ea, ea])
    for name, code, modes in (("nbcd", 0x4800, DATA_ALTERABLE), ("tas", 0x4AC0, DATA_ALTERABLE), ("pea", 0x4840, CONTROL), ("jsr", 0x4E80, CONTROL), ("jmp", 0x4EC0, CONTROL)):
        for mode in modes:
            ea = p.ea(mode)
            yield Ins(name, [ea], [code | ea.ea, ea])
    for mode in CONTROL:
        ea, an = p.ea(mode), p.a()
        yield Ins("lea", [ea, an], [0x41C0 | int(an.name[1]) << 9 | ea.ea, ea])
    for mode in DATA_ALTERABLE:
        ea = p.ea(mode)
        yield Ins("move.w", [Name("sr"), ea], [0x40C0 | ea.ea, ea])
    if p.m010:
        for mode in DATA_ALTERABLE:
            ea = p.ea(mode)
            yield Ins("move.w", [Name("ccr"), ea], [0x42C0 | ea.ea, ea])
    for name, code in (("ccr", 0x44C0), ("sr", 0x46C0)):
        for mode in DATA:
            ea = p.ea(mode)
            yield Ins("move.w", [ea, Name(name)], [code | ea.ea, ea])
    for n in range(8):
        yield Ins("swap", [D(n)], [0x4840 | n])
        yield Ins("ext.w", [D(n)], [0x4880 | n])
        yield Ins("ext.l", [D(n)], [0x48C0 | n])
        if p.long:
            yield Ins("extb.l", [D(n)], [0x49C0 | n])
        value = (-8, 0x10, 0, 0x7FFF, -0x8000, -0x100, 0x1234, -2)[n]
        yield Ins("link.w", [A(n), Number(value, "signed")], [0x4E50 | n, value & 0xFFFF])
        yield Ins("unlk", [A(n)], [0x4E58 | n])
        yield Ins("move.l", [A(n), Name("usp")], [0x4E60 | n])
        yield Ins("move.l", [Name("usp"), A(n)], [0x4E68 | n])
    if p.long:
        for n, value in enumerate((-8, 0x10, 0, -0x10000, 0x12345678, -0x80000000, 0x7FFFFFFF, -1)):
            words = split_words(value & ADDRESS, 2)
            yield Ins("link.l", [A(n), Number(value, "signed", 32)], [0x4808 | n, *words])
    for n in range(16):
        yield Ins("trap", [Number(n)], [0x4E40 | n])
    for name, word in (("reset", 0x4E70), ("nop", 0x4E71), ("rte", 0x4E73), ("rts", 0x4E75), ("trapv", 0x4E76), ("rtr", 0x4E77), ("illegal", 0x4AFC)):
        yield Ins(name, [], [word])
    for value in (0x2700, 0, 0xFFFF):
        yield Ins("stop", [Number(value, "unsigned")], [0x4E72, value])
    if p.m010:
        for value in (8, -2, 0, 0x7FFF, -0x8000):
            yield Ins("rtd", [Number(value, "signed")], [0x4E74, value & 0xFFFF])
        for n in range(8):
            yield Ins("bkpt", [Number(n, prefix="")], [0x4848 | n])
    if p.name == "cpu32":
        yield Ins("bgnd", [], [0x4AFA])
        for value in (0x2700, 0, 0xFFFF):
            yield Ins("lpstop", [Number(value, "unsigned")], [0xF800, 0x01C0, value])


def moves(p):
    """MOVEM, MOVEP, MOVES, MOVEC."""
    lists = [
        [0], [7], [8], [15], [0, 1, 2], [0, 2, 3, 15], range(16), range(8), range(8, 16), [1, 3, 5, 7],
        [7, 8], [6, 7, 8, 9], [], [0, 15], [2, 3, 4, 10, 11, 14],
    ]
    for size in "wl":
        for direction, modes in ((0, CONTROL_ALTERABLE + ["pre"]), (1, CONTROL + ["post"])):
            for mode in modes:
                yield movem(size, direction, p.turn("list", lists), p.ea(mode))
        for members in lists:
            yield movem(size, 0, members, Indirect(p.an(), "-"))
            yield movem(size, 1, members, Indirect(p.an(), "+"))
        for members in lists:
            yield movem(size, p.turn("direction", [0, 1]), members, p.ea("ind"))
    for opmode in (4, 5, 6, 7):
        name = "movep." + "wl"[opmode & 1]
        for value in (0x10, -4, 0, 0x7FFF):
            dn, ea = p.d(), Disp(p.an(), value)
            operands = [ea, dn] if opmode < 6 else [dn, ea]
            yield Ins(name, operands, [int(dn.name[1]) << 9 | opmode << 6 | 8 | ea.n, ea])
    if not p.m010:
        return
    for bits, size in enumerate("bwl"):
        for direction in (0, 1):
            for mode in MEMORY_ALTERABLE:
                ea, rn = p.ea(mode), p.turn("moves", [D, A])(p.turn("movesn", range(8)))
                word = rn.ea >> 3 << 15 | (rn.ea & 7) << 12 | direction << 11
                operands = [rn, ea] if direction else [ea, rn]
                yield Ins(f"moves.{size}", operands, [0x0E00 | bits << 6 | ea.ea, word, ea])
    for name, (code, profiles) in MOVEC.items():
        if p.name not in profiles.split():
            continue
        for direction in (0, 1):
            for make in (D, A):
                rn = make(p.turn("movec", range(8)))
                word = rn.ea >> 3 << 15 | (rn.ea & 7) << 12 | code
                operands = [rn, Name(name)] if direction else [Name(name), rn]
                yield Ins("movec", operands, [0x4E7A | direction, word])


def movem(size, direction, members, ea):
    members = list(members)
    # The mask of the predecrement mode starts with a7 (PRM MOVEM).
    predecrement = ea.ea >> 3 == 4
    mask = sum(1 << (15 - n if predecrement else n) for n in members)
    operands = [ea, RegisterList(members)] if direction else [RegisterList(members), ea]
    word = 0x4880 | direction << 10 | (size == "l") << 6 | ea.ea
    return Ins(f"movem.{size}", operands, [word, mask, ea])


def bits_and_shifts(p):
    for kind, name in enumerate(("btst", "bchg", "bclr", "bset")):
        modes = DATA if name == "btst" else DATA_ALTERABLE
        for mode in modes:
            dn, ea = p.d(), p.ea(mode, "b")
            yield Ins(name, [dn, ea], [0x0100 | int(dn.name[1]) << 9 | kind << 6 | ea.ea, ea])
        for mode in modes:
            if mode == "imm":
                continue
            value, ea = p.turn("bit", [0, 7, 31, 3, 15, 8, 1]), p.ea(mode, "b")
            yield Ins(name, [Number(value), ea], [0x0800 | kind << 6 | ea.ea, value, ea])
    for kind, name in enumerate(("as", "ls", "rox", "ro")):
        for direction, letter in ((0, "r"), (1, "l")):
            full = name + letter
            for bits, size in enumerate("bwl"):
                for immediate in (1, 0):
                    for _ in range(2):
                        count = p.turn("count", range(8))
                        dn = p.d()
                        word = 0xE000 | count << 9 | direction << 8 | bits << 6 | kind << 3 | int(dn.name[1])
                        if immediate:
                            yield Ins(f"{full}.{size}", [Number(count or 8), dn], [word])
                        else:
                            yield Ins(f"{full}.{size}", [D(count), dn], [word | 0x20])
            for mode in MEMORY_ALTERABLE:
                ea = p.ea(mode)
                yield Ins(f"{full}.w", [ea], [0xE0C0 | kind << 9 | direction << 8 | ea.ea, ea])


def branches(p):
    names = ["bra", "bsr"] + [f"b{cc}" for cc in CONDITIONS[2:]]
    for condition, name in enumerate(names):
        opcode = 0x6000 | condition << 8
        for distance in (p.turn("short", [0x10, -0x10, 0x7E, 2]), p.turn("short", [0x10, -0x10, 0x7E, 2]) if condition < 4 else -0x80):
            yield Ins(f"{name}.s", [Target(distance)], [opcode | distance & 0xFF])
        for distance in (p.turn("word", [0x100, -0x100, 0x7FFE, 0, -0x8000]),):
            yield Ins(f"{name}.w", [Target(distance)], [opcode, distance & 0xFFFF])
        if p.long:
            distance = p.turn("far", [0x12345, -0x20000, 0x7FFFFFF0, 0x10000, -0x123456])
            yield Ins(f"{name}.l", [Target(distance)], [opcode | 0xFF, *split_words(distance & ADDRESS, 2)])
    if p.long:
        for name, opcode in (("bra", 0x60FF), ("bsr", 0x61FF), ("beq", 0x67FF)):
            for distance in (0x10, -0x10):
                yield Ins(f"{name}.l", [Target(distance)], [opcode, *split_words(distance & ADDRESS, 2)])
    for condition, cc in enumerate(CONDITIONS):
        for distance in (p.turn("dbf", [-2, 0x10, -0x100]), p.turn("dbf", [-2, 0x10, -0x100])):
            dn = p.d()
            yield Ins(f"db{cc}", [dn, Target(distance)], [0x50C8 | condition << 8 | int(dn.name[1]), distance & 0xFFFF])
    for condition, cc in enumerate(CONDITIONS):
        opcode = 0x50C0 | condition << 8
        modes = DATA_ALTERABLE if cc in ("t", "eq") else ["dn", p.turn("scc", MEMORY_ALTERABLE), p.turn("scc", MEMORY_ALTERABLE)]
        for mode in modes:
            ea = p.ea(mode)
            yield Ins(f"s{cc}", [ea], [opcode | ea.ea, ea])
        if p.long:
            value = p.turn("trap16", [0x1234, 0, 0xFFFF])
            yield Ins(f"trap{cc}", [], [opcode | 0x3C])
            yield Ins(f"trap{cc}.w", [Immediate("w", value)], [opcode | 0x3A, value])
            value = p.turn("trap32", [0x12345678, 0, 0xFFFFFFFF])
            yield Ins(f"trap{cc}.l", [Immediate("l", value)], [opcode | 0x3B, *split_words(value, 2)])


def multiply(p):
    for name, code in (("divu", 0x80C0), ("divs", 0x81C0), ("mulu", 0xC0C0), ("muls", 0xC1C0), ("chk", 0x4180)):
        for mode in DATA:
            ea, dn = p.ea(mode), p.d()
            yield Ins(f"{name}.w", [ea, dn], [code | int(dn.name[1]) << 9 | ea.ea, ea])
    if not p.long:
        return
    for mode in DATA:
        ea, dn = p.ea(mode, "l"), p.d()
        yield Ins("chk.l", [ea, dn], [0x4100 | int(dn.name[1]) << 9 | ea.ea, ea])
    for name, sign in (("mulu", 0), ("muls", 0x800)):
        for mode in DATA:
            ea, low = p.ea(mode, "l"), p.turn("low", range(8))
            yield Ins(f"{name}.l", [ea, D(low)], [0x4C00 | ea.ea, low << 12 | sign, ea])
            ea, low, high = p.ea(mode, "l"), p.turn("low", range(8)), p.turn("high", [2, 5, 7, 0, 3])
            yield Ins(f"{name}.l", [ea, Pair(D(high), D(low))], [0x4C00 | ea.ea, low << 12 | sign | 0x400 | high, ea])
    for name, sign in (("divu", 0), ("divs", 0x800)):
        for mode in DATA:
            ea, q = p.ea(mode, "l"), p.turn("q", range(8))
            yield Ins(f"{name}.l", [ea, D(q)], [0x4C40 | ea.ea, q << 12 | sign | q, ea])
            r = (q + 3) % 8
            ea = p.ea(mode, "l")
            yield Ins(f"{name}l.l", [ea, Pair(D(r), D(q))], [0x4C40 | ea.ea, q << 12 | sign | r, ea])
            ea = p.ea(mode, "l")
            yield Ins(f"{name}.l", [ea, Pair(D(r), D(q))], [0x4C40 | ea.ea, q << 12 | sign | 0x400 | r, ea])


def bounds_and_fields(p):
    """CHK2 and CMP2; on the 68020 family also CAS, CALLM, PACK and the bit
    fields."""
    if not p.long:
        return
    for name, flag in (("chk2", 0x800), ("cmp2", 0)):
        for bits, size in enumerate("bwl"):
            for mode in CONTROL:
                ea, rn = p.ea(mode), p.turn("bounds", [D, A])(p.turn("boundsn", range(8)))
                word = rn.ea >> 3 << 15 | (rn.ea & 7) << 12 | flag
                yield Ins(f"{name}.{size}", [ea, rn], [0x00C0 | bits << 9 | ea.ea, word, ea])
    if not p.m020:
        return
    for bits, size in enumerate("bwl", 1):
        for mode in MEMORY_ALTERABLE:
            compare, update = p.turn("dc", range(8)), p.turn("du", [1, 3, 5, 7, 0, 2])
            ea = p.ea(mode)
            yield Ins(f"cas.{size}", [D(compare), D(update), ea], [0x08C0 | bits << 9 | ea.ea, update << 6 | compare, ea])
    for bits, size in enumerate("wl", 2):
        for first, second in (((0, 2, "d1"), (1, 3, "a1")), ((7, 6, "a7"), (5, 4, "d5")), ((2, 3, "d0"), (4, 5, "d7")), ((1, 0, "a0"), (3, 2, "a3"))):
            words = [int(rn[0] == "a") << 15 | int(rn[1]) << 12 | du << 6 | dc for dc, du, rn in (first, second)]
            operands = [
                Pair(D(first[0]), D(second[0])),
                Pair(D(first[1]), D(second[1])),
                Pair(Pointer(first[2]), Pointer(second[2])),
            ]
            yield Ins(f"cas2.{size}", operands, [0x08FC | bits << 9, *words])
    for name, code in (("pack", 0x8140), ("unpk", 0x8180)):
        for memory in (0, 1):
            for x, y, value in ((0, 1, 0x3030), (7, 6, 0), (3, 3, 0xFFFF)):
                make = (lambda n: Indirect(n, "-")) if memory else D
                yield Ins(name, [make(x), make(y), Number(value, "unsigned")], [code | y << 9 | memory << 3 | x, value])
    if p.name == "68020":
        for mode in CONTROL:
            value, ea = p.turn("callm", [4, 0, 0xFF, 8]), p.ea(mode)
            yield Ins("callm", [Number(value, "unsigned", 8), ea], [0x06C0 | ea.ea, value, ea])
        for n in range(8):
            yield Ins("rtm", [D(n)], [0x06C0 | n])
            yield Ins("rtm", [A(n)], [0x06C8 | n])
    fields = [(4, 8), (0, 32), (31, 1), ("d0", "d1"), (8, "d7"), ("d6", 16), (1, 31), (17, 5)]
    for kind, name in enumerate(("bftst", "bfextu", "bfchg", "bfexts", "bfclr", "bfffo", "bfset", "bfins")):
        reads = name in ("bftst", "bfextu", "bfexts", "bfffo")
        for mode in ["dn", *(CONTROL if reads else CONTROL_ALTERABLE), "dn", "ind", "ind"]:
            offset, width = p.turn("field", fields)
            ea = p.ea(mode)
            word = field_part(offset) << 6 | field_part(width)
            operands = [BitField(ea, offset, width)]
            if name in ("bfextu", "bfexts", "bfffo", "bfins"):
                dn = p.d()
                word |= int(dn.name[1]) << 12
                operands = [dn, *operands] if name == "bfins" else [*operands, dn]
            yield Ins(name, operands, [0xE8C0 | kind << 8 | ea.ea, word, ea])


def field_part(value):
    """An offset or width of a bit field: a register has bit 5."""
    return 0x20 | int(value[1]) if isinstance(value, str) else value & 31


def tables(p):
    """TBLU, TBLS, TBLUN and TBLSN of CPU32."""
    if p.name != "cpu32":
        return
    for name, flags in (("tblu", 0), ("tbls", 0x800), ("tblun", 0x400), ("tblsn", 0xC00)):
        for bits, size in enumerate("bwl"):
            for mode in CONTROL:
                ea, dn = p.ea(mode), p.d()
                word = int(dn.name[1]) << 12 | flags | 0x100 | bits << 6
                yield Ins(f"{name}.{size}", [ea, dn], [0xF800 | ea.ea, word, ea])
            for first, second, target in ((1, 2, 0), (7, 0, 5), (3, 3, 3)):
                word = target << 12 | flags | bits << 6 | second
                yield Ins(f"{name}.{size}", [Pair(D(first), D(second)), D(target)], [0xF800 | first, word])


def on_the_68040(p):
    if p.name != "68040":
        return
    for cache, cache_name in enumerate(("nc", "dc", "ic", "bc")):
        for push, stem in ((0, "cinv"), (0x20, "cpush")):
            for scope, letter in enumerate("lpa", 1):
                opcode = 0xF400 | cache << 6 | push | scope << 3
                if letter == "a":
                    yield Ins(f"{stem}a", [Name(cache_name)], [opcode])
                    continue
                for _ in range(2):
                    n = p.an()
                    yield Ins(f"{stem}{letter}", [Name(cache_name), Indirect(n)], [opcode | n])
    for n in range(8):
        yield Ins("pflushn", [Indirect(n)], [0xF500 | n])
        yield Ins("pflush", [Indirect(n)], [0xF508 | n])
        yield Ins("ptestw", [Indirect(n)], [0xF548 | n])
        yield Ins("ptestr", [Indirect(n)], [0xF568 | n])
    yield Ins("pflushan", [], [0xF510])
    yield Ins("pflusha", [], [0xF518])
    for x, y in ((0, 1), (1, 0), (7, 6), (5, 5)):
        yield Ins("move16", [Indirect(x, "+"), Indirect(y, "+")], [0xF620 | x, 0x8000 | y << 12])
    for opmode, (step, to_absolute) in enumerate((("+", True), ("+", False), ("", True), ("", False))):
        for n, value in ((0, 0x1000), (7, 0xDFF000), (3, 0xFFFFFFF0)):
            memory, address = Indirect(n, step), Absolute("l", value)
            operands = [memory, address] if to_absolute else [address, memory]
            yield Ins("move16", operands, [0xF600 | opmode << 3 | n, address])


# The FPU of the 68881, the 68882 and the 68040 has coprocessor number 1.


def fpu_immediate(p, format_name):
    values = {
        "b": [0xFF, 0x12],
        "w": [0xFFFF, 0x1234],
        "l": [0x12345678, 0xFFFFFFFF],
        "s": [0x3F800000, 0xC0490FDB, 0],
        "d": [0x3FF0000000000000, 0x400921FB54442D18, 1],
        "x": [0x3FFF00008000000000000000, 0x40000000C90FDAA22168C235, 0],
        "p": [0x000000010000000000000000, 0x800100090000000000000001],
    }
    return Immediate(format_name, p.turn(f"float{format_name}", values[format_name]), "bytes")


def fpu_source(p, mode, format_name):
    return fpu_immediate(p, format_name) if mode == "imm" else p.ea(mode)


def fp(n):
    return Name(f"fp{n}")


def fpu_operation(p, name, opmode):
    """The forms of one operation with an FPU register as destination."""

    def operands(source, target):
        return [source] if name == "ftst" else [source, fp(target)]

    for _ in range(2):
        source, target = p.turn("fps", range(8)), p.turn("fpd", [1, 0, 7, 3, 5, 2])
        if name == "ftst":
            target = 0
        yield Ins(f"{name}.x", operands(fp(source), target), [0xF200, source << 10 | target << 7 | opmode])
    # Each source format, then each addressing mode with a format that fits.
    forms = [(p.turn("fpumode", MEMORY), format_name) for format_name in FORMATS]
    forms += [(mode, p.turn("narrow", "bwls") if mode == "dn" else p.turn("wide", FORMATS)) for mode in DATA]
    for mode, format_name in forms:
        target = 0 if name == "ftst" else p.turn("fpd", [1, 0, 7, 3, 5, 2])
        ea = fpu_source(p, mode, format_name)
        word = 0x4000 | FORMATS.index(format_name) << 10 | target << 7 | opmode
        yield Ins(f"{name}.{format_name}", operands(ea, target), [0xF200 | ea.ea, word, ea])


def fpu(p):
    if not p.m020:
        return
    for name, opmode in {**FPU_DYADIC, **FPU_MONADIC, "ftst": 0x3A}.items():
        yield from fpu_operation(p, name, opmode)
    if p.name == "68040":
        for name, opmode in FPU_ROUNDED.items():
            yield from fpu_operation(p, name, opmode)
    for n in range(8):
        yield Ins("fmove.x", [fp(n), fp(7 - n)], [0xF200, n << 10 | (7 - n) << 7])
    for cosine in range(8):
        source, sine = p.turn("fps", range(8)), p.turn("fpd", [1, 0, 7, 3, 5, 2])
        yield Ins("fsincos.x", [fp(source), Pair(fp(cosine), fp(sine))], [0xF200, source << 10 | sine << 7 | 0x30 | cosine])
    for format_name, mode in zip(FORMATS + FORMATS[:4], DATA):
        if mode == "dn" and format_name not in "bwls":
            format_name = "s"
        cosine, sine = p.turn("fps", range(8)), p.turn("fpd", [1, 0, 7, 3, 5, 2])
        ea = fpu_source(p, mode, format_name)
        word = 0x4000 | FORMATS.index(format_name) << 10 | sine << 7 | 0x30 | cosine
        yield Ins(f"fsincos.{format_name}", [ea, Pair(fp(cosine), fp(sine))], [0xF200 | ea.ea, word, ea])
    # FMOVE from an FPU register.
    for format_name in FORMATS.replace("p", ""):
        modes = DATA_ALTERABLE if format_name in "bwls" else MEMORY_ALTERABLE
        for mode in modes:
            source, ea = p.turn("fps", range(8)), p.ea(mode)
            word = 0x6000 | FORMATS.index(format_name) << 10 | source << 7
            yield Ins(f"fmove.{format_name}", [fp(source), ea], [0xF200 | ea.ea, word, ea])
    for mode, k in zip(MEMORY_ALTERABLE * 2, (0, 1, 17, -1, -4, -64, 63, 16, -17, 2, "d0", "d1", "d7", "d3")):
        source, ea = p.turn("fps", range(8)), p.ea(mode)
        field = (0x1C00 | int(k[1]) << 4) if isinstance(k, str) else (0x0C00 | k & 0x7F)
        yield Ins("fmove.p", [fp(source), KFactor(ea, k)], [0xF200 | ea.ea, 0x6000 | source << 7 | field, ea])
    for offset in (0, 1, 0x0B, 0x0C, 0x0F, 0x30, 0x32, 0x3F, 0x40, 0x7F):
        target = p.turn("fpd", [1, 0, 7, 3, 5, 2])
        yield Ins("fmovecr.x", [Number(offset, "unsigned", 8), fp(target)], [0xF200, 0x5C00 | target << 7 | offset])
    yield from fpu_control(p)
    yield from fpu_multiple(p)
    yield from fpu_conditions(p)


def fpu_control(p):
    """FMOVE and FMOVEM of FPCR, FPSR and FPIAR."""
    for select in (4, 2, 1):
        for direction in (0, 1):
            modes = [mode for mode in (ALTERABLE if direction else ALL) if mode != "an" or select == 1]
            for mode in modes:
                ea = p.ea(mode, "l")
                word = 0x8000 | direction << 13 | select << 10
                operands = [ControlList(select), ea] if direction else [ea, ControlList(select)]
                yield Ins("fmove.l", operands, [0xF200 | ea.ea, word, ea])
    for select in (6, 5, 3, 7):
        for direction in (0, 1):
            for mode in MEMORY_ALTERABLE if direction else [mode for mode in MEMORY if mode != "imm"]:
                ea = p.ea(mode, "l")
                word = 0x8000 | direction << 13 | select << 10
                operands = [ControlList(select), ea] if direction else [ea, ControlList(select)]
                yield Ins("fmovem.l", operands, [0xF200 | ea.ea, word, ea])
    for select, values in ((6, [0x30, 0x0F000000]), (5, [0, 0x10000]), (3, [0x80000000, 1]), (7, [0x80, 0, 0xFFFFFFFF])):
        ea = Longwords(values)
        yield Ins("fmovem.l", [ea, ControlList(select)], [0xF200 | ea.ea, 0x8000 | select << 10, ea])


def fpu_multiple(p):
    """FMOVEM of the FPU registers. The list has fp0 in bit 7, and in bit 0
    with predecrement (PRM FMOVEM)."""
    lists = [[0], [7], [0, 1, 2], [0, 2], range(8), [1, 3, 5, 7], [], [2, 3, 4, 6, 7], [0, 7]]
    for direction, modes in ((0, CONTROL + ["post"]), (1, CONTROL_ALTERABLE + ["pre"])):
        for mode in modes:
            for dynamic in (0, 1):
                members = list(p.turn("fplist", lists))
                ea = p.ea(mode)
                predecrement = mode == "pre"
                if dynamic:
                    n = p.turn("fpdyn", range(8))
                    listed, bits = D(n), n << 4
                else:
                    listed, bits = FpList(members), sum(1 << (n if predecrement else 7 - n) for n in members)
                word = 0xC000 | direction << 13 | (dynamic | (0 if predecrement else 2)) << 11 | bits
                operands = [listed, ea] if direction else [ea, listed]
                yield Ins("fmovem.x", operands, [0xF200 | ea.ea, word, ea])
    for members in lists:
        for direction, step in ((1, "-"), (0, "+")):
            ea = Indirect(p.an(), step)
            bits = sum(1 << (n if step == "-" else 7 - n) for n in members)
            word = 0xC000 | direction << 13 | (0 if step == "-" else 2) << 11 | bits
            operands = [FpList(members), ea] if direction else [ea, FpList(members)]
            yield Ins("fmovem.x", operands, [0xF200 | ea.ea, word, ea])


def coprocessor_conditions(p, stem, names, base):
    """The conditional instructions of the coprocessor at `base`."""
    for condition, cc in enumerate(names):
        distance = p.turn(f"{stem}w", [0x100, -0x10, 4, 0x7FFE, -0x8000])
        yield Ins(f"{stem}b{cc}.w", [Target(distance)], [base | 0x80 | condition, distance & 0xFFFF])
        distance = p.turn(f"{stem}l", [0x12344, -0x20000, 0x1000000, -0x123456])
        yield Ins(f"{stem}b{cc}.l", [Target(distance)], [base | 0xC0 | condition, *split_words(distance & ADDRESS, 2)])
        distance = p.turn(f"{stem}db", [-4, 0x10, -0x100, 0x7FF0])
        dn = p.d()
        yield Ins(f"{stem}db{cc}", [dn, Target(distance, 4)], [base | 0x48 | int(dn.name[1]), condition, distance & 0xFFFF])
        modes = DATA_ALTERABLE if cc in ("eq", "bs") else ["dn", p.turn(f"{stem}s", MEMORY_ALTERABLE)]
        for mode in modes:
            ea = p.ea(mode)
            yield Ins(f"{stem}s{cc}", [ea], [base | 0x40 | ea.ea, condition, ea])
        value = p.turn("trap16", [0x1234, 0, 0xFFFF])
        yield Ins(f"{stem}trap{cc}", [], [base | 0x7C, condition])
        yield Ins(f"{stem}trap{cc}.w", [Immediate("w", value)], [base | 0x7A, condition, value])
        value = p.turn("trap32", [0x12345678, 0, 0xFFFFFFFF])
        yield Ins(f"{stem}trap{cc}.l", [Immediate("l", value)], [base | 0x7B, condition, *split_words(value, 2)])


def state_frames(p, stem, base):
    """FSAVE, FRESTORE, PSAVE and PRESTORE."""
    for mode in CONTROL_ALTERABLE + ["pre"]:
        ea = p.ea(mode)
        yield Ins(f"{stem}save", [ea], [base | 0x100 | ea.ea, ea])
    for mode in CONTROL + ["post"]:
        ea = p.ea(mode)
        yield Ins(f"{stem}restore", [ea], [base | 0x140 | ea.ea, ea])


def fpu_conditions(p):
    yield from coprocessor_conditions(p, "f", FPU_CONDITIONS, 0xF200)
    yield Ins("fnop", [], [0xF280, 0])
    yield from state_frames(p, "f", 0xF200)


# The PMMU of the 68851 and the MMU of the 68030 have coprocessor number 0.


def function_code(p):
    """A function code operand and its field (PRM PFLUSH)."""
    immediates = range(16) if p.name == "68020" else range(8)
    kind = p.turn("fc", range(4))
    if kind < 2:
        name = ("sfc", "dfc")[kind]
        return Name(name), kind
    if kind == 2:
        n = p.turn("fcd", range(8))
        return D(n), 8 | n
    value = p.turn("fcn", list(immediates))
    return Number(value), 16 | value


def mmu_move(p, name, ea, register_name, extension, to_memory, alias=None):
    target = Name(register_name, alias)
    operands = [target, ea] if to_memory else [ea, target]
    size = {"srp": "d", "crp": "d", "drp": "d", "cal": "b", "val": "b", "scc": "b", "tc": "l", "tt0": "l", "tt1": "l"}
    return Ins(f"{name}.{size.get(register_name, 'w')}", operands, [0xF000 | ea.ea, extension, ea])


def mmu_source(p, mode, register_name):
    """The operand of PMOVE to a register: an immediate has its size."""
    if mode != "imm":
        return p.ea(mode)
    size = {"srp": "d", "crp": "d", "drp": "d", "cal": "b", "val": "b", "scc": "b", "tc": "l"}.get(register_name, "w")
    values = {"b": 0x12, "w": 0x8000, "l": 0x80000001, "d": 0x1122334455667788}
    return Immediate(size, values[size], "bytes")


def pmmu(p):
    """The 68851."""
    if p.name != "68020":
        return
    registers = {"tc": 0x4000, "drp": 0x4400, "srp": 0x4800, "crp": 0x4C00, "cal": 0x5000, "val": 0x5400, "scc": 0x5800, "ac": 0x5C00, "psr": 0x6000}
    registers.update({f"bad{n}": 0x7000 | n << 2 for n in range(8)})
    registers.update({f"bac{n}": 0x7400 | n << 2 for n in range(8)})
    for register_name, extension in registers.items():
        # Dn and An hold no root pointer.
        wide = register_name in ("srp", "crp", "drp")
        narrow = register_name in ("cal", "val", "scc")
        for to_memory in (0, 1):
            modes = [mode for mode in (ALTERABLE if to_memory else ALL) if not (wide and mode in ("dn", "an")) and not (narrow and mode == "an")]
            if register_name not in ("tc", "crp", "cal", "psr"):
                modes = [p.turn("pmove", modes), p.turn("pmove", modes)]
            for mode in modes:
                ea = p.ea(mode) if to_memory else mmu_source(p, mode, register_name)
                yield mmu_move(p, "pmove", ea, register_name, extension | to_memory << 9, to_memory)
    for mode in ALTERABLE:
        yield mmu_move(p, "pmove", p.ea(mode), "pcsr", 0x6600, 1)
    yield from mmu_common(p, shared=True)
    for mode in MEMORY:
        # A root pointer has 64 bits, also as an immediate.
        ea = mmu_source(p, mode, "drp")
        yield Ins("pflushr", [ea], [0xF000 | ea.ea, 0xA000, ea])
    for mode in CONTROL_ALTERABLE:
        ea = p.ea(mode)
        yield Ins("pvalid", [Name("val"), ea], [0xF000 | ea.ea, 0x2800, ea])
        n, ea = p.an(), p.ea(mode)
        yield Ins("pvalid", [A(n), ea], [0xF000 | ea.ea, 0x2C00 | n, ea])
    yield from coprocessor_conditions(p, "p", MMU_CONDITIONS, 0xF000)
    yield from state_frames(p, "p", 0xF000)


def mmu_common(p, shared=False):
    """PFLUSH, PLOAD and PTEST of the 68851 and the 68030."""
    yield Ins("pflusha", [], [0xF000, 0x2400])
    masks = [0, 1, 4, 7, 15, 9] if shared else [0, 1, 4, 7, 2]
    for name, mode_bits in (("pflush", 4), ("pflushs", 5)) if shared else (("pflush", 4),):
        for _ in range(8):
            code, field = function_code(p)
            mask = p.turn("mask", masks)
            yield Ins(name, [code, Number(mask)], [0xF000, 0x2000 | mode_bits << 10 | mask << 5 | field])
        for mode in CONTROL_ALTERABLE:
            code, field = function_code(p)
            mask, ea = p.turn("mask", masks), p.ea(mode)
            word = 0x2000 | (mode_bits + 2) << 10 | mask << 5 | field
            yield Ins(name, [code, Number(mask), ea], [0xF000 | ea.ea, word, ea])
    for name, read in (("ploadr", 0x200), ("ploadw", 0)):
        for mode in CONTROL_ALTERABLE:
            for _ in range(2):
                code, field = function_code(p)
                ea = p.ea(mode)
                yield Ins(name, [code, ea], [0xF000 | ea.ea, 0x2000 | read | field, ea])
    for name, read in (("ptestr", 0x200), ("ptestw", 0)):
        for mode in CONTROL_ALTERABLE:
            for with_register in (0, 1):
                code, field = function_code(p)
                level = p.turn("level", [7, 1, 2, 3, 4, 5, 6] if with_register else [0, 7, 1, 5])
                ea = p.ea(mode)
                word = 0x8000 | level << 10 | read | field
                operands = [code, ea, Number(level, prefix="")]
                if with_register:
                    n = p.an()
                    word |= 0x100 | n << 5
                    operands.append(A(n))
                yield Ins(name, operands, [0xF000 | ea.ea, word, ea])


def mmu_of_the_68030(p):
    if p.name != "68030":
        return
    # binutils gives MMUSR the name PSR of the 68851 register.
    registers = (("tc", 0x4000), ("srp", 0x4800), ("crp", 0x4C00), ("tt0", 0x0800), ("tt1", 0x0C00), ("mmusr", 0x6000))
    for register_name, extension in registers:
        alias = "psr" if register_name == "mmusr" else None
        for mode in CONTROL_ALTERABLE:
            yield mmu_move(p, "pmove", p.ea(mode), register_name, extension, 0, alias)
            yield mmu_move(p, "pmove", p.ea(mode), register_name, extension | 0x200, 1, alias)
            if register_name != "mmusr":
                yield mmu_move(p, "pmovefd", p.ea(mode), register_name, extension | 0x100, 0, alias)
    yield from mmu_common(p)


# Words that are no instruction of a profile.

UNDEFINED = {
    "line A": [0xA000, 0xA9F0, 0xAFFF],
    "no instruction": [
        0x003D, 0x0A3D, 0x023F, 0x06D8, 0x06E0, 0x083C, 0x0AFC, 0x1008, 0x1040, 0x11C8,
        0x1208, 0x41C0, 0x42C8, 0x44C8, 0x46C8, 0x4AFB, 0x4AFD, 0x4AFF, 0x4E78, 0x4E79, 0x4E7C, 0x4E7F,
        0x4EBC, 0x4EC0, 0x4ED8, 0x5008, 0x50FD, 0x50FF, 0x51FE, 0x7100, 0x7FFF, 0x8008, 0x80C8, 0x9008,
        0xB008, 0xC008, 0xE0C0, 0xE6C0, 0xF180, 0xF1C0, 0xF380, 0xF3C0, 0xFE00, 0xFFFF,
    ],
}


def follow(extension):
    """An instruction whose first word is `extension`, for the rows behind a
    `?` whose extension word tells it."""
    known = {
        0x4E71: lambda: Ins("nop", [], [0x4E71]),
        0x4BD0: lambda: Ins("lea", [Indirect(0), A(5)], [0x4BD0]),
        0x4BD1: lambda: Ins("lea", [Indirect(1), A(5)], [0x4BD1]),
        0x4BD4: lambda: Ins("lea", [Indirect(4), A(5)], [0x4BD4]),
        0x0100: lambda: Ins("btst", [D(0), D(0)], [0x0100]),
        0x0200: lambda: immediate_row("andi.b", 0x0200, 0x34, D(0)),
        0x0002: lambda: immediate_row("ori.b", 0x0000, 0x12, D(2)),
        0x0003: lambda: immediate_row("ori.b", 0x0000, 0x12, D(3)),
        0x0005: lambda: immediate_row("ori.b", 0x0000, 0x12, D(5)),
        0x0040: lambda: Ins("ori.w", [Immediate("w", 0x1234), D(0)], [0x0040, 0x1234]),
        0x0062: lambda: Ins("ori.w", [Immediate("w", 0x12), Indirect(2, "-")], [0x0062, 0x12]),
        0x0800: lambda: Ins("btst", [Number(3), D(0)], [0x0800, 3]),
        0x0802: lambda: Ins("btst", [Number(3), D(2)], [0x0802, 3]),
        0x0803: lambda: Ins("btst", [Number(3), D(3)], [0x0803, 3]),
        0x0804: lambda: Ins("btst", [Number(3), D(4)], [0x0804, 3]),
        0x0805: lambda: Ins("btst", [Number(1), D(5)], [0x0805, 1]),
        0x0806: lambda: Ins("btst", [Number(11), D(6)], [0x0806, 11]),
        0x2400: lambda: Ins("move.l", [D(0), D(2)], [0x2400]),
        0x2800: lambda: Ins("move.l", [D(0), D(4)], [0x2800]),
        0x3408: lambda: Ins("move.w", [A(0), D(2)], [0x3408]),
        0x4000: lambda: Ins("negx.b", [D(0)], [0x4000]),
        0x4100: lambda: Ins("chk.l", [D(0), D(0)], [0x4100]),
        0x4400: lambda: Ins("neg.b", [D(0)], [0x4400]),
        0x5000: lambda: Ins("addq.b", [Number(8), D(0)], [0x5000]),
        0x6600: lambda: Ins("bne.w", [Target(0x10)], [0x6600, 0x10]),
        0x7000: lambda: Ins("moveq", [Number(0, "signed", 8), D(0)], [0x7000]),
        0x7400: lambda: Ins("moveq", [Number(0, "signed", 8), D(2)], [0x7400]),
        0x8210: lambda: Ins("or.b", [Indirect(0), D(1)], [0x8210]),
    }
    return known[extension]()


def immediate_row(name, code, value, dn):
    return Ins(name, [Immediate("b", value), dn], [code | dn.ea, value])


def missing(p):
    """`?` rows: encodings of later processors and undefined words."""
    for why, words in UNDEFINED.items():
        for word in words:
            yield Unknown(word, why)
    # cinv and cpush without a scope are illegal on the 68040 (PRM CINV).
    yield Unknown(0xF400, "no instruction")
    yield Unknown(0xF4E0, "no instruction")

    def later(why, *opwords):
        for word in opwords:
            yield Unknown(word, why)

    def told_by(why, word, extension):
        """A `?` word that the next word `extension` tells."""
        yield Unknown(word, why, [extension])
        yield follow(extension)

    name = p.name
    if name == "68000":
        yield from later("68010", 0x42C0, 0x42D0, 0x484F, 0x4E74, 0x0E10, 0x0E90)
        yield from told_by("68010", 0x4E7A, 0x0800)
        yield from told_by("68010", 0x4E7B, 0x0002)
    if not p.long:
        yield from later(
            "68020", 0x49C0, 0x4808, 0x4111, 0x4C00, 0x4C10, 0x4C40, 0x50FA, 0x50FB, 0x57FC, 0x00D0, 0x02D0,
            0x04D0, 0x4A48, 0x4A7C, 0x4A3A, 0x4A3B, 0x0C3A, 0x0C3B, 0x60FF, 0x61FF, 0x66FF,
        )
        # A scale, and a full extension word (PRM 2.2).
        for word in (0x3030, 0x303B, 0x41F0, 0x4EB0, 0x4EF0, 0x4A70):
            yield from told_by("68020 mode", word, 0x4E71)
            yield from told_by("68020 mode", word, 0x4BD0)
    if not p.m020:
        yield from later("68020 only", 0x0CD0, 0x0AD0, 0x0ED0, 0x0CFC, 0x0EFC, 0x06C0, 0x06C8, 0x06D0, 0xE8D0, 0xE9C0, 0xEAD0, 0xEBC0, 0xECD0, 0xEDC0, 0xEED0, 0xEFC0, 0x8141, 0x8149, 0x8181, 0x8189)
        yield from later("coprocessor", 0xF200, 0xF210, 0xF23C, 0xF240, 0xF280, 0xF2C1, 0xF300, 0xF340, 0xF000, 0xF010, 0xF080, 0xF100, 0xF140)
    if name != "68020":
        yield from later("callm", *([0x06C0, 0x06D0] if p.m020 else []))
    if name != "cpu32":
        yield from later("CPU32", 0x4AFA)
        # LPSTOP and TBL are line F of coprocessor 4 (CPU32RM).
        yield from later("CPU32", 0xF800, 0xF810, 0xF801)
    if name != "68040":
        yield from later("68040", 0xF408, 0xF428, 0xF4D8, 0xF4F8, 0xF500, 0xF510, 0xF548, 0xF568, 0xF600, 0xF620)
        if p.m020:
            for extension in (0x0040, 0x0062):
                yield from told_by("68040", 0xF200, extension)
    if name == "cpu32":
        # Memory indirection (CPU32RM).
        for word in (0x3030, 0x303B, 0x41F0, 0x4EF0):
            yield from told_by("memory indirect", word, 0x4BD1)
    # MOVEC with a control register that the profile has not.
    if p.m010:
        for register_name, extension in (("cacr", 0x0002), ("tc", 0x0003), ("itt1", 0x0005), ("caar", 0x0802), ("msp", 0x0803), ("isp", 0x0804), ("mmusr", 0x0805), ("urp", 0x0806), ("none", 0x0200)):
            if register_name == "none" or name not in MOVEC[register_name][1].split():
                yield from told_by("control register", 0x4E7A, extension)
    if name == "68030":
        yield from later("68851", 0xF040, 0xF080, 0xF0C0, 0xF07C, 0xF100, 0xF150)
        for extension in (0x2800, 0x4400, 0x5000, 0x7000, 0x7400, 0x6600):
            yield from told_by("68851", 0xF010, extension)
        yield from told_by("68851", 0xF000, 0x3408)
        yield Unknown(0xF010, "68851", [0xA000])
        yield Unknown(0xA000, "line A")
        # The 68030 has no register operand for PMOVE.
        yield from told_by("68030 addressing", 0xF000, 0x4000)
    if name == "68020":
        for extension in (0x0800, 0x4100):
            yield from told_by("68030", 0xF010, extension)
    if name == "68040":
        yield from later("68851", 0xF040, 0xF080, 0xF100, 0xF140)
        yield from told_by("68030", 0xF010, 0x4000)
        yield from told_by("68030", 0xF000, 0x2400)
        yield from told_by("68030", 0xF010, 0x8210)
    if p.long:
        # Reserved fields of a full extension word (PRM 2.2): a base
        # displacement size of 0 and reserved indirect selections.
        yield from told_by("reserved", 0x3030, 0x0100)
        yield from told_by("reserved", 0x3030, 0x4BD4)


def items(name):
    """The rows of one profile."""
    p = Profile(name)
    for section in (arithmetic, pairs, unary, moves, bits_and_shifts, branches, multiply, bounds_and_fields, tables, on_the_68040, fpu, pmmu, mmu_of_the_68030, full_extension_words):
        yield from section(p)
    yield from missing(p)
    # The last rows are whole instructions, so that no row ends the file
    # in front of the words that it needs.
    yield Ins("nop", [], [0x4E71])
    yield Ins("rts", [], [0x4E75])


# Checks.


def objdump_run(program, machine, base, data):
    """The bytes and text of each instruction by its address."""
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "code.bin")
        path.write_bytes(data)
        command = [program, "-D", "-z", "-b", "binary", "-m", f"m68k:{machine}", f"--adjust-vma={base:#x}", str(path)]
        output = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    found = []
    for line in output.splitlines():
        fields = line.split("\t")
        if len(fields) >= 3 and fields[0].strip().endswith(":"):
            found.append((int(fields[0].strip(" :"), 16), " ".join(" ".join(fields[2:]).split())))
    ends = [address for address, _ in found[1:]] + [base + len(data)]
    return {address: (end - address, text) for (address, text), end in zip(found, ends)}


def objdump_alone(program, machine, address, data):
    """One instruction with words behind it that it must not take."""
    return objdump_run(program, machine, address, data + b"\x4e\x71" * 8).get(address, (0, ""))


def decode_all(program, machine, rows):
    """The length and text of objdump for each instruction of `rows`."""
    data = b"".join(b"\x4e\x71" if isinstance(row, Unknown) else row.data for row in rows)
    listing = objdump_run(program, machine, BASE, data)
    texts, address = [], BASE
    for row in rows:
        found = None
        if isinstance(row, Ins):
            found = listing.get(address, (0, ""))
            if found[0] != len(row.data):
                found = objdump_alone(program, machine, address, row.data)
        texts.append(found)
        address += len(row.data)
    return texts


def objdump_defect(profile, ins, line, length, converted):
    """Why objdump of binutils 2.42 does not give the text of an encoding, or
    None. The text then comes from the PRM."""
    data = ins.data
    first = int.from_bytes(data[:2], "big")
    if re.fullmatch(r"ftrap\w+\.[wl]", ins.name) and converted == ins.text() and length == 4:
        return "FTRAPcc with an operand: objdump counts two words only (PRM FTRAPcc: the operand is a part of it)"
    if ins.name == "pflushr" and first & 0x38 in (0x18, 0x20) and line.startswith(".short"):
        return "PFLUSHR with (An)+ and -(An) is missing in objdump (PRM PFLUSHR: memory modes; GNU as takes them)"
    if ins.name == "pflushr" and first & 0x3F == 0x3C and line.startswith(".short"):
        return PFLUSHR_IMMEDIATE
    if ins.name == "pmove.d" and first & 0x3F == 0x3C:
        return "PMOVE with a 64-bit immediate: objdump does not read it (PRM PMOVE: the root pointers are 64 bits)"
    if re.fullmatch(r"ptrap\w\w\.l", ins.name) and length == 6:
        return "PTRAPcc.L: objdump reads the operand at the condition word (PRM PTRAPcc: it follows that word)"
    if ins.name == "pflushs" and len(ins.operands) == 3 and line.startswith(".short"):
        return "PFLUSHS with an address is missing in objdump (PRM PFLUSH: mode 111)"
    if ins.name == "fmovem.x" and first & 0x3F in (0x3A, 0x3B) and line.startswith(".short"):
        return "FMOVEM from a PC-relative list is missing in objdump (PRM FMOVEM: control modes)"
    if ins.name == "chk.l" and profile == "cpu32" and line.startswith(".short"):
        return "CHK.L is missing for CPU32 in objdump (PRM CHK: long size on CPU32)"
    if several_control_immediates(ins) and length == 8:
        return ONE_LONGWORD
    return None


PFLUSHR_IMMEDIATE = (
    "PFLUSHR with a 64-bit immediate: binutils does not read or write it, though gas/config/tc-m68k.c "
    "says at case '|' that it should take it"
)


# The registers are moved one longword each, so an immediate source holds as
# many as the list has registers. No tool used here reads more than one;
# binutils bug 27191 is a report of this for the assembler.
ONE_LONGWORD = "FMOVEM of an immediate into several control registers: one longword is read (PRM FMOVEM control: one for each register)"


def several_control_immediates(ins):
    return ins.name == "fmovem.l" and isinstance(ins.operands[0], Longwords)


# Exceptions. Each entry has a reason with the part of the PRM that decides,
# and a test of the profile, the instruction and what the tool gave.


def first_word(ins):
    return int.from_bytes(ins.data[:2], "big")


def pc_operand(operand):
    """The PC-relative operand inside `operand`, if it is one."""
    operand = getattr(operand, "ea_operand", operand)
    return operand if getattr(operand, "ea", 0) in (0x3A, 0x3B) else None


def immediate_to_register(profile, ins, detail):
    name = ins.name.split(".")[0]
    if name not in ("add", "and", "cmp", "or", "sub") or not isinstance(ins.operands[0], Immediate):
        return False
    return detail[1].startswith(f"{name}i{ins.name[-1]} ")


def zero_displacement(profile, ins, detail):
    return "invalid byte branch offset" in detail[1] and any(
        isinstance(pc_operand(operand), Brief) and pc_operand(operand).value == 0 for operand in ins.operands
    )


def degenerate(profile, ins, detail):
    """A full extension word of `full_extension_words`: GNU as refuses it or
    writes another mode that is no longer, such as `(xxx).W` for `($0)`."""
    if not any(getattr(operand, "degenerate", False) for operand in ins.operands):
        return False
    written, message = detail
    if written:
        return len(written) <= 2 * len(ins.data)
    return "syntax error" in message or "invalid byte branch offset" in message


GAS_EXCEPTIONS = [
    ("a full extension word with absent parts is refused or written as another mode (PRM 2.2: it is valid all the same)", degenerate),
    ("an immediate source to Dn becomes ADDI, ANDI, CMPI, ORI or SUBI (PRM ADD: most assemblers do so)", immediate_to_register),
    ("a zero byte displacement of (d8,PC,Xn) is refused, though only Bcc reserves it (PRM 2.2)", zero_displacement),
    ("CHK.L is missing for CPU32 (PRM CHK: long size on CPU32)", lambda profile, ins, detail: profile == "cpu32" and ins.name == "chk.l" and "needs 68020" in detail[1]),
    ("FMOVEM from a PC-relative list is missing (PRM FMOVEM: control modes)", lambda profile, ins, detail: ins.name == "fmovem.x" and any(map(pc_operand, ins.operands)) and "operands mismatch" in detail[1]),
    (PFLUSHR_IMMEDIATE, lambda profile, ins, detail: ins.name == "pflushr" and isinstance(ins.operands[0], Immediate) and "operands mismatch" in detail[1]),
    ("no 64-bit immediate for PMOVE (PRM PMOVE: the root pointers take any source)", lambda profile, ins, detail: ins.name == "pmove.d" and "operands mismatch" in detail[1]),
    (ONE_LONGWORD, lambda profile, ins, detail: several_control_immediates(ins) and len(detail[0]) == 16),
]


def capstone_rule(test):
    return lambda profile, ins, detail: detail[0] == "capstone" and test(ins, first_word(ins), detail[1], detail[2])


def mame_rule(test):
    return lambda profile, ins, detail: detail[0] == "MAME" and test(ins, first_word(ins), detail[1], detail[2])


def fpu_word(first):
    return first & 0xFE00 == 0xF200


def fpu_general(first):
    return first & 0xFFC0 == 0xF200


SECOND_EXCEPTIONS = [
    (ONE_LONGWORD,
     lambda profile, ins, detail: several_control_immediates(ins) and detail[1] == 8),
    # Capstone 5.0.
    ("a line-F word of another coprocessor is read as FPU (PRM: bits 11-9 name the coprocessor)",
     capstone_rule(lambda ins, first, length, name: first >> 12 == 15 and not fpu_word(first))),
    ("an FPU condition loses bit 4 or is read as F (PRM FPU conditional tests: a 6-bit predicate)",
     capstone_rule(lambda ins, first, length, name: fpu_word(first) and first & 0x1C0 in (0x40, 0x80, 0xC0))),
    ("extension words of an FPU operand are left out (PRM FPU general: they follow the command word)",
     capstone_rule(lambda ins, first, length, name: fpu_general(first) and length == 4 < len(ins.data))),
    ("a packed-decimal operand is misread (PRM FMOVE: format 011 or 111 of the command word)",
     capstone_rule(lambda ins, first, length, name: fpu_general(first) and ins.name.endswith(".p"))),
    ("FTANH, FSSQRT and FDSQRT get the names of other opmodes (PRM FTANH 09, FSQRT 41 and 45)",
     capstone_rule(lambda ins, first, length, name: fpu_general(first) and ins.name.split(".")[0] in ("ftanh", "fssqrt", "fdsqrt"))),
    ("FMOVEM of control registers is read as FMOVE (PRM FMOVEM control)",
     capstone_rule(lambda ins, first, length, name: fpu_general(first) and ins.name == "fmovem.l" and name == "fmove.l")),
    ("the immediate of BTST Dn,# is read as a long (PRM BTST: a byte)",
     capstone_rule(lambda ins, first, length, name: first & 0xF1FF == 0x013C and length == 6)),
    ("DIVSL.L and DIVUL.L are named DIVS.L and DIVU.L (PRM DIVS, DIVU: the 32/32 form with a remainder)",
     capstone_rule(lambda ins, first, length, name: ins.name in ("divsl.l", "divul.l") and name == ins.name.replace("l.l", ".l"))),
    ("ROXR by a register is read as a long (PRM ROXR: bits 7-6 give the size)",
     capstone_rule(lambda ins, first, length, name: ins.name.startswith("rox") and first & 0x20 and name.endswith(".l"))),
    ("SBCD -(Ay),-(Ax) is given 4 bytes (PRM SBCD: one word)",
     capstone_rule(lambda ins, first, length, name: first & 0xF1F8 == 0x8108 and length == 4)),
    # MAME.
    ("4 bytes of an FPU immediate are read whatever its format (PRM FPU: the size of the source format)",
     mame_rule(lambda ins, first, length, name: fpu_general(first) and first & 0x3F == 0x3C and length == 8)),
    ("FMOVE of one control register is named FMOVEM, the same encoding (PRM FMOVEM control)",
     mame_rule(lambda ins, first, length, name: ins.name == "fmove.l" and name == "fmovem.l" and length == len(ins.data))),
    ("FNOP is shown as FBF (PRM FNOP: it is FBF.W)",
     mame_rule(lambda ins, first, length, name: ins.name == "fnop" and name == "fbf")),
    ("FTANH is spelled ftanh1",
     mame_rule(lambda ins, first, length, name: ins.name.startswith("ftanh.") and name.startswith("ftanh1."))),
    ("the 68040 FSMOVE and FDMOVE are unknown (PRM FSMOVE: opmodes 40 and 44)",
     mame_rule(lambda ins, first, length, name: fpu_general(first) and name == "fpu")),
    ("FScc, FDBcc and FTRAPcc are misread (PRM FScc, FDBcc, FTRAPcc: type 001)",
     mame_rule(lambda ins, first, length, name: fpu_word(first) and first & 0x1C0 == 0x40)),
    ("the PMMU of the 68851 and the 68030 is misread (PRM PFLUSH, PDBcc: coprocessor 0)",
     mame_rule(lambda ins, first, length, name: first & 0xFE00 == 0xF000)),
    ("TBL and LPSTOP of CPU32 are unknown (CPU32 reference manual: line F, coprocessor 4)",
     mame_rule(lambda ins, first, length, name: first & 0xFE00 == 0xF800)),
    ("CINV and CPUSH of the data cache are misread (PRM CINV: coprocessor 2)",
     mame_rule(lambda ins, first, length, name: first & 0xFF00 == 0xF400)),
]


# `?` rows that objdump decodes: binutils does not check all of the CPUs.
LENIENT = [
    ("binutils takes a scale and a full extension word on every CPU (PRM 2.2: 68020 and CPU32)",
     lambda profile, row, line: row.why == "68020 mode" and profile in ("68000", "68010")),
    ("binutils takes $ff as a byte displacement (PRM Bcc: it selects 32 bits on the 68020)",
     lambda profile, row, line: row.word & 0xF0FF == 0x60FF),
    ("binutils takes FPU and PMMU instructions on every CPU (PRM: the 68000, 68010 and CPU32 have no coprocessors)",
     lambda profile, row, line: row.why == "coprocessor" and profile in ("68000", "68010", "cpu32")),
    ("swbegl is a data mark of GNU as for jump tables (PRM TAS: no such effective address)",
     lambda profile, row, line: row.word == 0x4AFD),
    ("binutils takes every control register (PRM MOVEC: each processor has its own)",
     lambda profile, row, line: row.why == "control register" and line.startswith("movec ")),
    ("binutils takes the 68851 instructions for the 68030 and 68040 (PRM: the 68851 serves the 68020)",
     lambda profile, row, line: row.why == "68851" and profile in ("68030", "68040")),
    ("binutils takes the 68030 MMU instructions for the 68040 (PRM PFLUSH, PTEST: 68040 forms)",
     lambda profile, row, line: row.why == "68030" and profile == "68040"),
    ("binutils takes PMOVE with Dn for the 68030 (PRM PMOVE MC68030: control alterable only)",
     lambda profile, row, line: row.why == "68030 addressing"),
    ("binutils takes memory indirection on CPU32 (CPU32 reference manual: not available)",
     lambda profile, row, line: row.why == "memory indirect" and profile == "cpu32"),
    ("binutils ignores reserved fields of a full extension word (PRM 2.2: BD SIZE 00, I/IS)",
     lambda profile, row, line: row.why == "reserved"),
]

GAS_CPUS = {
    "68000": ["-m68000"],
    "68010": ["-m68010"],
    "68020": ["-m68020", "-m68881", "-m68851"],
    "68030": ["-m68030", "-m68881"],
    "68040": ["-m68040"],
    "cpu32": ["-mcpu32"],
}


def gas_line(ins):
    name = ins.name
    if name.startswith("pmove"):
        name = name.split(".")[0]
    elif re.match(r"[fp]b", name):
        name = name.removesuffix(".w")
        if name.startswith("pb"):
            name = name.removesuffix(".l")
    operands = ",".join(operand.gas() for operand in ins.operands)
    return f"{name} {operands}".rstrip()


def assemble(program, options, lines):
    """The bytes that GNU as writes for each line, or its message."""
    refused = {}
    with tempfile.TemporaryDirectory() as directory:
        source = pathlib.Path(directory, "rows.s")
        target = pathlib.Path(directory, "rows.o")
        command = [program, *options, "--register-prefix-optional", "-o", str(target), str(source)]
        while True:
            text, numbers = [], {}
            for at, line in enumerate(lines):
                if at not in refused:
                    text += [f" .org {64 * at}", f" {line}", f"e{at}:"]
                    numbers[len(text) - 1] = at
            source.write_text("\n".join(text) + "\n")
            result = subprocess.run(command, capture_output=True, text=True)
            errors = re.findall(r"rows\.s:(\d+): Error: (.*)", result.stderr)
            if not errors:
                break
            found = {numbers.get(int(line)): message for line, message in errors}
            if None in found:
                raise SystemExit(result.stderr)
            refused.update(found)
        if result.returncode:
            raise SystemExit(result.stderr)
        binary = target.with_suffix(".bin")
        prefix = program.removesuffix("as")
        subprocess.run([prefix + "objcopy", "-O", "binary", "-j", ".text", str(target), str(binary)], check=True)
        symbols = subprocess.run([prefix + "nm", str(target)], check=True, capture_output=True, text=True).stdout
        data = binary.read_bytes()
    ends = {int(name[1:]): int(value, 16) for value, name in re.findall(r"(\w+) \w (e\d+)", symbols)}
    return [refused.get(at) or data[64 * at : ends[at]] for at in range(len(lines))]


def exception(table, profile, ins, detail):
    """The reason of the first entry that fits, or None."""
    for reason, fits in table:
        if fits(profile, ins, detail):
            return reason
    return None


def check_gas(arguments, profile, rows, texts, report):
    instructions = [(row, text) for row, text in zip(rows, texts) if isinstance(row, Ins)]
    written = assemble(arguments.assembler, GAS_CPUS[profile], [gas_line(row) for row, _ in instructions])
    for (row, found), output in zip(instructions, written):
        if output == row.data:
            continue
        if isinstance(output, bytes):
            address = row.here
            other = objdump_alone(arguments.objdump, profile, address, output)
            if other[1] == found[1]:
                continue
            detail = (output.hex(), other[1])
        else:
            detail = ("", output)
        reason = exception(GAS_EXCEPTIONS, profile, row, detail)
        if not reason:
            report.append(f"{profile} {row.data.hex()} {row.text()}: GNU as {gas_line(row)!r} gives {detail}")
        else:
            report.counts["GNU as: " + reason] += 1


def plain(name):
    """A mnemonic as base and size."""
    base, _, size = name.lower().partition(".")
    return base, size


def same_mnemonic(expected, other):
    (base, size), (second, width) = plain(expected), plain(other)
    # DBRA is the common name of DBF (PRM DBcc), and `.b` of a branch is `.s`.
    second = "dbf" if second == "dbra" else second
    if size == "s" and width == "b":
        width = "s"
    return base == second and (not size or not width or size == width)


def check_second(arguments, profile, rows, report):
    # Only this check needs the package, and generate_coldfire_vectors.py uses
    # the rest of this file.
    import capstone

    instructions = [row for row in rows if isinstance(row, Ins)]
    modes = {
        "68000": capstone.CS_MODE_M68K_000, "68010": capstone.CS_MODE_M68K_010, "68020": capstone.CS_MODE_M68K_020,
        "68030": capstone.CS_MODE_M68K_030, "68040": capstone.CS_MODE_M68K_040, "cpu32": capstone.CS_MODE_M68K_020,
    }
    disassembler = capstone.Cs(capstone.CS_ARCH_M68K, capstone.CS_MODE_BIG_ENDIAN | modes[profile])
    others = {"capstone": []}
    for row in instructions:
        found = next(disassembler.disasm(row.data + b"\x4e\x71" * 8, row.here), None)
        others["capstone"].append(None if found is None or found.mnemonic.startswith("dc.") else (found.size, found.mnemonic))
    if arguments.mame_program:
        others["MAME"] = of_mame(arguments.mame_program, profile, instructions)
    for tool, found in others.items():
        for row, other in zip(instructions, found):
            if other is None:
                report.counts[f"{tool} does not know the encoding"] += 1
                continue
            if other[0] == len(row.data) and same_mnemonic(row.name, other[1]):
                report.counts[f"{tool} agrees"] += 1
                continue
            reason = exception(SECOND_EXCEPTIONS, profile, row, (tool, *other))
            if not reason:
                report.append(f"{profile} {row.data.hex()} {row.text()}: {tool} has {other}")
            else:
                report.counts[f"{tool}: {reason}"] += 1


# The part of MAME's emu.h that m68kdasm.cpp uses.
EMU = r"""
#pragma once
#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <ostream>
#include <sstream>
#include <string>
#include <utility>
#include <vector>
using u8 = uint8_t; using u16 = uint16_t; using u32 = uint32_t; using u64 = uint64_t;
using s8 = int8_t; using s16 = int16_t; using s32 = int32_t; using s64 = int64_t;
using offs_t = uint32_t;
template <class T> constexpr T BIT(T x, unsigned n) { return (x >> n) & 1; }
template <class T> constexpr T BIT(T x, unsigned n, unsigned w) { return (x >> n) & ((T(1) << w) - 1); }
namespace util {
inline const char *arg(const std::string &s) { return s.c_str(); }
template <class T> inline T arg(T v) { return v; }
template <class... A> std::string string_format(const char *f, A &&...a) {
    char b[512];
    std::snprintf(b, sizeof b, f, arg(a)...);
    return b;
}
template <class... A> void stream_format(std::ostream &o, const char *f, A &&...a) {
    o << string_format(f, std::forward<A>(a)...);
}
template <class T> constexpr s32 sext(T v, unsigned w) { return s32(u32(v) << (32 - w)) >> (32 - w); }
class disasm_interface {
public:
    struct data_buffer {
        const u8 *p; u32 base; u32 size;
        u8 r8(offs_t a) const { return a - base < size ? p[a - base] : 0; }
        u16 r16(offs_t a) const { return u16(r8(a) << 8 | r8(a + 1)); }
        u32 r32(offs_t a) const { return u32(r16(a)) << 16 | r16(a + 2); }
        u64 r64(offs_t a) const { return u64(r32(a)) << 32 | r32(a + 4); }
    };
    static constexpr u32 SUPPORTED = 0x80000000, STEP_OUT = 0x20000000, STEP_OVER = 0x40000000,
        STEP_COND = 0x10000000;
    virtual ~disasm_interface() = default;
    virtual u32 opcode_alignment() const = 0;
    virtual offs_t disassemble(std::ostream &stream, offs_t pc, const data_buffer &opcodes,
        const data_buffer &params) = 0;
};
}
"""

# A program that prints the address, the length and the text of the instruction
# at each multiple of 32 bytes of a file.
MAIN = r"""
#include "emu.h"
#include "m68kdasm.h"
#include <cstdlib>
#include <fstream>
#include <iterator>

int main(int argc, char **argv) {
    if (argc != 4)
        return 2;
    const std::string cpu = argv[1];
    const u32 type = cpu == "68000" ? m68k_disassembler::TYPE_68000
        : cpu == "68010" ? m68k_disassembler::TYPE_68010
        : cpu == "68020" ? m68k_disassembler::TYPE_68020
        : cpu == "68030" ? m68k_disassembler::TYPE_68030
        : cpu == "68040" ? m68k_disassembler::TYPE_68040
        : cpu == "cpu32" ? m68k_disassembler::TYPE_CPU32 : 0;
    if (!type)
        return 2;
    const u32 base = u32(std::strtoul(argv[2], nullptr, 16));
    std::ifstream file(argv[3], std::ios::binary);
    const std::vector<u8> bytes((std::istreambuf_iterator<char>(file)), std::istreambuf_iterator<char>());
    const util::disasm_interface::data_buffer data{bytes.data(), base, u32(bytes.size())};
    m68k_disassembler disassembler(type);
    for (u32 at = 0; at < bytes.size(); at += 32) {
        std::ostringstream text;
        const u32 length = disassembler.disassemble(text, base + at, data, data) & 0xffff;
        std::printf("%x %u %s\n", base + at, length, text.str().c_str());
    }
}
"""


def build_mame(source, compiler, directory):
    """Compile the disassembler of MAME with the program above."""
    source = pathlib.Path(source).resolve()
    pathlib.Path(directory, "emu.h").write_text(EMU)
    pathlib.Path(directory, "main.cpp").write_text(MAIN)
    program = pathlib.Path(directory, "dis68k")
    command = [compiler, "-std=c++17", "-O1", "-w", "-I", directory, "-I", str(source), "-o", str(program)]
    subprocess.run([*command, str(pathlib.Path(directory, "main.cpp")), str(source / "m68kdasm.cpp")], check=True)
    return program


def of_mame(program, profile, rows):
    """The length and mnemonic of MAME for each instruction, each at a multiple
    of 32 bytes."""
    data = b"".join(row.data + b"\x4e\x71" * ((32 - len(row.data)) // 2) for row in rows)
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "code.bin")
        path.write_bytes(data)
        command = [str(program), profile, f"{BASE:x}", str(path)]
        output = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    result = []
    for line in output.splitlines():
        _, length, *text = line.split()
        # `trapeq;` and the like end with a comment sign.
        name = text[0].lower().rstrip(";") if text else ""
        result.append(None if name.startswith("dc.") else (int(length), name))
    if len(result) != len(rows):
        raise SystemExit(f"MAME printed {len(result)} rows for {len(rows)}")
    return result


class Report(list):
    def __init__(self):
        super().__init__()
        self.counts = collections.Counter()


def profile_rows(arguments, profile, report):
    rows = list(items(profile))
    address = BASE
    for row in rows:
        address += len(row.encode(address))
    texts = decode_all(arguments.objdump, profile, rows)
    lines = []
    for row, found in zip(rows, texts):
        if isinstance(row, Unknown):
            other = objdump_alone(arguments.objdump, profile, BASE, row.full)
            if not other[1].startswith(".short"):
                reason = exception(LENIENT, profile, row, other[1])
                if not reason:
                    report.append(f"{profile} {row.full.hex()} ? ({row.why}): objdump has {other[1]!r}")
                else:
                    report.counts["?: " + reason] += 1
        else:
            expected = row.text()
            length, line = found
            try:
                converted = convert(row, line)
            except Mismatch as error:
                converted = f"unreadable {error}"
            if converted != expected or length != len(row.data):
                reason = objdump_defect(profile, row, line, length, converted)
                if not reason:
                    report.append(f"{profile} {row.data.hex()} {expected!r}: objdump has {length} bytes {line!r}, read as {converted!r}")
                else:
                    report.counts["objdump: " + reason] += 1
        lines.append(f"{profile}\t{row.data.hex()}\t{row.text()}")
    check_gas(arguments, profile, rows, texts, report)
    check_second(arguments, profile, rows, report)
    report.counts[f"rows of {profile}"] += len(rows)
    report.counts[f"? rows of {profile}"] += sum(isinstance(row, Unknown) for row in rows)
    return lines


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--objdump", default="m68k-linux-gnu-objdump")
    parser.add_argument("--assembler", default="m68k-linux-gnu-as")
    parser.add_argument("--mame", help="the directory of m68kdasm.cpp of MAME, for a third check")
    parser.add_argument("--cxx", default="g++", help="the C++ compiler for --mame")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    arguments = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        arguments.mame_program = arguments.mame and build_mame(arguments.mame, arguments.cxx, directory)
        generate(arguments)


def generate(arguments):
    version = subprocess.run([arguments.objdump, "--version"], check=True, capture_output=True, text=True).stdout
    lines = [
        f"# {version.splitlines()[0]}",
        f"# scripts/generate_m68k_vectors.py; the first address of a profile is {BASE:#x}",
        "# profile\tbytes\ttext, or ? for an encoding without an instruction",
    ]
    report = Report()
    for profile in PROFILES:
        lines += profile_rows(arguments, profile, report)
    for reason, count in sorted(report.counts.items()):
        print(f"{count:6} {reason}", file=sys.stderr)
    if report:
        print("\n".join(report), file=sys.stderr)
        raise SystemExit(f"{len(report)} disagreements")
    arguments.output.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
