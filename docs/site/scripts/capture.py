#!/usr/bin/env python3
"""Capture the terminal screens of the documentation site.

    python3 docs/site/scripts/capture.py target/debug/hiewbie
    python3 docs/site/scripts/capture.py --check target/debug/hiewbie

Each scene runs the program in a pseudo-terminal on the sample ELF of the web
editor, sends its keys and stores the last frame in src/data/screens. The page
draws the frame as text, so it stays sharp and a screen reader can read it.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

SITE = Path(__file__).resolve().parents[1]
ROOT = SITE.parents[1]
SCREENS = SITE / "src/data/screens"
sys.path.insert(0, str(ROOT / "scripts"))

import pty_smoke  # noqa: E402

WIDTH, HEIGHT = 80, 25
F2, F3 = b"\x1bOQ", b"\x1bOR"
RIGHT = b"\x1b[C"

# name: (options, keys)
SCENES: dict[str, tuple[tuple[str, ...], tuple[bytes, ...]]] = {
    "text": (("--mode", "text"), ()),
    "hex": (("--mode", "hex"), ()),
    "code": (("--mode", "code", "--entry"), ()),
    "block": (("--mode", "hex"), (b"*", RIGHT, RIGHT, RIGHT, b"*")),
}

ESCAPE = re.compile(r"\x1b\[([0-9;?<>= ]*)([@-~])")
STRING = re.compile(r"\x1b(?:\][^\x07\x1b]*(?:\x07|\x1b\\)|[P_^][^\x1b]*\x1b\\|.)", re.S)


def screen(output: bytes) -> list[list[tuple[str, int, int]]]:
    """Replay the output of the program into cells of (character, text color, background)."""
    text = output.decode("utf-8", "replace")
    cells = [[(" ", 7, 0)] * WIDTH for _ in range(HEIGHT)]
    row = column = index = 0
    colors = [7, 0]
    while index < len(text):
        if text[index] != "\x1b":
            if text[index] >= " ":
                if row < HEIGHT and column < WIDTH:
                    cells[row][column] = (text[index], *colors)
                column += 1
            index += 1
            continue
        match = ESCAPE.match(text, index)
        if not match:
            string = STRING.match(text, index)
            index = string.end() if string else index + 1
            continue
        index = match.end()
        arguments, action = match.groups()
        if action == "H":
            place = (arguments.split(";") + ["1"])[:2] if arguments else ["1", "1"]
            row, column = (int(part or 1) - 1 for part in place)
        elif action == "J":
            cells = [[(" ", *colors)] * WIDTH for _ in range(HEIGHT)]
        elif action == "m":
            values = [int(part or 0) for part in arguments.split(";")]
            while values:
                value = values.pop(0)
                if value == 0:
                    colors = [7, 0]
                elif value == 39:
                    colors[0] = 7
                elif value == 49:
                    colors[1] = 0
                elif value in (38, 48) and values[:1] == [5]:
                    colors[value == 48] = values[1]
                    del values[:2]
    return cells


def runs(cells: list[tuple[str, int, int]]) -> list[list]:
    """Join neighboring cells of one color: [text, text color, background]."""
    joined: list[list] = []
    for character, front, back in cells:
        if joined and joined[-1][1:] == [front, back]:
            joined[-1][0] += character
        else:
            joined.append([character, front, back])
    return joined


def capture(binary: Path, name: str) -> dict:
    options, keys = SCENES[name]
    with tempfile.TemporaryDirectory(prefix="hiewbie-site-") as directory:
        sample = subprocess.run(
            ["node", str(SITE / "scripts/sample.mjs"), directory],
            check=True,
            capture_output=True,
            text=True,
        ).stdout.strip()
        pty_smoke.WIDTH, pty_smoke.HEIGHT = WIDTH, HEIGHT
        settings = {"XDG_CONFIG_HOME": f"{directory}/config", "XDG_STATE_HOME": f"{directory}/state"}
        with pty_smoke.PtySession(
            binary, Path(sample), name, editor_options=options, editor_environment=settings
        ) as session:
            for key in keys:
                session.send(key, name, require_output=False)
                time.sleep(0.2)
            time.sleep(0.4)
            session.wait_until(lambda _line, _column: True, name)
            frame = screen(bytes(session.output))
    return {"file": Path(sample).name, "rows": [runs(row) for row in frame]}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("binary", type=Path)
    parser.add_argument("--check", action="store_true", help="compare with the stored screens")
    arguments = parser.parse_args()
    SCREENS.mkdir(parents=True, exist_ok=True)
    stale = []
    for name in SCENES:
        frame = capture(arguments.binary.resolve(), name)
        text = json.dumps(frame, ensure_ascii=False, separators=(",", ":")).replace("]],[[", "]],\n[[") + "\n"
        path = SCREENS / f"{name}.json"
        if arguments.check:
            if not path.exists() or path.read_text(encoding="utf-8") != text:
                stale.append(name)
        else:
            path.write_text(text, encoding="utf-8")
    if stale:
        print(f"These screens changed: {', '.join(stale)}. Run docs/site/scripts/capture.py again.", file=sys.stderr)
        return 1
    print(f"{len(SCENES)} screens {'match' if arguments.check else 'written'}.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
