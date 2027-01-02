#!/usr/bin/env python3
"""Run two scripts of PyHiew 0.5.1 unchanged with the plugin `python` in a terminal.

The archive is the one that the author published. Nothing of it is in this repository.
"""

from __future__ import annotations

import argparse
import hashlib
import os
from pathlib import Path
import sys
import tempfile
import zipfile
import zlib

from pty_smoke import ESC, F2, RIGHT, PtySession, bracketed_paste, extension_command_keys

ROOT = Path(__file__).resolve().parents[1]
ARCHIVE = "9e515cbb584ba1a68913725c9bec0ea49eb74a1bcc4ab7d07bb41f2fdee21757"


def c_array(data: bytes) -> str:
    """The text that ClipText has for a C array, written down from its output in HIEW's form."""
    rows = [", ".join(f"0x{byte:02x}" for byte in data[start:start + 16]) for start in range(0, len(data), 16)]
    return f"static unsigned char data[{len(data)}] = \n{{\n\t" + ", \n\t".join(rows) + "\n};"


def replay(binary: Path, archive: Path, folder: Path) -> None:
    extensions = folder / "config/hiewbie/extensions"
    extensions.mkdir(parents=True)
    (extensions / "python.hxe").write_bytes((ROOT / "plugins/python/python.hxe").read_bytes())
    with zipfile.ZipFile(archive) as package:
        for name in ("ClipText.py", "Decompress.py"):
            (folder / name).write_bytes(package.read(f"pyhiew/{name}"))
    # -S leaves out an installed pyperclip, which would change the clipboard of the user.
    python = folder / "bin/python3"
    python.parent.mkdir()
    python.write_text(f"#!/bin/sh\nexec '{sys.executable}' -S \"$@\"\n")
    python.chmod(0o755)
    environment = {"XDG_CONFIG_HOME": str(folder / "config"),
                   "PATH": f"{python.parent}{os.pathsep}{os.environ['PATH']}"}
    packed = zlib.compress(b"Unchanged " * 30)
    document = folder / "input.bin"
    source = b"<<" + packed + b">>"
    document.write_bytes(source)

    def run(session: PtySession, script: str, answers: str) -> None:
        session.send(extension_command_keys("python.run"), "Choose the script runner")
        session.wait_for_screen("Script (.py)", "the script was not asked for")
        session.send(bracketed_paste(str(folder / script).encode()) + b"\t" + bracketed_paste(answers.encode()) + b"\r",
                     f"Name {script}")
        session.wait_for_screen("wants to run a program", "python3 ran without a question")
        session.send(b"y", "Run it once")

    def save(session: PtySession, name: str) -> bytes:
        output = folder / name
        session.send(F2, "Save the document of the script")
        session.send(bracketed_paste(str(output).encode()) + b"\r", "Name the file", commit_path=output)
        session.send(ESC, "Close the result")
        return output.read_bytes()

    with PtySession(binary, document, "PyHiew scripts", editor_options=("--mode", "hex"),
                    editor_environment=environment) as session:
        session.send(RIGHT * 2 + b"*" + RIGHT * (len(packed) - 1) + b"*", "Mark the packed bytes")
        run(session, "Decompress.py", "plain.bin")
        session.wait_for_screen("Open plain.bin, 300 bytes", "Decompress.py made no document")
        session.wait_for_screen("Success: Wrote 300 bytes to file", "Decompress.py did not say what it wrote")
        if save(session, "saved.bin") != b"Unchanged " * 30:
            session.fail("Decompress.py made other bytes")
        run(session, "ClipText.py", "C array")
        session.wait_for_screen("Open clipboard.txt", "ClipText.py made no text")
        session.wait_for_screen("No pyperclip", "the result does not say where the text is")
        text = save(session, "saved.txt").decode()
        if text != c_array(packed):
            session.fail(f"ClipText.py made another text: {text!r}")
        # The same script without an answer shows its menu and copies nothing.
        run(session, "ClipText.py", " ")
        session.wait_for_screen("Pascal array", "the menu of ClipText.py is not in the result")
        session.send(ESC, "Close the result")
        session.expect_file(source)
        session.send(ESC, "Exit", expect_exit=True)
        session.finish(check_shell=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--archive", type=Path, required=True, help="pyhiew-v0.5.1.zip")
    arguments = parser.parse_args()
    if hashlib.sha256(arguments.archive.read_bytes()).hexdigest() != ARCHIVE:
        parser.error("this is another archive")
    with tempfile.TemporaryDirectory() as folder:
        replay(arguments.binary.resolve(), arguments.archive, Path(folder).resolve())
    print("PASS: Decompress.py and ClipText.py of PyHiew 0.5.1 run unchanged")


if __name__ == "__main__":
    main()
