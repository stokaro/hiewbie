#!/usr/bin/env python3
"""Regression checks for the hosted archive boundary and build provenance."""

import hashlib
import json
import os
import pathlib
import subprocess
import tempfile
import unittest
from unittest import mock
import zipfile

import build_online
import build_web
import web_build_info


class OnlineArchiveTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = pathlib.Path(self.temporary.name)
        self.archive = self.root / "browser.zip"
        self.output = self.root / "online"
        self.documentation = self.root / "documentation"
        for name in build_online.DOCUMENTATION_REQUIRED:
            path = self.documentation / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(f"documentation {name}")
        self.identity = {
            "channel": "development", "production_branch": "main", "branch": "main",
            "commit": "a" * 40, "source_url": "https://github.com/stokaro/hiewbie/commit/" + "a" * 40,
            "rust_toolchain": "1.101.0",
        }

    def stage(self, identity=None):
        return build_online.stage(
            self.archive, self.output, identity or self.identity, self.documentation
        )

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
        metadata = self.stage()
        self.assertFalse((self.output / "stale.js").exists())
        self.assertEqual((self.output / "notices/example/LICENSE").read_bytes(), b"Retained upstream notice\n")
        self.assertEqual(metadata["archive_sha256"], hashlib.sha256(self.archive.read_bytes()).hexdigest())
        self.assertEqual(metadata["wasm_sha256"], hashlib.sha256((self.output / "hiewbie_web.wasm").read_bytes()).hexdigest())
        self.assertEqual(json.loads((self.output / "build-info.json").read_text()), metadata)
        before = (self.output / "build-info.json").read_bytes()
        self.stage()
        self.assertEqual((self.output / "build-info.json").read_bytes(), before)

    def test_hosting_preserves_the_archive_hem_choice(self):
        runtime = b"\x00asm\x01\x00\x00\x00"
        for enabled in (True, False):
            with self.subTest(enabled=enabled):
                assets = {"build-info.json": json.dumps({**self.identity, "legacy_hem": enabled}).encode()}
                if enabled:
                    assets.update({"hem-worker.mjs": b"worker", "hiewbie_hem_browser.wasm": runtime})
                self.package(assets)
                self.stage({**self.identity, "legacy_hem": not enabled})
                hosted = json.loads((self.output / "build-info.json").read_text())
                self.assertIs(hosted["legacy_hem"], enabled)
                self.assertEqual((self.output / "hem-worker.mjs").is_file(), enabled)
                if enabled:
                    self.assertEqual(hosted["hem_wasm_sha256"], hashlib.sha256(runtime).hexdigest())
                else:
                    self.assertNotIn("hem_wasm_sha256", hosted)

    def test_legacy_assets_require_explicit_opt_in(self):
        for value in (False, "false", 1, None):
            with self.subTest(value=value):
                self.package({
                    "build-info.json": json.dumps({**self.identity, "legacy_hem": value}).encode(),
                    "hem-worker.mjs": b"worker",
                    "hiewbie_hem_browser.wasm": b"\x00asm\x01\x00\x00\x00",
                })
                with self.assertRaisesRegex(ValueError, "legacy_hem"):
                    self.stage()

    def test_reject_incomplete_unsafe_or_oversized_package_before_replacing_output(self):
        self.output.mkdir()
        sentinel = self.output / "previous.txt"
        sentinel.write_text("previous complete build")
        for extra, omitted in [({"../escape": b"bad"}, None), ({"nested\\escape": b"bad"}, None), ({"C:/escape": b"bad"}, None), ({}, "LICENSE")]:
            with self.subTest(extra=extra, omitted=omitted):
                self.package(extra, omitted)
                with self.assertRaises(ValueError):
                    self.stage()
                self.assertEqual(sentinel.read_text(), "previous complete build")
        self.package({"large.bin": b"x" * 1025})
        with mock.patch.object(build_online, "MAX_ASSET_BYTES", 1024), self.assertRaisesRegex(ValueError, "25 MiB"):
            self.stage()
        self.package({"hiewbie_web.wasm": b"not a wasm module"})
        with self.assertRaisesRegex(ValueError, "WebAssembly"):
            self.stage()
        self.package({"build-info.json": json.dumps({**self.identity, "commit": "b" * 40}).encode()})
        with self.assertRaisesRegex(ValueError, "source commit"):
            self.stage()
        self.assertEqual(sentinel.read_text(), "previous complete build")

    def test_the_documentation_has_its_own_folder(self):
        self.package()
        self.stage()
        self.assertEqual((self.output / "docs/index.html").read_text(), "documentation index.html")
        self.assertEqual((self.output / "docs/edge/go/index.html").read_text(), "documentation edge/go/index.html")
        self.assertEqual((self.output / "index.html").read_bytes(), b"fixture")
        self.package({"docs/index.html": b"an editor file"})
        with self.assertRaisesRegex(ValueError, "already has a folder"):
            self.stage()

    def test_reject_missing_linked_or_oversized_documentation(self):
        self.package()
        linked = self.documentation / "linked.html"
        linked.symlink_to(self.documentation / "versions.json")
        with self.assertRaisesRegex(ValueError, "regular files: linked.html"):
            self.stage()
        linked.unlink()
        with mock.patch.object(build_online, "MAX_ASSETS", len(build_online.REQUIRED) + 2), \
                self.assertRaisesRegex(ValueError, "too many assets"):
            self.stage()
        (self.documentation / "large.gif").write_bytes(b"x" * 1025)
        with mock.patch.object(build_online, "MAX_ASSET_BYTES", 1024), \
                self.assertRaisesRegex(ValueError, "Documentation asset exceeds .*large.gif"):
            self.stage()
        (self.documentation / "edge/404.html").unlink()
        with self.assertRaisesRegex(ValueError, "not built: edge/404.html"):
            self.stage()
        self.assertFalse(self.output.exists())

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


class SourceIdentityTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = pathlib.Path(temporary.name)
        (self.root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.101.0"\n')
        self.git("init", "--quiet", "--initial-branch=main")
        self.git("add", "rust-toolchain.toml")
        for message in ("previous fixture", "current fixture"):
            self.git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                     "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null",
                     "commit", "--quiet", "--allow-empty", "-m", message)
        self.commit = self.git("rev-parse", "HEAD")
        self.previous = self.git("rev-parse", "HEAD^")
        self.git("update-ref", "refs/remotes/origin/main", self.commit)
        self.enterContext(mock.patch.object(web_build_info, "ROOT", self.root))
        self.enterContext(mock.patch.dict(os.environ, {
            "WORKERS_CI_COMMIT_SHA": "main", "WORKERS_CI_BRANCH": "main",
        }))

    def git(self, *arguments):
        return subprocess.check_output(
            ["git", *arguments], cwd=self.root, text=True, stderr=subprocess.PIPE,
        ).strip()

    def test_manual_main_records_verified_full_checkout_commit(self):
        identity = web_build_info.source_identity(require_commit=True)
        self.assertEqual(identity["commit"], self.commit)
        self.assertEqual(identity["branch"], "main")
        self.assertEqual(identity["source_url"], f"https://github.com/stokaro/hiewbie/commit/{self.commit}")

    def test_release_candidate_channel_is_explicit_and_bounded(self):
        identity = web_build_info.source_identity(
            require_commit=True, channel="release-candidate"
        )
        self.assertEqual(identity["channel"], "release-candidate")
        with self.assertRaisesRegex(ValueError, "Unsupported browser build channel"):
            web_build_info.source_identity(channel="production")

    def test_release_candidate_refuses_uncommitted_sources(self):
        (self.root / "untracked.rs").write_text("uncommitted source")
        with self.assertRaisesRegex(ValueError, "clean identified checkout"):
            web_build_info.source_identity(channel="release-candidate")

    def test_full_sha_still_requires_exact_equality(self):
        os.environ["WORKERS_CI_COMMIT_SHA"] = self.commit
        self.assertEqual(web_build_info.source_identity(require_commit=True)["commit"], self.commit)
        for value in (self.previous, self.commit.upper(), self.commit[:7], self.commit + "\n"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                os.environ["WORKERS_CI_COMMIT_SHA"] = value
                web_build_info.source_identity(require_commit=True)

    def test_manual_reference_accepts_remote_or_local_branch(self):
        self.git("update-ref", "-d", "refs/remotes/origin/main")
        self.assertEqual(web_build_info.source_identity(require_commit=True)["commit"], self.commit)
        self.git("update-ref", "refs/remotes/origin/main", self.commit)
        self.git("checkout", "--quiet", "--detach")
        self.git("update-ref", "-d", "refs/heads/main")
        self.assertEqual(web_build_info.source_identity(require_commit=True)["commit"], self.commit)

    def test_manual_reference_rejects_missing_or_conflicting_branches(self):
        self.git("checkout", "--quiet", "--detach")
        for reference in ("refs/remotes/origin/main", "refs/heads/main"):
            with self.subTest(reference=reference), self.assertRaises(ValueError):
                self.git("update-ref", reference, self.previous)
                web_build_info.source_identity(require_commit=True)
            self.git("update-ref", reference, self.commit)
        self.git("update-ref", "-d", "refs/remotes/origin/main")
        self.git("update-ref", "-d", "refs/heads/main")
        self.git("tag", "main", self.commit)
        with self.assertRaises(ValueError):
            web_build_info.source_identity(require_commit=True)

    def test_manual_reference_requires_exact_valid_declared_branch(self):
        for injected, branch in (("main", "other"), ("main", ""),
                                 ("main~1", "main~1"), ("main^{commit}", "main^{commit}")):
            with self.subTest(injected=injected, branch=branch), self.assertRaises(ValueError):
                os.environ.update(WORKERS_CI_COMMIT_SHA=injected, WORKERS_CI_BRANCH=branch)
                web_build_info.source_identity(require_commit=True)

    def test_identity_failure_stops_before_cargo(self):
        with mock.patch.object(build_web, "source_identity", side_effect=ValueError("bad source")), \
                mock.patch.object(build_web, "build_wasm") as build_wasm, \
                mock.patch("sys.argv", ["build_web.py"]), \
                self.assertRaisesRegex(ValueError, "bad source"):
            build_web.main()
        build_wasm.assert_not_called()



class BrowserArchiveContentTests(unittest.TestCase):
    def test_only_the_editor_and_fonts_may_be_binary(self):
        assets = {
            "hiewbie_web.wasm": b"\x00asm\xff",
            "assets/ibm-plex-mono-400-latin.woff2": b"wOF2\xff",
            "notices/example/LICENSE": b"Retained notice\n",
        }
        build_web.check_contents(assets)
        for name in ("notices/example/blob", "assets/extra.bin"):
            with self.subTest(name=name), self.assertRaisesRegex(SystemExit, "not text"):
                build_web.check_contents({**assets, name: b"\xff\xfe"})

    def test_notice_collection_fetches_the_locked_graph_first(self):
        commands = []

        def run(args, **kwargs):
            commands.append(args[:3])
            if args[:3] == ["cargo", "xtask", "notices"]:
                tree = pathlib.Path(args[args.index("--output") + 1])
                for name, content in build_web.encoding_data_notices().items():
                    (tree / name).parent.mkdir(parents=True, exist_ok=True)
                    (tree / name).write_bytes(content)
                (tree / "notices/inventory.json").write_text(json.dumps({"registry_packages": [{
                    "package": "vendored", "version": "1.0.0", "license": "MIT",
                    "locked_source": "path+vendor/vendored", "source_revision": "b" * 40,
                }]}))
            return subprocess.CompletedProcess(args, 0)

        with mock.patch.object(build_web.subprocess, "run", side_effect=run):
            notices = build_web.dependency_notices()
        self.assertEqual(commands, [["cargo", "fetch", "--locked"], ["cargo", "xtask", "notices"]])
        self.assertIn(b"vendored 1.0.0 | MIT | path+vendor/vendored | " + b"b" * 40,
                      notices["notices/dependencies.txt"])

    def test_hiew_distribution_files_are_rejected(self):
        for name in ("hiew32.exe", "assets/HIEW.HLP", "hiew8.ini", "plugin.hem"):
            with self.subTest(name=name), self.assertRaisesRegex(SystemExit, "HIEW distribution"):
                build_web.check_contents({name: b"text"})
        build_web.check_contents({"hiewbie-notes.txt": b"text", "notices/hem/LICENSE": b"text"})


if __name__ == "__main__":
    unittest.main()
