#!/usr/bin/env python3
"""Run explain.py beside a real editor, with a small program in the place of a model."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "scripts"))
from pty_smoke import ESC, F1, F2, F3, F5, PtySession  # noqa: E402

# Answers with the addresses of the cursor and of the first data, after the file `go` exists.
MODEL = """
import json, pathlib, re, sys, time
text = sys.stdin.read()
while not pathlib.Path(sys.argv[1]).exists():
    time.sleep(0.05)
cursor = re.search(r"^\\| >([0-9A-F]+)", text, re.M)[1]
data = re.search(r"^\\| data ([0-9A-F]+)", text, re.M)[1]
print(json.dumps({"summary": "A comparison with a text.", "statements": [
    {"kind": "instruction", "text": "Jumps when the bytes differ.", "at": [cursor]},
    {"kind": "fact", "text": "The text is in the program.", "at": [data]},
    {"kind": "fact", "text": "This is not proven.", "at": ["0xDEAD"]}]}))
"""


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    binary = parser.parse_args().binary.resolve()
    case = json.loads((HERE / "corpus/cases.json").read_text())["x86_64/check_key"]
    with tempfile.TemporaryDirectory() as name:
        folder = Path(name)
        path, go, model = folder / "program.elf", folder / "go", folder / "model.py"
        path.write_bytes((HERE / "corpus/x86_64.elf").read_bytes())
        model.write_text(MODEL)
        environment = {"XDG_STATE_HOME": name, "XDG_CONFIG_HOME": name}

        def explain(*arguments: str) -> subprocess.Popen:
            return subprocess.Popen(
                [sys.executable, str(HERE / "explain.py"), "--hiewbie", str(binary), *arguments], text=True,
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env={**os.environ, **environment})

        ask = ("--program", "--", sys.executable, str(model), str(go))
        with PtySession(binary, path, "explain", editor_options=("--mode", "code"),
                        editor_environment=environment, session_seconds=180) as session:
            session.send(F5 + f"{case['cursor']:x}\r".encode(), "Go to the branch")
            session.send(F1 + b"/", "Open the command index", expect_output=b"Commands")
            session.send(b"session.share\r", "Open the window")
            session.send(F2, "Share the session")
            session.wait_for_screen("waiting for a program", "the session is not shared")
            session.send(ESC, "Close the window")

            shown, _ = explain("--show").communicate(timeout=30)
            if "| >00400218  jne short" not in shown or '| data 00400227  "HB-2027-KEY"' not in shown:
                session.fail(f"the request is another one: {shown}")

            go.touch()
            process = explain(*ask)
            process.stdin.write("2\n")
            process.stdin.flush()
            session.wait_for_screen("The program went to 00000227", "the editor did not go to the data")
            output, _ = process.communicate("\n", timeout=30)
            for line in ("A comparison with a text.", "1. instruction: Jumps when the bytes differ.  [00000218]",
                         "3. fact: This is not proven.  (not proven by a place in the context)"):
                if line not in output:
                    session.fail(f"{line!r} is not in the answer: {output}")
            if "The file changed" in output:
                session.fail("an answer about the present bytes counts as old")

            # The user edits a byte while the program works.
            go.unlink()
            session.send(F5 + f"{case['cursor']:x}\r".encode(), "Go to the branch again")
            process = explain(*ask)
            if not process.stdout.readline().startswith("Sending "):
                session.fail("the question was not sent")
            session.send(F3 + b"74", "Change the branch")
            go.touch()
            output, _ = process.communicate("\n", timeout=30)
            if "The file changed after this question" not in output:
                session.fail(f"an answer about old bytes looks current: {output}")
            time.sleep(0.2)
            session.send(ESC, "Discard the edit")
            session.send(ESC, "Exit", expect_exit=True)
            session.finish()
    print("PASS: a question, its answer, a place in the editor, and an answer about old bytes")


if __name__ == "__main__":
    main()
