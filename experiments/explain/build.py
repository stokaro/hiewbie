#!/usr/bin/env python3
"""Assemble the corpus with clang and write where the evidence of each case is.

The labels of the cases would tell a model the answers. So the programs have only a neutral name for
each function, and the offsets of the labels go to cases.json.
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile

CORPUS = Path(__file__).resolve().parent / "corpus"
LABEL = re.compile(r"^(?:q|f)_\w+:\n", re.M)
TEXT, ADDRESS = 0x200, 0x400200


def assemble(source: str, arch: str) -> bytes:
    with tempfile.TemporaryDirectory() as folder:
        code, output = Path(folder) / "case.s", Path(folder) / "case.o"
        code.write_text(source)
        subprocess.run(["clang", "-target", f"{arch}-unknown-linux-gnu", "-c", str(code), "-o", str(output)], check=True)
        return output.read_bytes()


def text_and_symbols(data: bytes) -> tuple[bytes, dict[str, int]]:
    """The bytes of .text in an object file, and the offsets of the symbols in them."""
    table, = struct.unpack_from("<Q", data, 0x28)
    size, count, names = struct.unpack_from("<HHH", data, 0x3A)
    sections = [struct.unpack_from("<IIQQQQIIQQ", data, table + index * size) for index in range(count)]

    def name(strings: int, offset: int) -> str:
        start = sections[strings][4] + offset
        return data[start:data.index(0, start)].decode()

    number = next(index for index, section in enumerate(sections) if name(names, section[0]) == ".text")
    if any(section[1] in (4, 9) and section[7] == number for section in sections):
        sys.exit("the code needs a linker")
    symbols = {}
    for section in (section for section in sections if section[1] == 2):
        for at in range(section[4], section[4] + section[5], 24):
            label, _, _, owner, value, _ = struct.unpack_from("<IBBHQQ", data, at)
            if owner == number:
                symbols[name(section[6], label)] = value
    return data[sections[number][4]:sections[number][4] + sections[number][5]], symbols


def program(text: bytes, functions: dict[str, int], machine: int) -> bytes:
    """An ELF program with one section of code and a symbol for each function."""
    strings, symbols = b"\0", bytes(24)
    for name, offset in functions.items():
        symbols += struct.pack("<IBBHQQ", len(strings), 0x12, 0, 1, ADDRESS + offset, 0)
        strings += name.encode() + b"\0"
    section_names = b"\0.text\0.symtab\0.strtab\0.shstrtab\0"
    body, places = text, [TEXT]
    for part in (symbols, strings, section_names):
        body += bytes(-len(body) % 8)
        places.append(TEXT + len(body))
        body += part
    body += bytes(-len(body) % 8)
    table = [
        (0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
        (1, 1, 6, ADDRESS, places[0], len(text), 0, 0, 4, 0),
        (7, 2, 0, 0, places[1], len(symbols), 3, 1, 8, 24),
        (15, 3, 0, 0, places[2], len(strings), 0, 0, 1, 0),
        (23, 3, 0, 0, places[3], len(section_names), 0, 0, 1, 0),
    ]
    header = b"\x7fELF\x02\x01\x01" + bytes(9) + struct.pack(
        "<HHIQQQIHHHHHH", 2, machine, 1, ADDRESS, 64, TEXT + len(body), 0, 64, 56, 1, 64, len(table), 4)
    segment = struct.pack("<IIQQQQQQ", 1, 5, TEXT, ADDRESS, ADDRESS, len(text), len(text), 0x1000)
    return (header + segment).ljust(TEXT, b"\0") + body + b"".join(struct.pack("<IIQQQQIIQQ", *row) for row in table)


def main() -> None:
    facts = json.loads((CORPUS / "facts.json").read_text())
    cases = {}
    for arch, machine in (("x86_64", 62), ("aarch64", 183)):
        source = (CORPUS / f"{arch}.s").read_text()
        text, symbols = text_and_symbols(assemble(source, arch))
        if text_and_symbols(assemble(LABEL.sub("", source), arch))[0] != text:
            sys.exit(f"{arch}: the labels change the code")
        # A name such as check_key would tell a model the answer.
        functions = {f"f{number}": symbols[case] for number, case in enumerate(facts, 1)}
        data = program(text, {**functions, "fopen": symbols["fopen"]}, machine)
        (CORPUS / f"{arch}.elf").write_bytes(data)
        places = sorted({offset for name, offset in symbols.items() if name[0] != "$"} | {len(text)})
        for number, (case, record) in enumerate(facts.items(), 1):
            evidence = {}
            for fact, meaning in record["facts"].items():
                first = symbols[f"f_{case}_{fact}"]
                end = next(place for place in places if place > first)
                # Padding after data is no evidence.
                while text[end - 1] == 0xCC and arch == "x86_64":
                    end -= 1
                evidence[fact] = {"offset": TEXT + first, "length": end - first, "text": meaning}
            cases[f"{arch}/{case}"] = {
                "file": f"{arch}.elf", "sha256": hashlib.sha256(data).hexdigest(), "function": f"f{number}",
                "cursor": TEXT + symbols[f"q_{case}"], "facts": evidence, "unknown": record["unknown"],
            }
    (CORPUS / "cases.json").write_text(json.dumps(cases, indent=1) + "\n")
    print(f"{len(cases)} cases")


if __name__ == "__main__":
    main()
