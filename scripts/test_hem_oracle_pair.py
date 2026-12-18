#!/usr/bin/env python3
"""Offline regressions for the paired licensed-HIEW oracle reducer."""

from __future__ import annotations

import argparse
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import hem_oracle_pair as pair


def frames(screen: str, action: str = "Enter") -> dict:
    return {
        "frames": [
            {
                "action": action,
                "columns": 80,
                "rows": 25,
                "cursor": [4, 8],
                "screen": screen,
                "attributes_base64": "AA==",
            }
        ]
    }


def side(after: str, screen: str) -> dict:
    return {
        "status": "ok",
        "input_before": "0" * 64,
        "input_after": after,
        "size_after": 4,
        "changed": [{"offset": "1", "before": "11", "after": "22"}],
        "recovery_artifacts": [],
        "exit_code": 0,
        "forced_termination": False,
        "frames": frames(screen),
    }


class PairedOracleTests(unittest.TestCase):
    def test_editor_identity_is_a_common_semantic_state(self) -> None:
        self.assertEqual(pair.semantic_tokens("Hiew 8.63"), ["editor-view"])
        self.assertEqual(pair.semantic_tokens("hiewbie 0.1.0"), ["editor-view"])

    def test_private_scratch_retries_transient_windows_delete_denial(self) -> None:
        original = pair.shutil.rmtree
        calls = 0

        def remove(path: Path) -> None:
            nonlocal calls
            calls += 1
            if calls == 1:
                raise PermissionError("executable is still closing")
            original(path)

        with mock.patch.object(pair.shutil, "rmtree", side_effect=remove), mock.patch.object(pair.time, "sleep"):
            with pair.private_scratch() as path:
                self.assertTrue(path.is_dir())
        self.assertEqual(calls, 2)
        self.assertFalse(path.exists())

    def test_equal_bytes_keep_a_semantic_ui_difference_without_raw_screen_text(self) -> None:
        plan = {
            "name": "pe-entry",
            "module": "PeEntryPointHere.hem",
            "input": "pe.exe",
            "registered_module": {
                "name": "PE Entrypoint Here",
                "short_name": "PE EP Here",
                "version": "1.05",
                "description": ["Public test module"],
            },
        }
        result = pair.compare_pair(
            plan,
            {
                "hiew": side("a" * 64, "Hiew 8.63\nDo set entrypoint here ? [y/n]"),
                "hiewbie": side("a" * 64, "hiewbie 0.1.0\nDo set entrypoint here ? Enter | Esc"),
            },
        )
        self.assertTrue(result["byte_oracle"]["equal"])
        self.assertTrue(result["execution_oracle"]["equal"])
        self.assertEqual(result["semantic_summary"]["semantic_difference_frames"], 1)
        encoded = json.dumps(result)
        self.assertNotIn("Do set entrypoint", encoded)
        self.assertNotIn("screen", encoded)
        self.assertIn("legacy-yes-no-controls", encoded)
        self.assertIn("hiewbie-enter-escape-controls", encoded)
        self.assertEqual(result["registered_module"]["version"], "1.05")

    def test_any_final_byte_difference_fails_the_mandatory_oracle(self) -> None:
        plan = {"name": "xor", "module": "XorBlock.hem", "input": "data.bin"}
        result = pair.compare_pair(
            plan,
            {
                "hiew": side("a" * 64, "Hiew 8.63"),
                "hiewbie": side("b" * 64, "hiewbie 0.1.0"),
            },
        )
        self.assertFalse(result["byte_oracle"]["equal"])
        self.assertTrue(result["byte_oracle"]["mandatory"])

    def test_equal_bytes_do_not_hide_a_failed_candidate_process(self) -> None:
        plan = {
            "name": "hashes",
            "module": "Hashes.hem",
            "input": "data.bin",
            "public_exchange_reference": [{
                "title": "Hashes 2.00",
                "text": ["AAAA0000", "BBBB0000", "CCCC0000", "DDDD0000"],
            }],
        }
        hiew = side("a" * 64, "Hiew 8.63 Hashes 2.00 AAAA0000 BBBB0000 CCCC0000 DDDD0000")
        candidate = side("a" * 64, "hiewbie 0.1.0")
        candidate["exit_code"] = 1
        result = pair.compare_pair(plan, {"hiew": hiew, "hiewbie": candidate})
        self.assertTrue(result["byte_oracle"]["equal"])
        self.assertFalse(result["execution_oracle"]["equal"])
        self.assertEqual(
            result["execution_oracle"]["sides"],
            {"hiew": True, "hiewbie": False},
        )

    def test_clean_editor_exit_cannot_hide_a_module_that_stayed_in_the_catalog(self) -> None:
        plan = {
            "name": "hashes",
            "module": "Hashes.hem",
            "input": "data.bin",
            "public_exchange_reference": [{
                "title": "Hashes 2.00",
                "text": ["AAAA0000", "BBBB0000", "CCCC0000", "DDDD0000"],
            }],
        }
        result = pair.compare_pair(plan, {
            "hiew": side("a" * 64, "Hiew 8.63 Hashes 2.00 AAAA0000 BBBB0000 CCCC0000 DDDD0000"),
            "hiewbie": side("a" * 64, "hiewbie 0.1.0 Extensions Hashes 2.00"),
        })
        self.assertTrue(result["byte_oracle"]["equal"])
        self.assertFalse(result["execution_oracle"]["equal"])
        self.assertEqual(result["execution_oracle"]["process_succeeded"], {"hiew": True, "hiewbie": True})
        self.assertEqual(result["execution_oracle"]["reached_requested_state"], {"hiew": True, "hiewbie": False})

    def test_unchanged_edit_without_a_visible_mode_marker_is_unverified(self) -> None:
        plan = {"name": "share-released-edit", "input": "pe.exe"}
        hiew = side("a" * 64, "Hiew 8.63")
        candidate = side("a" * 64, "hiewbie 0.1.0")
        hiew["changed"] = []
        candidate["changed"] = []
        result = pair.compare_pair(plan, {"hiew": hiew, "hiewbie": candidate})
        self.assertFalse(result["execution_oracle"]["equal"])
        self.assertEqual(result["execution_oracle"]["reached_requested_state"], {"hiew": None, "hiewbie": None})

    def test_fake_command_exercises_the_reducer_without_private_hiew(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "fake.json"
            pair.fake(argparse.Namespace(output=output))
            report = json.loads(output.read_text(encoding="utf-8"))
        scenario = report["scenarios"][0]
        self.assertTrue(scenario["execution_oracle"]["equal"])
        self.assertTrue(scenario["byte_oracle"]["equal"])
        self.assertEqual(scenario["semantic_summary"]["semantic_difference_frames"], 1)

    def test_editor_share_scenarios_need_no_private_module(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            plan = pair.prepare(root, root / "unused-modules", ["share-locked-edit", "share-released-edit"])
            scenarios = json.loads(plan.read_text(encoding="utf-8"))["scenarios"]
        self.assertEqual([scenario["module"] for scenario in scenarios], [None, None])
        self.assertEqual([scenario["input_lock"] for scenario in scenarios], [True, False])
        self.assertEqual(scenarios[0]["actions"], ["F3"])
        self.assertEqual(scenarios[0]["hiew_tail"], ["A"])
        self.assertEqual(scenarios[1]["actions"], ["F3", "Escape"])

    def test_hiew_dialog_completion_is_retained_and_excluded_from_alignment(self) -> None:
        plan = {"name": "share-locked-edit", "input": "pe.exe", "hiew_tail": ["A"]}
        hiew = side("a" * 64, "Hiew 8.63")
        candidate = side("a" * 64, "hiewbie 0.1.0")
        hiew["frames"]["frames"] = [frames("Hiew 8.63", action)["frames"][0] for action in ("F3", "A")]
        candidate["frames"]["frames"] = [frames("hiewbie 0.1.0", "F3")["frames"][0]]
        result = pair.compare_pair(plan, {"hiew": hiew, "hiewbie": candidate})
        self.assertEqual(len(result["frame_diffs"]), 1)
        self.assertEqual(len(result["sides"]["hiew"]["frames"]), 2)

    def test_candidate_catalog_navigation_keeps_frames_but_aligns_comparison(self) -> None:
        plan = {"name": "pe-entry", "input": "pe.exe", "module": "PeEntryPointHere.hem", "candidate_navigation": ["Down", "Down"]}
        hiew = side("a" * 64, "Hiew 8.63")
        candidate = side("a" * 64, "hiewbie 0.1.0")
        hiew["frames"]["frames"] = [frames("Hiew 8.63", action)["frames"][0] for action in ("F11", "Enter")]
        candidate["frames"]["frames"] = [
            frames("hiewbie 0.1.0", action)["frames"][0]
            for action in ("F11", "Down", "Down", "Enter")
        ]
        result = pair.compare_pair(plan, {"hiew": hiew, "hiewbie": candidate})
        self.assertEqual(len(result["frame_diffs"]), 2)
        self.assertEqual(len(result["sides"]["hiewbie"]["frames"]), 4)

    def test_public_registration_metadata_becomes_semantic_tokens(self) -> None:
        metadata = {
            "name": "PE Entrypoint Here",
            "short_name": "PE EP Here",
            "version": "1.05",
            "description": ["Public test module"],
        }
        tokens = pair.semantic_tokens(
            "PE Entrypoint Here 1.05 Public test module", metadata
        )
        self.assertIn("registered-module-title-visible", tokens)
        self.assertIn("registered-module-version-visible", tokens)
        self.assertIn("registered-module-description-visible", tokens)

    def test_catalog_controls_are_classified_without_retaining_screen_text(self) -> None:
        legacy = pair.semantic_tokens(
            "Hiew external modules 6Info 9Unload 10Load"
        )
        earlier = pair.semantic_tokens(
            "Extensions F2 Load F5 rescan F8 unload"
        )
        candidate = pair.semantic_tokens(
            "Extensions 2Path 4Rescan 5Hidden 6Info 9Unload10Load"
        )
        self.assertIn("legacy-hem-info-control", legacy)
        self.assertIn("legacy-hem-unload-control", legacy)
        self.assertIn("legacy-hem-load-control", legacy)
        for tokens in (earlier, candidate):
            self.assertIn("hiewbie-hem-load-control", tokens)
            self.assertIn("hiewbie-hem-rescan-control", tokens)
            self.assertIn("hiewbie-hem-unload-control", tokens)
        self.assertIn("hiewbie-hem-info-control", candidate)
        self.assertNotIn("hiewbie-hem-info-control", earlier)

    def test_public_result_lines_are_matched_after_path_normalization(self) -> None:
        exchanges = [
            {
                "service": "Window",
                "title": "Result",
                "text": ["Filename: <PATH>", "Digest: F4A7FD67"],
                "answer": "Enter",
            }
        ]
        tokens = pair.semantic_tokens(
            r"Result Filename: C:\work\data.bin Digest: F4A7FD67",
            public_exchanges=exchanges,
        )
        self.assertIn("exchange-0-title-visible", tokens)
        self.assertIn("exchange-0-line-0-visible", tokens)
        self.assertIn("exchange-0-line-1-visible", tokens)

    def test_failed_driver_keeps_only_sanitized_partial_evidence(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            raw = root / "raw"
            raw.mkdir()
            plan = root / "plan.json"
            plan.write_text(
                json.dumps(
                    {
                        "scenarios": [
                            {"name": "share-locked-edit", "module": None, "input": "pe.exe"}
                        ]
                    }
                ),
                encoding="utf-8",
            )
            (raw / "share-locked-edit.hiew.json").write_text(
                json.dumps(
                    {
                        "status": r"failed under C:\private\hiew",
                        "input_before": "0" * 64,
                        "input_after": "0" * 64,
                        "size_after": 4,
                        "changed": [],
                    }
                ),
                encoding="utf-8",
            )
            (raw / "share-locked-edit.hiew.frames.json").write_text(
                json.dumps(frames("Sharing violation (R)etry or (A)bort?", "F3")),
                encoding="utf-8",
            )
            output = root / "retained.json"
            pair.retain_failure(
                plan,
                raw,
                output,
                r"driver failed under C:\private\hiew",
                [r"C:\private\hiew"],
            )
            encoded = output.read_text(encoding="utf-8")
        self.assertNotIn("Sharing violation", encoded)
        self.assertNotIn(r"C:\private\hiew", encoded)
        self.assertIn("sharing-violation-modal", encoded)
        self.assertIn('"incomplete": true', encoded)

    def test_diagnostics_replace_private_roots_and_generic_paths(self) -> None:
        line = pair.sanitize_line(
            r"failed under C:\Users\owner\licensed\hiew32.exe and /private/operator/config.ini",
            [r"C:\Users\owner\licensed"],
        )
        self.assertNotIn("owner", line)
        self.assertNotIn("operator", line)
        self.assertIn("<PRIVATE>", line)
        self.assertIn("<PATH>", line)


if __name__ == "__main__":
    unittest.main()
