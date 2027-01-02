#!/usr/bin/env python3
"""Generate known-answer vectors for the ARMv4T version of the ARM decoder.

    scripts/generate_armv4t_vectors.py --prefix arm-none-eabi- \\
        --output tests/fixtures/armv4t-decode.tsv

The text comes from GNU objdump with the machine armv4t (Debian and Ubuntu have it
in binutils-arm-none-eabi), and not from a hiewbie decoder. The rows have every
A32 and Thumb instruction of ARMv4T with each of its operand forms.

The rows with ? are instructions of later versions. GNU as makes their bytes for
the version that added them, and the script checks that it refuses the same source
for armv4t.

The script changes the notation, not the instruction, so that a row reads like one
of the ARM decoder of the editor:

- No spaces behind commas, and the numbers of HIEW: a digit below ten, else 010 for
  16. A 32-bit immediate has eight digits. The amount of a shift stays decimal in
  A32 code. SVC, UDF and the coprocessor instructions have no #.
- The conditions hs and lo for cs and cc, and no width such as b.n.
- An operand at a distance from PC has its address: [008000010], adr r0,008000010.
- mov r0,r1,lsl #2 for lsl r0,r1,#2 in A32 code, and mov r0,r0 for nop.
- Three or more registers in a row are a range: {r4-r7,lr}.
- p7 and c2 for 7 and cr2, and no second operation code of a coprocessor that is 0.
- The fields of a status register in the order c, x, s, f.
- push and pop for stmfd sp! and ldmfd sp!, and ldm without ia. stm has none in A32
  code only.
- Thumb rows with the operands of the unified syntax: add sp,sp,#8 and
  muls r0,r1,r0, and rsbs r0,r1,#0 for negs r0,r1.
- [r1] for [r1,#0].
"""

import argparse
import pathlib
import re
import struct
import subprocess
import tempfile

BASE = 0x08000000
ROW = re.compile(r"^\s*([0-9a-f]+):\t([0-9a-f ]+?)\s*\t(.*)$")
REGISTERS = [f"r{number}" for number in range(13)] + ["sp", "lr", "pc"]
SHIFTS = re.compile(r"^(lsl|lsr|asr|ror|rrx)(s?)")
ALWAYS = 14

# Source, and the first version that has it. The version is the one of GNU as.
LATER_ARM = [
    ("blx r3", "armv5t"),
    ("blx . + 8", "armv5t"),
    ("clz r0, r1", "armv5t"),
    ("bkpt #0x123", "armv5t"),
    ("cdp2 p7, #1, c2, c3, c4, #5", "armv5t"),
    ("mcr2 p7, #1, r2, c3, c4, #5", "armv5t"),
    ("ldc2 p7, c1, [r2]", "armv5t"),
    ("qadd r0, r1, r2", "armv5te"),
    ("qdsub r0, r1, r2", "armv5te"),
    ("smlabb r0, r1, r2, r3", "armv5te"),
    ("smlawt r0, r1, r2, r3", "armv5te"),
    ("smlaltb r0, r1, r2, r3", "armv5te"),
    ("smulwb r0, r1, r2", "armv5te"),
    ("ldrd r2, r3, [r1, #8]", "armv5te"),
    ("strd r2, r3, [r1, #8]", "armv5te"),
    ("pld [r1, #4]", "armv5te"),
    ("mcrr p7, #1, r2, r3, c4", "armv5te"),
    ("mrrc p7, #1, r2, r3, c4", "armv5te"),
    ("bxj r1", "armv5tej"),
    ("ldrex r0, [r1]", "armv6"),
    ("strex r0, r1, [r2]", "armv6"),
    ("umaal r0, r1, r2, r3", "armv6"),
    ("rev r0, r1", "armv6"),
    ("sxtb r0, r1", "armv6"),
    ("uadd8 r0, r1, r2", "armv6"),
    ("smlad r0, r1, r2, r3", "armv6"),
    ("cpsid i", "armv6"),
    ("setend be", "armv6"),
    ("ldrexb r0, [r1]", "armv6k"),
    ("mls r0, r1, r2, r3", "armv6t2"),
    ("movw r0, #0x1234", "armv6t2"),
    ("movt r0, #0x1234", "armv6t2"),
    ("ldrht r0, [r1], #2", "armv6t2"),
    ("ubfx r0, r1, #2, #3", "armv6t2"),
    ("dmb sy", "armv7-a"),
]
LATER_THUMB = [
    ("blx r3", "armv5t"),
    ("bkpt #5", "armv5t"),
    ("mov r0, r1", "armv6"),
    ("rev r0, r1", "armv6"),
    ("uxth r0, r1", "armv6"),
    ("cpsie i", "armv6"),
    ("setend be", "armv6"),
    ("cbz r0, . + 8", "armv6t2"),
    ("it eq", "armv6t2"),
]


def arm_words():
    """Every A32 instruction of ARMv4T with each operand form."""
    words = []

    def add(word, condition=ALWAYS):
        words.append(condition << 28 | word)

    # Immediates, a plain register, shifts by a constant and by a register.
    operands = [1 << 25 | value for value in (0x000, 0x009, 0x00A, 0x0FF, 0x301, 0xFFF)]
    operands += [amount << 7 | kind << 5 | 4 for kind in range(4) for amount in (0, 1, 31)]
    operands += [7 << 8 | kind << 5 | 0x10 | 4 for kind in range(4)]
    for operation in range(16):
        compares = 8 <= operation < 12
        moves = operation in (13, 15)
        for flags in (1,) if compares else (0, 1):
            for operand in operands:
                rn, rd = (0 if moves else 5), (0 if compares else 3)
                add(operation << 21 | flags << 20 | rn << 16 | rd << 12 | operand)
    for operand in (0x000, 0x018, 0xC05):
        add(0x028F1000 | operand)  # adr
        add(0x024F2000 | operand)
    add(0x01A0F00E)  # mov pc,lr
    add(0x01B0F00E)
    add(0x025EF004)  # subs pc,lr,#4
    for condition in range(15):
        for word in (0x03A01002, 0x0A00002E, 0x0BFFFFFE, 0x012FFF11, 0x05D12003, 0x01D120B4, 0x01012093):
            add(word, condition)
        add(0x08BD8010, condition)
        add(0x0F000005, condition)
    for word in (0x00010392, 0x00214392, 0x00810392, 0x00A10392, 0x00C10392, 0x00E10392):
        add(word)  # mul, mla, umull, umlal, smull, smlal
        add(word | 1 << 20)
    add(0x01012093)  # swp
    add(0x01412093)
    # P, U and W, with the user access of the post-indexed forms.
    offsets = [0x000, 0x004, 0xFFF, 1 << 25 | 4]
    offsets += [1 << 25 | amount << 7 | kind << 5 | 4 for kind in range(4) for amount in (0, 2)]
    for byte in (0, 1):
        for load in (0, 1):
            for indexing in range(8):
                index, up, write = indexing >> 2, indexing >> 1 & 1, indexing & 1
                bits = 1 << 26 | index << 24 | up << 23 | byte << 22 | write << 21 | load << 20
                for offset in offsets:
                    add(bits | 6 << 16 | 2 << 12 | offset)
    for word in (0x059F1010, 0x051F1010, 0x05DF1001, 0x058F1010, 0x059FF000, 0x051FF004, 0x0591F000):
        add(word)
    for word in (0x052DE004, 0x049DF004):  # push and pop of one register
        add(word)
    for load, kind in ((0, 1), (1, 1), (1, 2), (1, 3)):
        for index, write in ((0, 0), (1, 0), (1, 1)):
            for up in (0, 1):
                bits = index << 24 | up << 23 | write << 21 | load << 20 | 6 << 16 | 2 << 12 | kind << 5 | 0x90
                add(bits | 1 << 22 | 0xA << 8 | 0xC)
                add(bits | 1 << 22)
                add(bits | 4)
    add(0x01DF10B4)
    for load in (0, 1):
        for mode in range(4):
            for user in (0, 1):
                for write in (0, 1):
                    # Only an exception return, which loads pc, writes back with ^.
                    if user and write and not load:
                        continue
                    registers = 0x800E if user and write else 0x000E
                    add(1 << 27 | mode << 23 | user << 22 | write << 21 | load << 20 | 7 << 16 | registers)
    for registers in (0x0001, 0x8000, 0x5FFF, 0xAAAA, 0x4010, 0x03DB):
        add(0x092D0000 | registers)
        add(0x08BD0000 | registers)
    add(0x08FD8010)  # ldm sp!,{r4,pc}^
    for distance in (0x000000, 0x7FFFFF, 0x800000, 0xFFFFFE):
        add(0x0A000000 | distance)
        add(0x0B000000 | distance)
    add(0x012FFF1E)  # bx lr
    add(0x012FFF1F)  # bx pc
    add(0x010F0000)
    add(0x014F3000)
    for fields in range(1, 16):
        add(0x0120F001 | fields << 16)
        add(0x0360F0D3 | fields << 16)
    for number in (0, 9, 10, 0x050000, 0xFFFFFF):
        add(0x0F000000 | number)
    add(0x0E132745)  # cdp p7
    for first in (0, 7):
        for second in (0, 5):
            add(0x0E013F10 | first << 21 | second << 5)
            add(0x0E113F10 | first << 21 | second << 5)
    for load in (0, 1):
        for long in (0, 1):
            for indexing in (0b010, 0b001, 0b011, 0b100, 0b101, 0b110, 0b111):
                index, up, write = indexing >> 2, indexing >> 1 & 1, indexing & 1
                bits = 0x0C000000 | index << 24 | up << 23 | long << 22 | write << 21 | load << 20
                add(bits | 6 << 16 | 2 << 12 | 7 << 8 | 4)
    add(0x07F000F0)  # udf
    add(0x07F123F4)
    return [struct.pack("<I", word) for word in words]


def thumb_halves():
    """Every Thumb instruction of ARMv4T with each operand form."""
    halves = [operation << 11 | amount << 6 | 0x11 for operation in range(3) for amount in (0, 1, 31)]
    halves += [0x0000]
    halves += [0x1800 | operation << 9 | value << 6 | 0x11 for operation in range(4) for value in (0, 7)]
    halves += [0x2000 | operation << 11 | 3 << 8 | value for operation in range(4) for value in (0, 9, 10, 255)]
    halves += [0x4000 | operation << 6 | 0x11 for operation in range(16)]
    for operation in range(3):
        halves += [0x4400 | operation << 8 | registers for registers in (0x41, 0x88, 0xC8, 0x68, 0xF0, 0x78)]
    halves += [0x4700 | register << 3 for register in (0, 3, 8, 14, 15)]
    halves += [0x4800, 0x4B01, 0x4FFF]
    halves += [0x5000 | operation << 9 | 0x51 for operation in range(8)]
    for operation in range(6):
        halves += [0x6000 | operation << 11 | offset << 6 | 0x11 for offset in (0, 1, 31)]
    halves += [0x9000 | load << 11 | 2 << 8 | offset for load in (0, 1) for offset in (0, 2, 255)]
    halves += [0xA000 | base << 11 | 2 << 8 | offset for base in (0, 1) for offset in (0, 2, 255)]
    halves += [0xB000 | offset for offset in (0, 4, 127, 128, 132, 255)]
    for push in (0xB400, 0xBC00):
        halves += [push | registers for registers in (0x001, 0x010, 0x0FF, 0x0F5, 0x100, 0x1F0)]
    for load in (0, 1):
        # A base outside the list, and one that is in it.
        halves += [0xC000 | load << 11 | base << 8 | registers for base, registers in ((3, 0x01), (3, 0xF3), (0, 0x0F))]
    halves += [0xD000 | condition << 8 | distance for condition in range(14) for distance in (0x7F, 0xFE)]
    halves += [0xDE00, 0xDEFF, 0xDF00, 0xDF05, 0xDFFF]
    halves += [0xE000, 0xE3FF, 0xE400, 0xE7FE]
    codes = [struct.pack("<H", half) for half in halves]
    calls = ((0xF000, 0xF800), (0xF000, 0xF803), (0xF7FF, 0xFFFE), (0xF3FF, 0xFFFF), (0xF400, 0xF800))
    codes += [struct.pack("<HH", *call) for call in calls]
    # BX PC needs an address that is a multiple of 4.
    size = sum(map(len, codes))
    return codes + [struct.pack("<H", 0x46C0)] * (size // 2 % 2) + [struct.pack("<H", 0x4778)]


def run(command):
    return subprocess.run(command, check=True, capture_output=True, text=True).stdout


def disassemble(objdump, data, address, thumb):
    """The bytes and the text of each row of objdump, by address."""
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "code.bin")
        path.write_bytes(data)
        options = "reg-names-std" + (",force-thumb" if thumb else "")
        command = [objdump, "-D", "-z", "-b", "binary", "-m", "armv4t", "-M", options]
        output = run([*command, f"--adjust-vma={address:#x}", str(path)])
    return {int(row[1], 16): row[3] for row in map(ROW.match, output.splitlines()) if row}


def assemble(assembler, source, version, thumb):
    """The bytes of one instruction, or None when the version does not have it."""
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "one.s")
        path.write_text(f".syntax unified\n{'.thumb' if thumb else '.arm'}\n{source}\n")
        command = [assembler, f"-march={version}", "-al", "-o", str(path.with_suffix(".o")), str(path)]
        result = subprocess.run(command, capture_output=True, text=True)
    if result.returncode != 0:
        return None
    row = re.search(r"^\s*3 [0-9a-f]{4} ([0-9A-F]+)", result.stdout, re.MULTILINE)
    return bytes.fromhex(row[1])


def number(value, digits=1):
    """A number as HIEW writes it."""
    value = int(value, 0) if isinstance(value, str) else value
    return str(value) if value < 10 else f"0{value:0{digits}X}"


def immediate(text, digits=1):
    """`#-16` as `#-010`."""
    sign, text = ("-", text[1:]) if text.startswith("-") else ("", text)
    return f"#{sign}{number(text, digits)}"


def place(address):
    return f"0{address:08X}"


def ranges(text):
    """`{r4,r5,r6,lr}` with ranges."""
    names = text.strip("{}").split(",")
    parts = []
    while names:
        first = REGISTERS.index(names[0])
        count = 1
        while count < len(names) and first + count < 13 and names[count] == REGISTERS[first + count]:
            count += 1
        parts += [f"{names[0]}-{names[count - 1]}"] if count > 2 else names[:count]
        names = names[count:]
    return "{" + ",".join(parts) + "}"


def notation(text, address, thumb, condition):
    """The text of objdump in the notation of the plugin."""
    text, _, comment = (part.strip() for part in text.partition("@"))
    name, _, operands = text.partition("\t")
    operands = operands.replace(", ", ",").strip()
    name = name.removesuffix(".n").removesuffix(".w")
    if condition in (2, 3):
        name = name[:-2] + ("hs", "lo")[condition - 2]
    if name == "nop":
        return notation(comment[1:-1].replace("mov ", "mov\t"), address, thumb, condition)
    name = re.sub(r"^ldmia", "ldm", name) if thumb else re.sub(r"^(ldm|stm)ia", r"\1", name)
    if operands.startswith("sp!,"):
        stack = re.sub(r"^stmfd", "push", re.sub(r"^ldmfd", "pop", name))
        if "^" not in operands and stack != name:
            name, operands = stack, operands[4:]
        name = re.sub(r"^(ldm)fd", r"\1", name)
    coprocessor = re.match(r"cdp|mcr|mrc|ldc|stc", name)
    if coprocessor:
        operands = re.sub(r"^(\d+)", r"p\1", operands)
        operands = re.sub(r"\bcr(\d+)", r"c\1", operands)
        if coprocessor[0] in ("cdp", "mcr", "mrc"):
            return f"{name} " + re.sub(r",\{0\}$|\{(\d+)\}$", r"\1", operands)
    if name.startswith(("svc", "udf")):
        return f"{name} " + number(operands.removeprefix("#"))
    if name.startswith("msr"):
        fields = re.search(r"_(\w+)", operands)
        operands = operands.replace(fields[0], "_" + "".join(field for field in "cxsf" if field in fields[1]))
    # The base of a distance from PC.
    pc = (address + 4) & ~3 if thumb else address + 8
    literal = re.search(r"\[pc(?:,#(-?\d+))?\]$", operands)
    if literal:
        return f"{name} {operands[:literal.start()]}[{place(pc + int(literal[1] or 0))}]"
    relative = re.fullmatch(r"(r\d+),pc,#(\d+)", operands)
    if relative and name in ("add", "sub"):
        distance = int(relative[2])
        return f"adr {relative[1]},{place(pc + (distance if name == 'add' else -distance))}"
    if thumb:
        two = re.fullmatch(r"(\w+),(\w+)", operands)
        if name == "negs":
            name, operands = "rsbs", operands + ",#0"
        elif name == "muls" and two:
            operands += "," + two[1]
        elif name in ("add", "sub") and operands.startswith("sp,#"):
            operands = "sp," + operands
    elif shift := SHIFTS.match(name):
        # The shift is an operand of MOV.
        name = f"mov{shift[2]}{name[shift.end():]}"
        amount = operands.split(",")[2:]
        operands = ",".join(operands.split(",")[:2]) + "," + " ".join([shift[1], *amount])
    list_at = re.search(r"\{r.*?\}|\{(?:sp|lr|pc).*?\}", operands)
    if list_at:
        operands = operands[: list_at.start()] + ranges(list_at[0]) + operands[list_at.end() :]
    operands = operands.replace(",#0]", "]")
    if branch := re.fullmatch(r"0x([0-9a-f]+)", operands):
        return f"{name} {place(int(branch[1], 16))}"
    # Data processing and MSR have a 32-bit immediate at the end.
    digits = 8 if not thumb and "[" not in operands and "{" not in operands else 1
    shifted = r"(?<!lsl )(?<!lsr )(?<!asr )(?<!ror )"
    operands = re.sub(shifted + r"#(-?\d+)", lambda value: immediate(value[1], digits), operands)
    return f"{name} {operands}"


def vectors(objdump, codes, thumb):
    """A row for each of the codes, which follow each other from BASE."""
    seen = set()
    codes = [code for code in codes if code not in seen and not seen.add(code)]
    rows = disassemble(objdump, b"".join(codes), BASE, thumb)
    lines = []
    address = BASE
    for code in codes:
        text = rows.get(address)
        if text is None or "UNDEFINED" in text or "UNPREDICTABLE" in text:
            raise SystemExit(f"{code.hex()} at {address:#x} is no instruction: {text}")
        condition = ALWAYS if thumb else code[3] >> 4
        if thumb and code[1] >> 4 == 0xD:
            condition = code[1] & 15
        lines.append((code.hex(), notation(text, address, thumb, condition)))
        address += len(code)
    return lines


def later(assembler, sources, thumb):
    lines = []
    for source, version in sources:
        if assemble(assembler, source, "armv4t", thumb) is not None:
            raise SystemExit(f"armv4t has {source}")
        code = assemble(assembler, source, version, thumb)
        if code is None:
            raise SystemExit(f"{version} does not have {source}")
        lines.append((code.hex(), "?"))
    return lines


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--prefix", default="arm-none-eabi-", help="of objdump and as")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    arguments = parser.parse_args()
    objdump, assembler = arguments.prefix + "objdump", arguments.prefix + "as"
    version = run([objdump, "--version"]).splitlines()[0]
    lines = [
        f"# {version}, machine armv4t",
        f"# scripts/generate_armv4t_vectors.py; the first address of a decoder is {BASE:#x}",
        "# decoder, - for no profile\tbytes\ttext, or ? for an instruction of a later version",
    ]
    for decoder, thumb, codes, sources in (
        ("arm", False, arm_words(), LATER_ARM),
        ("thumb", True, thumb_halves(), LATER_THUMB),
    ):
        rows = vectors(objdump, codes, thumb) + later(assembler, sources, thumb)
        lines += [f"{decoder}.-\t{code}\t{text}" for code, text in rows]
    arguments.output.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
