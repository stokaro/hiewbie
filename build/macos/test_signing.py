"""Offline regressions for credential handling and fail-closed notarization."""

import base64
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

import candidate
import sign


class SigningTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.binary = self.root / "hiewbie"
        self.binary.write_bytes(b"compiled executable")
        self.reports = self.root / "reports"
        self.environment = {
            "RUNNER_TEMP": str(self.root),
            "APPLE_CERTIFICATE_BASE64": base64.b64encode(b"certificate fixture").decode(),
            "APPLE_CERTIFICATE_PASSWORD": "private-p12-password",
            "APPLE_SIGNING_IDENTITY": "Developer ID Application: Example (G663WAP3L2)",
            "APPLE_TEAM_ID": "G663WAP3L2",
            "APPLE_API_KEY": "-----BEGIN PRIVATE KEY-----\nfixture\n-----END PRIVATE KEY-----",
            "APPLE_API_KEY_ID": "ABCD123456",
            "APPLE_API_ISSUER_ID": "00000000-0000-0000-0000-000000000001",
        }
        environment = mock.patch.dict(os.environ, self.environment, clear=True)
        environment.start()
        self.addCleanup(environment.stop)
        platform = mock.patch.object(sign.platform, "system", return_value="Darwin")
        platform.start()
        self.addCleanup(platform.stop)
        self.calls = []
        self.original_search_list = [str(self.root / "login keychain-db"), str(self.root / "other.keychain-db")]
        self.search_list = self.original_search_list.copy()
        self.signing_search_list = None
        self.notary_status = "Accepted"
        self.submission_id = "00000000-0000-0000-0000-000000000002"
        self.notary_wait_error = None
        self.fail_import = False
        self.fail_store = False
        self.interrupt_store = False
        self.staged_key = None
        self.profile_keychain = None
        self.timeout_wait = False
        self.timeout_cleanup = False
        self.mutate_after_submission = False
        runner = mock.patch.object(sign.subprocess, "run", side_effect=self.fake_command)
        runner.start()
        self.addCleanup(runner.stop)

    def fake_command(self, args, **kwargs):
        self.calls.append(args)
        self.assertFalse(set(sign.SECRET_NAMES) & kwargs["env"].keys())
        self.assertEqual(kwargs["stdin"], subprocess.DEVNULL)
        self.assertNotIn("input", kwargs)
        stdout, stderr, status = "", "", 0
        if args[:2] == ["xcrun", "notarytool"]:
            self.assertNotIn(self.environment["APPLE_API_KEY"], args)
            if args[2] == "store-credentials":
                self.staged_key = Path(args[args.index("--key") + 1])
                self.assertEqual(self.staged_key.stat().st_mode & 0o777, 0o600)
                self.assertEqual(self.staged_key.parent.stat().st_mode & 0o777, 0o700)
                self.assertEqual(self.staged_key.read_text(), self.environment["APPLE_API_KEY"])
                self.assertEqual(args[3], sign.NOTARY_PROFILE)
                self.profile_keychain = args[args.index("--keychain") + 1]
                self.assertTrue(Path(self.profile_keychain).is_file())
                if self.interrupt_store:
                    raise KeyboardInterrupt("Signing was interrupted")
                if self.fail_store:
                    status, stderr = 1, "Credential validation failed: " + self.environment["APPLE_API_KEY"]
            else:
                self.assertNotIn("--key", args)
                self.assertEqual(args[args.index("--keychain-profile") + 1], sign.NOTARY_PROFILE)
                self.assertEqual(args[args.index("--keychain") + 1], self.profile_keychain)
                self.assertEqual(list(self.root.rglob("*.p8")), [])
        if args[:4] == ["security", "list-keychains", "-d", "user"]:
            if len(args) == 4:
                stdout = "\n".join(json.dumps(path) for path in self.search_list) + "\n"
            else:
                self.assertEqual(args[4], "-s")
                self.search_list = args[5:]
        if args[:2] == ["security", "create-keychain"]:
            Path(args[-1]).touch()
        if args[:2] == ["security", "delete-keychain"]:
            if self.timeout_cleanup:
                raise subprocess.TimeoutExpired(args, 120)
            Path(args[-1]).unlink(missing_ok=True)
        if args[:2] == ["security", "import"]:
            self.assertEqual(Path(args[2]).stat().st_mode & 0o777, 0o600)
            if self.fail_import:
                stderr = "Import failed: private-p12-password"
                status = 1
        if args[:2] == ["codesign", "--force"]:
            if args[args.index("--keychain") + 1] not in self.search_list:
                status = 1
                stderr = "The specified item could not be found in the keychain."
            else:
                self.signing_search_list = self.search_list.copy()
                self.binary.write_bytes(self.binary.read_bytes() + b" signed")
        if args[:2] == ["codesign", "--display"]:
            stderr = ("Authority=Developer ID Application: Example (G663WAP3L2)\n"
                      "TeamIdentifier=G663WAP3L2\nflags=0x10000(runtime)\nTimestamp=now\n")
        if args[0] == "ditto":
            self.assertTrue(self.binary.read_bytes().endswith(b" signed"))
            Path(args[-1]).write_bytes(b"zip fixture")
        if args[:3] == ["xcrun", "notarytool", "submit"]:
            self.assertEqual(Path(args[3]).suffix, ".zip")
            stdout = json.dumps({"id": self.submission_id})
        if args[:3] == ["xcrun", "notarytool", "wait"]:
            self.assertTrue((self.reports / "submission-id.txt").is_file())
            self.assertEqual(args[args.index("--timeout") + 1], "60m")
            self.assertEqual(kwargs["timeout"], 61 * 60)
            if self.timeout_wait:
                raise subprocess.TimeoutExpired(args, 61 * 60)
            if self.mutate_after_submission:
                self.binary.write_bytes(b"different bytes")
            if self.notary_wait_error:
                status, stderr = 69, self.notary_wait_error
            else:
                stdout = json.dumps({"status": self.notary_status})
        return subprocess.CompletedProcess(args, status, stdout, stderr)

    def assert_clean(self):
        self.assertEqual(list(self.root.glob(sign.TEMP_PREFIX + "*")), [])
        self.assertEqual(sign.PRIVATE_VALUES, [])
        self.assertEqual(self.search_list, self.original_search_list)

    def test_signed_bytes_precede_submission_and_are_bound_to_acceptance(self):
        original = sign.digest(self.binary)
        sign.sign(self.binary, self.reports)
        result = json.loads((self.reports / "signing.json").read_text())
        self.assertNotEqual(result["sha256"], original)
        self.assertEqual(result["sha256"], sign.digest(self.binary))
        self.assertEqual(result["notarization_status"], "Accepted")
        self.assertFalse(result["stapled"])
        self.assertFalse(any("stapler" in call for call in self.calls))
        self.assert_clean()

    def test_explicit_signed_test_needs_no_api_key_and_never_uses_notarytool(self):
        self.reports = self.root / "signing"
        for name in ("APPLE_API_KEY", "APPLE_API_KEY_ID", "APPLE_API_ISSUER_ID"):
            del os.environ[name]
        sign.sign(self.binary, self.reports, test_only=True)
        result = json.loads((self.reports / "test-signing.json").read_text())
        self.assertEqual(result["kind"], "developer-id-signed-test")
        self.assertEqual(result["sha256"], sign.digest(self.binary))
        self.assertEqual(result["size"], self.binary.stat().st_size)
        self.assertEqual(result["notarization_status"], "NotRequested")
        self.assertFalse(result["notarization_requested"])
        self.assertFalse(result["release_qualified"])
        self.assertTrue(result["hardened_runtime"])
        self.assertTrue(result["secure_timestamp"])
        self.assertFalse(any(call[:2] == ["xcrun", "notarytool"] for call in self.calls))
        self.assertFalse(any(call[0] == "ditto" for call in self.calls))
        self.assertFalse((self.reports / "signing.json").exists())
        with self.assertRaises(FileNotFoundError):
            candidate.signed_identity(self.root)
        self.assertIsNone(self.staged_key)
        self.assert_clean()

    def test_signed_test_still_requires_the_expected_developer_id_team(self):
        for name in ("APPLE_API_KEY", "APPLE_API_KEY_ID", "APPLE_API_ISSUER_ID"):
            del os.environ[name]
        os.environ["APPLE_TEAM_ID"] = "AAAAAAAAAA"
        with self.assertRaisesRegex(RuntimeError, "different Apple team"):
            sign.sign(self.binary, self.reports, test_only=True)
        self.assertFalse((self.reports / "test-signing.json").exists())
        self.assertFalse(any(call[:2] == ["xcrun", "notarytool"] for call in self.calls))
        self.assert_clean()

    def test_missing_secret_fails_before_creating_a_keychain(self):
        del os.environ["APPLE_API_KEY"]
        with self.assertRaisesRegex(ValueError, "Missing signing secrets: APPLE_API_KEY"):
            sign.sign(self.binary, self.reports)
        self.assertEqual(self.calls, [])
        self.assert_clean()

    def test_api_key_staging_is_private_and_removed_before_profile_authentication(self):
        with mock.patch.object(sign.os, "open", wraps=sign.os.open) as opened:
            sign.sign(self.binary, self.reports)
        creations = [call for call in opened.call_args_list if str(call.args[0]).endswith("AuthKey.p8")]
        self.assertEqual(len(creations), 1)
        self.assertEqual(creations[0].args[1], os.O_WRONLY | os.O_CREAT | os.O_EXCL)
        self.assertEqual(creations[0].args[2], 0o600)
        self.assertIsNotNone(self.staged_key)
        self.assertFalse(self.staged_key.exists())
        self.assert_clean()

    def test_credential_store_failure_removes_staged_key_and_preserves_no_profile_claim(self):
        self.fail_store = True
        with self.assertRaisesRegex(RuntimeError, "Credential validation failed: \\[redacted\\]") as failure:
            sign.sign(self.binary, self.reports)
        self.assertNotIn(self.environment["APPLE_API_KEY"], str(failure.exception))
        self.assertFalse(self.staged_key.exists())
        self.assertFalse(any(call[:2] == ["codesign", "--force"] for call in self.calls))
        self.assertFalse((self.reports / "signing.json").exists())
        self.assert_clean()

    def test_interrupted_credential_store_removes_staged_key_and_restores_keychains(self):
        self.interrupt_store = True
        with self.assertRaises(KeyboardInterrupt):
            sign.sign(self.binary, self.reports)
        self.assertFalse(self.staged_key.exists())
        self.assert_clean()

    def test_signing_search_list_preserves_existing_keychains_then_restores_them(self):
        sign.sign(self.binary, self.reports)
        self.assertEqual(self.signing_search_list[:-1], self.original_search_list)
        self.assertEqual(len(self.signing_search_list), len(self.original_search_list) + 1)
        self.assert_clean()

    def test_always_cleanup_restores_list_after_an_interrupted_signer(self):
        work = self.root / (sign.TEMP_PREFIX + "interrupted")
        work.mkdir()
        keychain = work / "signing.keychain-db"
        keychain.touch()
        (work / "AuthKey.p8").write_text("private fixture")
        sign.write_json(work / "search-list.json", self.original_search_list)
        self.search_list.append(str(keychain))
        sign.cleanup(self.root)
        self.assert_clean()

    def test_invalid_notarization_preserves_diagnostics_and_never_qualifies(self):
        self.notary_status = "Invalid"
        with self.assertRaisesRegex(RuntimeError, "not Accepted"):
            sign.sign(self.binary, self.reports)
        self.assertTrue((self.reports / "notary-result.json").is_file())
        self.assertTrue((self.reports / "submission-id.txt").is_file())
        self.assertFalse((self.reports / "signing.json").exists())
        self.assert_clean()

    def test_wait_timeout_keeps_submission_id_and_cleans_private_material(self):
        self.timeout_wait = True
        with self.assertRaisesRegex(RuntimeError, "timed out"):
            sign.sign(self.binary, self.reports)
        self.assertTrue((self.reports / "submission-id.txt").is_file())
        self.assertFalse((self.reports / "signing.json").exists())
        self.assert_clean()

    def test_apple_wait_timeout_reports_submission_and_cannot_be_packaged(self):
        self.reports = self.root / "signing"
        self.submission_id = "9d66eec5-7007-483e-abd8-b4a80b347a03"
        # Captured from run 47508000866: exit 69, empty stdout, JSON stderr.
        self.notary_wait_error = (
            '{"id":"9d66eec5-7007-483e-abd8-b4a80b347a03","message":'
            '"Timeout of 1800 second(s) was reached before processing completed."}\n\n'
        )
        with self.assertRaises(RuntimeError) as failure:
            sign.sign(self.binary, self.reports)
        self.assertEqual(str(failure.exception),
                         f"Notarization wait failed for submission {self.submission_id} "
                         "(exit 69): Timeout of 1800 second(s) was reached before processing completed.")
        self.assertEqual((self.reports / "submission-id.txt").read_text(), self.submission_id + "\n")
        self.assertEqual((self.reports / "notary-result.json").read_text(), "")
        self.assertEqual((self.reports / "notary-wait-stderr.txt").read_text(), self.notary_wait_error)
        self.assertFalse((self.reports / "signing.json").exists())
        self.assertEqual(sum(call[:3] == ["xcrun", "notarytool", "submit"] for call in self.calls), 1)
        with mock.patch.object(candidate, "require_native"), mock.patch.object(candidate, "run") as package:
            with self.assertRaises(FileNotFoundError):
                candidate.package("aarch64-apple-darwin", self.root)
            package.assert_not_called()
        self.assertEqual(list(self.root.glob("*.tar.gz")), [])
        self.assert_clean()

    def test_import_failure_is_useful_but_never_exposes_password(self):
        self.fail_import = True
        with self.assertRaisesRegex(RuntimeError, "Import failed: \\[redacted\\]") as failure:
            sign.sign(self.binary, self.reports)
        self.assertNotIn("private-p12-password", str(failure.exception))
        self.assert_clean()

    def test_cleanup_service_timeout_still_deletes_private_files(self):
        self.timeout_cleanup = True
        with self.assertRaisesRegex(RuntimeError, "security delete-keychain timed out"):
            sign.sign(self.binary, self.reports)
        self.assert_clean()

    def test_modified_bytes_after_submission_cannot_be_packaged_as_accepted(self):
        self.mutate_after_submission = True
        with self.assertRaisesRegex(RuntimeError, "changed after notarization"):
            sign.sign(self.binary, self.reports)
        self.assertFalse((self.reports / "signing.json").exists())
        self.assert_clean()

    def test_wrong_team_fails_before_upload(self):
        os.environ["APPLE_TEAM_ID"] = "AAAAAAAAAA"
        with self.assertRaisesRegex(RuntimeError, "different Apple team"):
            sign.sign(self.binary, self.reports)
        self.assertFalse(any(call[:3] == ["xcrun", "notarytool", "submit"] for call in self.calls))
        self.assert_clean()

    def test_symlink_input_is_refused(self):
        link = self.root / "link"
        link.symlink_to(self.binary)
        with self.assertRaisesRegex(ValueError, "regular executable"):
            sign.sign(link, self.reports)
        self.assertEqual(self.calls, [])


if __name__ == "__main__":
    unittest.main()
