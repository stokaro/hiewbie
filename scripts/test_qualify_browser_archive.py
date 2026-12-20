#!/usr/bin/env python3
"""Regression checks for exact browser-candidate qualification records."""

import argparse
import contextlib
import io
import json
import pathlib
import tempfile
import unittest
import zipfile
from unittest import mock

import build_online
import qualify_browser_archive as qualifier


class BrowserCandidateTests(unittest.TestCase):
    def test_release_verifier_requires_the_full_packaged_replay(self):
        contract = qualifier.ROOT / "build/browser-replay.json"
        self.assertEqual(json.loads(contract.read_text(encoding="utf-8")), {
            "editor_assets": sorted(build_online.REQUIRED),
            "hem_assets": sorted(build_online.LEGACY_HEM_REQUIRED),
            "fixed_notices": sorted(qualifier.FIXED_NOTICES),
            "editor_checks": sorted(qualifier.REPLAY_MARKERS),
            "hem_checks": sorted(qualifier.HEM_REPLAY_MARKERS),
        })

    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = pathlib.Path(self.temporary.name)
        self.archive = self.root / "candidate.zip"

    def package(self, *, channel="release-candidate", commit="a" * 40, omit=None, extra=None, record=None,
                legacy_hem=False):
        assets = {name: b"fixture" for name in build_online.REQUIRED}
        assets.update({name: b"notice" for name in qualifier.FIXED_NOTICES})
        assets["hiewbie_web.wasm"] = b"\x00asm\x01\x00\x00\x00"
        assets["notices/example-1.0.0/LICENSE"] = b"notice"
        assets["notices/inventory.json"] = json.dumps({
            "application": "hiewbie-web", "target": "wasm32-unknown-unknown",
            "registry_packages": [record or {
                "package": "example", "version": "1.0.0", "license": "MIT",
                "locked_source": "registry+https://github.com/rust-lang/crates.io-index",
                "source_revision": None, "notices": ["notices/example-1.0.0/LICENSE"],
            }],
        }).encode()
        assets.update(extra or {})
        identity = {"channel": channel, "commit": commit, "branch": "fixture"}
        if legacy_hem:
            identity["legacy_hem"] = True
            assets.update({name: b"fixture" for name in build_online.LEGACY_HEM_REQUIRED})
            assets["hiewbie_hem_browser.wasm"] = b"\x00asm\x01\x00\x00\x00"
        assets["build-info.json"] = json.dumps(identity).encode()
        if omit:
            assets.pop(omit)
        with zipfile.ZipFile(self.archive, "w") as package:
            for name, data in assets.items():
                package.writestr(name, data)

    def test_candidate_archive_records_identity_and_notices(self):
        self.package()
        record = qualifier.inspect_archive(self.archive, "release-candidate")
        self.assertEqual(record["build"]["commit"], "a" * 40)
        self.assertEqual(record["notice_count"], len(qualifier.FIXED_NOTICES) + 1)
        self.assertEqual(record["notice_packages"], 1)
        self.assertEqual(len(record["sha256"]), 64)

    def test_candidate_rejects_wrong_channel_commit_or_assets(self):
        for options, message in [
            ({"channel": "development"}, "channel"),
            ({"commit": "short"}, "exact source commit"),
            ({"omit": "LICENSE"}, "incomplete"),
            ({"extra": {"hem-worker.mjs": b"worker"}}, "legacy_hem"),
            ({"extra": {"hiewbie_hem_browser.wasm": b"runtime"}}, "legacy_hem"),
            ({"legacy_hem": True, "omit": "hem-worker.mjs"}, "hem-worker.mjs"),
        ]:
            with self.subTest(options=options):
                self.package(**options)
                with self.assertRaisesRegex(ValueError, message):
                    qualifier.inspect_archive(self.archive, "release-candidate")

    def test_notice_files_must_match_the_inventory(self):
        vendored = {
            "package": "vendored", "version": "1.0.0", "license": "MIT", "locked_source": "path+vendor/x",
            "source_revision": None, "notices": ["notices/example-1.0.0/LICENSE"],
        }
        for options, message in [
            ({"omit": "notices/example-1.0.0/LICENSE"}, "missing"),
            ({"omit": "notices/rust/COPYRIGHT-library.html"}, "required notice"),
            ({"extra": {"notices/other/LICENSE": b"x"}}, "outside the inventory"),
            ({"record": vendored}, "upstream revision"),
        ]:
            with self.subTest(options=options):
                self.package(**options)
                with self.assertRaisesRegex(ValueError, message):
                    qualifier.inspect_archive(self.archive, "release-candidate")

    def test_browser_family_and_numeric_versions_are_strict(self):
        self.assertEqual(
            qualifier.parse_browser_version(
                "Google Chrome for Testing 120.0.6099.109"
            ),
            ("Google Chrome", "120.0.6099.109"),
        )
        self.assertEqual(
            qualifier.parse_browser_version("Chromium 159.0.8200.0"),
            ("Chromium", "159.0.8200.0"),
        )
        self.assertLess(
            qualifier.version_numbers("120.0.6099.109"),
            qualifier.version_numbers("159.0.1.1"),
        )
        with self.assertRaises(ValueError):
            qualifier.parse_browser_version("Safari 26.1")
        with self.assertRaises(ValueError):
            qualifier.version_numbers("latest")

    def options(self, browser, node=pathlib.Path("node")):
        return argparse.Namespace(
            archive=self.archive,
            browser=browser,
            output=self.root / "result.json",
            screenshot=self.root / "shot.png",
            log=None,
            node=node,
            expected_family="Google Chrome",
            expected_version="120.0.6099.109",
            minimum_version="120.0.6099.109",
            disable_browser_sandbox=False,
            require_channel="release-candidate",
            timeout=30,
            hem_pe_entry=None,
            hem_pe_input=None,
            hem_xor_block=None,
            hem_xor_input=None,
        )

    def executable(self, name, script):
        path = self.root / name
        path.write_text("#!/bin/sh\n" + script)
        path.chmod(0o755)
        return path

    def test_failed_replay_prints_the_end_of_its_log(self):
        self.package()
        browser = self.executable("chrome", "echo 'Google Chrome for Testing 120.0.6099.109'\n")
        node = self.executable("node", (
            'if [ "$1" = --version ]; then echo v24.0.0; exit 0; fi\n'
            'i=0; while [ $i -lt 200 ]; do echo "replay line $i"; i=$((i+1)); done\n'
            'echo "Error: Timed out waiting for the ready fixture.bin editor session"\n'
            "exit 1\n"
        ))
        options = self.options(browser, node)
        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr), self.assertRaisesRegex(RuntimeError, "exited 1"):
            qualifier.qualify(options)
        shown = stderr.getvalue()
        self.assertIn("Last 80 lines of result.log:", shown)
        self.assertIn("  Error: Timed out waiting for the ready fixture.bin editor session", shown)
        self.assertIn("replay line 199", shown)
        self.assertNotIn("replay line 120\n", shown)
        report = json.loads(options.output.read_text())
        self.assertEqual(report["result"]["status"], "failed")
        self.assertEqual(report["result"]["log"], "result.log")

    def test_failed_result_is_written_before_exit(self):
        self.package()
        options = self.options(self.root / "missing-browser")
        with self.assertRaises(FileNotFoundError):
            qualifier.qualify(options)
        report = json.loads(options.output.read_text())
        self.assertEqual(report["result"]["status"], "failed")
        self.assertIn("missing-browser", report["result"]["error"])

    def test_legacy_candidate_requires_exact_original_module_replays(self):
        self.package(legacy_hem=True)
        options = self.options(self.root / "missing-browser")
        with self.assertRaisesRegex(ValueError, "both qualified modules"):
            qualifier.qualify(options)

    def test_legacy_replay_uses_a_separate_bounded_harness(self):
        self.package(legacy_hem=True)
        browser = self.root / "chrome"
        options = self.options(browser)
        options.screenshot.write_bytes(b"png")
        inputs = {}
        qualified = {}
        for variable, name in [
            ("HIEWBIE_HEM_PE_ENTRY", "pe.hem"),
            ("HIEWBIE_HEM_PE_INPUT", "pe.exe"),
            ("HIEWBIE_HEM_XOR_BLOCK", "xor.hem"),
            ("HIEWBIE_HEM_XOR_INPUT", "xor.bin"),
        ]:
            path = self.root / name
            path.write_bytes(variable.encode())
            inputs[variable] = path
            if variable in qualifier.HEM_INPUTS:
                qualified[variable] = (name, qualifier.digest(path))
        options.hem_pe_entry = inputs["HIEWBIE_HEM_PE_ENTRY"]
        options.hem_pe_input = inputs["HIEWBIE_HEM_PE_INPUT"]
        options.hem_xor_block = inputs["HIEWBIE_HEM_XOR_BLOCK"]
        options.hem_xor_input = inputs["HIEWBIE_HEM_XOR_INPUT"]
        ordinary = "\n".join(qualifier.REPLAY_MARKERS.values())
        legacy = "\n".join(qualifier.HEM_REPLAY_MARKERS.values())
        runs = [
            mock.Mock(returncode=0, stdout=ordinary),
            mock.Mock(returncode=0, stdout=legacy),
        ]
        with (
            mock.patch.dict(qualifier.HEM_INPUTS, qualified, clear=True),
            mock.patch.object(qualifier.subprocess, "check_output", side_effect=[
                "Google Chrome for Testing 120.0.6099.109\n", "v24.0.0\n",
            ]),
            mock.patch.object(qualifier.subprocess, "run", side_effect=runs) as replay,
        ):
            report = qualifier.qualify(options)
        self.assertEqual(replay.call_count, 2)
        editor_command = replay.call_args_list[0].args[0]
        hem_command = replay.call_args_list[1].args[0]
        self.assertTrue(editor_command[1].endswith("scripts/web_smoke.mjs"))
        self.assertTrue(hem_command[1].endswith("scripts/hem_browser_smoke.mjs"))
        self.assertEqual(hem_command[2:4], [str(self.archive), str(browser)])
        self.assertEqual(hem_command[4:], [str(path) for path in inputs.values()])
        self.assertEqual(report["result"]["status"], "passed")
        self.assertEqual(set(report["result"]["replays"]), {"editor", "legacy_hem"})
        self.assertEqual(report["hem_fixture"]["required_checks"], ["hem_plugin_recovery", "legacy_hem"])
        self.assertTrue(report["result"]["checks"]["portable_plugin"])
        self.assertTrue(report["result"]["checks"]["hem_plugin_recovery"])


if __name__ == "__main__":
    unittest.main()
