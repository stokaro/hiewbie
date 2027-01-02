#!/usr/bin/env python3
"""Build the HEM modules of examples/hem-modules for this system and run them with --run-hem.

The modules run in a process of the editor itself, so no helper is needed. The
compiler is cc, or cl of a Developer Command Prompt on Windows.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
INCLUDE = ROOT / "crates/hiewbie-native-plugin/include"
MODULES = ROOT / "examples/hem-modules"
XORBLOCK_SOURCE = "2745669771e42b5685d9c407aed2f925d099336782e7861be9e362a134d06a0e"


def build(name: str, folder: Path, cc: str, sources: Path = MODULES) -> Path:
    source = sources / f"{name}.c"
    if Path(cc).stem.lower() == "cl":
        library = folder / f"{name}.dll"
        command = [cc, "/nologo", "/std:c11", "/W3", "/D_CRT_SECURE_NO_WARNINGS", "/MT", "/LD", f"/I{INCLUDE}",
                   str(source), f"/Fo{folder / name}.obj", f"/Fe{library}"]
    else:
        library = folder / f"{name}.so"
        # The source of another author can have warnings.
        strict = ["-Wall", "-Wextra", "-Werror"] if sources == MODULES else []
        command = [cc, "-std=c11", *strict, "-shared", "-fPIC", f"-I{INCLUDE}", str(source), "-o", str(library)]
    subprocess.run(command, check=True, timeout=120)
    return library


def run(command: list[str], module: Path, arguments: list[str], document: Path) -> dict:
    # An original module would fail here, because this helper does not exist.
    environment = {**os.environ, "HIEWBIE_HEM_HOST": str(document.with_name("no-helper"))}
    output = subprocess.run(
        [*command, "--run-hem", str(module), "--json", *arguments, str(document)],
        check=True, capture_output=True, timeout=120, env=environment,
    )
    return json.loads(output.stdout)


def masked(source: bytes, start: int, end: int, mask: bytes) -> bytes:
    result = bytearray(source)
    for index in range(start, end):
        result[index] ^= mask[(index - start) % len(mask)]
    return bytes(result)


def xorblock(command: list[str], archive: Path, folder: Path, cc: str, document: Path) -> None:
    """The source of XorBlock 1.00 as its author published it."""
    with zipfile.ZipFile(archive) as package:
        source = package.read("Src/xorblock.c")
    digest = hashlib.sha256(source).hexdigest()
    if digest != XORBLOCK_SOURCE:
        raise SystemExit(f"{archive}: another source of XorBlock, SHA-256 {digest}")
    (folder / "xorblock.c").write_bytes(source)
    copy = folder / "xorblock.bin"
    run(command, build("xorblock", folder, cc, folder), [
        "--extension-block", "0x10:0x1A", "--hem-answer", "hex:A5 5A", "--extension-copy", str(copy),
    ], document)
    if copy.read_bytes() != masked(document.read_bytes(), 0x10, 0x1A, b"\xA5\x5A"):
        raise SystemExit("XorBlock wrote other bytes")
    print("PASS: the unchanged source of XorBlock 1.00 changes exactly the block")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--cc", default="cl" if os.name == "nt" else "cc")
    parser.add_argument("--runner", nargs="*", default=[], help="a program that runs the editor, such as an emulator")
    parser.add_argument("--xorblock", type=Path, help="also build the source in this XorBlock.zip")
    options = parser.parse_args()
    command = [*options.runner, str(options.binary.resolve(strict=True))]
    with tempfile.TemporaryDirectory(prefix="rebuilt-hem-") as work:
        folder = Path(work)
        document = folder / "input.bin"
        source = bytes(range(256)) * 40
        document.write_bytes(source)

        copy = folder / "copy.bin"
        report = run(command, build("xor-mask", folder, options.cc), [
            "--extension-block", "0x10:0x2000", "--hem-answer", "hex:A5 5A FF", "--extension-copy", str(copy),
        ], document)
        expected = masked(source, 0x10, 0x2000, b"\xA5\x5A\xFF")
        if report["module"]["short_name"] != "XorMask" or copy.read_bytes() != expected:
            raise SystemExit("xor-mask wrote other bytes")

        module = build("copy-c", folder, options.cc)
        for answer, text in (
            ("1", "const unsigned char data[3] = {0x01,0x02,0x03};\n"), ("2", '"\\x01\\x02\\x03"'),
        ):
            report = run(command, module, ["--extension-block", "1:4", "--hem-answer", answer], document)
            if report["clipboard"] != text:
                raise SystemExit(f"copy-c gave another text: {report['clipboard']!r}")
        if options.xorblock:
            xorblock(command, options.xorblock, folder, options.cc, document)
        if document.read_bytes() != source:
            raise SystemExit("a module changed the file")
    print("PASS: modules built for this system edit a copy, ask, and give a text for the clipboard")


if __name__ == "__main__":
    main()
