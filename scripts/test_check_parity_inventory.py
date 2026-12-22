"""Exercise the parity inventory using generated documentation fixtures."""

import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import check_parity_inventory as inventory
import replay_packages as packages
import replay_scenarios as scenarios


SCENARIOS = {f"H{number:02d}" for number in range(1, 26)}
UX_ROW = "UX-NAV-01"
ISSUE = "[#24](https://github.com/stokaro/hiewbie/issues/24)"
EVIDENCE = "[Windows: generated capture](../evidence/example.json)"
HEADING = "[Open oracle: example](#open-observation)"
WORKFLOWS = ("UI-005", "UI-008", "UI-011", "ISA-002", "EXT-005")


class LedgerTests(unittest.TestCase):
    ledger = "".join(
        f"| {name} | Partial | [Details](#{name.lower()}-details) |\n"
        for name in WORKFLOWS
    ) + "".join(
        f"### {name} details\n\n#### Workflow\n\nEvidence.\n\n#### Next case\n\nOther evidence.\n"
        for name in WORKFLOWS
    )

    def test_workflow_evidence_is_separate_from_status(self) -> None:
        inventory.check_workflow_sections(self.ledger.replace("Partial", "Implemented"))
        for name in WORKFLOWS:
            with self.subTest(name=name), self.assertRaisesRegex(SystemExit, name):
                inventory.check_workflow_sections(self.ledger.replace(f"#{name.lower()}-details", "#lost"))
        for bad in (self.ledger.replace(") |", ") Another change |", 1),
                    self.ledger.replace("### UI-005 details", "### Renamed"),
                    self.ledger.replace("#ui-005", "#ui-008"),
                    self.ledger.replace("#### Workflow", "Plain text", 1)):
            with self.subTest(bad=bad), self.assertRaisesRegex(SystemExit, "UI-005"):
                inventory.check_workflow_sections(bad)

    def test_independent_workflows_cannot_collapse_into_one_heading(self) -> None:
        for marker in ("", "#### Workflow", "####    "):
            with self.subTest(marker=marker), self.assertRaisesRegex(SystemExit, "UI-005"):
                inventory.check_workflow_sections(self.ledger.replace("#### Next case", marker, 1))
        with self.assertRaisesRegex(SystemExit, "UI-005"):
            inventory.check_workflow_sections(self.ledger.replace("Other evidence.", "  ", 1))

    def test_evidence_rows_must_remain_in_rendered_tables(self) -> None:
        header = "| Requirement | Status | Evidence |\n| --- | --- | --- |\n"
        row = "| FMT-013 | Implemented | Records |\n"
        next_row = "| FMT-014 | Implemented | Raw bytes |\n"
        inventory.check_table_rows(header + row + next_row)
        inventory.check_table_rows(header + row + "\n" + header + next_row)
        inventory.check_table_rows(header + row.replace("Records", r"Records \| bytes"))
        for bad in (header + row + "\n" + next_row,
                    header + row + "Comment\n" + next_row,
                    header + row + next_row.replace("Raw", "Raw |"),
                    header.replace(" | --- |", " |", 1) + next_row,
                    "| [UX-FRM-01](source) | P0 | Frame |\n",
                    "| UX-SRCH-06 | P1 | Search |\n",
                    "| [#1125](story) | Commit | Dialog |\n",
                    "| 8.8 | Archives | Packages |\n",
                    "| Release | [#98](story) | Verification |\n",
                    "| H01 | File | `probe` | Pass | Scope |\n"):
            with self.subTest(bad=bad), self.assertRaisesRegex(SystemExit, "table"):
                inventory.check_table_rows(bad)

    def test_literal_pipe_cannot_displace_a_license_cell(self) -> None:
        header = "| Input | Mapping | License |\n| --- | --- | --- |\n"
        row = "| ICU UCM data | Strict `|0` and decode-only `|3` | Unicode-3.0 |\n"
        with self.assertRaisesRegex(SystemExit, "ICU UCM data"):
            inventory.check_table_rows(header + row)
        inventory.check_table_rows(header + row.replace("`|", r"`\|"))

    def test_only_implemented_and_verified_rows_contribute_to_progress(self) -> None:
        rows = ("| UI-001 | Implemented | Test |\n"
                "| UI-002 | Verified | Run |\n"
                "| UI-003 | Partial | Gap |\n"
                "| UI-004 | Planned | Owner |\n")
        contract = {"UI-001", "UI-002", "UI-003", "UI-004"}
        self.assertEqual(inventory.remaining_requirements(rows, contract), {"UI-003", "UI-004"})
        for bad in (rows.replace("Partial", "Done"), rows.replace("Run", " "),
                    rows.replace("UI-001", "UI-004"), rows.replace("UI-002", "UI-005")):
            with self.subTest(bad=bad), self.assertRaises(SystemExit):
                inventory.remaining_requirements(bad, contract)

    def test_progress_tables_distinguish_measured_and_current_status(self) -> None:
        heading = ("| Implemented | Verified | Partial | Planned | Implemented or Verified |\n"
                   "| --- | --- | --- | --- | --- |\n")
        measured = heading + "| 1 | 1 | 1 | 0 | **2/3 (66.7%)** |\n"
        current = heading + "| 2 | 1 | 0 | 0 | **3/3 (100%)** |\n"
        previous = ("| UI-001 | Implemented | Test |\n"
                    "| UI-002 | Verified | Run |\n"
                    "| UI-003 | Partial | Gap |\n")
        latest = previous.replace("Partial | Gap", "Implemented | Review")
        contract = {"UI-001", "UI-002", "UI-003"}
        self.assertEqual(inventory.remaining_requirements(previous, contract, summary=measured), {"UI-003"})
        self.assertEqual(inventory.remaining_requirements(latest, contract, summary=current), set())
        partial = previous.replace("Partial | Gap", "Planned | Owner")
        for ledger, report in (
            (previous, current), (latest, measured), (partial, measured),
            (latest.replace("Verified", "Implemented"), current),
            (previous, measured.replace("66.7", "66.6")), (previous, measured.replace("2/3", "2/4")),
            (previous, measured.replace("Planned", "Partial")),
            (latest, current + measured), (latest, current + "| 0 | 0 | 0 | 3 | **0/3 (0%)** |\n"),
            (latest, ""),
        ):
            with self.subTest(report=report), self.assertRaisesRegex(SystemExit, "progress table"):
                inventory.remaining_requirements(ledger, contract, summary=report)

    def test_remaining_evidence_matches_the_measured_revision_by_id(self) -> None:
        report = ("| UI-001 | File | `test` | Pass | — |\n"
                  "| UI-002 | Keys | `other` | Pass | Screen review |\n"
                  "| UX-FRM-01 | File | `test` | Pass | Check |\n")
        inventory.check_remaining_evidence(report, {"UI-002"})
        for wrong in (report.replace("Screen review", "—"), report.replace("—", "Open"),
                      report.replace("UI-002", "UI-003")):
            with self.subTest(wrong=wrong), self.assertRaisesRegex(SystemExit, "Remaining evidence"):
                inventory.check_remaining_evidence(wrong, {"UI-002"})


class CandidateTests(unittest.TestCase):
    revision = "a" * 40
    digest = "f" * 64
    ledger = ("| TERM-001 | Implemented | [Run](#term-001-run) |\n"
              "| TEST-006 | Verified | [Inspect](#test-006-inspect) |\n"
              "| TEST-014 | Implemented | [Edit](#test-014-edit) |\n"
              "### TERM-001 run\n\nAt `aaaaaaaa` [run](evidence/main-candidate.md#execution-by-artifact)\n"
              "### TEST-006 inspect\n\nAt `aaaaaaaa` [inspect](evidence/main-candidate.md#identical-inputs)\n"
              "### TEST-014 edit\n\nAt `aaaaaaaa` [edit](evidence/main-candidate.md#open-edit-save-and-reopen)\n"
              "[notices](evidence/main-candidate.md#notices-and-archive-integrity)\n")
    page = (f"| Version | `1.0.0` |\n| Source commit | `{revision}` |\n"
            f"| [Cargo.lock](https://github.com/stokaro/hiewbie/blob/{revision}/Cargo.lock) SHA-256 | "
            f"`{hashlib.sha256(b'lock').hexdigest()}` |\n"
            "| [Verifier output](main-candidate.json) SHA-256 | `RECORD` |\n"
            "[Run](https://github.com/stokaro/hiewbie/actions/runs/42)\n"
            "[Output](main-candidate.json)\n## Execution by artifact\n## Identical inputs\n"
            "## Open, edit, save and reopen\n## Notices and archive integrity\n"
            f"```text\n{digest}  editor-1.0.0.tar.gz\n{'b' * 64}  both-1.0.0.zip\n```\n")
    targets = {"targets": [{"required": True, "artifact_template": "editor-{version}.tar.gz",
                            "triple": "a", "runtime": {"system": "macos", "minimum_class": "virtual-machine",
                                                       "minimum_versions": {"os": "15.0"}}},
                           {"required": False, "artifact_template": "optional-{version}.zip",
                            "triple": "b", "runtime": {"system": "macos", "minimum_versions": {"os": "15.1"}}}],
               "supplemental_artifacts": [{"required": True, "artifact_template": "both-{version}.zip",
                                           "inputs": ["a", "b"]}]}
    native = {"kind": "native", "target": "a",
              "runtime": {"minimum_runtime_tested": True, "class": "virtual-machine", "versions": {"os": "15.2"}}}
    universal = {"kind": "universal", "inputs": ["a", "b"],
                 "minimum_runtimes": [{"target": "a", "macos_version": "15.1"},
                                      {"target": "b", "macos_version": "15.2"}]}
    assets = [{"name": "editor-1.0.0.tar.gz", "sha256": digest, "verified": native},
              {"name": "both-1.0.0.zip", "sha256": "b" * 64, "verified": universal}]
    record = {"commit": revision, "version": "1.0.0", "assets": assets}

    def check(self, ledger=ledger, page=page, record=record, **kwargs) -> None:
        page = page.replace("RECORD", hashlib.sha256(json.dumps(record).encode()).hexdigest())
        files = {"docs/evidence/main-candidate.md": page, "docs/evidence/main-candidate.json": json.dumps(record),
                 "build/targets.json": json.dumps(self.targets)}
        with patch.object(inventory, "read", side_effect=files.__getitem__):
            inventory.check_package_evidence(ledger, set(), self.revision, **kwargs)

    def test_completed_rows_must_link_to_the_matching_package_evidence(self) -> None:
        self.check()
        inventory.check_package_evidence("", {"TERM-001", "TEST-006", "TEST-014"}, self.revision)
        for old in ("#term-001-run", "#test-006-inspect", "#test-014-edit", "aaaaaaaa",
                    "execution-by-artifact", "identical-inputs", "open-edit-save-and-reopen",
                    "notices-and-archive-integrity", "### TERM-001 run"):
            with self.subTest(old=old), self.assertRaises(SystemExit):
                self.check(ledger=self.ledger.replace(old, "wrong", 1))
        with self.assertRaises(SystemExit):
            self.check(ledger=self.ledger + "### TERM-001 run\n")

    def test_package_page_needs_the_source_run_and_complete_checksums(self) -> None:
        for old in (self.revision, "1.0.0", "main-candidate.json", "Identical inputs", "actions/runs/42",
                    self.digest, "both-1.0.0.zip"):
            with self.subTest(old=old), self.assertRaises(SystemExit):
                self.check(page=self.page.replace(old, "wrong", 1))
        for extra in ("both-1.0.0.zip", "extra-1.0.0.zip", "bad/name.zip", "bad name.zip"):
            with self.subTest(extra=extra), self.assertRaises(SystemExit):
                self.check(page=self.page.replace("```\n", f"{'b' * 64}  {extra}\n```\n"))

    def test_manifest_must_match_even_if_the_page_and_record_agree(self) -> None:
        self.check(record=dict(self.record, assets=self.assets[::-1]))
        for assets in (self.assets[:1], self.assets + self.assets[1:]):
            sums = "".join(f"{row['sha256']}  {row['name']}\n" for row in assets)
            with self.subTest(assets=assets), self.assertRaises(SystemExit):
                self.check(page=self.page.split("```text")[0] + f"```text\n{sums}```\n",
                           record=dict(self.record, assets=assets))
        for change in ({"commit": "b" * 40}, {"version": "1.0.1"}, {"assets": []},
                       {"assets": [self.assets[0], dict(self.assets[1], verified={"kind": "other"})]},
                       {"assets": [self.assets[0], dict(self.assets[1], verified={})]}):
            with self.subTest(change=change), self.assertRaises(SystemExit):
                self.check(record=dict(self.record, **change))

    def test_fresh_verifier_output_must_match_in_full(self) -> None:
        with TemporaryDirectory() as temp:
            path = Path(temp) / "verification.json"
            path.write_text(json.dumps(self.record, indent=2), encoding="utf-8")
            self.check(candidate_report=path)
            path.write_text(json.dumps(dict(self.record, commit="c" * 40)), encoding="utf-8")
            with self.assertRaisesRegex(SystemExit, "verifier"):
                self.check(candidate_report=path)
            path.write_text("[]", encoding="utf-8")
            with self.assertRaisesRegex(SystemExit, "verifier"):
                self.check(candidate_report=path)
            # JSON true and the number 1 compare equal in Python.
            raw = json.dumps(self.record).replace('"minimum_runtime_tested": true', '"minimum_runtime_tested": 1')
            self.assertNotEqual(raw, json.dumps(self.record))
            path.write_text(raw, encoding="utf-8")
            with self.assertRaisesRegex(SystemExit, "verifier"):
                self.check(candidate_report=path)

    def test_published_inventory_requires_the_resolved_tag_and_every_verified_file(self) -> None:
        sums = self.page.split("```text\n")[1].split("```")[0].encode()
        assets = [dict(row, size=1 + i) for i, row in enumerate(self.assets)]
        record = dict(self.record, assets=assets)
        uploads = [
            {"name": row["name"], "state": "uploaded", "size": row["size"], "digest": "sha256:" + row["sha256"]}
            for row in assets
        ]
        uploads.append({"name": "SHA256SUMS", "state": "uploaded", "size": len(sums),
                        "digest": "sha256:" + hashlib.sha256(sums).hexdigest()})
        download = "https://github.com/stokaro/hiewbie/releases/download/v1.0.0/"
        for upload in uploads:
            upload["browser_download_url"] = download + upload["name"]
        release = {"draft": False, "prerelease": False, "tag_name": "v1.0.0", "target_commitish": "main",
                   "published_at": "2026-12-21T11:04:13Z",
                   "html_url": "https://github.com/stokaro/hiewbie/releases/tag/v1.0.0",
                   "assets": uploads[::-1]}
        with TemporaryDirectory() as temp:
            report = Path(temp) / "downloaded.json"
            report.write_text(json.dumps(record), encoding="utf-8")
            metadata = Path(temp) / "release.json"

            def verify(data, commit=self.revision, fresh=report):
                metadata.write_text(json.dumps(data), encoding="utf-8")
                self.check(record=record, candidate_report=fresh, published_release=(metadata, commit))

            verify(release)
            reversed_sums = b"".join(reversed(sums.splitlines(keepends=True)))
            with self.assertRaisesRegex(SystemExit, "asset"):
                self.check(page=self.page.replace(sums.decode(), reversed_sums.decode()),
                           record=record, candidate_report=report, published_release=(metadata, self.revision))
            with self.assertRaisesRegex(SystemExit, "candidate-report"):
                verify(release, fresh=None)
            with self.assertRaisesRegex(SystemExit, "tag"):
                verify(release, commit="c" * 40)
            for change in ({"draft": True}, {"draft": 0}, {"prerelease": True}, {"prerelease": 0},
                           {"published_at": None}, {"published_at": True}, {"published_at": "not a date"},
                           {"published_at": "2026-12-21T11:04:13"},
                           {"tag_name": "v1.0.1"}, {"html_url": "elsewhere"},
                           {"assets": None}, {"assets": uploads + [uploads[1]]}, {"assets": uploads[:-1]}):
                with self.subTest(change=change), self.assertRaises(SystemExit):
                    verify(dict(release, **change))
            for i, upload in enumerate(uploads):
                other_digest = uploads[i - 1]["digest"]
                self.assertNotEqual(other_digest, upload["digest"])
                for change in ({"name": "unknown"}, {"size": 0}, {"size": True}, {"state": "starter"},
                               {"digest": None}, {"digest": other_digest}, {"browser_download_url": None},
                               {"browser_download_url": download + uploads[i - 1]["name"]},
                               {"browser_download_url": upload["browser_download_url"].replace("v1.0.0", "v1.0.1")}):
                    with self.subTest(index=i, change=change), self.assertRaisesRegex(SystemExit, "asset"):
                        altered = uploads.copy()
                        altered[i] = dict(upload, **change)
                        verify(dict(release, assets=altered))
            with self.assertRaisesRegex(SystemExit, "asset"):
                verify(dict(release, assets=[uploads[0], uploads[0], uploads[2]]))
            with self.assertRaisesRegex(SystemExit, "asset"):
                verify(dict(release, assets=[uploads[0], None, uploads[2]]))

    def test_preserve_the_verifier_output_even_when_archive_digests_are_unchanged(self) -> None:
        original = hashlib.sha256(json.dumps(self.record).encode()).hexdigest()
        with self.assertRaisesRegex(SystemExit, "verifier output"):
            self.check(record=dict(self.record, scope="other"), page=self.page.replace("RECORD", original))
        with self.assertRaisesRegex(SystemExit, "verifier output"):
            self.check(page=self.page + f"| [Verifier output](main-candidate.json) SHA-256 | `{self.digest}` |\n")

    def test_native_target_and_minimum_cannot_move_to_another_archive(self) -> None:
        for change in ({"target": "b"}, {"runtime": {}},
                       {"runtime": {"minimum_runtime_tested": False, "class": "native"}},
                       {"runtime": {"minimum_runtime_tested": True, "class": "emulated"}},
                       {"runtime": {"minimum_runtime_tested": True, "class": "other"}}):
            with self.subTest(change=change), self.assertRaisesRegex(SystemExit, "editor-1.0.0"):
                assets = [dict(self.assets[0], verified=dict(self.native, **change)), self.assets[1]]
                self.check(record=dict(self.record, assets=assets))

    def test_universal_needs_one_result_for_each_manifest_input(self) -> None:
        runs = self.universal["minimum_runtimes"]
        for change in ({"inputs": ["a", "a"]}, {"inputs": ["a"]}, {"minimum_runtimes": runs[:1]},
                       {"minimum_runtimes": [dict(runs[0], macos_version="16.0"), runs[1]]},
                       {"minimum_runtimes": [runs[0], dict(runs[1], macos_version="15.0")]},
                       {"minimum_runtimes": [runs[0], dict(runs[1], macos_version=15)]},
                       {"minimum_runtimes": [runs[0], runs[0]]}, {"minimum_runtimes": [None]}):
            with self.subTest(change=change), self.assertRaisesRegex(SystemExit, "both-1.0.0"):
                assets = [self.assets[0], dict(self.assets[1], verified=dict(self.universal, **change))]
                self.check(record=dict(self.record, assets=assets))

    def test_browser_records_include_current_and_minimum_runs(self) -> None:
        target = {"triple": "web", "runtime": {"minimum_versions": {"chrome": "120.0.0.1"}}}
        current = {"family": "Google Chrome", "version": "159.0.0.2"}
        floor = dict(current, version="120.0.0.1")
        verified = {"target": "web", "kind": "browser", "browsers": [current, floor]}
        packages.check_recorded_target("web.zip", target, verified)
        for browsers in ([floor], [current, current], [None, floor], [floor, current], [floor, floor],
                         [dict(current, version="99.0.0.1"), floor], [dict(current, version=159), floor],
                         [dict(current, version="current"), floor], [current, dict(floor, family="Other")]):
            with self.subTest(browsers=browsers), self.assertRaisesRegex(SystemExit, "web.zip"):
                packages.check_recorded_target("web.zip", target, dict(verified, browsers=browsers))

    def test_native_minimum_and_hardware_runs_have_distinct_version_requirements(self) -> None:
        hardware = {"minimum_class": "virtual-machine", "versions": ["os", "glibc"], "runner": "arm"}
        spec = {"system": "linux", "minimum_class": "emulated", "hardware_replay": hardware,
                "minimum_versions": {"os": "22.04", "glibc": "2.35", "kernel": "5.15"}}
        target = {"runtime": spec, "triple": "linux"}
        versions = dict(spec["minimum_versions"], kernel="5.15.0")
        runtime = {"minimum_runtime_tested": True, "class": "emulated", "versions": versions}
        repeat = {"runner": "arm", "class": "virtual-machine", "versions": dict(versions, kernel="6.8.0")}
        record = {"kind": "native", "target": "linux", "runtime": runtime}
        packages.check_recorded_target("linux", target, dict(record, hardware_replay=repeat))
        for invalid in (None, dict(repeat, runner="other"), dict(repeat, versions={}),
                        dict(repeat, versions=dict(versions, glibc="2.36")), {**repeat, "class": "emulated"}):
            with self.subTest(invalid=invalid), self.assertRaisesRegex(SystemExit, "linux"):
                packages.check_recorded_target("linux", target, dict(record, hardware_replay=invalid))
        for version in (None, "5.1", "5.150", "5.16", "5.15.bad"):
            bad = dict(runtime, versions=dict(versions, kernel=version))
            with self.subTest(version=version), self.assertRaisesRegex(SystemExit, "linux"):
                packages.check_recorded_target("linux", target, dict(record, runtime=bad, hardware_replay=repeat))

    def test_windows_needs_the_archive_run_on_its_own_build(self) -> None:
        versions = {"os": "10.0", "build": "17763"}
        target = {"triple": "win", "runtime": {"system": "windows", "minimum_versions": versions,
                                               "minimum_class": "virtual-machine"}}
        runtime = {"minimum_runtime_tested": True, "class": "native", "versions": versions}
        record = {"kind": "native", "target": "win", "runtime": runtime}
        replay = {"os_build": 17763, "passed": True, "helper_edit": "passed", "host_inspection": "passed",
                  "scenarios": 70}
        packages.check_recorded_target("win.zip", target, dict(record, windows_archive=replay))
        for invalid in (None, dict(replay, passed=False), dict(replay, helper_edit="failed"),
                        dict(replay, host_inspection="skipped"), dict(replay, os_build=26200),
                        dict(replay, scenarios=0)):
            with self.subTest(invalid=invalid), self.assertRaisesRegex(SystemExit, "win.zip"):
                packages.check_recorded_target("win.zip", target, dict(record, windows_archive=invalid))


    def test_history_uses_the_manifest_and_lockfile_at_the_measured_commit(self) -> None:
        files = {"build/targets.json": json.dumps(self.targets), "Cargo.lock": "lock"}

        def historical(root: Path, revision: str, path: str) -> str:
            self.assertEqual(root, Path("."))
            self.assertEqual(revision, self.revision)
            return files[path]

        with patch.object(inventory, "pinned", side_effect=historical):
            self.check(history=Path("."))
            files["Cargo.lock"] = "different"
            with self.assertRaisesRegex(SystemExit, "Cargo.lock"):
                self.check(history=Path("."))
            files["Cargo.lock"] = "lock"
            with self.assertRaisesRegex(SystemExit, "Cargo.lock"):
                self.check(history=Path("."), page=self.page + f"| [Cargo.lock](other) SHA-256 | `{self.digest}` |\n")
            files["build/targets.json"] = json.dumps(dict(self.targets, targets=[]))
            with self.assertRaises(SystemExit):
                self.check(history=Path("."))


class EpicEvidenceTests(unittest.TestCase):
    def test_links_in_headings_use_their_visible_text(self) -> None:
        self.assertEqual(inventory.markdown_anchors("## [ISA](../compatibility-status.md#isa)"), {"isa"})

    def test_epic_evidence_covers_every_item_in_its_repository(self) -> None:
        with TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            (root / "docs/evidence").mkdir(parents=True)
            (root / "docs/ledger.md").write_text("## UI\n", encoding="utf-8")
            revision = "a" * 40
            link = "[Result](../ledger.md#ui)"
            second = ISSUE.replace("24", "98")
            full = (
                f"[`aaaaaaaa`]({scenarios.REPO}commit/{revision})\n"
                f"| {ISSUE} Reference | Change | `UI-001` |\n"
                f"| {second} Release | Change | `TEST-014` |\n"
                "## Obligations outside the numbered ledger\n"
                f"| Topic 0 | {ISSUE}, all feature owners, {second} | {link} |\n"
                + "".join(f"| Topic {i} | {ISSUE} | {link} |\n" for i in range(1, 8))
                + "## Detailed acceptance checks\n"
                + "".join(f"| {section}.{item} | Check | {link} |\n"
                          for section, size in enumerate((6, 8, 6, 8, 7, 7, 4, 8), 1)
                          for item in range(1, size + 1))
            )
            inventory.check_epic_links(full, revision, root)
            source = (
                "### Obligations outside the numbered feature ledger\n\n"
                "| Contract obligation | Owners |\n| --- | --- |\n"
                "| Topic 0 | #24, all feature owners, #98 |\n"
                + "".join(f"| Topic {i} | #24 |\n" for i in range(1, 8))
                + "\n## Detailed specifications\n\n"
                + "".join(f"## {n}. Area\n\n" + "- [ ] Check\n" * count
                          for n, count in enumerate((6, 8, 6, 8, 7, 7, 4, 8), 1))
                + "## 9. Implementation sequence\n"
            )
            inventory.check_epic_links(full, revision, root, epic=source)
            inventory.check_epic_links(full, revision, root, epic=source.replace("[ ]", "[x]", 1))
            inventory.check_epic_links(full, revision, root, epic=source.replace("[ ]", "[x]"))
            for bad in (source.replace("- [ ] Check\n", "", 1), source + "- [ ] Added\n",
                        source.replace("8. Area", "5. Area"), source.replace("## Detailed specifications", "")):
                with self.subTest(source=bad[-80:]), self.assertRaisesRegex(SystemExit, "detailed"):
                    inventory.check_epic_links(full, revision, root, epic=bad)
            for bad in (full.replace("Topic 2", "Another topic"),
                        full.replace("all feature owners, ", ""),
                        full.replace(f"Topic 2 | {ISSUE}", f"Topic 2 | {second}")):
                with self.subTest(row=bad[:80]), self.assertRaisesRegex(SystemExit, "obligations in #1"):
                    inventory.check_epic_links(bad, revision, root, epic=source)
            for bad in (full.replace("2.8 |", "2.7 |"), full.replace("8.8 |", "8.9 |"),
                        full.replace("Topic 1", "Topic 2"), full.replace(f"Topic 2 | {ISSUE}", "Topic 2 | "),
                        full.replace(revision, "b" * 40), full.replace(link, "Pending", 1),
                        full.replace("md#ui", "md#missing"), full.replace("ledger", "absent", 1),
                        full.replace("../ledger.md", "../../../outside.md", 1)):
                with self.subTest(bad=bad), self.assertRaises(SystemExit):
                    inventory.check_epic_links(bad, revision, root)
            # A correct first owner must not mask a broken second link.
            for bad in (second.replace("issues/98", "issues/24"), second.replace("98", "987654"), ISSUE):
                corrupt = full.replace(f"all feature owners, {second}", f"all feature owners, {bad}")
                with self.subTest(owner=bad), self.assertRaises(SystemExit):
                    inventory.check_epic_links(corrupt, revision, root)


class OwnerIndexTests(unittest.TestCase):
    stories = {*range(24, 89), *range(90, 99), 132, 148, 626, 638, *range(665, 690)}
    proof = "[`aaaaaaaa`](https://github.com/stokaro/hiewbie/commit/" + "a" * 40 + ")"
    row = "| [#{0}](https://github.com/stokaro/hiewbie/issues/{0}) Command | " + proof + " | `UI-001` |\n"

    def setUp(self) -> None:
        self.index = "".join(self.row.format(n) for n in self.stories)
        self.issues = {n: {"state": "closed", "state_reason": "completed"} for n in self.stories}

    def test_owner_links_require_known_stories_and_complete_coverage(self) -> None:
        inventory.check_owners(self.index, {"UI-001"}, self.issues)
        del self.issues[148]
        with self.assertRaisesRegex(SystemExit, "Unknown story #148"):
            inventory.check_owners(self.index, {"UI-001"}, self.issues)
        with self.assertRaisesRegex(SystemExit, "Missing owners.*UX-SRCH-06"):
            inventory.check_owners(self.index, {"UI-001", UX_ROW, "UX-SRCH-06", "H22"}, None)
        extra = self.row.format(920).replace("`UI-001`", "`H22`, `UX-SRCH-06`")
        inventory.check_owners(self.index + extra, {"UI-001", "H22", "UX-SRCH-06"}, None)

    def test_completion_claims_must_match_the_issue_export(self) -> None:
        gate = "[Separate release gate](../build-and-release.md#10-delivery-phases-and-release-gates)"
        row = self.row.format(98)
        index = self.index.replace(row, row.replace(self.proof, gate))
        self.issues[98] = {"state": "open", "state_reason": None}
        inventory.check_owners(index, {"UI-001"}, self.issues, open_issues={98})
        inventory.check_owners(index, {"UI-001"}, {n: {} for n in self.stories}, open_issues={98})
        for state, reason in (("open", "reopened"), ("open", None), ("closed", "not_planned"),
                              ("closed", "duplicate"), ("closed", None)):
            self.issues[665] = {"state": state, "state_reason": reason}
            with self.subTest(state=state, reason=reason), self.assertRaisesRegex(SystemExit, "#665"):
                inventory.check_owners(index, {"UI-001"}, self.issues)
        with self.assertRaisesRegex(SystemExit, "#50"):
            inventory.check_owners(index, {"UI-001"}, None, open_issues={50, 98})
        # A subsequent release can satisfy the separate gate without rewriting the snapshot.
        self.issues[665] = self.issues[98] = {"state": "closed", "state_reason": "completed"}
        inventory.check_owners(index, {"UI-001"}, self.issues, open_issues=set())
        self.issues[98] = {"state": "closed", "state_reason": "not_planned"}
        with self.assertRaisesRegex(SystemExit, "#98"):
            inventory.check_owners(index, {"UI-001"}, self.issues, open_issues=set())
        with self.assertRaisesRegex(SystemExit, "#98"):
            inventory.check_owners(self.index, {"UI-001"}, None, open_issues={98})

    def test_every_assignment_must_survive_overlapping_coverage(self) -> None:
        assigned = {("25", "UI-001"), ("665", "UI-001")}
        extra = self.row.format(920).replace("UI-001", "H22")
        for n in (25, 665):
            story = self.row.format(n)
            wrong = self.index.replace(story, story.replace("UI-001", "H22"))
            # Every story, ID and commit remains present in both versions.
            with self.subTest(story=n), self.assertRaisesRegex(SystemExit, f"#{n}.*UI-001"):
                inventory.check_owners(wrong + extra, {"UI-001", "H22"}, None, assigned)
        inventory.check_owners(self.index + extra, {"UI-001", "H22"}, None, assigned)

    def test_assignment_sources_cover_the_original_tables_and_follow_ups(self) -> None:
        epic = "".join(f"| `UI-{n:03}` | Partial | #24, #25, #26, #27 |\n" for n in range(1, 157))
        epic += "".join(f"| `UX-FRM-{n:02}` | #28, #29 |\n" for n in range(1, 49))
        epic += "".join(f"| `H{n:02}` | #30 |\n" for n in range(1, 26))
        follow = "".join(f"- [x] #{n} — Review · `UI-001`, `UI-002`, `UI-003` · #999\n"
                         for n in range(665, 690))
        pairs = inventory.owner_assignments(epic, follow)
        self.assertEqual(len(pairs), 156 * 4 + 48 * 2 + 25 + 25 * 3)
        self.assertTrue({("25", "UI-001"), ("29", "UX-FRM-01"), ("30", "H25"), ("689", "UI-003")} <= pairs)
        self.assertNotIn(("999", "UI-001"), pairs)
        for bad in (epic.replace("H25", "H24"), epic.replace("#24, #25", "#24, #24", 1),
                    epic.replace("#24, ", ""), epic.replace("UX-FRM-01", "absent")):
            with self.subTest(epic=bad[-80:]), self.assertRaises(SystemExit):
                inventory.owner_assignments(bad, follow)
        for bad in (follow.replace("665", "666"), follow.replace(", `UI-002`, `UI-003`", ""),
                    follow.replace("UI-002", "UI-001", 1), follow.replace("689", "690")):
            with self.subTest(follow=bad[-80:]), self.assertRaises(SystemExit):
                inventory.owner_assignments(epic, bad)

    def test_overlapping_stories_cannot_hide_a_lost_owner_or_broken_link(self) -> None:
        for bad in (self.index.replace(self.row.format(667), ""),
                    self.index.replace(self.row.format(132), ""),
                    self.index + self.row.format(25),
                    self.index.replace("issues/626)", "issues/627)"),
                    self.index.replace(self.proof, " ", 1),
                    self.index.replace("UI-001", "UI-999", 1)):
            with self.subTest(bad=bad[:100]), self.assertRaises(SystemExit):
                inventory.check_owners(bad, {"UI-001"}, None)

    def test_owner_evidence_must_identify_the_right_story_and_commit(self) -> None:
        def verify(link):
            story = self.row.format(24)
            index = self.index.replace(story, story.replace(self.proof, link))
            return inventory.check_owners(index, {"UI-001"}, None)

        acceptance = "[Acceptance](https://github.com/stokaro/hiewbie/issues/24#issuecomment-42)"
        pr = "[#90](https://github.com/stokaro/hiewbie/pull/90)"
        self.assertEqual(verify(acceptance), {"a" * 40})
        self.assertEqual(verify(f"{pr} · {self.proof}"), {"a" * 40})
        for bad in ("done", pr, acceptance.replace("/24#", "/25#"), self.proof.replace("`a", "`b"),
                    self.proof[:-2] + ")", pr.replace("#90", "#91") + " · " + self.proof):
            with self.subTest(link=bad), self.assertRaises(SystemExit):
                verify(bad)

    def test_owner_commits_must_belong_to_the_measured_history(self) -> None:
        with patch.object(scenarios.subprocess, "run") as git:
            git.return_value.returncode = 0
            git.return_value.stdout = "a" * 40 + "\n" + "b" * 40 + "\n"
            scenarios.check_owner_history(Path("."), "a" * 40, {"b" * 40})
            with self.assertRaisesRegex(SystemExit, "outside the measured history"):
                scenarios.check_owner_history(Path("."), "a" * 40, {"c" * 40})
            git.return_value.returncode = 1
            with self.assertRaisesRegex(SystemExit, "Cannot read"):
                scenarios.check_owner_history(Path("."), "a" * 40, {"b" * 40})

    def test_explicit_anchor_ignores_fenced_examples(self) -> None:
        doc = '<a id="pe-summary-keys"></a>\n```html\n<a id="example"></a>\n```\n'
        self.assertEqual(inventory.markdown_anchors(doc), {"pe-summary-keys"})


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

    def test_every_ignored_test_needs_one_pass_from_the_same_revision(self) -> None:
        skipped = (
            "test sparse ... ignored, requires a sparse file\n"
            "test host::live ... ignored\n"
            "test result: ok. 1 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out\n"
            "test sparse ... ok\n"
        )
        main = self.log.replace("PASS:", skipped + "PASS:")
        extra = f"{self.revision}\ntest host::live ... ok\n{self.revision}\n"
        self.assertEqual(inventory.check_ignored(main, extra, self.revision), 2)
        for bad in (extra.replace("host::live", "host::live_extra"),
                    extra.replace(" ... ok", " ... FAILED"),
                    extra.replace(self.revision, "b" * 40),
                    extra.replace("test host", "test sparse ... ok\ntest host"),
                    extra.replace("test host", "test host::live ... ok\ntest host"),
                    extra + extra):
            with self.subTest(extra=bad), self.assertRaises(SystemExit):
                inventory.check_ignored(main, bad, self.revision)
        for bad in (self.log, main.replace("2 ignored", "1 ignored"),
                    main.replace("test sparse ... ok\n", ""),
                    main.replace("host::live ... ignored", "sparse ... ignored"),
                    main.replace("test host::live ... ignored\n", "")):
            with self.subTest(main=bad), self.assertRaises(SystemExit):
                inventory.check_ignored(bad, extra, self.revision)

    def test_pty_selectors_must_name_one_registered_replay(self) -> None:
        checks = inventory.replay_checks(self.report, self.contract)
        checks["H01"] = checks["UI-001"]
        inventory.check_pty_probes(checks, ["edit_save"])
        for registered in ([], ["edit_save_typo"], ["edit_save", "edit_save"]):
            with self.subTest(registered=registered), self.assertRaisesRegex(
                SystemExit, "UI-001 needs exactly one registered PTY probe for pty_smoke::edit_save"
            ):
                inventory.check_pty_probes(checks, registered)

    def test_a_reference_link_cannot_substitute_for_a_passing_ux_probe(self) -> None:
        expected = self.contract | {"UX-NAV-01"}
        linked = self.report + "| [UX-NAV-01](matrix) | P0 | UI-001 | [H01](reference) |\n"
        row = "| UX-NAV-01 | Switch modes | `terminal::mode_switch` | Pass | Native UI |\n"
        report = linked + row
        with self.assertRaisesRegex(SystemExit, "Missing.*UX-NAV-01"):
            inventory.replay_checks(linked, expected)
        with self.assertRaisesRegex(SystemExit, "Duplicate.*UX-NAV-01"):
            inventory.replay_checks(report + row, expected)
        with self.assertRaisesRegex(SystemExit, "UX-NAV-01 needs exactly one listed"):
            inventory.check_rust_list(report, expected, "terminal::keys: test\n")
        with self.assertRaisesRegex(SystemExit, "UX-NAV-01 needs exactly one passing"):
            inventory.check_replay(report, expected, self.log)
        complete = self.log.replace("PASS:", "test terminal::mode_switch ... ok\nPASS:")
        self.assertEqual(inventory.check_replay(report, expected, complete), (self.revision, 2, 1))

    def test_each_reference_case_needs_a_result_even_when_it_has_a_ux_link(self) -> None:
        expected = self.contract | {"H03", "H04"}
        mapped = self.report + "| [UX-EDIT-01](matrix) | P0 | EDIT-001 | [H03](a), [H04](b) |\n"
        restore = "| H03 | Restore a byte | `terminal::keys` | Pass | Hex byte |\n"
        switch = "| H04 | Tab | `terminal::field` | Pass | Caret |\n"
        with self.assertRaisesRegex(SystemExit, "Missing.*H04"):
            inventory.replay_checks(mapped + restore, expected)
        with self.assertRaisesRegex(SystemExit, "Duplicate.*H04"):
            inventory.replay_checks(mapped + restore + switch * 2, expected)
        report = mapped + restore + switch
        with self.assertRaisesRegex(SystemExit, "H04 needs exactly one listed"):
            inventory.check_rust_list(report, expected, "terminal::keys: test\n")
        with self.assertRaisesRegex(SystemExit, "H04 needs exactly one passing"):
            inventory.check_replay(report, expected, self.log)
        complete = self.log.replace("PASS:", "test terminal::field ... ok\nPASS:")
        self.assertEqual(inventory.check_replay(report, expected, complete), (self.revision, 2, 1))
        inventory.check_remaining_evidence(report, self.contract)

    def test_published_results_require_the_revision_in_the_log(self) -> None:
        self.assertEqual(inventory.check_replay(
            self.report, self.contract, self.log, measured=self.revision
        ), (self.revision, 1, 1))
        with self.assertRaisesRegex(SystemExit, "does not match the measured revision"):
            inventory.check_replay(self.report, self.contract, self.log, measured="b" * 40)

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


class ScenarioReplayTests(unittest.TestCase):
    revision = "a" * 40
    matrix = (
        "| UX-NAV-01 | P0 | UI-001, UI-002..004 | Navigate |\n"
        "| UX-OPS-01 | P1 | UI-016 | Additional |\n"
    )
    reference = (
        "| H01 | Action | Source | UX-NAV-01 | Issue | Evidence |\n"
        "| H02 | Action | Source | UX-NAV-01, UX-OPS-01 | Issue | Evidence |\n"
        "| UX-OPS-01 | Qualification | Issue | Evidence |\n"
    )

    def setUp(self) -> None:
        root = f"https://github.com/stokaro/hiewbie/blob/{self.revision}/"
        matrix = root + ".agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1"
        reference = root + "docs/reference/hiew-8.63.md?plain=1"
        self.navigation = (
            f"| [UX-NAV-01]({matrix}#L1) | P0 | UI-001, UI-002..004 | "
            f"[H01]({reference}#L1), [H02]({reference}#L2) |"
        )
        self.operations = (
            f"| [UX-OPS-01]({matrix}#L2) | P1 | UI-016 | "
            f"[H02]({reference}#L2), [Additional case]({reference}#L3) |"
        )
        self.report = (
            f"The [measured revision](https://github.com/stokaro/hiewbie/commit/{self.revision})\n"
            "## UX scenarios and reference evidence\n\n"
            "| Scenario | Priority | Requirements | Evidence and observations |\n"
            "| --- | --- | --- | --- |\n"
            f"{self.navigation}\n{self.operations}\n"
        )

    def test_baseline_requires_individual_ids_even_with_equal_totals(self) -> None:
        contract = {f"{g}-{n:03d}" for g, k in inventory.REQUIREMENT_BASELINE.items() for n in range(1, k + 1)}
        ux = {f"UX-{g}-{n:02d}" for g, k in inventory.UX_BASELINE.items() for n in range(1, k + 1)}
        self.assertEqual((len(contract), len(ux)), (157, 49))
        inventory.check_baseline(contract | {"UI-017"}, ux | {"UX-NAV-07"})
        with self.assertRaisesRegex(SystemExit, "UI-016.*UX-SRCH-06"):
            inventory.check_baseline((contract - {"UI-016"}) | {"UI-017"},
                                     (ux - {"UX-SRCH-06"}) | {"UX-NAV-07"})

    def test_refresh_and_offline_check_preserve_all_associations(self) -> None:
        rows = scenarios.scenario_rows(self.matrix, self.reference, self.revision)
        self.assertEqual(list(rows.values()), [self.navigation, self.operations])
        revision = scenarios.check_scenarios(self.report, "\n" + self.matrix, "\n\n" + self.reference)
        self.assertEqual(revision, self.revision)

    def test_rejects_missing_duplicate_and_unknown_rows(self) -> None:
        for bad in (self.report.split("## UX")[0], self.report * 2, self.report + self.navigation,
                    self.report.replace(self.operations, ""), self.report.replace("NAV-01", "NAV-08")):
            with self.subTest(bad=bad), self.assertRaises(SystemExit):
                scenarios.check_scenarios(bad, self.matrix, self.reference)

    def test_rejects_mixed_revisions_and_wrong_scenario_mappings(self) -> None:
        for old, new in (("P0", "P1"), ("UI-002..004", "UI-002"), ("[H01]", "[H02]"),
                         ("Additional case", "H03"), ("#L1", "#L0"), ("#L1", ""),
                         ("?plain=1", ""), ("?plain=1", "?plain=0"),
                         ("8.63.md", "8.62.md"), ("measured revision", "other revision"),
                         (self.revision, "b" * 40), ("blob/" + self.revision, "blob/" + "b" * 40)):
            with self.subTest(old=old), self.assertRaises(SystemExit):
                scenarios.check_scenarios(self.report.replace(old, new, 1), self.matrix, self.reference)

    def test_history_checks_exact_link_lines_at_the_measured_revision(self) -> None:
        def pinned(root: Path, revision: str, path: str) -> str:
            self.assertEqual(revision, self.revision)
            return {scenarios.MATRIX: self.matrix, scenarios.REFERENCE: self.reference}[path]

        with patch.object(scenarios, "pinned", side_effect=pinned):
            scenarios.check_scenarios(self.report, "\n" + self.matrix, self.reference, history=Path("."))
            for old in ("md?plain=1#L1", "md?plain=1#L3"):
                with self.subTest(old=old), self.assertRaisesRegex(SystemExit, "Incorrect source row"):
                    scenarios.check_scenarios(self.report.replace(old, "md?plain=1#L2", 1),
                                              self.matrix, self.reference, history=Path("."))

    def test_generation_refuses_missing_evidence_and_duplicate_cases(self) -> None:
        with self.assertRaisesRegex(SystemExit, "UX-OPS-01"):
            scenarios.scenario_rows(self.matrix, self.reference.splitlines()[0], self.revision)
        with self.assertRaisesRegex(SystemExit, "UX-NAV-01"):
            scenarios.scenario_rows(self.matrix * 2, self.reference, self.revision)
        with self.assertRaisesRegex(SystemExit, "full Git revision"):
            scenarios.pinned(Path("."), "main", scenarios.REFERENCE)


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
        indexed = set(inventory.load_issue_index(index_path))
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
