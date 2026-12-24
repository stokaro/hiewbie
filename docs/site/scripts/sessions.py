#!/usr/bin/env python3
"""Run the terminal commands of the pages and store what they print.

    python3 docs/site/scripts/sessions.py target/debug
    python3 docs/site/scripts/sessions.py --check target/debug

The folder has the programs `hiewbie` and `hxe`. src/data/sessions.json lists
the commands in the order of the pages. They all run in one new folder with a
copy of the first plugin, the sample ELF of the web editor, block-sum.hxe and
the example hiew8.ini, so the pages show a project that builds, the output of
that build, and an import that works.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

SITE = Path(__file__).resolve().parents[1]
ROOT = SITE.parents[1]
SESSIONS = SITE / "src/data/sessions.json"
PROJECT = ROOT / "examples/first-plugin/selected-bytes"
COPIES = {
    "block-sum.hxe": ROOT / "examples/plugins/block-sum/block-sum.hxe",
    "hiew8.ini": ROOT / "examples/settings/example.ini",
    "reading.json": ROOT / "examples/settings/reading.json",
}
COMMAND_SECONDS = 600
# The bytes of a build depend on the system that makes it.
BUILD = (
    (re.compile(r"\b[0-9a-f]{64}\b"), "SHA-256"),
    (re.compile(r"\b\d+ bytes\b"), "SIZE bytes"),
    (re.compile(r"\b(artifact|module)=\d+"), r"\1=SIZE"),
)


def without_build(session: dict, text: str) -> str:
    """The output without the size and the digest of a build, if the session has them."""
    if session.get("build"):
        for pattern, name in BUILD:
            text = pattern.sub(name, text)
    return text


def toolchain() -> str:
    found = re.search(r'^channel = "([^"]+)"', (ROOT / "rust-toolchain.toml").read_text(encoding="utf-8"), re.M)
    if not found:
        raise SystemExit("rust-toolchain.toml has no channel")
    return found[1]


def run(session: dict, folder: Path, environment: dict[str, str]) -> str:
    """Run the command of a session as a shell does, and return its output."""
    for file, change in session.get("change", {}).items():
        path = folder / file
        text = path.read_text(encoding="utf-8")
        if text.count(change["from"]) != 1:
            raise SystemExit(f"{session['id']}: {file} does not have {change['from']!r} once")
        path.write_text(text.replace(change["from"], change["to"]), encoding="utf-8")
    done = subprocess.run(
        ["sh", "-c", session["run"]],
        cwd=folder,
        env=environment,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        timeout=COMMAND_SECONDS,
    )
    if done.returncode != session.get("exit", 0):
        raise SystemExit(f"{session['id']}: exit status {done.returncode}\n{done.stdout}")
    return done.stdout


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("programs", type=Path, help="the folder of hiewbie and hxe")
    parser.add_argument("--check", action="store_true", help="compare with the stored output")
    arguments = parser.parse_args()
    programs = arguments.programs.resolve()
    for name in ("hiewbie", "hxe"):
        if not (programs / name).is_file():
            raise SystemExit(f"{programs} has no {name}")
    sessions = json.loads(SESSIONS.read_text(encoding="utf-8"))
    changed = []
    with tempfile.TemporaryDirectory(prefix="hiewbie-sessions-") as temporary:
        folder = Path(temporary) / PROJECT.name
        shutil.copytree(PROJECT, folder, ignore=shutil.ignore_patterns("target"))
        subprocess.run(["node", str(SITE / "scripts/sample.mjs"), str(folder)], check=True, capture_output=True)
        for name, source in COPIES.items():
            shutil.copy(source, folder / name)
        environment = {
            **os.environ,
            "PATH": f"{programs}{os.pathsep}{os.environ['PATH']}",
            "RUSTUP_TOOLCHAIN": toolchain(),
            "CARGO_TARGET_DIR": str(folder / "target"),
            "XDG_CONFIG_HOME": f"{temporary}/config",
            "XDG_STATE_HOME": f"{temporary}/state",
        }
        for session in sessions:
            output = run(session, folder, environment)
            if "output" not in session:
                continue
            if without_build(session, output) != without_build(session, session["output"]):
                changed.append(session["id"])
                if arguments.check:
                    print(f"{session['id']} printed:\n{output}", file=sys.stderr)
                session["output"] = output
    if arguments.check and changed:
        print(f"The output of {', '.join(changed)} changed.", file=sys.stderr)
        print("Correct the page if the change is right, and run sessions.py again.", file=sys.stderr)
        return 1
    if changed:
        SESSIONS.write_text(json.dumps(sessions, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"{len(sessions)} commands ran, {len(changed)} with a new output.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
