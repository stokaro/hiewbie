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
HELP_AUDIT_COUNTS = (87, 27)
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


def check_ui_evidence(ledger: str) -> None:
    """Keep independent workflows out of a single, frequently edited table cell."""
    for name in ("UI-005", "UI-008", "UI-011"):
        row = re.search(
            rf"^\| {name} \| [^|\n]+ \| \[[^|\]\n]+\]\(#([a-z0-9-]+)\) \|$",
            ledger, re.M,
        )
        section = re.search(
            rf"^(### {name} [^\n]+)\n(.*?)(?=^#{{1,3}} |\Z)", ledger, re.M | re.S,
        )
        if (not row or not section or row[1] not in markdown_anchors(section[1])
                or not re.search(r"^#### .+", section[2], re.M)):
            raise SystemExit(f"{name} must link to its own evidence section. "
                             "Edit the workflow under its heading.")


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


def check_issue_owners(name: str, issue_links: str, issue_index: set[int] | None) -> set[int]:
    issues = []
    for link in issue_links.split(", "):
        match = ISSUE_LINK.fullmatch(link)
        if not match:
            raise SystemExit(f"Invalid implementation issue in {name}: {link}")
        number = int(match[1])
        if issue_index is not None and number not in issue_index:
            raise SystemExit(f"Implementation issue #{number} in {name} is absent from the issue index")
        issues.append(match[1])
    return {int(number) for number in unique(f"{name} implementation issue", issues)}


def check_owned_evidence(
    name: str, issue_links: str, evidence_links: str, reference: str, issue_index: set[int] | None
) -> set[int]:
    owners = check_issue_owners(name, issue_links, issue_index)
    for link in sorted(unique(f"{name} evidence link", evidence_links.split(", "))):
        check_evidence_link(name, link, reference)
    return owners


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


def check_help_audit(reference: str, scenarios: set[str], issue_index: set[int] | None) -> int:
    section = re.search(r"^### Contextual Help audit\n(.*?)(?=^#{1,6} |\Z)", reference, re.M | re.S)
    if section is None:
        raise SystemExit("Missing contextual Help audit")
    header = "| Context and command | Initial lines | Later lines | Scenarios | Owners | Current disposition |"
    divider = "| --- | --- | --- | --- | --- | --- |"
    _, marker, body = section[1].partition(f"\n{header}\n{divider}\n")
    if not marker:
        raise SystemExit("Missing contextual Help audit table")
    contexts = []
    baseline_lines = ([], [])
    for line in body.split("\n\n", 1)[0].splitlines():
        cells = line.removeprefix("| ").removesuffix(" |").split(" | ")
        if len(cells) != 6 or any(not cell.strip() for cell in cells):
            raise SystemExit(f"Incomplete contextual Help audit: {line}")
        name, initial, later, references, owners, _ = cells
        contexts.append(name)
        if (initial, later) == ("—", "—"):
            raise SystemExit(f"No baseline lines in contextual Help audit: {name}")
        for value, lines in zip((initial, later), baseline_lines):
            if value == "—":
                continue
            if not re.fullmatch(r"[1-9]\d*(?:, [1-9]\d*)*", value):
                raise SystemExit(f"Invalid baseline lines in contextual Help audit: {name}")
            lines.extend(value.split(", "))
        unknown = unique(f"{name} scenario link", references.split(", ")) - scenarios
        if unknown:
            raise SystemExit(f"Unknown scenario in contextual Help audit for {name}: {', '.join(sorted(unknown))}")
        check_issue_owners(name, owners, issue_index)
    counts = tuple(len(unique(f"{label} Help baseline line", lines))
                   for label, lines in zip(("initial", "later"), baseline_lines))
    if counts != HELP_AUDIT_COUNTS:
        raise SystemExit(f"Expected {HELP_AUDIT_COUNTS} historical Help labels, found {counts}")
    return len(unique("contextual Help audit", contexts))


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


CAPTURE_INDEX = "docs/reference/hiew-8.63-capture-index.json"
CAPTURE_FIELDS = (
    "candidate_commit", "reference_version", "environment", "dimensions",
    "fixture", "expected", "differences", "regression",
)
# A regression names a Rust test, a PTY smoke scenario, or a smoke script that
# checks the candidate without the reference.
REGRESSION_DEFINITIONS = {
    ".rs": r"#\[test\][^\n]*\n(?:[ \t]*#\[[^\n]*\n)*[ \t]*fn {}\b",
    ".py": r"^def {}\(",
    ".ps1": r"^function {}\b",
}
# Each capture's regressions together check these four results. The patterns
# match the test APIs that read them, so the audit notices a comparison that
# stopped checking one, not whether the expected value is right.
OUTCOMES = {
    "cursor": r"\bcursor\(\)|\bcursor_position\(|\bwait_for_draft\(|\b[0-9A-F]{8}\b|:08X\}",
    "viewport": r"\bscreen\(|\bscreen_text\(|\.buffer\(\)|\.top\b|\bcode_(?:rows|viewport|page)\("
                r"|\bdecode_rows\(|\bcell_text\(|\bexpect_output=|\bwait_for_markers\(|\bexpect_current_frame\(|\bscreen\.lines\(|\bwait_until\(",
    "bytes": r"\bread_at\(|\bbytes\(&mut|\bassert_unchanged\(|\bfs::read(?:_to_string)?\(|\bread_bytes\(|\bexpect_file\(",
    # A PTY editor exits on one key only when no edit is pending.
    "transaction": r"\bis_dirty\(\)|\bis_editing\(\)|\bgeneration\(\)|\bassert_unchanged\(|\bEDITMODE\b"
                   r"|\bexpect_exit=True",
}
FUNCTIONS = {
    ".rs": r"^( *)(?:pub(?:\(\w+\))? )?fn (?P<name>\w+)\b.*?^\1}$",
    ".py": r"^def (?P<name>\w+)\(.*?(?=^[^\s)]|\Z)",
}
COMMIT = re.compile(r"[0-9a-f]{7,40}")
SIZE = re.compile(r"(?<!\d)\d{2,3}(?!\d)\D{1,24}(?<!\d)\d{2}(?!\d)")


def resolve_pointer(document: object, pointer: str) -> object:
    if not pointer.startswith("/"):
        raise KeyError(pointer)
    value = document
    for token in pointer[1:].split("/"):
        token = token.replace("~1", "/").replace("~0", "~")
        if isinstance(value, dict) and token in value:
            value = value[token]
        elif isinstance(value, list) and token.isdigit() and int(token) < len(value):
            value = value[int(token)]
        else:
            raise KeyError(pointer)
    return value


def check_regressions(root: Path, where: str, spec: object) -> None:
    if not isinstance(spec, list) or not spec or not all(isinstance(ref, str) for ref in spec):
        raise SystemExit(f"Invalid capture index value for {where}: {spec}")
    for ref in spec:
        path, _, symbol = ref.partition("::")
        target = root / path
        if not target.is_file():
            raise SystemExit(f"Missing regression file for {where}: {ref}")
        if not symbol:
            continue
        definition = REGRESSION_DEFINITIONS.get(target.suffix)
        if path.startswith("tests/fixtures/"):
            definition = r"^pub fn {}\b"
        if definition is None or not re.search(
            definition.format(re.escape(symbol)), target.read_text(encoding="utf-8"), re.M
        ):
            raise SystemExit(f"Missing regression for {where}: {ref}")


def regression_source(root: Path, ref: str) -> str:
    """Return a regression's text and that of the helpers it calls in its file."""
    path, _, symbol = ref.partition("::")
    target = root / path
    text = target.read_text(encoding="utf-8")
    pattern = FUNCTIONS.get(target.suffix)
    if not symbol or pattern is None:
        return text
    functions = {match["name"]: match[0] for match in re.finditer(pattern, text, re.M | re.S)}
    body = functions.get(symbol, "")
    helpers = set(re.findall(r"\b(\w+)\(", body)) - {symbol}
    return "\n".join([body, *(functions[name] for name in sorted(helpers & set(functions)))])


def check_outcomes(root: Path, name: str, regressions: object, unobserved: object) -> None:
    """Require every comparison to check, or explain, each resulting state."""
    if not isinstance(unobserved, dict) or set(unobserved) - set(OUTCOMES) or not all(
        isinstance(reason, str) and reason for reason in unobserved.values()
    ):
        raise SystemExit(f"Invalid unobserved outcomes for {name}: {unobserved}")
    if not isinstance(regressions, list):
        return
    source = "\n".join(regression_source(root, ref) for ref in regressions)
    checked = {outcome for outcome, pattern in OUTCOMES.items() if re.search(pattern, source)}
    if missing := sorted(set(OUTCOMES) - checked - set(unobserved)):
        raise SystemExit(f"No regression for {name} checks its {', '.join(missing)}")
    if stale := sorted(checked & set(unobserved)):
        raise SystemExit(f"A regression for {name} already checks its {', '.join(stale)}")


def check_capture_index(index: dict, root: Path = ROOT) -> tuple[int, list[str]]:
    """Resolve every capture's required metadata and return the open gaps."""
    evidence = root / "docs/evidence"
    names = {path.name for path in evidence.glob("hiew-8.63-*.json")}
    captures = index.get("captures")
    if not isinstance(captures, dict) or set(captures) != names:
        listed = set(captures) if isinstance(captures, dict) else set()
        raise SystemExit(f"Capture index coverage differs. Missing: {sorted(names - listed)}. "
                         f"Extra: {sorted(listed - names)}.")
    gaps = []
    for name, entry in sorted(captures.items()):
        if not isinstance(entry, dict) or set(entry) - {"unobserved"} != set(CAPTURE_FIELDS):
            raise SystemExit(f"Capture index entry {name} must list exactly {', '.join(CAPTURE_FIELDS)}")
        capture = json.loads((evidence / name).read_text(encoding="utf-8"))
        for field in CAPTURE_FIELDS:
            spec = entry[field]
            where = f"{name} {field}"
            if isinstance(spec, dict) and set(spec) == {"gap"} and spec["gap"]:
                gaps.append(f"{where}: {spec['gap']}")
                continue
            if isinstance(spec, dict) and set(spec) == {"not_applicable"} and spec["not_applicable"]:
                continue
            if field == "differences":
                path, _, anchor = spec.partition("#") if isinstance(spec, str) else ("", "", "")
                target = root / "docs" / path
                if not path.endswith(".md") or not target.is_file() or anchor not in markdown_anchors(
                    target.read_text(encoding="utf-8")
                ):
                    raise SystemExit(f"Missing difference heading for {where}: {spec}")
                continue
            if field == "regression":
                check_regressions(root, where, spec)
                continue
            if field == "candidate_commit" and isinstance(spec, dict):
                if set(spec) != {"commit", "basis"} or spec["basis"] != "recorded_with_capture" or not (
                    isinstance(spec["commit"], str) and COMMIT.fullmatch(spec["commit"])
                ):
                    raise SystemExit(f"Invalid recorded commit for {where}: {spec}")
                continue
            pointers = spec if isinstance(spec, list) else [spec]
            if not pointers or not all(isinstance(pointer, str) for pointer in pointers):
                raise SystemExit(f"Invalid capture index value for {where}: {spec}")
            values = []
            for pointer in pointers:
                try:
                    value = resolve_pointer(capture, pointer)
                except KeyError:
                    raise SystemExit(f"Unresolved pointer for {where}: {pointer}") from None
                if value in (None, "", [], {}):
                    raise SystemExit(f"Empty value for {where}: {pointer}")
                if field == "candidate_commit" and not (isinstance(value, str) and COMMIT.fullmatch(value)):
                    raise SystemExit(f"Candidate commit for {where} is not a revision: {value}")
                values.append(value)
            if field == "dimensions" and not SIZE.search(json.dumps(values, ensure_ascii=False)):
                raise SystemExit(f"Dimensions for {where} name no columns and rows: {spec}")
        check_outcomes(root, name, entry["regression"], entry.get("unobserved", {}))
    return len(captures), gaps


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


def replay_checks(report: str, contract: set[str]) -> dict[str, str]:
    """Collect the exact probe for each requirement, including shared probes."""
    rows = re.findall(
        rf"^\| ({REQUIREMENT}) \| ([^|\n]+) \| `([\w:]+)` \| Pass \| ([^|\n]+) \|$",
        report, re.M,
    )
    covered = unique("replay", re.findall(rf"^\| ({REQUIREMENT}) \|", report, re.M))
    if len(covered) != len(rows):
        raise SystemExit("Expected a complete passing replay row for every listed requirement.")
    if covered != contract:
        raise SystemExit(f"Replay coverage differs. Missing: {sorted(contract - covered)}. "
                         f"Extra: {sorted(covered - contract)}.")
    checks = {}
    for name, fixture, check_name, boundary in rows:
        if not fixture.strip() or not boundary.strip():
            raise SystemExit(f"Missing fixture or scope for {name}.")
        checks[name] = check_name
    return checks


def check_rust_list(report: str, contract: set[str], listing: str) -> int:
    """Catch missing or ambiguous selectors without treating discovery as a pass."""
    tests = Counter(re.findall(r"^([\w:]+): test$", listing, re.M))
    checks = replay_checks(report, contract)
    for name, selector in checks.items():
        if not selector.startswith("pty_smoke::") and tests[selector] != 1:
            raise SystemExit(f"{name} needs exactly one listed Rust test for {selector}.")
    return len({test for test in checks.values() if not test.startswith("pty_smoke::")})


def check_replay(report: str, contract: set[str], log: str) -> tuple[str, int, int]:
    """Cross-check a local rerun, leaving the published snapshot unchanged."""
    lines = log.splitlines()
    if (len(lines) < 3 or not re.fullmatch(r"[0-9a-f]{40}", lines[0])
            or lines[-1] != lines[0] or any(re.fullmatch(r"[0-9a-f]{40}", line) for line in lines[1:-1])):
        raise SystemExit("Expected one replay bounded by the same full Git revision.")
    if any(line.startswith("test result: FAILED") or line.endswith(" ... FAILED") for line in lines):
        raise SystemExit("Replay contains failing tests.")
    results = Counter(re.findall(r"^test ([\w:]+) \.\.\. ok$", log, re.M))
    results.update(re.findall(r"^PASS: (pty_smoke::\w+)$", log, re.M))
    selectors = replay_checks(report, contract)
    for name, check_name in selectors.items():
        if results[check_name] != 1:
            raise SystemExit(f"{name} needs exactly one passing result for {check_name}.")
    checks = set(selectors.values())
    pty_count = sum(name.startswith("pty_smoke::") for name in checks)
    return lines[0], len(checks) - pty_count, pty_count


def check(
    issue_index: set[int] | None = None,
    open_issues: set[int] | None = None,
    replay_log: Path | None = None,
    rust_list: Path | None = None,
) -> None:
    definitions = re.findall(
        rf"^- \*\*({REQUIREMENT})\*\*:|^\| ({REQUIREMENT}) \|",
        read("docs/compatibility.md"),
        re.M,
    )
    contract = unique("requirement", [bullet or row for bullet, row in definitions])
    status = read("docs/compatibility-status.md")
    check_ui_evidence(status)
    ledger = unique("status ledger", re.findall(
        rf"^\| ({REQUIREMENT}) \|", status, re.M,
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
    help_groups = check_help_audit(reference, scenarios | ux, issue_index)
    dialogs = check_dialog_inventory(read(DIALOG_INVENTORY), scenarios)
    captures, gaps = check_capture_index(json.loads(read(CAPTURE_INDEX)))
    if len(contract) < 156 or len(ux) < 48:
        raise SystemExit(f"Inventories below the original scope: {len(contract)} requirements, "
                         f"{len(ux)} UX scenarios.")
    print(f"Validated {len(contract)} requirement IDs, {len(ux)} UX IDs, "
          f"{len(scenarios)} reference scenario IDs, {questions} unresolved reference questions, "
          f"{help_groups} contextual Help audit groups, {dialogs} native dialog contexts, "
          f"and {captures} HIEW captures with {len(gaps)} metadata gaps.")
    for gap in gaps:
        print(f"Capture metadata gap: {gap}")
    if rust_list is not None:
        count = check_rust_list(
            read("docs/evidence/requirement-replay.md"), contract, rust_list.read_text(encoding="utf-8")
        )
        print(f"Found {count} distinct Rust probes in the test list.")
    if replay_log is not None:
        revision, rust, pty = check_replay(
            read("docs/evidence/requirement-replay.md"), contract, replay_log.read_text(encoding="utf-8")
        )
        print(f"Matched {len(contract)} requirements to {rust} Rust and {pty} PTY "
              f"checks at {revision}.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--issue-index", type=Path, help="GitHub issue list JSON with a number field")
    parser.add_argument("--open-issue-index", type=Path, help="GitHub open issue list JSON with a number field")
    parser.add_argument("--replay-log", type=Path, help="combined workspace and PTY log for the requirement report")
    parser.add_argument("--rust-list", type=Path, help="Cargo test list for checking the report's Rust selectors")
    options = parser.parse_args()
    check(
        load_issue_index(options.issue_index) if options.issue_index is not None else None,
        load_issue_index(options.open_issue_index) if options.open_issue_index is not None else None,
        options.replay_log,
        options.rust_list,
    )
