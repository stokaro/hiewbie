#!/usr/bin/env python3
"""Check the structural links among the HIEW 8.63 evidence inventories."""

import argparse
from collections import Counter
import json
from pathlib import Path
import re

from pty_smoke import requirement_probes
from replay_packages import check_saved_result
from replay_scenarios import (
    LEDGER, LOCK, MATRIX, REFERENCE, REPO, TARGETS, UX_ID, check_owner_history, check_scenarios, pinned,
)


ROOT = Path(__file__).resolve().parents[1]
REQUIREMENT = r"[A-Z][A-Z0-9]*-\d{3}"
PROBE_ID = rf"{REQUIREMENT}|{UX_ID}|H\d{{2}}"
REPLAY_ROW = re.compile(
    rf"^\| ({PROBE_ID}) \| ([^|\n]+) \| `([\w:]+)` \| Pass \| ([^|\n]+) \|$", re.M,
)
REQUIREMENT_BASELINE = {
    "UI": 16, "KEY": 8, "EDIT": 22, "ADDR": 8, "IO": 7, "ISA": 15, "ASM": 8, "FMT": 18,
    "SEARCH": 4, "META": 3, "CALC": 2, "CRYPT": 3, "MACRO": 2, "TERM": 13, "DEV": 6,
    "EXT": 8, "TEST": 14,
}
UX_BASELINE = {
    "FRM": 9, "NAV": 6, "SRCH": 6, "TEXT": 2, "EDIT": 7, "BLK": 4, "FMT": 4,
    "CODE": 2, "ADV": 4, "OPS": 5,
}
DIALOG_INVENTORY = "docs/reference/native-dialog-functions.md"
HELP_AUDIT_COUNTS = (87, 27)
ISSUE_LINK = re.compile(r"\[#([1-9]\d*)\]\(https://github\.com/stokaro/hiewbie/issues/\1\)")
RELEASE_GATE = "[Separate release gate](../build-and-release.md#10-delivery-phases-and-release-gates)"
EVIDENCE_LINK = re.compile(r"\[(Windows|Candidate|Open oracle): ([^\]]+)\]\(([^()\s]+)\)")


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def unique(label: str, identifiers: list[str]) -> set[str]:
    duplicates = sorted(name for name, count in Counter(identifiers).items() if count > 1)
    if duplicates:
        raise SystemExit(f"Duplicate {label} IDs: {', '.join(duplicates)}")
    return set(identifiers)


def check_baseline(contract: set[str], ux: set[str]) -> None:
    """Keep the original families even when unrelated cases increase the totals."""
    required = {f"{group}-{n:03d}" for group, last in REQUIREMENT_BASELINE.items() for n in range(1, last + 1)}
    scenarios = {f"UX-{group}-{n:02d}" for group, last in UX_BASELINE.items() for n in range(1, last + 1)}
    missing = (required - contract) | (scenarios - ux)
    if missing:
        raise SystemExit(f"Missing baseline IDs: {', '.join(sorted(missing))}")


def owner_evidence(number: str, evidence: str) -> set[str]:
    """A closed story needs a pinned change or its own recorded acceptance."""
    commits = set()
    accepted = False
    for label, url in re.findall(r"\[([^\]]+)\]\(([^()\s]+)\)", evidence):
        if label == "Acceptance":
            accepted = bool(re.fullmatch(rf"{re.escape(REPO)}issues/{number}#issuecomment-\d+", url))
            if not accepted:
                raise SystemExit(f"Wrong acceptance link for story #{number}.")
        elif label.startswith("#"):
            if not re.fullmatch(r"#[1-9]\d*", label) or url != REPO + "pull/" + label[1:]:
                raise SystemExit(f"Wrong pull request link for story #{number}.")
        elif label.startswith("`") or "/commit/" in url:
            commit = url.removeprefix(REPO + "commit/")
            if url == commit or not re.fullmatch(r"[a-f0-9]{40}", commit) or label != f"`{commit[:8]}`":
                raise SystemExit(f"Invalid commit link for story #{number}.")
            commits.add(commit)
    if not commits and not accepted:
        raise SystemExit(f"No change or acceptance evidence for story #{number}.")
    return commits


def owner_assignments(epic: str, follow_ups: str) -> set[tuple[str, str]]:
    """Read the original ID-to-story table in #1 and the story-to-ID list in #664."""
    rows = re.findall(rf"^\| `({PROBE_ID})` \| (?:[^|\n]+ \| )?(#\d+(?:, #\d+)*) \|$", epic, re.M)
    names = unique("#1 row", [name for name, _ in rows])
    pairs = {(number, name) for name, owners in rows
             for number in unique(f"owner of {name}", re.findall(r"#(\d+)", owners))}
    # The epic predates UI-016 and UX-SRCH-06. Supplements may add pairs.
    if len(names) < 156 + 48 + 25 or len(pairs) < 704:
        raise SystemExit("Incomplete owner table from #1.")

    stories = {str(n) for n in range(665, 690)}
    items = [(n, text) for n, text in re.findall(r"^- \[[ xX]\] #(\d+) (.+)$", follow_ups, re.M)
             if n in stories]
    covered = unique("#664 follow-up", [n for n, _ in items])
    assignments = set()
    for number, text in items:
        ids = unique(f"requirement in #{number}", re.findall(rf"`({REQUIREMENT})`", text))
        if not ids:
            raise SystemExit(f"No requirements assigned to #{number} in #664.")
        assignments.update((number, name) for name in ids)
    if covered != stories or len(assignments) < 57:
        raise SystemExit("Incomplete follow-up list from #664.")
    return pairs | assignments


def check_story_state(number: int, issues: dict[int, dict] | None, open_issues: set[int] | None,
                      *, release_gate: bool) -> None:
    """Only #98's separate release gate can remain open in the ownership tables."""
    if issues is not None:
        issue = issues.get(number)
        if issue is None:
            raise SystemExit(f"Unknown story #{number} in the owner index.")
        if "state" in issue or "state_reason" in issue:
            completed = issue.get("state") == "closed" and issue.get("state_reason") == "completed"
            if not completed and not (release_gate and issue.get("state") == "open"):
                raise SystemExit(f"Story #{number} lacks completed status. Review its scope and replacement evidence.")
    if open_issues is not None and number in open_issues and not release_gate:
        raise SystemExit(f"Story #{number} is still open.")


def check_owners(
    index: str, identifiers: set[str], issues: dict[int, dict] | None,
    required: set[tuple[str, str]] | None = None, *, open_issues: set[int] | None = None,
) -> set[str]:
    """Keep the original stories and follow-ups even where their coverage overlaps."""
    stories = []
    covered = set()
    commits = set()
    assigned = set()
    for row in index.splitlines():
        if not row.startswith("| [#"):
            continue
        columns = row.split(" | ")
        match = ISSUE_LINK.match(row, 2)
        if not match or len(columns) != 3 or not row.endswith(" |") or not columns[1].strip():
            raise SystemExit(f"Incomplete story in the owner index: {row}")
        number = match[1]
        release_gate = number == "98" and columns[1] == RELEASE_GATE
        check_story_state(int(number), issues, open_issues, release_gate=release_gate)
        stories.append(number)
        if not release_gate:
            commits.update(owner_evidence(number, columns[1]))
        ids = unique(f"story #{number}", re.findall(r"`([^`]+)`", columns[2]))
        if not ids or ids - identifiers:
            raise SystemExit(f"Missing or unknown requirement or scenario for story #{number}.")
        covered.update(ids)
        assigned.update((number, name) for name in ids)
    # #89 was never a delivery story in #1. #132 and #148 were added later.
    original = {*range(24, 89), *range(90, 99), 132, 148}
    expected = original | {626, 638, *range(665, 690)}
    missing = expected - {int(n) for n in unique("story", stories)}
    if missing:
        raise SystemExit(f"Stories missing from the owner index: {sorted(missing)}")
    if covered != identifiers:
        raise SystemExit(f"Missing owners for: {sorted(identifiers - covered)}")
    if required is not None and (lost := required - assigned):
        labels = ", ".join(f"#{n} for {name}" for n, name in sorted(lost))
        raise SystemExit(f"Missing owner assignments: {labels}")
    return commits


def markdown_anchors(text: str) -> set[str]:
    prose = re.sub(r"^```[^\n]*\n.*?^```[ \t]*$", "", text, flags=re.M | re.S)
    prose = re.sub(r"\[([^\]\n]+)\]\([^()\s]+\)", r"\1", prose)
    headings = re.findall(r"^#{1,6} +([^\n]+)$", prose, re.M)
    anchors = {
        re.sub(r"[^\w -]", "", heading.lower()).strip().replace(" ", "-")
        for heading in headings
    }
    return anchors | set(re.findall(r'^<a id="([a-z0-9-]+)"></a>$', prose, re.M))


def check_epic_links(index: str, measured: str, root: Path = ROOT, *, epic: str | None = None) -> None:
    """Keep #1's eight obligations and 54 checkboxes alongside the ID owners."""
    if f"[`{measured[:8]}`]({REPO}commit/{measured})" not in index.partition("\n## ")[0]:
        raise SystemExit("The owner index must cite the measured revision.")
    stories, _, obligations = index.partition("## Obligations outside the numbered ledger\n")
    known = {int(match[1]) for row in stories.splitlines()
             if row.startswith("| [#") and (match := ISSUE_LINK.match(row, 2))}
    general, _, detail = obligations.partition("## Detailed acceptance checks\n")
    rows = r"^\| ([^|\n]+) \| ([^|\n]+) \| ([^|\n]+) \|$"
    topics = []
    assignments = []
    for name, owners, evidence in re.findall(rows, general, re.M):
        if owners in ("Owners", "---"):
            continue
        # The first obligation in #1 also applies to every feature owner.
        check_issue_owners(name, owners.replace(", all feature owners, ", ", "), known)
        assignments.append((name, ISSUE_LINK.sub(r"#\1", owners)))
        topics.append((name, evidence))
    if len(unique("obligation", [name for name, _ in topics])) != 8:
        raise SystemExit("Expected eight obligations with issue owners.")
    if epic is not None:
        section = epic.partition("### Obligations outside the numbered feature ledger\n")[2]
        table = section.lstrip().partition("\n\n")[0]
        expected_owners = re.findall(r"^\| ([^|\n]+) \| (#[^|\n]+) \|$", table, re.M)
        if assignments != expected_owners:
            raise SystemExit("The owner index differs from the unnumbered obligations in #1.")
    items = [(key, evidence) for key, _, evidence in re.findall(rows, detail, re.M)
             if re.fullmatch(r"\d+\.\d+", key)]
    expected = [f"{section}.{item}" for section, size in enumerate((6, 8, 6, 8, 7, 7, 4, 8), 1)
                for item in range(1, size + 1)]
    if [key for key, _ in items] != expected:
        raise SystemExit("Expected the 54 detailed acceptance checks in #1 order.")
    if epic is not None:
        # A checked item still needs its evidence. Keep the numbers aligned
        # if a new task lands in one section or a task moves between them.
        source = epic.partition("## Detailed specifications\n")[2]
        observed = []
        section = None
        item = 0
        for line in source.splitlines():
            if line.startswith("## "):
                heading = re.match(r"## (\d+)\. ", line)
                section = heading[1] if heading else None
                item = 0
            elif re.match(r"- \[[ xX]\] \S", line):
                item += 1
                observed.append(f"{section}.{item}")
        if observed != expected:
            raise SystemExit("Reconcile the detailed acceptance items with the current checklist in #1.")
    anchors = {}
    for label, evidence in topics + items:
        links = re.findall(r"\[[^\]]+\]\(([^()\s]+)\)", evidence)
        if not links:
            raise SystemExit(f"No evidence for {label}.")
        for link in links:
            path, _, anchor = link.partition("#")
            target = (root / "docs/evidence" / (path or "requirement-owners.md")).resolve()
            if not target.is_relative_to(root) or not target.is_file():
                raise SystemExit(f"Missing local evidence for {label}: {link}")
            if anchor:
                if target not in anchors:
                    anchors[target] = markdown_anchors(target.read_text(encoding="utf-8"))
                if anchor not in anchors[target]:
                    raise SystemExit(f"Unknown heading for {label}: {link}")


def check_table_rows(document: str) -> None:
    """A blank line ends a Markdown table even if the next ID still parses."""
    # Match the ID, linked scenario, story, numbered clause or obligation.
    item = re.compile(rf"^\| (\[?(?:{PROBE_ID})|\[#\d+|\d+\.\d+|[^|]+\| \[#\d+)(?: \||\]\()")
    previous = ""
    width = 0
    for line in document.splitlines():
        if not line.startswith("|"):
            width = 0
        elif re.fullmatch(r"\|(?: *:?-+:? *\|)+", line):
            width = line.count("|")
            if not previous.startswith("|") or previous.count("|") != width:
                width = 0
        else:
            # A literal pipe even inside an inline code span starts a new
            # cell on GitHub. Extra cells silently hide the last column.
            entry = item.match(line)
            if (width or entry) and len(re.findall(r"(?<!\\)\|", line)) != width:
                first = entry[1] if entry else line.removeprefix("| ")
                name = first.partition(" |")[0].removeprefix("[")
                raise SystemExit(f"{name} needs a complete Markdown table row.")
        previous = line


def check_progress_table(document: str, rows: dict[str, str]) -> None:
    """Recompute the four status counts, including changes that keep the same percentage."""
    counts = Counter(rows.values())
    done = counts["Implemented"] + counts["Verified"]
    total = len(rows)
    if not total:
        raise SystemExit("Cannot check a progress table without requirements.")
    percent = f"{100 * done / total:.1f}".removesuffix(".0")
    expected = (
        "| Implemented | Verified | Partial | Planned | Implemented or Verified |\n"
        "| --- | --- | --- | --- | --- |\n"
        f"| {counts['Implemented']} | {counts['Verified']} | {counts['Partial']} | "
        f"{counts['Planned']} | **{done}/{total} ({percent}%)** |"
    )
    tables = [block for block in document.strip().split("\n\n") if block.startswith("| Implemented |")]
    if tables != [expected]:
        raise SystemExit(f"Expected one progress table matching the ledger rows. Use\n{expected}")


def remaining_requirements(ledger: str, contract: set[str], *, summary: str | None = None) -> set[str]:
    """Only Implemented and Verified count toward the feature total."""
    identifiers = unique("status ledger", re.findall(rf"^\| ({REQUIREMENT}) \|", ledger, re.M))
    if identifiers != contract:
        raise SystemExit(f"Ledger coverage differs. Missing: {sorted(contract - identifiers)}. "
                         f"Extra: {sorted(identifiers - contract)}.")
    rows = dict(re.findall(
        rf"^\| ({REQUIREMENT}) \| (Implemented|Verified|Partial|Planned) \| \S.* \|$", ledger, re.M,
    ))
    if rows.keys() != contract:
        raise SystemExit(f"Invalid status or missing evidence: {sorted(contract - rows.keys())}")
    if summary is not None:
        check_progress_table(summary, rows)
    return {name for name, state in rows.items() if state in ("Partial", "Planned")}


def check_remaining_evidence(report: str, remaining: set[str]) -> None:
    """Use the measured ledger, even when the new review changes a status."""
    mentioned = {name for name, _, _, scope in REPLAY_ROW.findall(report)
                 if re.fullmatch(REQUIREMENT, name) and scope.strip() != "—"}
    if mentioned != remaining:
        raise SystemExit(f"Remaining evidence differs from the measured ledger. "
                         f"Missing: {sorted(remaining - mentioned)}. Extra: {sorted(mentioned - remaining)}.")


def own_section(ledger: str, name: str) -> str:
    """Keep independent workflows out of a single, frequently edited table cell."""
    row = re.search(
        rf"^\| {name} \| [^|\n]+ \| \[[^|\]\n]+\]\(#([a-z0-9-]+)\) \|$",
        ledger, re.M,
    )
    sections = re.findall(
        rf"^(### {name} [^\n]+)\n(.*?)(?=^#{{1,3}} |\Z)", ledger, re.M | re.S,
    )
    if not row or len(sections) != 1 or row[1] not in markdown_anchors(sections[0][0]):
        raise SystemExit(f"{name} must link to its own evidence section.")
    return sections[0][1]


def check_workflow_sections(ledger: str) -> None:
    for name in ("UI-005", "UI-008", "UI-011", "ISA-002", "EXT-005"):
        parts = re.split(r"^#### ([^\n]*)$", own_section(ledger, name), flags=re.M)
        titles = [title.strip().casefold() for title in parts[1::2]]
        if (len(titles) < 2 or not all(titles) or len(titles) != len(set(titles))
                or not all(body.strip() for body in parts[2::2])):
            raise SystemExit(f"{name} needs separate headings and evidence for independent workflows.")


PACKAGE_SECTIONS = {
    "TERM-001": ("execution-by-artifact",),
    "TEST-006": ("identical-inputs",),
    "TEST-014": ("open-edit-save-and-reopen", "notices-and-archive-integrity"),
}


def check_package_evidence(
    ledger: str, remaining: set[str], measured: str, *,
    history: Path | None = None, candidate_report: Path | None = None,
    published_release: tuple[Path, str] | None = None,
) -> None:
    """Link completed package rows to the same candidate as the regression sample."""
    completed = PACKAGE_SECTIONS.keys() - remaining
    if not completed and candidate_report is None and published_release is None:
        return
    sections = {name: own_section(ledger, name) for name in sorted(completed)}
    page = read("docs/evidence/main-candidate.md")
    anchors = markdown_anchors(page)
    for name, section in sections.items():
        for anchor in PACKAGE_SECTIONS[name]:
            if (f"`{measured[:8]}`" not in section or anchor not in anchors
                    or f"](evidence/main-candidate.md#{anchor})" not in section):
                raise SystemExit(f"{name} needs the measured candidate's {anchor} evidence.")
    manifest = pinned(history, measured, TARGETS) if history else read(TARGETS)
    check_saved_result(
        page, measured, read("docs/evidence/main-candidate.json"), json.loads(manifest),
        lockfile=pinned(history, measured, LOCK) if history else None,
        candidate_report=candidate_report, published_release=published_release,
    )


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


def load_issue_index(path: Path) -> dict[int, dict]:
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        raise SystemExit(f"Cannot load the issue index: {error}") from error
    if not isinstance(data, list) or not data or any(
        not isinstance(row, dict) or type(row.get("number")) is not int or row["number"] < 1
        for row in data
    ):
        raise SystemExit("The issue index must be a nonempty array of GitHub issue numbers")
    unique("issue index", [str(row["number"]) for row in data])
    return {row["number"]: row for row in data}


def replay_checks(report: str, expected: set[str]) -> dict[str, str]:
    """Collect a concrete probe for each requirement, UX and reference scenario."""
    rows = REPLAY_ROW.findall(report)
    covered = unique("replay", re.findall(rf"^\| ({PROBE_ID}) \|", report, re.M))
    if len(covered) != len(rows):
        raise SystemExit("Expected a complete passing replay row for every listed ID.")
    if covered != expected:
        raise SystemExit(f"Replay coverage differs. Missing: {sorted(expected - covered)}. "
                         f"Extra: {sorted(covered - expected)}.")
    checks = {}
    for name, fixture, check_name, boundary in rows:
        if not fixture.strip() or not boundary.strip():
            raise SystemExit(f"Missing fixture or scope for {name}.")
        checks[name] = check_name
    return checks


def check_pty_probes(checks: dict[str, str], registered: list[str]) -> None:
    """Look up each PTY selector without starting a terminal or counting a pass."""
    probes = Counter(f"pty_smoke::{name}" for name in registered)
    for name, selector in checks.items():
        if selector.startswith("pty_smoke::") and probes[selector] != 1:
            raise SystemExit(f"{name} needs exactly one registered PTY probe for {selector}.")


def check_rust_list(report: str, expected: set[str], listing: str) -> int:
    """Catch missing or ambiguous selectors without treating discovery as a pass."""
    tests = Counter(re.findall(r"^([\w:]+): test$", listing, re.M))
    checks = replay_checks(report, expected)
    for name, selector in checks.items():
        if not selector.startswith("pty_smoke::") and tests[selector] != 1:
            raise SystemExit(f"{name} needs exactly one listed Rust test for {selector}.")
    return len({test for test in checks.values() if not test.startswith("pty_smoke::")})


def replay_revision(log: str, measured: str | None) -> str:
    """Require one run with matching revisions and no test failures."""
    lines = log.splitlines()
    if (len(lines) < 3 or not re.fullmatch(r"[0-9a-f]{40}", lines[0])
            or lines[-1] != lines[0] or any(re.fullmatch(r"[0-9a-f]{40}", line) for line in lines[1:-1])):
        raise SystemExit("Expected one replay bounded by the same full Git revision.")
    if measured is not None and lines[0] != measured:
        raise SystemExit(f"Replay at {lines[0]} does not match the measured revision {measured}.")
    if any(line.startswith("test result: FAILED") or line.endswith(" ... FAILED") for line in lines):
        raise SystemExit("Replay contains failing tests.")
    return lines[0]


def check_ignored(log: str, supplemental: str, revision: str) -> int:
    """Account for each ignored workspace test in either of the two runs."""
    replay_revision(supplemental, revision)
    names = unique("ignored test", re.findall(r"^test ([\w:]+) \.\.\. ignored(?:, .*)?$", log, re.M))
    count = sum(int(n) for n in re.findall(
        r"^test result: ok\. \d+ passed; 0 failed; (\d+) ignored;", log, re.M
    ))
    if not names or count != len(names):
        raise SystemExit("Expected a complete list of ignored workspace tests and their summaries.")
    passed = Counter(re.findall(r"^test ([\w:]+) \.\.\. ok$", log + "\n" + supplemental, re.M))
    for name in sorted(names):
        if passed[name] != 1:
            raise SystemExit(f"Ignored test {name} needs exactly one passing result.")
    return count


def check_replay(
    report: str, expected: set[str], log: str, *, measured: str | None = None,
) -> tuple[str, int, int]:
    """Check a local rerun or require the original log for a published snapshot."""
    revision = replay_revision(log, measured)
    results = Counter(re.findall(r"^test ([\w:]+) \.\.\. ok$", log, re.M))
    results.update(re.findall(r"^PASS: (pty_smoke::\w+)$", log, re.M))
    selectors = replay_checks(report, expected)
    for name, check_name in selectors.items():
        if results[check_name] != 1:
            raise SystemExit(f"{name} needs exactly one passing result for {check_name}.")
    checks = set(selectors.values())
    pty_count = sum(name.startswith("pty_smoke::") for name in checks)
    return revision, len(checks) - pty_count, pty_count


def check(
    issues: dict[int, dict] | None = None,
    open_issues: set[int] | None = None,
    replay_log: Path | None = None,
    rust_list: Path | None = None,
    verify_replay_links: bool = False,
    owner_sources: list[Path] | None = None,
    candidate_report: Path | None = None,
    published_release: tuple[Path, str] | None = None,
    ignored_log: Path | None = None,
) -> None:
    issue_index = set(issues) if issues is not None else None
    if ignored_log is not None and replay_log is None:
        raise SystemExit("Supply --replay-log with --ignored-log.")
    definitions = re.findall(
        rf"^- \*\*({REQUIREMENT})\*\*:|^\| ({REQUIREMENT}) \|",
        read("docs/compatibility.md"),
        re.M,
    )
    contract = unique("requirement", [bullet or row for bullet, row in definitions])
    status = read(LEDGER)
    check_table_rows(status)
    check_table_rows(read("docs/dependencies.md"))
    check_workflow_sections(status)
    remaining = remaining_requirements(status, contract, summary=status)

    matrix = read(MATRIX)
    check_table_rows(matrix)
    rows = re.findall(rf"^\| ({UX_ID}) \| ([^|\n]+) \| ([^|\n]+) \|", matrix, re.M)
    ux = unique("UX scenario", [name for name, _, _ in rows])
    check_baseline(contract, ux)
    for name, priority, references in rows:
        if priority not in ("P0", "P1", "P2"):
            raise SystemExit(f"Invalid priority in {name}: {priority}")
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
    check_table_rows(reference)
    scenarios = check_ux_coverage(reference, ux, issue_index)
    questions = check_open_questions(reference, scenarios | ux, issue_index, open_issues)
    help_groups = check_help_audit(reference, scenarios | ux, issue_index)
    dialogs = check_dialog_inventory(read(DIALOG_INVENTORY), scenarios)
    captures, gaps = check_capture_index(json.loads(read(CAPTURE_INDEX)))
    report = read("docs/evidence/requirement-replay.md")
    check_table_rows(report)
    probes = contract | ux | scenarios
    checks = replay_checks(report, probes)
    check_pty_probes(checks, [fn.__name__ for fn, _ in requirement_probes()])
    measured = check_scenarios(report, matrix, reference, history=ROOT if verify_replay_links else None)
    check_package_evidence(status, remaining, measured, history=ROOT if verify_replay_links else None,
                           candidate_report=candidate_report, published_release=published_release)
    if candidate_report is not None:
        print(f"Matched the complete candidate verifier output at {measured}.")
    if published_release is not None:
        print(f"Matched the release tag, uploaded archives and SHA256SUMS at {measured}.")
    index = read("docs/evidence/requirement-owners.md")
    check_table_rows(index)
    epic = None
    required = None
    if owner_sources:
        epic, follow_ups = (path.read_text(encoding="utf-8") for path in owner_sources)
        required = owner_assignments(epic, follow_ups)
    check_epic_links(index, measured, epic=epic)
    commits = check_owners(index, probes, issues, required, open_issues=open_issues)
    if required:
        print(f"Matched {len(required)} owner assignments from #1 and #664 and eight unnumbered obligations.")
    if verify_replay_links:
        historical = remaining_requirements(pinned(ROOT, measured, LEDGER), contract, summary=report)
        check_remaining_evidence(report, historical)
        check_owner_history(ROOT, measured, commits)
        print(f"Verified the scenario links and {len(commits)} owner commits at {measured}.")
    count = len(contract) - len(remaining)
    print(f"Current ledger: {count}/{len(contract)} Implemented or Verified ({count / len(contract):.1%}).")
    print(f"Validated {len(contract)} requirement IDs, {len(ux)} UX IDs, "
          f"{len(scenarios)} reference scenario IDs, {questions} unresolved reference questions, "
          f"{help_groups} contextual Help audit groups, {dialogs} native dialog contexts, "
          f"and {captures} HIEW captures with {len(gaps)} metadata gaps.")
    for gap in gaps:
        print(f"Capture metadata gap: {gap}")
    if rust_list is not None:
        count = check_rust_list(report, probes, rust_list.read_text(encoding="utf-8"))
        print(f"Found {count} distinct Rust probes in the test list.")
    if replay_log is not None:
        log = replay_log.read_text(encoding="utf-8")
        revision, rust, pty = check_replay(
            report, probes, log,
            measured=measured if verify_replay_links else None,
        )
        if ignored_log is not None:
            count = check_ignored(log, ignored_log.read_text(encoding="utf-8"), revision)
            print(f"Matched all {count} ignored workspace tests to passing results at {revision}.")
        print(f"Matched {len(contract)} requirements, {len(ux)} UX scenarios and {len(scenarios)} reference "
              f"scenarios to {rust} Rust and {pty} PTY checks at {revision}.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--issue-index", type=Path, help="GitHub issue list JSON with a number field")
    parser.add_argument("--open-issue-index", type=Path, help="GitHub open issue list JSON with a number field")
    parser.add_argument("--owner-sources", nargs=2, type=Path, metavar=("EPIC", "FOLLOW_UPS"),
                        help="check the assignments against the Markdown bodies of #1 and #664")
    parser.add_argument("--replay-log", type=Path, help="combined workspace and PTY log for the requirement report")
    parser.add_argument("--ignored-log", type=Path,
                        help="also check every ignored workspace test against the replay and a supplemental log")
    parser.add_argument("--rust-list", type=Path, help="Cargo test list for checking the report's Rust selectors")
    parser.add_argument("--candidate-report", type=Path,
                        help="compare fresh verify-release JSON with the recorded result")
    parser.add_argument("--published-release", nargs=2, metavar=("RELEASE_JSON", "TAG_COMMIT"),
                        help="also check GitHub release metadata and the resolved tag against --candidate-report")
    parser.add_argument("--verify-replay-links", action="store_true",
                        help="verify scenario lines, story commits and any supplied log at the measured revision")
    options = parser.parse_args()
    check(
        load_issue_index(options.issue_index) if options.issue_index is not None else None,
        set(load_issue_index(options.open_issue_index)) if options.open_issue_index is not None else None,
        options.replay_log,
        options.rust_list,
        options.verify_replay_links,
        options.owner_sources,
        options.candidate_report,
        (Path(options.published_release[0]), options.published_release[1]) if options.published_release else None,
        options.ignored_log,
    )
