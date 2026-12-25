#!/usr/bin/env python3
"""Generate known-answer vectors for the xtensa plugin.

    pip install capstone==6.0.0a11
    scripts/generate_xtensa_vectors.py --toolchain xtensa-esp-elf \\
        --table tests/fixtures/xtensa-decode.tsv \\
        --digests tests/fixtures/xtensa-digests.tsv

The text comes from GNU objdump of Espressif's toolchain (a release of
espressif/crosstool-NG) and not from the hiewbie decoder. One objdump knows all
four chips, because the toolchain has a library with the instruction set of each one.
Capstone, whose Xtensa decoder comes from LLVM, reads the same bytes and has to agree
on every instruction of a chip that it knows. The exception is a return whose field s,
which it does not use, is not 0: Capstone refuses it, and the table follows objdump.
Capstone also reads instructions of options that the chip lacks, so only objdump says
which instructions a chip has. A word that the chip lacks and Capstone reads has to be
an instruction of another chip.

The script does not list the encodings itself. It gives objdump every word of 2 and
3 bytes, and random words of 4 bytes for the ESP32-S3, which alone has them. For each
instruction that a chip has, the table has the word with all operand bits 0, with all
of them 1, with one field of 4 bits at its largest value, two random ones, and those
with the smallest and the largest value of each number. A special or user register is a
part of the name and has only the first two words. Then the table has a word of each
instruction that only another chip has, and words without an instruction, all with the
text `?`. `DOCUMENTED` and the library of the chip name the instructions that the
script has to find.

The digests cover more words with fewer bytes: FNV-1a hashes of the rows of 2048 words
spread over all encodings, and of 100 rows of the table with each of their bits but the
first four changed, which includes the bits that an instruction requires to be 0. The
first four bits give the length. Only objdump reads these words.

Where the text of the table differs from objdump, a rule below says why:

- An encoding without an instruction is `.byte` for the ESP32-S2 and ESP32-S3. For
  the ESP8266 and the ESP32, objdump shows the first instruction of their lists,
  `excw` and `lsi`, with the wrong bytes. All of them are `?`.
- The list of the ESP8266 has no operands for `rer` and `wer` and no names for the
  special registers 176 and 208. The table has the text of the ESP32.
- objdump writes the value of a literal behind the address of `l32r`. A literal can be
  256 KiB in front of its instruction, and a decoder gets only the bytes near it.
- Operands have no space after the comma, as in every plugin.

The length of a word without an instruction comes from its first four bits, as
XCHAL_OP0_FORMAT_LENGTHS in tie.h of ESP-IDF says.
"""

import argparse
import collections
import concurrent.futures
import importlib.metadata
import itertools
import os
import pathlib
import random
import re
import subprocess
import tempfile

import capstone

BASE = 0x400D0000
CHIPS = ["esp8266", "esp32", "esp32s2", "esp32s3"]
# The words of 4 bytes that objdump gets to find the instructions, and the chance to
# miss one is small: the rarest ones have 32 of 2**19 encodings.
WIDE_SAMPLES = 1 << 20
WORDS_PER_DIGEST = 2048
DIGESTS = 32
ROWS_PER_DIGEST = 100
# The distance of the words that objdump gets one by one, and the shorter one for words
# of up to 3 bytes. An address at a multiple of it ends in one of these digits.
ROOM = 16
SHORT_ROOM = 8
LAST_DIGITS = {16: "0", 8: "08"}

# The instructions of the manual by option, for the options that a chip has.
BASE_ISA = """abs add addi addmi addx2 addx4 addx8 and ball bany bbc bbci bbs bbsi beq beqi
    beqz bge bgei bgeu bgeui bgez blt blti bltu bltui bltz bnall bne bnei bnez bnone break
    call0 callx0 dsync esync excw extui extw ill isync j jx l16si l16ui l32i l32r l8ui memw
    moveqz movgez movi movltz movnez neg nop nsa nsau or ret rfde rfe rfi rsil rsync s16i s32i
    s8i simcall sll slli sra srai src srl srli ssa8b ssa8l ssai ssl ssr sub subx2 subx4 subx8
    syscall waiti xor rfdd rfdo rer wer mul16s mul16u mull idtlb iitlb pdtlb pitlb rdtlb0
    rdtlb1 ritlb0 ritlb1 wdtlb witlb add.n addi.n beqz.n bnez.n break.n ill.n l32i.n mov.n
    movi.n nop.n ret.n s32i.n""".split()
WINDOWED = "call4 call8 call12 callx4 callx8 callx12 entry l32e movsp retw retw.n rfwo rfwu rotw s32e"
LX6 = "clamps max maxu min minu sext muluh mulsh quos quou rems remu l32ai s32ri lddr32.p sddr32.p s32nb"
BOOLEAN = "all4 all8 andb andbc any4 any8 bf bt movf movt orb orbc xorb"
LOOP = "loop loopgtz loopnez"
FLOAT = """abs.s add.s addexp.s addexpm.s ceil.s const.s div0.s divn.s float.s floor.s lsi lsip
    lsx lsxp madd.s maddn.s mkdadj.s mksadj.s mov.s moveqz.s movf.s movgez.s movltz.s movnez.s
    movt.s msub.s mul.s neg.s nexp01.s oeq.s ole.s olt.s recip0.s rfr round.s rsqrt0.s sqrt0.s
    ssi ssip ssx ssxp sub.s trunc.s ueq.s ufloat.s ule.s ult.s un.s utrunc.s wfr"""
HALVES = "ll hl lh hh".split()
MAC16 = ["ldinc", "lddec"] + [f"umul.aa.{half}" for half in HALVES] + [
    f"{operation}.{factors}.{half}"
    for operation in ("mul", "mula", "muls") for factors in ("aa", "ad", "da", "dd")
    for half in HALVES] + [
    f"mula.{factors}.{half}.{load}"
    for factors in ("da", "dd") for half in HALVES for load in ("ldinc", "lddec")]
WITH_COPROCESSORS = [*BOOLEAN.split(), *LOOP.split(), *FLOAT.split(), *MAC16, "s32c1i"]
# What Espressif added. The vector instructions, `ee.`, come from the library.
ESP32 = """clrb_expstate setb_expstate read_impwire wrmsk_expstate f64addc f64cmph f64cmpl
    f64iter f64norm f64rnd f64sexp f64sig f64subc rf64r wf64r""".split()
ESP32S2 = "clr_bit_gpio_out set_bit_gpio_out wr_mask_gpio_out get_gpio_in".split()
ESP32S3 = "ld.qr mv.qr st.qr".split()
DOCUMENTED = {
    "esp8266": BASE_ISA,
    "esp32": [*BASE_ISA, *WINDOWED.split(), *LX6.split(), *WITH_COPROCESSORS, *ESP32],
    "esp32s2": [*BASE_ISA, *WINDOWED.split(), *LX6.split(), "salt", "saltu", *ESP32S2],
    "esp32s3": [*BASE_ISA, *WINDOWED.split(), *LX6.split(), *WITH_COPROCESSORS, "salt", "saltu",
                *ESP32S3],
}

# The instructions whose last operand is an address.
WITH_TARGET = re.compile(r"l32r|j|call\d+|b(?!reak).*|loop.*")

# What Capstone 6.0.0 does not know, besides registers. Of `nop` it is only the form of
# 4 bytes.
NOT_IN_CAPSTONE = set("""break.n beqz.n bnez.n idtlb iitlb l32ai ld.qr lddr32.p nop nop.n
    pdtlb pitlb rdtlb0 rdtlb1 rfdd rfdo ritlb0 ritlb1 s32nb s32ri salt saltu sddr32.p ssa8b
    st.qr clrb_expstate read_impwire setb_expstate wrmsk_expstate f64addc f64cmph f64cmpl
    f64iter f64norm f64rnd f64sexp f64sig f64subc rf64r wf64r""".split())


def length(word, chip):
    """The bytes of an encoding by its first four bits."""
    kind = word & 15
    return 3 if kind < 8 else 2 if kind < 14 else 4 if chip == "esp32s3" else 3


def pad(code, room):
    """`code` and NOP.N up to `room` bytes. A word without an instruction is one `.byte`
    for objdump, and an instruction that starts inside the word can take some of the
    padding. From any byte of it objdump finds the next word again: F0 3D F0 is SUBX8."""
    rest = room - len(code)
    return code + (b"\xf0" if rest % 2 else b"") + b"\x3d\xf0" * (rest // 2)


class Objdump:
    def __init__(self, toolchain):
        self.program = toolchain / "bin/xtensa-esp-elf-objdump"
        self.library = toolchain / "lib"

    def run(self, chip, *arguments):
        environment = dict(os.environ, XTENSA_GNU_CONFIG=str(self.library / f"xtensa_{chip}.so"))
        return subprocess.run([self.program, *arguments], env=environment, check=True,
                              capture_output=True, text=True).stdout

    def vector_names(self, chip):
        """The names of the vector instructions in the library of a chip."""
        library = (self.library / f"xtensa_{chip}.so").read_bytes()
        return {name.decode() for name in re.findall(rb"(?<=\0)ee\.[a-z0-9_.]+(?=\0)", library)}

    def version(self):
        return self.run(CHIPS[0], "--version").splitlines()[0]

    def listing(self, chip, data, base, room=None):
        """The address, the bytes and the text of each line, or of those at a multiple
        of `room`."""
        with tempfile.NamedTemporaryFile(suffix=".bin") as file:
            file.write(data)
            file.flush()
            output = self.run(chip, "-D", "-z", "-b", "binary", "-m", "xtensa",
                              f"--adjust-vma={base:#x}", file.name)
        digits = LAST_DIGITS.get(room, "0123456789abcdef")
        for line in output.splitlines():
            address, _, rest = line.partition(":\t")
            if not rest or address[-1] not in digits:
                continue
            code, _, text = rest.partition("\t")
            yield int(address, 16), code.replace(" ", ""), text.strip().replace("\t", " ")

    def words(self, chip, codes, room=ROOM):
        """The text of each code, or None without an instruction. The code number n is
        at `BASE` + `room` * n."""
        if not codes:
            return []
        rows = []
        data = b"".join(pad(code, room) for code in codes)
        listing = self.listing(chip, data, BASE, room)
        for index, (code, (address, found, text)) in enumerate(zip(codes, listing, strict=True)):
            text = clean(chip, found, text)
            if address != BASE + room * index or text and found != code.hex():
                raise SystemExit(f"{chip}: objdump lost its place at {address:x}")
            rows.append(text)
        if chip != "esp8266":
            return rows
        # The names that the list of the ESP8266 lacks.
        incomplete = re.compile(r"(rer|wer|[rw]sr\.(176|208))\b")
        at = [index for index, text in enumerate(rows) if text and incomplete.match(text)]
        for index, text in zip(at, self.words("esp32", [codes[index] for index in at])):
            rows[index] = text
        return rows


def clean(chip, found, text):
    """The text of the table, or None for an encoding without an instruction."""
    name = text.split(" ")[0]
    if name == ".byte":
        return None
    if chip == "esp8266" and name == "excw" and found != "802000":
        return None
    # LSI has 3 in the first four bits and 0 in the field r.
    if chip == "esp32" and name == "lsi" and (found[1] != "3" or found[2] != "0"):
        return None
    return re.sub(r" \(0x[0-9a-f]+\)$", "", text).replace(", ", ",")


def every_word(chip, objdump, kind):
    """The instructions with `kind` in the first four bits: the bits that all their
    words have, and those that any has."""
    size = length(kind, chip)
    codes = [(high << 4 | kind).to_bytes(size, "little") for high in range(1 << 8 * size - 4)]
    return seen(objdump, chip, codes, SHORT_ROOM)


def seen(objdump, chip, codes, room=ROOM):
    found = {}
    for code, text in zip(codes, objdump.words(chip, codes, room)):
        if text:
            word = int.from_bytes(code, "little")
            key = text.split(" ")[0], len(code)
            always, ever = found.get(key, (word, word))
            found[key] = always & word, ever | word
    return found


def survey(objdump, chip, part):
    """The part of the encodings that one process looks at: a value of the first four
    bits."""
    if length(part, chip) < 4:
        return every_word(chip, objdump, part)
    choose = random.Random(part)
    codes = [(choose.getrandbits(28) << 4 | part).to_bytes(4, "little")
             for _ in range(WIDE_SAMPLES)]
    return seen(objdump, chip, codes)


def merge(parts):
    found = {}
    for part in parts:
        for key, (always, ever) in part.items():
            known = found.get(key, (always, ever))
            found[key] = known[0] & always, known[1] | ever
    return found


def complete(objdump, chip, found):
    """Random words can miss an instruction with few encodings, such as the NOP of 4
    bytes. So look at the words next to the known instructions until nothing is new."""
    while True:
        words = {word ^ 1 << bit for (_, size), ends in found.items() if size == 4
                 for word in ends for bit in range(4, 32)}
        codes = [word.to_bytes(4, "little") for word in sorted(words)]
        more = merge([found, seen(objdump, chip, codes)])
        if more.keys() == found.keys():
            return more
        found = more


def corners(objdump, chip, found, choose):
    """For each instruction, words that try the ends of its operands."""
    plain, single = {}, []
    for (name, size), (always, ever) in sorted(found.items()):
        free = ever & ~always
        picked = [0, free]
        # A special or user register is part of the name, and there are many of them.
        if not re.match(r"[rwx]sr\.|[rw]ur\.", name):
            picked += [free & 15 << low for low in range(0, 8 * size, 4)]
            picked += [choose.getrandbits(8 * size) & free for _ in range(2)]
            # A signed number ends where its highest bit differs from all the others. The
            # smallest one of MOVI.N, from -32 to 95, has the two highest bits.
            bits = [1 << bit for bit in range(8 * size) if free >> bit & 1]
            single += [(name, (always | word).to_bytes(size, "little"))
                       for word in [*bits, *(free & ~bit for bit in bits),
                                    *(a | b for a, b in itertools.combinations(bits, 2))]]
        plain[name, size] = [(always | word).to_bytes(size, "little") for word in picked]
    ends = {}
    for index, ((name, code), text) in enumerate(
            zip(single, objdump.words(chip, [code for _, code in single]))):
        if text and text.split(" ")[0] == name:
            values = operands(text)[1]
            if WITH_TARGET.fullmatch(name):
                values[-1] -= BASE + ROOM * index
            for place, value in enumerate(values):
                if isinstance(value, int):
                    signed = (value + (1 << 31) & 0xFFFFFFFF) - (1 << 31)
                    of_place = ends.setdefault((name, len(code)), {}).setdefault(place, [])
                    of_place.append((signed, code))
    codes = []
    for key, picked in plain.items():
        for values in ends.get(key, {}).values():
            picked += [min(values)[1], max(values)[1]]
        codes += dict.fromkeys(picked)
    return codes


def number(text):
    try:
        return int(text, 0) & 0xFFFFFFFF
    except ValueError:
        return text


def operands(text):
    name, _, rest = text.partition(" ")
    return name, [number(part.strip()) for part in rest.split(",")] if rest else []


def capstone_for(chip):
    return capstone.Cs(capstone.CS_ARCH_XTENSA,
                       getattr(capstone, f"CS_MODE_XTENSA_{chip.upper()}"))


def compare_missing(objdump, chip, missing):
    """Capstone also reads instructions of options that the chip lacks. Every word that
    it reads here has to be an instruction of another chip."""
    elsewhere = set()
    for other in CHIPS:
        codes = [code for code in missing if length(code[0], other) == len(code)]
        elsewhere |= {code for code, text in zip(codes, objdump.words(other, codes)) if text}
    engine = capstone_for(chip)
    read = 0
    for code in missing:
        found = next(engine.disasm(code, BASE), None)
        if found is not None and found.size == len(code):
            if code not in elsewhere:
                raise SystemExit(f"{chip} {code.hex()}: only Capstone reads {found.mnemonic}")
            read += 1
    return read


def compare(chip, rows):
    """Let Capstone read the instructions too. Returns how many it read and the names that
    it does not know."""
    engine = capstone_for(chip)
    unknown = collections.Counter()
    checked = 0
    for address, code, text in rows:
        name, expected = operands(text)
        other = next(engine.disasm(code, address), None)
        if other is None or other.size != len(code):
            # It reads a return only with 0 in the field s, which the return does not use.
            if name not in ("ret", "ret.n", "retw", "retw.n") or not code[1] & 15:
                unknown[name] += 1
            continue
        # Capstone 6.0.0 reads 2C F? as BREAK.N, whose first byte is 2D, and words of
        # the ESP32-S3 as the GPIO instructions that only the ESP32-S2 has.
        if (name, other.mnemonic) == ("movi.n", "break.n") or (
                chip == "esp32s3" and re.fullmatch(r"\w+_gpio_(out|in)", other.mnemonic)):
            continue
        found, values = operands(f"{other.mnemonic} {other.op_str}".strip())
        # It writes nothing for a shift by 32.
        if name == "slli" and values[-1] == "":
            values[-1] = 32
        # A special or user register is the end of the name, or an operand of its own.
        if match := re.fullmatch(r"([rwx]sr|[rw]ur)\.(.*)", name):
            name, expected = match[1], [expected[0], match[2]]
        if match := re.fullmatch(r"([rwx]sr|[rw]ur)\.(.*)", found):
            found, values = match[1], [values[0], match[2]]
        if name in ("any4", "all4", "any8", "all8"):
            # Capstone writes the first register of the group, or the one in the
            # field, and objdump all of them.
            expected[1] = values[1] if values[1] in expected[1].split(":") else expected[1]
        if values and isinstance(values[-1], str) and values[-1].startswith(". "):
            # A distance: from the word of a call, and from the address of a branch.
            # The one of `l32r` is the address itself.
            distance = int(values[-1][2:], 0)
            start = 0 if name == "l32r" else address & ~3 if name.startswith("call") else address
            values[-1] = (start + distance) & 0xFFFFFFFF
        # Capstone has room for 31 characters.
        if (name[:31], expected) != (found, values):
            raise SystemExit(f"{chip} {code.hex()}: objdump {text!r}, "
                             f"Capstone {other.mnemonic} {other.op_str!r}")
        checked += 1
    return checked, unknown


def table(objdump, chip, found, everywhere, choose):
    """The rows of a chip: the code and the text, or `?`."""
    codes = corners(objdump, chip, found, choose)
    rows = []
    address = BASE
    listing = objdump.listing(chip, b"".join(codes), BASE)
    for code, (at, text_bytes, text) in zip(codes, listing, strict=True):
        text = clean(chip, text_bytes, text)
        if at != address or text_bytes != code.hex() or text is None:
            raise SystemExit(f"{chip}: objdump lost its place at {at:x}: {code.hex()}")
        rows.append((address, code, text))
        address += len(code)
    if chip == "esp8266":
        for index, (at, code, text) in enumerate(rows):
            if re.match(r"(rer|wer|[rw]sr\.(176|208))\b", text):
                rows[index] = at, code, objdump.words("esp32", [code])[0]
    checked, unknown = compare(chip, rows)
    # What only another chip has, and a few words that no chip has.
    others = [(always & 0xFFFFFF).to_bytes(3, "little") if size == 4 else
              always.to_bytes(size, "little")
              for (name, size), (always, _) in sorted(everywhere.items())
              if (name, size) not in found]
    while len(others) < 400:
        word = choose.getrandbits(32)
        others.append((word & (1 << 8 * length(word, chip)) - 1).to_bytes(
            length(word, chip), "little"))
    missing = [code for code, text in zip(others, objdump.words(chip, others)) if text is None]
    return rows, missing, checked, compare_missing(objdump, chip, missing), unknown


def digest_codes(chip):
    """Words spread over all encodings, each with its length."""
    for index in range(DIGESTS * WORDS_PER_DIGEST):
        word = index * 0x9E3779B1 + 0x1234567 & 0xFFFFFFFF
        yield (word & (1 << 8 * length(word, chip)) - 1).to_bytes(length(word, chip), "little")


def changed_codes(rows):
    """Each instruction of the table with each of its bits changed. The first four bits
    decide the length, so they stay."""
    for _, code, _ in rows:
        word = int.from_bytes(code, "little")
        for bit in range(4, 8 * len(code)):
            yield (word ^ 1 << bit).to_bytes(len(code), "little")


def digests(objdump, chip, codes, sizes):
    """The hash of each block. `sizes` has the number of codes in each one."""
    texts = iter(zip(codes, objdump.words(chip, codes), strict=True))
    hashes = []
    for size in sizes:
        value = 0xCBF29CE484222325
        for code, text in itertools.islice(texts, size):
            for byte in f"{len(code)}|{text or '?'}\n".encode():
                value = (value ^ byte) * 0x100000001B3 & 0xFFFFFFFFFFFFFFFF
        hashes.append(value)
    return hashes


def word_digests(objdump, chip):
    return digests(objdump, chip, list(digest_codes(chip)), [WORDS_PER_DIGEST] * DIGESTS)


def bit_digests(objdump, chip, rows):
    blocks = [rows[at:at + ROWS_PER_DIGEST] for at in range(0, len(rows), ROWS_PER_DIGEST)]
    codes = [list(changed_codes(block)) for block in blocks]
    return digests(objdump, chip, sum(codes, []), map(len, codes))


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--toolchain", required=True, type=pathlib.Path)
    parser.add_argument("--table", required=True, type=pathlib.Path)
    parser.add_argument("--digests", required=True, type=pathlib.Path)
    arguments = parser.parse_args()
    objdump = Objdump(arguments.toolchain.resolve())
    script = "# scripts/generate_xtensa_vectors.py"
    checker = f"checked with Capstone {importlib.metadata.version('capstone')}"
    with concurrent.futures.ProcessPoolExecutor() as pool:
        found = {chip: [pool.submit(survey, objdump, chip, part) for part in range(16)]
                 for chip in CHIPS}
        words = {chip: pool.submit(word_digests, objdump, chip) for chip in CHIPS}
        found = {chip: complete(objdump, chip, merge(job.result() for job in jobs))
                 for chip, jobs in found.items()}
        everywhere = {key: value for chip in CHIPS for key, value in found[chip].items()}
        tables = {}
        for chip in CHIPS:
            names = {name for name, _ in found[chip]}
            if lost := {*DOCUMENTED[chip], *objdump.vector_names(chip)} - names:
                raise SystemExit(f"{chip}: no encoding of {sorted(lost)}")
            tables[chip] = pool.submit(table, objdump, chip, found[chip], everywhere,
                                       random.Random(chip))
        tables = {chip: job.result() for chip, job in tables.items()}
        bits = {chip: pool.submit(bit_digests, objdump, chip, rows)
                for chip, (rows, *_) in tables.items()}
        words, bits = ({chip: job.result() for chip, job in jobs.items()} for jobs in (words, bits))
    unknown = collections.Counter()
    for chip, (rows, missing, checked, read, other) in tables.items():
        unknown += other
        print(f"{chip}: {len({name for name, _ in found[chip]})} names, {len(rows)} instructions, "
              f"{checked} of them checked with Capstone, {len(missing)} words without an "
              f"instruction, {read} of them instructions of another chip for Capstone")
    only = {name for name in unknown if not re.match(r"([rwx]sr|[rw]ur)\.", name)}
    if only != NOT_IN_CAPSTONE:
        raise SystemExit(f"Capstone knows other instructions now: {sorted(only ^ NOT_IN_CAPSTONE)}")
    lines = [f"# {objdump.version()}, {checker}",
             f"{script}; the first address of a profile is {BASE:#x}",
             "# profile\tbytes\ttext, or ? for an encoding without an instruction"]
    for chip, (rows, missing, *_) in tables.items():
        lines += [f"{chip}\t{code.hex()}\t{text}" for _, code, text in rows]
        lines += [f"{chip}\t{code.hex()}\t?" for code in missing]
    arguments.table.write_text("\n".join(lines) + "\n")
    lines = [f"# {objdump.version()}", script,
             f"# profile\t`words` for {WORDS_PER_DIGEST} words over all encodings, or `bits` "
             f"for {ROWS_PER_DIGEST} rows of the table with each bit changed\tblock\tFNV-1a"]
    for chip in CHIPS:
        for kind, hashes in (("words", words[chip]), ("bits", bits[chip])):
            lines += [f"{chip}\t{kind}\t{block}\t{value:016x}"
                      for block, value in enumerate(hashes)]
    arguments.digests.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
