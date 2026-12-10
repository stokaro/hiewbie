#!/usr/bin/env python3
"""Reduce windows_header_workflow_replay.ps1 captures to publishable fields.

The raw captures contain complete HIEW screens and stay with the operator. This
script keeps the title format label and address, the function bar labels, the
number of non-empty panel rows, and whether the program quit.
"""

from __future__ import annotations

import argparse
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


def panel_rows(lines: list[str]) -> int | None:
    for index, line in enumerate(lines):
        if "╔" not in line:
            continue
        rows = 0
        for row in lines[index + 1 :]:
            if "╚" in row:
                break
            if row.count("║") >= 2 and row[row.index("║") + 1 : row.rindex("║")].strip():
                rows += 1
        return rows
    return None


def frame(raw: dict[str, object]) -> dict[str, object]:
    key = raw["action"]
    if "screen" not in raw:
        return {"key": key, "exited": raw.get("exited")}
    screen = str(raw["screen"])
    if not screen.strip():
        return {"key": key, "quit": True}
    lines = screen.split("\n")
    result: dict[str, object] = {"key": key, "title": title(lines), "footer": footer(lines)}
    rows = panel_rows(lines)
    if rows is not None:
        result["panel_rows"] = rows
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
        "fields": "title format label and address, function bar labels, non-empty panel rows",
        "runs": runs,
    }
    options.output.write_text(json.dumps(evidence, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"{len(runs)} paired runs")


if __name__ == "__main__":
    main()
