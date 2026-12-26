#!/usr/bin/env python3
"""Generate known-answer vectors for the pic plugin.

    scripts/generate_pic_vectors.py --gpdasm gpdasm \\
        --table tests/fixtures/pic-decode.tsv \\
        --digests tests/fixtures/pic-digests.tsv

The mnemonics and operands come from gpdasm of gputils 1.4.0 and not from the
hiewbie decoder. This script writes the words into Intel HEX, reads the listing
of gpdasm and turns each line into the text of hiewbie. Where gpdasm differs
from the instruction set summaries of the Microchip data sheets, the rules below
follow the sheets, whose numbers are in brackets:

- CLRW: the mid-range sheet has `00 0001 0xxx xxxx` [DS39582C, table 15-2] and
  the enhanced one `00 0001 0000 00xx` [DS41364E, table 29-3]. gpdasm knows only
  the word 0103h.
- The second word of a PIC18 instruction executes as NOP on its own, so a lone
  `1111 xxxx xxxx xxxx` is NOP [DS39631E, table 24-2]. gpdasm shows it as data.
- No sheet has HALT, which gpdasm shows for 0061h of the mid-range parts and
  0001h of PIC18, nor TRAP and TRET, which it shows for 00E0h and 00E1h.
- The mid-range sheet gives NOP `00 0000 0xx0 0000` [DS39582C], the enhanced ones
  0000h only [DS41364E, DS40001866A], and gpdasm also shows nop for 0040h and
  0060h of the enhanced parts.
- TRIS takes the registers 5, 6 and 7 of an enhanced part [DS41364E], and 5 to 9
  of a baseline part: the PIC16F59 has the ports D and E at 08h and 09h, and its
  sheet has `f = 5, 6, 7, 8 or 9` [DS41213D, section 9]. gpdasm shows the words
  0008h and 0009h as data and also knows TRIS of the registers 0 to 4. The sheet
  of the PIC16F877A does not have TRIS or OPTION any more.
- The baseline words come from the PIC16F527, which adds MOVLB, RETURN and
  RETFIE to the other baseline parts [DS40001652D, table 13-2]. The PIC16F570
  has them too [DS40001684F].
- Enhanced parts with 64 banks, such as the PIC16F15376, have MOVLB with 6 bits
  at 0140h to 017Fh. The sheet confirms the 6 bits, and its table prints the
  opcode without some of its digits [DS40001866A, table 36-3; the same in
  DS40002195A]. `gpdasm -p p16f15376` of gputils 1.5.2 gives the words. gputils
  1.4.0 has no such part.
- LFSR has the pointers FSR0 to FSR2 [DS39631E, section 24.1.1].
- The pointer 3 of ADDFSR and SUBFSR is ADDULNK and SUBULNK [DS39631E, table
  24-3].
- In the extended set, an operand with the access bank below 60h counts from
  FSR2. gpdasm shows the register, and the sheet writes `[k]` without a bank
  [DS39631E, sections 5.5.3 and 24.2.2].
- GOTO and CALL of one word stay in the page of the current instruction, which
  STATUS<6:5> (baseline) [DS41213D] or PCLATH<4:3> (mid-range) [DS39582C] selects
  at run time. The text marks this with `;STATUS` or `;PCLATH`.
- A target is in words, and a relative one wraps at the end of the program
  memory that the decoder has: 32 Kwords for PIC16 and 1 Mword for PIC18.

The table has each instruction with its smallest, a middle and its largest
operand, and the encodings without an instruction. The digests cover every word
of each profile: one FNV-1a hash of the rows of 256 words.
"""

import argparse
import pathlib
import re
import subprocess
import tempfile

PIC16_WORDS = 1 << 15
PIC18_WORDS = 1 << 20
# The address of every word in the digests, so that the pages and the relative
# targets count from somewhere else than zero.
ADDRESS = {"midrange": 0x1A80, "baseline": 0x1A80, "enhanced": 0x1A80,
           "pic18": 0x12340, "pic18x": 0x12340}
# The second word behind every PIC18 word in the digests. Its bits fit the
# second word of every instruction, and its GOTO target is inside the part.
SECOND = 0xF012
PROCESSORS = {"baseline": "p16f527", "midrange": "p16f877a", "enhanced": "p16f1937",
              "pic18": "p18f4520", "pic18x": "p18f4520"}
# Words of program memory of the part that gpdasm lists a chunk on.
CHUNK = {"baseline": 0x400, "midrange": 0x2000, "enhanced": 0x2000,
         "pic18": 0x4000, "pic18x": 0x4000}
WIDTH = {"baseline": 0xFFF, "midrange": 0x3FFF, "enhanced": 0x3FFF,
         "pic18": 0xFFFF, "pic18x": 0xFFFF}

FILE_OPS = {"addwf", "andwf", "comf", "decf", "decfsz", "incf", "incfsz", "iorwf", "movf",
            "rlf", "rrf", "subwf", "swapf", "xorwf", "lslf", "lsrf", "asrf", "addwfc", "subwfb"}
BIT_OPS = {"bcf", "bsf", "btfsc", "btfss"}
LITERAL_OPS = {"movlw", "retlw", "iorlw", "andlw", "xorlw", "sublw", "addlw", "movlb", "movlp"}
PLAIN_OPS = {"nop", "return", "retfie", "callw", "brw", "reset", "option", "sleep", "clrwdt",
             "clrw"}
SKIPS = {"decfsz", "incfsz", "btfsc", "btfss"}
PIC18_FILE_DEST = {"addwf", "addwfc", "andwf", "comf", "decf", "decfsz", "dcfsnz", "incf",
                   "incfsz", "infsnz", "iorwf", "movf", "rlcf", "rlncf", "rrcf", "rrncf",
                   "subfwb", "subwf", "subwfb", "swapf", "xorwf"}
PIC18_FILE_ONLY = {"clrf", "cpfseq", "cpfsgt", "cpfslt", "movwf", "mulwf", "negf", "setf",
                   "tstfsz"}
PIC18_BITS = {"bcf", "bsf", "btfsc", "btfss", "btg"}
PIC18_SKIPS = {"cpfseq", "cpfsgt", "cpfslt", "decfsz", "dcfsnz", "incfsz", "infsnz", "tstfsz",
               "btfsc", "btfss"}
PIC18_LITERALS = {"addlw", "andlw", "iorlw", "movlw", "mullw", "retlw", "sublw", "xorlw", "movlb",
                  "pushl"}
PIC18_PLAIN = {"nop", "sleep", "clrwdt", "push", "pop", "daw", "reset", "callw", "tblrd*",
               "tblrd*+", "tblrd*-", "tblrd+*", "tblwt*", "tblwt*+", "tblwt*-", "tblwt+*"}
CONDITIONALS = {"bz", "bnz", "bc", "bnc", "bov", "bnov", "bn", "bnn"}


def number(value):
    """A number as the data sheets write it."""
    if value < 10:
        return str(value)
    text = f"{value:X}h"
    return "0" + text if text[0].isalpha() else text


def signed_text(value):
    return "-" + number(-value) if value < 0 else number(value)


def hex_record(address, data, kind=0):
    body = bytes([len(data), address >> 8 & 255, address & 255, kind]) + data
    return ":" + (body + bytes([-sum(body) & 255])).hex().upper()


def hex_file(words):
    data = b"".join(word.to_bytes(2, "little") for word in words)
    lines = []
    upper = None
    for at in range(0, len(data), 16):
        if at >> 16 != upper:
            upper = at >> 16
            lines.append(hex_record(0, upper.to_bytes(2, "big"), 4))
        lines.append(hex_record(at & 0xFFFF, data[at:at + 16]))
    lines.append(":00000001FF")
    return "\n".join(lines) + "\n"


def listing(gpdasm, profile, words):
    """The mnemonic and operands that gpdasm shows at each word address."""
    command = [gpdasm, "-p", PROCESSORS[profile]]
    if profile == "pic18x":
        command.append("-y")
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "code.hex")
        path.write_text(hex_file(words))
        output = subprocess.run([*command, str(path)], check=True, capture_output=True,
                                text=True).stdout
    scale = 2 if profile.startswith("pic18") else 1
    found = {}
    for line in output.splitlines():
        row = re.match(r"([0-9a-f]+):\s+[0-9a-f]{3,4}(?:\s+(\S+)\s*(.*?))?\s*(?:;.*)?$", line)
        if row and row[2]:
            found[int(row[1], 16) // scale] = row[2], row[3]
    return found


def lookup(gpdasm, profile, slots):
    """The gpdasm row of the first word of each slot of one or two words."""
    size = max(len(slot) for slot in slots)
    per_chunk = CHUNK[profile] // size
    rows = []
    for start in range(0, len(slots), per_chunk):
        chunk = slots[start:start + per_chunk]
        words = [word for slot in chunk for word in slot + [0] * (size - len(slot))]
        found = listing(gpdasm, profile, words)
        rows += [(found.get(index * size), index * size) for index in range(len(chunk))]
    return rows


def parse(operand):
    """A number of gpdasm: `0x12`, `.12` or `-.12`."""
    sign = -1 if operand.startswith("-") else 1
    text = operand.lstrip("-")
    return sign * (int(text[1:]) if text.startswith(".") else int(text, 0))


class Row:
    """One row of hiewbie: its words, the text and the targets."""

    def __init__(self, length, text=None, targets=()):
        self.length = length
        self.text = text
        self.targets = list(targets)

    def digest_line(self):
        if self.text is None:
            return f"{self.length * 2}|?"
        targets = ",".join(f"{kind}:{address}" for kind, address in self.targets)
        return f"{self.length * 2}|{self.text}|{targets}"


UNKNOWN = Row(1)


def pic16_row(profile, word, found, listed_at, address):
    """A row of a 12-bit or 14-bit profile from the gpdasm row."""
    if word > WIDTH[profile]:
        return UNKNOWN
    if profile == "midrange" and 0x100 <= word <= 0x17F:
        return Row(1, "CLRW")
    if profile == "enhanced" and 0x100 <= word <= 0x103:
        return Row(1, "CLRW")
    if profile == "enhanced" and 0x140 <= word <= 0x17F:
        return Row(1, f"MOVLB {number(word & 0x3F)}")
    if profile == "baseline" and word in {0x008, 0x009}:
        return Row(1, f"TRIS {word}")
    # The enhanced sheets give NOP the word 0000h only.
    if profile == "enhanced" and word in {0x0040, 0x0060}:
        return UNKNOWN
    if found is None:
        return UNKNOWN
    mnemonic, operands = found
    name = mnemonic.upper()
    values = [part.strip() for part in operands.split(",")] if operands else []
    skip = ("branch", (address + 2) % PIC16_WORDS)
    # No sheet has HALT, which gpdasm shows for 0061h of the mid-range parts.
    if mnemonic in {"dw", "halt"}:
        return UNKNOWN
    if mnemonic == "tris":
        register = word & 7
        return Row(1, f"TRIS {register}") if register >= 5 else UNKNOWN
    if mnemonic in PLAIN_OPS:
        return Row(1, name)
    if mnemonic in {"movwf", "clrf"}:
        return Row(1, f"{name} {number(parse(values[0]))}")
    if mnemonic in FILE_OPS:
        destination = "F" if parse(values[1]) else "W"
        text = f"{name} {number(parse(values[0]))},{destination}"
        return Row(1, text, [skip] if mnemonic in SKIPS else [])
    if mnemonic in BIT_OPS:
        text = f"{name} {number(parse(values[0]))},{parse(values[1])}"
        return Row(1, text, [skip] if mnemonic in SKIPS else [])
    if mnemonic in LITERAL_OPS:
        return Row(1, f"{name} {number(parse(values[0]))}")
    if mnemonic in {"call", "goto"}:
        page = 0x1FF if profile == "baseline" else 0x7FF
        target = address & ~page | parse(values[0])
        mark = "STATUS" if profile == "baseline" else "PCLATH"
        kind = "call" if mnemonic == "call" else "jump"
        return Row(1, f"{name} {number(target)} ;{mark}", [(kind, target)])
    if mnemonic == "bra":
        offset = (parse(values[0]) - listed_at - 1 + 0x1000) % 0x2000 - 0x1000
        target = (address + 1 + offset) % PIC16_WORDS
        return Row(1, f"BRA {number(target)}", [("jump", target)])
    if mnemonic == "addfsr":
        pointer = {"4": "FSR0", "6": "FSR1"}[values[0]]
        return Row(1, f"ADDFSR {pointer},{signed_text(parse(values[1]))}")
    if mnemonic in {"moviw", "movwi"}:
        operand = values[0]
        indexed = re.fullmatch(r"(-?\.\d+)\[(\d)\]", operand)
        if indexed:
            return Row(1, f"{name} {signed_text(parse(indexed[1]))}[FSR{indexed[2]}]")
        parts = re.fullmatch(r"(\+\+|--)?(0x\d|\d)(\+\+|--)?", operand)
        pointer = int(parts[2], 0)
        return Row(1, f"{name} {parts[1] or ''}FSR{pointer}{parts[3] or ''}")
    raise ValueError(f"{profile} {word:04x}: {mnemonic} {operands}")


def two_words(profile, word):
    """The first words of the PIC18 instructions of two words."""
    if 0xC000 <= word <= 0xCFFF or word >> 8 in {0xEC, 0xED, 0xEF}:
        return True
    if word >> 8 == 0xEE:
        return word & 0xFF < 0x30
    return profile == "pic18x" and word >> 8 == 0xEB


def completes(first, second):
    return second >> 8 == 0xF0 if first >> 8 == 0xEE else second >> 12 == 0xF


def pic18_row(profile, word, second, found, listed_at, address, next_words):
    """A PIC18 row. `second` is the word behind `word`, and `next_words` are the
    two behind it, which a skip looks at."""
    if two_words(profile, word) and (second is None or not completes(word, second)):
        return UNKNOWN
    if word >= 0xF000:
        return Row(1, "NOP")
    if word == 0x0001 or found is None:
        return UNKNOWN
    mnemonic, operands = found
    name = mnemonic.upper()
    values = [part.strip() for part in operands.split(",")] if operands else []
    # No sheet has TRAP, which gpdasm shows for 00E0h and its like.
    if mnemonic in {"dw", "halt", "trap", "tret"}:
        return UNKNOWN

    long = (len(next_words) == 2 and two_words(profile, next_words[0])
            and completes(next_words[0], next_words[1]))
    skip = ("branch", (address + (3 if long else 2)) % PIC18_WORDS)

    def operand(file, access):
        file, access = parse(file), parse(access)
        if profile == "pic18x" and access == 0 and file < 0x60:
            return f"[{number(file)}]", ""
        return number(file), ",BANKED" if access else ",ACCESS"

    if mnemonic in PIC18_FILE_DEST:
        register, bank = operand(values[0], values[2])
        destination = "F" if parse(values[1]) else "W"
        return Row(1, f"{name} {register},{destination}{bank}",
                   [skip] if mnemonic in PIC18_SKIPS else [])
    if mnemonic in PIC18_FILE_ONLY:
        register, bank = operand(values[0], values[1])
        return Row(1, f"{name} {register}{bank}", [skip] if mnemonic in PIC18_SKIPS else [])
    if mnemonic in PIC18_BITS:
        register, bank = operand(values[0], values[2])
        return Row(1, f"{name} {register},{parse(values[1])}{bank}",
                   [skip] if mnemonic in PIC18_SKIPS else [])
    if mnemonic in PIC18_PLAIN:
        return Row(1, name)
    if mnemonic in PIC18_LITERALS:
        return Row(1, f"{name} {number(parse(values[0]))}")
    if mnemonic in {"retfie", "return"}:
        return Row(1, f"{name} FAST" if parse(values[0]) else name)
    if mnemonic == "movff":
        return Row(2, f"MOVFF {number(parse(values[0]))},{number(parse(values[1]))}")
    if mnemonic == "lfsr":
        pointer = parse(values[0])
        if pointer > 2:
            return UNKNOWN
        return Row(2, f"LFSR FSR{pointer},{number(parse(values[1]))}")
    if mnemonic in {"call", "goto"}:
        target = parse(values[0]) // 2
        text = f"{name} {number(target)}"
        if mnemonic == "call" and parse(values[1]):
            text += ",FAST"
        return Row(2, text, [("call" if mnemonic == "call" else "jump", target)])
    if mnemonic in {"bra", "rcall"} or mnemonic in CONDITIONALS:
        offset = (parse(values[0]) // 2 - listed_at - 1 + 0x2000) % 0x4000 - 0x2000
        target = (address + 1 + offset) % PIC18_WORDS
        kind = {"bra": "jump", "rcall": "call"}.get(mnemonic, "branch")
        return Row(1, f"{name} {number(target)}", [(kind, target)])
    if mnemonic in {"addfsr", "subfsr"}:
        pointer = parse(values[0])
        literal = number(parse(values[1]))
        if pointer == 3:
            return Row(1, f"{name[:3]}ULNK {literal}")
        return Row(1, f"{name} FSR{pointer},{literal}")
    if mnemonic == "movsf":
        return Row(2, f"MOVSF [{number(parse(values[0]))}],{number(parse(values[1]))}")
    if mnemonic == "movss":
        return Row(2, f"MOVSS [{number(parse(values[0]))}],[{number(parse(values[1]))}]")
    raise ValueError(f"{profile} {word:04x}: {mnemonic} {operands}")


def rows_of(gpdasm, profile, slots, addresses):
    """The row of each slot, whose first word is at the given address."""
    if profile.startswith("pic18"):
        seen = lookup(gpdasm, profile, slots)
        rows = []
        for slot, (found, listed_at), address in zip(slots, seen, addresses):
            second = slot[1] if len(slot) > 1 else None
            rows.append(pic18_row(profile, slot[0], second, found, listed_at, address,
                                  slot[1:3]))
        return rows
    wanted = [slot for slot in slots if slot[0] <= WIDTH[profile]]
    seen = iter(lookup(gpdasm, profile, wanted))
    rows = []
    for slot, address in zip(slots, addresses):
        found, listed_at = next(seen) if slot[0] <= WIDTH[profile] else (None, 0)
        if slot[0] <= WIDTH[profile] and found is None:
            raise ValueError(f"{profile} {slot[0]:04x}: gpdasm has no row")
        rows.append(pic16_row(profile, slot[0], found, listed_at, address))
    return rows


def fnv1a(text):
    value = 0xCBF29CE484222325
    for byte in text.encode():
        value = (value ^ byte) * 0x100000001B3 % (1 << 64)
    return value


def digests(gpdasm):
    lines = []
    for profile, address in ADDRESS.items():
        pair = profile.startswith("pic18")
        slots = [[word, SECOND] if pair else [word] for word in range(0x10000)]
        rows = rows_of(gpdasm, profile, slots, [address] * len(slots))
        for block in range(256):
            text = "".join(row.digest_line() + "\n" for row in rows[block * 256:(block + 1) * 256])
            lines.append(f"{public_name(profile)}\t{block:02x}\t{fnv1a(text):016x}")
    return lines


def corners(base, mask, shift=0):
    """The smallest, a middle and the largest value of a field."""
    top = mask
    middle = {0x1F: 0x0C, 0x7F: 0x45, 0xFF: 0x9A, 0x1FF: 0x145, 0x7FF: 0x123,
              7: 3, 3: 1, 1: 1, 0x3F: 0x25, 0xF: 0xA, 0xFFF: 0x123}.get(mask, mask // 2)
    return [base | value << shift for value in (0, middle, top)]


def baseline_words():
    words = [0x000, 0x002, 0x003, 0x004, 0x005, 0x006, 0x007, 0x008, 0x009, 0x040]
    for op in (0x020, 0x060):
        words += corners(op, 0x1F)
    for op in (0x080, 0x0C0, 0x100, 0x140, 0x180, 0x1C0, 0x200, 0x240, 0x280, 0x2C0, 0x300,
               0x340, 0x380, 0x3C0):
        words += corners(op, 0x1F) + corners(op | 0x20, 0x1F)
    for op in (0x400, 0x500, 0x600, 0x700):
        words += corners(op, 0x1F) + corners(op, 7, 5)
    for op in (0x800, 0x900, 0xC00, 0xD00, 0xE00, 0xF00):
        words += corners(op, 0xFF)
    words += corners(0xA00, 0x1FF)
    words += [0x010, 0x013, 0x017, 0x01E, 0x01F]
    # Encodings without an instruction.
    words += [0x001, 0x00A, 0x018, 0x01D, 0x041, 0x05F, 0x1000, 0x2000, 0xFFFF]
    return words


def midrange_words(enhanced):
    words = [0x0000, 0x0008, 0x0009, 0x0062, 0x0063, 0x0064, 0x0065, 0x0066, 0x0067]
    words += [0x0100, 0x0103] + corners(0x0080, 0x7F) + corners(0x0180, 0x7F)
    for op in (0x0200, 0x0300, 0x0400, 0x0500, 0x0600, 0x0700, 0x0800, 0x0900, 0x0A00, 0x0B00,
               0x0C00, 0x0D00, 0x0E00, 0x0F00):
        words += corners(op, 0x7F) + corners(op | 0x80, 0x7F)
    for op in (0x1000, 0x1400, 0x1800, 0x1C00):
        words += corners(op, 0x7F) + corners(op, 7, 7)
    words += corners(0x2000, 0x7FF) + corners(0x2800, 0x7FF)
    if enhanced:
        words += [0x0001, 0x000A, 0x000B] + list(range(0x0010, 0x0020))
        words += [0x0020, 0x002A, 0x003F]
        words += corners(0x0140, 0x3F)
        for op in (0x3000, 0x3400, 0x3800, 0x3900, 0x3A00, 0x3C00, 0x3E00):
            words += corners(op, 0xFF)
        for op in (0x3500, 0x3600, 0x3700, 0x3B00, 0x3D00):
            words += corners(op, 0x7F) + corners(op | 0x80, 0x7F)
        words += corners(0x3100, 0x3F) + corners(0x3140, 0x3F) + corners(0x3180, 0x7F)
        words += [0x3200, 0x32FF, 0x3300, 0x33FF, 0x3245]
        words += corners(0x3F00, 0x3F) + corners(0x3F40, 0x3F)
        words += corners(0x3F80, 0x3F) + corners(0x3FC0, 0x3F)
        words += [0x0002, 0x0007, 0x000C, 0x000F, 0x0040, 0x0060, 0x0061, 0x0068, 0x007F, 0x0104,
                  0x013F]
    else:
        for op in (0x3000, 0x3100, 0x3200, 0x3300, 0x3400, 0x3500, 0x3800, 0x3900, 0x3A00,
                   0x3C00, 0x3D00, 0x3E00, 0x3F00):
            words += corners(op, 0xFF)
        words += [0x0020, 0x0040, 0x0060, 0x0101, 0x017F]
        words += [0x0001, 0x0002, 0x000A, 0x000B, 0x000F, 0x0010, 0x001F, 0x0021, 0x0061,
                  0x0068, 0x007F, 0x3B00, 0x3BFF]
    words += [0x4000, 0x8000, 0xFFFF]
    return words


def pic18_slots(extended):
    one = [0x0000, 0x0003, 0x0004, 0x0005, 0x0006, 0x0007, 0x0008, 0x0009, 0x000A, 0x000B, 0x000C,
           0x000D, 0x000E, 0x000F, 0x0010, 0x0011, 0x0012, 0x0013, 0x00FF]
    one += corners(0x0100, 0xF)
    for op in (0x0200, 0x0400, 0x1000, 0x1400, 0x1800, 0x1C00, 0x2000, 0x2400, 0x2800, 0x2C00,
               0x3000, 0x3400, 0x3800, 0x3C00, 0x4000, 0x4400, 0x4800, 0x4C00, 0x5000, 0x5400,
               0x5800, 0x5C00):
        if op == 0x0200:
            banks = (0x0000, 0x0100)
        elif op == 0x0400:
            banks = (0x0000, 0x0100, 0x0200, 0x0300)
        else:
            banks = (0x0000, 0x0100, 0x0200, 0x0300)
        for bank in banks:
            one += corners(op | bank, 0xFF)
        one += [op | 0x5F, op | 0x60]
    for op in (0x6000, 0x6200, 0x6400, 0x6600, 0x6800, 0x6A00, 0x6C00, 0x6E00):
        one += corners(op, 0xFF) + corners(op | 0x100, 0xFF) + [op | 0x5F, op | 0x60]
    for op in (0x7000, 0x8000, 0x9000, 0xA000, 0xB000):
        one += corners(op, 0xFF) + corners(op | 0x100, 0xFF) + corners(op, 7, 9)
        one += [op | 0x5F, op | 0x60]
    for op in (0x0800, 0x0900, 0x0A00, 0x0B00, 0x0C00, 0x0D00, 0x0E00, 0x0F00):
        one += corners(op, 0xFF)
    one += [0xD000, 0xD3FF, 0xD400, 0xD7FF, 0xD800, 0xDBFF, 0xDC00, 0xDFFF]
    for op in range(0xE000, 0xE800, 0x100):
        one += [op, op | 0x7F, op | 0x80, op | 0xFF]
    slots = [[word] for word in one]
    # Instructions of two words, with their second words.
    for first in (0xC000, 0xC123, 0xCFFF):
        slots += [[first, 0xF000], [first, 0xF456], [first, 0xFFFF]]
    for first in (0xEC00, 0xEC34, 0xED34, 0xECFF, 0xEF00, 0xEF34, 0xEFFF):
        slots += [[first, 0xF000], [first, 0xF012]]
    for first in (0xEE00, 0xEE1A, 0xEE2F):
        slots += [[first, 0xF000], [first, 0xF045], [first, 0xF0FF]]
    # A skip over an instruction of two words.
    slots += [[0x6600], [0xC123, 0xF456], [0xA000], [0xEF34, 0xF012], [0x2C00], [0xEE00, 0xF045]]
    # Encodings without an instruction, and a first word without its second.
    reserved = [0x0001, 0x0002, 0x0015, 0x00FE, 0x0110, 0x01FF, 0xE800, 0xE8C3, 0xE900, 0xE9FF,
                0xEA05, 0xEB12, 0xEB92, 0xEE30, 0xEE40, 0xEEFF]
    if extended:
        reserved = [0x0001, 0x0002, 0x0015, 0x00FE, 0x0110, 0x01FF, 0xEE30, 0xEE40, 0xEEFF]
        slots += [[0x0014], [0xE800], [0xE83F], [0xE840], [0xE8BF], [0xE8C0], [0xE8FF], [0xE900],
                  [0xE9BF], [0xE9FF], [0xEA00], [0xEA9A], [0xEAFF]]
        slots += [[0xEB00, 0xF000], [0xEB12, 0xF456], [0xEB7F, 0xFFFF], [0xEB80, 0xF000],
                  [0xEB92, 0xF012], [0xEBFF, 0xF07F]]
        # Every kind of skip over an instruction of two words.
        for skip in (0x2C00, 0x4C00, 0x3C00, 0x4800, 0x6000, 0x6200, 0x6400, 0x6600, 0xA000, 0xB000):
            slots += [[skip], [0xEB12, 0xF456]]
        slots += [[0x2C00], [0xEB92, 0xF012]]
    else:
        reserved += [0x0014]
    slots += [[word] for word in reserved]
    slots += [[0xF000], [0xF456], [0xFFFF]]
    slots += [[0xC123, 0x0000], [0xEC34, 0x1234], [0xEF34, 0xE012], [0xEE00, 0xF100]]
    return slots


def public_name(profile):
    """The decoder and the profile of the plugin that decode this processor."""
    if profile.startswith("pic18"):
        return "p18.extended" if profile == "pic18x" else "p18.standard"
    return f"p16.{profile}"


def table(gpdasm):
    lines = []
    for profile, words in (
        ("midrange", midrange_words(False)),
        ("baseline", baseline_words()),
        ("enhanced", midrange_words(True)),
        ("pic18", pic18_slots(False)),
        ("pic18x", pic18_slots(True)),
    ):
        pair = profile.startswith("pic18")
        items = words if pair else [[word] for word in words]
        # The words lie one after the other, and a word that a row leaves out
        # follows as a row of its own.
        flat = [word for item in items for word in item]
        # A NOP behind each slot keeps gpdasm from joining two slots.
        slots = [flat[at:at + 3] + [0] for at in range(len(flat))]
        addresses = list(range(len(flat)))
        rows = rows_of(gpdasm, profile, slots, addresses)
        at = 0
        while at < len(flat):
            row = rows[at]
            raw = b"".join(word.to_bytes(2, "little") for word in flat[at:at + row.length])
            name = public_name(profile)
            targets = ",".join(f"{kind}:{address}" for kind, address in row.targets)
            lines.append(f"{name}\t{raw.hex()}\t{row.text or '?'}\t{targets}")
            at += row.length
    return lines


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--gpdasm", default="gpdasm")
    parser.add_argument("--table", type=pathlib.Path, required=True)
    parser.add_argument("--digests", type=pathlib.Path, required=True)
    args = parser.parse_args()
    ran = subprocess.run([args.gpdasm, "--version"], capture_output=True, text=True, check=True)
    version = ran.stdout + ran.stderr
    header = [f"# {version.strip().splitlines()[0]} of gputils, with the rules of",
              "# scripts/generate_pic_vectors.py"]
    args.table.write_text("\n".join(header + [
        "# profile\tbytes\ttext, or ? for an encoding without an instruction\ttargets in words"
    ] + table(args.gpdasm)) + "\n")
    args.digests.write_text("\n".join(header + [
        "# profile\tfirst byte of the word\tFNV-1a of the rows of its 256 words"
    ] + digests(args.gpdasm)) + "\n")


if __name__ == "__main__":
    main()
