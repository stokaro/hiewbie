#!/usr/bin/env python3
"""Regression checks for exact browser-candidate qualification records."""

import argparse
import json
import pathlib
import tempfile
import unittest
import zipfile

import build_online
import qualify_browser_archive as qualifier


class BrowserCandidateTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = pathlib.Path(self.temporary.name)
        self.archive = self.root / "candidate.zip"

    def package(self, *, channel="release-candidate", commit="a" * 40, omit=None, extra=None, record=None):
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
        assets["build-info.json"] = json.dumps(
            {"channel": channel, "commit": commit, "branch": "fixture"}
        ).encode()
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

    def test_failed_result_is_written_before_exit(self):
        self.package()
        output = self.root / "result.json"
        options = argparse.Namespace(
            archive=self.archive,
            browser=self.root / "missing-browser",
            output=output,
            screenshot=self.root / "shot.png",
            log=None,
            node=pathlib.Path("node"),
            expected_family="Google Chrome",
            expected_version="120.0.6099.109",
            minimum_version="120.0.6099.109",
            disable_browser_sandbox=False,
            require_channel="release-candidate",
            timeout=1,
        )
        with self.assertRaises(FileNotFoundError):
            qualifier.qualify(options)
        report = json.loads(output.read_text())
        self.assertEqual(report["result"]["status"], "failed")
        self.assertIn("missing-browser", report["result"]["error"])


if __name__ == "__main__":
    unittest.main()
