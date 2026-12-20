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


class LedgerTests(unittest.TestCase):
    ledger = "".join(
        f"| {name} | Partial | [Details](#{name.lower()}-details) |\n"
        for name in ("UI-005", "UI-008", "UI-011")
    ) + "".join(
        f"### {name} details\n\n#### Workflow\n\nEvidence.\n"
        for name in ("UI-005", "UI-008", "UI-011")
    )

    def test_ui_evidence_is_separate_from_status(self) -> None:
        inventory.check_ui_evidence(self.ledger.replace("Partial", "Implemented"))
        for bad in (self.ledger.replace(") |", ") Another change |", 1),
                    self.ledger.replace("### UI-005 details", "### Renamed"),
                    self.ledger.replace("#ui-005", "#ui-008"),
                    self.ledger.replace("#### Workflow", "Plain text", 1)):
            with self.subTest(bad=bad), self.assertRaisesRegex(SystemExit, "UI-005"):
                inventory.check_ui_evidence(bad)


class ReplayTests(unittest.TestCase):
    revision = "a" * 40
    report = (
        "| UI-001 | Open file | `pty_smoke::edit_save` | Pass | Local PTY |\n"
        "| UI-002 | F keys | `terminal::keys` | Pass | #665 |\n"
        "| UI-003 | Modifier keys | `terminal::keys` | Pass | #665 |\n"
    )
    contract = {"UI-001", "UI-002", "UI-003"}
    log = f"{revision}\ntest terminal::keys ... ok\nPASS: pty_smoke::edit_save\n{revision}\n"

    def test_one_run_can_exercise_multiple_requirements(self) -> None:
        self.assertEqual(inventory.check_replay(self.report, self.contract, self.log),
                         (self.revision, 1, 1))

    def test_rust_discovery_requires_one_exact_name_even_for_shared_checks(self) -> None:
        listing = "terminal::keys: test\nother: test\n"
        self.assertEqual(inventory.check_rust_list(self.report, self.contract, listing), 1)
        for bad in ("", listing * 2, listing.replace("keys", "keys_new"),
                    listing.replace(": test", ": benchmark"), self.log):
            with self.subTest(bad=bad), self.assertRaisesRegex(SystemExit, "UI-002 needs exactly one"):
                inventory.check_rust_list(self.report, self.contract, bad)

    def test_incomplete_duplicate_and_extra_requirements_fail(self) -> None:
        for report in (self.report.replace("UI-001", "UI-003"),
                       self.report.replace("UI-001", "UI-004"),
                       self.report.replace("Pass", "Pending", 1),
                       self.report.replace("Open file", ""),
                       self.report + "| UI-001 | Missing fields |\n"):
            with self.subTest(report=report), self.assertRaises(SystemExit):
                inventory.check_replay(report, self.contract, self.log)

    def test_only_exact_test_names_and_passes_count(self) -> None:
        for log in (self.log.replace("::keys", "::keys_more"),
                    self.log.replace(" ... ok", " ... ignored"),
                    self.log.replace("PASS:", "SKIP:"),
                    self.log.replace("PASS:", "test terminal::keys ... ok\nPASS:"),
                    self.log.replace("PASS:", "test other ... FAILED\nPASS:")):
            with self.subTest(log=log), self.assertRaises(SystemExit):
                inventory.check_replay(self.report, self.contract, log)

    def test_incomplete_and_mixed_revisions_fail(self) -> None:
        for log in ("", self.log[:45], self.log + self.log,
                    self.log.replace("a" * 40, "b" * 40, 1),
                    self.log.replace("PASS:", "b" * 40 + "\nPASS:")):
            with self.subTest(log=log), self.assertRaises(SystemExit):
                inventory.check_replay(self.report, self.contract, log)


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


class CaptureIndexTests(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        evidence = self.root / "docs/evidence"
        evidence.mkdir(parents=True)
        (self.root / "docs/reference").mkdir()
        (self.root / "docs/reference/notes.md").write_text("## Capture differences\n", encoding="utf-8")
        (self.root / "crates").mkdir()
        (self.root / "crates/sample_tests.rs").write_text(
            "#[test]\nfn sample_matches_the_reference() {\n"
            "    let frame = screen(&mut ui, 80, 25);\n"
            "    assert_eq!(ui.editor.cursor(), offset(1));\n"
            "    helper(&mut ui);\n}\n\n"
            "fn helper() {\n    assert_unchanged(&mut ui, &original);\n}\n\n"
            "#[test]\nfn only_the_cursor() {\n    assert_eq!(ui.editor.cursor(), offset(1));\n}\n",
            encoding="utf-8",
        )
        (evidence / "hiew-8.63-sample.json").write_text(
            '{"candidate": {"commit": "0123abcd"}, "reference": "HIEW 8.63", "host": "ConPTY",'
            ' "size": [80, 25], "fixture": "41 42", "cases": [{"offset": 1}]}\n',
            encoding="utf-8",
        )
        self.entry = {
            "candidate_commit": "/candidate/commit",
            "reference_version": "/reference",
            "environment": "/host",
            "dimensions": "/size",
            "fixture": "/fixture",
            "expected": ["/cases", "/cases/0/offset"],
            "differences": "reference/notes.md#capture-differences",
            "regression": ["crates/sample_tests.rs::sample_matches_the_reference"],
        }

    def check(self, **changes: object) -> tuple[int, list[str]]:
        entry = {**self.entry, **changes}
        return inventory.check_capture_index({"captures": {"hiew-8.63-sample.json": entry}}, self.root)

    def test_resolves_every_field(self) -> None:
        self.assertEqual(self.check(), (1, []))

    def test_accepts_a_recorded_commit_and_reports_gaps(self) -> None:
        count, gaps = self.check(
            candidate_commit={"commit": "89abcdef", "basis": "recorded_with_capture"},
            dimensions={"gap": "Size not recorded."},
            fixture={"not_applicable": "No input file."},
        )
        self.assertEqual(count, 1)
        self.assertEqual(gaps, ["hiew-8.63-sample.json dimensions: Size not recorded."])

    def test_requires_every_capture_and_field(self) -> None:
        with self.assertRaisesRegex(SystemExit, "coverage differs"):
            inventory.check_capture_index({"captures": {}}, self.root)
        entry = dict(self.entry)
        del entry["fixture"]
        with self.assertRaisesRegex(SystemExit, "must list exactly"):
            inventory.check_capture_index({"captures": {"hiew-8.63-sample.json": entry}}, self.root)

    def test_rejects_unresolved_or_empty_pointers(self) -> None:
        with self.assertRaisesRegex(SystemExit, "Unresolved pointer"):
            self.check(fixture="/missing")
        with self.assertRaisesRegex(SystemExit, "Unresolved pointer"):
            self.check(expected="/cases/4")

    def test_rejects_values_of_the_wrong_kind(self) -> None:
        with self.assertRaisesRegex(SystemExit, "not a revision"):
            self.check(candidate_commit="/reference")
        with self.assertRaisesRegex(SystemExit, "Invalid recorded commit"):
            self.check(candidate_commit={"commit": "main", "basis": "recorded_with_capture"})
        with self.assertRaisesRegex(SystemExit, "no columns and rows"):
            self.check(dimensions="/host")

    def test_rejects_missing_difference_headings(self) -> None:
        with self.assertRaisesRegex(SystemExit, "Missing difference heading"):
            self.check(differences="reference/notes.md#other")
        with self.assertRaisesRegex(SystemExit, "Missing difference heading"):
            self.check(differences="reference/absent.md#capture-differences")

    def test_requires_existing_candidate_tests(self) -> None:
        self.assertEqual(self.check(regression=["crates/sample_tests.rs"]), (1, []))
        with self.assertRaisesRegex(SystemExit, "Missing regression file"):
            self.check(regression=["crates/absent_tests.rs::sample_matches_the_reference"])
        with self.assertRaisesRegex(SystemExit, "Missing regression for"):
            self.check(regression=["crates/sample_tests.rs::helper"])
        with self.assertRaisesRegex(SystemExit, "Invalid capture index value"):
            self.check(regression=[])

    def test_requires_every_resulting_state(self) -> None:
        cursor_only = ["crates/sample_tests.rs::only_the_cursor"]
        with self.assertRaisesRegex(SystemExit, "checks its bytes, transaction, viewport"):
            self.check(regression=cursor_only)
        reasons = {outcome: "No document is open." for outcome in ("bytes", "transaction", "viewport")}
        self.assertEqual(self.check(regression=cursor_only, unobserved=reasons), (1, []))

    def test_rejects_invalid_or_stale_exceptions(self) -> None:
        for unobserved in ({"colors": "Not recorded."}, {"cursor": ""}, ["cursor"]):
            with self.subTest(unobserved=unobserved), self.assertRaisesRegex(SystemExit, "Invalid unobserved"):
                self.check(unobserved=unobserved)
        with self.assertRaisesRegex(SystemExit, "already checks its cursor"):
            self.check(unobserved={"cursor": "No document is open."})
