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


def mips_text(profile, _data, text):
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


def ppc_words(random_bits):
    """Words over all major opcodes. Those with an extended opcode get every
    value of the low 11 bits."""
    words = []
    for opcode in range(64):
        if opcode in (4, 19, 30, 31, *range(56, 64)):
            for low in range(2048):
                for _ in range(12):
                    t, a, b = fields(random_bits, 5, 5, 5)
                    words.append(opcode << 26 | t << 21 | a << 16 | b << 11 | low)
        else:
            for high in range(1024):
                words.append(opcode << 26 | high << 16 | random_bits(16))
                words.append(opcode << 26 | high << 16)
    # Special registers in mfspr, mtspr and mftb.
    for register in range(1024):
        for low in (0x2A6, 0x3A6, 0x2E6):
            words.append(0x7C600000 | register << 16 & 0x1F0000 | register >> 5 << 11 | low)
    # Instructions that another register field selects.
    selected = [0x10000000 | low for low in (0x181, 0x381, 0x581, 0x602, 0x642, 0x682, 0x702, 0x742, 0x781)]
    selected += [0xF0000000 | low for low in (0x2D0, 0x56C, 0x76C, 0x5F4, 0x7F4)]
    selected += [0xFC000000 | low for low in (0x48E, 0x648, 0x688, 0x65C, 0x69C)]
    selected += [0x7C000000 | low for low in (0x2C, 0xAC, 0x1EC, 0x22C, 0x4AC, 0x120, 0x26, 0x6A4, 0x162, 0x07C, 0x03C)]
    for word in selected:
        for t in range(32):
            for a in range(32):
                words += [word | t << 21 | a << 16, word | t << 21 | a << 16 | random_bits(5) << 11]
    for options in range(1024):
        for low in (0x40000010, 0x4000FFF1, 0x4C000020, 0x4C000021, 0x4C000420, 0x4C001421, 0x4C000460):
            words.append(low | options << 16)
    for _ in range(4000):
        shift, begin, end = random_bits(5), random_bits(5), random_bits(5)
        begin, end = ((0, 31 - shift), (32 - shift & 31, 31), (0, 31), (begin, 31), (begin, end))[random_bits(8) % 5]
        words.append(0x54A60000 | random_bits(1) << 27 | shift << 11 | begin << 6 | end << 1 | random_bits(1))
        high = random_bits(1) << 5
        words.append(0x78A60000 | shift << 11 | begin << 6 | high | random_bits(3) << 2 | random_bits(2))
    return words


def ppc_single(random_bits):
    return [struct.pack("<I", word) for word in ppc_words(random_bits)]


def ppc_prefixed(random_bits):
    """Instructions of 8 bytes, whose first word has major opcode 1."""
    pairs = []
    for kind in range(4):
        for form in (0, 1, 4, 5, 9):
            for opcode in range(64):
                for low in range(64):
                    prefix = 1 << 26 | kind << 24 | form << 23 >> 3 | random_bits(1) << 20
                    immediate = fields(random_bits, 18)[0]
                    t, a, b = fields(random_bits, 5, 5, 11)
                    suffix = opcode << 26 | t << 21 | (0 if prefix & 1 << 20 else a) << 16
                    pairs.append((prefix | immediate, suffix | random_bits(10) << 6 | low))
    for low in range(2048):
        for _ in range(8):
            t, a, b = fields(random_bits, 5, 5, 5)
            pairs.append((0x07900000 | random_bits(16), 59 << 26 | t << 21 | a << 16 | b << 11 | low))
    pairs += [(0x07000000, 0)] * 8
    return [struct.pack("<II", *pair) for pair in pairs]


# The instructions that the 601 kept from the POWER architecture.
POWER = set(
    """
    abs abso clcs dclst div divo divs divso doz dozo dozi lscbx maskg maskir mfsri mul mulo nabs
    nabso rac rlmi rrib sle sleq sliq slliq sllq slq sraiq sraq sre srea sreq sriq srliq srlq srq
    """.split()
)
POWER_CODES = {
    0x1D, 0x21D, 0x6B, 0x26B, 0x98, 0x99, 0xB8, 0xD8, 0xD9, 0xF8, 0x108, 0x308, 0x115, 0x14B, 0x34B,
    0x168, 0x368, 0x16B, 0x36B, 0x1E8, 0x3E8, 0x213, 0x219, 0x21D, 0x273, 0x276, 0x298, 0x299, 0x2B8,
    0x2D8, 0x2D9, 0x2F8, 0x332, 0x398, 0x399, 0x3B8,
}


def ppc_cpu(profile):
    return profile.split("@")[0].split(".")[1]


def ppc_differs(profile, data, text):
    name = text.split(" ")[0]
    if profile.endswith("@601"):
        return name.rstrip(".") not in POWER
    word = int.from_bytes(data[:4], "little")
    opcode, extended, options = word >> 26, word >> 1 & 0x3FF, word >> 21 & 31
    register = word >> 16 & 31 | word >> 6 & 0x3E0
    cpu = ppc_cpu(profile)
    unknown = name.startswith(".")
    if cpu == "power10" and opcode == 1 and len(data) == 4:
        # Half of a prefixed instruction.
        return True
    if opcode == 16 or (opcode == 19 and extended in (16, 528, 560)):
        # Later processors have a prediction of two bits. Without its first bit
        # the second one is reserved.
        predicts = options & (2 if options & 4 else 8 if options & 16 else 0) and options != 20
        if cpu in ("ppc32", "g4"):
            return predicts or name.startswith("bc")
        return options & 1 and options & 20 != 20 and not predicts
    if len(data) == 8:
        suffix = int.from_bytes(data[4:], "little")
        # An unknown prefix has a row of 4 bytes. objdump writes the even
        # register of a pair for an odd one.
        return unknown or (name in ("plq", "pstq") and suffix >> 21 & 1)
    if cpu == "ppc32":
        # Registers of the 750 that objdump numbers, and POWER instructions.
        numbered = extended in (339, 467) and opcode == 31 and (register >= 900 or register == 0)
        power = opcode in (9, 22) or (opcode == 31 and (extended in POWER_CODES or word >> 1 & 0x1FF in (0x6B, 0x14B, 0x16B)))
        return numbered or (unknown and power)
    # The time base has a second encoding, pairs have even registers, and
    # `wait` has reserved bits.
    return (
        (unknown and opcode == 31 and extended == 371)
        or (name.startswith("dcffixqq") and options & 1)
        or (name == "wait" and word & 0x00100000)
    )


def ppc_text(profile, data, text):
    name, _, operands = text.partition(" ")
    # The accumulator instructions have these names in the manual.
    name = re.sub(r"^(pm)?dm(?=xv|xxm)", lambda found: found.group(1) or "", name)
    name = {"dmsetaccz": "xxsetaccz", "waitasec": "wait"}.get(name, name)
    if name in ("dcbtct", "dcbtstct") and operands.count(",") == 1:
        name = name[:-2]
    if ppc_cpu(profile) in ("ppc32", "g4"):
        operands = re.sub(r"0xf{8}(?=[0-9a-f]{8}$)", "0x", operands)
        # objdump shows the default prediction of a branch without one.
        if name[-1] in "+-" and not data[2] >> 5 & 1:
            name = name[:-1]
    elif name[0] == "b":
        # objdump cuts the address of a branch to 32 bits.
        operands = re.sub(r"0x(?=[89a-f][0-9a-f]{7}$)", "0xffffffff", operands)
    # A prefixed instruction names the address and not the distance.
    relative = re.fullmatch(r"(.*),-?[0-9]+ # ([0-9a-f]+)", operands)
    if relative:
        operands = f"{relative.group(1)},0x{relative.group(2)}"
    return f"{name} {operands}".strip()


def ppc_profiles():
    machines = {
        "ppc32": "603,32", "ppc32@601": "601,32", "g4": "7450,32", "ppc64": "power4,altivec,64",
        "power8": "power8,64", "power9": "power9,64", "power10": "power10,64",
    }
    return {
        f"ppc.{cpu}": ["-EL", "-m", "powerpc:common", "-M", machine]
        for cpu, machine in machines.items()
    }


def loongarch_words(random_bits):
    """Every value of the 17 bits that hold the opcode of most instructions,
    and all instructions with two operands."""
    words = [high << 15 | random_bits(15) for high in range(1 << 17)]
    for high in (0x000, 0x004, 0x019, 0x0E1):
        words += [high << 22 | low << 10 | random_bits(10) for low in range(1 << 12)]
    return [struct.pack("<I", word) for word in words]


def loongarch_aliases(random_bits):
    """Instructions with a mnemonic of their own for one value of a field, and
    those with fixed bits below the opcode."""
    words = [0x03400000, 0x4C000020]
    words += [0x06482000 | low << 10 for low in range(8)]
    # The comparisons of floating-point numbers, the moves of flags and the
    # address checks.
    for condition in range(32):
        words += [base | condition << 15 | random_bits(10) << 5 | random_bits(3) for base in (0x0C100000, 0x0C200000)]
    for _ in range(4):
        words += [0x0114C000 | random_bits(5) << 5 | random_bits(2), 0x0114C800 | random_bits(2) << 5 | random_bits(5)]
        words += [0x0114D000 | random_bits(5) << 5 | random_bits(3), 0x0114D400 | random_bits(3) << 5 | random_bits(5)]
        words += [0x0114D800 | random_bits(5) << 5 | random_bits(3), 0x0114DC00 | random_bits(3) << 5 | random_bits(5)]
        words += [0x00010000 | random_bits(10) << 5, 0x00018000 | random_bits(10) << 5]
    for base in (0x02800000, 0x02C00000, 0x03800000):
        words += [base | random_bits(12) << 10 | random_bits(5) for _ in range(4)]
    for base in (0x60000000, 0x64000000):
        for _ in range(4):
            words.append(base | random_bits(16) << 10 | (random_bits(5) | 1))
            words.append(base | random_bits(16) << 10 | (random_bits(5) | 1) << 5)
    words += [0x4C000000 | random_bits(5) << 5 for _ in range(4)]
    words += [0x00150000 | random_bits(10) for _ in range(4)]
    words += [base | random_bits(14) << 10 | random_bits(5) for base in (0x04000000, 0x04000020) for _ in range(4)]
    return [struct.pack("<I", word) for word in words]


# The integer instructions that LA32 has, from the reference manual. objdump
# does not separate the word sizes.
LA32 = set(
    """
    add.w addi.w alsl.w and andi andn b beq beqz bge bgeu bgez bgtz bitrev.4b
    bitrev.w bl blez blt bltu bltz bne bnez break bstrins.w bstrpick.w
    bytepick.w cacop clo.w clz.w cpucfg csrrd csrwr csrxchg cto.w ctz.w dbar
    dbcl div.w div.wu ertn ext.w.b ext.w.h ibar idle invtlb iocsrrd.b iocsrrd.h
    iocsrrd.w iocsrwr.b iocsrwr.h iocsrwr.w jirl jr ld.b ld.bu ld.h ld.hu ld.w
    lddir ldpte li.w ll.w lu12i.w maskeqz masknez mod.w mod.wu move mul.w
    mulh.w mulh.wu nop nor or ori orn pcaddi pcaddu12i pcalau12i preld
    rdtimeh.w rdtimel.w ret revb.2h rotr.w rotri.w sc.w sll.w slli.w slt slti
    sltu sltui sra.w srai.w srl.w srli.w st.b st.h st.w sub.w syscall tlbclr
    tlbfill tlbflush tlbrd tlbsrch tlbwr xor xori
    """.split()
)
# Vectors, binary translation and virtualization, which other volumes describe.
LOONGARCH_EXTENSIONS = re.compile(
    r"x?v|x86|arm|set(x86|arm)|jiscr|gcsr|hvcl|gtlb|(adc|sbc|rcri?)\.|rotri?\.[bh]\b"
    r"|addu12i|(ld|st)[lr]\.|fcvt\.(d\.ld|u?[ld]d?\.d)|mov(gr2scr|scr2gr)"
)


def loongarch_text(profile, _data, text):
    name = text.split(" ")[0]
    if profile == "la32":
        # Only the floating-point loads and stores with an index or a bound
        # check need LA64.
        if name.startswith("f"):
            narrow = not re.match(r"f(ld|st)(x|gt|le)\.", name)
        else:
            narrow = name in LA32 or name.startswith(("bceqz", "bcnez", "movgr2", "movfr", "movcf", "movfcsr"))
        text = text if narrow else "?"
    # The target of a branch in place of the distance.
    text = re.sub(r"-?\d+ # (0x[0-9a-f]+)$", r"\1", text)
    return text.replace(", ", ",")


def sparc_words(random_bits):
    """Format 3 with every opcode, both forms of the second source and zero in
    the reserved fields, and the instructions that have more fields."""
    words = []

    def add(op, rd, op3, rs1, low):
        words.append(op << 30 | rd << 25 | op3 << 19 | rs1 << 14 | low)

    def source():
        rs2, immediate = fields(random_bits, 5, 13)
        return 0x2000 | immediate if random_bits(1) else rs2

    for op3 in range(64):
        for _ in range(60):
            rd, rs1 = fields(random_bits, 5, 5)
            add(2, rd, op3, rs1, source())
            # The address space of the loads and stores that have one.
            space = random_bits(8) << 5 if op3 & 0x10 else 0
            add(3, rd, op3, rs1, (0 if (low := source()) & 0x2000 else space) | low)
        # The synthetic instructions.
        for rd in (0, 9, 15):
            for low in (0, 9, 0x2000, 0x2001, 0x2008, 0x3FF8):
                for rs1 in (0, rd, 15, 31):
                    add(2, rd, op3, rs1, low)
                    add(3, rd, op3, rs1, low)
    # Shifts, the operations of the floating-point unit and the moves.
    for op3 in (0x25, 0x26, 0x27):
        for low in range(0x4000):
            if low & 0xF80 in (0, 0x800) or low & 0x2FC0 == 0x2000:
                add(2, 10, op3, 9, low & 0x3FFF)
    for opf in range(512):
        for _ in range(16):
            rd, rs1, rs2 = fields(random_bits, 5, 5, 5)
            add(2, rd, 0x34, rs1 if random_bits(1) else 0, opf << 5 | rs2)
            add(2, rd, 0x35, rs1, opf << 5 | rs2)
            add(2, rd & 3, 0x35, rs1, opf << 5 | rs2)
    for op3 in (0x2C, 0x2F, 0x3A):
        for rs1 in range(32):
            for high in range(16):
                rd, rs2, immediate = fields(random_bits, 5, 5, 10)
                low = immediate if high & 4 else rs2
                if op3 == 0x3A:
                    rd, low = rs1 & 15, immediate & 127 if high & 4 else rs2
                add(2, rd, op3, random_bits(5) if op3 == 0x3A else rs1, (high << 10 | low) & 0x3FFF)
    # The state and privileged registers, the barriers and the prefetches.
    for number in range(32):
        for low in (0, 9, 0x2000, 0x2009):
            for other in (0, 9):
                for op3 in range(0x28, 0x34):
                    add(2, other, op3, number, 0)
                    add(2, number, op3, other, low)
        for op3 in (0x2D, 0x3D):
            add(3, number, op3, random_bits(5), 0x2000 | random_bits(12))
    for mask in (0, 1, 2, 4, 8, 0x10, 0x20, 0x40, 0x0F, 0x7F):
        add(2, 0, 0x28, 15, 0x2000 | mask)
    # The address spaces, with the compare and swap instructions.
    for space in range(256):
        for op3 in (0x10, 0x3C, 0x3E):
            add(3, 9, op3, 10, space << 5 | 11)
    words += [0x81C3E008, 0x81C7E008, 0x81E80000, 0x81E00000, 0x8143C000]
    return [struct.pack(">I", word) for word in words]


def sparc_branches(random_bits):
    """Every opcode, condition and prediction of a branch."""
    words = [0x01000000, 0x006FFFFF, 0x006F0001]
    for high in range(1 << 13):
        words.append(high << 17 | random_bits(17))
    words += [1 << 30 | random_bits(30) for _ in range(8)]
    return [struct.pack(">I", word) for word in words]


# The names of the address spaces in V9.
SPARC_SPACES = re.compile(r"#ASI_(N|AIUP|AIUS|P|S|PNF|SNF)(_L)?\b")


def sparc_group(text):
    name = text.split(" ")[0]
    if name in ("rd", "wr", "rdpr", "wrpr", "prefetch", "membar"):
        # A vector for each special register, function and barrier.
        return name + "".join(re.findall(r"%(?![golfi]\d)\w+|#\w+", text))
    space = SPARC_SPACES.search(text)
    return space.group() if space else name


def sparc_differs(profile, data, text):
    word = int.from_bytes(data, "big")
    v8 = profile == "v8"
    op, op2, op3, rd = word >> 30, word >> 22 & 7, word >> 19 & 63, word >> 25 & 31
    immediate, unused = word >> 13 & 1, word >> 5 & 0xFF
    if op == 0:
        # The reserved condition codes and the coprocessor, which V9 has not.
        return not v8 and (op2 == 7 or (op2 == 1 and word >> 20 & 1))
    # The registers of a double or quad operand that do not exist.
    odd = 1 if v8 else 0
    for number in re.findall(r"%f(\d+)", text):
        if op == 3 and op3 & 0x2F in (0x22, 0x26, 0x23, 0x27):
            quad = op3 & 1 == 0
            if int(number) & (3 if quad else odd) or (v8 and int(number) > 31):
                return True
    if op == 2 and op3 in (0x34, 0x35):
        # `fmovr` has a zero in place of the immediate bit, and `fcmp` before
        # the number of the condition codes.
        reserved = (text.startswith("fmovr") and immediate) or (text.startswith("fcmp") and rd > 3)
        return reserved or sparc_float_differs(v8, word, text)
    if op == 3:
        plain = op3 < 0x10 or 0x20 <= op3 < 0x30 or (v8 and 0x30 <= op3 < 0x38)
        # objdump does not know a quad store with an address space.
        store = op3 == 0x36 and not v8 and not immediate and unused
        # The functions of a processor.
        prefetch = op3 in (0x2D, 0x3D) and rd > 15
        return (plain and not immediate and unused) or store or prefetch
    if op != 2:
        return False
    if op3 == 0x3A:
        codes, number = word >> 11 & 3, word >> 7 & 15
        reserved = number if immediate else word >> 5 & 63
        return rd > 15 or reserved or codes & 1 or (codes and (v8 or immediate))
    if op3 == 0x38:
        # `ret` and `retl` that write a register.
        return rd and text.startswith("ret")
    if op3 in (0x39, 0x3B):
        return rd
    if op3 == 0x2C and not v8:
        return not immediate and word >> 5 & 63
    if op3 == 0x2F and not v8:
        return not immediate and word >> 5 & 31
    if op3 == 0x31 and not v8:
        # Instructions of later processors.
        return rd > 1
    if op3 == 0x2A and not v8:
        return word >> 14 & 31 == 16
    if op3 == 0x32 and not v8 and rd > 14:
        return True
    return 0x30 <= op3 <= 0x33 and not immediate and unused


def sparc_float_differs(v8, word, text):
    """An operand of 2 or 4 words whose register number does not exist."""
    name = text.split(" ")[0]
    numbers = [int(number) for number in re.findall(r"%f(\d+)\b", text)]
    sizes = {"s": 1, "i": 1, "d": 2, "x": 2, "q": 4}
    if match := re.match(r"f([sdqxi])to([sdqxi])$", name):
        words = [sizes[match[1]], sizes[match[2]]]
    elif match := re.match(r"f([sd])mul([dq])$", name):
        words = [sizes[match[1]]] * 2 + [sizes[match[2]]]
    elif match := re.match(r"f(?:mov|neg|abs|sqrt|add|sub|mul|div|cmpe?)r?([sdq])", name):
        words = [sizes[match[1]]] * len(numbers)
    else:
        return False
    return any(
        number % count or (v8 and number > 31) for number, count in zip(numbers, words)
    )


def sparc_text(profile, data, text):
    word = int.from_bytes(data, "big")
    text = text.replace(", ", ",")
    if text.startswith(("unimp", "illtrap")):
        # The manuals give the constant no sign.
        return f"{text.split(' ')[0]} {word & 0x3FFFFF:#x}"
    if profile == "v8" or not SPARC_SPACES.search(text):
        # The number of an address space that the manual gives no name.
        text = re.sub(r"#ASI_\w+", f"({word >> 5 & 0xFF})", text)
    return text


def s390_length(first):
    return (2, 4, 4, 6)[first >> 6]


def s390_code(data):
    """The operation code: the first byte and, for some of them, a part of
    another byte."""
    first = data[0]
    if first in (0x01, 0xB2, 0xB3, 0xB9, 0xE5):
        return first << 8 | data[1]
    if first in (0xA5, 0xA7, 0xC0, 0xC2, 0xC4, 0xC6, 0xC8, 0xCC):
        return first << 8 | data[1] & 15
    if first in (0xE3, 0xE6, 0xE7, 0xEB, 0xEC, 0xED):
        return first << 8 | data[5]
    return first << 8


def s390_instructions(random_bits):
    """Every operation code. Half of the other digits are zero, because most
    instructions have reserved ones."""
    data = []
    for first in range(256):
        length = s390_length(first)
        for second in range(256):
            code = bytes([first, second, 0, 0, 0, second][:length])
            if s390_code(code) & 0xFF != second and second:
                continue
            for _ in range(300):
                value = int.from_bytes(
                    [first, *(random_bits(8) for _ in range(length - 1))], "big"
                )
                for digit in range(2, 2 * length):
                    if random_bits(1):
                        value &= ~(15 << 4 * (2 * length - 1 - digit))
                word = bytearray(value.to_bytes(length, "big"))
                s390_put(word, second)
                data.append(bytes(word))
    return list(dict.fromkeys(data))


def s390_put(word, second):
    first = word[0]
    if first in (0x01, 0xB2, 0xB3, 0xB9, 0xE5):
        word[1] = second
    elif first in (0xA5, 0xA7, 0xC0, 0xC2, 0xC4, 0xC6, 0xC8, 0xCC):
        word[1] = word[1] & 0xF0 | second & 15
    elif first in (0xE3, 0xE6, 0xE7, 0xEB, 0xEC, 0xED):
        word[5] = second


def s390_masks(random_bits):
    """The vector instructions with the masks that give them other names."""
    data = []
    for first in (0xE6, 0xE7):
        for second in range(256):
            for number in range(6 * 5 * 4 * 4):
                size, other = number // 6 % 5, number % 6
                flags, single = number // 30 % 4, number // 120 * 4
                # Two registers and three masks, or more registers.
                registers = [random_bits(8), random_bits(4) << 4 | other - 1 if other else 0]
                masks = [flags << 4 | single, size << 4 | random_bits(4)]
                data.append(bytes([first, *registers, *masks, second]))
    return data


S390_UNKNOWN = re.compile(r"\.(long|short)\b")


def s390_differs(profile, data, text):
    first = data[0]
    if first == 0xE7 and data[5] in (0x12, 0x13, 0x1A, 0x1B):
        # The index vector 0, which is not the absence of an index.
        return data[1] & 15 == 0 and data[4] & 4 == 0
    if profile != "esa" or S390_UNKNOWN.match(text):
        return False
    # Targets beyond 31 bits, and the fields of later processors.
    target = re.search(r"0x([0-9a-f]+)$", text)
    return (target and int(target[1], 16) >> 31) or s390_later_fields(data)


def s390_later_fields(data):
    """Distances of 20 bits, and masks that an instruction did not have."""
    first = data[0]
    return (
        (first in (0xE3, 0xEB) and data[4])
        or (first == 0xB9 and 0x90 <= data[1] <= 0x93 and data[2] >> 4)
        or (data[:2] == b"\xb2\x21" and data[2] & 15)
    )


# The processors after ESA/390, with the names of GNU as.
S390_PROCESSORS = {
    "z900": "z900", "z990": "z990", "z9": "z9-ec", "z10": "z10", "z196": "z196",
    "zec12": "zEC12", "z13": "z13", "z14": "z14", "z15": "z15", "z16": "z16", "z17": "arch15",
}


def s390_processors(arguments, newest, groups):
    """What each processor adds. objdump decodes for the newest one only, but
    the assembler knows the processor of each mnemonic. A profile gets the
    instructions that are new in it, and as unknown ones those that are new in
    the next profile."""
    if newest != "z17":
        return {}
    if not arguments.assembler:
        raise SystemExit("s390 needs --assembler")
    texts = {
        name: min(group, key=lambda row: bool(s390_later_fields(row[0])))
        for name, group in groups.items()
        if name != "?"
    }
    source = "".join(re.sub(r"0x[0-9a-f]+$", ".", text) + "\n" for _, text in texts.values())
    known = {}
    for profile, processor in S390_PROCESSORS.items():
        with tempfile.TemporaryDirectory() as directory:
            path = pathlib.Path(directory, "words.s")
            path.write_text(source)
            command = [arguments.assembler, "-m64", "-mzarch", f"-march={processor}"]
            command += ["-o", str(path.with_suffix(".o")), str(path)]
            output = subprocess.run(command, capture_output=True, text=True).stderr
        missing = {int(line) for line in re.findall(r":(\d+): Error: Unrecognized opcode", output)}
        known[profile] = {name for at, name in enumerate(texts, 1) if at not in missing}
    selected = {}
    profiles = list(S390_PROCESSORS)
    for profile, later in zip(profiles, profiles[1:]):
        earlier = known[profiles[profiles.index(profile) - 1]] if profile != "z900" else set()
        codes = {s390_code(texts[name][0]) for name in known[profile]}
        rows = [(texts[name][0], False) for name in texts if name in known[profile] - earlier]
        for name in texts:
            data = texts[name][0]
            # A mask of a later processor gives a vector instruction no name.
            mask = data[0] in (0xE6, 0xE7) and s390_code(data) in codes
            if name in known[later] - known[profile] and not mask:
                rows.append((data, True))
        selected[profile] = rows
    return selected


# The names of the processors in GNU binutils.
SUPERH = {
    "sh4a": "sh4a", "sh4": "sh4", "sh3e": "sh3e", "sh3dsp": "sh3-dsp", "sh3": "sh3",
    "sh2a": "sh2a", "sh2e": "sh2e", "shdsp": "sh-dsp", "sh2": "sh2", "sh1": "sh",
}


def superh_is_long(profile, unit):
    """Whether a 16-bit unit starts an instruction with two of them."""
    if "dsp" in profile:
        return unit >> 10 == 0x3E
    pairs = unit & 0xF00E == 0 or unit & 0xF00F == 0x3001 or unit & 0xF08F == 0x3009
    return profile == "sh2a" and pairs


def superh_units(profile):
    """Every first unit in a random order, and random second units."""
    def generate(random_bits):
        units = sorted(range(0x10000), key=lambda _: random_bits(32))
        rows = [struct.pack("<H", unit) for unit in units if not superh_is_long(profile, unit)]
        for unit in units:
            if superh_is_long(profile, unit):
                rows += [struct.pack("<2H", unit, random_bits(16)) for _ in range(40)]
        return rows
    return generate


def superh_disassemble(arguments, options, instructions, _slot=None):
    """objdump ignores the reserved bits of a DSP instruction. The assembler
    writes other bytes for its text then, or refuses it."""
    texts = disassemble(arguments, options, instructions)
    if not options[-1].endswith("-dsp"):
        return texts
    if not arguments.assembler:
        raise SystemExit("superh needs --assembler")
    rows = [at for at, data in enumerate(instructions) if texts[at] and data[-1 if len(data) == 2 else 1] >> 4 == 15]
    lines = {8 * place: superh_count(" ".join(texts[at].split())) for place, at in enumerate(rows)}
    with tempfile.TemporaryDirectory() as directory:
        source, output = pathlib.Path(directory, "rows.s"), pathlib.Path(directory, "rows.o")
        command = [arguments.assembler, "--little", "--dsp", f"--isa={options[-1]}", "-o", str(output), str(source)]
        numbers = list(lines)
        while True:
            source.write_text("".join(f".org {at}; {lines[at]}\n" for at in numbers))
            errors = re.findall(r"rows\.s:(\d+): Error", subprocess.run(command, capture_output=True, text=True).stderr)
            if not errors:
                break
            refused = {int(line) - 1 for line in errors}
            numbers = [at for line, at in enumerate(numbers) if line not in refused]
        binary = output.with_suffix(".bin")
        copy = arguments.assembler.removesuffix("as") + "objcopy"
        subprocess.run([copy, "-O", "binary", "-j", ".text", str(output), str(binary)], check=True)
        written = binary.read_bytes()
    numbers = set(numbers)
    for place, at in enumerate(rows):
        data = instructions[at]
        if 8 * place not in numbers or written[8 * place:8 * place + len(data)] != data:
            texts[at] = ".word"
    return texts


def superh_count(text):
    """objdump shows the count of a shift to the right without its sign."""
    return re.sub(r"(?<=^psh[al] #)\d+", lambda match: str((int(match[0]) + 64) % 128 - 64), text)


def superh_differs(profile, _data, text):
    """The size of `fmov` depends on a mode, only the SH-4A loads SGR, and
    these DSP instructions came with the SH4AL-DSP."""
    later = re.match(r"(dct |dcf )?pswap\b|dc[tf] (pabs|prnd)\b|(dct |dcf )?psub\s+[ym]", text)
    return "fmov.d" in text or later or (profile == "sh4" and re.match(r"ldc.*,sgr", text))


def superh_group(text):
    """The form of the operands. The number of transfers stands for them."""
    transfers = len(re.findall(r"mov[xy]\.w", text))
    if re.match(r"(dc[tf] )?p(?!ref)", text):
        text = re.sub(r"\s+mov[xy]\.w.*", f" +{transfers}", re.sub(r"\b[xyma][01]g?\b", "r", text))
    text = re.sub(r"\b(fr|dr|fv|r|x|y|m|a)\d+(?=g?\b)", r"\1", text.split("!")[0])
    return re.sub(r"0x[0-9a-f]+|(?<=#)-?\d+|(?<=\()\d+", "n", " ".join(text.split()))


def ebpf_instructions(random_bits):
    """Every operation code with the values of the other fields that select an
    instruction. A field that an instruction does not use is mostly zero."""
    data = []
    offsets = (0, 0, 0, 1, 8, 16, 32, 5, -3, -32768, 32767)
    immediates = (0, 0, 0, 1, 2, 16, 32, 64, 0x40, 0x41, 0x50, 0x51, 0xA0, 0xA1, 0xE0, 0xE1,
                  0xF1, -1, -8, 0x12345678, -0x80000000)
    for opcode in range(256):
        for _ in range(1500):
            to, source = (random_bits(4) % 12 if random_bits(1) else 0 for _ in range(2))
            offset = offsets[random_bits(8) % len(offsets)]
            immediate = immediates[random_bits(8) % len(immediates)]
            code = struct.pack("<BBhi", opcode, source << 4 | to, offset, immediate)
            if opcode == 0x18:
                high = immediates[random_bits(8) % len(immediates)]
                code += struct.pack("<ii", random_bits(4) == 0, high)
            data.append(code)
    return list(dict.fromkeys(data))


def ebpf_fields(data):
    opcode, registers, offset, immediate = struct.unpack("<BBhi", data[:8])
    return opcode, registers & 15, registers >> 4, offset, immediate


def ebpf_file(instructions):
    """llvm-objdump reads no raw file, so this is an ELF file with a section
    of code at BASE."""
    code, names = b"".join(instructions), b"\0.text\0.names\0"
    header = b"\x7fELF\x02\x01\x01".ljust(16, b"\0")
    end = 64 + len(code)
    header += struct.pack("<HHIQQQIHHHHHH", 1, 247, 1, 0, 0, end + 16, 0, 64, 0, 0, 64, 3, 2)
    section = struct.Struct("<IIQQQQIIQQ")
    sections = bytes(64) + section.pack(1, 1, 6, BASE, 64, len(code), 0, 0, 8, 0)
    sections += section.pack(7, 3, 0, 0, end, len(names), 0, 0, 1, 0)
    return header + code + names.ljust(16, b"\0") + sections


def ebpf_disassemble(arguments, options, instructions, _slot=None):
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "words.o")
        path.write_bytes(ebpf_file(instructions))
        command = [arguments.objdump, "-d", "-z", "--no-show-raw-insn", *options, str(path)]
        output = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    rows = {8 * int(at): text for at, text in re.findall(r"^\s*(\d+):\t(.*)$", output, re.M)}
    texts, address = [], BASE
    for data in instructions:
        texts.append(ebpf_address(data, address, rows.get(address, "")))
        address += len(data)
    return texts


def ebpf_address(data, address, text):
    """The address of a target in place of the distance, and the pseudocode of
    RFC 9669 in place of the numbers of a pseudo instruction."""
    opcode, to, source, _, immediate = ebpf_fields(data)
    mask = (1 << 64) - 1
    if opcode == 0x85 and source == 1:
        return f"call {address + 8 + 8 * immediate & mask:#x}"
    if jump := re.fullmatch(r"(.*goto[l]?) ([+-]0x[0-9a-f]+)( <.*>)?", text):
        return f"{jump[1]} {address + 8 + 8 * int(jump[2], 16) & mask:#x}"
    if not text.startswith("ld_pseudo"):
        return text
    high = struct.unpack("<i", data[12:])[0]
    number = f"{address + 8 + 8 * immediate & mask:#x}" if source == 4 else f"{immediate:#x}"
    value = ("", "map_by_fd({})", "map_val(map_by_fd({}))", "var_addr({})", "code_addr({})",
             "map_by_idx({})", "map_val(map_by_idx({}))")
    if source >= len(value) or (high and source not in (2, 6)):
        return "<unknown>"
    distance = f" {'-' if high < 0 else '+'} {abs(high):#x}" if high else ""
    return f"r{to} = {value[source].format(number)}{distance}"


EBPF_ATOMIC = (0, 1, 0x40, 0x41, 0x50, 0x51, 0xA0, 0xA1, 0xE1, 0xF1)


def ebpf_differs(_profile, data, text):
    """Fields that RFC 9669 reserves, and what llvm-objdump leaves out."""
    opcode, to, source, offset, immediate = ebpf_fields(data)
    if text == "<unknown>":
        # The second half is an instruction when its reserved field is not zero.
        return opcode == 0x18 and data[8:12] != bytes(4)
    kind, code, register = opcode & 7, opcode >> 4, opcode & 8
    if re.search(r"\b[rw]11\b", text):
        return True
    if opcode == 0x18:
        return offset or data[8:12] != bytes(4)
    if kind == 0:
        return offset or to or (immediate if opcode >> 5 == 2 else source)
    if kind == 3 and opcode >> 5 == 6 and immediate not in EBPF_ATOMIC:
        return True
    if kind in (1, 2, 3):
        return (source if kind == 2 else 0) or (immediate if kind != 2 and opcode >> 5 != 6 else 0)
    if kind in (4, 7):
        if code in (8, 13):
            return source or offset or (immediate if code == 8 else 0)
        # A signed division or a move with an extension uses the offset.
        plain = offset and not text.startswith(f"{text.split(' ')[0]} s") and "(" not in text
        cast = "addr_space_cast" in text
        return plain or (immediate and not cast if register else source)
    if opcode in (0x05, 0xE5):
        return to or source or immediate
    if opcode == 0x06:
        return to or source or offset
    if opcode == 0x85:
        return to or offset or source > 2
    if opcode == 0x8D:
        return source or offset or immediate
    if opcode == 0x95:
        return to or source or offset or immediate
    return immediate if register else source


def ebpf_since(data):
    """The first version with an instruction. llvm-objdump shows most later
    instructions in every version."""
    opcode, _, _, offset, immediate = ebpf_fields(data)
    kind, code = opcode & 7, opcode >> 4
    signed = kind in (4, 7) and offset and code in (3, 9, 11)
    if signed or opcode in (0x06, 0xD7, 0xE5) or (kind == 1 and opcode >> 5 == 4):
        return 4
    if kind == 6 or (kind == 3 and opcode >> 5 == 6 and immediate):
        return 3
    return 2 if kind == 5 and 10 <= code <= 13 else 1


def ebpf_text(profile, data, text):
    return "?" if ebpf_since(data) > int(profile[1]) else text


def ebpf_group(text):
    return re.sub(r"\b([rw])\d+", r"\1", re.sub(r"[+-] (?=0x)|-?0x[0-9a-f]+", "", text))


def mnemonic(text):
    return text.split(" ")[0]


def alpha_words(random_bits):
    """Every opcode with random fields, every function, and the operands that
    have a short form."""
    words = []

    def add(opcode, ra, rb, function, rc):
        words.append(opcode << 26 | ra << 21 | rb << 16 | function << 5 | rc)

    for opcode in (0x10, 0x11, 0x12, 0x13, 0x1C):
        for function in range(128):
            for _ in range(6):
                ra, rb, rc, literal = fields(random_bits, 5, 5, 5, 8)
                add(opcode, ra, rb, function, rc)
                add(opcode, 31, rb, function, rc)
                for register in (ra, 31):
                    add(opcode, register, literal >> 3, (literal & 7) << 8 | 0x80 | function, rc)
            for ra, rb, rc in ((9, 9, 10), (31, 31, 10), (31, 31, 31), (9, 31, 10)):
                add(opcode, ra, rb, function, rc)
            add(opcode, 31, 0, 0x180 | function, 10)
    for opcode in (0x14, 0x15, 0x16, 0x17):
        for function in range(2048):
            for _ in range(4):
                ra, rb, rc = fields(random_bits, 5, 5, 5)
                for first in (ra, 31):
                    add(opcode, first, rb, function, rc)
                add(opcode, ra, 31, function, rc)
            for ra, rb, rc in ((9, 9, 10), (31, 31, 10), (31, 31, 31), (9, 9, 9)):
                add(opcode, ra, rb, function, rc)
    for function in range(0, 0x10000, 0x80):
        for _ in range(4):
            ra, rb = fields(random_bits, 5, 5)
            words += [0x18 << 26 | first << 21 | rb << 16 | function for first in (ra, 31)]
        words += [0x18 << 26 | 9 << 21 | 31 << 16 | function, 0x18 << 26 | function | 1]
    for kind in range(4):
        for hint in (0, 1, 0x3FFF, random_bits(14)):
            for ra in (26, 31, random_bits(5)):
                for rb in (26, 27, random_bits(5)):
                    words.append(0x1A << 26 | ra << 21 | rb << 16 | kind << 14 | hint)
    words += list(range(0x100))
    for opcode in range(64):
        for _ in range(12):
            words.append(opcode << 26 | random_bits(26))
        words += [opcode << 26 | 31 << 21 | random_bits(16), opcode << 26 | 31 << 16 | random_bits(16)]
    return [struct.pack("<I", word) for word in words]


def alpha_differs(_profile, data, _text):
    """objdump ignores the reserved bits next to a register operand."""
    word = int.from_bytes(data, "little")
    register = word >> 26 in (0x10, 0x11, 0x12, 0x13, 0x1C) and not word >> 12 & 1
    return register and word >> 13 & 7


ALPHA_REGISTERS = """v0 t0 t1 t2 t3 t4 t5 t6 t7 s0 s1 s2 s3 s4 s5 fp a0 a1 a2 a3 a4 a5
t8 t9 t10 t11 ra t12 at gp sp zero""".split()
# GNU as takes these for the 21264, but the manual has them as an extension
# that came with the 21264A.
ALPHA_COUNTS = {"ctlz", "ctpop", "cttz"}


def alpha_processors(arguments, _newest, groups):
    """What each processor adds. objdump knows no processor, but the assembler
    refuses an instruction that a processor lacks, or writes several for it."""
    if not arguments.assembler:
        raise SystemExit("alpha needs --assembler")
    names = re.compile(r"(?<![\w$])(" + "|".join(ALPHA_REGISTERS) + r")\b")
    known, rows = {}, {}
    for processor in ("ev4", "ev56", "pca56", "ev6", "ev67"):
        known[processor] = set()
        for name, group in groups.items():
            data, text = group[0]
            opcode = data[3] >> 2
            if name == "?" or opcode in (0x19, 0x1B, 0x1D, 0x1E, 0x1F):
                continue
            rows[name] = data
            operands = text[len(name):]
            operands = names.sub(lambda match: f"${ALPHA_REGISTERS.index(match[1])}", operands)
            # The source has one line, so another address takes the place of a
            # target, and the bits of the distance do not count.
            distance = 21 if opcode >= 0x30 else 14 if opcode == 0x1A else 0
            if distance:
                operands = re.sub(r"0x[0-9a-f]+$", ".", operands)
            with tempfile.TemporaryDirectory() as directory:
                source = pathlib.Path(directory, "word.s")
                source.write_text(f"{name}{operands}\n")
                command = [arguments.assembler, f"-m{processor}", "-aln"]
                command += ["-o", str(source.with_suffix(".o")), str(source)]
                result = subprocess.run(command, capture_output=True, text=True)
            words = re.findall(r"^ +\d+(?: [0-9a-f]{4}| {5}) ([0-9A-F]{8})\b", result.stdout, re.M)
            if result.returncode or len(words) != 1 or (processor == "ev6" and name in ALPHA_COUNTS):
                continue
            written, expected = (int.from_bytes(row, "little") for row in (bytes.fromhex(words[0]), data))
            if written >> distance == expected >> distance:
                known[processor].add(name)
    selected, profiles = {}, list(known)
    for profile, later in zip(profiles, profiles[1:]):
        earlier = known[profiles[profiles.index(profile) - 1]] if profile != "ev4" else set()
        selected[profile] = [(rows[name], False) for name in rows if name in known[profile] - earlier]
        selected[profile] += [(rows[name], True) for name in rows if name in known[later] - known[profile]]
    return selected


# For each set: the profiles with their objdump options, the generators of
# instructions, and the encodings that are left out because objdump and the
# architecture manual differ. The README of the plugin gives the reasons.
SETS = {
    "alpha": {
        "each": 2,
        "profiles": {"ev67": ["-m", "alpha"]},
        "generators": lambda _profile: [alpha_words],
        "unknown": re.compile(r"\.long\b"),
        "comment": re.compile(r"$^"),
        "skip": alpha_differs,
        "text": lambda _profile, _data, text: text,
        "processors": alpha_processors,
    },
    "ebpf": {
        "each": 3,
        "profiles": {f"v{version}": [f"--mcpu=v{version}"] for version in (4, 3, 2, 1)},
        "generators": lambda _profile: [ebpf_instructions],
        "unknown": re.compile(r"<unknown>"),
        "comment": re.compile(r"$^"),
        "skip": ebpf_differs,
        "text": ebpf_text,
        "group": ebpf_group,
        "disassemble": ebpf_disassemble,
    },
    "loongarch": {
        "each": 3,
        "profiles": {"la64": ["-m", "loongarch64"], "la32": ["-m", "Loongarch32"]},
        "generators": lambda _profile: [loongarch_words, loongarch_aliases],
        "unknown": re.compile(r"\.word\b"),
        "comment": re.compile(r"$^"),
        "skip": lambda _profile, _data, text: LOONGARCH_EXTENSIONS.match(text),
        "text": loongarch_text,
    },
    "mips": {
        "each": 2,
        "profiles": mips_profiles(),
        "generators": mips_generators,
        "unknown": re.compile(r"\.(word|short)\b"),
        "comment": re.compile(r"\s*#.*$"),
        "skip": lambda profile, data, text: mips_differs(profile, data, text),
        "text": mips_text,
    },
    "ppc": {
        "each": 2,
        "profiles": ppc_profiles(),
        "generators": lambda profile: [*[ppc_prefixed] * profile.endswith("10"), ppc_single],
        "unknown": re.compile(r"\.long\b"),
        "comment": re.compile(r"$^"),
        "skip": ppc_differs,
        "text": ppc_text,
    },
    "riscv": {
        "each": 3,
        "profiles": {"rv64gc": ["-m", "riscv:rv64"], "rv32gc": ["-m", "riscv:rv32"]},
        "generators": lambda _profile: [riscv_words, riscv_halves],
        "unknown": re.compile(r"\.insn\b"),
        "comment": re.compile(r"\s*#.*$"),
        "skip": lambda profile, data, text: riscv_differs(profile, data, text),
        "text": lambda _profile, _data, text: text,
        # Each named register has a vector of its own.
        "group": lambda text: text if mnemonic(text) == "csrr" and ",0x" not in text else mnemonic(text),
    },
    "s390": {
        "each": 2,
        "profiles": {
            "z17": ["-m", "s390:64-bit", "-M", "zarch"],
            "esa": ["-m", "s390:31-bit", "-M", "esa"],
        },
        "generators": lambda _profile: [s390_instructions, s390_masks],
        "unknown": S390_UNKNOWN,
        "comment": re.compile(r"$^"),
        "skip": s390_differs,
        "text": lambda _profile, _data, text: text,
        # objdump takes four bytes of an unknown instruction with six.
        "slot": (16, b"\x07\x00"),
        "processors": s390_processors,
    },
    "sparc": {
        "each": 3,
        "profiles": {
            "v8": ["-EB", "-m", "sparc"],
            "v8plus": ["-EB", "-m", "sparc:v8plus"],
            "v9": ["-EB", "-m", "sparc:v9"],
        },
        "generators": lambda _profile: [sparc_words, sparc_branches],
        "unknown": re.compile(r"unknown\b"),
        "comment": re.compile(r"\s*!.*$"),
        "skip": sparc_differs,
        "text": sparc_text,
        "group": sparc_group,
    },
    "superh": {
        "each": 1,
        "profiles": {profile: ["-EL", "-m", name] for profile, name in SUPERH.items()},
        "generators": lambda profile: [superh_units(profile)],
        "unknown": re.compile(r"\.word\b"),
        "comment": re.compile(r"\s*!.*$"),
        "skip": superh_differs,
        "text": lambda _profile, _data, text: superh_count(text),
        "group": superh_group,
        "disassemble": superh_disassemble,
        # Loads relative to the program counter first. In a delay slot, behind
        # a branch, their address would be another one.
        "order": lambda data: data[1] >> 4 not in (9, 13) and data[1] not in (0x8C, 0x8E, 0xC7),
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


def disassemble(arguments, options, instructions, slot=None):
    """The text of each instruction, with the first one at BASE. `slot` puts
    each one at a multiple of a size, with a filler behind it."""
    if slot:
        size, filler = slot
        instructions = [data + filler * ((size - len(data)) // len(filler)) for data in instructions]
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "words.bin")
        path.write_bytes(b"".join(instructions))
        command = [arguments.objdump, "-D", "-z", "-b", "binary", *options]
        command += [f"--adjust-vma={BASE:#x}", str(path)]
        result = subprocess.run(command, check=True, capture_output=True, text=True)
        if "ignoring unknown" in result.stderr:
            raise SystemExit(result.stderr)
        output = result.stdout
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
    parser.add_argument("--assembler", help="GNU as, for alpha, s390 and superh")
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
    slot, dump = chosen.get("slot"), chosen.get("disassemble", disassemble)
    processors = []
    for profile, options in chosen["profiles"].items():
        selected, texts = [], {}
        for generate in chosen["generators"](profile):
            candidates = generate(generator.getrandbits)
            groups = {}
            for data, text in zip(candidates, dump(arguments, options, candidates, slot)):
                # No text: objdump took the bytes as the end of another one.
                if not text or chosen["skip"](profile, data, text):
                    continue
                group = chosen.get("group", mnemonic)
                name = "?" if chosen["unknown"].match(text) else group(text)
                groups.setdefault(name, []).append((data, " ".join(text.split())))
            for name, group in groups.items():
                limit = min(len(group), 40 if name == "?" else each)
                # Evenly spaced, so that the operands differ.
                selected += [group[(2 * at + 1) * len(group) // (2 * limit)][0] for at in range(limit)]
                texts.setdefault(name, []).extend(group)
        if "processors" in chosen:
            processors.append((options, chosen["processors"](arguments, profile, texts)))
        if slot:
            # Unknown instructions last, where they hide no other one.
            rows = zip(selected, dump(arguments, options, selected, slot))
            unknown = {data for data, text in rows if chosen["unknown"].match(text)}
            selected.sort(key=lambda data: data in unknown)
        if "order" in chosen:
            selected.sort(key=chosen["order"])
        for data, text in zip(selected, dump(arguments, options, selected)):
            text = "?" if chosen["unknown"].match(text) else chosen["comment"].sub("", text)
            if slot and data in unknown:
                text = "?"
            text = chosen["text"](profile, data, " ".join(text.split()))
            # A profile can have two sets of options, as `ppc32` and `ppc32@601`.
            lines.append(f"{profile.split('@')[0]}\t{data.hex()}\t{text}")
    for options, added in processors:
        for processor, rows in added.items():
            known = [data for data, unknown in rows if not unknown]
            for data, text in zip(known, dump(arguments, options, known)):
                lines.append(f"{processor}\t{data.hex()}\t{' '.join(text.split())}")
            lines += [f"{processor}\t{data.hex()}\t?" for data, unknown in rows if unknown]
    arguments.output.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
