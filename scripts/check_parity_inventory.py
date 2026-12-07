#!/usr/bin/env python3
"""Check the structural links among the three HIEW 8.63 evidence inventories."""

from collections import Counter
from pathlib import Path
import re


ROOT = Path(__file__).resolve().parents[1]
REQUIREMENT = r"[A-Z][A-Z0-9]*-\d{3}"


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def unique(label: str, identifiers: list[str]) -> set[str]:
    duplicates = sorted(name for name, count in Counter(identifiers).items() if count > 1)
    if duplicates:
        raise SystemExit(f"Duplicate {label} IDs: {', '.join(duplicates)}")
    return set(identifiers)


def check() -> None:
    definitions = re.findall(
        rf"^- \*\*({REQUIREMENT})\*\*:|^\| ({REQUIREMENT}) \|",
        read("docs/compatibility.md"),
        re.M,
    )
    contract = unique("requirement", [bullet or row for bullet, row in definitions])
    ledger = unique("status ledger", re.findall(
        rf"^\| ({REQUIREMENT}) \|", read("docs/compatibility-status.md"), re.M,
    ))
    if ledger != contract:
        raise SystemExit(f"Ledger coverage differs. Missing: {sorted(contract - ledger)}. "
                         f"Extra: {sorted(ledger - contract)}.")

    rows = re.findall(
        r"^\| (UX-[A-Z]+-\d{2}) \| [^|]+ \| ([^|]+) \|",
        read(".agents/skills/hiew-ux/references/acceptance-matrix.md"),
        re.M,
    )
    ux = unique("UX scenario", [name for name, _ in rows])
    for name, references in rows:
        for reference in references.split(","):
            match = re.fullmatch(r"([A-Z][A-Z0-9]*)-(\d{3})(?:\.\.(\d{3}))?", reference.strip())
            if not match:
                raise SystemExit(f"Invalid requirement reference in {name}: {reference.strip()}")
            prefix, first, last = match.groups()
            targets = {f"{prefix}-{number:03d}" for number in range(int(first), int(last or first) + 1)}
            if not targets or targets - contract:
                raise SystemExit(f"Invalid requirement range in {name}: {reference.strip()}. "
                                 f"Missing: {sorted(targets - contract)}.")

    scenarios = unique("reference scenario", re.findall(
        r"^\| (H\d{2}) \|", read("docs/reference/hiew-8.63.md"), re.M,
    ))
    missing = {f"H{number:02d}" for number in range(1, 26)} - scenarios
    if missing:
        raise SystemExit(f"Reference scenarios missing: {sorted(missing)}")
    if len(contract) < 156 or len(ux) < 48:
        raise SystemExit(f"Inventories below the original scope: {len(contract)} requirements, "
                         f"{len(ux)} UX scenarios.")
    print(f"Validated {len(contract)} requirement IDs, {len(ux)} UX IDs, "
          f"and {len(scenarios)} reference scenario IDs.")


if __name__ == "__main__":
    check()
