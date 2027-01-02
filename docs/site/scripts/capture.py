#!/usr/bin/env python3
"""Capture the terminal screens of the documentation site.

    python3 docs/site/scripts/capture.py target/debug/hiewbie
    python3 docs/site/scripts/capture.py --check target/debug/hiewbie

A tour of src/data/tours.json runs the program in a pseudo-terminal on the
sample ELF of the web editor. Each step sends its keys and stores the frame in
src/data/screens. The pages show the same keys and draw the frame as text, so
it stays sharp and a screen reader can read it. The tour then compares the
files that the program wrote.
"""

from __future__ import annotations

import argparse
import json
import re
import shutil
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

SITE = Path(__file__).resolve().parents[1]
ROOT = SITE.parents[1]
SCREENS = SITE / "src/data/screens"
sys.path.insert(0, str(ROOT / "scripts"))

import pty_smoke  # noqa: E402

WIDTH, HEIGHT = 80, 25
TOURS = SITE / "src/data/tours.json"
QUIET_SECONDS, CHECK_SECONDS, TOUR_SECONDS = 0.5, 10.0, 90.0

FUNCTION_KEYS = dict(zip(range(1, 13), (11, 12, 13, 14, 15, 17, 18, 19, 20, 21, 23, 24)))
NAMED_KEYS = {
    "Enter": b"\r", "Esc": b"\x1b", "Tab": b"\t", "Backspace": b"\x7f", "Space": b" ", "Delete": b"\x1b[3~",
    "Up": b"\x1b[A", "Down": b"\x1b[B", "Right": b"\x1b[C", "Left": b"\x1b[D", "Home": b"\x1b[H", "End": b"\x1b[F",
    "Ctrl+Home": b"\x1b[1;5H", "Ctrl+End": b"\x1b[1;5F", "Insert": b"\x1b[2~",
    "PageUp": b"\x1b[5~", "PageDown": b"\x1b[6~",
}  # fmt: skip
MODIFIERS = {"Shift": 2, "Alt": 3, "Ctrl": 5}


def key_bytes(key: str) -> bytes:
    """What a terminal sends for a key of tours.json. A leading quote marks typed text."""
    if key.startswith('"'):
        return key[1:].encode()
    if key in NAMED_KEYS:
        return NAMED_KEYS[key]
    modifier, _, name = key.rpartition("+")
    if re.fullmatch(r"F\d+", name):
        number = FUNCTION_KEYS[int(name[1:])]
        return f"\x1b[{number};{MODIFIERS[modifier]}~".encode() if modifier else f"\x1b[{number}~".encode()
    if modifier == "Alt" and len(name) == 1:
        return b"\x1b" + name.lower().encode()
    if modifier == "Ctrl" and len(name) == 1:
        return bytes([ord(name.upper()) & 0x1F])
    if len(key) == 1:
        return key.encode()
    raise ValueError(f"tours.json has the unknown key {key!r}")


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


# What a release, another computer or the next run changes: the version in the
# title, the two folders of the list of extensions, where the second one is in
# the lower border, and the number of a shared session.
CHANGING = (
    (re.compile(r"hiewbie( \d+\.\d+\.\d+)"), " "),
    (re.compile(r"║ No HEM modules( in .*?)║"), " "),
    (re.compile(r"╚═*([^═╝]+extensions)═*╝"), "═"),
    (re.compile(r"hiewbie --mcp --session( \d+)"), " "),
)


def without_host(cells: list[tuple[str, int, int]]) -> list[tuple[str, int, int]]:
    """Fill the text that differs between computers, so the figures stay the same."""
    text = "".join(cell[0] for cell in cells)
    for pattern, filler in CHANGING:
        if match := pattern.search(text):
            for column in range(*match.span(1)):
                cells[column] = (filler, *cells[column][1:])
    return cells


def frame_text(session: pty_smoke.PtySession) -> str:
    rows = [runs(without_host(row)) for row in screen(bytes(session.output))]
    return json.dumps({"rows": rows}, ensure_ascii=False, separators=(",", ":")).replace("]],[[", "]],\n[[") + "\n"


def last_frame(session: pty_smoke.PtySession, stored: str | None) -> str:
    """The frame of a step: the stored one as soon as it appears, or the frame that stays."""
    if stored is None:
        time.sleep(QUIET_SECONDS)
        session.read_available()
        return frame_text(session)
    deadline = time.monotonic() + CHECK_SECONDS
    while (frame := frame_text(session)) != stored and time.monotonic() < deadline:
        session.read_available(0.1)
    return frame


def compare_files(directory: Path, name: str, files: dict[str, dict]) -> None:
    for file, expected in files.items():
        path = directory / file
        if not path.exists():
            raise SystemExit(f"{name}: the program did not write {file}")
        start = int(expected.get("at", "0"), 16)
        wanted = expected["text"].encode() if "text" in expected else bytes.fromhex(expected["bytes"])
        found = path.read_bytes()
        found = found[start : start + len(wanted)] if "at" in expected else found
        if found != wanted:
            raise SystemExit(f"{name}: {file} has {found!r} at {start:X}, not {wanted!r}")


def walk(binary: Path, name: str, tour: dict, check: bool) -> list[str]:
    """Run a tour, write or compare the frame of each step and return the steps that differ."""
    changed = []
    with tempfile.TemporaryDirectory(prefix="hiewbie-site-") as temporary:
        directory = Path(temporary)
        made = subprocess.run(
            ["node", str(SITE / "scripts/sample.mjs"), temporary], check=True, capture_output=True, text=True
        )
        sample = Path(made.stdout.strip())
        if "file" in tour:
            sample = sample.rename(directory / tour["file"])
        for source in tour.get("copies", []):
            shutil.copy(ROOT / source, directory)
        pty_smoke.WIDTH, pty_smoke.HEIGHT = WIDTH, HEIGHT
        settings = {
            "XDG_CONFIG_HOME": f"{directory}/config",
            "XDG_STATE_HOME": f"{directory}/state",
            # The list of extensions says when the helper for HEM modules is
            # missing. No tour runs it, so any file will do.
            "HIEWBIE_HEM_HOST": str(binary),
        }
        with pty_smoke.PtySession(
            binary,
            sample,
            name,
            editor_options=tuple(tour["options"]),
            editor_environment=settings,
            session_seconds=TOUR_SECONDS,
        ) as session:
            for step in tour["steps"]:
                for key in step["keys"]:
                    session.send(key_bytes(key), f"{step['id']}: {key}", require_output=False)
                if not step.get("screen", True):
                    # The message of this step names the temporary directory.
                    last_frame(session, None)
                    continue
                path = SCREENS / f"{name}-{step['id']}.json"
                stored = path.read_text(encoding="utf-8") if check and path.exists() else None
                frame = last_frame(session, stored)
                if not check:
                    path.write_text(frame, encoding="utf-8")
                elif frame != stored:
                    changed.append(path.stem)
        compare_files(directory, name, tour.get("files", {}))
    return changed


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("binary", type=Path)
    parser.add_argument("tours", nargs="*", help="only these tours")
    parser.add_argument("--check", action="store_true", help="compare with the stored screens")
    arguments = parser.parse_args()
    tours = json.loads(TOURS.read_text(encoding="utf-8"))
    chosen = arguments.tours or list(tours)
    names = {
        f"{name}-{step['id']}" for name, tour in tours.items() for step in tour["steps"] if step.get("screen", True)
    }
    SCREENS.mkdir(parents=True, exist_ok=True)
    unused = sorted(path.stem for path in SCREENS.glob("*.json") if path.stem not in names)
    if not arguments.check:
        for name in unused:
            (SCREENS / f"{name}.json").unlink()
    with ThreadPoolExecutor(max_workers=4) as pool:
        runs_of = [pool.submit(walk, arguments.binary.resolve(), name, tours[name], arguments.check) for name in chosen]
        changed = [step for run in runs_of for step in run.result()]
    if arguments.check and (changed or unused):
        for name in changed:
            print(f"The screen {name} changed.", file=sys.stderr)
        for name in unused:
            print(f"No tour has the screen {name}.", file=sys.stderr)
        print("Look at the difference, then run docs/site/scripts/capture.py again.", file=sys.stderr)
        return 1
    count = sum(step.get("screen", True) for name in chosen for step in tours[name]["steps"])
    print(f"{len(chosen)} tours, {count} screens {'match' if arguments.check else 'written'}.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
