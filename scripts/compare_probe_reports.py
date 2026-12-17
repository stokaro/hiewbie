"""Compare paired HIEW reference and hiewbie probe reports cell by cell.

The input is the private output directory of windows_screen_comparison.ps1.
By default the result holds only coordinates, attribute codes, cursor
reports and counts, so it can be published as a sanitized measurement.
`--text` adds both screen rows for local review; never publish that output.
"""

from __future__ import annotations

import argparse
import base64
import json
import pathlib
import sys

# The program caption at the right end of the title differs by design.
CAPTION_COLUMN = 54


def load(path: pathlib.Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8-sig"))


def attributes(frame: dict) -> list[int]:
    raw = base64.b64decode(frame["attributes_base64"])
    return [raw[index] for index in range(0, len(raw), 2)]


def spans(columns: list[int]) -> list[list[int]]:
    """Group sorted columns into inclusive [first, last] runs."""
    runs: list[list[int]] = []
    for column in columns:
        if runs and runs[-1][1] + 1 == column:
            runs[-1][1] = column
        else:
            runs.append([column, column])
    return runs


def caret(frame: dict) -> dict:
    return {
        "position": frame["cursor"],
        "visible": frame.get("cursor_visible"),
        "size_percent": frame.get("cursor_size_percent"),
    }


def compare(reference: dict, candidate: dict, text: bool) -> list[dict]:
    frames = []
    for index, (left, right) in enumerate(zip(reference["frames"], candidate["frames"])):
        entry: dict = {"frame": index, "action": left.get("action")}
        if "screen" not in left or "screen" not in right:
            entry["exited"] = [left.get("exited"), right.get("exited")]
            frames.append(entry)
            continue
        width = left["columns"]
        left_rows = left["screen"].split("\n")
        right_rows = right["screen"].split("\n")
        left_attributes = attributes(left)
        right_attributes = attributes(right)
        rows = []
        for y, (left_row, right_row) in enumerate(zip(left_rows, right_rows)):
            columns = range(CAPTION_COLUMN if y == 0 else width)
            glyphs = [x for x in columns if left_row[x] != right_row[x]]
            colors = [
                x
                for x in columns
                if left_attributes[y * width + x] != right_attributes[y * width + x]
            ]
            if not glyphs and not colors:
                continue
            row: dict = {"y": y, "glyph_runs": spans(glyphs), "attribute_runs": spans(colors)}
            row["attributes"] = [
                [x, f"{left_attributes[y * width + x]:02X}", f"{right_attributes[y * width + x]:02X}"]
                for x in colors[:24]
            ]
            if text and glyphs:
                row["reference"] = left_row
                row["candidate"] = right_row
            rows.append(row)
        entry["rows"] = rows
        entry["caret"] = {"reference": caret(left), "candidate": caret(right)}
        frames.append(entry)
    return frames


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("directory", type=pathlib.Path)
    parser.add_argument("--text", action="store_true", help="include screen rows (private)")
    arguments = parser.parse_args()
    result = {}
    for reference_path in sorted(arguments.directory.glob("reference-*.json")):
        candidate_path = reference_path.with_name(
            "candidate-" + reference_path.name.removeprefix("reference-")
        )
        if not candidate_path.exists():
            continue
        name = reference_path.stem.removeprefix("reference-")
        result[name] = compare(load(reference_path), load(candidate_path), arguments.text)
    json.dump(result, sys.stdout, indent=1)
    sys.stdout.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
