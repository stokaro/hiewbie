"""Signed-test gates must reject unrelated claims and changed archive payloads."""

import hashlib
import io
import json
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest import mock

import candidate
import signed_test
from sign import digest, write_json


class SignedTestTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.target = "aarch64-apple-darwin"
        self.commit = "a" * 40
        self.binary = self.root / "hiewbie"
        self.binary.write_bytes(b"Developer ID signed executable")
        self.binary.chmod(0o755)
        (self.root / "signing").mkdir()
        self.metadata_path = self.root / "signing/test-signing.json"
        self.signing = {
            "kind": "developer-id-signed-test", "notarization_status": "NotRequested",
            "notarization_requested": False, "release_qualified": False,
            "sha256": digest(self.binary), "size": self.binary.stat().st_size,
            "team_id": "G663WAP3L2", "hardened_runtime": True,
            "secure_timestamp": True, "stapled": False,
        }
        write_json(self.metadata_path, self.signing)
        write_json(self.root / "source.json", {
            "commit": self.commit, "target": self.target, "version": "0.1.0",
        })

    def test_package_rejects_missing_accepted_and_altered_signing_evidence_before_commands(self):
        cases = [None, {"notarization_status": "Accepted"}, {"sha256": "0" * 64},
                 {"size": self.signing["size"] + 1}, {"notarization_requested": True},
                 {"release_qualified": True}, {"hardened_runtime": False}]
        for update in cases:
            with self.subTest(update=update):
                if update is None:
                    self.metadata_path.unlink(missing_ok=True)
                else:
                    write_json(self.metadata_path, {**self.signing, **update})
                with mock.patch.object(candidate, "require_native"), mock.patch.object(candidate, "run") as run:
                    with self.assertRaises((ValueError, FileNotFoundError)):
                        signed_test.package(self.target, self.root)
                    run.assert_not_called()

    def archive_with_payload(self, payload):
        archive = self.root / f"hiewbie-0.1.0-{self.target}.tar.gz"
        metadata = {
            "identity": {"target": self.target, "source_commit": self.commit,
                         "sha256": self.signing["sha256"], "size": self.signing["size"]},
            "build_inputs": {"notarization": "NotRequested", "purpose": signed_test.PURPOSE,
                             "release_qualified": "false"},
            "files": {"hiewbie": {"size": len(payload), "sha256": hashlib.sha256(payload).hexdigest(),
                                  "mode": 0o755}},
        }
        with tarfile.open(archive, "w:gz") as tar:
            for name, data, mode in (("hiewbie", payload, 0o755),
                                     ("package.json", json.dumps(metadata).encode(), 0o644)):
                member = tarfile.TarInfo(f"{archive.name.removesuffix('.tar.gz')}/{name}")
                member.size, member.mode = len(data), mode
                tar.addfile(member, io.BytesIO(data))
        candidate.checksum(archive)

    def test_self_consistent_replaced_archive_payload_is_refused_before_execution(self):
        self.archive_with_payload(b"different executable with its own matching manifest")
        with mock.patch.object(candidate, "require_native"), \
                mock.patch.object(candidate, "commit", return_value=self.commit), \
                mock.patch.object(candidate, "run") as run:
            with self.assertRaisesRegex(ValueError, "Packaged executable differs"):
                signed_test.verify(self.target, self.root)
            run.assert_not_called()
        self.assertFalse((self.root / f"runtime-{self.target}").exists())

    def test_lipo_input_precedes_its_variable_length_architecture_list(self):
        self.archive_with_payload(self.binary.read_bytes())
        saw_lipo = False

        def native_command(args, log=None):
            nonlocal saw_lipo
            output = ""
            if args[0] == "lipo":
                # Xcode's lipo treats every token after -verify_arch as an
                # architecture. Run 47514172300 rejected the executable path
                # when it followed arm64, so it must precede that operation.
                self.assertTrue(Path(args[1]).is_file())
                self.assertEqual(args[2:], ["-verify_arch", "arm64"])
                saw_lipo = True
            if args[:2] == ["codesign", "--display"]:
                output = ("Authority=Developer ID Application: Example (G663WAP3L2)\n"
                          "TeamIdentifier=G663WAP3L2\nflags=0x10000(runtime)\nTimestamp=now\n")
            if log is not None:
                log.write_text(output)
            return output

        with mock.patch.object(candidate, "require_native"), \
                mock.patch.object(candidate, "commit", return_value=self.commit), \
                mock.patch.object(candidate, "run", side_effect=native_command):
            signed_test.verify(self.target, self.root)
        self.assertTrue(saw_lipo)
        runtime = json.loads((self.root / f"runtime-{self.target}/runtime.json").read_text())
        self.assertEqual(runtime["notarization_status"], "NotRequested")
        self.assertFalse(runtime["minimum_runtime_tested"])


if __name__ == "__main__":
    unittest.main()
