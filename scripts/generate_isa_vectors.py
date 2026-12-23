#!/usr/bin/env python3
"""Generate known-answer vectors for the instruction set plugins.

    scripts/generate_isa_vectors.py riscv --objdump riscv64-linux-gnu-objdump \
        --output tests/fixtures/riscv-decode.tsv

The script writes generated instruction words to a file, lets GNU objdump
decode them and keeps a few words for each mnemonic. No text comes from a
hiewbie decoder. The words use a fixed seed, so a run with the same objdump
gives the same file.
"""

import argparse
import pathlib
import random
import re
import struct
import subprocess
import tempfile

BASE = 0x10000


def riscv_words(random_bits):
    """32-bit words over all major opcodes, then every CSR number."""
    words = []
    fixed = ((0, 0, 0), (0, 5, 0), (1, 0, 0), (0, 1, 0), (5, 0, 5), (5, 5, 0), (3, 4, 4), (1, 1, 0))
    for opcode in range(0x03, 0x80, 4):
        if opcode & 0x1F == 0x1F:
            continue
        for funct3 in range(8):
            for funct7 in range(128):
                base = opcode | funct3 << 12 | funct7 << 25
                for rd, rs1, rs2 in fixed:
                    words.append(base | rd << 7 | rs1 << 15 | rs2 << 20)
                for _ in range(4):
                    words.append(base | random_bits(5) << 7 | random_bits(10) << 15)
    for csr in range(4096):
        words.append(0x73 | 2 << 12 | 10 << 7 | csr << 20)
    for word in (0x0FF0000F, 0x8330000F, 0x0000100F, 0xC0001073, 0x00100073, 0x10500073,
                 0x30200073, 0x10200073, 0x7B200073, 0x0FF57513, 0xFFF54513, 0x00153513):
        words.append(word)
    return [struct.pack("<I", word) for word in words]


def riscv_halves(_random_bits):
    return [struct.pack("<H", half) for half in range(0x10000) if half & 3 != 3]


# For each set: the profiles with their objdump machine, the generators of
# instructions, and the encodings that are left out because objdump and the
# architecture manual differ. The README of the plugin gives the reasons.
SETS = {
    "riscv": {
        "profiles": {"rv64gc": ["-m", "riscv:rv64"], "rv32gc": ["-m", "riscv:rv32"]},
        "generators": [riscv_words, riscv_halves],
        "unknown": re.compile(r"\.insn\b"),
        "comment": re.compile(r"\s*#.*$"),
        "skip": lambda profile, data, text: riscv_differs(profile, data, text),
    },
}


def riscv_differs(profile, data, text):
    word = int.from_bytes(data, "little")
    if len(data) == 2:
        # c.addi16sp with 0, and RV32 shifts by 32 and more.
        shift = word & 0xE003 == 0x0002 or word & 0xE803 == 0x8001
        return word == 0x6101 or (profile == "rv32gc" and shift and word & 0x1000)
    # Exact conversions with a rounding mode.
    exact = word & 0xFFF0007F in (0x42000053, 0xD2000053, 0xD2100053)
    shift = word & 0x307F == 0x1013 and word & 0x02000000
    return (exact and word & 0x7000) or (profile == "rv32gc" and shift)


def disassemble(arguments, options, instructions):
    """The text of each instruction, with the first one at BASE."""
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "words.bin")
        path.write_bytes(b"".join(instructions))
        command = [arguments.objdump, "-D", "-z", "-b", "binary", *options]
        command += [f"--adjust-vma={BASE:#x}", str(path)]
        output = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    rows = {}
    for line in output.splitlines():
        fields = line.split("\t")
        if len(fields) >= 3 and fields[0].strip().endswith(":"):
            rows[int(fields[0].strip(" :"), 16)] = " ".join(fields[2:]).strip()
    texts, address = [], BASE
    for data in instructions:
        texts.append(rows.get(address, ""))
        address += len(data)
    return texts


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("set", choices=SETS)
    parser.add_argument("--objdump", required=True)
    parser.add_argument("--output", required=True, type=pathlib.Path)
    parser.add_argument("--each", type=int, default=3, help="vectors for each mnemonic")
    arguments = parser.parse_args()
    chosen = SETS[arguments.set]
    version = subprocess.run([arguments.objdump, "--version"], check=True, capture_output=True, text=True)
    generator = random.Random(967)
    lines = [
        f"# {version.stdout.splitlines()[0]}",
        f"# scripts/generate_isa_vectors.py {arguments.set}; the first address of a profile is {BASE:#x}",
        "# profile\tbytes\ttext, or ? for an encoding without an instruction",
    ]
    for profile, options in chosen["profiles"].items():
        selected = []
        for generate in chosen["generators"]:
            candidates = generate(generator.getrandbits)
            groups = {}
            for data, text in zip(candidates, disassemble(arguments, options, candidates)):
                if chosen["skip"](profile, data, text):
                    continue
                name = "?" if chosen["unknown"].match(text) else text.split(" ")[0]
                # Each named register has a vector of its own.
                if name == "csrr" and ",0x" not in text:
                    name = text
                groups.setdefault(name, []).append(data)
            for name, group in groups.items():
                limit = min(len(group), 40 if name == "?" else arguments.each)
                # Evenly spaced, so that the operands differ.
                selected += [group[(2 * at + 1) * len(group) // (2 * limit)] for at in range(limit)]
        for data, text in zip(selected, disassemble(arguments, options, selected)):
            text = "?" if chosen["unknown"].match(text) else chosen["comment"].sub("", text)
            lines.append(f"{profile}\t{data.hex()}\t{' '.join(text.split())}")
    arguments.output.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
