#!/usr/bin/env python3
"""Generate known-answer vectors for the avr plugin.

    scripts/generate_avr_vectors.py --output tests/fixtures

Nothing here comes from the hiewbie decoder or assembler. The script runs GNU
binutils for AVR (avr-objdump, avr-as, avr-ld, avr-objcopy) as black boxes and
writes their answers in the text format of the plugin with its own code:

- avr-mnemonics.tsv: the name of every first word, from avr-objdump.
- avr-decode.tsv: rows for every mnemonic, both ends of the flash and each
  status. The bytes come from avr-as, the text from avr-objdump.
- avr-assemble.tsv: a source in the syntax of the plugin and the bytes that
  avr-as gives for the same instruction in its own syntax, which the case
  states. The comment lines that start with `#refused` have a source that the
  plugin refuses, with the reason.

llvm-mc checks the names, the text and the bytes a second time, and the script
stops on a difference that it does not know. It knows one: llvm-mc 18 reads the
reserved words 1001 000d dddd 1000 and 1001 001r rrrr 1000 as `ld Rd,Y` and
`st Y,Rr`. The images of avr_images.rs are checked against their sources.

What the tools do not say comes from the rules of the plugin's format: a target
is a flash byte address that wraps at the end of the flash, the ATmega328P lacks
some instructions, and 28 forms have no defined result.
"""

import argparse
import pathlib
import re
import subprocess
import tempfile

PROFILES = ("atmega328p", "full")
FLASH = {"atmega328p": 0x8000, "full": 0x800000}
# The device of avr-as and llvm-mc for a profile, and the emulation of avr-ld.
DEVICE = {"atmega328p": ("atmega328p", "avr5"), "full": ("atxmega128a4u", "avrxmega7")}
# Not in the ATmega328P; SPM Z+ is not in it either.
ABSENT = ("elpm", "eijmp", "eicall", "des", "xch", "las", "lac", "lat")
BRANCHES = "brcs brcc breq brne brmi brpl brvs brvc brlt brge brhs brhc brts brtc brie brid".split()
RELATIVE = ("rjmp", "rcall", *BRANCHES)
# The operand that is an I/O address, and the names whose second one is a bit.
IO = {"in": 1, "out": 0, "cbi": 0, "sbi": 0, "sbic": 0, "sbis": 0}
BITS = ("bld", "bst", "sbrc", "sbrs", "cbi", "sbi", "sbic", "sbis")
ALIASES = "clr tst lsl rol sbr cbr ser brlo brsh brbs brbc bset bclr".split()
ROW = re.compile(r"^\s*([0-9a-f]+):\t((?:[0-9a-f]{2} )+)\s*\t(.*)$")


class Tools:
    def __init__(self, arguments):
        self.assembler, self.linker = arguments.avr_as, arguments.avr_ld
        self.objcopy, self.objdump = arguments.avr_objcopy, arguments.avr_objdump
        self.llvm, self.llvm_objcopy = arguments.llvm_mc, arguments.llvm_objcopy


def run(command, **options):
    done = subprocess.run([str(part) for part in command], capture_output=True, text=True, **options)
    if done.returncode:
        raise SystemExit(f"{command[0]}: {done.stderr}{done.stdout}")
    return done


def disassemble(tools, data, address):
    """The length, name, operands and comment that avr-objdump gives at each address."""
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "code.bin")
        path.write_bytes(data)
        output = run([tools.objdump, "-D", "-z", "-b", "binary", "-m", "avr5", f"--adjust-vma={address:#x}", path])
    rows = {}
    for line in output.stdout.splitlines():
        row = ROW.match(line)
        if row:
            body, _, comment = row[3].partition(";")
            name, _, rest = " ".join(body.split()).partition(" ")
            operands = [operand.strip() for operand in rest.split(",")] if rest else []
            rows[int(row[1], 16)] = (len(row[2].split()), name, operands, comment.strip())
    return rows


def assemble(tools, source, profile, silent=True):
    """The bytes of `source`, linked at 0, and what avr-as said about it."""
    device, emulation = DEVICE[profile]
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "one.s")
        path.write_text(source + "\n")
        said = run([tools.assembler, f"-mmcu={device}", "-o", path.with_suffix(".o"), path]).stderr
        said += run([tools.linker, f"-m{emulation}", "-Ttext=0", "-o", path.with_suffix(".elf"),
                     path.with_suffix(".o")]).stderr
        run([tools.objcopy, "-O", "binary", path.with_suffix(".elf"), path.with_suffix(".bin")])
        if silent and said:
            raise SystemExit(f"{profile}: {source!r}: {said}")
        return path.with_suffix(".bin").read_bytes(), said


def refuses(tools, source, profile):
    """Whether avr-as or avr-ld stops at `source`. A crash is not a refusal."""
    device, emulation = DEVICE[profile]
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "one.s")
        path.write_text(source + "\n")
        object_file, linked = str(path.with_suffix(".o")), str(path.with_suffix(".elf"))
        for command in ([tools.assembler, f"-mmcu={device}", "-o", object_file, str(path)],
                        [tools.linker, f"-m{emulation}", "-Ttext=0", "-o", linked, object_file]):
            code = subprocess.run(command, capture_output=True).returncode
            if code:
                return code > 0
    return False


def llvm_bytes(tools, source, profile):
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "one.s")
        path.write_text(source + "\n")
        run([tools.llvm, "-triple=avr", f"-mcpu={DEVICE[profile][0]}", "-filetype=obj", "-o",
             path.with_suffix(".o"), path])
        run([tools.llvm_objcopy, "-O", "binary", path.with_suffix(".o"), path.with_suffix(".bin")])
        return path.with_suffix(".bin").read_bytes()


def llvm_read(tools, profile, instructions):
    """The text that llvm-mc gives each instruction of 2 or 4 bytes, or None."""
    texts = []
    for start in range(0, len(instructions), 0x1000):
        batch = instructions[start:start + 0x1000]
        # llvm-mc drops 4 bytes at an encoding that it does not know, so each
        # line has 4: a nop follows an instruction of 2.
        lines = "".join(" ".join(f"{byte:#04x}" for byte in data.ljust(4, b"\0")) + "\n" for data in batch)
        done = run([tools.llvm, "-triple=avr", f"-mcpu={DEVICE[profile][0]}", "--disassemble"], input=lines)
        bad = {int(line) - 1 for line in re.findall(r"<stdin>:(\d+):\d+: warning: invalid instruction", done.stderr)}
        found = iter([line.strip() for line in done.stdout.splitlines()
                      if line.startswith("\t") and line.strip() != ".text"])
        for at, data in enumerate(batch):
            text = None if at in bad else next(found)
            if text is not None and len(data) == 2:
                assert next(found) == "nop", (profile, data.hex(), text)
            texts.append(text)
        assert next(found, None) is None
    return texts


def common(name, operands):
    """One form of the text of avr-objdump and of llvm-mc."""
    if name in ("lsl", "rol", "tst", "clr"):
        name, operands = {"lsl": "add", "rol": "adc", "tst": "and", "clr": "eor"}[name], operands * 2
    name = {"brlo": "brcs", "brsh": "brcc"}.get(name, name)
    if name in ("ldd", "std"):
        place = 1 if name == "ldd" else 0
        if operands[place].endswith("+0"):
            name, operands = name[:2], [*operands]
            operands[place] = operands[place][0]
    numbers = [int(o, 0) if re.fullmatch(r"\d+|0x[0-9A-Fa-f]+", o) else o for o in operands]
    return name, numbers


def llvm_common(text):
    name, _, rest = " ".join(text.split()).partition(" ")
    return common(name, [operand.strip() for operand in rest.split(",")] if rest else [])


def llvm_reads_reserved(word):
    return word & 0xFE0F in (0x9008, 0x9208)


class Table:
    """What avr-objdump says about every first word, with 0000 behind it."""

    def __init__(self, tools):
        data = b"".join(word.to_bytes(2, "little") + bytes(2) for word in range(0x10000))
        rows = disassemble(tools, data, 0)
        words = [rows[4 * word] for word in range(0x10000)]
        self.lengths = [length for length, *_ in words]
        self.names = ["reserved" if name == ".word" else name for _, name, _, _ in words]
        self.undefined = [word for word, row in enumerate(words) if row[3] == "undefined"]
        assert self.names.count("reserved") == 1554 and len(self.undefined) == 28

        # llvm-mc names the same words, and lacks the same ones on the ATmega328P.
        instructions = [data[4 * word:4 * word + length] for word, length in enumerate(self.lengths)]
        for profile in PROFILES:
            for word, text in enumerate(llvm_read(tools, profile, instructions)):
                name = self.names[word]
                lacks = profile == "atmega328p" and (name in ABSENT or words[word][1:3] == ("spm", ["Z+"]))
                if name == "reserved" and llvm_reads_reserved(word):
                    same = text is not None and llvm_common(text)[0] in ("ld", "st")
                elif name == "reserved" or lacks:
                    same = text is None
                else:
                    same = text is not None and llvm_common(text)[0] == name
                if not same:
                    raise SystemExit(f"{profile} {word:04x}: avr-objdump has {name}, llvm-mc {text}")

    def runs(self):
        start = 0
        for word in range(1, 0x10001):
            if word == 0x10000 or self.names[word] != self.names[start]:
                yield start, word - 1, self.names[start]
                start = word


def describe(tools, table, profile, address, data):
    """The status of the instruction and its text or reason, in the format of the plugin."""
    if len(data) < 2:
        return "truncated", ""
    word = int.from_bytes(data[:2], "little")
    if len(data) < table.lengths[word]:
        return "truncated", ""
    if address % 2:
        return "unknown", "AVR instructions start at even addresses"
    length, name, operands, comment = disassemble(tools, data, address)[address]
    assert length == table.lengths[word] == len(data), data.hex()
    flash = FLASH[profile]
    if name == ".word":
        return "undefined", "reserved"
    if profile == "atmega328p" and (name in ABSENT or (name, operands) == ("spm", ["Z+"])):
        return "undefined", "not in ATmega328P"
    if comment == "undefined":
        return "undefined", "the result is undefined"
    if name in ("jmp", "call"):
        target = int(operands[0], 0)
        assert int(comment, 0) == target
        if target >= flash:
            size = {0x8000: "32 KiB", 0x800000: "8 MiB"}[flash]
            return "undefined", f"the target is beyond the {size} flash"
        return "ok", f"{name} {target:#x} ; word {target // 2:#x}"
    if name in RELATIVE:
        # `.+n` counts bytes from the next instruction, and the comment is the
        # sum without the wrap.
        distance = int(operands[0].removeprefix("."))
        assert (address + 2 + distance - int(comment, 0)) % 2**32 == 0, comment
        target = (address + 2 + distance) % (flash if address < flash else FLASH["full"])
        return "ok", f"{name} {target:#x} ; word {target // 2:#x}"
    values = []
    for place, operand in enumerate(operands):
        if re.fullmatch(r"r\d+|-?[XYZ]\+?", operand):
            values.append(operand)
        elif displacement := re.fullmatch(r"([YZ])\+(\d+)", operand):
            values.append(f"{displacement[1]}+{int(displacement[2]):#x}")
        elif name in BITS and place == 1:
            values.append(str(int(operand, 0)))
        else:
            values.append(f"{int(operand, 0):#x}")
    text = f"{name} {','.join(values)}".rstrip()
    if name in IO:
        text += f" ; data {int(operands[IO[name]], 0) + 0x20:#x}"
    return "ok", text


def decode_cases():
    """(profile, address, the instruction in the syntax of avr-as)."""
    cases = []

    def add(*sources, at=0, profile="atmega328p"):
        cases.extend((profile, at, source) for source in sources)

    for name in "add adc sub sbc and or eor cp cpc cpse mov mul".split():
        add(f"{name} r0, r0", f"{name} r31, r31", f"{name} r16, r1", f"{name} r1, r16")
    add("movw r0, r0", "movw r30, r30", "movw r30, r2", "movw r0, r30")
    add("muls r16, r16", "muls r31, r31", "muls r17, r30")
    for name in ("mulsu", "fmul", "fmuls", "fmulsu"):
        add(f"{name} r16, r16", f"{name} r23, r23", f"{name} r17, r22")
    for name in ("ldi", "cpi", "subi", "sbci", "andi", "ori"):
        add(f"{name} r16, 0x00", f"{name} r31, 0xff", f"{name} r24, 0x5a")
    for name in ("adiw", "sbiw"):
        add(f"{name} r24, 0", f"{name} r26, 1", f"{name} r28, 0x10", f"{name} r30, 63")
    for name in "com neg swap inc asr lsr ror dec push pop".split():
        add(f"{name} r0", f"{name} r31")
    for place, pointer in enumerate("X X+ -X Y Y+ -Y Z Z+ -Z".split()):
        add(f"ld r{place}, {pointer}", f"ld r{25 - place}, {pointer}")
        add(f"st {pointer}, r{place}", f"st {pointer}, r{25 - place}")
    # Beside the 28 forms without a result.
    add("ld r26, X", "ld r27, X", "ld r28, Y", "ld r29, Y", "ld r30, Z", "ld r31, Z", "ld r26, Y+", "ld r28, -X",
        "st X, r26", "st Y, r29", "st Z, r31", "st -Y, r26", "st Z+, r28", "lpm r30, Z", "lpm r31, Z", "lpm r29, Z+")
    for pointer in "YZ":
        for displacement in (1, 2, 7, 8, 24, 32, 63):
            add(f"ldd r{displacement % 26}, {pointer}+{displacement}")
            add(f"std {pointer}+{displacement}, r{displacement % 26}")
    add("lds r0, 0", "lds r24, 0x0100", "lds r31, 0xffff", "lds r17, 0x08ff")
    add("sts 0, r0", "sts 0x0100, r1", "sts 0xffff, r31", "sts 0x08ff, r17")
    add("lpm", "lpm r0, Z", "lpm r31, Z", "lpm r0, Z+", "spm")
    add("in r0, 0", "in r31, 63", "in r1, 0x3f", "out 0, r0", "out 63, r31", "out 0x3d, r28")
    for name in ("cbi", "sbi", "sbic", "sbis"):
        add(f"{name} 0, 0", f"{name} 31, 7", f"{name} 4, 5")
    for name in ("bld", "bst", "sbrc", "sbrs"):
        add(f"{name} r0, 0", f"{name} r31, 7", f"{name} r24, 7")
    add(*"sec sez sen sev ses seh set sei clc clz cln clv cls clh clt cli".split())
    add(*"ret reti ijmp icall sleep break wdr nop".split())

    # What the ATmega328P lacks, in both profiles.
    absent = ["elpm", "elpm r0, Z", "elpm r31, Z", "elpm r0, Z+", "elpm r29, Z+", "eijmp", "eicall", "des 0",
              "des 3", "des 15", "spm Z+"]
    absent += [f"{name} Z, r{register}" for name in ("xch", "las", "lac", "lat") for register in (0, 31)]
    add(*absent, profile="full")
    add(*absent)

    # The farthest targets, and both ends of the flash.
    for name in ("rjmp", "rcall"):
        add(f"{name} .+0", f"{name} .-2", at=0x100)
        add(f"{name} .+4094", f"{name} .-4096", at=0x2000)
    for name in BRANCHES:
        add(f"{name} .+0", f"{name} .-128", f"{name} .+126", at=0x200)
    for profile in PROFILES:
        add("rjmp .-4", "rjmp .-4096", "rcall .-4", "breq .-4", "brne .-128", at=0, profile=profile)
        add("rjmp .+0", "rjmp .+4094", "brne .+0", at=FLASH[profile] - 2, profile=profile)
        add("brne .+2", "rcall .+2", at=FLASH[profile] - 4, profile=profile)
        add("rjmp .+4094", "breq .+126", at=0, profile=profile)
    # An address behind the flash of the ATmega328P wraps as in the full profile.
    add("rjmp .-4", "rjmp .+0", "breq .-4", at=0x8000)
    add("breq .+2", at=0x10000)
    add("rjmp .+0", at=0x7FFE, profile="full")
    add("rjmp .+0", at=0x800000, profile="full")
    add("rjmp .+0", at=0x800000)

    for profile, targets in (("atmega328p", (0, 0x68, 0x7FFE)),
                             ("full", (0, 0x8000, 0x10000, 0x22468, 0x20000, 0x7FFFFE))):
        for target in targets:
            add(f"jmp {target}", f"call {target}", profile=profile)
    add("call 0x1234", "jmp 0x68")
    add("jmp 0x68", at=0x8000)
    # Behind the flash of the ATmega328P.
    add("jmp 0x8000", "call 0x8000", "call 0x10000", "jmp 0x22468", "jmp 0x20000", "call 0x7ffffe")

    # The example of the issue, and the code of firmware() at its addresses.
    for at, source in ((0, "rjmp .+2"), (2, "nop"), (4, "ldi r16, 0x2a"), (4, "ldi r16, 0x2b"), (6, "ret"),
                       (0, "jmp 0x68"), (4, "jmp 0x8c"), (0x40, "jmp 0x92"), (0x68, "eor r1, r1"),
                       (0x6A, "out 0x3f, r1"), (0x6C, "ldi r28, 0xff"), (0x70, "out 0x3e, r29"),
                       (0x74, "ldi r16, 0x2a"), (0x76, "rcall .+24"), (0x78, "call 0x90"), (0x7C, "sbi 0x04, 5"),
                       (0x7E, "lds r24, 0x0100"), (0x82, "sts 0x0100, r24"), (0x86, "breq .+2"),
                       (0x88, "ldd r25, Y+2"), (0x8A, "rjmp .-36"), (0x92, "reti")):
        add(source, at=at)
    return cases


def raw_cases(table):
    """(profile, address, bytes) for the statuses that avr-as cannot make."""
    cases = []
    reserved = (0x0001, 0x0002, 0x00FF, 0x9003, 0x9008, 0x900B, 0x91F8, 0x9203, 0x9208, 0x920B, 0x93FB, 0x9404,
                0x95F4, 0x9528, 0x9538, 0x9578, 0x95B8, 0x9429, 0x95F9, 0x950B, 0x95FB, 0xF808, 0xFC08, 0xFFF8,
                0xFFFF)
    assert all(table.names[word] == "reserved" for word in reserved)
    for profile in PROFILES:
        cases += [(profile, 0, word.to_bytes(2, "little")) for word in reserved]
        cases += [(profile, 0, word.to_bytes(2, "little")) for word in table.undefined]
        # Cut after the first, second or third byte.
        for text in ("11", "0c", "ff", "0c94", "0c9434", "0d94", "0e94", "0e941a", "8091", "809100", "1092",
                     "109200"):
            cases.append((profile, 0, bytes.fromhex(text)))
        for address, text in ((1, "0ae2"), (3, "0895"), (0x101, "0c943400"), (0x7FFF, "01c0")):
            cases.append((profile, address, bytes.fromhex(text)))
    return cases


F = "full"
M = "atmega328p"

# (profile, address, the source of the plugin, the same instruction for avr-as)
ASSEMBLE = [
    # Each name once, with other registers than the rows of the decoder.
    *[(M, 0, f"{name} r2,r19", f"{name} r2, r19") for name in "add adc sub sbc and or eor cp cpc cpse mov mul".split()],
    (M, 0, "movw r30,r2", "movw r30, r2"),
    (M, 0, "movw r1:r0,r31:r30", "movw r0, r30"),
    (M, 0, "movw X,Y", "movw r26, r28"),
    (M, 0, "movw Z,X", "movw r30, r26"),
    (M, 0, "movw r25:r24,Z", "movw r24, r30"),
    (M, 0, "movw Y,r2", "movw r28, r2"),
    (M, 0, "muls r16,r31", "muls r16, r31"),
    (M, 0, "mulsu r23,r16", "mulsu r23, r16"),
    (M, 0, "fmul r16,r23", "fmul r16, r23"),
    (M, 0, "fmuls r17,r18", "fmuls r17, r18"),
    (M, 0, "fmulsu r22,r21", "fmulsu r22, r21"),
    (M, 4, "ldi r16,2a", "ldi r16, 0x2a"),
    (M, 4, "ldi r16,2b", "ldi r16, 0x2b"),
    (M, 0, "ldi r16,0x2a", "ldi r16, 0x2a"),
    (M, 0, "ldi r16,2Ah", "ldi r16, 0x2a"),
    (M, 0, "ldi r16,42t", "ldi r16, 42"),
    (M, 0, "LDI R16,0X2A", "ldi r16, 0x2a"),
    (M, 0, "ldi r16,2a ; forty-two", "ldi r16, 0x2a"),
    (M, 0, "ldi  r16 , 2a", "ldi r16, 0x2a"),
    (M, 0, "ldi r31,ff", "ldi r31, 0xff"),
    (M, 0, "ldi r16,0", "ldi r16, 0"),
    (M, 0, "ldi r16,0bh", "ldi r16, 11"),
    (M, 0, "ldi r16,-1", "ldi r16, -1"),
    (M, 0, "ldi r16,-80", "ldi r16, -128"),
    (M, 0, "ldi r16,-0x80", "ldi r16, -128"),
    (M, 0, "ldi r16,-80h", "ldi r16, -128"),
    (M, 0, "ldi r16,-128t", "ldi r16, -128"),
    (M, 0, "ldi XL,1", "ldi r26, 1"),
    (M, 0, "ldi xh,2", "ldi r27, 2"),
    (M, 0, "ldi YL,3", "ldi r28, 3"),
    (M, 0, "ldi YH,4", "ldi r29, 4"),
    (M, 0, "ldi ZL,5", "ldi r30, 5"),
    (M, 0, "ldi zh,6", "ldi r31, 6"),
    (M, 0, "add r1,XL", "add r1, r26"),
    (M, 0, "cpi r20,12", "cpi r20, 0x12"),
    (M, 0, "subi r24,-1", "subi r24, -1"),
    (M, 0, "sbci r25,ff", "sbci r25, 0xff"),
    (M, 0, "andi r16,0f", "andi r16, 0x0f"),
    (M, 0, "ori r31,80", "ori r31, 0x80"),
    # Aliases.
    (M, 0, "sbr r16,0f", "sbr r16, 0x0f"),
    (M, 0, "sbr r31,-80", "sbr r31, -128"),
    (M, 0, "cbr r16,0f", "cbr r16, 0x0f"),
    (M, 0, "cbr r31,0", "cbr r31, 0"),
    (M, 0, "cbr r20,ff", "cbr r20, 0xff"),
    (M, 0, "ser r16", "ser r16"),
    (M, 0, "ser r31", "ser r31"),
    (M, 0, "clr r0", "clr r0"),
    (M, 0, "clr r31", "clr r31"),
    (M, 0, "tst r24", "tst r24"),
    (M, 0, "lsl r1", "lsl r1"),
    (M, 0, "rol r17", "rol r17"),
    (M, 0, "adiw r24,1", "adiw r24, 1"),
    (M, 0, "adiw r25:r24,1", "adiw r24, 1"),
    (M, 0, "adiw X,1", "adiw r26, 1"),
    (M, 0, "adiw Y,3f", "adiw r28, 63"),
    (M, 0, "adiw Z,0", "adiw r30, 0"),
    (M, 0, "adiw ZL,2", "adiw r30, 2"),
    (M, 0, "sbiw r24,0x3f", "sbiw r24, 63"),
    (M, 0, "sbiw r31:r30,20", "sbiw r30, 32"),
    (M, 0, "sbiw Y,1t", "sbiw r28, 1"),
    *[(M, 0, f"{name} r{register}", f"{name} r{register}")
      for register, name in enumerate("com neg swap inc asr lsr ror dec push pop".split(), 14)],
    *[(M, 0, f"ld r{register},{pointer}", f"ld r{register}, {pointer}")
      for register, pointer in enumerate("X X+ -X Y Y+ -Y Z Z+ -Z".split(), 1)],
    *[(M, 0, f"st {pointer},r{register}", f"st {pointer}, r{register}")
      for register, pointer in enumerate("X X+ -X Y Y+ -Y Z Z+ -Z".split(), 16)],
    (M, 0, "ld r1,-y", "ld r1, -Y"),
    (M, 0, "st x+,R3", "st X+, r3"),
    (M, 0, "ldd r1,Y+0", "ld r1, Y"),
    (M, 0, "ldd r1,Z+0", "ld r1, Z"),
    (M, 0, "ldd r25,Y+2", "ldd r25, Y+2"),
    (M, 0x88, "ldd r25,Y+0x2", "ldd r25, Y+2"),
    (M, 0, "ldd r1,Y+3f", "ldd r1, Y+63"),
    (M, 0, "ldd r1,y+0x3f", "ldd r1, Y+63"),
    (M, 0, "ldd r31,Z+63t", "ldd r31, Z+63"),
    (M, 0, "ldd r5,Y+20h", "ldd r5, Y+32"),
    (M, 0, "std Y+0,r1", "st Y, r1"),
    (M, 0, "std Z+0,r3", "st Z, r3"),
    (M, 0, "std Z+3f,r31", "std Z+63, r31"),
    (M, 0, "std Y+1,r0", "std Y+1, r0"),
    (M, 0, "lds r24,100", "lds r24, 0x100"),
    (M, 0, "lds r1,0x100", "lds r1, 0x100"),
    (M, 0, "lds r31,ffff", "lds r31, 0xffff"),
    (M, 0, "lds r0,0", "lds r0, 0"),
    (M, 0, "lds r2,256t", "lds r2, 256"),
    (M, 0, "sts 100,r24", "sts 0x100, r24"),
    (M, 0, "sts 0x0100,r1", "sts 0x100, r1"),
    (M, 0, "sts ffff,r31", "sts 0xffff, r31"),
    (M, 0, "sts 8ffh,r17", "sts 0x8ff, r17"),
    (M, 0, "lpm", "lpm"),
    (M, 0, "lpm r0,Z", "lpm r0, Z"),
    (M, 0, "lpm r31,Z", "lpm r31, Z"),
    (M, 0, "lpm r29,Z+", "lpm r29, Z+"),
    (M, 0, "lpm r0,z+", "lpm r0, Z+"),
    (M, 0, "spm", "spm"),
    (F, 0, "spm Z+", "spm Z+"),
    (F, 0, "elpm", "elpm"),
    (F, 0, "elpm r0,Z", "elpm r0, Z"),
    (F, 0, "elpm r16,Z+", "elpm r16, Z+"),
    (F, 0, "xch Z,r5", "xch Z, r5"),
    (F, 0, "las Z,r0", "las Z, r0"),
    (F, 0, "lac Z,r31", "lac Z, r31"),
    (F, 0, "lat Z,r16", "lat Z, r16"),
    (M, 0, "in r1,3f", "in r1, 0x3f"),
    (M, 0, "in r0,0", "in r0, 0"),
    (M, 0, "in r16,0x3f ; data 0x5f", "in r16, 0x3f"),
    (M, 0, "out 3d,r28", "out 0x3d, r28"),
    (M, 0, "out 3f,r1", "out 0x3f, r1"),
    (M, 0, "out 0x3d,r28 ; data 0x5d", "out 0x3d, r28"),
    (M, 0, "cbi 1f,7", "cbi 0x1f, 7"),
    (M, 0, "sbi 4,5", "sbi 4, 5"),
    (M, 0, "sbi 0x4,5 ; data 0x24", "sbi 4, 5"),
    (M, 0, "sbic 0,0", "sbic 0, 0"),
    (M, 0, "sbis 1f,7", "sbis 0x1f, 7"),
    (M, 0, "bld r0,0", "bld r0, 0"),
    (M, 0, "bst r31,7", "bst r31, 7"),
    (M, 0, "sbrc r24,7", "sbrc r24, 7"),
    (M, 0, "sbrs r1,0x7", "sbrs r1, 7"),
    *[(M, 0, name, name) for name in "sec sez sen sev ses seh set sei clc clz cln clv cls clh clt cli".split()],
    (M, 0, "SEI", "sei"),
    (M, 0, "bset 0", "bset 0"),
    (M, 0, "bset 7", "bset 7"),
    (M, 0, "bclr 0", "bclr 0"),
    (M, 0, "bclr 7", "bclr 7"),
    *[(M, 0, name, name) for name in "nop ret reti ijmp icall sleep break wdr".split()],
    (M, 0, "nop;x", "nop"),
    (M, 0x7FFE, "nop", "nop"),
    (F, 0, "eijmp", "eijmp"),
    (F, 0, "eicall", "eicall"),
    (F, 0, "des 0", "des 0"),
    (F, 0, "des 3", "des 3"),
    (F, 0, "des f", "des 15"),

    # Target forms. `$` is the address of the instruction, avr-as counts `.+n`
    # bytes from the next one.
    (M, 0, "rjmp 4", "rjmp .+2"),
    (M, 0, "rjmp 0x4", "rjmp .+2"),
    (M, 0, "rjmp 4h", "rjmp .+2"),
    (M, 0, "rjmp 4t", "rjmp .+2"),
    (M, 0, "rjmp .00000004", "rjmp .+2"),
    (M, 0, "rjmp .4", "rjmp .+2"),
    (M, 0, "Rjmp 0X4", "rjmp .+2"),
    (M, 0, "rjmp 4 ; word 2", "rjmp .+2"),
    (M, 0, "rjmp 0x4 ; word 0x2", "rjmp .+2"),
    (M, 0x100, "rjmp $", "rjmp .-2"),
    (M, 0x100, "rjmp $+2", "rjmp .+0"),
    (M, 0x100, "rjmp $-2", "rjmp .-4"),
    (M, 0, "rjmp $+10", "rjmp .+14"),
    (M, 0, "rjmp $+0x10", "rjmp .+14"),
    (M, 0, "rjmp $+10t", "rjmp .+8"),
    (M, 0, "rjmp $+4h", "rjmp .+2"),
    (M, 0x200, "rcall $", "rcall .-2"),
    (M, 0x76, "rcall 90", "rcall .+24"),
    (M, 0x76, "rcall .00000090", "rcall .+24"),
    (M, 0x76, "rcall 0x90 ; word 0x48", "rcall .+24"),
    (M, 0x8A, "rjmp 68", "rjmp .-36"),
    # The farthest targets.
    (M, 0, "rjmp 1000", "rjmp .+4094"),
    (M, 0, "rcall 1000", "rcall .+4094"),
    (M, 0x1000, "rjmp 2", "rjmp .-4096"),
    (M, 0, "breq 80", "breq .+126"),
    (M, 0x80, "breq 2", "breq .-128"),
    # Both ends of the flash.
    (M, 0, "rjmp 7ffe", "rjmp .-4"),
    (M, 0, "rcall 7ffe", "rcall .-4"),
    (M, 0, "rjmp 7002", "rjmp .-4096"),
    (M, 0x7FFE, "rjmp 0", "rjmp .+0"),
    (M, 0x7FFE, "rjmp 2", "rjmp .+2"),
    (M, 0x7000, "rjmp 0", "rjmp .+4094"),
    (M, 0, "breq 7ffe", "breq .-4"),
    (M, 0x7FFE, "breq 0", "breq .+0"),
    (F, 0, "rjmp 7ffffe", "rjmp .-4"),
    (F, 0x7FFFFE, "rjmp 0", "rjmp .+0"),
    (F, 0, "brne 7ffffe", "brne .-4"),
    (F, 0x7FFFFE, "brne 0", "brne .+0"),
    (F, 0x7FFE, "rjmp 8000", "rjmp .+0"),
    # An address behind the flash of the ATmega328P.
    (M, 0x8000, "rjmp 7ffe", "rjmp .-4"),
    (M, 0x8000, "rjmp 8004", "rjmp .+2"),
    (M, 0x10000, "rcall $", "rcall .-2"),
    # Branches.
    (M, 0x86, "breq 8a", "breq .+2"),
    (M, 0x86, "breq 0x8a ; word 0x45", "breq .+2"),
    (M, 0, "breq $+2", "breq .+0"),
    (M, 0, "brne $", "brne .-2"),
    (M, 0x100, "brne $-4", "brne .-6"),
    (M, 0x100, "brne .000000f0", "brne .-18"),
    *[(M, 0x100, f"{name} {0x104 + 2 * place:x}", f"{name} .+{2 + 2 * place}")
      for place, name in enumerate(BRANCHES)],
    (M, 0x100, "brlo 104", "brlo .+2"),
    (M, 0x100, "brsh 104", "brsh .+2"),
    (M, 0x100, "brbs 0,104", "brbs 0, .+2"),
    (M, 0x100, "brbs 1,104", "brbs 1, .+2"),
    (M, 0x100, "brbs 7,104", "brbs 7, .+2"),
    (M, 0x100, "brbc 0,104", "brbc 0, .+2"),
    (M, 0x100, "brbc 1,104", "brbc 1, .+2"),
    (M, 0x100, "brbc 7,104", "brbc 7, .+2"),
    # Jumps and calls.
    (M, 0, "jmp 0", "jmp 0"),
    (M, 4, "jmp 0x0", "jmp 0"),
    (M, 0, "jmp 68", "jmp 0x68"),
    (M, 0, "jmp 0x68", "jmp 0x68"),
    (M, 0, "jmp 68h", "jmp 0x68"),
    (M, 0, "jmp 104t", "jmp 0x68"),
    (M, 0, "jmp .00000068", "jmp 0x68"),
    (M, 0, "jmp 0x68 ; word 0x34", "jmp 0x68"),
    (M, 0x68, "jmp $", "jmp 0x68"),
    (M, 0x68, "jmp $+4", "jmp 0x6c"),
    (M, 0x68, "jmp $-4", "jmp 0x64"),
    (M, 0x8000, "jmp 68", "jmp 0x68"),
    (M, 0, "jmp 7ffe", "jmp 0x7ffe"),
    (M, 0x78, "call 90", "call 0x90"),
    (M, 0, "call 0x1234", "call 0x1234"),
    (M, 0, "call 1234h ; word 0x91a", "call 0x1234"),
    (M, 0, "call $+4", "call 4"),
    (M, 0, "CALL .7FFE", "call 0x7ffe"),
    (F, 0, "jmp 8000", "jmp 0x8000"),
    (F, 0, "call 8000", "call 0x8000"),
    (F, 0, "jmp 22468", "jmp 0x22468"),
    (F, 0, "jmp 7ffffe", "jmp 0x7ffffe"),
    (F, 0, "call .007ffffe", "call 0x7ffffe"),
]

UNDEFINED = "The result of this form is undefined"
IN_328P = "is not in ATmega328P"

# (profile, address, source, reason, how a tool confirms it)
# A string is a source that avr-as or avr-ld must stop at, "warns" a form that
# avr-as assembles with the warning "undefined combination", "llvm" one that
# llvm-mc does not have on the device (avr-as takes `spm Z+` there and crashes
# at `des`). None: the tools take it and give other bytes, or have other syntax,
# so only the rules of the plugin say that it is refused.
REFUSED = [
    (M, 0, "frob r1", "Illegal instruction: frob", "frob r1"),
    (M, 0, "FROB", "Illegal instruction: frob", "frob"),
    (M, 0, "elpm", f"elpm {IN_328P}", "elpm"),
    (M, 0, "eijmp", f"eijmp {IN_328P}", "eijmp"),
    (M, 0, "eicall", f"eicall {IN_328P}", "eicall"),
    (M, 0, "des 3", f"des {IN_328P}", "llvm"),
    (M, 0, "xch Z,r5", f"xch {IN_328P}", "xch Z, r5"),
    (M, 0, "las Z,r5", f"las {IN_328P}", "las Z, r5"),
    (M, 0, "lac Z,r5", f"lac {IN_328P}", "lac Z, r5"),
    (M, 0, "lat Z,r5", f"lat {IN_328P}", "lat Z, r5"),
    (M, 0, "spm Z+", f"spm Z+ {IN_328P}", "llvm"),
    (M, 0, "nop r1", "nop takes no operands", "nop r1"),
    (M, 0, "inc r1,r2", "inc takes 1 operand", "inc r1, r2"),
    (M, 0, "add r1", "add takes 2 operands", "add r1"),
    (M, 0, "mov r1,r32", "Unknown register: r32", "mov r1, r32"),
    (M, 0, "ldi r32,0x1", "Unknown register: r32", "ldi r32, 1"),
    (M, 0, "ldi r15,0x1", "ldi needs a register from r16 to r31", "ldi r15, 1"),
    (M, 0, "ser r0", "ser needs a register from r16 to r31", "ser r0"),
    (M, 0, "muls r15,r16", "muls needs a register from r16 to r31", "muls r15, r16"),
    (M, 0, "mulsu r24,r16", "mulsu needs a register from r16 to r23", "mulsu r24, r16"),
    (M, 0, "fmul r16,r24", "fmul needs a register from r16 to r23", "fmul r16, r24"),
    (M, 0, "movw r1,r2", "movw needs even registers", "movw r1, r2"),
    (M, 0, "movw r0,r1", "movw needs even registers", "movw r0, r1"),
    (M, 0, "adiw r23,1", "adiw needs r24, r26, r28 or r30", "adiw r23, 1"),
    (M, 0, "sbiw r0,1", "sbiw needs r24, r26, r28 or r30", "sbiw r0, 1"),
    (M, 0, "ld r1,w", "Unknown pointer: w", "ld r1, W"),
    (M, 0, "ld r1,Y+1", "Use ldd or std for a displacement", "ld r1, Y+1"),
    (M, 0, "st Z+1,r1", "Use ldd or std for a displacement", "st Z+1, r1"),
    (M, 0, "ldi r16,0b101", "Bad number: 0b101", None),
    (M, 0, "ldi r16,zz", "Bad number: zz", None),
    (M, 0, "ldi r16,100", "Value must be from -0x80 to 0xff", "ldi r16, 256"),
    (M, 0, "ldi r16,-81", "Value must be from -0x80 to 0xff", None),
    (M, 0, "lds r1,10000", "Data address must be from 0 to 0xffff", None),
    (M, 0, "sts 800100,r1", "Data address must be from 0 to 0xffff", None),
    (M, 0, "in r1,40", "I/O address must be from 0 to 0x3f", "in r1, 0x40"),
    (M, 0, "out 40,r1", "I/O address must be from 0 to 0x3f", "out 0x40, r1"),
    (M, 0, "sbi 20,0", "I/O address must be from 0 to 0x1f", "sbi 0x20, 0"),
    (M, 0, "cbi 20,0", "I/O address must be from 0 to 0x1f", "cbi 0x20, 0"),
    (M, 0, "sbic 20,0", "I/O address must be from 0 to 0x1f", "sbic 0x20, 0"),
    (M, 0, "sbis 20,0", "I/O address must be from 0 to 0x1f", "sbis 0x20, 0"),
    (M, 0, "sbi 4,8", "Bit number must be from 0 to 7", "sbi 4, 8"),
    (M, 0, "bld r1,8", "Bit number must be from 0 to 7", "bld r1, 8"),
    (M, 0, "sbrs r1,8", "Bit number must be from 0 to 7", "sbrs r1, 8"),
    (M, 0, "ldd r1,Y+40", "Displacement must be from 0 to 0x3f", "ldd r1, Y+64"),
    (M, 0, "ld r26,X+", UNDEFINED, "warns"),
    (M, 0, "st -Y,r29", UNDEFINED, "warns"),
    (M, 0, "st Z+,r30", UNDEFINED, "warns"),
    (M, 0, "lpm r30,Z+", UNDEFINED, "warns"),
    (F, 0, "elpm r31,Z+", UNDEFINED, "warns"),
    (M, 0, "rjmp 1", "Target is odd", "rjmp 1"),
    (M, 0, "jmp 3", "Target is odd", "jmp 3"),
    (M, 0, "breq .00000001", "Target is odd", None),
    (M, 0, "jmp 8000", "Target is beyond the 32 KiB flash", None),
    (M, 0, "call 8000", "Target is beyond the 32 KiB flash", None),
    (M, 0, "rjmp 8000", "Target is beyond the 32 KiB flash", None),
    (M, 0x7FFE, "rjmp $+2", "Target is beyond the 32 KiB flash", None),
    (F, 0, "jmp 800000", "Target is beyond the 8 MiB flash", None),
    # `$-n` in front of the Flash is a distance, not an address that wraps,
    # and no target lies behind the address space.
    (M, 0, "rjmp $-10000", "Jump target is out of range", None),
    (M, 0, "rjmp $-7ffe", "Jump target is out of range", None),
    (M, 0, "breq $-8000", "Branch target is out of range", None),
    (M, 0x8000, "rjmp 0x808002", "Target is beyond the 32 KiB flash", None),
    (M, 0, "rjmp 1002", "Jump target is out of range", "rjmp .+4096"),
    (M, 0, "rcall 1002", "Jump target is out of range", "rcall .+4096"),
    (M, 0, "rjmp 0x2000", "Jump target is out of range", "rjmp .+8190"),
    (M, 0x1000, "rjmp 0", "Jump target is out of range", "rjmp .-4098"),
    (M, 4, "breq 0x100", "Branch target is out of range", "breq .+250"),
    (M, 0, "brne 82", "Branch target is out of range", "brne .+128"),
    (M, 0x80, "breq 0", "Branch target is out of range", "breq .-130"),
    (M, 0, "rjmp .+2", "Write $+n or a Flash byte address, not .+n", None),
    (M, 0, "breq .-2", "Write $+n or a Flash byte address, not .+n", None),
]


def check_images(tools, path):
    """The images of avr_images.rs have the bytes that avr-as gives for their sources."""
    text = path.read_text()

    def written(function):
        body = re.search(rf"fn {function}\(\) -> Vec<u8> \{{(.*?)\n\}}", text, re.S)[1]
        return bytes(int(value, 16) for value in re.findall(r"0x([0-9a-f]{2})\b", re.sub(r"//.*", "", body)))

    source = re.search(r"/// ```text\n(.*?)/// ```\n", text, re.S)[1]
    source = "\n".join(line.removeprefix("///").removeprefix(" ") for line in source.splitlines())
    for function, listing, length in (("firmware", source, None),
                                      ("acceptance", "rjmp .+2\nnop\nldi r16, 0x2a\nret", None),
                                      ("truncated", "jmp 0x68", 2)):
        expected = assemble(tools, listing, "atmega328p")[0][:length]
        if written(function) != expected:
            raise SystemExit(f"{path}: {function}() is not {expected.hex()}")


def write(path, header, rows):
    path.write_text("".join(line + "\n" for line in [*header, *rows]))
    print(f"{path}: {len(rows)} rows")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    for tool in ("avr-as", "avr-ld", "avr-objcopy", "avr-objdump", "llvm-mc", "llvm-objcopy"):
        parser.add_argument(f"--{tool}", default=tool)
    parser.add_argument("--output", required=True, type=pathlib.Path, help="the directory of the fixtures")
    arguments = parser.parse_args()
    tools = Tools(arguments)

    def version(tool, mark):
        lines = run([tool, "--version"]).stdout.splitlines()
        return next(line.strip() for line in lines if mark in line)

    made = [
        f"# {version(tools.objdump, 'objdump')} and {version(tools.assembler, 'assembler')} for AVR",
        f"# checked with llvm-mc, {version(tools.llvm, 'version')}",
        "# scripts/generate_avr_vectors.py; nothing here comes from the decoder or assembler of hiewbie",
    ]
    check_images(tools, arguments.output / "avr_images.rs")
    table = Table(tools)

    write(arguments.output / "avr-mnemonics.tsv",
          [*made, "# first word\tlast word\tname, or reserved; both profiles read the same names"],
          [f"{first:04x}\t{last:04x}\t{name}" for first, last, name in table.runs()])

    # The bytes do not depend on the profile, and the device of `full` has all of them.
    cases = [(profile, address, assemble(tools, source, "full")[0]) for profile, address, source in decode_cases()]
    cases += raw_cases(table)
    rows, seen, accepted = [], set(), {profile: [] for profile in PROFILES}
    for profile, address, data in cases:
        status, text = describe(tools, table, profile, address, data)
        row = f"{profile}\t{address:x}\t{data.hex()}\t{status}\t{text}"
        if row in seen:
            continue
        seen.add(row)
        rows.append(row)
        if status == "ok" or text == "not in ATmega328P":
            accepted[profile].append((address, data, status))
    for profile, found in accepted.items():
        for (address, data, status), other in zip(found, llvm_read(tools, profile, [data for _, data, _ in found])):
            _, name, operands, _ = disassemble(tools, data, address)[address]
            if status != "ok":
                assert other is None, f"llvm-mc has {data.hex()} on the ATmega328P: {other}"
            elif other is None or llvm_common(other) != common(name, operands):
                raise SystemExit(f"{profile} {data.hex()}: {name} {operands}, llvm-mc has {other}")
    named = {table.names[int.from_bytes(data[:2], "little")] for found in accepted.values() for _, data, s in found}
    assert named == set(table.names) - {"reserved"}, set(table.names) - named
    write(arguments.output / "avr-decode.tsv",
          [*made,
           "# profile\taddress\tbytes\tstatus\ttext of an ok row, else the reason (none for truncated)",
           "# Address and bytes are hexadecimal. A row has the bytes of one instruction, or what is left of",
           "# it; an unknown row takes 1 byte, any other all of them. The plugin must assemble an ok text,",
           "# with or without its comment, to the bytes of its row."],
          rows)

    rows = []
    for profile, address, source, oracle in ASSEMBLE:
        data = assemble(tools, oracle, profile)[0]
        other = llvm_bytes(tools, oracle, profile)
        if other != data:
            raise SystemExit(f"{profile} {oracle!r}: avr-as {data.hex()}, llvm-mc {other.hex()}")
        status, text = describe(tools, table, profile, address, data)
        assert status == "ok", (profile, source, status, text)
        rows.append(f"{profile}\t{address:x}\t{source}\t{data.hex()}")
    used = {source.split(";")[0].split()[0].lower() for _, _, source, _ in ASSEMBLE}
    missing = (set(table.names) - {"reserved"} | set(ALIASES)) - used
    assert not missing, missing
    assert len(set(rows)) == len(rows)
    for profile, address, source, reason, check in REFUSED:
        if check == "warns":
            assert "undefined combination" in assemble(tools, source, profile, silent=False)[1], source
        elif check == "llvm":
            data = assemble(tools, source, "full")[0]
            assert llvm_read(tools, profile, [data]) == [None], source
        elif check is not None:
            assert refuses(tools, check, profile), (source, check)
        rows.append(f"#refused\t{profile}\t{address:x}\t{source}\t{reason}")
    write(arguments.output / "avr-assemble.tsv",
          [*made,
           "# profile\taddress\tsource\tbytes; address and bytes are hexadecimal",
           "# The comment lines `#refused\\tprofile\\taddress\\tsource\\treason` at the end have sources",
           "# that must be refused; a reader of the vectors skips them like any other comment."],
          rows)


if __name__ == "__main__":
    main()
