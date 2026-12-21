"""Generate and validate the HIEW scenario table in the requirement replay."""

from collections import defaultdict
from pathlib import Path
import re
import subprocess
import sys


MATRIX = ".agents/skills/hiew-ux/references/acceptance-matrix.md"
REFERENCE = "docs/reference/hiew-8.63.md"
LEDGER = "docs/compatibility-status.md"
TARGETS = "build/targets.json"
LOCK = "Cargo.lock"
HEADING = "## UX scenarios and reference evidence"
REPO = "https://github.com/stokaro/hiewbie/"
BLOB = REPO + "blob/"
REVISION = r"[0-9a-f]{40}"
UX_ID = r"UX-[A-Z]+-\d{2}"
MATRIX_ROW = re.compile(rf"^\| ({UX_ID}) \| (P\d+) \| ([^|\n]+) \|")


def pinned(root: Path, revision: str, path: str) -> str:
    """Read one original document without checking out or changing a branch."""
    if not re.fullmatch(REVISION, revision) or path not in (MATRIX, REFERENCE, LEDGER, TARGETS, LOCK):
        raise SystemExit("Expected a full Git revision and a scenario input.")
    result = subprocess.run(
        ["git", "show", f"{revision}:{path}"], cwd=root, capture_output=True,
        encoding="utf-8", check=False,
    )
    if result.returncode:
        raise SystemExit(f"Cannot verify {path} at {revision}. Use a checkout with that commit.")
    return result.stdout


def check_owner_history(root: Path, revision: str, commits: set[str]) -> None:
    """Check all the cited commits with one walk from the measured revision."""
    if not re.fullmatch(REVISION, revision):
        raise SystemExit("Expected a full Git revision.")
    result = subprocess.run(
        ["git", "rev-list", revision], cwd=root, capture_output=True, encoding="utf-8", check=False,
    )
    if result.returncode:
        raise SystemExit(f"Cannot read the measured history at {revision}.")
    missing = commits.difference(result.stdout.splitlines())
    if missing:
        raise SystemExit(f"Story commits outside the measured history: {sorted(missing)}")


def scenario_rows(matrix: str, reference: str, revision: str) -> dict[str, str]:
    """Pair each UX row with every H scenario and each additional qualification."""
    base = BLOB + revision + "/"
    evidence = defaultdict(list)
    for line, row in enumerate(reference.splitlines(), 1):
        if match := re.match(r"^\| (H\d{2}) \| [^|]+ \| [^|]+ \| ([^|]+) \|", row):
            label, scenarios = match.groups()
        elif match := re.match(rf"^\| ({UX_ID}) \|", row):
            label, scenarios = "Additional case", match[1]
        else:
            continue
        for name in scenarios.split(", "):
            evidence[name].append(f"[{label}]({base}{REFERENCE}?plain=1#L{line})")

    rows = {}
    for line, row in enumerate(matrix.splitlines(), 1):
        if match := MATRIX_ROW.match(row):
            name, priority, requirements = match.groups()
            if name in rows or not evidence[name]:
                raise SystemExit(f"Duplicate matrix row or missing evidence for {name}.")
            link = f"[{name}]({base}{MATRIX}?plain=1#L{line})"
            rows[name] = f"| {link} | {priority} | {requirements} | {', '.join(evidence[name])} |"
    return rows


def check_scenarios(report: str, matrix: str, reference: str, *, history: Path | None = None) -> str:
    """Check current associations offline, and exact line targets with Git history."""
    section = re.findall(rf"^{HEADING}\n(.*?)(?=^##? |\Z)", report, re.M | re.S)
    if len(section) != 1:
        raise SystemExit("Expected one UX scenario table in the requirement replay.")
    measured = re.findall(rf"\[measured revision\]\({re.escape(REPO)}commit/({REVISION})\)", report)
    if len(measured) != 1:
        raise SystemExit("Expected one measured revision in the requirement replay.")
    revision = measured[0]
    expected = scenario_rows(matrix, reference, revision)
    if history is not None:
        original = scenario_rows(
            pinned(history, revision, MATRIX), pinned(history, revision, REFERENCE), revision
        )
        if original.keys() != expected.keys():
            raise SystemExit(f"The UX scenarios have changed since {revision}. Rerun the report.")
    seen = set()
    for row in section[0].splitlines():
        if not row.startswith("|") or row in (
            "| Scenario | Priority | Requirements | Evidence and observations |",
            "| --- | --- | --- | --- |",
        ):
            continue
        match = re.match(rf"^\| \[({UX_ID})\]", row)
        if not match or match[1] not in expected:
            raise SystemExit(f"Unexpected UX scenario row in the requirement replay: {row}")
        name = match[1]
        if name in seen:
            raise SystemExit(f"Duplicate UX scenario in the requirement replay: {name}")
        seen.add(name)
        # Later edits can move the source rows without changing the observation.
        if without_positions(row) != without_positions(expected[name]):
            raise SystemExit(f"Wrong matrix or reference links for {name} in the requirement replay.")
        if history is not None and row != original.get(name):
            raise SystemExit(f"Incorrect source row for {name} at {revision}.")
    if seen != set(expected):
        raise SystemExit(f"Missing UX scenarios in the requirement replay: {sorted(expected.keys() - seen)}")
    return revision


def without_positions(row: str) -> str:
    return re.sub(r"#L[1-9]\d*\)", "#L1)", row)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("Usage: python3 scripts/replay_scenarios.py FULL_COMMIT")
    root = Path(__file__).resolve().parents[1]
    commit = sys.argv[1]
    for entry in scenario_rows(pinned(root, commit, MATRIX), pinned(root, commit, REFERENCE), commit).values():
        print(entry)
