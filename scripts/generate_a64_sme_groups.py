#!/usr/bin/env python3
"""Write tests/fixtures/aarch64-sme-groups.tsv with LLVM MC as the reference.

FORMS has the encoding classes of the SME2 instructions on groups of vectors and
on slices of ZA. The rest is in generate_a64_sve_forms.py:

    python3 scripts/generate_a64_sme_groups.py --llvm-mc llvm-mc-19 > FILE
"""

import argparse
import random

from generate_a64_sve_forms import write

# The bits of the slice number, and of the element number in the forms with one
# element, are free. So the masks have only the bits of the operation.
ONE_VECTOR = 0xFFF09C18
WITH_VECTOR = 0xFFE09C18
WITH_GROUP = 0xFFA09C38
LONG = "smlal", "smlsl", "umlal", "umlsl"
LONGEST = "smlall", "smlsll", "umlall", "umlsll"
FLOAT_LONG = "fmlal", "fmlsl", "bfmlal", "bfmlsl"
STEPS = 0x00, 0x08, 0x10, 0x18


def steps(mask, value, names):
    return ((mask, value | step, name) for step, name in zip(STEPS, names))


def grouped(low, value, names):
    """An element form for two vectors, and for four with bit 15."""
    for count in (0x9038, 0x9078):
        yield from steps(0xFFF00000 | low | count, value | (count == 0x9078) << 15, names)


FORMS = [
    # Loads and stores: the size is in bits 14 and 13, and bit 15 means four vectors.
    *((0xFFE08000, 0xA0000000 | kind << 21 | four << 15, name) for four in (0, 1)
      for kind, name in ((0, "ld"), (1, "st"), (2, "ld"), (3, "st"), (8, "ld"), (9, "st"), (10, "ld"), (11, "st"))),
    # Slices of tiles and of the array.
    *((0xFF3F1C00, value, name) for value, name in (
        (0xC0040000, "mov"), (0xC0040400, "mov"), (0xC0060000, "mov"), (0xC0060400, "mov"),
    )),
    *((0xFFFF9C00, value, name) for value, name in (
        (0xC0040800, "mov"), (0xC0040C00, "mov"), (0xC0060800, "mov"), (0xC0060C00, "mov"),
    )),
    *((0xFFFF9FF8, value, "zero") for value in (
        0xC00C0000, 0xC00E0000, 0xC00C8000, 0xC00D0000, 0xC00D8000, 0xC00E8000, 0xC00F0000, 0xC00F8000,
    )),
    # ZA with one vector and one vector.
    *steps(ONE_VECTOR, 0xC1200400, LONGEST),
    *steps(ONE_VECTOR, 0xC1600400, LONGEST),
    (0xFFF09C1C, 0xC1200404, "usmlall"),
    (0xFFF09C1C, 0xC1300400, "fmlall"),
    *steps(ONE_VECTOR, 0xC1200C00, FLOAT_LONG),
    *steps(ONE_VECTOR, 0xC1600C00, LONG),
    (ONE_VECTOR, 0xC1300C00, "fmlal"),
    # ZA with a group and one vector. Bit 20 means four vectors.
    *steps(0xFFA09C1E, 0xC1200000, LONGEST),
    (0xFFE09C1E, 0xC1200004, "usmlall"),
    (0xFFE09C1E, 0xC1200014, "sumlall"),
    (0xFFE09C1E, 0xC1200002, "fmlall"),
    *steps(0xFFE09C1C, 0xC1200800, FLOAT_LONG),
    *steps(0xFFE09C1C, 0xC1600800, LONG),
    (0xFFE09C1C, 0xC1200804, "fmlal"),
    *steps(WITH_VECTOR, 0xC1201000, ("fdot", "fdot", "bfdot", "fdot")),
    *steps(WITH_VECTOR, 0xC1201400, ("sdot", "usdot", "udot", "sudot")),
    *steps(WITH_VECTOR, 0xC1601400, ("sdot", "sdot", "udot", "udot")),
    *steps(0xFFA09C18, 0xC1201800, ("fmla", "fmls", "add", "sub")),
    *steps(WITH_VECTOR, 0xC1201C00, ("fmla", "fmls")),
    *steps(WITH_VECTOR, 0xC1601C00, ("bfmla", "bfmls")),
    # ZA with two groups. Bit 16 means four vectors.
    *steps(0xFFA09C3E, 0xC1A00000, LONGEST),
    (0xFFE09C3E, 0xC1A00004, "usmlall"),
    (0xFFE09C3E, 0xC1A00020, "fmlall"),
    *steps(0xFFE09C3C, 0xC1A00800, FLOAT_LONG),
    *steps(0xFFE09C3C, 0xC1E00800, LONG),
    (0xFFE09C3C, 0xC1A00820, "fmlal"),
    *steps(0xFFE09C38, 0xC1A01000, ("fdot", "fmla", "bfdot", "fmls")),
    *steps(0xFFE09C38, 0xC1A01020, ("fdot",)),
    *steps(0xFFE09C38, 0xC1A01030, ("fdot",)),
    *steps(0xFFE09C38, 0xC1E01000, ("", "bfmla", "", "bfmls")),
    *steps(0xFFE09C38, 0xC1A01400, ("sdot", "usdot", "udot")),
    *steps(0xFFE09C38, 0xC1E01400, ("sdot", "sdot", "udot", "udot")),
    *steps(WITH_GROUP, 0xC1A01800, ("fmla", "fmls", "add", "sub")),
    # ZA with one group.
    *steps(0xFFBE9C18, 0xC1A01C00, ("fadd", "fsub", "add", "sub")),
    *steps(0xFFFE9C18, 0xC1A41C00, ("fadd", "fsub")),
    *steps(0xFFFE9C18, 0xC1E41C00, ("bfadd", "bfsub")),
    # ZA with one vector and an element.
    *steps(0xFFF0001C, 0xC1000000, LONGEST),
    *steps(0xFFF0101C, 0xC1800000, LONGEST),
    (0xFFF0001C, 0xC1000004, "usmlall"),
    (0xFFF0001C, 0xC1000014, "sumlall"),
    (0xFFF0001C, 0xC1400000, "fmlall"),
    *steps(0xFFF01018, 0xC1801000, FLOAT_LONG),
    *steps(0xFFF01018, 0xC1C01000, LONG),
    (0xFFF01010, 0xC1C00000, "fmlal"),
    # ZA with a group and an element. Bit 15 means four vectors.
    *grouped(0, 0xC1100000, LONGEST),
    *grouped(0x800, 0xC1900000, LONGEST),
    *grouped(0, 0xC1100020, ("usmlall",)),
    *grouped(0, 0xC1100030, ("sumlall",)),
    (0xFFF09038, 0xC1900020, "fmlall"),
    (0xFFF09078, 0xC1108040, "fmlall"),
    *grouped(0, 0xC1901000, FLOAT_LONG),
    *grouped(0, 0xC1D01000, LONG),
    (0xFFF09030, 0xC1901030, "fmlal"),
    (0xFFF09070, 0xC1909020, "fmlal"),
    *((0xFFF09030 | (value & 0x8000) >> 9, value, name) for value, name in (
        (0xC1101000, "fmla"), (0xC1101010, "fmls"), (0xC1101020, "bfmla"), (0xC1101030, "bfmls"),
        (0xC1109000, "fmla"), (0xC1109010, "fmls"), (0xC1109020, "bfmla"), (0xC1109030, "bfmls"),
    )),
    (0xFFF09030, 0xC1D00020, "fdot"),
    (0xFFF09070, 0xC1109040, "fdot"),
    (0xFFF09030, 0xC1D01020, "fvdot"),
    *((0xFFF09038, 0xC1500000 | low, name) for low, name in (
        (0x00, "fmla"), (0x08, "fvdot"), (0x10, "fmls"), (0x18, "bfvdot"), (0x20, "svdot"), (0x30, "uvdot"),
        (0x38, "fdot"),
    )),
    *((0xFFF09078, 0xC1508000 | low, name) for low, name in (
        (0x00, "fmla"), (0x08, "fdot"), (0x10, "fmls"), (0x20, "svdot"), (0x28, "usvdot"), (0x30, "uvdot"),
        (0x38, "suvdot"),
    )),
    *grouped(0, 0xC1501000, ("sdot", "fdot", "udot", "bfdot")),
    *grouped(0, 0xC1501020, ("sdot", "usdot", "udot", "sudot")),
    *grouped(0x800, 0xC1D00000, ("fmla", "sdot", "fmls", "udot")),
    (0xFFF09878, 0xC1D08808, "svdot"),
    (0xFFF09878, 0xC1D08818, "uvdot"),
    (0xFFF09830, 0xC1D00800, "fvdotb"),
    (0xFFF09830, 0xC1D00810, "fvdott"),
    # Groups from predicates and from whole vectors.
    (0xFF21E001, 0xC1208000, "sel"),
    (0xFF23E043, 0xC1218000, "sel"),
    *((0xFF20FC01, value, name) for value, name in (
        (0xC120C000, "fclamp"), (0xC120C400, "sclamp"), (0xC120C401, "uclamp"), (0xC120D000, "zip"),
        (0xC120D001, "uzp"),
    )),
    *((0xFF20FC03, value, name) for value, name in (
        (0xC120C800, "fclamp"), (0xC120CC00, "sclamp"), (0xC120CC01, "uclamp"),
    )),
    (0xFFE0FC01, 0xC120D400, "zip"),
    (0xFFE0FC01, 0xC120D401, "uzp"),
    # A group with itself and one vector or another group. Bit 11 means four vectors.
    *((0xFF30F7E1, 0xC120A000 | low, name) for low, name in (
        (0x000, "smax"), (0x001, "umax"), (0x020, "smin"), (0x021, "umin"), (0x100, "fmax"), (0x101, "fmin"),
        (0x120, "fmaxnm"), (0x121, "fminnm"), (0x180, "fscale"), (0x220, "srshl"), (0x221, "urshl"),
        (0x300, "add"), (0x400, "sqdmulh"),
    )),
    *((0xFF20F7E1, 0xC120B000 | low, name) for low, name in (
        (0x000, "smax"), (0x001, "umax"), (0x020, "smin"), (0x021, "umin"), (0x100, "fmax"), (0x101, "fmin"),
        (0x120, "fmaxnm"), (0x121, "fminnm"), (0x140, "famax"), (0x141, "famin"), (0x180, "fscale"),
        (0x220, "srshl"), (0x221, "urshl"), (0x400, "sqdmulh"),
    )),
    # Narrowing shifts.
    *((0xFFF0FC20, value, name) for value, name in (
        (0xC1E0D400, "sqrshr"), (0xC1E0D420, "uqrshr"), (0xC1F0D400, "sqrshru"),
    )),
    *((0xFF20FC60, value, name) for value, name in (
        (0xC120D800, "sqrshr"), (0xC120D820, "uqrshr"), (0xC120D840, "sqrshru"), (0xC120DC00, "sqrshrn"),
        (0xC120DC20, "uqrshrn"), (0xC120DC40, "sqrshrun"),
    )),
    # Conversions, unpacking, and ZIP and UZP of four vectors.
    *((0xFFFFFC20, value, name) for value, name in (
        (0xC120E000, "fcvt"), (0xC120E020, "fcvtn"), (0xC160E000, "bfcvt"), (0xC160E020, "bfcvtn"),
        (0xC123E000, "sqcvt"), (0xC123E020, "uqcvt"), (0xC163E000, "sqcvtu"),
    )),
    *((0xFF7FFC60, value, name) for value, name in (
        (0xC133E000, "sqcvt"), (0xC133E020, "uqcvt"), (0xC133E040, "sqcvtn"), (0xC133E060, "uqcvtn"),
    )),
    *((0xFF7FFC60, value, name) for value, name in ((0xC173E000, "sqcvtu"), (0xC173E040, "sqcvtun"))),
    (0xFFFFFC01, 0xC1A0E000, "fcvt"),
    (0xFFFFFC01, 0xC1A0E001, "fcvtl"),
    (0xFF2FFC01, 0xC125E000, "sunpk"),
    (0xFF2FFC01, 0xC125E001, "uunpk"),
    (0xFF3EFC63, 0xC136E000, "zip"),
    (0xFF3EFC63, 0xC136E002, "uzp"),
    *((0xFFEFFC21, value, name) for value, name in (
        (0xC121E000, "fcvtzs"), (0xC121E020, "fcvtzu"), (0xC122E000, "scvtf"), (0xC122E020, "ucvtf"),
        (0xC1A8E000, "frintn"), (0xC1A9E000, "frintp"), (0xC1AAE000, "frintm"), (0xC1ACE000, "frinta"),
    )),
]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--llvm-mc", default="llvm-mc")
    options = parser.parse_args()
    forms = [form for form in FORMS if form[2]]
    write(options.llvm_mc, forms, "a64-sme-groups", "generate_a64_sme_groups.py", random.Random(1622), keep=1)


if __name__ == "__main__":
    main()
