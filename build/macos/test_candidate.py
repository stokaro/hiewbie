"""Archive regressions independent of Apple tools and credentials."""

import errno
import hashlib
import io
import json
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest import mock

import candidate


REVISION = "0" * 40


class CandidateTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.archive = self.root / "hiewbie-0.1.0-aarch64-apple-darwin.tar.gz"
        self.stem = self.archive.name.removesuffix(".tar.gz")

    def archive_with(self, entries):
        with tarfile.open(self.archive, "w:gz") as tar:
            for name, data, kind in entries:
                header = tarfile.TarInfo(name)
                header.type = kind
                header.mode = 0o755 if name.endswith("/hiewbie") else 0o644
                header.size = len(data)
                tar.addfile(header, io.BytesIO(data))

    def test_normal_archive_returns_bytes_and_mode(self):
        self.archive_with([(self.stem + "/hiewbie", b"signed", tarfile.REGTYPE)])
        self.assertEqual(candidate.archive_files(self.archive), {"hiewbie": (b"signed", 0o755)})

    def test_traversal_and_links_are_never_extracted(self):
        for name, kind in [(self.stem + "/../outside", tarfile.REGTYPE),
                           (self.stem + "/hiewbie", tarfile.SYMTYPE),
                           ("/absolute", tarfile.REGTYPE)]:
            with self.subTest(name=name, kind=kind):
                self.archive_with([(name, b"", kind)])
                with self.assertRaisesRegex(ValueError, "Unexpected archive member"):
                    candidate.archive_files(self.archive)

    def test_duplicate_archive_members_are_refused(self):
        member = (self.stem + "/hiewbie", b"signed", tarfile.REGTYPE)
        self.archive_with([member, member])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            candidate.archive_files(self.archive)

    def test_signing_metadata_cannot_qualify_different_executable_bytes(self):
        (self.root / "hiewbie").write_bytes(b"changed after signing")
        (self.root / "signing").mkdir()
        (self.root / "signing/signing.json").write_text(json.dumps({
            "notarization_status": "Accepted", "sha256": hashlib.sha256(b"original").hexdigest(), "size": 8,
        }))
        with self.assertRaisesRegex(ValueError, "do not match"):
            candidate.signed_identity(self.root)

    def test_extracted_binary_must_match_notarized_digest(self):
        (self.root / "hiewbie").write_bytes(b"signed")
        (self.root / "signing").mkdir()
        (self.root / "signing/signing.json").write_text(json.dumps({
            "notarization_status": "Accepted", "sha256": candidate.digest(self.root / "hiewbie"), "size": 6,
        }))
        changed = b"different executable"
        metadata = {"files": {"hiewbie": {"sha256": hashlib.sha256(changed).hexdigest(), "size": len(changed)}}}
        self.archive_with([
            (self.stem + "/hiewbie", changed, tarfile.REGTYPE),
            (self.stem + "/package.json", json.dumps(metadata).encode(), tarfile.REGTYPE),
        ])
        candidate.checksum(self.archive)
        with mock.patch.object(candidate, "require_native"), mock.patch.object(candidate, "run") as run:
            with self.assertRaisesRegex(ValueError, "differs from notarized bytes"):
                candidate.verify("aarch64-apple-darwin", self.root)
            run.assert_not_called()

    def make_signed_fixture(self, target, *, universal=False):
        binary = b"signed executable"
        sha256 = hashlib.sha256(binary).hexdigest()
        (self.root / "hiewbie").write_bytes(binary)
        (self.root / "signing").mkdir()
        (self.root / "signing/signing.json").write_text(json.dumps({
            "notarization_status": "Accepted", "sha256": sha256, "size": len(binary),
        }))
        identity = {"target": target, "source_commit": REVISION, "sha256": sha256, "size": len(binary)}
        baseline = candidate.target_config(target)["runtime"]["id"]
        metadata = {"files": {"hiewbie": {"sha256": sha256, "size": len(binary), "mode": 0o755}}}
        if universal:
            metadata.update({"kind": "macos-universal-signing-candidate", "source": {
                "commit": REVISION, "inputs": [{"target": target, "source_commit": REVISION}],
            }})
        else:
            metadata.update({"identity": identity, "baseline_id": baseline})
            (self.root / "inspected.json").write_text(json.dumps({
                "identity": identity, "state": "inspected", "inspection": {"baseline_id": baseline},
            }))
        self.archive_with([
            (self.stem + "/hiewbie", binary, tarfile.REGTYPE),
            (self.stem + "/package.json", json.dumps(metadata).encode(), tarfile.REGTYPE),
        ])
        candidate.checksum(self.archive)
        return identity

    def test_native_architecture_check_keeps_input_outside_lipo_architecture_list(self):
        target = "aarch64-apple-darwin"
        self.make_signed_fixture(target)
        architecture_checks = []

        def native_command(args, log=None):
            if args[0] == "lipo":
                option = args.index("-verify_arch")
                # Apple's option consumes all following arguments as architectures.
                self.assertEqual(args[option + 1:], ["arm64"])
                self.assertEqual(len(args[1:option]), 1)
                self.assertEqual(Path(args[1]).read_bytes(), b"signed executable")
                architecture_checks.append(args[option + 1])
            return ""

        with (mock.patch.object(candidate, "require_native"),
              mock.patch.object(candidate, "commit", return_value=REVISION),
              mock.patch.object(candidate, "run", side_effect=native_command)):
            candidate.verify(target, self.root)
        self.assertEqual(architecture_checks, ["arm64"])
        report = json.loads((self.root / f"runtime-{target}/runtime.json").read_text())
        self.assertFalse(report["minimum_runtime_tested"])

    def test_minimum_run_requires_exact_selected_version_family(self):
        target = "aarch64-apple-darwin"
        for version in ("", "10.16", "11", "11.1", "11.7.11", "15.7.9"):
            with (self.subTest(version=version), mock.patch.object(candidate, "require_native"),
                  mock.patch.object(candidate.platform, "mac_ver", return_value=(version, (), "arm64")),
                  mock.patch.object(candidate, "signed_identity") as signing):
                with self.assertRaisesRegex(ValueError, "requires macOS 11.0"):
                    candidate.verify(target, self.root, minimum_runtime=True)
                signing.assert_not_called()

    def test_minimum_report_preserves_the_architecture_package_identity(self):
        target = "aarch64-apple-darwin"
        identity = self.make_signed_fixture(target)

        def fail_pty(args, log=None):
            if args[0] == candidate.sys.executable:
                raise RuntimeError("failed PTY replay")

        with (mock.patch.object(candidate, "require_native"),
              mock.patch.object(candidate.platform, "mac_ver", return_value=("11.0.1", (), "arm64")),
              mock.patch.object(candidate, "commit", return_value=REVISION),
              mock.patch.object(candidate, "run") as native):
            native.side_effect = fail_pty
            with self.assertRaisesRegex(RuntimeError, "failed PTY replay"):
                candidate.verify(target, self.root, minimum_runtime=True)
            reports = self.root / f"runtime-{target}-minimum"
            self.assertFalse((reports / "runtime-verified.json").exists())
            native.side_effect = None
            candidate.verify(target, self.root, minimum_runtime=True)
        summary = json.loads((reports / "runtime.json").read_text())
        self.assertTrue(summary["minimum_runtime_tested"])
        self.assertEqual(summary["sha256"], identity["sha256"])
        self.assertEqual(summary["archive_sha256"], candidate.digest(self.archive))
        evidence = json.loads((reports / "runtime-verified.json").read_text())
        self.assertEqual(evidence["state"], "runtime-verified")
        self.assertEqual(evidence["runtime"]["identity"], identity)
        self.assertEqual(evidence["runtime"]["environment"]["versions"], {"os": "11.0.1"})
        self.assertTrue(evidence["runtime"]["minimum_runtime_tested"])
        self.assertIn("terminal-cleanup", evidence["runtime"]["checks"])

    def test_universal_minimum_report_keeps_the_executed_architecture(self):
        target = "x86_64-apple-darwin"
        self.make_signed_fixture(target, universal=True)
        with (mock.patch.object(candidate, "require_native"),
              mock.patch.object(candidate.platform, "mac_ver", return_value=("11.0", (), "x86_64")),
              mock.patch.object(candidate, "commit", return_value=REVISION),
              mock.patch.object(candidate, "run")):
            candidate.verify(target, self.root, minimum_runtime=True)
        reports = self.root / f"runtime-{target}-minimum"
        self.assertFalse((reports / "runtime-verified.json").exists())
        summary = json.loads((reports / "runtime.json").read_text())
        self.assertTrue(summary["minimum_runtime_tested"])
        self.assertEqual(summary["target"], target)
        self.assertEqual(summary["archive_sha256"], candidate.digest(self.archive))

    def test_verifier_refuses_to_attribute_the_package_to_another_checkout(self):
        target = "aarch64-apple-darwin"
        self.make_signed_fixture(target)
        with (mock.patch.object(candidate, "require_native"),
              mock.patch.object(candidate, "commit", return_value="1" * 40),
              mock.patch.object(candidate, "run") as native):
            with self.assertRaisesRegex(ValueError, "does not match the checkout"):
                candidate.verify(target, self.root)
            native.assert_not_called()

    def test_intel_native_guard_rejects_rosetta(self):
        with (mock.patch.object(candidate.platform, "system", return_value="Darwin"),
              mock.patch.object(candidate.platform, "machine", return_value="x86_64"),
              mock.patch.object(candidate, "under_rosetta", return_value=True)):
            with self.assertRaisesRegex(ValueError, "without Rosetta"):
                candidate.require_native("x86_64-apple-darwin")

    def test_rosetta_probe_handles_missing_key_but_fails_on_other_errors(self):
        with (mock.patch.object(candidate.ctypes, "CDLL") as library,
              mock.patch.object(candidate.ctypes, "get_errno") as get_errno):
            library.return_value.sysctlbyname.return_value = -1
            get_errno.return_value = errno.ENOENT
            self.assertFalse(candidate.under_rosetta())
            get_errno.return_value = errno.EPERM
            with self.assertRaisesRegex(OSError, "Could not determine"):
                candidate.under_rosetta()


if __name__ == "__main__":
    unittest.main()
