#!/usr/bin/env python3
"""Offline regressions for the packaged Windows ARM64 HEM replay."""

import copy
import io
import json
import struct
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

import qualify_windows_hem as replay


def image(machine: int) -> bytes:
    data = bytearray(80)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 60, 64)
    struct.pack_into("<4sH", data, 64, b"PE\0\0", machine)
    return bytes(data)


def make_package(directory: Path, editor: int = 0xAA64, helper: int = 0x14C) -> None:
    binaries = {replay.EDITOR: image(editor), replay.HOST: image(helper)}
    manifest = {
        "identity": {"target": replay.TARGET, "source_commit": "test", "sha256": replay.sha256(image(editor))},
        "files": {name: {"size": len(data), "sha256": replay.sha256(data)} for name, data in binaries.items()},
    }
    path = directory / "test.zip"
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("test/package.json", json.dumps(manifest))
        for name, data in binaries.items():
            archive.writestr("test/" + name, data)
    (directory / "SHA256SUMS").write_text(replay.sha256(path.read_bytes()) + "  test.zip\n")


class WindowsHemRecords(unittest.TestCase):
    def test_desktop_records_and_arm64_package_have_separate_evidence(self):
        docs = replay.ROOT / "docs"
        desktop = Path("evidence/hem/windows-qualification")
        reports = {
            path.parent.name: json.loads(path.read_text(encoding="utf-8"))
            for path in (docs / desktop).glob("*/result.json")
        }
        viewers = {
            "entropy-analyzer": {"entropy-analyzer": 12, "entropy-analyzer-small": 2},
            "pinvoke-viewer": {"pinvoke-viewer": 17},
        }
        for module, expected in viewers.items():
            record = reports[module]
            self.assertEqual(record["source_commit"], "eec8ebf5")
            self.assertIs(record["host"]["elevated"], False)
            self.assertEqual({s["name"]: len(s["checks"]) for s in record["scenarios"]}, expected)

        names = set()
        checks = 0
        for module, record in reports.items():
            with self.subTest(module=module):
                host = record["host"]
                self.assertEqual(host["session"], "interactive desktop of a logged-on user")
                self.assertEqual(host["architecture"], "AMD64")
                self.assertEqual(host["build"], "19044.7943")
                self.assertTrue(record["scenarios"])
                for case in record["scenarios"]:
                    self.assertNotIn(case["name"], names)
                    names.add(case["name"])
                    self.assertEqual(case["status"], "passed")
                    self.assertTrue(case["checks"])
                    for check in case["checks"]:
                        self.assertIs(check["passed"], True, case["name"])
                        checks += 1

        ledger = (docs / "compatibility-status.md").read_text(encoding="utf-8")
        totals = f"{len(reports)} reports, {len(names)} scenarios and {checks} checks"
        self.assertTrue(totals in ledger, totals)
        for path in ("capabilities.md", "compatibility-status.md"):
            text = (docs / path).read_text(encoding="utf-8")
            for link in ("adr/0012-windows-hem-helper.md#packaged-windows-arm64-replay",
                         *(f"{desktop.as_posix()}/{module}/README.md" for module in viewers)):
                self.assertTrue(f"]({link})" in text, (path, link))


class WindowsHemQualification(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.work = Path(self.temp.name)
        self.helper = {s["name"]: s for s in json.loads(replay.HELPER_RECORD.read_bytes())["scenarios"]}
        self.licensed = {s["name"]: s for s in json.loads(replay.HIEW_RECORD.read_bytes())["scenarios"]}

    def test_isolation_and_processor_are_required_before_fetch_or_execution(self):
        env = {"RUNNER_OS": "Windows", "RUNNER_ENVIRONMENT": "github-hosted", "RUNNER_ARCH": "ARM64"}
        system = {"manufacturer": "Microsoft Corporation", "model": "Virtual Machine",
                  "hypervisor": True, "cpu": [12]}
        replay.verify_guest(env, system)
        for override in ({"cpu": [9]}, {"model": "Desktop"}, {"hypervisor": False}, {"cpu": []}):
            with self.assertRaises(ValueError):
                replay.verify_guest(env, system | override)
        with (mock.patch.dict(replay.os.environ, env | {"RUNNER_ENVIRONMENT": "self-hosted"}),
              mock.patch.dict(replay.os.environ, {"HIEWBIE_HEM_GUEST": json.dumps(system)}),
              mock.patch.object(replay, "original") as fetch, mock.patch.object(replay, "cli") as run):
            with self.assertRaisesRegex(ValueError, "hosted"):
                replay.run(self.work, self.work, "test")
            fetch.assert_not_called()
            run.assert_not_called()

    def test_teardown_checks_the_running_process_and_helper_without_a_shell(self):
        ours = f'"python.exe","{replay.os.getpid()}","Console","1","1,200 K"\r\n'.encode()
        with (mock.patch.dict(replay.os.environ, {"SystemRoot": "Windows"}),
              mock.patch.object(replay.subprocess, "check_output", return_value=ours) as listing):
            replay.no_helper()
            self.assertTrue(listing.call_args.args[0][0].endswith("tasklist.exe"))
            listing.return_value = ours + b'"HIEWBIE-HEM-HOST.EXE","843","Console","1","5,300 K"\r\n'
            with self.assertRaisesRegex(ValueError, "outlived"):
                replay.no_helper()
            listing.return_value = b"no processes"
            with self.assertRaisesRegex(ValueError, "replay process"):
                replay.no_helper()

    def test_public_module_fetch_checks_download_cache_and_member_identity(self):
        blob = io.BytesIO()
        module = image(0x14C)
        with zipfile.ZipFile(blob, "w") as archive:
            archive.writestr("XorBlock.hem", module)
        data = blob.getvalue()
        record = {"modules": {"XorBlock": {"sha256": replay.sha256(module)}}}
        url = "https://example.invalid/XorBlock.zip"
        pins = {"XorBlock.zip": (url, replay.sha256(data))}
        with (mock.patch.dict(replay.reference.ARCHIVES, pins),
              mock.patch.object(replay.reference.urllib.request, "urlopen",
                                side_effect=[io.BytesIO(b"wrong"), io.BytesIO(data)]) as fetch):
            with self.assertRaisesRegex(SystemExit, "pinned archive"):
                replay.original("XorBlock", self.work, record)
            self.assertFalse((self.work / "XorBlock.zip").exists())
            self.assertEqual(replay.original("XorBlock", self.work, record), module)
            record["modules"]["XorBlock"]["sha256"] = "0" * 64
            with self.assertRaisesRegex(ValueError, "unrecognized XorBlock"):
                replay.original("XorBlock", self.work, record)
            self.assertEqual(fetch.call_count, 2)

    def test_archive_checksum_commit_and_both_machine_codes_are_required(self):
        make_package(self.work)
        files, identity = replay.package_files(self.work, "test")
        self.assertEqual(identity["helper_sha256"], replay.sha256(files[replay.HOST]))
        with self.assertRaisesRegex(ValueError, "commit"):
            replay.package_files(self.work, "other")
        with (self.work / "test.zip").open("ab") as archive:
            archive.write(b"changed")
        with self.assertRaisesRegex(ValueError, "checksum"):
            replay.package_files(self.work, "test")
        for machines in [(0x8664, 0x14C), (0xAA64, 0xAA64)]:
            make_package(self.work, *machines)
            with self.assertRaisesRegex(ValueError, "machine"):
                replay.package_files(self.work, "test")

    def test_generated_inputs_match_licensed_outputs_on_accept_and_cancel(self):
        for case in replay.SCENARIOS:
            row = self.licensed[case]
            source = replay.reference.pe_input() if row["input"] == "pe.exe" else bytes(range(256))
            result = replay.expected_bytes(case, source, row)
            changed = [i for i, (a, b) in enumerate(zip(result, source)) if a != b]
            self.assertEqual(changed, {"pe-entry": [0xA9], "xor": list(range(16, 32))}.get(case, []))
            with self.assertRaisesRegex(ValueError, "licensed"):
                replay.expected_bytes(case, source + b"x", row)

    def test_f11_replays_consent_review_and_history_without_saving_denied_edits(self):
        for case in replay.SCENARIOS:
            row = self.licensed[case]
            deny = replay.actions(row, "deny")
            self.assertEqual(deny[-2:], ["F8", "WaitFor=not loaded"])
            self.assertNotIn("F9", deny)
            if not self.helper[case]["report"].get("proposed_edit"):
                canceled = replay.actions(row, "cancel")
                self.assertEqual(canceled[-3:], ["WaitFor=: Completed", "Escape",
                                                "WaitFor=the document is unchanged"])
                self.assertNotIn("F9", canceled)
                continue
            undo = replay.actions(row, "undo")
            redo = replay.actions(row, "redo")
            self.assertEqual(undo[-3:], ["Ctrl+Z", "F9", "WaitFor=11Hem"])
            self.assertEqual(redo[-4:], ["Ctrl+Z", "Ctrl+Y", "F9", "WaitFor=11Hem"])
            self.assertLess(redo.index("WaitFor=F5 run once"), redo.index("WaitFor=Proposed edit"))

    def test_f11_supplies_a_versioned_ini_with_the_reference_start_mode(self):
        for case, mode in (("xor-cancel", "Hex"), ("pe-entry-declined", "Code")):
            with self.subTest(case=case):
                ini = replay.replay_ini(self.licensed[case])
                self.assertEqual(ini.splitlines(), ["[HiewIni 5.03]", "KbdFlush=Off", "StartMode=" + mode])
        with self.assertRaisesRegex(ValueError, "start mode"):
            replay.replay_ini({"start_mode": "unexpected"})

    def test_wrong_cli_reply_and_failed_or_incomplete_f11_sessions_are_rejected(self):
        expected = self.helper["pe-entry"]["report"]
        wrong = copy.deepcopy(expected)
        wrong["exchanges"][0]["answer"] = "n"
        with self.assertRaisesRegex(ValueError, "exchanges"):
            replay.verify_exchange(wrong, expected)
        proposal = expected["proposed_edit"]
        keys = ["WaitFor=Proposed edit"]
        report = {"exit_code": 0, "forced_termination": False, "frames": [
            {"action": "Initial", "screen": "data"},
            {"action": keys[0], "screen": "Proposed edit: " + proposal["summary"] + " F5 apply the edit"},
        ]}
        replay.check_console(report, keys, proposal)
        fallback = copy.deepcopy(report)
        fallback["frames"][0]["screen"] = "Invalid configuration. Using built-in settings"
        with self.assertRaisesRegex(ValueError, "settings"):
            replay.check_console(fallback, keys, proposal)
        for override in ({"exit_code": 1}, {"forced_termination": True}, {"frames": []}):
            with self.assertRaises(ValueError):
                replay.check_console(report | override, keys, proposal)
        with self.assertRaisesRegex(ValueError, "review"):
            replay.check_console(report, keys, None)
        with self.assertRaisesRegex(ValueError, "review"):
            replay.check_console(report, keys, proposal | {"summary": "wrong range"})


if __name__ == "__main__":
    unittest.main()
