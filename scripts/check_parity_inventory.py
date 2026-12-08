#!/usr/bin/env python3
"""Check the structural links among the HIEW 8.63 evidence inventories."""

import argparse
from collections import Counter
import json
from pathlib import Path
import re


ROOT = Path(__file__).resolve().parents[1]
REQUIREMENT = r"[A-Z][A-Z0-9]*-\d{3}"
REFERENCE = "docs/reference/hiew-8.63.md"
DIALOG_INVENTORY = "docs/reference/native-dialog-functions.md"
ISSUE_LINK = re.compile(r"\[#([1-9]\d*)\]\(https://github\.com/stokaro/hiewbie/issues/\1\)")
EVIDENCE_LINK = re.compile(r"\[(Windows|Candidate|Open oracle): ([^\]]+)\]\(([^()\s]+)\)")


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def unique(label: str, identifiers: list[str]) -> set[str]:
    duplicates = sorted(name for name, count in Counter(identifiers).items() if count > 1)
    if duplicates:
        raise SystemExit(f"Duplicate {label} IDs: {', '.join(duplicates)}")
    return set(identifiers)


def markdown_anchors(text: str) -> set[str]:
    prose = re.sub(r"^```[^\n]*\n.*?^```[ \t]*$", "", text, flags=re.M | re.S)
    headings = re.findall(r"^#{1,6} +([^\n]+)$", prose, re.M)
    return {
        re.sub(r"[^\w -]", "", heading.lower()).strip().replace(" ", "-")
        for heading in headings
    }


def check_evidence_link(scenario: str, link: str, reference: str) -> None:
    match = EVIDENCE_LINK.fullmatch(link)
    if not match:
        raise SystemExit(f"Invalid evidence link in {scenario}: {link}")
    _, _, destination = match.groups()
    path, separator, anchor = destination.partition("#")
    if (path and not path.startswith("../evidence/")) or (not path and not anchor):
        raise SystemExit(
            f"Expected a local evidence file or reference heading in {scenario}: {destination}"
        )
    if path:
        evidence_file = (ROOT / REFERENCE).parent / path
        evidence_root = (ROOT / "docs/evidence").resolve()
        if evidence_root not in evidence_file.resolve().parents or not evidence_file.is_file():
            raise SystemExit(f"Missing evidence file in {scenario}: {path}")
        if separator:
            if evidence_file.suffix != ".md":
                raise SystemExit(f"Evidence anchor in {scenario} requires Markdown: {destination}")
            reference = evidence_file.read_text(encoding="utf-8")
    if separator and anchor not in markdown_anchors(reference):
        raise SystemExit(f"Missing evidence heading in {scenario}: {destination}")


def check_owned_evidence(
    name: str, issue_links: str, evidence_links: str, reference: str, issue_index: set[int] | None
) -> set[int]:
    issues = []
    for link in issue_links.split(", "):
        match = ISSUE_LINK.fullmatch(link)
        if not match:
            raise SystemExit(f"Invalid implementation issue in {name}: {link}")
        number = int(match[1])
        if issue_index is not None and number not in issue_index:
            raise SystemExit(f"Implementation issue #{number} in {name} is absent from the issue index")
        issues.append(match[1])
    issue_numbers = unique(f"{name} implementation issue", issues)
    for link in sorted(unique(f"{name} evidence link", evidence_links.split(", "))):
        check_evidence_link(name, link, reference)
    return {int(number) for number in issue_numbers}


def check_reference_scenarios(
    reference: str, ux: set[str], issue_index: set[int] | None
) -> tuple[set[str], set[str]]:
    rows = re.findall(r"^\| (H\d{2}) \| (.*) \|$", reference, re.M)
    scenarios = unique("reference scenario", [name for name, _ in rows])
    missing = {f"H{number:02d}" for number in range(1, 26)} - scenarios
    if missing:
        raise SystemExit(f"Reference scenarios missing: {sorted(missing)}")
    covered_ux = set()
    for name, row in rows:
        cells = row.split(" | ")
        if len(cells) != 5 or any(not cell.strip() for cell in cells):
            raise SystemExit(
                f"Incomplete reference scenario {name}: expected action, source, UX rows, issues, and evidence"
            )
        _, _, ux_links, issue_links, evidence_links = cells
        linked_ux = unique(f"{name} UX link", ux_links.split(", "))
        unknown_ux = linked_ux - ux
        if unknown_ux:
            raise SystemExit(f"Unknown UX row in {name}: {', '.join(sorted(unknown_ux))}")
        check_owned_evidence(name, issue_links, evidence_links, reference, issue_index)
        covered_ux.update(linked_ux)
    return scenarios, covered_ux


def check_ux_coverage(reference: str, ux: set[str], issue_index: set[int] | None = None) -> set[str]:
    scenarios, covered_ux = check_reference_scenarios(reference, ux, issue_index)
    rows = re.findall(r"^\| (UX-[A-Z]+-\d{2}) \| (.*) \|$", reference, re.M)
    qualification = unique("qualification scenario", [name for name, _ in rows])
    unknown = qualification - ux
    if unknown:
        raise SystemExit(f"Unknown UX rows in qualification cases: {', '.join(sorted(unknown))}")
    for name, row in rows:
        cells = row.split(" | ")
        if len(cells) != 3 or any(not cell.strip() for cell in cells):
            raise SystemExit(f"Incomplete qualification case {name}: expected scope, issues, and evidence")
        _, issue_links, evidence_links = cells
        check_owned_evidence(name, issue_links, evidence_links, reference, issue_index)
    missing = ux - covered_ux - qualification
    if missing:
        raise SystemExit(f"UX rows without reference or qualification cases: {', '.join(sorted(missing))}")
    return scenarios


def check_open_questions(
    reference: str, scenarios: set[str], issue_index: set[int] | None, open_issues: set[int] | None
) -> int:
    section = re.search(r"^### Unresolved reference questions\n(.*?)(?=^#{1,6} |\Z)", reference, re.M | re.S)
    if section is None:
        raise SystemExit("Missing unresolved reference question inventory")
    header = "| Question | Scenario | Procedure and result to record | Open owners | Evidence boundary |"
    divider = "| --- | --- | --- | --- | --- |"
    questions = []
    for line in section[1].splitlines():
        if not line.startswith("|") or line in (header, divider):
            continue
        row = re.fullmatch(r"\| ([a-z0-9]+(?:-[a-z0-9]+)+) \| (.*) \|", line)
        if row is None:
            raise SystemExit(f"Invalid unresolved reference question row: {line}")
        question, body = row.groups()
        cells = body.split(" | ")
        if len(cells) != 4 or any(not cell.strip() for cell in cells):
            raise SystemExit(f"Incomplete unresolved reference question {question}")
        scenario, _, issue_links, evidence = cells
        if scenario not in scenarios:
            raise SystemExit(f"Unknown scenario in unresolved reference question {question}: {scenario}")
        owners = check_owned_evidence(question, issue_links, evidence, reference, issue_index)
        if open_issues is not None and owners.isdisjoint(open_issues):
            raise SystemExit(f"No open owner for unresolved reference question {question}")
        questions.append(question)
    return len(unique("unresolved reference question", questions))


def check_dialog_inventory(text: str, scenarios: set[str]) -> int:
    header = "| Context | Reference | Bindings |"
    divider = "| --- | --- | --- |"
    contexts = []
    for line in text.splitlines():
        if not line.startswith("| ") or line in (header, divider):
            continue
        row = re.fullmatch(r"\| (.+?) \| (.+?) \| (.+) \|", line)
        if not row:
            raise SystemExit(f"Invalid native dialog inventory row: {line}")
        context, references, bindings = row.groups()
        if not context.strip() or not bindings.strip():
            raise SystemExit(f"Incomplete native dialog inventory row: {line}")
        contexts.append(context)
        targets = []
        for reference in references.split(", "):
            span = re.fullmatch(r"H(\d{2})(?:–H(\d{2}))?", reference)
            if not span:
                raise SystemExit(f"Invalid scenario reference in {context}: {reference}")
            first, last = span.groups()
            if last is not None and int(last) < int(first):
                raise SystemExit(f"Reversed scenario range in {context}: {reference}")
            targets.extend(f"H{number:02d}" for number in range(int(first), int(last or first) + 1))
        unknown = unique(f"{context} scenario link", targets) - scenarios
        if unknown:
            raise SystemExit(f"Unknown scenario in {context}: {', '.join(sorted(unknown))}")
    if not contexts:
        raise SystemExit("Native dialog inventory has no contexts")
    return len(unique("native dialog context", contexts))


def load_issue_index(path: Path) -> set[int]:
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        raise SystemExit(f"Cannot load the issue index: {error}") from error
    if not isinstance(data, list) or not data or any(
        not isinstance(row, dict) or type(row.get("number")) is not int or row["number"] < 1
        for row in data
    ):
        raise SystemExit("The issue index must be a nonempty array of GitHub issue numbers")
    return {int(number) for number in unique("issue index", [str(row["number"]) for row in data])}


def check(issue_index: set[int] | None = None, open_issues: set[int] | None = None) -> None:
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

    reference = read(REFERENCE)
    scenarios = check_ux_coverage(reference, ux, issue_index)
    questions = check_open_questions(reference, scenarios | ux, issue_index, open_issues)
    dialogs = check_dialog_inventory(read(DIALOG_INVENTORY), scenarios)
    if len(contract) < 156 or len(ux) < 48:
        raise SystemExit(f"Inventories below the original scope: {len(contract)} requirements, "
                         f"{len(ux)} UX scenarios.")
    print(f"Validated {len(contract)} requirement IDs, {len(ux)} UX IDs, "
          f"{len(scenarios)} reference scenario IDs, {questions} unresolved reference questions, "
          f"and {dialogs} native dialog contexts.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--issue-index", type=Path, help="GitHub issue list JSON with a number field")
    parser.add_argument("--open-issue-index", type=Path, help="GitHub open issue list JSON with a number field")
    options = parser.parse_args()
    check(
        load_issue_index(options.issue_index) if options.issue_index is not None else None,
        load_issue_index(options.open_issue_index) if options.open_issue_index is not None else None,
    )
