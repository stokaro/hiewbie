"""Archive regressions independent of Apple tools and credentials."""

import hashlib
import io
import json
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest import mock

import candidate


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

    def test_native_architecture_check_keeps_input_outside_lipo_architecture_list(self):
        for target, arch in [("aarch64-apple-darwin", "arm64"), ("x86_64-apple-darwin", "x86_64")]:
            with self.subTest(target=target):
                out = self.root / target
                out.mkdir()
                binary = b"signed executable"
                digest = hashlib.sha256(binary).hexdigest()
                (out / "hiewbie").write_bytes(binary)
                (out / "signing").mkdir()
                (out / "signing/signing.json").write_text(json.dumps({
                    "notarization_status": "Accepted", "sha256": digest, "size": len(binary),
                }))
                self.archive = out / f"hiewbie-0.1.0-{target}.tar.gz"
                self.stem = self.archive.name.removesuffix(".tar.gz")
                metadata = {"files": {"hiewbie": {"sha256": digest, "size": len(binary), "mode": 0o755}}}
                self.archive_with([
                    (self.stem + "/hiewbie", binary, tarfile.REGTYPE),
                    (self.stem + "/package.json", json.dumps(metadata).encode(), tarfile.REGTYPE),
                ])
                candidate.checksum(self.archive)
                architecture_checks = []

                def native_command(args, log=None):
                    if args[0] == "lipo":
                        option = args.index("-verify_arch")
                        # Apple's option consumes all following arguments as architectures.
                        self.assertEqual(args[option + 1:], [arch])
                        self.assertEqual(len(args[1:option]), 1)
                        self.assertEqual(Path(args[1]).read_bytes(), binary)
                        architecture_checks.append(arch)
                    return ""

                with mock.patch.object(candidate, "require_native"), mock.patch.object(candidate, "run", side_effect=native_command):
                    candidate.verify(target, out)
                self.assertEqual(architecture_checks, [arch])
                self.assertTrue((out / f"runtime-{target}/runtime.json").is_file())


if __name__ == "__main__":
    unittest.main()
