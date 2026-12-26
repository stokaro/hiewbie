#!/usr/bin/env python3
"""Generate known-answer vectors for the ColdFire profiles of the m68k plugin.

    scripts/generate_coldfire_vectors.py --objdump m68k-linux-gnu-objdump \\
        --assembler m68k-linux-gnu-as --output tests/fixtures/coldfire-decode.tsv

The text comes from GNU objdump and not from the hiewbie decoder. The script
builds each instruction from the encodings of the ColdFire Family Programmer's
Reference Manual (CFPRM Rev. 3, 03/2005), lets objdump decode it and turns the
MIT syntax of objdump into the Motorola syntax of the plugin, with the parts of
generate_m68k_vectors.py. The script stops at a disagreement:

- The text from objdump has to be the text that the operands of the encoding
  have. A difference is allowed only for a defect of binutils that `defect`
  names, with the part of the manual that decides.
- GNU as has to assemble the text back to the same bytes, or to bytes that
  objdump decodes to the same text. `AS_EXCEPTIONS` lists the other cases.
- A `?` row has to be data for objdump with the machine of the profile, or
  `LENIENT` says why objdump takes it.

The rows of a profile are one file at BASE. A `?` row is one 16-bit word: an
instruction of another ColdFire processor or an undefined encoding. When only the
next word tells it, the row behind it starts with that word.
"""

import argparse
import pathlib
import re
import subprocess
import sys

import generate_m68k_vectors as motorola
from generate_m68k_vectors import A, Absolute, Brief, D, Disp, Immediate, Index, Indirect, Ins, Name, Number
from generate_m68k_vectors import Operand, Pair, PcDisp, Target, Unknown, expect, register

BASE = motorola.BASE
# The profiles with the machine of objdump and the options of GNU as.
PROFILES = {
    "isa-a": ("isa-a:mac", ["-march=isaa", "-mdiv", "-mmac"]),
    "isa-a-emac": ("isa-a:emac", ["-march=isaa", "-mdiv", "-memac"]),
    "isa-aplus": ("isa-aplus:mac", ["-march=isaaplus", "-mdiv", "-musp", "-mmac"]),
    "isa-aplus-emac": ("isa-aplus:emac", ["-march=isaaplus", "-mdiv", "-musp", "-memac"]),
    "isa-b": ("isa-b:mac", ["-march=isab", "-mdiv", "-musp", "-mmac"]),
    "isa-b-emac": ("isa-b:float:emac", ["-march=isab", "-mdiv", "-musp", "-memac", "-mfloat"]),
    "isa-c": ("isa-c:mac", ["-march=isac", "-mdiv", "-musp", "-mmac"]),
    "isa-c-emac": ("isa-c:emac", ["-march=isac", "-mdiv", "-musp", "-memac"]),
}

# The addressing modes of the tables in chapters 4 to 8 of the manual.
ALL = "dn an ind post pre disp idx absw absl pc pcx imm".split()
DATA = [mode for mode in ALL if mode != "an"]
CONTROL = "ind disp idx absw absl pc pcx".split()
ALTERABLE = "dn an ind post pre disp idx absw absl".split()
DATA_ALTERABLE = [mode for mode in ALTERABLE if mode != "an"]
MEMORY_ALTERABLE = [mode for mode in DATA_ALTERABLE if mode != "dn"]
# What leaves room for one more extension word in the three words.
SHORT_MEMORY = "ind post pre disp".split()
SHORT_CONTROL = ["ind", "disp"]
WIDE = ("idx", "absw", "absl")

motorola.sized("wl", "mac", "msac")
motorola.sized(("", "w", "l"), "tpf")
motorola.sized("l", "mov3q", "movclr", "sats", "rems", "remu", "wdebug")
motorola.sized("bw", "mvs", "mvz")
motorola.sized("bwl", "wddata")
motorola.sized("dl", "fmovem")
# The names of objdump for instructions that the manual writes otherwise.
NAMES = {"bitrev": "bitrev.l", "byterev": "byterev.l", "ff1": "ff1.l", "stldsr": "strldsr"}

# The control registers of MOVEC (CFPRM table 8-3).
CONTROL_REGISTERS = {
    0x002: "cacr", 0x003: "asid", 0x004: "acr0", 0x005: "acr1", 0x006: "acr2", 0x007: "acr3", 0x008: "mmubar",
    0x801: "vbr", 0x80F: "pc", 0xC00: "rombar0", 0xC01: "rombar1", 0xC04: "rambar0", 0xC05: "rambar1",
    0xC0C: "mpcr", 0xC0D: "edrambar", 0xC0E: "secmbar", 0xC0F: "mbar", 0xD02: "pcr1u0", 0xD03: "pcr1l0",
    0xD04: "pcr2u0", 0xD05: "pcr2l0", 0xD06: "pcr3u0", 0xD07: "pcr3l0", 0xD0A: "pcr1u1", 0xD0B: "pcr1l1",
    0xD0C: "pcr2u1", 0xD0D: "pcr2l1", 0xD0E: "pcr3u1", 0xD0F: "pcr3l1",
}
# Registers of later devices, which binutils names and the manual does not.
LATER_REGISTERS = {0x009: "rgpiobar", 0x00C: "acr4", 0x00D: "acr5", 0x00E: "acr6", 0x00F: "acr7"}


class Factor(Operand):
    """A factor of the MAC: `d0.u` or `d1.l<<1`. objdump writes the shift as an
    operand of its own."""

    SHIFTS = {0: "", 1: "<<1", 3: ">>1"}

    def __init__(self, name, half="", shift=0):
        self.name, self.half, self.shift = name, half, self.SHIFTS[shift]

    def text(self):
        return self.name + (f".{self.half}" if self.half else "") + self.shift

    def read(self, tokens):
        token = tokens.popleft()
        half = ""
        if self.half:
            token, half = token[:-1], "." + token[-1]
        shift = tokens.popleft() + "1" if tokens and tokens[0] in ("<<", ">>") else ""
        return register(token) + half + shift

    def gas(self):
        return f"%{self.name}{self.half}" + (f",{self.shift[:2]}" if self.shift else "")


class Masked(Operand):
    """An address that the MASK register limits, with a `&` behind it."""

    def __init__(self, ea):
        self.address, self.ea = ea, ea.ea

    def words(self):
        return self.address.words()

    def text(self):
        return self.address.text() + "&"

    def read(self, tokens):
        token = tokens.popleft()
        expect(token.endswith("&"), token)
        tokens.appendleft(token[:-1])
        return self.address.read(tokens) + "&"

    def gas(self):
        return self.address.gas() + "&"


class Space(Operand):
    """A control register without a name."""

    def __init__(self, number):
        self.number = number

    def text(self):
        return f"${self.number:x}"

    def read(self, tokens):
        token = tokens.popleft()
        expect(token.startswith("0x"), token)
        return f"${int(token, 16):x}"


class Profile(motorola.Profile):
    def __init__(self, name):
        super().__init__("68000")
        self.name = name
        level = name.removesuffix("-emac")
        self.emac = name.endswith("-emac")
        # ISA_C has what ISA_A+ and ISA_B added.
        self.plus = level in ("isa-aplus", "isa-c")
        self.b = level in ("isa-b", "isa-c")
        self.usp = level != "isa-a"
        self.fpu = name == "isa-b-emac"

    def index(self):
        """An index of 32 bits; only a processor with an FPU has a scale of 8."""
        forms = [("d1", "l", 1), ("a2", "l", 2), ("d6", "l", 4), ("a7", "l", 1), ("d0", "l", 2), ("a5", "l", 4)]
        return Index(*self.turn("index", forms + ([("d3", "l", 8), ("a4", "l", 8)] if self.fpu else [])))

    def indexed(self, pc=False):
        return Brief(None if pc else self.an(), self.index(), self.turn("d8", [4, 0, -2, 0x7F, -0x80, 0x10]))

    def r(self):
        return self.turn("any", ["d0", "a1", "d7", "a6", "d2", "a7", "a0", "d5"])


def number(name):
    """The field of 4 bits for a register: 8 to 15 are the address registers."""
    return "da".index(name[0]) << 3 | int(name[1])


def data(dn):
    return int(dn.name[1])


def one(p, name, code, modes, size="l", kind=None, behind=()):
    """Instructions whose only operand is an address."""
    for mode in modes:
        ea = p.ea(mode, size)
        yield Ins(name if kind is None else f"{name}.{kind}", [ea], [code | ea.ea, *behind, ea])


def integer(p):
    for name, code in (("ori", 0x0080), ("andi", 0x0280), ("subi", 0x0480), ("addi", 0x0680), ("eori", 0x0A80), ("cmpi", 0x0C80)):
        for _ in range(3):
            source, dn = p.immediate("l"), p.d()
            yield Ins(f"{name}.l", [source, dn], [code | data(dn), source])
    if p.b:
        for size, code in (("b", 0x0C00), ("w", 0x0C40)):
            for _ in range(3):
                source, dn = p.immediate(size), p.d()
                yield Ins(f"cmpi.{size}", [source, dn], [code | data(dn), source])
    for name, code, sources in (("or", 0x8080, DATA), ("sub", 0x9080, ALL), ("and", 0xC080, DATA), ("add", 0xD080, ALL)):
        for mode in sources:
            ea, dn = p.ea(mode, "l"), p.d()
            yield Ins(f"{name}.l", [ea, dn], [code | data(dn) << 9 | ea.ea, ea])
        for mode in MEMORY_ALTERABLE:
            dn, ea = p.d(), p.ea(mode, "l")
            yield Ins(f"{name}.l", [dn, ea], [code | 0x100 | data(dn) << 9 | ea.ea, ea])
    for mode in DATA_ALTERABLE:
        dn, ea = p.d(), p.ea(mode, "l")
        yield Ins("eor.l", [dn, ea], [0xB180 | data(dn) << 9 | ea.ea, ea])
    for size, opmode in (("b", 0), ("w", 1), ("l", 2)):
        for mode in ALL if p.b or size == "l" else []:
            ea, dn = p.ea(mode, size), p.d()
            yield Ins(f"cmp.{size}", [ea, dn], [0xB000 | data(dn) << 9 | opmode << 6 | ea.ea, ea])
    for name, code, sizes in (("suba", 0x90C0, "l"), ("cmpa", 0xB0C0, "wl" if p.b else "l"), ("adda", 0xD0C0, "l")):
        for size in sizes:
            for mode in ALL:
                source, target = p.ea(mode, size), p.a()
                yield Ins(f"{name}.{size}", [source, target], [code | data(target) << 9 | (size == "l") << 8 | source.ea, source])
    for name, code in (("addq", 0x5080), ("subq", 0x5180)):
        for mode in ALTERABLE:
            value, ea = p.turn("quick", range(1, 9)), p.ea(mode, "l")
            yield Ins(f"{name}.l", [Number(value), ea], [code | (value & 7) << 9 | ea.ea, ea])
    for name, code in (("addx", 0xD180), ("subx", 0x9180)):
        for x, y in ((0, 1), (7, 6), (3, 3)):
            yield Ins(f"{name}.l", [D(x), D(y)], [code | y << 9 | x])
    for name, code in (("negx", 0x4080), ("neg", 0x4480), ("not", 0x4680)):
        for _ in range(2):
            dn = p.d()
            yield Ins(f"{name}.l", [dn], [code | data(dn)])
    for size, code in (("b", 0x4200), ("w", 0x4240), ("l", 0x4280)):
        yield from one(p, "clr", code, DATA_ALTERABLE, size, size)
    for size, code in (("b", 0x4A00), ("w", 0x4A40), ("l", 0x4A80)):
        yield from one(p, "tst", code, DATA if size == "b" else ALL, size, size)
    for name, code in (("ext.w", 0x4880), ("ext.l", 0x48C0), ("extb.l", 0x49C0), ("swap", 0x4840)):
        dn = p.d()
        yield Ins(name, [dn], [code | data(dn)])
    for name, code in (("asr", 0xE080), ("lsr", 0xE088), ("asl", 0xE180), ("lsl", 0xE188)):
        for count in (1, 8, 5):
            dn = p.d()
            yield Ins(f"{name}.l", [Number(count), dn], [code | (count & 7) << 9 | data(dn)])
        count, dn = p.d(), p.d()
        yield Ins(f"{name}.l", [count, dn], [code | 0x20 | data(count) << 9 | data(dn)])
    for value in (0, 1, 0x7F, -0x80, -1):
        dn = p.d()
        yield Ins("moveq", [Number(value, "signed", 8), dn], [0x7000 | data(dn) << 9 | value & 0xFF])
    for name, code in (("mulu.w", 0xC0C0), ("muls.w", 0xC1C0), ("divu.w", 0x80C0), ("divs.w", 0x81C0)):
        for mode in DATA:
            ea, dn = p.ea(mode, "w"), p.d()
            yield Ins(name, [ea, dn], [code | data(dn) << 9 | ea.ea, ea])
    for name, code, sign in (("mulu.l", 0x4C00, 0), ("muls.l", 0x4C00, 1), ("divu.l", 0x4C40, 0), ("divs.l", 0x4C40, 1)):
        for mode in ["dn", *SHORT_MEMORY]:
            ea, dn = p.ea(mode, "l"), p.d()
            same = data(dn) if name[0] == "d" else 0
            yield Ins(name, [ea, dn], [code | ea.ea, data(dn) << 12 | sign << 11 | same, ea])
    for name, sign in (("remu.l", 0), ("rems.l", 1)):
        for mode in ["dn", *SHORT_MEMORY]:
            ea, dn = p.ea(mode, "l"), p.d()
            rest = D(data(dn) + 3)
            yield Ins(name, [ea, Pair(rest, dn)], [0x4C40 | ea.ea, data(dn) << 12 | sign << 11 | data(rest), ea])


def bits(p):
    names = (("btst", 0x000), ("bchg", 0x040), ("bclr", 0x080), ("bset", 0x0C0))
    for name, code in names:
        for mode in DATA[:-1] if name == "btst" else DATA_ALTERABLE:
            dn, ea = p.d(), p.ea(mode, "b")
            yield Ins(name, [dn, ea], [0x0100 | code | data(dn) << 9 | ea.ea, ea])
        for mode in ["dn", *SHORT_MEMORY]:
            value, ea = Number(p.turn("bit", [0, 7, 31, 5])), p.ea(mode, "b")
            yield Ins(name, [value, ea], [0x0800 | code | ea.ea, value.value, ea])
    if p.plus:
        for name, code in (("bitrev.l", 0x00C0), ("byterev.l", 0x02C0), ("ff1.l", 0x04C0)):
            for _ in range(2):
                dn = p.d()
                yield Ins(name, [dn], [code | data(dn)])


def moves(p):
    for size, top in (("b", 1), ("w", 3), ("l", 2)):
        for source in ALL:
            if size == "b" and source == "an":
                continue
            for target in DATA_ALTERABLE:
                if not fits(p, size, source, target):
                    continue
                one_ea, other = p.ea(source, size), p.ea(target, size)
                yield motorola.move(size, top, one_ea, other)
    for size, top in (("w", 3), ("l", 2)):
        for mode in ALL:
            source, target = p.ea(mode, size), p.a()
            yield Ins(f"movea.{size}", [source, target], [top << 12 | data(target) << 9 | 0x40 | source.ea, source])
    for mode in SHORT_CONTROL:
        for members in ((0, 1, 8), (2, 3, 4, 5, 6, 7, 10, 11, 12, 13, 14), (15,), tuple(range(16))):
            listed = motorola.RegisterList(members)
            mask = sum(1 << n for n in members)
            ea = p.ea(mode, "l")
            yield Ins("movem.l", [listed, ea], [0x48C0 | ea.ea, mask, ea])
            ea = p.ea(mode, "l")
            yield Ins("movem.l", [ea, listed], [0x4CC0 | ea.ea, mask, ea])
    for mode in CONTROL:
        ea, an = p.ea(mode, "l"), p.a()
        yield Ins("lea", [ea, an], [0x41C0 | data(an) << 9 | ea.ea, ea])
    yield from one(p, "pea", 0x4840, CONTROL)
    if p.b:
        for name, code in (("mvs", 0x7100), ("mvz", 0x7180)):
            for bit, size in enumerate("bw"):
                for mode in ALL:
                    ea, dn = p.ea(mode, size), p.d()
                    yield Ins(f"{name}.{size}", [ea, dn], [code | data(dn) << 9 | bit << 6 | ea.ea, ea])
        for place, mode in enumerate(ALTERABLE):
            value = (-1, 1, 2, 3, 4, 5, 6, 7)[place % 8]
            ea = p.ea(mode, "l")
            yield Ins("mov3q.l", [Number(value), ea], [0xA140 | (value & 7 if value > 0 else 0) << 9 | ea.ea, ea])


def fits(p, size, source, target):
    """The combinations of the table behind MOVE (CFPRM page 4-48)."""
    if source in ("disp", "pc"):
        return target not in WIDE
    if source in (*WIDE, "pcx", "imm"):
        if target == "disp":
            return source == "imm" and size != "l" and p.b
        return target not in WIDE
    return True


def control(p):
    conditions = motorola.CONDITIONS
    for bit, cc in enumerate(["ra", "sr", *conditions[2:]]):
        name = f"b{cc}"
        for distance in (0x10, -2):
            yield Ins(f"{name}.s", [Target(distance)], [0x6000 | bit << 8 | distance & 0xFF])
        distance = p.turn("far", [0x1000, -0x200, 0x7FFE])
        yield Ins(f"{name}.w", [Target(distance)], [0x6000 | bit << 8, distance & 0xFFFF])
        if p.b:
            distance = p.turn("long", [0x12344, -0x10000])
            yield Ins(f"{name}.l", [Target(distance)], [0x60FF | bit << 8, *motorola.split_words(distance & 0xFFFFFFFF, 2)])
    for bit, cc in enumerate(conditions):
        dn = p.d()
        yield Ins(f"s{cc}", [dn], [0x50C0 | bit << 8 | data(dn)])
    yield from one(p, "jsr", 0x4E80, CONTROL)
    yield from one(p, "jmp", 0x4EC0, CONTROL)
    for name, word in (("halt", 0x4AC8), ("pulse", 0x4ACC), ("illegal", 0x4AFC), ("nop", 0x4E71), ("rte", 0x4E73), ("rts", 0x4E75), ("tpf", 0x51FC)):
        yield Ins(name, [], [word])
    for size, word in (("w", 0x51FA), ("l", 0x51FB)):
        source = p.immediate(size)
        yield Ins(f"tpf.{size}", [source], [word, source])
    for vector in (0, 15):
        yield Ins("trap", [Number(vector)], [0x4E40 | vector])
    for an, value in ((6, -8), (5, 0), (0, -0x8000)):
        yield Ins("link.w", [A(an), Number(value, "signed")], [0x4E50 | an, value & 0xFFFF])
        yield Ins("unlk", [A(an)], [0x4E58 | an])
    source = Immediate("w", 0x2700)
    yield Ins("stop", [source], [0x4E72, source])
    if p.plus:
        yield Ins("strldsr", [source], [0x40E7, 0x46FC, source])
    yield Ins("move.w", [Name("sr"), D(3)], [0x40C3])
    yield Ins("move.w", [Name("ccr"), D(4)], [0x42C4])
    yield Ins("move.b", [D(5), Name("ccr")], [0x44C5])
    yield Ins("move.w", [D(6), Name("sr")], [0x46C6])
    yield Ins("move.w", [source, Name("sr")], [0x46FC, source])
    source = Immediate("b", 0x1F)
    yield Ins("move.b", [source, Name("ccr")], [0x44FC, source])
    if p.usp:
        yield Ins("move.l", [A(1), Name("usp")], [0x4E61])
        yield Ins("move.l", [Name("usp"), A(2)], [0x4E6A])
    named = CONTROL_REGISTERS | LATER_REGISTERS
    for place, code in enumerate(sorted([*named, 0x000, 0x802, 0xFFF])):
        name = ("d0", "a1", "d7", "a6")[place % 4]
        target = Name(named[code]) if code in named else Space(code)
        yield Ins("movec", [Name(name), target], [0x4E7B, number(name) << 12 | code])
    if p.b:
        yield from one(p, "tas", 0x4AC0, MEMORY_ALTERABLE, "b")
        for _ in range(2):
            dn = p.d()
            yield Ins("sats.l", [dn], [0x4C80 | data(dn)])
        yield Ins("intouch", [Indirect(3)], [0xF42B])
    for bit, cache in ((1, "dc"), (2, "ic"), (3, "bc")):
        yield Ins("cpushl", [Name(cache), Indirect(bit)], [0xF428 | bit << 6 | bit])
    for bit, size in enumerate("bwl"):
        yield from one(p, "wddata", 0xFB00 | bit << 6, MEMORY_ALTERABLE, size, size)
    yield from one(p, "wdebug", 0xFBC0, SHORT_CONTROL, "l", "l", [0x0003])


def mac(p):
    """The MAC and the EMAC (CFPRM chapters 5 and 6)."""
    unit = [Name("acc0"), Name("acc1"), Name("acc2"), Name("acc3")] if p.emac else [Name("acc")]
    for name, minus in (("mac", 0), ("msac", 0x100)):
        for shift in (0, 1, 3):
            for halves in ("ll", "ul", "lu", "uu", ""):
                accumulator = p.turn("accumulator", range(len(unit)))
                target = [unit[accumulator]] if p.emac else []
                one_name, other = p.r(), p.r()
                size = "w" if halves else "l"
                factors = [Factor(one_name, halves[:1]), Factor(other, halves[1:], shift)]
                extension = (not halves) << 11 | shift << 9 | minus
                extension |= (halves[1:] == "u") << 7 | (halves[:1] == "u") << 6
                yield Ins(
                    f"{name}.{size}",
                    [*factors, *target],
                    [0xA000 | (number(other) & 7) << 9 | (accumulator & 1) << 7 | number(other) >> 3 << 6 | number(one_name),
                     extension | (accumulator >> 1) << 4],
                )
                mode = p.turn("load", SHORT_MEMORY)
                ea, loaded = p.ea(mode, "l"), p.r()
                mask = p.turn("mask", (0, 1, 0, 1, 1))
                source = Masked(ea) if mask else ea
                # The low bit of the accumulator is inverted here.
                yield Ins(
                    f"{name}.{size}",
                    [*factors, source, Name(loaded), *target],
                    [0xA000 | (number(loaded) & 7) << 9 | (~accumulator & 1) << 7 | number(loaded) >> 3 << 6 | ea.ea,
                     number(other) << 12 | extension | mask << 5 | (accumulator >> 1) << 4 | number(one_name), ea],
                )
                if p.emac:
                    second = (accumulator + 1) % 4
                    for add, plus_name in ((1, "aac"), (3, "sac")):
                        yield Ins(
                            f"{'ms' if minus else 'ma'}{plus_name}.{size}",
                            [*factors, unit[accumulator], unit[second]],
                            [0xA000 | (number(other) & 7) << 9 | (accumulator & 1) << 7 | number(other) >> 3 << 6 | number(one_name),
                             extension | (accumulator >> 1) << 4 | second << 2 | add],
                        )
    others = [(4, Name("macsr")), (6, Name("mask"))]
    if p.emac:
        others += [(5, Name("accext01")), (7, Name("accext23"))]
    for field, target in [*enumerate(unit), *others]:
        for mode in ("dn", "an", "imm"):
            ea = p.ea(mode, "l")
            yield Ins("move.l", [ea, target], [0xA100 | field << 9 | ea.ea, ea])
        name = p.r()
        yield Ins("move.l", [target, Name(name)], [0xA180 | field << 9 | number(name)])
        if p.emac and field < 4:
            name = p.r()
            yield Ins("movclr.l", [target, Name(name)], [0xA1C0 | field << 9 | number(name)])
            source = (field + 1) % 4
            yield Ins("move.l", [unit[source], target], [0xA110 | field << 9 | source])
    yield Ins("move.l", [Name("macsr"), Name("ccr")], [0xA9C0])


def fpu(p):
    if not p.fpu:
        return
    formats = {"l": 0, "s": 1, "w": 4, "d": 5, "b": 6}
    monadic = ("fint", "fintrz", "fsqrt", "fabs", "fneg")
    dyadic = ("fmove", "fdiv", "fadd", "fmul", "fsub", "fcmp")
    codes = {name: motorola.FPU_MONADIC[name] for name in monadic} | {name: motorola.FPU_DYADIC[name] for name in dyadic}
    codes |= motorola.FPU_ROUNDED | {"ftst": 0x3A}
    fp = lambda n: Name(f"fp{n & 7}")
    for place, (name, opmode) in enumerate(codes.items()):
        source, target = place & 7, place * 3 + 1 & 7
        shown = [] if name == "ftst" else [fp(target)]
        yield Ins(f"{name}.d", [fp(source), *shown], [0xF200, source << 10 | target << 7 | opmode])
        for size, code in formats.items():
            mode = p.turn("fpu", ["dn", "ind", "post", "pre", "disp", "pc"])
            if mode == "dn" and size == "d":
                mode = "ind"
            ea = p.ea(mode, size)
            yield Ins(f"{name}.{size}", [ea, *shown], [0xF200 | ea.ea, 0x4000 | code << 10 | target << 7 | opmode, ea])
    for size, code in formats.items():
        for mode in ["dn", *SHORT_MEMORY] if size != "d" else SHORT_MEMORY:
            ea, n = p.ea(mode, size), p.turn("fp", range(8))
            yield Ins(f"fmove.{size}", [fp(n), ea], [0xF200 | ea.ea, 0x6000 | code << 10 | n << 7, ea])
    for name, field in (("fpcr", 4), ("fpsr", 2), ("fpiar", 1)):
        for mode in ["dn", *(["an"] if field == 1 else []), *SHORT_MEMORY, "pc"]:
            ea = p.ea(mode, "l")
            yield Ins("fmove.l", [ea, Name(name)], [0xF200 | ea.ea, 0x8000 | field << 10, ea])
            if mode != "pc":
                ea = p.ea(mode, "l")
                yield Ins("fmove.l", [Name(name), ea], [0xF200 | ea.ea, 0xA000 | field << 10, ea])
    for members in ((0, 1), (7,), (2, 3, 4, 7), tuple(range(8))):
        listed, mask = motorola.FpList(members), sum(0x80 >> n for n in members)
        for mode in SHORT_CONTROL + ["pc"]:
            ea = p.ea(mode, "l")
            yield Ins("fmovem.d", [ea, listed], [0xF200 | ea.ea, 0xD000 | mask, ea])
            if mode != "pc":
                ea = p.ea(mode, "l")
                yield Ins("fmovem.d", [listed, ea], [0xF200 | ea.ea, 0xF000 | mask, ea])
    yield Ins("fnop", [], [0xF280, 0])
    for bit, cc in enumerate(motorola.FPU_CONDITIONS):
        yield Ins(f"fb{cc}.w", [Target(0x20 if bit else 0x40)], [0xF280 | bit, 0x20 if bit else 0x40])
        yield Ins(f"fb{cc}.l", [Target(-0x10000)], [0xF2C0 | bit, 0xFFFF, 0x0000])
    yield from one(p, "fsave", 0xF300, SHORT_CONTROL)
    yield from one(p, "frestore", 0xF340, [*SHORT_CONTROL, "pc"])


def told_by(word, why, extension, follow=None):
    """A `?` word that the next word tells, and the row that starts with that
    word: an instruction, or without one another `?`."""
    yield Unknown(word, why, [extension, 0])
    yield follow or Unknown(extension, "undefined")


def missing(p):
    """What the processor lacks, and what no ColdFire processor has."""
    if not p.b:
        yield from (Unknown(word, "ISA_B", extension) for word, extension in (
            (0x60FF, [0, 0x100]), (0x0C00, [1]), (0x0C40, [1]), (0xB001, []), (0xB041, []), (0xB0C1, []), (0x7101, []),
            (0x71C1, []), (0xA340, []), (0x4C81, []), (0x4AD0, []), (0xF42B, []), (0x117C, [1, 4]), (0x317C, [1, 4]),
        ))
    if not p.plus:
        yield from (Unknown(word, "ISA_A+", extension) for word, extension in (
            (0x00C1, []), (0x02C1, []), (0x04C1, []), (0x40E7, [0x46FC, 0x2700]),
        ))
    if not p.usp:
        yield from (Unknown(word, "ISA_A+") for word in (0x4E61, 0x4E6A))
    if not p.emac:
        yield from (Unknown(word, "EMAC", extension) for word, extension in (
            (0xA080, [0]), (0xA010, [0]), (0xA300, []), (0xA380, []), (0xA1C0, []), (0xA110, []), (0xAB00, []),
            (0xAF80, []),
        ))
        # Another accumulator, and a second one.
        yield from told_by(0xA000, "EMAC", 0x0010)
        yield from told_by(0xA001, "EMAC", 0x0801, Ins("btst", [Number(3), D(1)], [0x0801, 3]))
    if not p.fpu:
        yield from (Unknown(word, "FPU", extension) for word, extension in (
            (0xF200, [0]), (0xF280, [0]), (0xF281, [0x10]), (0xF310, []), (0xF350, []),
        ))
        # A scale of 8.
        yield from told_by(0x2030, "FPU", 0x1E00, Ins("move.b", [D(0), D(7)], [0x1E00]))
    undefined = (
        # Sizes, modes and instructions that only the 68000 family has.
        (0x0000, [1]), (0x0040, [1]), (0x0A3C, [1]), (0x0600, [1]), (0x0610, [1]), (0x0690, [0, 1]), (0x0108, [0]),
        (0x0838, [1, 0]), (0x013C, [1]), (0x1008, []), (0x1240, []), (0x13FC, [1, 0, 0x100]), (0x21BC, [0, 1, 0x1800]),
        (0x23FC, [0, 1, 0, 0x100]), (0x21AD, [4, 0x1800]), (0x21A8, [4, 0x1800]), (0x4040, []), (0x4400, []),
        (0x4600, []), (0x4690, []), (0x4180, []), (0x4808, [0, 0]), (0x4848, []), (0x4890, [3]), (0x48E7, [0x8000]),
        (0x4CDF, [1]), (0x4AC0, []), (0x4AFA, []), (0x4C38, [0, 0]), (0x4E70, []), (0x4E74, [4]),
        (0x4E76, []), (0x4E77, []), (0x4E7A, [0x0801]), (0x5000, []), (0x5040, []), (0x51C8, [0xFFFE]), (0x50D0, []),
        (0x50FC, []), (0x8000, []), (0x8100, []), (0x8150, []), (0x9000, []), (0x90C0, []), (0x9188, []), (0xB108, []),
        (0xB110, []), (0xC100, []), (0xC141, []), (0xC040, []), (0xD000, []), (0xD0C0, []), (0xD188, []), (0xE000, []),
        (0xE040, []), (0xE098, []), (0xE090, []), (0xE0D0, []), (0xE9C0, [0]),
        # Addresses that the MAC does not have.
        (0xA0B0, [0, 0x1800]), (0xA0B8, [0, 0]),
        # Reserved words of line A and line F.
        (0xA9C1, []), (0xA9D0, []), (0xF000, []), (0xF408, []), (0xF4D8, []), (0xF500, []), (0xF620, [0x9000]),
        (0xF800, [0x01C0, 0]), (0xFB00, []), (0xFBE0, [3]),
    )
    for word, extension in undefined:
        yield Unknown(word, "undefined", extension)
    # Reserved bits of a division, the reserved scale factor of the MAC, another
    # number behind WDEBUG, an index of 16 bits and a full extension word.
    yield from told_by(0x4C40, "undefined", 0x0400)
    yield from told_by(0xA000, "undefined", 0x0400)
    yield from told_by(0xFBD0, "undefined", 0x0000)
    yield from told_by(0x2030, "undefined", 0x1000, Ins("move.b", [D(0), D(0)], [0x1000]))
    yield from told_by(0x2030, "undefined", 0x1920, Ins("move.b", [Indirect(0, "-"), Indirect(4, "-")], [0x1920]))
    if p.fpu:
        yield from (Unknown(word, "undefined", extension) for word, extension in (
            (0xF230, [0x4000, 0x1800]), (0xF248, [0, 4]), (0xF318, []), (0xF320, []),
        ))
        # Extended and packed numbers, a double in a data register, an immediate,
        # two control registers, FMOVEM with other modes and FSIN.
        yield from told_by(0xF210, "undefined", 0x4800)
        yield from told_by(0xF210, "undefined", 0x4C01, Ins("mulu.l", [D(1), D(0)], [0x4C01, 0]))
        for word, extension in ((0xF200, 0x5400), (0xF23C, 0x4000), (0xF210, 0x9800), (0xF210, 0xC0FF), (0xF218, 0xD001), (0xF200, 0x000E)):
            yield from told_by(word, "undefined", extension)


def rows_of(name):
    p = Profile(name)
    for section in (integer, bits, moves, control, mac, fpu):
        yield from section(p)
    yield from missing(p)
    # No row ends the file in front of the words that it needs. Code shows
    # several `nop` as one row.
    yield Ins("nop", [], [0x4E71])
    yield Ins("rts", [], [0x4E75])
    yield Ins("rts", [], [0x4E75])


# Checks.


def spelled(ins, line):
    """The line of objdump with the names of the manual."""
    name, _, operands = line.partition(" ")
    if ins.name in ("divu.l", "divs.l"):
        # objdump writes the one register of a quotient twice.
        parts = motorola.split_operands(operands.strip())
        if name in ("remul", "remsl") and len(parts) == 3 and parts[1] == parts[2]:
            return f"{'divul' if name == 'remul' else 'divsl'} {','.join(parts[:2])}"
    if ins.name == "move.b" and name == "movew" and "%ccr" in operands:
        return f"moveb {operands}"
    return f"{name} {operands}".rstrip()


def converted_text(ins, line):
    text = motorola.convert(ins, spelled(ins, line))
    name, _, operands = text.partition(" ")
    return f"{NAMES.get(name, name)} {operands}".rstrip()


def defect(profile, ins, line, length):
    """Why objdump does not give the text of an encoding, or None. The text then
    comes from the manual."""
    missing_row = line.startswith(".short")
    if ins.name == "cmpa.w" and missing_row:
        return "CMPA.W is missing (CFPRM CMPA: .W first appeared in ISA_B)"
    if ins.name == "intouch" and line.startswith("cpushl nc,"):
        return "INTOUCH is read as CPUSHL without a cache (CFPRM CPUSHL: the value 00 is reserved)"
    if re.fullmatch(r"m[as][as]ac\.[wl]", ins.name) and re.match(r"ms?ac[wl] ", line):
        return "the second accumulator of EMAC_B is ignored (CFPRM MAAAC, MASAC, MSAAC and MSSAC)"
    if ins.name == "bra.l" and line.startswith("bras") and profile.startswith("isa-c"):
        return BRANCH
    if ins.name == "move.l" and ins.operands[-1].text().startswith("accext") and length == 2 and len(ins.data) == 6:
        return "an immediate for ACCext01 and ACCext23 is read as a register (CFPRM MOVE to ACCext01: #<data>)"
    if ins.name == "fmove.l" and ins.operands[-1].text() == "fpiar" and missing_row:
        return "FMOVE from an address register to FPIAR is missing (CFPRM FMOVE to FPIAR: mode 001)"
    if ins.name == "frestore" and missing_row:
        return "FRESTORE from a PC-relative frame is missing (CFPRM FRESTORE: mode 111, register 010)"
    if ins.name == "movec" and re.search(r"%\w+$", line):
        return "MOVEC has the names of other processors (CFPRM table 8-3)"
    if ins.name == "movec" and re.search(r",0x[0-9a-f]+$", line):
        return "MOVEC has no name for a register of CFPRM table 8-3"
    return None


# The page of BRA has the long form from ISA_B on. Table 3-16 marks it for ISA_A+
# and ISA_B and not for ISA_C, and binutils has it for ISA_B alone. The rows
# follow the page, as for Bcc and BSR.
BRANCH = "BRA.L is missing for ISA_C (CFPRM BRA: longword supported starting with ISA_B)"

AS_EXCEPTIONS = [
    (BRANCH, lambda ins, message: ins.name == "bra.l"),
    ("FMOVE from an address register to FPIAR is missing (CFPRM FMOVE to FPIAR)", lambda ins, message: ins.name == "fmove.l" and ins.operands[-1].text() == "fpiar" and "mismatch" in message),
    ("FRESTORE from a PC-relative frame is missing (CFPRM FRESTORE)", lambda ins, message: ins.name == "frestore" and "mismatch" in message),
    ("an immediate source to Dx becomes ADDI, ANDI, CMPI, ORI or SUBI", lambda ins, message: isinstance(ins.operands[0], Immediate) and re.search(r" (or|and|sub|add|cmp)i[bwl] ", message)),
    ("MOVE to CCR has a word size only (CFPRM MOVE to CCR: byte)", lambda ins, message: ins.name == "move.b" and ins.operands[-1].text() == "ccr"),
    ("the control registers belong to a device, which -march does not name", lambda ins, message: ins.name == "movec"),
    ("STRLDSR is ISA_A+ only (CFPRM table 3-16: ISA_C too)", lambda ins, message: ins.name == "strldsr" and "needs ColdFire ISA_A+" in message),
    ("CMPA.W is missing (CFPRM CMPA: .W first appeared in ISA_B)", lambda ins, message: ins.name == "cmpa.w"),
    ("INTOUCH is missing (CFPRM INTOUCH)", lambda ins, message: ins.name == "intouch"),
    ("the instructions of EMAC_B are missing (CFPRM MAAAC, MASAC, MSAAC and MSSAC)", lambda ins, message: re.fullmatch(r"m[as][as]ac\.[wl]", ins.name)),
    ("an empty displacement of (d8,PC,Xi) is refused", lambda ins, message: any(isinstance(each, Brief) and each.n is None and not each.value for each in ins.operands)),
]

LENIENT = [
    ("an address register, a memory operand or an immediate is read as a data register (CFPRM: these forms have Dx only)",
     lambda row, line: row.word >> 12 in (0, 4, 5) and row.word & 0x38 and re.search(r"%d\d$|%d\d,%(ccr|sr)$", line)),
    ("an index of 16 bits, a scale of 8 and a full extension word are taken on every processor (CFPRM table 2-1)",
     lambda row, line: row.word & 0x3F == 0x30 and "@(" in line),
    ("BTST takes an immediate (CFPRM BTST: no such mode)", lambda row, line: line.startswith("btst") and ",#" in line),
    ("TAS takes a data register (CFPRM TAS: memory only)", lambda row, line: line.startswith("tas %d")),
    ("a branch displacement of FFh is a byte (CFPRM Bcc: 32 bits from ISA_B on)", lambda row, line: row.word & 0xF0FF == 0x60FF),
    ("CPUSHL without a cache (CFPRM CPUSHL: the value 00 is reserved)", lambda row, line: line.startswith("cpushl nc,")),
    ("the MAC takes the fields of the EMAC (CFPRM chapter 5: one accumulator)", lambda row, line: row.why == "EMAC" and re.match(r"ms?ac[wl] ", line)),
    ("a reserved field of the command word is ignored (CFPRM chapter 7)", lambda row, line: row.word >> 8 == 0xF2),
]


def check_assembler(arguments, profile, rows, texts, report):
    machine, options = PROFILES[profile]
    instructions = [(row, text) for row, text in zip(rows, texts) if isinstance(row, Ins)]
    lines = [motorola.gas_line(row) for row, _ in instructions]
    for (row, found), line, output in zip(instructions, lines, motorola.assemble(arguments.assembler, options, lines)):
        if output == row.data:
            continue
        if isinstance(output, bytes):
            other = motorola.objdump_alone(arguments.objdump, machine, row.here, output)
            if other[1] == found[1]:
                continue
            message = f"{output.hex()} {other[1]}"
        else:
            message = output
        reason = next((reason for reason, test in AS_EXCEPTIONS if test(row, message)), None)
        if reason:
            report.counts["GNU as: " + reason] += 1
        else:
            report.append(f"{profile} {row.data.hex()} {row.text()}: GNU as {line!r} gives {message}")


def profile_rows(arguments, profile, report):
    machine, _ = PROFILES[profile]
    rows, address = list(rows_of(profile)), BASE
    for row in rows:
        address += len(row.encode(address))
    texts = motorola.decode_all(arguments.objdump, machine, rows)
    lines = []
    for row, found in zip(rows, texts):
        if isinstance(row, Unknown):
            _, line = motorola.objdump_alone(arguments.objdump, machine, BASE, row.full)
            if not line.startswith(".short"):
                reason = next((reason for reason, test in LENIENT if test(row, line)), None)
                if reason:
                    report.counts["?: " + reason] += 1
                else:
                    report.append(f"{profile} {row.full.hex()} ? ({row.why}): objdump has {line!r}")
        else:
            length, line = found
            try:
                converted = converted_text(row, line)
            except motorola.Mismatch as error:
                converted = f"unreadable {error}"
            if len(row.data) > 6:
                report.append(f"{profile} {row.data.hex()} {row.text()}: more than three words")
            if converted != row.text() or length != len(row.data):
                reason = defect(profile, row, line, length)
                if reason:
                    report.counts["objdump: " + reason] += 1
                else:
                    report.append(f"{profile} {row.data.hex()} {row.text()!r}: objdump has {length} bytes {line!r}, read as {converted!r}")
        lines.append(f"{profile}\t{row.data.hex()}\t{row.text()}")
    check_assembler(arguments, profile, rows, texts, report)
    report.counts[f"rows of {profile}"] += len(rows)
    return lines


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--objdump", default="m68k-linux-gnu-objdump")
    parser.add_argument("--assembler", default="m68k-linux-gnu-as")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    arguments = parser.parse_args()
    version = subprocess.run([arguments.objdump, "--version"], check=True, capture_output=True, text=True).stdout
    lines = [
        f"# {version.splitlines()[0]}",
        f"# scripts/generate_coldfire_vectors.py; the first address of a profile is {BASE:#x}",
        "# profile\tbytes\ttext, or ? for an encoding without an instruction",
    ]
    report = motorola.Report()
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
