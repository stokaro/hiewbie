#!/usr/bin/env python3
"""Offline tests of the HEM corpus runner: stages, checks, causes and the report."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import struct
import sys
import tempfile
import unittest
import zlib
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import hem_corpus_run as run  # noqa: E402

MODULE = {"kind": "module", "path": "GOTO.HEM", "machine": "x86", "dll": True, "hem_entry": True}
VARIANTS = [
    {"id": "test-goto", "plugin": "GOTO", "support": "included", "modules": [MODULE], "files": []},
    {"id": "test-sector", "plugin": "SECTOR", "support": "excluded", "modules": [MODULE], "files": []},
]
PASSING = {"module": {"name": "GOTO", "version": "1.00"}, "result": 0, "set_offset": "80", "exchanges": []}
# The causes of the real variants, before a test replaces them.
KNOWN_CAUSES = dict(run.CAUSES)


def outcome(report=None, copy=None, meta=None, environment=None, files=None) -> run.Outcome:
    return run.Outcome(report=report if report is not None else {"result": 0}, stderr="", meta=meta or {},
                       copy=copy, files=files or {}, environment=environment or {})


class InputSnapshotTests(unittest.TestCase):
    def test_excluded_modules_are_not_required_for_portable_qualification(self):
        excluded = {"id": "dosprog-sector", "support": "excluded", "files": [{"path": "SECTOR.HEM"}]}
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(
            run, "manifest", return_value={"variants": [excluded]}
        ):
            self.assertEqual(run.prepared_variants(Path(folder)), {})
            excluded["support"] = "included"
            with self.assertRaisesRegex(SystemExit, "has no SECTOR.HEM"):
                run.prepared_variants(Path(folder))

    def test_local_snapshot_records_modified_time_for_pe_time(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "pe.exe"
            path.write_bytes(run.PE)
            os.utime(path, (1_600_000_000, 1_600_000_000))
            after = run.input_after(path)
            self.assertEqual(after["size"], len(run.PE))
            self.assertEqual(after["sha256"], hashlib.sha256(run.PE).hexdigest())
            self.assertEqual(after["modified_utc"], "2020-09-13T12:26:40Z")


class ReduceTests(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        root = Path(self.folder.name)
        self.out = root / "out"
        self.out.mkdir()
        self.results = root / "results"
        self.environment = {"root": "C:\\probe", "os": "test", "capabilities": {"console_input": False}}
        for patch in (mock.patch.object(run, "manifest", return_value={"variants": VARIANTS}),
                      mock.patch.object(run, "RESULTS", self.results),
                      mock.patch.object(run, "REPORT", root / "results.md"),
                      mock.patch.object(run, "CAUSES", {}),
                      mock.patch.object(run, "SCENARIOS", [
                          run.Scenario("goto", "test-goto", ["--mode", "code"], "pe.exe", run.check_offset(0x80))])):
            patch.start()
            self.addCleanup(patch.stop)

    def reduce(self, report=None, stderr="", backend="windows-x64-hyperv") -> dict:
        (self.out / "environment.json").write_text(json.dumps(self.environment), encoding="utf-8")
        scenario = self.out / "goto"
        scenario.mkdir(exist_ok=True)
        if report is not None:
            (scenario / "report.json").write_text(json.dumps(report), encoding="utf-8")
        (scenario / "stderr.txt").write_text(stderr, encoding="utf-8")
        (scenario / "meta.json").write_text(json.dumps({"exit_code": 0}), encoding="utf-8")
        with mock.patch("builtins.print"):
            path = run.reduce(self.out, backend, "0123456789abcdef")
        return json.loads(path.read_text(encoding="utf-8"))

    def variant(self, record: dict, name: str = "test-goto") -> dict:
        return next(entry for entry in record["variants"] if entry["id"] == name)

    def statuses(self, entry: dict) -> list[str]:
        return [stage["status"] for stage in entry["stages"]]

    def test_a_verified_result_passes_every_stage(self):
        entry = self.variant(self.reduce(PASSING))
        self.assertEqual(entry["status"], "passed")
        self.assertEqual(self.statuses(entry), ["passed"] * 7)
        self.assertEqual([check["passed"] for check in entry["scenarios"][0]["checks"]], [True, True])

    def test_a_wrong_result_fails_only_the_last_stage(self):
        entry = self.variant(self.reduce({**PASSING, "set_offset": "90"}))
        self.assertEqual(entry["status"], "failed")
        self.assertEqual(self.statuses(entry), ["passed"] * 6 + ["failed"])
        self.assertIn("expected 80", entry["stages"][6]["detail"])

    def test_a_crash_fails_the_operation(self):
        entry = self.variant(self.reduce({**PASSING, "result": None,
                                          "error": "the module crashed with exception C0000005"}))
        self.assertEqual(self.statuses(entry), ["passed"] * 5 + ["failed", "not_run"])

    def test_a_backend_without_hem_is_blocked_at_loading(self):
        record = self.reduce(stderr="hiewbie: original HEM modules run only on Windows", backend="macos-arm64")
        entry = self.variant(record)
        self.assertEqual(entry["status"], "blocked")
        self.assertEqual(self.statuses(entry), ["passed", "passed", "blocked"] + ["not_run"] * 4)
        self.assertEqual(entry["cause"]["category"], "backend")
        self.assertEqual(entry["cause"]["issues"], [516, 576])

    def test_a_best_effort_artifact_that_cannot_initialize_fails_loading(self):
        record = self.reduce(
            stderr=(
                "hiewbie: cannot load HEM module: custom.hem during initialization: "
                "unsupported Win32 service: CustomCall"
            ),
            backend="macos-arm64",
        )
        entry = self.variant(record)
        self.assertEqual(entry["status"], "failed")
        self.assertEqual(self.statuses(entry), ["passed", "passed", "failed"] + ["not_run"] * 4)
        self.assertIsNone(entry.get("cause"))

    def test_an_unobservable_check_is_blocked(self):
        with mock.patch.object(run, "SCENARIOS", [
                run.Scenario("goto", "test-goto", ["--mode", "hex"], "data.bin", run.check_keys)]):
            entry = self.variant(self.reduce(PASSING))
        self.assertEqual(self.statuses(entry), ["passed"] * 6 + ["blocked"])
        self.assertIn("not observable", entry["stages"][6]["detail"])

    def test_a_dependency_on_hiew_internals_blocks_the_operation_with_its_cause(self):
        cause = run.Cause("hiew-internals", "needs HIEW32.EXE", True, [575],
                          lambda outcome: "Unsupported version" in str(outcome.report.get("error")))
        with mock.patch.object(run, "CAUSES", {"test-goto": cause}):
            entry = self.variant(self.reduce({**PASSING, "result": -1,
                                              "error": "Unsupported version of HIEW32.EXE ..."}))
        self.assertEqual(entry["status"], "blocked")
        self.assertEqual(self.statuses(entry), ["passed"] * 5 + ["blocked", "not_run"])
        self.assertEqual(entry["cause"], {"category": "hiew-internals", "text": "needs HIEW32.EXE",
                                          "established": True, "issues": [575]})

    def test_keys_that_do_not_reach_a_hook_block_the_operation(self):
        report = {**PASSING, "hooks": ["ReadConsoleInputA"]}
        with mock.patch.object(run, "CAUSES", {"test-goto": KNOWN_CAUSES["dosprog-kbd-cyr"]}):
            entry = self.variant(self.reduce(report))
        self.assertEqual(self.statuses(entry), ["passed"] * 5 + ["blocked", "not_run"])
        self.assertEqual(entry["stages"][5]["detail"], "result 0, hooks ['ReadConsoleInputA']")
        self.assertEqual(entry["cause"]["issues"], [598])
        with mock.patch.object(run, "CAUSES", {"test-goto": KNOWN_CAUSES["dosprog-kbd-cyr"]}):
            entry = self.variant(self.reduce({**report, "key_changes": []}))
        self.assertEqual(entry["status"], "blocked")
        # Once a probe key changes, the checks decide.
        changed = [{"index": 6, "virtual_key": "46", "pressed": True, "before": "66", "after": "A0"}]
        with mock.patch.object(run, "CAUSES", {"test-goto": KNOWN_CAUSES["dosprog-kbd-cyr"]}):
            entry = self.variant(self.reduce({**report, "key_changes": changed}))
        self.assertEqual(entry["status"], "passed")

    def test_an_unexplained_failure_has_no_cause(self):
        entry = self.variant(self.reduce({**PASSING, "set_offset": "90"}))
        self.assertNotIn("cause", entry)

    def test_sector_is_excluded_and_not_run(self):
        entry = self.variant(self.reduce(PASSING), "test-sector")
        self.assertEqual(entry["status"], "excluded")
        self.assertEqual(entry["stages"], [])

    def test_results_name_no_folder_of_the_run(self):
        report = {**PASSING, "exchanges": [{"service": "GetString", "title": "File",
                                            "answer": "text:C:\\probe\\work\\goto\\orig.bin"}]}
        record = self.reduce(report)
        text = json.dumps(record)
        # probe.lib is an input name; only the run folder must not appear.
        self.assertNotIn("C:\\probe", text.replace("\\\\", "\\"))
        self.assertNotIn("root", record["environment"])
        self.assertEqual(self.variant(record)["scenarios"][0]["exchanges"][0]["answer"],
                         "text:KIT\\work\\goto\\orig.bin")

    def test_older_results_keep_the_current_denominator_and_exclude_sector(self):
        self.reduce(PASSING)
        added = {**VARIANTS[0], "id": "test-added"}
        with mock.patch.object(run, "manifest", return_value={"variants": [*VARIANTS, added]}), \
                mock.patch("builtins.print"):
            text = run.report(argparse.Namespace(check=False))
        self.assertIn("1 of 2 supported variants passed.", text)
        self.assertIn("Variants missing from this run: 1 (`not_run`).", text)
        self.assertIn("| `test-added` | GOTO | `not_run` |", text)

    def test_the_report_covers_every_backend_and_detects_a_stale_copy(self):
        self.reduce({**PASSING, "set_offset": "90"})
        with mock.patch("builtins.print"):
            text = run.report(argparse.Namespace(check=False))
        self.assertIn("| `test-goto` | GOTO | `failed` | `not_run` | `not_run` |", text)
        self.assertIn("| `test-sector` | SECTOR | `excluded` | `excluded` | `excluded` |", text)
        self.assertIn("No run: `not_run`, no Linux x86-64 corpus run is recorded.", text)
        self.assertIn("No run: `not_run`, no Windows ARM64 corpus run is recorded.", text)
        self.assertIn("verified XorBlock and PeEntryPointHere in the opt-in Chromium package", text)
        self.assertIn("No run: `not_run`, no browser corpus run is recorded.", text)
        self.assertIn("not established", text)
        run.report(argparse.Namespace(check=True))
        run.REPORT.write_text(text + "edited\n", encoding="utf-8")
        with self.assertRaises(SystemExit):
            run.report(argparse.Namespace(check=True))


class CheckTests(unittest.TestCase):
    def section_field(self, index: int, offset: int) -> int:
        return run.PE_TABLE + 40 * index + offset

    def test_section_flags_must_gain_rwe_and_nothing_else(self):
        copy = bytearray(run.PE)
        for index in range(run.PE_SECTIONS):
            copy[self.section_field(index, 39)] = 0xFF
        self.assertTrue(all(passed for _, passed, _ in run.check_rwe(outcome(copy=bytes(copy)))))
        copy[0x10] ^= 1
        failed = [name for name, passed, _ in run.check_rwe(outcome(copy=bytes(copy))) if passed is False]
        self.assertEqual(failed, ["only the expected fields changed"])

    def test_virtual_sizes_must_cover_the_raw_data(self):
        copy = bytearray(run.PE)
        for index, entry in enumerate(run.sections(run.PE)):
            struct.pack_into("<I", copy, self.section_field(index, 8), max(entry[1], entry[3]))
        self.assertTrue(all(passed for _, passed, _ in run.check_tails(outcome(copy=bytes(copy)))))
        self.assertFalse(run.check_tails(outcome(copy=run.PE))[2][1])

    def test_import_hints_must_equal_the_export_indices_of_the_backend(self):
        self.assertEqual(run.PORTABLE_IMPORT_HINTS, {"ExitProcess": 28, "GetModuleHandleA": 87})
        environment = {"import_hints": {"ExitProcess": 354, "GetModuleHandleA": 633}}
        rdata = next(entry for entry in run.sections(run.PE) if entry[0] == ".rdata")
        copy = bytearray(run.PE)
        for index, hint in enumerate((354, 633)):
            rva = struct.unpack_from("<I", run.PE, rdata[4] + 0x40 + 4 * index)[0]
            struct.pack_into("<H", copy, rva - rdata[2] + rdata[4], hint)
        self.assertTrue(all(passed for _, passed, _ in run.check_hints(outcome(copy=bytes(copy),
                                                                                  environment=environment))))
        wrong = {"import_hints": {"ExitProcess": 355, "GetModuleHandleA": 633}}
        self.assertFalse(run.check_hints(outcome(copy=bytes(copy), environment=wrong))[2][1])
        self.assertFalse(run.check_hints(outcome(copy=bytes(copy)))[2][1])

    def test_the_relocations_stripped_flag_is_the_only_change(self):
        copy = bytearray(run.PE)
        copy[run.E_LFANEW + 22] |= 1
        self.assertTrue(all(passed for _, passed, _ in run.check_aslr(outcome(copy=bytes(copy)))))

    def test_overlay_strip_checks_native_write_and_portable_review_separately(self):
        native = outcome(
            report={"result": 0, "file_changed": True},
            meta={"input_after": {"size": len(run.PE), "sha256": hashlib.sha256(run.PE).hexdigest()}},
        )
        self.assertTrue(all(passed for _, passed, _ in run.check_overlay_strip(native)))

        portable = outcome(
            report={"result": 0, "proposed_edit": {"copied": True}},
            copy=run.PE,
            meta={"input_after": {"size": len(run.PE + run.OVERLAY),
                                  "sha256": hashlib.sha256(run.PE + run.OVERLAY).hexdigest()}},
        )
        self.assertTrue(all(passed for _, passed, _ in run.check_overlay_strip(portable)))
        broken = outcome(report=portable.report, copy=run.PE + b"X", meta=portable.meta)
        self.assertFalse(run.check_overlay_strip(broken)[1][1])

    def test_digests_and_copy_formats_are_computed_here(self):
        block = run.DATA[0x10:0x20]
        self.assertEqual(run.digests(block)[0], f"{zlib.crc32(block):08X}")
        self.assertEqual(run.digests(block)[1], hashlib.md5(block).hexdigest())
        formats = run.copyas_formats(block)
        self.assertEqual(formats[0], "101112131415161718191a1b1c1d1e1f")
        self.assertEqual(formats[3].split(", ")[:2], ["0x10", "0x11"])
        self.assertEqual(formats[5].split(", ")[-1], "&H1F")

    def test_c_bytes_on_the_clipboard_skip_the_size_definition(self):
        text = "#define MB_BUF_SIZE 0x40\r\nunsigned char b[MB_BUF_SIZE] = {\r\n" + ", ".join(
            f"0x{byte:02X}" for byte in run.DATA[:0x40]) + "\r\n};\r\n"
        environment = {"capabilities": {"clipboard_without_window": True}}
        checks = run.check_mbytes2(outcome(meta={"clipboard": text}, environment=environment))
        self.assertEqual(checks[1][:2], ("the clipboard holds the block as C bytes", True))
        self.assertIsNone(run.check_mbytes2(outcome(meta={"clipboard": text}))[1][1])

    def test_cursor_must_hook_the_output_and_mask_the_cursor_row(self):
        report = {"result": 0, "hooks": ["WriteConsoleOutputW"], "screen_changes": run.CURSOR_CHANGES}
        self.assertTrue(all(passed for _, passed, _ in run.check_cursor(outcome(report))))
        unmasked = {**report, "screen_changes": []}
        self.assertFalse(run.check_cursor(outcome(unmasked))[2][1])
        self.assertFalse(run.check_cursor(outcome({"result": 0}))[1][1])

    def test_typed_keys_come_from_the_report_or_from_the_console(self):
        reported = {"result": 0, "console_keys": [{"pressed": True, "virtual_key": "08", "control": "0008"}]}
        self.assertTrue(run.check_keys(outcome(report=reported))[1][1])
        self.assertFalse(run.check_keys(outcome(report={**reported, "console_keys": []}))[1][1])
        console = {"capabilities": {"console_input": True}}
        left = {"keys": ["vk=08 down=1 ctrl=0008"]}
        self.assertTrue(run.check_keys(outcome(meta=left, environment=console))[1][1])
        self.assertFalse(run.check_keys(outcome(meta={"keys": ["vk=08 down=1 ctrl=0000"]},
                                                environment=console))[1][1])
        self.assertIsNone(run.check_keys(outcome(meta=left))[1][1])

    def test_the_file_time_must_be_the_link_time(self):
        good = {"input_after": {"sha256": hashlib.sha256(run.PE).hexdigest(), "modified_utc": "2020-09-13T12:26:40Z"}}
        self.assertTrue(all(passed for _, passed, _ in run.check_pe_time(outcome(meta=good))))
        late = {"input_after": {**good["input_after"], "modified_utc": "2026-12-13T13:26:02Z"}}
        self.assertFalse(run.check_pe_time(outcome(meta=late))[1][1])

    def test_kiewtai_must_match_every_reference_label_and_color(self):
        expected = run.reference_report("kiewtai-pe")
        report = {"result": 0, "labels": expected["labels"], "colors": expected["colors"]}
        meta = {"input_after": {"sha256": hashlib.sha256(run.PE).hexdigest()}}
        self.assertTrue(all(passed for _, passed, _ in run.check_kiewtai(outcome(report=report, meta=meta))))
        changed = {**report, "labels": [*report["labels"][:-1], {**report["labels"][-1], "offset": "BAD"}]}
        self.assertFalse(run.check_kiewtai(outcome(report=changed, meta=meta))[2][1])

    def test_sdk_samples_must_load_the_peer_and_call_its_gate(self):
        report = {
            "result": 0,
            "peers": [{"short_name": "Sample TWO",
                       "sha256": "8e921da3a7a1c607dc562c6d8634fa76900a0b8406596e2db31d8ffe2eac6b0d"}],
            "hem2hem": [{"requested": "SAMPLE TWO", "result": 0}],
            "exchanges": [
                {"service": "Menu"},
                {"service": "Message", "title": " SAMPLE NUMBER TWO ",
                 "text": ["Hello from sample ONE!"]},
            ],
            "proposed_edit": None,
        }
        self.assertTrue(all(passed for _, passed, _ in run.check_sdk_hem2hem(outcome(report=report))))
        broken = {**report, "hem2hem": [{"requested": "SAMPLE TWO", "result": -8}]}
        self.assertFalse(run.check_sdk_hem2hem(outcome(report=broken))[2][1])


class ScenarioTests(unittest.TestCase):
    def test_every_supported_variant_has_a_scenario(self):
        variants = {variant["id"]: variant for variant in run.manifest()["variants"]}
        covered = {scenario.variant for scenario in run.SCENARIOS}
        self.assertEqual(covered - set(variants), set())
        supported = {name for name, variant in variants.items() if variant["support"] != "excluded"}
        self.assertEqual(supported, covered)
        self.assertEqual({name for name, variant in variants.items() if variant["support"] == "excluded"},
                         {"dosprog-sector"})
        self.assertEqual(len({scenario.name for scenario in run.SCENARIOS}), len(run.SCENARIOS))

    def test_the_kit_lists_each_scenario_with_its_module(self):
        variants = {variant["id"]: variant for variant in run.manifest()["variants"]}
        records = run.scenario_records(variants)
        crack = next(record for record in records if record["name"] == "crack")
        self.assertEqual(crack["module"], "Hem\\dosprog-crack\\crack.hem")
        self.assertEqual(crack["extras"], ["orig.bin"])
        samples = next(record for record in records if record["name"] == "hiew-sdk-hem2hem")
        self.assertEqual(samples["module"], "Hem\\hiew-sdk-samples\\Compliled\\Sample1.hem")
        self.assertEqual(samples["peers"], ["Compliled\\Sample2.hem"])
        self.assertTrue(all(record["input"] in run.INPUTS for record in records))
        self.assertTrue(run.RUN_COMMAND.endswith("tar -cf out.tar out\r\n"))


if __name__ == "__main__":
    unittest.main()
