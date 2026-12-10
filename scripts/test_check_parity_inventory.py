"""Exercise the parity inventory using generated documentation fixtures."""

from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import check_parity_inventory as inventory


SCENARIOS = {f"H{number:02d}" for number in range(1, 26)}
UX_ROW = "UX-NAV-01"
ISSUE = "[#24](https://github.com/stokaro/hiewbie/issues/24)"
EVIDENCE = "[Windows: generated capture](../evidence/example.json)"
HEADING = "[Open oracle: example](#open-observation)"


class ReferenceInventoryTests(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        evidence = self.root / "docs/evidence"
        evidence.mkdir(parents=True)
        (evidence / "example.json").write_text("{}\n", encoding="utf-8")
        (evidence / "example.md").write_text("## Capture summary\n", encoding="utf-8")
        (self.root / "docs/reference").mkdir()
        workspace = patch.object(inventory, "ROOT", self.root)
        workspace.start()
        self.addCleanup(workspace.stop)
        rows = [self.row(scenario) for scenario in sorted(SCENARIOS)]
        self.reference = "\n".join(["## Open observation", *rows, ""])

    @staticmethod
    def row(scenario: str) -> str:
        return f"| {scenario} | Press a key | H Example | {UX_ROW} | {ISSUE} | {EVIDENCE} |"

    def check(self, reference: str) -> set[str]:
        return inventory.check_ux_coverage(reference, {UX_ROW})

    def test_links_to_local_captures_and_headings(self) -> None:
        evidence = f"{EVIDENCE}, {HEADING}, [Candidate: summary](../evidence/example.md#capture-summary)"
        self.assertEqual(self.check(self.reference.replace(EVIDENCE, evidence, 1)), SCENARIOS)

    def test_requires_each_original_scenario(self) -> None:
        with self.assertRaisesRegex(SystemExit, "Reference scenarios missing.*H02"):
            self.check(self.reference.replace(self.row("H02") + "\n", ""))

    def test_rejects_duplicate_reference_scenarios(self) -> None:
        with self.assertRaisesRegex(SystemExit, "Duplicate reference scenario IDs: H01"):
            self.check(self.reference + self.row("H01"))

    def test_rejects_unknown_acceptance_row(self) -> None:
        with self.assertRaisesRegex(SystemExit, "Unknown UX row in H01: UX-NAV-99"):
            self.check(self.reference.replace(UX_ROW, "UX-NAV-99", 1))

    def test_requires_valid_issue_ownership(self) -> None:
        with self.assertRaisesRegex(SystemExit, "Incomplete reference scenario H01"):
            self.check(self.reference.replace(ISSUE, "", 1))
        for issue in (ISSUE.replace("issues/24", "issues/42"), ISSUE.replace("issues/", "pull/")):
            with self.subTest(issue=issue), self.assertRaisesRegex(SystemExit, "Invalid implementation issue in H01"):
                self.check(self.reference.replace(ISSUE, issue, 1))

    def test_issue_index_rejects_well_formed_links_to_missing_issues(self) -> None:
        index_path = self.root / "issues.json"
        index_path.write_text('[{"number": 24}, {"number": 53}]\n', encoding="utf-8")
        indexed = inventory.load_issue_index(index_path)
        self.assertEqual(inventory.check_ux_coverage(self.reference, {UX_ROW}, indexed), SCENARIOS)
        dangling = self.reference.replace(ISSUE, "[#42](https://github.com/stokaro/hiewbie/issues/42)", 1)
        with self.assertRaisesRegex(SystemExit, "Implementation issue #42 in H01 is absent"):
            inventory.check_ux_coverage(dangling, {UX_ROW}, indexed)

    def test_rejects_missing_or_out_of_scope_evidence(self) -> None:
        outside = self.root / "docs/outside.json"
        outside.write_text("{}\n", encoding="utf-8")
        for name in ("absent.json", "../outside.json"):
            with self.subTest(name=name), self.assertRaisesRegex(SystemExit, "Missing evidence file in H01"):
                self.check(self.reference.replace("example.json", name, 1))

    def test_rejects_dangling_headings(self) -> None:
        for link in (HEADING.replace("#open-observation", "#missing"),
                     "[Candidate: missing heading](../evidence/example.md#missing)"):
            with self.subTest(link=link), self.assertRaisesRegex(SystemExit, "Missing evidence heading in H01"):
                self.check(self.reference.replace(EVIDENCE, link, 1))
        fenced = self.reference.replace("## Open observation", "```text\n## Open observation\n```")
        with self.assertRaisesRegex(SystemExit, "Missing evidence heading in H01"):
            self.check(fenced.replace(EVIDENCE, HEADING, 1))

    def test_requires_a_reference_or_qualification_for_every_ux_row(self) -> None:
        ux = {UX_ROW, "UX-FRM-01"}
        with self.assertRaisesRegex(SystemExit, "UX rows without reference or qualification cases: UX-FRM-01"):
            inventory.check_ux_coverage(self.reference, ux)
        row = f"| UX-FRM-01 | Lifecycle verification due | {ISSUE} | {HEADING} |"
        self.assertEqual(inventory.check_ux_coverage(self.reference + row, ux, {24}), SCENARIOS)
        with self.assertRaisesRegex(SystemExit, "Implementation issue #24 in UX-FRM-01 is absent"):
            reference = self.reference.replace(ISSUE, "[#53](https://github.com/stokaro/hiewbie/issues/53)")
            inventory.check_ux_coverage(reference + row, ux, {53})

    def test_checks_qualification_case_scope_and_evidence(self) -> None:
        with self.assertRaisesRegex(SystemExit, "Incomplete qualification case UX-NAV-01"):
            self.check(self.reference + f"| {UX_ROW} |  | {ISSUE} | {HEADING} |")
        with self.assertRaisesRegex(SystemExit, "Missing evidence heading in UX-NAV-01"):
            self.check(self.reference + f"| {UX_ROW} | Open | {ISSUE} | {HEADING.replace('#open-observation', '#missing')} |")
        row = f"| {UX_ROW} | Open | {ISSUE} | {HEADING} |"
        with self.assertRaisesRegex(SystemExit, "Duplicate qualification scenario IDs: UX-NAV-01"):
            self.check(self.reference + row + "\n" + row)
        with self.assertRaisesRegex(SystemExit, "Unknown UX rows in qualification cases: UX-FRM-99"):
            self.check(self.reference + row.replace(UX_ROW, "UX-FRM-99"))


    def test_requires_an_observable_question_with_a_current_owner(self) -> None:
        row = f"| example-replay | H01 | Compare first row and offset | {ISSUE} | {EVIDENCE} |"
        reference = f"{self.reference}### Unresolved reference questions\n\n{row}\n"
        self.assertEqual(inventory.check_open_questions(reference, SCENARIOS, {24}, {24}), 1)
        with self.assertRaisesRegex(SystemExit, "Missing unresolved reference question inventory"):
            inventory.check_open_questions(self.reference, SCENARIOS, {24}, {24})
        with self.assertRaisesRegex(SystemExit, "No open owner for unresolved reference question example-replay"):
            inventory.check_open_questions(reference, SCENARIOS, {24}, {53})
        with self.assertRaisesRegex(SystemExit, "Implementation issue #24 in example-replay is absent"):
            inventory.check_open_questions(reference, SCENARIOS, {53}, {24})
        with self.assertRaisesRegex(SystemExit, "Duplicate unresolved reference question IDs: example-replay"):
            inventory.check_open_questions(reference + row, SCENARIOS, {24}, {24})
        with self.assertRaisesRegex(SystemExit, "Unknown scenario in unresolved reference question example-replay"):
            inventory.check_open_questions(reference.replace("H01", "H99"), SCENARIOS, {24}, {24})
        with self.assertRaisesRegex(SystemExit, "Incomplete unresolved reference question example-replay"):
            inventory.check_open_questions(reference.replace("Compare first row and offset", ""), SCENARIOS, {24}, {24})


class HelpAuditTests(unittest.TestCase):
    table = (
        "### Contextual Help audit\n\n"
        "| Context and command | Initial lines | Later lines | Scenarios | Owners | Current disposition |\n"
        "| --- | --- | --- | --- | --- | --- |\n"
        f"| Hex table | 10 | 50 | H25 | {ISSUE} | Opens the translation picker. |\n"
        f"| Text table | 20 | — | H25 | {ISSUE} | Opens the translation picker. |\n"
        "\nSeparate field inventory.\n\n| Field | Key |\n"
    )

    @patch.object(inventory, "HELP_AUDIT_COUNTS", (2, 1))
    def test_accounts_for_both_baselines_and_stops_at_the_end_of_the_table(self) -> None:
        self.assertEqual(inventory.check_help_audit(self.table, SCENARIOS, {24}), 2)

    @patch.object(inventory, "HELP_AUDIT_COUNTS", (2, 1))
    def test_rejects_missing_or_duplicate_labels_and_unknown_references(self) -> None:
        for original, replacement, message in (
            ("20 | —", "10 | —", "Duplicate initial Help baseline line IDs"),
            ("10 | 50", "10 | —", "Expected .* historical Help labels"),
            ("H25", "H99", "Unknown scenario in contextual Help audit"),
            (ISSUE, ISSUE.replace("#24", "#53").replace("issues/24", "issues/53"),
             "Implementation issue #53 .* is absent"),
        ):
            with self.subTest(message=message), self.assertRaisesRegex(SystemExit, message):
                inventory.check_help_audit(self.table.replace(original, replacement, 1), SCENARIOS, {24})


class DialogInventoryTests(unittest.TestCase):
    def test_requires_contexts(self) -> None:
        with self.assertRaisesRegex(SystemExit, "has no contexts"):
            inventory.check_dialog_inventory("# Empty inventory\n", SCENARIOS)

    def test_validates_references_and_ranges(self) -> None:
        row = "| Search | H06–H10, H19 | `F1` Help |"
        self.assertEqual(inventory.check_dialog_inventory(row, SCENARIOS), 1)
        for reference, message in (
            ("H06, H06", "Duplicate Search scenario link"),
            ("H10–H06", "Reversed scenario range in Search"),
            ("H24–H26", "Unknown scenario in Search: H26"),
            ("H6", "Invalid scenario reference in Search"),
        ):
            with self.subTest(reference=reference), self.assertRaisesRegex(SystemExit, message):
                inventory.check_dialog_inventory(row.replace("H06–H10, H19", reference), SCENARIOS)

    def test_rejects_duplicate_contexts(self) -> None:
        row = "| Search | H10 | `F1` Help |"
        with self.assertRaisesRegex(SystemExit, "Duplicate native dialog context IDs: Search"):
            inventory.check_dialog_inventory(f"{row}\n{row}", SCENARIOS)
