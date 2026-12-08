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
        return inventory.check_reference_scenarios(reference, {UX_ROW})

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
        self.assertEqual(inventory.check_reference_scenarios(self.reference, {UX_ROW}, indexed), SCENARIOS)
        dangling = self.reference.replace(ISSUE, "[#42](https://github.com/stokaro/hiewbie/issues/42)", 1)
        with self.assertRaisesRegex(SystemExit, "Implementation issue #42 in H01 is absent"):
            inventory.check_reference_scenarios(dangling, {UX_ROW}, indexed)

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
