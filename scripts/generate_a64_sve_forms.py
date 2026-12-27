#!/usr/bin/env python3
"""Write tests/fixtures/aarch64-sve-forms.tsv with LLVM MC as the reference.

Each line of FORMS is an encoding class: the fixed bits, their values and a name.
The script fills the other bits with random values, asks LLVM MC for the text, and
keeps some words of each class that are instructions and some that are not:

    python3 scripts/generate_a64_sve_forms.py --llvm-mc llvm-mc-19 > FILE
"""

import argparse
import random
import re
import subprocess

from generate_a64_fixed_fields import MATTR, bytes_of, disassemble

SIZED = 0xFF3FE000
PLAIN = 0xFF20FC00
FORMS = [
    # Predicated forms with the size in bits 23 and 22.
    *((SIZED, 0x04000000 | code << 16 | low, name) for code, low, name in (
        (0x04, 0, "addpt"), (0x05, 0, "subpt"), (0x10, 0xA000, "sxtb"), (0x11, 0xA000, "uxtb"),
        (0x12, 0xA000, "sxth"), (0x13, 0xA000, "uxth"), (0x14, 0xA000, "sxtw"), (0x15, 0xA000, "uxtw"),
        (0x16, 0xA000, "abs"), (0x17, 0xA000, "neg"), (0x18, 0xA000, "cls"), (0x19, 0xA000, "clz"),
        (0x1A, 0xA000, "cnt"), (0x1B, 0xA000, "cnot"), (0x1E, 0xA000, "not"),
    )),
    *((SIZED, 0x44000000 | code << 16 | low, name) for code, low, name in (
        (0x00, 0xA000, "urecpe"), (0x01, 0xA000, "ursqrte"), (0x08, 0xA000, "sqabs"), (0x09, 0xA000, "sqneg"),
        (0x02, 0x8000, "srshl"), (0x03, 0x8000, "urshl"), (0x06, 0x8000, "srshlr"), (0x07, 0x8000, "urshlr"),
        (0x08, 0x8000, "sqshl"), (0x09, 0x8000, "uqshl"), (0x0A, 0x8000, "sqrshl"), (0x0B, 0x8000, "uqrshl"),
        (0x0C, 0x8000, "sqshlr"), (0x0D, 0x8000, "uqshlr"), (0x0E, 0x8000, "sqrshlr"),
        (0x0F, 0x8000, "uqrshlr"), (0x10, 0x8000, "shadd"), (0x11, 0x8000, "uhadd"), (0x12, 0x8000, "shsub"),
        (0x13, 0x8000, "uhsub"), (0x14, 0x8000, "srhadd"), (0x15, 0x8000, "urhadd"), (0x16, 0x8000, "shsubr"),
        (0x17, 0x8000, "uhsubr"), (0x18, 0x8000, "sqadd"), (0x19, 0x8000, "uqadd"), (0x1A, 0x8000, "sqsub"),
        (0x1B, 0x8000, "uqsub"), (0x1C, 0x8000, "suqadd"), (0x1D, 0x8000, "usqadd"), (0x1E, 0x8000, "sqsubr"),
        (0x1F, 0x8000, "uqsubr"), (0x11, 0xA000, "addp"), (0x14, 0xA000, "smaxp"), (0x15, 0xA000, "umaxp"),
        (0x16, 0xA000, "sminp"), (0x17, 0xA000, "uminp"), (0x04, 0xA000, "sadalp"), (0x05, 0xA000, "uadalp"),
    )),
    *((SIZED, 0x64000000 | code << 16 | low, name) for code, low, name in (
        (0x10, 0x8000, "faddp"), (0x14, 0x8000, "fmaxnmp"), (0x15, 0x8000, "fminnmp"), (0x16, 0x8000, "fmaxp"),
        (0x17, 0x8000, "fminp"), (0x10, 0xA000, "faddqv"), (0x14, 0xA000, "fmaxnmqv"),
        (0x15, 0xA000, "fminnmqv"), (0x16, 0xA000, "fmaxqv"), (0x17, 0xA000, "fminqv"),
    )),
    # Three vectors.
    *((PLAIN, value, name) for value, name in (
        (0x04200800, "addpt"), (0x04200C00, "subpt"), (0x04201000, "sqadd"), (0x04201400, "uqadd"),
        (0x04201800, "sqsub"), (0x04201C00, "uqsub"), (0x0420B000, "ftssel"), (0x05203400, "tbxq"),
        (0x4400C000, "sclamp"), (0x4400C400, "uclamp"), (0x4400D000, "mlapt"), (0x4400D800, "madpt"),
        (0x4400E000, "zipq1"), (0x4400E400, "zipq2"), (0x4400E800, "uzpq1"), (0x4400EC00, "uzpq2"),
        (0x4400F800, "tblq"), (0x64202400, "fclamp"),
    )),
    (0xFF3FFC00, 0x0420B800, "fexpa"),
    (0xFFA0FC0F, 0x25A02000, "cterm"),
    (0xFFE0E000, 0x65200000, "bfmla"),
    (0xFFE0E000, 0x65202000, "bfmls"),
    # The conversions between sizes.
    *((0xFFFFE000, value, name) for value, name in (
        (0x052E8000, "revd"), (0x640AA000, "fcvtxnt"), (0x6488A000, "fcvtnt"), (0x64CAA000, "fcvtnt"),
        (0x6489A000, "fcvtlt"), (0x64CBA000, "fcvtlt"), (0x648AA000, "bfcvtnt"),
    )),
    # Complex numbers.
    (0xFF208000, 0x64000000, "fcmla"),
    (0xFF3EE000, 0x64008000, "fcadd"),
    # Elements and parts.
    (0xFFE0FC00, 0x05202400, "dupq"),
    (0xFFF0FC00, 0x05602400, "extq"),
    (0xFF38FC00, 0x05283800, "pmov"),
    *((0xFFE0F000, value, name) for value, name in (
        (0x64205000, "fmlalb"), (0x64A05000, "fmlalt"), (0x6420C000, "fmlallbb"), (0x6460C000, "fmlallbt"),
        (0x64A0C000, "fmlalltb"), (0x64E0C000, "fmlalltt"), (0x64204000, "fdot"), (0x64604000, "fdot"),
    )),
    # Two registers to one.
    *((0xFFFFFC00, value, name) for value, name in (
        (0x45314000, "sqcvtn"), (0x45314800, "uqcvtn"), (0x45315000, "sqcvtun"),
    )),
    *((0xFFF0FC00, value, name) for value, name in (
        (0x45B02800, "sqrshrn"), (0x45B03800, "uqrshrn"), (0x45B00800, "sqrshrun"),
    )),
    # Memory with a register offset, and with a multiple of the vector length.
    *((0xFFE0E000, value, name) for value, name in (
        (0xC400A000, "ld1q"), (0xE4202000, "st1q"), (0xA5008000, "ld1w"), (0xA5808000, "ld1d"),
        (0xE5004000, "st1w"), (0xE5C04000, "st1d"), (0xA4A08000, "ld2q"), (0xA5208000, "ld3q"),
        (0xA5A08000, "ld4q"), (0xE4600000, "st2q"), (0xE4A00000, "st3q"), (0xE4E00000, "st4q"),
    )),
    *((0xFFF0E000, value, name) for value, name in (
        (0xA5102000, "ld1w"), (0xA5902000, "ld1d"), (0xE500E000, "st1w"), (0xE5C0E000, "st1d"),
        (0xA490E000, "ld2q"), (0xA510E000, "ld3q"), (0xA590E000, "ld4q"), (0xE4400000, "st2q"),
        (0xE4800000, "st3q"), (0xE4C00000, "st4q"),
    )),
]
# Two words of each size and shape, and up to two words that are nothing.
KEEP = 2


def shape(text):
    """The text without its numbers, so that each element size counts."""
    return re.sub(r"\d+", "", text)


def write(llvm_mc, forms, family, script, rng, keep=KEEP):
    """Print the table of the classes, with the words that LLVM MC reads."""
    classes = []
    for mask, value, name in forms:
        free = ~mask & 0xFFFFFFFF
        # The first and the last register, and random ones.
        words = [value, value | free, *(value | rng.getrandbits(32) & free for _ in range(160))]
        classes.append((name, words))
    texts = disassemble(llvm_mc, [word for _, words in classes for word in words])
    version = subprocess.run([llvm_mc, "--version"], capture_output=True, text=True, check=True)
    version = re.search(r"LLVM version (\S+)", version.stdout)[1]
    print(f"# LLVM MC {version}, -triple=aarch64 -mattr={MATTR}. Written by scripts/{script}.")
    print("# family	little-endian bytes	word	expected text, or - for a word without an instruction")
    seen = set()
    for name, words in classes:
        kept = {}
        for word in words:
            text = texts.get(word)
            if text is None:
                key = "-"
            elif name not in text.split()[0]:
                raise SystemExit(f"{name}: LLVM reads {word:08x} as {text}")
            else:
                key = shape(text)
            if kept.get(key, 0) == keep or word in seen:
                continue
            kept[key] = kept.get(key, 0) + 1
            seen.add(word)
            print(f"{family}\t{bytes_of(word).hex()}\t{word:08x}\t{text or '-'}")
        if set(kept) <= {"-"}:
            raise SystemExit(f"{name}: no instruction in the class")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--llvm-mc", default="llvm-mc")
    options = parser.parse_args()
    write(options.llvm_mc, FORMS, "a64-sve-forms", "generate_a64_sve_forms.py", random.Random(1621))


if __name__ == "__main__":
    main()
