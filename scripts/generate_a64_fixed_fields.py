#!/usr/bin/env python3
"""Write tests/fixtures/aarch64-fixed-fields.tsv with LLVM MC as the reference.

The table has words of the A64 classes with fixed bits that a decoder can miss, each
beside a neighbor with one of these bits changed, and the vector and memory
instructions of the extensions that the bundled decoder does not know. LLVM MC must
decode every allocated word and refuse every other one:

    python3 scripts/generate_a64_fixed_fields.py --llvm-mc llvm-mc-19 > FILE
"""

import argparse
import random
import re
import subprocess

MATTR = "+all"


def fields(word, *registers):
    """Put register numbers into the places that begin at the given bits."""
    for shift, value in registers:
        word |= value << shift
    return word


def fixed_bits(rng):
    """Pairs of an allocated word and its unallocated neighbor."""
    register = lambda: rng.choice((0, 1, 7, 30, 31, rng.randrange(32)))

    def three(word):
        return fields(word, (0, register()), (5, register()), (16, register()))

    # Register data processing: bit 21 is zero.
    for name, word in (
        ("adc", 0x1A000000), ("adcs", 0x3A000000), ("sbc", 0x5A000000), ("sbcs", 0x7A000000),
        ("csel", 0x1A803000), ("csinc", 0x1A80C400), ("csinv", 0x5A803000), ("csneg", 0x5A80C400),
        ("udiv", 0x1AC00800), ("sdiv", 0x1AC00C00), ("lsl", 0x1AC02000), ("lsr", 0x1AC02400),
        ("asr", 0x1AC02800), ("ror", 0x1AC02C00),
    ):
        for wide in (0, 1 << 31):
            allocated = three(word | wide)
            yield "data", name, allocated, allocated | 1 << 21
    for name, word in (
        ("crc32b", 0x1AC04000), ("crc32h", 0x1AC04400), ("crc32w", 0x1AC04800), ("crc32x", 0x9AC04C00),
        ("crc32cb", 0x1AC05000), ("crc32ch", 0x1AC05400), ("crc32cw", 0x1AC05800),
        ("crc32cx", 0x9AC05C00), ("subp", 0x9AC00000), ("irg", 0x9AC01000), ("gmi", 0x9AC01400),
        ("pacga", 0x9AC03000), ("subps", 0xBAC00000),
    ):
        allocated = three(word)
        yield "data", name, allocated, allocated | 1 << 21
    for name, word in (
        ("rbit", 0xDAC00000), ("rev16", 0xDAC00400), ("rev32", 0xDAC00800), ("rev", 0xDAC00C00),
        ("clz", 0xDAC01000), ("cls", 0xDAC01400), ("pacia", 0xDAC10000), ("pacdb", 0xDAC10C00),
        ("autia", 0xDAC11000), ("autdb", 0xDAC11C00),
    ):
        allocated = fields(word, (0, rng.randrange(30)), (5, rng.randrange(30)))
        yield "data", name, allocated, allocated | 1 << 21
    for name, word in (("ccmn", 0x3A400000), ("ccmp", 0x7A400000)):
        for immediate in (0, 0x800):
            allocated = fields(
                word | immediate, (0, rng.randrange(16)), (5, register()), (12, rng.randrange(16)),
                (16, register()),
            )
            yield "data", name, allocated, allocated | 1 << 21
    rmif = fields(0xBA000400, (0, 5), (5, 9), (15, 33))
    yield "data", "rmif", rmif, rmif | 1 << 21

    # Vector structures: bit 31 is zero.
    for load in (0, 1 << 22):
        for name, word in (
            ("multiple-4", 0x0C000000), ("multiple-1", 0x0C007000), ("multiple-2", 0x0C008000),
            ("post-index", 0x0C9F7000), ("post-register", 0x0C827000), ("lane-b", 0x0D000C00),
            ("lane-h", 0x0D004800), ("lane-s", 0x0D008000), ("lane-post", 0x0D9F0C00),
        ):
            for quad in (0, 1 << 30):
                allocated = fields(word | load | quad, (0, rng.randrange(32)), (5, register()))
                yield "structure", name, allocated, allocated | 1 << 31
    for name, word in (("ld1r", 0x0D40C000), ("ld2r", 0x0D60C000), ("ld3r", 0x0D40E000), ("ld4r", 0x0D60E000)):
        allocated = fields(word, (0, rng.randrange(32)), (5, register()))
        yield "structure", name, allocated, allocated | 1 << 31

    # Vector copy: bits 23 to 21 are zero.
    for name, word in (
        ("dup-element", 0x0E010400), ("dup-general", 0x0E010C00), ("smov", 0x0E012C00),
        ("umov", 0x0E013C00), ("ins-general", 0x4E011C00), ("ins-element", 0x6E010400),
    ):
        allocated = fields(word, (0, rng.randrange(32)), (5, rng.randrange(31)))
        yield "copy", name, allocated, allocated | 1 << 23
        # With bit 22 the place belongs to FP16 instructions if bit 14 is zero.
        yield "copy", name, allocated, allocated | 1 << 22 | 1 << 14

    # Fixed sizes.
    for quad in (0, 1 << 30):
        for name, word in (("sdot", 0x0E809400), ("udot", 0x2E809400)):
            allocated = three(word | quad)
            for size in (0, 1, 3):
                yield "size", name, allocated, allocated & ~(3 << 22) | size << 22
        for name, word in (("fcmla", 0x2E40C400), ("fcadd", 0x2E40E400)):
            allocated = three(word | quad)
            yield "size", name, allocated, allocated & ~(3 << 22)
        for name, word in (("fmaxnmv", 0x0E30C800), ("fminnmv", 0x0EB0C800), ("fmaxv", 0x0E30F800),
                           ("fminv", 0x0EB0F800)):
            allocated = fields(word | quad, (0, rng.randrange(32)), (5, rng.randrange(32)))
            yield "half", name, allocated, allocated | 1 << 22
    for name, word in (("fmaxnmp", 0x5E30C800), ("faddp", 0x5E30D800), ("fmaxp", 0x5E30F800),
                       ("fminnmp", 0x5EB0C800), ("fminp", 0x5EB0F800)):
        allocated = fields(word, (0, rng.randrange(32)), (5, rng.randrange(32)))
        yield "half", name, allocated, allocated | 1 << 22
    # The integer operations beside them use the same bit for their size.
    for name, word, other in (("saddlv", 0x0E703800, 0x0EF03800), ("smaxv", 0x0E70A800, 0x0EF0A800)):
        yield "half", name, fields(word, (0, 3), (5, 4)), fields(other, (0, 3), (5, 4))

    for size in range(4):
        allocated = fields(0x38BFC000 | size << 30, (0, register()), (5, register()))
        yield "ldapr", "ldapr", allocated, allocated & ~(1 << 18)


def vector_products(rng):
    """Every form with the lowest, the highest and two other register sets."""
    for word in (
        0x0E20EC00, 0x0EA0EC00, 0x2E20CC00, 0x2EA0CC00, 0x0E809C00, 0x2E40FC00, 0x2EC0FC00,
        0x0E00FC00, 0x0E40FC00, 0x0EC0FC00, 0x0E00C400, 0x0E40C400, 0x2EC03C00, 0x2EA0FC00, 0x2EE0FC00,
    ):
        for quad in (0, 1 << 30):
            for registers in ((0, 0, 0), (31, 31, 31), *(tuple(rng.randrange(32) for _ in range(3)) for _ in range(2))):
                yield fields(word | quad, *zip((0, 5, 16), registers))
    # Neighbors in the size field and beside the opcode.
    for word in (0x0E60EC00, 0x0EE0EC00, 0x2E60CC00, 0x2EE0CC00, 0x0E009C00, 0x0E409C00, 0x0E80FC00,
                 0x2E00FC00, 0x2E80FC00, 0x0E80C400, 0x0EC0C400):
        for quad in (0, 1 << 30):
            yield fields(word | quad, (0, 1), (5, 2), (16, 3))
    # TCANCEL has zeros in its lowest bits.
    yield 0xD4600001


def special_memory():
    for word in (0xF83FD000, 0xF83F9000, 0xF820B000, 0xF820A000):
        status = (16, 0) if word & 0x1F0000 else (16, 9)
        for data in (0, 8, 22, 1, 21, 23, 24, 30, 31):
            for base in (3, 31):
                yield fields(word, (0, data), (5, base), status)
    for word in (0xD91F0C00, 0xD91F1C00):
        for data, base in ((0, 1), (31, 31), (17, 4)):
            yield fields(word, (0, data), (5, base))
    for state in (0, 1 << 30):
        for order in range(4):
            for word in (0x19200800, 0x19200C00, 0x38209000, 0x3820B000, 0x3820A000, 0x19209000, 0x1920B000,
                         0x1920A000):
                word |= state | order << 22
                yield fields(word, (0, 4), (5, 9), (16, 12))
                yield fields(word, (0, 6), (5, 31), (16, 2))
                # The zero register, and an odd one, are not free in every form.
                yield fields(word, (0, 31), (5, 1), (16, 2))
                yield fields(word, (0, 2), (5, 1), (16, 31))
                yield fields(word, (0, 5), (5, 1), (16, 2))
                yield fields(word, (0, 2), (5, 1), (16, 5))
    for immediate in (0, 1, 0x1BA, 0xFFFF):
        yield fields(0xD4600000, (5, immediate))


def bytes_of(word):
    return word.to_bytes(4, "little")


def disassemble(llvm_mc, words):
    """The text of each word that LLVM takes without a complaint."""
    words = sorted(set(words))
    source = "".join(" ".join(f"0x{byte:02x}" for byte in bytes_of(word)) + "\n" for word in words)
    run = subprocess.run(
        [llvm_mc, "--disassemble", "-triple=aarch64", f"-mattr={MATTR}", "--show-encoding"],
        input=source, capture_output=True, text=True, check=False,
    )
    texts = {}
    for line in run.stdout.splitlines():
        found = re.match(r"\t(.*?)\s*// encoding: \[(.*)\]", line)
        if found:
            word = int.from_bytes(bytes(int(byte, 16) for byte in found[2].split(",")), "little")
            # LLVM writes two spaces in some operands of SME.
            texts[word] = " ".join(found[1].split())
    return texts


def decode_text(text):
    """The spelling of Decode: no blanks in the braces, and hexadecimal numbers."""
    text = text.replace("{ ", "{").replace(" }", "}")
    return re.sub(r"#(\d+)\b", lambda number: f"#{int(number[1]):#x}", text)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--llvm-mc", default="llvm-mc")
    options = parser.parse_args()
    rng = random.Random(1617)
    pairs = list(fixed_bits(rng))
    products = list(vector_products(rng))
    memory = list(special_memory())
    texts = disassemble(
        options.llvm_mc, [word for *_, first, second in pairs for word in (first, second)] + products + memory
    )
    version = subprocess.run([options.llvm_mc, "--version"], capture_output=True, text=True, check=True)
    version = re.search(r"LLVM version (\S+)", version.stdout)[1]
    print(f"# LLVM MC {version}, -triple=aarch64 -mattr={MATTR}. Written by scripts/generate_a64_fixed_fields.py.")
    print("# family	little-endian bytes	word	expected text, or invalid or - for a word without an instruction")
    seen = set()

    def row(family, word, refusal):
        if word in seen:
            return
        seen.add(word)
        text = decode_text(texts[word]) if word in texts else refusal
        print(f"{family}\t{bytes_of(word).hex()}\t{word:08x}\t{text}")

    for kind, name, allocated, neighbor in pairs:
        if allocated not in texts:
            raise SystemExit(f"{name}: LLVM refuses {allocated:08x}")
        if neighbor in texts and name not in ("saddlv", "smaxv"):
            raise SystemExit(f"{name}: LLVM takes {neighbor:08x} as {texts[neighbor]}")
        row(f"a64-fixed-{kind}", allocated, "-")
        row(f"a64-fixed-{kind}", neighbor, "-" if name in ("saddlv", "smaxv") else "invalid")
    for word in products:
        row("a64-vector-product", word, "-")
    for word in memory:
        row("a64-special-memory", word, "invalid")


if __name__ == "__main__":
    main()
