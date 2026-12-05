"""Identity, policy, and exact-byte constraints for notarized test delivery."""

import copy
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

import notarized_delivery as delivery


class DeliveryTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.config = json.loads(delivery.CONFIG.read_text())["aarch64-apple-darwin"]
        self.apple = {"jobId": self.config["submission_id"], "status": "Accepted",
                      "ticketContents": [{"arch": "arm64", "cdhash": self.config["cdhash"],
                                           "digestAlgorithm": "SHA-256"}]}
        self.signature = (f"CDHash={self.config['cdhash']}\nTeamIdentifier={delivery.TEAM}\n"
                          "Authority=Developer ID Application: V-Media s.r.o.\n"
                          "flags=0x10000(runtime)\nTimestamp=verified\n")

    def test_existing_ticket_must_cover_actual_code_directory_and_architecture(self):
        delivery.signature_identity(self.signature, self.apple, "arm64", self.config)
        for field, value in [("arch", "x86_64"), ("cdhash", "0" * 40), ("digestAlgorithm", "SHA-1")]:
            apple = copy.deepcopy(self.apple)
            apple["ticketContents"][0][field] = value
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "does not cover"):
                delivery.signature_identity(self.signature, apple, "arm64", self.config)

    def test_policy_must_be_enabled_and_first_execution_precedes_ticket_checks(self):
        for enabled in [False, True]:
            events = []

            def command(args, log, **kwargs):
                events.append(tuple(str(x) for x in args))
                output = self.signature if args[0:2] == ["codesign", "--display"] else ""
                if args == ["spctl", "--status"]:
                    output = "assessments enabled" if enabled else "assessments disabled"
                if args[:3] == ["/usr/bin/xattr", "-p", "com.apple.quarantine"]:
                    output = "quarantine present\n"
                return subprocess.CompletedProcess(args, 0, output, "")

            def launch(*args):
                events.append(("terminal-execution",))
                return "hiewbie 0.1.0"

            binary = self.root / "hiewbie"
            binary.write_bytes(b"signed executable")
            with mock.patch.object(delivery.candidate, "require_native"), \
                    mock.patch.object(delivery, "command", side_effect=command), \
                    mock.patch.object(delivery, "terminal_launch", side_effect=launch):
                if enabled:
                    result = delivery.native_checks("aarch64-apple-darwin", binary, self.root,
                                                    self.apple, self.config)
                    first = events.index(("terminal-execution",))
                    for index, event in enumerate(events):
                        if "--check-notarization" in event or "--assess" in event:
                            self.assertLess(first, index)
                    self.assertTrue(result["quarantined_terminal_launch_passed"])
                    self.assertFalse(result["new_notarization_submission"])
                else:
                    with self.assertRaisesRegex(RuntimeError, "Gatekeeper assessments enabled"):
                        delivery.native_checks("aarch64-apple-darwin", binary, self.root,
                                               self.apple, self.config)
                    self.assertFalse(any(event[0] in {"xcrun", "terminal-execution"} for event in events))

    def test_repackaging_preserves_signed_bytes_and_every_notice(self):
        files = {"hiewbie": (b"exact signed bytes", 0o755), "README.txt": (b"README\n", 0o644),
                 "notices/a.txt": (b"complete original license", 0o644)}
        identity = {"target": "aarch64-apple-darwin", "source_commit": delivery.SOURCE_COMMIT,
                    "sha256": hashlib.sha256(files["hiewbie"][0]).hexdigest(),
                    "size": len(files["hiewbie"][0])}
        metadata = {"identity": identity, "build_inputs": {"notarization": "NotRequested"}, "files": {}}
        files["package.json"] = (json.dumps(metadata).encode(), 0o644)
        original = copy.deepcopy(files)
        archive = self.root / "hiewbie-0.1.0-notarized-aarch64-apple-darwin.tar.gz"
        final = delivery.make_archive(files, metadata, {"notarization_status": "NotRequested"}, {},
                                      self.apple, {"cdhash": self.config["cdhash"]}, archive)
        self.assertEqual(files, original)
        self.assertEqual(final["hiewbie"], original["hiewbie"])
        self.assertEqual(final["notices/a.txt"], original["notices/a.txt"])
        packed = delivery.validate_manifest(final)
        self.assertEqual(packed["identity"], identity)
        self.assertEqual(packed["build_inputs"]["notarization"], "Accepted")
        self.assertEqual(json.loads(final["ORIGINAL-SIGNED-TEST.json"][0])["notarization_status"], "NotRequested")


if __name__ == "__main__":
    unittest.main()
