#!/usr/bin/env python3
"""Reduce windows_header_workflow_replay.ps1 captures to publishable fields.

The raw captures contain complete HIEW screens and stay with the operator. This
script keeps the title format label and address, the function bar labels, the
number of non-empty panel rows, the highlighted panel row, and whether the
program quit.
"""

from __future__ import annotations

import argparse
import base64
import json
import re
from collections import defaultdict
from pathlib import Path

RUN = re.compile(r"(reference|candidate)-(\w+)-(.+)-(\d+x\d+)")
TITLE = re.compile(r"(?:(\S{1,4}?) ?)?([ .+])?([0-9A-F]{8}(?:`[0-9A-F]{8})?)")
FOOTER = re.compile(
    r"(\d{1,2})([A-Za-z][A-Za-z ]*?)(?=\s*\d{1,2}[A-Za-z]|\s*\d{1,2}\s|\s*$)"
)


def footer(lines: list[str]) -> list[str]:
    rows = [line for line in lines if line.strip()]
    if not rows:
        return []
    return [f"{number}{label.strip()}" for number, label in FOOTER.findall(rows[-1])]


def title(lines: list[str]) -> dict[str, object] | None:
    end = lines[0].find("│")
    if end < 0:
        return None
    cell = lines[0][max(0, end - 26) : end].strip()
    match = TITLE.fullmatch(cell)
    if not match:
        return {"unparsed": True}
    label, marker, address = match.groups()
    return {"label": label or "", "mapped": marker == ".", "address": address}


def panel(lines: list[str]) -> list[tuple[int, int]] | None:
    """Return (row, first interior column) for each line inside the first box."""
    for index, line in enumerate(lines):
        if "╔" not in line:
            continue
        interior = []
        for number, row in enumerate(lines[index + 1 :], index + 1):
            if "╚" in row:
                break
            if row.count("║") >= 2:
                interior.append((number, row.index("║") + 1))
        return interior
    return None


def selected_row(
    raw: dict[str, object], lines: list[str], interior: list[tuple[int, int]]
) -> int | None:
    """Index of the one non-empty panel row drawn with a distinct attribute."""
    encoded = raw.get("attributes_base64")
    columns = raw.get("columns")
    if not isinstance(encoded, str) or not isinstance(columns, int) or not interior:
        return None
    cells = base64.b64decode(encoded)
    attributes = []
    for row, column in interior:
        # HIEW pads the highlight inside the border, so sample the middle.
        middle = (column + lines[row].rindex("║")) // 2
        at = 2 * (row * columns + middle)
        if at + 1 >= len(cells):
            return None
        attributes.append(cells[at] | cells[at + 1] << 8)
    common = max(set(attributes), key=attributes.count)
    marked = [index for index, value in enumerate(attributes) if value != common]
    return marked[0] if len(marked) == 1 else None


def frame(raw: dict[str, object]) -> dict[str, object]:
    key = raw["action"]
    if "screen" not in raw:
        return {"key": key, "exited": raw.get("exited")}
    screen = str(raw["screen"])
    if not screen.strip():
        return {"key": key, "quit": True}
    lines = screen.split("\n")
    result: dict[str, object] = {"key": key, "title": title(lines), "footer": footer(lines)}
    interior = panel(lines)
    if interior is not None:
        filled = [
            (row, column)
            for row, column in interior
            if lines[row][column : lines[row].rindex("║")].strip()
        ]
        result["panel_rows"] = len(filled)
        selected = selected_row(raw, lines, filled)
        if selected is not None:
            result["selected_row"] = selected
    return result


def summarize(captures: Path) -> list[dict[str, object]]:
    runs: dict[tuple[str, str, str], dict[str, object]] = defaultdict(dict)
    for path in sorted(captures.glob("*.json")):
        match = RUN.fullmatch(path.stem)
        if not match:
            continue
        side, journey, fixture, size = match.groups()
        data = json.loads(path.read_text(encoding="utf-8-sig"))
        runs[(fixture, journey, size)][side] = [frame(item) for item in data["frames"]]
    return [
        {
            "fixture": fixture,
            "journey": journey,
            "size": size,
            "reference": sides.get("reference", "no capture"),
            "candidate": sides.get("candidate", "no capture"),
        }
        for (fixture, journey, size), sides in sorted(runs.items())
    ]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("captures", type=Path, help="directory with reference and candidate JSON")
    parser.add_argument("--candidate-captures", type=Path, help="replace candidate runs from here")
    parser.add_argument("--candidate-commit", required=True)
    parser.add_argument("--output", type=Path, required=True)
    options = parser.parse_args()

    runs = summarize(options.captures)
    if options.candidate_captures:
        fresh = {
            (run["fixture"], run["journey"], run["size"]): run["candidate"]
            for run in summarize(options.candidate_captures)
        }
        for run in runs:
            run["candidate"] = fresh.get((run["fixture"], run["journey"], run["size"]), "no capture")

    evidence = {
        "scenario": "H21 TE, ELF, and Mach-O header workflows",
        "reference": "registered HIEW 8.63 console build for Windows x86-64",
        "candidate_commit": options.candidate_commit,
        "candidate_target": "x86_64-pc-windows-msvc",
        "environment": "Windows Server 2022 container without network, ConPTY",
        "fixture_generator": "tests/fixtures/non_pe_header_workflows.rs",
        "replay": "scripts/windows_header_workflow_replay.ps1",
        "fields": "title format label and address, function bar labels, non-empty panel rows, highlighted panel row",
        "runs": runs,
    }
    options.output.write_text(json.dumps(evidence, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"{len(runs)} paired runs")


if __name__ == "__main__":
    main()
