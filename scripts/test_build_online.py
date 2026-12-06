#!/usr/bin/env python3
"""Regression checks for the hosted archive boundary and build provenance."""

import hashlib
import json
import os
import pathlib
import tempfile
import unittest
from unittest import mock
import zipfile

import build_online
import web_build_info


class OnlineArchiveTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = pathlib.Path(self.temporary.name)
        self.archive = self.root / "browser.zip"
        self.output = self.root / "online"
        self.identity = {
            "channel": "development", "production_branch": "main", "branch": "main",
            "commit": "a" * 40, "source_url": "https://github.com/stokaro/hiewbie/commit/" + "a" * 40,
            "rust_toolchain": "1.100.1",
        }

    def package(self, extra=None, omit=None):
        assets = {name: b"fixture" for name in build_online.REQUIRED}
        assets["hiewbie_web.wasm"] = b"\x00asm\x01\x00\x00\x00"
        assets["build-info.json"] = json.dumps(self.identity).encode()
        assets["notices/example/LICENSE"] = b"Retained upstream notice\n"
        assets.update(extra or {})
        if omit:
            assets.pop(omit)
        with zipfile.ZipFile(self.archive, "w") as archive:
            for name, body in assets.items():
                archive.writestr(name, body)

    def test_exact_package_and_notices_with_deterministic_identity(self):
        self.package()
        self.output.mkdir()
        (self.output / "stale.js").write_text("old build")
        metadata = build_online.stage(self.archive, self.output, self.identity)
        self.assertFalse((self.output / "stale.js").exists())
        self.assertEqual((self.output / "notices/example/LICENSE").read_bytes(), b"Retained upstream notice\n")
        self.assertEqual(metadata["archive_sha256"], hashlib.sha256(self.archive.read_bytes()).hexdigest())
        self.assertEqual(metadata["wasm_sha256"], hashlib.sha256((self.output / "hiewbie_web.wasm").read_bytes()).hexdigest())
        self.assertEqual(json.loads((self.output / "build-info.json").read_text()), metadata)
        before = (self.output / "build-info.json").read_bytes()
        build_online.stage(self.archive, self.output, self.identity)
        self.assertEqual((self.output / "build-info.json").read_bytes(), before)

    def test_reject_incomplete_unsafe_or_oversized_package_before_replacing_output(self):
        self.output.mkdir()
        sentinel = self.output / "previous.txt"
        sentinel.write_text("previous complete build")
        for extra, omitted in [({"../escape": b"bad"}, None), ({"nested\\escape": b"bad"}, None), ({"C:/escape": b"bad"}, None), ({}, "LICENSE")]:
            with self.subTest(extra=extra, omitted=omitted):
                self.package(extra, omitted)
                with self.assertRaises(ValueError):
                    build_online.stage(self.archive, self.output, self.identity)
                self.assertEqual(sentinel.read_text(), "previous complete build")
        self.package({"large.bin": b"x" * 1025})
        with mock.patch.object(build_online, "MAX_ASSET_BYTES", 1024), self.assertRaisesRegex(ValueError, "25 MiB"):
            build_online.stage(self.archive, self.output, self.identity)
        self.package({"hiewbie_web.wasm": b"not a wasm module"})
        with self.assertRaisesRegex(ValueError, "WebAssembly"):
            build_online.stage(self.archive, self.output, self.identity)
        self.package({"build-info.json": json.dumps({**self.identity, "commit": "b" * 40}).encode()})
        with self.assertRaisesRegex(ValueError, "source commit"):
            build_online.stage(self.archive, self.output, self.identity)
        self.assertEqual(sentinel.read_text(), "previous complete build")

    def test_cloudflare_commit_must_match_checkout(self):
        with mock.patch.dict(os.environ, {"WORKERS_CI_COMMIT_SHA": "b" * 40}), \
                mock.patch.object(web_build_info.subprocess, "check_output", return_value="a" * 40 + "\n"), \
                self.assertRaisesRegex(ValueError, "does not match"):
            web_build_info.source_identity(require_commit=True)

    def test_unversioned_local_archive_is_not_a_hosted_build(self):
        with mock.patch.dict(os.environ, {}, clear=True), \
                mock.patch.object(web_build_info.subprocess, "check_output", side_effect=FileNotFoundError):
            self.assertIsNone(web_build_info.source_identity()["commit"])
            self.assertEqual(web_build_info.source_identity()["branch"], "local")
            with self.assertRaisesRegex(ValueError, "identified Git checkout"):
                web_build_info.source_identity(require_commit=True)


if __name__ == "__main__":
    unittest.main()
