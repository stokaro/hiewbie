#!/usr/bin/env python3
"""Offline contract tests for the portable HEM qualification replay."""

from __future__ import annotations

import json
import os
import struct
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import replay_hem_qualification as replay  # noqa: E402


class ReplayContractTests(unittest.TestCase):
    def test_profiles_cover_all_qualified_artifacts(self):
        with tempfile.TemporaryDirectory() as temporary:
            profiles = replay.profiles(Path(temporary))
        self.assertEqual(len(profiles), 70)
        self.assertEqual(
            {name for profile in profiles for name, _ in profile.modules},
            {
                "PeEntryPointHere.hem",
                "XorBlock.hem",
                "SubBlock.hem",
                "AddBlock.hem",
                "FileWalker.hem",
                "BASE64.HEM",
                "mbytes2csrc.hem",
                "CheckSumAdjust.hem",
                "LibView.hem",
                "ElTorito.hem",
                "GOTO.HEM",
                "BLOCK.HEM",
                "BL_MD5.HEM",
                "MBYTES2.HEM",
                "KBD_CYR.HEM",
                "cursor.HEM",
                "CRACK.HEM",
                "PE_SPLIT.HEM",
                "PE_WIN9X.HEM",
                "kiewtai.hem",
                "Sample1.hem",
                "Sample2.hem",
                "BL_FILE.HEM",
                "locate.HEM",
                "CopyAs.hem",
                "Hashes_200.hem",
                "copyas.hem",
                "hashes.hem",
                "keyhelp.hem",
                "PE_TAIL.hem",
                "PE_TIME.HEM",
                "PE_RWE.HEM",
                "PE_TAILS.HEM",
                "PE_HINTS.HEM",
                "PE_OVL.HEM",
                "PE_ASLR.HEM",
            },
        )

    def test_preparation_gives_the_mirror_only_to_the_download_step(self):
        for mirror, expected in ((None, []), (Path("mirror"), ["--mirror", "mirror"])):
            with self.subTest(mirror=mirror), tempfile.TemporaryDirectory() as temporary, \
                    mock.patch.object(replay.reference, "fetch_module", return_value=b"module"), \
                    mock.patch.object(replay.subprocess, "run") as run:
                replay.prepare(Path(temporary), None, mirror)
                fetch, prepare = (call.args[0] for call in run.call_args_list)
                self.assertEqual(fetch[2:4], ["fetch", "--fail-fast"])
                at = fetch.index("--mirror") if "--mirror" in fetch else len(fetch)
                self.assertEqual(fetch[at:at + 2], expected)
                self.assertEqual(prepare[2], "prepare")
                self.assertNotIn("--mirror", prepare)

    def test_record_has_one_sorted_trace_for_every_profile(self):
        record = json.loads(replay.RECORD.read_text(encoding="utf-8"))
        with tempfile.TemporaryDirectory() as temporary:
            expected = {profile.name for profile in replay.profiles(Path(temporary))}
        self.assertEqual(set(record["profiles"]), expected)
        self.assertEqual(record["resource_profiles"], replay.RESOURCE_PROFILES)
        for profile in record["profiles"].values():
            self.assertEqual(profile["trace"], sorted(set(profile["trace"])))
            self.assertTrue(profile["artifacts"])
            self.assertIn(profile["resource_profile"], record["resource_profiles"])

    def test_svd_hashes_hiew_record_matches_generated_inputs(self):
        oracle = json.loads((replay.ROOT / "docs/evidence/hem/svd-hashes-hiew-863.json").read_text())
        traces = json.loads(replay.RECORD.read_text())["profiles"]
        for scenario in oracle["scenarios"]:
            source = (replay.reference.pe_input() if scenario["name"].endswith("file")
                      else bytes(range(256)))
            hashed = source if scenario["name"].endswith("file") else source[0x10:0x20]
            with self.subTest(scenario=scenario["name"]):
                self.assertEqual(scenario["input_size"], len(source))
                self.assertEqual(scenario["input_sha256"], replay.sha256(source))
                self.assertEqual(scenario["input_after_sha256"], replay.sha256(source))
                self.assertEqual(scenario["changed_bytes"], [])
                self.assertEqual(scenario["result_values"], replay.svd_hashes_values(hashed))
                self.assertEqual(traces[scenario["name"]]["artifacts"][0]["sha256"],
                                 oracle["module"]["sha256"])

    def test_svd_copyas_hiew_record_matches_generated_block(self):
        oracle = json.loads((replay.ROOT / "docs/evidence/hem/svd-copyas-hiew-863.json").read_text())
        scenario = oracle["scenario"]
        source = bytes(range(256))
        expected = ", ".join(f"0x{byte:02x}" for byte in source[0x10:0x20])
        traces = json.loads(replay.RECORD.read_text())["profiles"]
        self.assertEqual(scenario["input_size"], len(source))
        self.assertEqual(scenario["input_sha256"], replay.sha256(source))
        self.assertEqual(scenario["input_after_sha256"], replay.sha256(source))
        self.assertEqual(scenario["changed_bytes"], [])
        self.assertEqual(scenario["clipboard_text"], expected)
        self.assertEqual(scenario["selected_row"], 4)
        self.assertEqual(traces[scenario["name"]]["artifacts"][0]["sha256"],
                         oracle["artifact"]["sha256"])

    def test_both_keyhelp_variants_match_their_hiew_record(self):
        traces = json.loads(replay.RECORD.read_text())["profiles"]
        for variant in ("svd-keyhelp", "taviso-hiewkey"):
            oracle = json.loads((replay.ROOT / "docs/evidence/hem" /
                                 f"{variant}-hiew-863.json").read_text())
            scenario = oracle["scenario"]
            with self.subTest(variant=variant):
                self.assertEqual(scenario["input_sha256"], replay.sha256(bytes(range(256))))
                self.assertEqual(scenario["input_after_sha256"], scenario["input_sha256"])
                self.assertEqual(scenario["visible_effect"],
                                 "file history opened after the module returned")
                self.assertEqual(traces[scenario["name"]]["artifacts"][0]["sha256"],
                                 oracle["artifact"]["sha256"])

    def test_kbd_cyr_replay_checks_hook_and_key_transformation(self):
        oracle = json.loads((replay.ROOT / "docs/evidence/hem/console-hooks.json").read_text())
        native = next(item for item in oracle["run_hem"] if item["module"] == "KBD_CYR.HEM")
        source = bytes(range(256))
        with tempfile.TemporaryDirectory() as temporary:
            work = Path(temporary)
            profile = next(profile for profile in replay.profiles(work)
                           if profile.name == "dosprog-kbd-cyr-switch")
            (work / profile.input_name).write_bytes(source)
            report = {
                "result": 0,
                "exchanges": [{"service": "Menu", "title": " Use CYR <-> LAT switch ",
                               "text": ["    Ctrl + Shift ", "     Alt + Shift ",
                                        "     Disable all "], "answer": "1", "result": 1}],
                "hooks": native["hooks"],
                "key_changes": native["key_changes"],
                "module": {"sha256": oracle["modules"]["KBD_CYR.HEM"]["sha256"],
                           "portable_status": {"status": "Qualified"}},
                "portable_resources": replay.RESOURCE_PROFILES[profile.resource_profile],
            }
            replay.validate(profile, report, work)
            with self.assertRaisesRegex(ValueError, "differs from HIEW and helper"):
                replay.validate(profile, {**report, "hooks": []}, work)
            with self.assertRaisesRegex(ValueError, "differs from HIEW and helper"):
                replay.validate(profile, {**report, "key_changes": []}, work)
            with self.assertRaisesRegex(ValueError, "differs from HIEW and helper"):
                replay.validate(profile, {**report, "module": {"sha256": "0" * 64,
                                                   "portable_status": {"status": "Qualified"}}}, work)

    def test_cursor_replay_checks_exact_screen_transformation(self):
        oracle = json.loads((replay.ROOT / "docs/evidence/hem/console-hooks.json").read_text())
        native = next(item for item in oracle["run_hem"] if item["module"] == "cursor.HEM")
        with tempfile.TemporaryDirectory() as temporary:
            work = Path(temporary)
            profile = next(profile for profile in replay.profiles(work)
                           if profile.name == "dosprog-cursor-enable")
            (work / profile.input_name).write_bytes(bytes(range(256)))
            report = {
                "result": 0,
                "exchanges": [{"service": "Menu", "title": " CURSOR ",
                               "text": [" Enable ", " Disable", " Mask"],
                               "answer": "1", "result": 1}],
                "hooks": native["hooks"],
                "screen_changes": native["screen_changes"],
                "module": {"sha256": oracle["modules"]["cursor.HEM"]["sha256"],
                           "portable_status": {"status": "Qualified"}},
                "portable_resources": replay.RESOURCE_PROFILES[profile.resource_profile],
            }
            replay.validate(profile, report, work)
            for change in ({"screen_changes": []}, {"hooks": []},
                           {"module": {"sha256": "0" * 64,
                                       "portable_status": {"status": "Qualified"}}}):
                with self.subTest(change=change):
                    with self.assertRaisesRegex(ValueError, "differs from HIEW and helper"):
                        replay.validate(profile, {**report, **change}, work)

    def test_mbytes2_requires_the_exact_live_hiew_clipboard_text(self):
        oracle = json.loads((replay.ROOT / "docs/evidence/hem/mbytes2-live-hiew-863.json").read_text())
        scenario = oracle["scenario"]
        text = scenario["clipboard_text"]
        self.assertEqual(len(text), scenario["clipboard_characters"])
        self.assertEqual(replay.sha256(text.encode()), scenario["clipboard_utf8_sha256"])
        self.assertEqual(scenario["input_sha256"], replay.sha256(bytes(range(256))))
        self.assertEqual(scenario["input_after_sha256"], scenario["input_sha256"])
        traces = json.loads(replay.RECORD.read_text())["profiles"]
        self.assertEqual(traces[scenario["name"]]["artifacts"][0]["sha256"],
                         oracle["artifact"]["sha256"])
        with tempfile.TemporaryDirectory() as temporary:
            work = Path(temporary)
            profile = next(profile for profile in replay.profiles(work)
                           if profile.name == scenario["name"])
            (work / profile.input_name).write_bytes(bytes(range(256)))
            report = {
                "result": 0,
                "exchanges": [
                    {"service": "Menu", "text": menu["items"], "answer": str(menu["selected"])}
                    for menu in scenario["menus"]
                ],
                "clipboard": text,
                "module": {"sha256": oracle["artifact"]["sha256"],
                           "portable_status": {"status": "Qualified"}},
                "portable_resources": replay.RESOURCE_PROFILES[profile.resource_profile],
            }
            replay.validate(profile, report, work)
            with self.assertRaisesRegex(ValueError, "differs from HIEW"):
                replay.validate(profile, {**report, "clipboard": text.replace("\r\n", "\n")}, work)
            with self.assertRaisesRegex(ValueError, "differs from HIEW"):
                replay.validate(profile, {**report, "exchanges": report["exchanges"][:1]}, work)

    def test_packed_pe_profiles_require_clean_teardown(self):
        for profile in ("dosprog-pe-rwe", "dosprog-pe-tails", "dosprog-pe-hints",
                        "dosprog-pe-ovl-goto", "dosprog-pe-ovl-save", "dosprog-pe-ovl-strip",
                        "dosprog-pe-aslr"):
            for note in ("unload: the module did not unload in 5 seconds",
                         "portable HEM module stopped during teardown: oob at 004270B4"):
                with self.subTest(profile=profile, note=note):
                    with self.assertRaisesRegex(ValueError, "did not unload cleanly"):
                        replay.require_clean_teardown(profile, {"notes": [note]})
            replay.require_clean_teardown(profile, {"notes": []})

    def test_pe_ovl_strip_requires_exact_reviewed_bytes(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            profile = next(profile for profile in replay.profiles(folder)
                           if profile.name == "dosprog-pe-ovl-strip")
            source = replay.hiew_reference.INPUTS["pe-ovl.exe"]
            (folder / "pe-ovl.exe").write_bytes(source)
            output = folder / "pe-ovl-copy.exe"
            output.write_bytes(replay.reference.pe_input())
            report = {
                "result": 0,
                "notes": [],
                "module": {"portable_status": {"status": "Qualified"}},
                "portable_resources": replay.RESOURCE_PROFILES[profile.resource_profile],
                "exchanges": [{
                    "service": "Menu", "title": "Overlay: 0x40 bytes",
                    "text": ["Strip", "Add", "Save", "Goto"],
                    "answer": "1", "result": 1,
                }],
                "proposed_edit": {
                    "summary": "-64 +0 bytes in 1 range, 00000E00-00000E3F",
                    "ranges": 1, "changed_bytes": "64", "copied": True,
                },
            }
            replay.validate(profile, report, folder)
            output.write_bytes(replay.reference.pe_input()[:-1] + b"\x01")
            with self.assertRaisesRegex(ValueError, "reviewed strip"):
                replay.validate(profile, report, folder)

    def test_pe_time_requires_the_paired_dialog_and_file_time(self):
        native = json.loads(replay.HELPER_RECORD.read_text())
        source = next(item for item in native["scenarios"] if item["name"] == "pe-time")
        oracle = json.loads((replay.ROOT / "docs/evidence/hem/pe-time-mtime-hiew-863.json")
                            .read_text())
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            profile = next(profile for profile in replay.profiles(folder)
                           if profile.name == "dosprog-pe-time")
            target = folder / "pe.exe"
            target.write_bytes(replay.reference.pe_input())
            expected_time = oracle["scenario"]["after_last_write_time_unix_ns"]
            self.assertEqual(expected_time, replay.reference.PE_TIME * 1_000_000_000)
            os.utime(target, ns=(expected_time, expected_time))
            report = dict(source["report"])
            report["portable_resources"] = replay.RESOURCE_PROFILES[profile.resource_profile]
            report["module"] = {**source["report"]["module"],
                                "portable_status": {"status": "Qualified"}}
            replay.validate(profile, report, folder)
            os.utime(target, ns=(expected_time + 1_000_000_000,
                                 expected_time + 1_000_000_000))
            with self.assertRaisesRegex(ValueError, "file time"):
                replay.validate(profile, report, folder)
            os.utime(target, ns=(expected_time, expected_time))
            report["exchanges"] = [dict(exchange) for exchange in report["exchanges"]]
            report["exchanges"][0]["text"] = list(report["exchanges"][0]["text"])
            report["exchanges"][0]["text"][2] = "?" * 20
            with self.assertRaisesRegex(ValueError, "dialog"):
                replay.validate(profile, report, folder)
            report["exchanges"] = source["report"]["exchanges"]
            report["module"]["sha256"] = "0" * 64
            with self.assertRaisesRegex(ValueError, "identity"):
                replay.validate(profile, report, folder)

    def test_pe_rwe_requires_only_the_four_reviewed_section_flag_bytes(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            profile = next(profile for profile in replay.profiles(folder)
                           if profile.name == "dosprog-pe-rwe")
            source = replay.reference.pe_input()
            (folder / "pe.exe").write_bytes(source)
            expected = bytearray(source)
            for section in range(4):
                expected[0x19F + 40 * section] = 0xFF
            output = folder / "pe-rwe-copy.exe"
            output.write_bytes(expected)
            report = {
                "result": 0,
                "module": {"portable_status": {"status": "Qualified"}},
                "portable_resources": replay.RESOURCE_PROFILES[profile.resource_profile],
                "exchanges": [
                    {"title": " PE_RWE.HEM v.1.0 (c).SVD.", "answer": "Enter",
                     "text": ["  <Enter> =  set all PE sections for r/w/e  "]},
                    {"title": " All Ok ", "answer": "Esc",
                     "text": [" All PE sections corrected for r/w/e "]},
                ],
                "proposed_edit": {
                    "summary": "-4 +4 bytes in 4 ranges, 0000019F-00000217",
                    "ranges": 4, "changed_bytes": "4", "copied": True,
                },
            }
            replay.validate(profile, report, folder)
            report["notes"] = ["unload: the module did not unload in 5 seconds"]
            with self.assertRaisesRegex(ValueError, "did not unload cleanly"):
                replay.validate(profile, report, folder)
            report.pop("notes")
            expected[0x1C7] = 0xFE
            output.write_bytes(expected)
            with self.assertRaisesRegex(ValueError, "reviewed flags"):
                replay.validate(profile, report, folder)

    def test_pe_tails_requires_only_the_reviewed_virtual_size_bytes(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            profile = next(profile for profile in replay.profiles(folder)
                           if profile.name == "dosprog-pe-tails")
            source = replay.reference.pe_input()
            (folder / "pe.exe").write_bytes(source)
            expected = bytearray(source)
            for section in range(4):
                at = 0x180 + 40 * section
                expected[at:at + 4] = source[at + 8:at + 12]
            output = folder / "pe-tails-copy.exe"
            output.write_bytes(expected)
            report = {
                "result": 0,
                "module": {"portable_status": {"status": "Qualified"}},
                "portable_resources": replay.RESOURCE_PROFILES[profile.resource_profile],
                "exchanges": [
                    {"title": " PE_TAILS.HEM v.1.0 (c).SVD.", "answer": "Enter",
                     "text": ["  <Enter> =  set all PE sections for no tails  "]},
                    {"title": " All Ok ", "answer": "Esc",
                     "text": [" All PE sections corrected for no tails "]},
                ],
                "proposed_edit": {
                    "summary": "-7 +7 bytes in 4 ranges, 00000181-000001F9",
                    "ranges": 4, "changed_bytes": "7", "copied": True,
                },
            }
            replay.validate(profile, report, folder)
            expected[0x1D0] = 0x01
            output.write_bytes(expected)
            with self.assertRaisesRegex(ValueError, "reviewed sizes"):
                replay.validate(profile, report, folder)

    def test_pe_hints_requires_the_emulated_exports_and_paired_dialog(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            profile = next(profile for profile in replay.profiles(folder)
                           if profile.name == "dosprog-pe-hints")
            source = replay.reference.pe_input()
            (folder / "pe.exe").write_bytes(source)
            expected = bytearray(source)
            expected[0x860:0x862] = (28).to_bytes(2, "little")
            expected[0x86E:0x870] = (87).to_bytes(2, "little")
            output = folder / "pe-hints-copy.exe"
            output.write_bytes(expected)
            report = {
                "result": 0,
                "module": {"portable_status": {"status": "Qualified"}},
                "portable_resources": replay.RESOURCE_PROFILES[profile.resource_profile],
                "exchanges": [
                    {"title": " PE_HINTS.HEM v.1.0 (c).SVD.", "answer": "Enter",
                     "text": ["  <Enter> = Correct all import hints "]},
                    {"title": " All Ok ", "answer": "Esc",
                     "text": [" Import hints corrected "]},
                ],
            }
            replay.validate(profile, report, folder)
            report["notes"] = ["unload: the module did not unload in 5 seconds"]
            with self.assertRaisesRegex(ValueError, "did not unload cleanly"):
                replay.validate(profile, report, folder)
            report.pop("notes")
            expected[0x86E] = 88
            output.write_bytes(expected)
            with self.assertRaisesRegex(ValueError, "export indices"):
                replay.validate(profile, report, folder)

    def test_pe_aslr_requires_the_reviewed_flag_and_paired_dialog(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            profile = next(profile for profile in replay.profiles(folder)
                           if profile.name == "dosprog-pe-aslr")
            source = replay.reference.pe_input()
            (folder / "pe.exe").write_bytes(source)
            expected = bytearray(source)
            expected[0x96] = 0x03
            output = folder / "pe-aslr-copy.exe"
            output.write_bytes(expected)
            report = {
                "result": 0,
                "notes": [],
                "module": {"portable_status": {"status": "Qualified"}},
                "portable_resources": replay.RESOURCE_PROFILES[profile.resource_profile],
                "exchanges": [
                    {"title": " PE_ASLR.HEM v.1.0 (c).SVD.", "answer": "Enter",
                     "text": [' <Enter> = set "Relocations Stripped" flag (no ASLR) ']},
                    {"title": " All Ok ", "answer": "Esc",
                     "text": [' PE-file "Relocations Stripped" flag is set.']},
                ],
                "proposed_edit": {
                    "summary": "-1 +1 bytes in 1 range, 00000096-00000096",
                    "ranges": 1, "changed_bytes": "1", "copied": True,
                },
            }
            replay.validate(profile, report, folder)
            output.write_bytes(source)
            with self.assertRaisesRegex(ValueError, "reviewed flag"):
                replay.validate(profile, report, folder)

    def test_bl_file_requires_the_exact_hiew_output(self):
        native = json.loads(replay.HELPER_RECORD.read_text())
        source = next(item for item in native["scenarios"] if item["name"] == "bl-file")
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            profile = next(profile for profile in replay.profiles(folder)
                           if profile.name == "dosprog-bl-file")
            (folder / "data.bin").write_bytes(bytes(range(256)))
            output = folder / "00000000"
            output.write_bytes(bytes(range(64)))
            report = dict(source["report"])
            report["portable_resources"] = replay.RESOURCE_PROFILES[profile.resource_profile]
            report["module"] = {"portable_status": {"status": "Qualified"}}
            replay.validate(profile, report, folder)
            output.write_bytes(bytes([0xFF]) + bytes(range(1, 64)))
            with self.assertRaisesRegex(ValueError, "output bytes"):
                replay.validate(profile, report, folder)

    def test_locate_requires_the_exact_hiew_offset_and_comment(self):
        native = json.loads(replay.HELPER_RECORD.read_text())
        source = next(item for item in native["scenarios"] if item["name"] == "locate")
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            profile = next(profile for profile in replay.profiles(folder)
                           if profile.name == "dosprog-locate")
            (folder / "data.bin").write_bytes(bytes(range(256)))
            output = folder / "Locate.txt"
            output.write_bytes(b'\r\n\r\n;File: "C:\\work\\data.bin"\r\n\r\n20 ;;hiewbie probe')
            report = dict(source["report"])
            report["portable_resources"] = replay.RESOURCE_PROFILES[profile.resource_profile]
            report["module"] = {"portable_status": {"status": "Qualified"}}
            replay.validate(profile, report, folder)
            output.write_bytes(b'\r\n\r\n;File: "C:\\work\\data.bin"\r\n\r\n21 ;;hiewbie probe')
            with self.assertRaisesRegex(ValueError, "saved offset"):
                replay.validate(profile, report, folder)

    def test_copyas_requires_the_paired_menu_and_expected_clipboard(self):
        clipboard_oracle = json.loads(
            (replay.ROOT / "docs/evidence/hem/copyas-clipboard-oracle.json").read_text()
        )
        expected = " ".join(f"{byte:02x}" for byte in range(0x10, 0x20))
        self.assertEqual(clipboard_oracle["clipboard_text"], expected)
        native = json.loads(replay.HELPER_RECORD.read_text())
        source = next(item for item in native["scenarios"] if item["name"] == "copyas")
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            profile = next(profile for profile in replay.profiles(folder)
                           if profile.name == "merces-copyas-block")
            (folder / "data.bin").write_bytes(bytes(range(256)))
            report = {
                "result": 0,
                "module": {"portable_status": {"status": "Qualified"}},
                "portable_resources": replay.RESOURCE_PROFILES[profile.resource_profile],
                "exchanges": [source["report"]["exchanges"][0]],
                "clipboard": expected,
            }
            replay.validate(profile, report, folder)
            report["clipboard"] = "wrong"
            with self.assertRaisesRegex(ValueError, "clipboard"):
                replay.validate(profile, report, folder)

    def test_pe_tail_requires_the_exact_section_report(self):
        native = json.loads(replay.HELPER_RECORD.read_text())
        source = next(item for item in native["scenarios"] if item["name"] == "pe-tail")
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            profile = next(profile for profile in replay.profiles(folder)
                           if profile.name == "dosprog-pe-tail")
            (folder / "pe.exe").write_bytes(replay.reference.pe_input())
            report = dict(source["report"])
            report["portable_resources"] = replay.RESOURCE_PROFILES[profile.resource_profile]
            report["module"] = {"portable_status": {"status": "Qualified"}}
            replay.validate(profile, report, folder)
            report["exchanges"] = [{**report["exchanges"][0], "text": ["not a section tail"]}]
            with self.assertRaisesRegex(ValueError, "section-tail report"):
                replay.validate(profile, report, folder)

    def test_kiewtai_input_is_the_expected_two_section_pe32(self):
        image = replay.kiewtai_pe()
        self.assertEqual(len(image), 0xA00)
        self.assertEqual(image[:2], b"MZ")
        pe = struct.unpack_from("<I", image, 0x3C)[0]
        self.assertEqual(image[pe:pe + 4], b"PE\0\0")
        self.assertEqual(struct.unpack_from("<H", image, pe + 4)[0], 0x014C)
        self.assertEqual(struct.unpack_from("<H", image, pe + 6)[0], 2)
        self.assertEqual(struct.unpack_from("<H", image, pe + 24)[0], 0x010B)

    def test_pe_win9x_requires_the_full_expected_copy(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            profile = next(profile for profile in replay.profiles(folder) if profile.name == "dosprog-pe-win9x")
            expected = bytearray(replay.reference.pe_input())
            expected[0xC0] = 1
            expected[0xC8] = 4
            output = folder / "pe-win9x-copy.exe"
            output.write_bytes(expected)
            report = {"result": 0, "module": {"portable_status": {"status": "Qualified"}}}
            replay.validate(profile, report, folder)
            expected[0xC8] = 5
            output.write_bytes(expected)
            with self.assertRaisesRegex(ValueError, "differs from the HIEW byte oracle"):
                replay.validate(profile, report, folder)


if __name__ == "__main__":
    unittest.main()
