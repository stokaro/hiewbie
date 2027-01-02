#!/usr/bin/env python3
"""Build the Native SDK example for this system and run it in the worker process of the editor.

replay_native_plugin_f11.py does this through the terminal on Linux and macOS. This script talks to the
worker as the editor does, so it also covers Windows. The compiler is cc, or cl of a Developer Command Prompt.
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile

from replay_rebuilt_hem import INCLUDE, ROOT

HEADER = '#include "hiewbie_native.h"\n'
VERSION = "uint32_t hiewbie_native_abi_version(void) { return HIEWBIE_NATIVE_ABI_VERSION; }\n"
ANALYZE = "int32_t hiewbie_native_analyze(const HiewbieNativeInput *in, uint8_t *out, uint32_t cap)\n"


def build(source: Path, folder: Path, cc: str) -> Path:
    if Path(cc).stem.lower() == "cl":
        library = folder / f"{source.stem}.dll"
        command = [cc, "/nologo", "/std:c11", "/W3", "/D_CRT_SECURE_NO_WARNINGS", "/MT", "/LD", f"/I{INCLUDE}",
                   str(source), f"/Fo{folder / source.stem}.obj", f"/Fe{library}"]
    else:
        library = folder / f"{source.stem}.so"
        command = [cc, "-std=c11", "-Wall", "-Wextra", "-Werror", "-shared", "-fPIC", f"-I{INCLUDE}", str(source),
                   "-o", str(library)]
    subprocess.run(command, check=True, timeout=120)
    return library


def run(binary: Path, library: Path, document: bytes, offset: int, length: int,
        grant: str = "--allow-native-execution") -> tuple[int, dict, str]:
    packet = struct.pack("<QQ", len(document), offset) + document[offset:offset + length]
    done = subprocess.run([binary, "--native-plugin-worker", grant, library], input=packet, capture_output=True, timeout=60)
    return done.returncode, json.loads(done.stdout) if done.stdout else {}, done.stderr.decode("utf-8", "replace")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--cc", default="cl" if os.name == "nt" else "cc")
    options = parser.parse_args()
    binary = options.binary.resolve(strict=True)
    document = b"\x2a\xff\x00\x01\x00"
    with tempfile.TemporaryDirectory() as name:
        folder = Path(name).resolve()

        def source(stem: str, text: str) -> Path:
            path = folder / f"{stem}.c"
            path.write_text(HEADER + text)
            return build(path, folder, options.cc)

        example = build(ROOT / "examples/native-plugin/mapping.c", folder, options.cc)
        status, result, _ = run(binary, example, document, 1, 3)
        report = result.get("Ok", "")
        if status or "Snapshot: 3 bytes, 1 zero bytes\nOffset 0x1 in a 5-byte document\n" not in report:
            raise SystemExit(f"the example gave another report: {status} {result}")
        # The range is checked before the library loads, and nothing runs without the grant.
        for case, arguments, expected in [
            ("a range outside the document", (example, document, 6, 0), "Invalid native plugin input range"),
            ("another version", (source("version", "uint32_t hiewbie_native_abi_version(void) { return 7; }\n"),
                                 document, 0, 5), "ABI 7 is unsupported"),
            ("no function", (source("nothing", VERSION), document, 0, 5), "Missing native export hiewbie_native_analyze"),
            ("no library", (folder / "missing.dll", document, 0, 5), "Cannot load native library"),
        ]:
            _, result, errors = run(binary, *arguments)
            if expected not in result.get("Err", errors):
                raise SystemExit(f"{case}: {result} {errors}")
        status, result, errors = run(binary, example, document, 0, 5, "--other")
        if status == 0 or result or "requires explicit authorization" not in errors:
            raise SystemExit(f"the library ran without the grant: {status} {result} {errors}")
        crash = source("crash", "#include <stdlib.h>\n" + VERSION + ANALYZE
                       + "{ (void)in; (void)out; (void)cap; abort(); }\n")
        status, result, _ = run(binary, crash, document, 0, 5)
        if status == 0 or result:
            raise SystemExit(f"a crash looks like a result: {status} {result}")
        status, result, _ = run(binary, example, document, 0, 5)
        if status or "Snapshot: 5 bytes" not in result.get("Ok", ""):
            raise SystemExit("the example did not run after the crash")
    print(f"PASS: the Native SDK example, and the libraries and calls that the worker refuses\n{report}")


if __name__ == "__main__":
    main()
