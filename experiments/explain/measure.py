#!/usr/bin/env python3
"""Compare the strategies without a model: which known facts are in the context, and how long it is."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import sys
import time

from context import STRATEGIES, Function, Recording, collect

CORPUS = Path(__file__).resolve().parent / "corpus"


def measure() -> dict:
    cases = json.loads((CORPUS / "cases.json").read_text())
    sources = {name: Recording(CORPUS / f"{name}.session.json") for name in ("x86_64", "aarch64")}
    result = {}
    variants = [(strategy, True) for strategy in STRATEGIES] + [("window", False), ("blocks", False)]
    for strategy, references in variants:
        records = {}
        for name, case in cases.items():
            source = sources[name.split("/")[0]]
            context = collect(source, case["cursor"], strategy, references=references)
            missing = [fact for fact, place in case["facts"].items() if not context.covers(place["offset"], place["length"])]
            reached = Function(source, case["cursor"]).rows
            disclosed = any(line.startswith("the target of") for line in context.omitted)
            records[name] = {
                "facts": len(case["facts"]), "missing": missing, "characters": len(context.text()),
                "rows": len(context.rows), "wrong_rows": sum(row.offset not in reached for row in context.rows),
                "unknown_disclosed": disclosed if case["unknown"] else None,
            }
        result[strategy + ("" if references else " without references")] = records
    return result


def table(result: dict) -> str:
    lines = ["| Strategy | Facts | Cases with all facts | Characters, median and largest | Rows that are no code or not reached |",
             "| --- | --- | --- | --- | --- |"]
    for strategy, records in result.items():
        values = list(records.values())
        facts, missing = sum(r["facts"] for r in values), sum(len(r["missing"]) for r in values)
        sizes = sorted(r["characters"] for r in values)
        lines.append(f"| `{strategy}` | {facts - missing} of {facts} | {sum(not r['missing'] for r in values)} of {len(values)} "
                     f"| {sizes[len(sizes) // 2]}, {sizes[-1]} | {sum(r['wrong_rows'] for r in values)} |")
    return "\n".join(lines)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="compare with results/context.json")
    arguments = parser.parse_args()
    started = time.perf_counter()
    result = measure()
    spent = (time.perf_counter() - started) / sum(map(len, result.values()))
    path = CORPUS.parent / "results/context.json"
    text = json.dumps(result, indent=1) + "\n"
    if arguments.check:
        if path.read_text() != text:
            sys.exit("results/context.json is out of date")
    else:
        path.parent.mkdir(exist_ok=True)
        path.write_text(text)
    print(table(result))
    print(f"\n{spent * 1000:.1f} ms for one context")


if __name__ == "__main__":
    main()
