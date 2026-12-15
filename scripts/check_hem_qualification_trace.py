#!/usr/bin/env python3
"""Compare one portable HEM qualification trace with its reviewed baseline."""

from __future__ import annotations

import argparse
import json
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def engine_revision(lock: Path = ROOT / "Cargo.lock") -> str:
    packages = tomllib.loads(lock.read_text(encoding="utf-8"))["package"]
    matches = [
        package["source"].rsplit("#", 1)[-1]
        for package in packages
        if package["name"] == "win32"
        and package.get("source", "").startswith("git+https://github.com/stokaro/retrowin32")
    ]
    if len(matches) != 1:
        raise ValueError(f"expected one pinned retrowin32 win32 package, found {len(matches)}")
    return matches[0]


def trace_lines(path: Path) -> list[str]:
    lines = [line.rstrip("\n") for line in path.read_text(encoding="utf-8").splitlines()]
    if any(not line or line.count("\t") < 2 for line in lines):
        raise ValueError(f"{path} contains a malformed qualification trace line")
    if lines != sorted(set(lines)):
        raise ValueError(f"{path} is not a sorted, duplicate-free qualification trace")
    return lines


def compare(record: dict, profile: str, actual: list[str], revision: str) -> list[str]:
    problems = []
    expected_revision = record.get("engine", {}).get("revision")
    if expected_revision != revision:
        problems.append(
            f"retrowin32 pin changed: baseline {expected_revision!r}, Cargo.lock {revision!r}; "
            "replay every qualified profile and review every trace"
        )
    profiles = record.get("profiles", {})
    if profile not in profiles:
        problems.append(f"qualification baseline has no profile {profile!r}")
        return problems
    expected = profiles[profile].get("trace", [])
    if expected != sorted(set(expected)):
        problems.append(f"baseline trace for {profile!r} is not sorted and duplicate-free")
        return problems
    added = sorted(set(actual) - set(expected))
    removed = sorted(set(expected) - set(actual))
    if added:
        problems.append("newly reached operations:\n  " + "\n  ".join(added))
    if removed:
        problems.append("operations no longer reached:\n  " + "\n  ".join(removed))
    return problems


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--record", type=Path, default=ROOT / "docs/evidence/hem/portable-qualified-traces.json")
    parser.add_argument("--profile", required=True)
    parser.add_argument("--trace", type=Path, required=True)
    arguments = parser.parse_args()

    record = json.loads(arguments.record.read_text(encoding="utf-8"))
    problems = compare(record, arguments.profile, trace_lines(arguments.trace), engine_revision())
    if problems:
        print(f"portable HEM qualification drift for {arguments.profile}:", file=sys.stderr)
        print("\n".join(problems), file=sys.stderr)
        raise SystemExit(1)
    print(f"portable HEM qualification trace matches: {arguments.profile}")


if __name__ == "__main__":
    main()
