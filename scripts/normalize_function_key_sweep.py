#!/usr/bin/env python3
"""Reduce private function-key sweep reports to comparable results.

`windows_function_key_sweep.ps1` writes one JSON report per editor and state.
This script keeps only the footer labels, the disabled slots
and the class of each key's effect, so the result can be committed without
screen text. A window is identified by its frame position and size.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

# A Hex or Decode row: scrollbar cell, space, eight-digit offset.
DOCUMENT_ROW = re.compile(r"^. [0-9A-F]{8}:")
LAYERS = ("plain", "shift", "ctrl", "alt")
# Held pairs of modifiers. Reports from before they were recorded lack them.
PAIRS = ("ctrl+alt", "ctrl+shift", "alt+shift")
# Console attribute of an unavailable footer label.
DISABLED = {"37"}


def footer_slots(footer: str, attributes: str) -> dict:
    """Split a footer into numbered slots and the slots drawn as unavailable."""
    labels: list[str] = []
    disabled: list[int] = []
    starts = []
    position = 0
    for number in range(1, 13):
        token = f" {number}" if number < 10 else str(number)
        found = footer.find(token, position)
        if found < 0:
            break
        start = found + (1 if number < 10 else 0)
        starts.append((number, start, start + len(str(number))))
        position = start + len(str(number))
    for index, (number, _, label_start) in enumerate(starts):
        end = starts[index + 1][1] if index + 1 < len(starts) else len(footer)
        # HIEW shades the cells after the last slot of a wide bar.
        labels.append(footer[label_start:end].strip().rstrip("▒").strip())
        cell = attributes[label_start * 2:label_start * 2 + 2] if attributes else ""
        if cell in DISABLED:
            disabled.append(number)
    return {"labels": labels, "disabled": disabled}


def windows(rows: list[str]) -> list[tuple[int, int, int, int]]:
    """Double-framed windows as (row, column, width, height)."""
    found = []
    for y, row in enumerate(rows):
        for match in re.finditer("╔", row):
            x = match.start()
            right = row.find("╗", x)
            if right < 0:
                continue
            for bottom in range(y + 1, len(rows)):
                if len(rows[bottom]) > x and rows[bottom][x] == "╚":
                    found.append((y, x, right - x + 1, bottom - y + 1))
                    break
    return found


def read_frame(path: Path, height: int) -> list[str] | None:
    if not path.is_file():
        return None
    text = path.read_text(encoding="utf-8-sig")
    return [row.rstrip("\r") for row in text.split("\n")[:height]]


def window(facts: dict, height: int) -> str | None:
    """Only numeric rectangles inside this console may enter an effect label."""
    box = facts.get("opened")
    if box is None:
        return None
    if not isinstance(box, list) or len(box) != 4 or any(type(n) is not int for n in box):
        raise ValueError("Invalid window coordinates")
    y, x, width, depth = box
    if (min(y, x) < 0 or min(width, depth) < 2 or y + depth > height
            or x + width > {25: 80, 35: 100}[height]):
        raise ValueError("Window outside the measured console")
    return f"{y},{x} {width}x{depth}"


def classify(case: dict, before: list[str] | None, after: list[str] | None, height: int) -> str:
    """Name what a key did without recording the cells it drew."""
    if case.get("exited"):
        return "exit"
    if case.get("settled") is False:
        return "unsettled"
    if case.get("unchanged"):
        return "none"
    rows = list(case.get("changed_rows", []))
    status, footer = height - 2, height - 1
    facts = case.get("geometry")
    if facts is not None:
        if opened := window(facts, height):
            return f"window {opened}"
        if facts.get("closed"):
            return "closed"
        document_row = facts.get("document_row", False)
    elif before is not None and after is not None:
        opened = [box for box in windows(after) if box not in windows(before)]
        if opened:
            row, column, width, depth = min(opened)
            return f"window {row},{column} {width}x{depth}"
        if windows(before) and not windows(after):
            return "closed"
        document_row = DOCUMENT_ROW.match(after[status])
    else:
        document_row = False
    if status in rows and document_row:
        # A status line from the starting state was replaced by document bytes.
        rows.remove(status)
        if not rows:
            return "none"
    if rows == [status]:
        return "notice"
    if set(rows) <= {0}:
        return "title"
    if set(rows) <= {0, footer}:
        return "footer"
    return "view"


def load_state(directories: list[Path], state: str) -> tuple[dict, dict, dict, Path | None]:
    baseline: dict = {}
    held: dict = {}
    cases: dict = {}
    frames = None
    for directory in directories:
        report = directory / f"{state}.json"
        if not report.is_file():
            continue
        data = json.loads(report.read_text(encoding="utf-8-sig"))
        if data.get("baseline"):
            baseline, held = data["baseline"], data["held_layers"]
            frames = directory / "frames"
        for case in data.get("cases") or []:
            cases[case["key"]] = (case, directory / "frames")
    return baseline, held, cases, frames


def held_layer(state: str, layer: str, data: dict, frames: Path | None, height: int) -> dict:
    """Footer slots of a held layer, and a window it opened."""
    result = footer_slots(data["footer"], data["footer_attributes"])
    result["body_unchanged"] = data["body_unchanged"]
    if "geometry" in data:
        if opened := window(data["geometry"], height):
            result["window"] = opened
    elif frames is not None and not data["body_unchanged"]:
        before = read_frame(frames / f"{state}-baseline.txt", height)
        after = read_frame(frames / f"{state}-held-{layer.replace('+', '-')}.txt", height)
        if before is not None and after is not None:
            opened = [box for box in windows(after) if box not in windows(before)]
            if opened:
                row, column, width, depth = min(opened)
                result["window"] = f"{row},{column} {width}x{depth}"
    if data.get("release_restores") is False:
        result["release_restores"] = False
    return result


def editor_state(directories: list[Path], state: str, height: int) -> dict:
    baseline, held, cases, frames = load_state(directories, state)
    if not baseline:
        raise SystemExit(f"No {state} report in {', '.join(map(str, directories))}")
    footers = {"plain": footer_slots(baseline["footer"], baseline["footer_attributes"])}
    for layer in LAYERS[1:] + PAIRS:
        if layer in held:
            footers[layer] = held_layer(state, layer, held[layer], frames, height)
    effects = {}
    for key, (case, directory) in cases.items():
        before = after = None
        # Read older reports with their own starting frame only.
        if "geometry" not in case:
            before = read_frame(directory / f"{state}-baseline.txt", height)
            after = read_frame(directory / f"{state}-{key.replace('+', '-')}.txt", height)
        effects[key] = classify(case, before, after, height)
        if not case.get("source_bytes_unchanged", True):
            effects[key] += " changed-bytes"
    return {"footers": footers, "effects": effects}


def compare(reference: list[Path], candidate: list[Path], states: list[str], height: int) -> dict:
    result = {}
    for state in states:
        left = editor_state(reference, state, height)
        right = editor_state(candidate, state, height)
        keys = {}
        for key, effect in left["effects"].items():
            other = right["effects"].get(key, "missing")
            keys[key] = [effect, other]
        result[state] = {
            "footers": {"reference": left["footers"], "candidate": right["footers"]},
            "keys": keys,
            "matching_keys": sum(1 for pair in keys.values() if pair[0] == pair[1]),
        }
    return result


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reference", type=Path, nargs="+", required=True)
    parser.add_argument("--candidate", type=Path, nargs="+", required=True)
    parser.add_argument("--rows", type=int, choices=(25, 35), required=True)
    parser.add_argument("--state", nargs="+", required=True)
    arguments = parser.parse_args(argv)
    json.dump(compare(arguments.reference, arguments.candidate, arguments.state, arguments.rows),
              sys.stdout, ensure_ascii=False, indent=1)
    print()
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
