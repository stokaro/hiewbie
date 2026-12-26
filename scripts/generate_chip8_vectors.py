#!/usr/bin/env python3
"""Generate known-answer vectors for the chip8 plugin.

    git clone https://github.com/JohnEarnest/Octo
    git -C Octo checkout 76f816c8e36891478e1caf5209d85a95d16a38dc
    scripts/generate_chip8_vectors.py --octo Octo/js \\
        --output tests/fixtures/chip8-decode.tsv

The instructions come from the decompiler of Octo (MIT) and not from the hiewbie
decoder. This script runs `formatInstruction` of decompiler.js with Node.js for
every 16-bit word and turns the statement of Octo into the mnemonic of Cowgod's
Chip-8 Technical Reference (version 1.0), for example `if v1 != 5 then` into
`SE V1,05h`. The words are grouped by the statement without its numbers, and the
table has the first, a middle and the last word of each group.

Octo decodes all dialects at once. The sources of the dialects are:

- SUPER-CHIP 1.1: docs/SuperChip.md of Octo. The CHIP-8 of the COSMAC VIP calls
  a machine code routine for the words 00C0h to 00CFh and 00FBh to 00FFh, as
  Cowgod's 0nnn does. `Fx75` and `Fx85` have the registers V0 to V7 (Cowgod,
  section 3.2).
- XO-CHIP: docs/XO-ChipSpecification.md of Octo.
- SUPER-CHIP shifts Vx in place, and `Bxnn` adds Vx and not V0:
  https://github.com/Chromatophore/HP48-Superchip, which read the source code of
  the interpreter.

XO-CHIP has no mnemonics in the style of Cowgod. `SCU`, `PLANE`, `AUDIO` and
`PITCH` are the statements of Octo, and `LD [I],V1-V4` and `LD V1-V4,[I]` its
`save` and `load` of a range.

A skip passes over two bytes, and over four when XO-CHIP has F000h there. The
last column has these targets, and those of jumps, calls and `LD I`.
"""

import argparse
import json
import pathlib
import re
import subprocess

BASE = 0x200
PROFILES = ("chip8", "schip", "xochip")
SUPER = re.compile(r"SCD |SCR$|SCL$|EXIT$|LOW$|HIGH$|LD HF,|LD R,|LD V.,R$")
XO = re.compile(r"SCU |LD \[I\],V.-|LD V.-|LD I,long|PLANE |AUDIO$|PITCH ")

# Runs in Node.js: the functions of util.js that the decompiler calls, and the
# statement of every word.
SCRIPT = """
const vm = require('vm'), fs = require('fs');
const box = { hexFormat: (n) => '0x' + n.toString(16), numericFormat: (n) => '0x' + n.toString(16),
              maskFormat: (n) => '0x' + n.toString(16) };
vm.createContext(box);
vm.runInContext(fs.readFileSync(process.argv[1], 'utf8'), box);
const words = [];
for (let word = 0; word < 65536; word++) words.push(box.formatInstruction(word >> 8, word & 255));
console.log(JSON.stringify(words));
"""

REGISTER = "(v[0-9A-F])"
VALUE = "0x([0-9a-f]+)"
# The statement of Octo, and the mnemonic with the operands in its order: a
# register, `b` a byte, `n` a small number and `a` an address.
STATEMENTS = [
    (rf"scroll-down {VALUE}", "SCD {n}"), (rf"scroll-up {VALUE}", "SCU {n}"), ("clear", "CLS"), ("return", "RET"),
    ("scroll-right", "SCR"), ("scroll-left", "SCL"), ("exit", "EXIT"), ("lores", "LOW"), ("hires", "HIGH"),
    (rf"native {VALUE}", "SYS {a}"), (rf"jump {VALUE}", "JP {a}"), (rf":call {VALUE}", "CALL {a}"),
    # Octo writes the condition of the statement that is not skipped.
    (rf"if {REGISTER} != {VALUE} then", "SE {v},{b}"), (rf"if {REGISTER} == {VALUE} then", "SNE {v},{b}"),
    (rf"if {REGISTER} != {REGISTER} then", "SE {v},{v}"), (rf"if {REGISTER} == {REGISTER} then", "SNE {v},{v}"),
    (rf"save {REGISTER} - {REGISTER}", "LD [I],{v}-{v}"), (rf"load {REGISTER} - {REGISTER}", "LD {v}-{v},[I]"),
    (rf"{REGISTER} := random {VALUE}", "RND {v},{b}"),
    (rf"{REGISTER} := {VALUE}", "LD {v},{b}"), (rf"{REGISTER} \+= {VALUE}", "ADD {v},{b}"),
    (rf"{REGISTER} := {REGISTER}", "LD {v},{v}"), (rf"{REGISTER} \|= {REGISTER}", "OR {v},{v}"),
    (rf"{REGISTER} &= {REGISTER}", "AND {v},{v}"), (rf"{REGISTER} \^= {REGISTER}", "XOR {v},{v}"),
    (rf"{REGISTER} \+= {REGISTER}", "ADD {v},{v}"), (rf"{REGISTER} -= {REGISTER}", "SUB {v},{v}"),
    (rf"{REGISTER} >>= {REGISTER}", "SHR {v},{v}"), (rf"{REGISTER} =- {REGISTER}", "SUBN {v},{v}"),
    (rf"{REGISTER} <<= {REGISTER}", "SHL {v},{v}"), (rf"i := {VALUE}", "LD I,{a}"), (rf"jump0 {VALUE}", "JP V0,{a}"),
    (rf"sprite {REGISTER} {REGISTER} {VALUE}", "DRW {v},{v},{n}"), (rf"if {REGISTER} -key then", "SKP {v}"),
    (rf"if {REGISTER} key then", "SKNP {v}"), ("i := long ", "LD I,long"), (r"plane (\d)", "PLANE {n}"),
    ("audio", "AUDIO"), (rf"{REGISTER} := delay", "LD {v},DT"), (rf"{REGISTER} := key", "LD {v},K"),
    (rf"delay := {REGISTER}", "LD DT,{v}"), (rf"buzzer := {REGISTER}", "LD ST,{v}"), (rf"i \+= {REGISTER}", "ADD I,{v}"),
    (rf"i := hex {REGISTER}", "LD F,{v}"), (rf"i := bighex {REGISTER}", "LD HF,{v}"), (rf"bcd {REGISTER}", "LD B,{v}"),
    (rf"pitch := {REGISTER}", "PITCH {v}"), (rf"save {REGISTER}", "LD [I],{v}"), (rf"load {REGISTER}", "LD {v},[I]"),
    (rf"saveflags {REGISTER}", "LD R,{v}"), (rf"loadflags {REGISTER}", "LD {v},R"),
]


def number(digits, width):
    digits = digits.upper().rjust(width, "0")
    return ("0" if digits[0] in "ABCDEF" else "") + digits + "h"


def convert(statement):
    """The text in the syntax of Cowgod, or None for a word without an
    instruction."""
    if statement.endswith("# bad opcode?"):
        return None
    for pattern, form in STATEMENTS:
        if found := re.fullmatch(pattern, statement):
            shown = iter(found.groups())
            write = {"v": lambda text: text.upper(), "b": lambda text: number(text, 2),
                     "a": lambda text: number(text, 3), "n": lambda text: str(int(text, 16))}
            return re.sub(r"\{(\w)\}", lambda part: write[part[1]](next(shown)), form)
    raise SystemExit(f"unknown statement {statement!r}")


def in_profile(profile, word, text):
    """The text in one dialect, or None when it lacks the instruction."""
    if text is None or profile == "xochip":
        return text
    if XO.match(text) or (profile == "chip8" and SUPER.match(text)):
        # The other dialects call a routine for every other word 0nnn.
        return f"SYS {number(f'{word:x}', 3)}" if word < 0x1000 else None
    if profile == "schip":
        if re.match(r"LD (R,V[89A-F]|V[89A-F],R)$", text):
            return None
        if found := re.fullmatch(r"(SH[RL] V.),V.", text):
            return found[1]
        if text.startswith("JP V0,"):
            return f"JP V{word >> 8 & 15:X},{text[6:]}"
    return text


def target(text, address, following, profile):
    """The kind and the address that the row leads to."""
    if re.match(r"SN?E |SKN?P ", text):
        return f"branch:{address + (6 if profile == 'xochip' and following == 0xF000 else 4):x}"
    if found := re.fullmatch(r"(JP|CALL|LD I,) ?([0-9A-F]+)h", text):
        kind = {"JP": "jump", "CALL": "call", "LD I,": "read"}[found[1]]
        return f"{kind}:{int(found[2], 16):x}"
    return ""


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--octo", required=True, type=pathlib.Path, help="the directory js of Octo")
    parser.add_argument("--node", default="node")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    arguments = parser.parse_args()
    command = [arguments.node, "-e", SCRIPT, str(arguments.octo / "decompiler.js")]
    statements = json.loads(subprocess.run(command, check=True, capture_output=True, text=True).stdout)
    groups = {}
    for word, statement in enumerate(statements):
        form = re.sub(r"0x[0-9a-f]+|\b\d", "#", re.sub(r"v[0-9A-F]", "v", statement))
        if statement.endswith("# bad opcode?"):
            form = f"{word >> 12:x} bad {word & 15:x}"
        groups.setdefault(form, []).append(word)
    words = sorted({group[at] for group in groups.values() for at in (0, len(group) // 2, len(group) - 1)})
    # A skip in front of the instruction of two words.
    words += [0x3105, 0xF000, 0xE59E, 0xF000, 0x9120, 0x00E0]
    lines = [
        "# decompiler.js of Octo at 76f816c8e36891478e1caf5209d85a95d16a38dc",
        f"# scripts/generate_chip8_vectors.py; the first address of a profile is {BASE:#x}",
        "# profile\tbytes\ttext, or ? for a word without an instruction\ttargets",
    ]
    for profile in PROFILES:
        address = BASE
        for word, following in zip(words, [*words[1:], 0]):
            text = in_profile(profile, word, convert(statements[word]))
            data = f"{word:04x}"
            if text == "LD I,long":
                data, text = data + "a123", "LD I,0A123h"
            lines.append(f"{profile}\t{data}\t{text or '?'}\t{target(text or '', address, following, profile)}")
            address += len(data) // 2
    arguments.output.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
