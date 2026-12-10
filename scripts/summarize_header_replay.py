#!/usr/bin/env python3
"""Reduce windows_header_workflow_replay.ps1 captures to publishable fields.

The raw captures contain complete HIEW screens and stay with the operator. This
script keeps the title format label and address, the function bar labels, the
number of non-empty panel rows, the highlighted panel row, the panel frame's
position and size with the status in its bottom border, and whether the
program quit. Each run is one line, so a later replay shows as a line diff.
"""

from __future__ import annotations

import argparse
import base64
import json
import re
from collections import defaultdict
from pathlib import Path

RUN = re.compile(r"(reference|candidate)-(\w+)-(.+)-(\d+x\d+)")
# An optional Decode mode such as `a64`, the format label, and the address.
TITLE = re.compile(
    r"(?:([a-z][a-z0-9]{2}) +)?(?:([A-Z][A-Z0-9+?]{1,3}) ?)?([ .])?([0-9A-F]{8}(?:`[0-9A-F]{8})?)"
)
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
    mode, label, marker, address = match.groups()
    result: dict[str, object] = {"label": label or "", "mapped": marker == ".", "address": address}
    if mode:
        result["decode_mode"] = mode
    return result


LEFT = "║╟╠"
RIGHT = "║╢╣"


def top_box(lines: list[str]) -> tuple[int, int, int, int] | None:
    """(left, top, right, bottom) of the box drawn last.

    A table drawn over the header breaks the header's side borders, so the
    box with intact borders and the lowest top edge is the one in front.
    """
    found = []
    for top, line in enumerate(lines):
        for left, cell in enumerate(line):
            if cell != "╔":
                continue
            right = line.find("╗", left)
            if right < 0:
                continue
            for bottom, row in enumerate(lines[top + 1 :], top + 1):
                if row[left : left + 1] == "╚" and row[right : right + 1] == "╝":
                    found.append((left, top, right, bottom))
                    break
                if row[left : left + 1] not in LEFT or row[right : right + 1] not in RIGHT:
                    break
    if not found:
        return None
    return max(found, key=lambda edge: (edge[1], -(edge[2] - edge[0]) * (edge[3] - edge[1])))


def panel(lines: list[str], edges: tuple[int, int, int, int]) -> list[tuple[int, int, int]]:
    """Return (row, first interior column, right border) for each interior line."""
    left, top, right, bottom = edges
    return [(row, left + 1, right) for row in range(top + 1, bottom)]


def box(lines: list[str], edges: tuple[int, int, int, int]) -> str:
    """`x,y,width,height` of the box, then any bottom border status."""
    left, top, right, bottom = edges
    geometry = f"{left},{top},{right - left + 1},{bottom - top + 1}"
    status = lines[bottom][left + 1 : right].strip("═ ")
    # Keep a word such as "Offset out", never a path from a file dialog.
    return f"{geometry} {status}" if re.fullmatch(r"[A-Za-z ]+", status) else geometry


def selected_row(
    raw: dict[str, object], interior: list[tuple[int, int, int]]
) -> int | None:
    """Index of the one non-empty panel row drawn with a distinct attribute."""
    encoded = raw.get("attributes_base64")
    columns = raw.get("columns")
    if not isinstance(encoded, str) or not isinstance(columns, int) or not interior:
        return None
    cells = base64.b64decode(encoded)
    attributes = []
    for row, column, right in interior:
        # HIEW pads the highlight inside the border, so sample the middle.
        middle = (column + right) // 2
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
    edges = top_box(lines)
    if edges is not None:
        filled = [
            (row, column, right)
            for row, column, right in panel(lines, edges)
            if lines[row][column:right].strip()
        ]
        result["panel_rows"] = len(filled)
        selected = selected_row(raw, filled)
        if selected is not None:
            result["selected_row"] = selected
        result["box"] = box(lines, edges)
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

    footers: list[list[str]] = []

    def compact(item: dict[str, object]) -> list[object]:
        if item.get("quit"):
            return [item["key"], "quit"]
        if "exited" in item:
            return [item["key"], "exited"]
        heading = item.get("title")
        text = ""
        if isinstance(heading, dict):
            text = "{}{}{}{}".format(
                f"{heading['decode_mode']} " if "decode_mode" in heading else "",
                heading["label"],
                "." if heading["mapped"] else " ",
                heading["address"],
            ).strip()
        labels = item.get("footer", [])
        if labels not in footers:
            footers.append(labels)
        return [
            item["key"],
            text,
            footers.index(labels),
            item.get("panel_rows"),
            item.get("selected_row"),
            item.get("box"),
        ]

    for run in runs:
        for side in ("reference", "candidate"):
            if isinstance(run[side], list):
                run[side] = [compact(item) for item in run[side]]

    header = {
        "scenario": "H21 TE, ELF, and Mach-O header workflows",
        "reference": "registered HIEW 8.63 console build for Windows x86-64",
        "candidate_commit": options.candidate_commit,
        "candidate_target": "x86_64-pc-windows-msvc",
        "environment": "Windows Server 2022 container without network, ConPTY",
        "fixture_generator": "tests/fixtures/non_pe_header_workflows.rs",
        "replay": "scripts/windows_header_workflow_replay.ps1",
        "frame": [
            "key",
            "title: Decode mode, format label, '.' for a mapped address, address",
            "index into footers",
            "non-empty panel rows",
            "highlighted panel row",
            "panel frame: column,row,width,height and the bottom border status",
        ],
    }
    lines = ["{"]
    lines += [f"  {json.dumps(key)}: {json.dumps(value, ensure_ascii=False)}," for key, value in header.items()]
    lines.append('  "footers": [')
    lines += [f"    {json.dumps(labels)}," for labels in footers]
    lines[-1] = lines[-1].rstrip(",")
    lines.append("  ],")
    lines.append('  "runs": [')
    lines += [f"    {json.dumps(run, ensure_ascii=False, separators=(',', ':'))}," for run in runs]
    lines[-1] = lines[-1].rstrip(",")
    lines.append("  ]")
    lines.append("}")
    options.output.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"{len(runs)} paired runs")


if __name__ == "__main__":
    main()
