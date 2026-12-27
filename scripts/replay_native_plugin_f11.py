#!/usr/bin/env python3
"""Build an independent Native SDK example and exercise the terminal F11 path."""

import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from pty_smoke import ESC, F2, F5, F11, RIGHT, PtySession

ROOT = Path(__file__).resolve().parents[1]
SAMPLE = ROOT / "examples/native-plugin/mapping.c"
ORIGINAL = b"\x2a\xff\xff\x01\x00"


def build(source: Path, destination: Path, cc: str) -> None:
    link = "-dynamiclib" if sys.platform == "darwin" else "-shared"
    subprocess.run(
        [cc, "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-fPIC", link,
         "-I", ROOT / "crates/hiewbie-native-plugin/include", source, "-o", destination],
        check=True, timeout=30,
    )


def add(session: PtySession, library: Path) -> None:
    session.send(F2, "Open F11 Path", expect_output=b"Path:")
    session.send(os.fsencode(library.name) + b"\r", "Register the library path")
    session.wait_for_screen(f"{library.name} (Native SDK)", "Missing Native SDK row")


def ask(session: PtySession, library: Path) -> None:
    session.send(b"\r", "Request one native invocation")
    session.wait_for_screen("Run this Native SDK library once?", "Missing native authorization")
    digest = hashlib.sha256(library.read_bytes()).hexdigest()
    session.wait_for_screen(digest, "Authorization did not identify the library bytes")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--cc", default="cc")
    options = parser.parse_args()
    binary = options.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="native-f11-") as work:
        work = Path(work)
        document = work / "sample.bin"
        document.write_bytes(ORIGINAL)
        suffix = ".dylib" if sys.platform == "darwin" else ".so"
        library = work / f"mapping{suffix}"
        build(SAMPLE, library, options.cc)
        wrong_source = work / "wrong.c"
        wrong_source.write_text(
            '#include "hiewbie_native.h"\nuint32_t hiewbie_native_abi_version(void) { return 7; }\n'
        )
        wrong_abi = work / f"wrong{suffix}"
        build(wrong_source, wrong_abi, options.cc)
        crash_source = work / "crash.c"
        crash_source.write_text(
            '#include "hiewbie_native.h"\n#include <stdlib.h>\n'
            "uint32_t hiewbie_native_abi_version(void) { return HIEWBIE_NATIVE_ABI_VERSION; }\n"
            "int32_t hiewbie_native_analyze(const HiewbieNativeInput *in, uint8_t *out, uint32_t cap)\n"
            "{ (void)in; (void)out; (void)cap; abort(); }\n"
        )
        crash = work / f"crash{suffix}"
        build(crash_source, crash, options.cc)
        with PtySession(binary, document, "Native SDK ABI 1 through F11", read_only=True) as session:
            session.send(F5 + b"1\r*" + RIGHT * 2 + b"*", "Mark inclusive offsets 1 through 3")
            session.send(F11, "Open the catalog in the read-only editor")
            add(session, library)
            ask(session, library)
            session.send(b"n", "Decline the native invocation")
            session.wait_for_screen("Native execution declined", "Decline did not return to F11")
            ask(session, library)
            session.send(b"y", "Authorize native code once")
            session.wait_for_screen("Snapshot: 3 bytes, 0 zero bytes", "The plugin received the wrong bytes")
            session.wait_for_screen("Offset 0x1 in a 5-byte document", "The plugin received the wrong bounds")
            session.wait_for_screen("OS mapping alignment:", "The plugin report did not reach F11")
            session.expect_file(ORIGINAL)
            session.send(ESC, "Close the native result")
            add(session, wrong_abi)
            ask(session, wrong_abi)
            session.send(b"y", "Authorize the incompatible fixture")
            session.wait_for_screen("ABI 7 is unsupported", "The version mismatch was not diagnosed")
            add(session, crash)
            ask(session, crash)
            session.send(b"y", "Authorize the crash fixture")
            session.wait_for_screen("did not end by itself", "The worker crash was not diagnosed")
            add(session, library)
            ask(session, library)
            session.send(b"y", "Authorize a fresh worker after failure")
            session.wait_for_screen("Snapshot: 3 bytes, 0 zero bytes", "F11 did not recover")
            session.expect_file(ORIGINAL)
        print("PASS: F11 authorization, read-only snapshot, ABI rejection, and crash recovery")
        print(f"Example SHA-256: {hashlib.sha256(library.read_bytes()).hexdigest()}")


if __name__ == "__main__":
    main()
