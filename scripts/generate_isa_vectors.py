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


def fields(random_bits, *counts):
    """Random instruction fields. Zero and all ones are frequent, because
    aliases and reserved encodings depend on them."""
    values = []
    for count in counts:
        kind = random_bits(4)
        values.append(0 if kind < 5 else (1 << count) - 1 if kind == 5 else random_bits(count))
    return values


def mips_words(random_bits):
    """32-bit words over all major opcodes with every value of the low bits."""
    words = []
    for opcode in range(64):
        for low in range(2048):
            s, t, d = fields(random_bits, 5, 5, 5)
            words.append(opcode << 26 | s << 21 | t << 16 | d << 11 | low)
        for high in range(1024):
            words.append(opcode << 26 | high << 16 | random_bits(16))
            words.append(opcode << 26 | high << 16)
    # The functions of SPECIAL, SPECIAL2, SPECIAL3 and COP1 have more fields.
    for opcode, count in ((0x00, 12), (0x1C, 4), (0x1F, 24), (0x11, 40), (0x13, 8)):
        for low in range(2048):
            for _ in range(count):
                s, t, d = fields(random_bits, 5, 5, 5)
                words.append(opcode << 26 | s << 21 | t << 16 | d << 11 | low)
    for register in range(32):
        for select in range(8):
            words.append(0x40020000 | register << 11 | select)
        words += [0x44420000 | register << 11, 0x7C02003B | register << 11, register << 6 | 0x0F]
    for low in range(64):
        words += [0x42000000 | low, 0x41606000 | low, 0x41600000 | low, low, low << 6 | 0x0D]
    return words


def classic(random_bits):
    return [struct.pack("<I", word) for word in mips_words(random_bits)]


def mips16_halves(_random_bits):
    """Every 16-bit instruction; 03h and 1Eh start longer ones."""
    return [struct.pack("<H", half) for half in range(0x10000) if half >> 11 not in (0x03, 0x1E)]


def mips16_extended(random_bits):
    """Instructions with an EXTEND prefix whose reserved bits are zero, so
    that the encodings of the MIPS16e2 extension are not among them."""
    data = []
    for major in (*range(0x00, 0x03), *range(0x04, 0x1C), 0x1C, 0x1D, 0x1F):
        for _ in range(400):
            x, y, low, prefix = fields(random_bits, 3, 3, 5, 11)
            if major in (0x00, 0x01, 0x04, 0x05, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x12, 0x16, 0x1A):
                y = 0
            if major == 0x02:
                x = y = 0
            if major == 0x06:
                low &= 3
                prefix &= 0x7E0 if low == 1 else 0x7C0
            if major == 0x0C:
                x = random_bits(2) if x != 4 else x
                y = y if x == 4 else 0
                prefix = prefix & ~0xF | random_bits(3) if x == 4 else prefix
            if major == 0x1D:
                x, low, prefix = 0, (0x08, 0x13)[random_bits(1)], prefix & 0x7E0
            if major == 0x1F and x in (2, 3):
                y = 0
            half = major << 11 | x << 8 | y << 5 | low
            data.append(struct.pack("<HH", 0x1E << 11 | prefix, half))
    for _ in range(200):
        data.append(struct.pack("<HH", 0x03 << 11 | random_bits(11), random_bits(16)))
    return data


def micromips_short(half):
    return half >> 10 & 7 in (1, 2, 3)


def micromips_halves(_random_bits):
    return [struct.pack("<H", half) for half in range(0x10000) if micromips_short(half)]


def micromips_words(random_bits):
    """32-bit instructions. The first halfword is the upper one."""
    words = []
    for opcode in range(64):
        if micromips_short(opcode << 10):
            continue
        for low in range(2048):
            for _ in range(16 if opcode in (0x00, 0x15, 0x16) else 1):
                s, t, d = fields(random_bits, 5, 5, 5)
                words.append(opcode << 26 | s << 21 | t << 16 | d << 11 | low)
        for high in range(1024):
            words.append(opcode << 26 | high << 16 | random_bits(16))
            words.append(opcode << 26 | high << 16)
    # The extended pools use bits 6 to 15.
    for opcode, low in ((0x00, 0x3C), (0x00, 0x7C), (0x15, 0x3B), (0x15, 0x7B), (0x16, 0x3C), (0x16, 0x7C)):
        for function in range(1024):
            for _ in range(3):
                s, t = fields(random_bits, 5, 5)
                words.append(opcode << 26 | s << 21 | t << 16 | function << 6 & 0xFFC0 | low & 0x3F)
            words.append(opcode << 26 | function << 6 & 0xFFC0 | low & 0x3F)
    return [struct.pack("<HH", word >> 16, word & 0xFFFF) for word in words]


# The mnemonics of the base architectures. objdump also knows the application
# extensions and the instructions of some vendors.
MIPS = set(
    """
    add addi addiu addu and andi aui li lui move neg negu nor not or ori slt slti sltiu sltu sub
    subu xor xori sll sllv sra srav srl srlv ror rorv nop ssnop ehb pause
    dadd daddi daddiu daddu dneg dnegu dsub dsubu dsll dsll32 dsllv dsra dsra32 dsrav dsrl dsrl32
    dsrlv dror dror32 drorv daui dahi dati
    clo clz dclo dclz seb seh wsbh dsbh dshd ext ins dext dins bitswap dbitswap align dalign lsa dlsa
    mult multu div divu dmult dmultu ddiv ddivu mfhi mflo mthi mtlo madd maddu msub msubu mul muh
    mulu muhu mod modu dmul dmuh dmulu dmuhu dmod dmodu
    movz movn movf movt seleqz selnez
    b beq bne beqz bnez bgez bgtz blez bltz bal bgezal bltzal beql bnel beqzl bnezl bgezl bgtzl blezl
    bltzl bgezall bltzall nal j jal jalx jr jr.hb jalr jalr.hb jrc jalrc jic jialc bals jals jalrs
    jalrs.hb jrs jrs.hb jraddiusp bgezals bltzals
    bc balc beqc bnec bgec bgeuc bltc bltuc bovc bnvc beqzc bnezc bgezc bgtzc blezc bltzc beqzalc
    bnezalc bgezalc bgtzalc blezalc bltzalc
    lapc lwpc lwupc ldpc auipc aluipc la dla
    lb lbu lh lhu lw lwu ld lwl lwr ldl ldr sb sh sw sd swl swr sdl sdr ll sc lld scd llwp scwp lldp
    scdp lwp swp ldp sdp lwm swm ldm sdm movep cache pref synci
    lwc1 swc1 ldc1 sdc1 lwxc1 swxc1 ldxc1 sdxc1 luxc1 suxc1 prefx
    lwc2 swc2 ldc2 sdc2 lwc3 swc3 ldc3 sdc3
    syscall break sdbbp sigrie sync sync_wmb sync_mb sync_acquire sync_release sync_rmb
    teq teqi tge tgei tgeiu tgeu tlt tlti tltiu tltu tne tnei
    mfc0 mtc0 dmfc0 dmtc0 bc0f bc0t bc0fl bc0tl rdpgpr wrpgpr di ei evp dvp tlbr tlbwi tlbwr tlbp
    tlbinv tlbinvf rfe eret eretnc deret wait rdhwr
    mfc1 mtc1 dmfc1 dmtc1 cfc1 ctc1 mfhc1 mthc1 bc1f bc1t bc1fl bc1tl bc1eqz bc1nez
    mfc2 mtc2 dmfc2 dmtc2 cfc2 ctc2 mfhc2 mthc2 bc2f bc2t bc2fl bc2tl bc2eqz bc2nez c2 cop2
    mfc3 mtc3 cfc3 ctc3 bc3f bc3t bc3fl bc3tl c3
    cmp cmpi bteqz btnez save restore asmacro zeb zeh zew sew
    """.split()
)
MIPS_FLOAT = re.compile(
    r"(add|sub|mul|div|sqrt|abs|mov|neg|recip|rsqrt|mov[ftzn]|sel|sel(eq|ne)z|maddf|msubf|rint|class"
    r"|(max|min)a?|n?m(add|sub)|(round|trunc|ceil|floor)\.[lw])\.(s|d|ps)"
    r"|(alnv|p[lu][lu])\.ps|c\.\w+\.(s|d|ps)|cmp\.\w+\.[sd]"
    r"|cvt\.(s\.(d|w|l|pu|pl)|d\.(s|w|l)|[wl]\.[sd]|ps\.s)"
)


def mips_differs(profile, data, text):
    decoder, cpu = profile.split(".")
    name = text.split(" ")[0]
    if name.startswith("."):
        # Objdump has no name for the 64-bit instructions of a 32-bit CPU.
        return False
    if name not in MIPS and not MIPS_FLOAT.fullmatch(name):
        return True
    # The accumulators of the DSP extension.
    if "$ac" in text:
        return True
    if name in ("ins", "dins") and re.search(r"0xf{6}", text):
        return True
    if decoder == "mips":
        release_6 = cpu.endswith("r6")
        word = int.from_bytes(data, "little")
        return (
            # Two destinations that must agree.
            (name in ("clo", "clz", "dclo", "dclz") and not release_6 and word >> 16 & 31 != word >> 11 & 31)
            # MSA and SmartMIPS.
            or (name in ("lsa", "dlsa") and not release_6)
            or (name in ("ror", "rorv") and cpu == "mips32")
            # Release 6 removed paired singles, and only MIPS64 has DAUI.
            or (release_6 and name in ("cvt.s.pu", "cvt.s.pl"))
            or (cpu == "mips32r6" and name == "daui")
        )
    if decoder == "micromips":
        # objdump has no names of control registers for this machine and writes
        # reserved register lists. MSA has lsa and dlsa.
        control = name in ("mfc0", "mtc0", "dmfc0", "dmtc0", "cfc1", "ctc1", "rdhwr")
        reserved = "UNKNOWN" in text or " ," in text
        pool = len(data) == 4 and int.from_bytes(data[:2], "little") >> 10 == 0x16
        wide = cpu == "32" and (pool or name in MIPS64_ONLY)
        return control or reserved or wide or name in ("lsa", "dlsa")
    return cpu == "32" and name in MIPS64_ONLY


MIPS64_ONLY = {name for name in MIPS if re.match(r"d(add|sub|neg|sll|srl|sra|ror|mult|div|cl|sbh|shd|ext|ins|mf|mt|la$)", name)}
MIPS64_ONLY |= {"ld", "sd", "lwu", "ldl", "ldr", "sdl", "sdr", "lld", "scd", "ldp", "sdp", "ldm", "sdm", "zew", "sew"}


def mips_text(profile, text):
    """Bit 0 of a code address is the instruction mode, which hiewbie keeps
    apart. objdump also extends the sign of a 32-bit address."""
    name = text.split(" ")[0]
    code = name.startswith(("b", "j")) and name != "break"
    if not code and name not in ("la", "dla", "lw", "ld", "lapc", "lwpc", "lwupc", "ldpc"):
        return text
    mask = (1 << (64 if mips_profiles()[profile][-1].endswith("64") else 32)) - 1 - code
    return re.sub(r"0x[0-9a-f]+$", lambda number: f"{int(number.group(), 16) & mask:#x}", text)


def mips_profiles():
    machines = {
        "mips1": "3000", "mips2": "6000", "mips3": "4000", "mips4": "8000", "mips5": "mips5",
        "mips32": "isa32", "mips32r2": "isa32r2", "mips32r5": "isa32r5", "mips32r6": "isa32r6",
        "mips64": "isa64", "mips64r2": "isa64r2", "mips64r5": "isa64r5", "mips64r6": "isa64r6",
        "mips3o32": "4000", "mips4o32": "8000",
    }
    wide = {"mips3", "mips4", "mips5", "mips64", "mips64r2", "mips64r5", "mips64r6"}
    profiles = {f"mips.{cpu}": (machine, cpu in wide) for cpu, machine in machines.items()}
    for decoder, machine in (("mips16", "16"), ("micromips", "micromips")):
        profiles[f"{decoder}.32"] = (machine, False)
        profiles[f"{decoder}.64"] = (machine, True)
    return {
        profile: ["-EL", "-m", f"mips:{machine}", "-M", f"gpr-names={64 if wide else 32}"]
        for profile, (machine, wide) in profiles.items()
    }


def mips_generators(profile):
    return {
        "mips": [classic],
        "mips16": [mips16_halves, mips16_extended],
        "micromips": [micromips_halves, micromips_words],
    }[profile.split(".")[0]]


# For each set: the profiles with their objdump options, the generators of
# instructions, and the encodings that are left out because objdump and the
# architecture manual differ. The README of the plugin gives the reasons.
SETS = {
    "mips": {
        "each": 2,
        "profiles": mips_profiles(),
        "generators": mips_generators,
        "unknown": re.compile(r"\.(word|short)\b"),
        "comment": re.compile(r"\s*#.*$"),
        "skip": lambda profile, data, text: mips_differs(profile, data, text),
        "text": mips_text,
    },
    "riscv": {
        "each": 3,
        "profiles": {"rv64gc": ["-m", "riscv:rv64"], "rv32gc": ["-m", "riscv:rv32"]},
        "generators": lambda _profile: [riscv_words, riscv_halves],
        "unknown": re.compile(r"\.insn\b"),
        "comment": re.compile(r"\s*#.*$"),
        "skip": lambda profile, data, text: riscv_differs(profile, data, text),
        "text": lambda _profile, text: text,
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
    parser.add_argument("--each", type=int, help="vectors for each mnemonic")
    arguments = parser.parse_args()
    chosen = SETS[arguments.set]
    each = arguments.each or chosen["each"]
    version = subprocess.run([arguments.objdump, "--version"], check=True, capture_output=True, text=True)
    generator = random.Random(967)
    lines = [
        f"# {version.stdout.splitlines()[0]}",
        f"# scripts/generate_isa_vectors.py {arguments.set}; the first address of a profile is {BASE:#x}",
        "# profile\tbytes\ttext, or ? for an encoding without an instruction",
    ]
    for profile, options in chosen["profiles"].items():
        selected = []
        for generate in chosen["generators"](profile):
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
                limit = min(len(group), 40 if name == "?" else each)
                # Evenly spaced, so that the operands differ.
                selected += [group[(2 * at + 1) * len(group) // (2 * limit)] for at in range(limit)]
        for data, text in zip(selected, disassemble(arguments, options, selected)):
            text = "?" if chosen["unknown"].match(text) else chosen["comment"].sub("", text)
            text = chosen["text"](profile, " ".join(text.split()))
            lines.append(f"{profile}\t{data.hex()}\t{text}")
    arguments.output.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
