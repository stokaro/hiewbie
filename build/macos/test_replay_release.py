"""Use generated archives and simulated Apple tools, without signing credentials."""

import hashlib
import io
import json
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest import mock

import candidate
import replay_release
from test_candidate import fake_apple_tools


COMMIT = "a" * 40
ARM = "aarch64-apple-darwin"
INTEL = "x86_64-apple-darwin"
EDITOR = replay_release.EDITOR
HELPER = replay_release.HELPER


def sha(data):
    return hashlib.sha256(data).hexdigest()


class ReplayTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.assets = self.root / "assets"
        self.evidence = self.root / "evidence"
        self.checkout = self.root / "source"
        self.out = self.root / "report"
        self.assets.mkdir()
        self.evidence.mkdir()
        self.checkout.mkdir()
        self.tools = fake_apple_tools()
        self.actions = []
        self.after_verify = None
        self.fail_on = None
        self.machine = self.patch(candidate.platform, "machine", "arm64")
        self.patch(candidate.platform, "system", "Darwin")
        self.patch(candidate.platform, "mac_ver", ("27.2.1", (), "arm64"))
        self.patch(candidate, "host", ("native", "Apple Silicon"))
        self.patch(candidate, "run", "").side_effect = self.command
        self.prepare()

    def patch(self, obj, name, result):
        patch = mock.patch.object(obj, name, return_value=result)
        self.addCleanup(patch.stop)
        return patch.start()

    def prepare(self, target=ARM):
        self.target = target
        self.machine.return_value = candidate.NATIVE_ARCHITECTURES[target]
        self.thin = {}
        self.universal = {}
        self.item = {"target": target, "source_commit": COMMIT}
        self.package = {"source": {"commit": COMMIT, "version": "0.1.0", "inputs": [self.item]}}
        for name, prefix in ((EDITOR, ""), (HELPER, "helper_")):
            self.thin[name] = (name + "|sig:thin").encode()
            parts = {cpu: name + "|sig:" + cpu for cpu in ("arm64", "x86_64")}
            self.universal[name] = data = json.dumps(parts).encode()
            self.item[prefix + "sha256"] = sha(self.thin[name])
            self.item[prefix + "slice_sha256"] = sha(parts[self.machine.return_value].encode())
            self.item[prefix + "slice_inspection"] = "complete"
            # Another host can produce different bytes when removing a signature.
            self.item[prefix + "unsigned_sha256"] = sha(b"signing host " + name.encode())
            self.package[prefix + "signing"] = {
                "notarization_status": "Accepted", "sha256": sha(data), "size": len(data),
            }

    def archive(self, name, files, verified, *, mode=0o755):
        path = self.assets / (name + ".tar.gz")
        with tarfile.open(path, "w:gz") as tar:
            for member, data in files.items():
                entry = tarfile.TarInfo(name + "/" + member)
                entry.mode = 0o644 if member == "package.json" else mode
                entry.size = len(data)
                tar.addfile(entry, io.BytesIO(data))
        verified["executable_sha256"] = sha(files[EDITOR])
        return {"name": path.name, "size": path.stat().st_size,
                "sha256": candidate.digest(path), "verified": verified}

    def release(self, **kwargs):
        self.universal["package.json"] = json.dumps(self.package).encode()
        thin = self.archive("tested", self.thin, {"kind": "native", "target": self.target})
        universal = self.archive("universal", self.universal, {"kind": "universal"}, **kwargs)
        self.report = {"commit": COMMIT, "version": "0.1.0", "assets": [thin, universal]}

    def command(self, args, log=None, *, cwd=candidate.ROOT):
        if args[:2] == ["git", "rev-parse"]:
            self.assertEqual(cwd, self.checkout)
            return COMMIT
        if args[:3] == ["cargo", "xtask", "verify-release"]:
            self.assertEqual(cwd, self.checkout)
            self.assertEqual(args[3:], ["--commit", COMMIT, "--assets", self.assets,
                                        "--evidence", self.evidence])
            if self.after_verify:
                self.after_verify()
            return json.dumps(self.report)
        self.actions.append(args)
        if self.fail_on and self.fail_on(args):
            raise RuntimeError("command failed")
        return self.tools(args, log)

    def replay(self):
        replay_release.replay(self.target, self.assets, self.evidence, self.out,
                              checkout=self.checkout)

    def rejected(self, message):
        self.actions.clear()
        with self.assertRaisesRegex((ValueError, RuntimeError), message):
            self.replay()
        self.assertFalse(any("--help" in args for args in self.actions))
        self.assertFalse((self.out / "supplemental.json").exists())

    def test_runs_both_native_architectures_using_the_candidate_checkout(self):
        self.patch(candidate, "under_rosetta", False)
        for target in (INTEL, ARM):
            with self.subTest(target=target):
                self.actions.clear()
                self.out = self.root / target
                self.prepare(target)
                self.release()
                self.replay()
                result = json.loads((self.out / "supplemental.json").read_text())
                self.assertEqual(result["target"], target)
                self.assertEqual(result["same_host_comparison"], "passed")
                self.assertEqual(result["class"], "native")
                self.assertEqual(result["macos_version"], "27.2.1")
                self.assertFalse(result["minimum_runtime_tested"])
                self.assertFalse((self.out / "runtime.json").exists())
                self.assertEqual(result["thin_archive_sha256"], self.report["assets"][0]["sha256"])
                self.assertEqual(result["archive_sha256"], self.report["assets"][1]["sha256"])
                self.assertEqual(result["sha256"], sha(self.universal[EDITOR]))
                self.assertEqual(result["helper_sha256"], sha(self.universal[HELPER]))
                before = self.actions[:next(i for i, a in enumerate(self.actions) if "--help" in a)]
                verified = {a[-1].name for a in before if a[:3] == ["codesign", "--verify", "--strict"]}
                self.assertEqual(verified, {EDITOR, HELPER, "tested-" + EDITOR, "tested-" + HELPER})
                self.assertEqual(sum("-verify_arch" in a for a in before), 2)
                self.assertIn(self.checkout / "scripts/pty_smoke.py", self.actions[-1])
                self.assertEqual(self.actions[-1][-1].name, EDITOR)

    def test_release_verification_must_succeed_before_any_apple_commands(self):
        def fail():
            raise RuntimeError("release rejected")
        self.after_verify = fail
        self.rejected("release rejected")
        self.assertFalse(self.actions)

    def test_rosetta_cannot_replay_an_intel_slice(self):
        self.prepare(INTEL)
        self.patch(candidate, "under_rosetta", True)
        self.rejected("Rosetta")

    def test_another_cpu_cannot_supply_native_results(self):
        self.machine.return_value = "x86_64"
        self.rejected("native macOS runner")

    def test_input_directories_cannot_receive_supplemental_evidence(self):
        for path in (self.assets, self.evidence):
            self.out = path / "extra"
            self.rejected("outside the release inputs")

    def test_rejects_another_source_commit(self):
        self.release()
        self.report["commit"] = "c" * 40
        self.rejected("another commit")
        self.item["source_commit"] = "d" * 40
        self.release()
        self.rejected("different commit or version")

    def test_changed_archive_after_gate_is_rejected(self):
        self.release()
        self.after_verify = lambda: (self.assets / "tested.tar.gz").write_bytes(b"other")
        self.rejected("differs from the verified release")

    def test_same_size_replacement_fails_before_extraction(self):
        self.release()
        path = self.assets / "tested.tar.gz"
        self.after_verify = lambda: path.write_bytes(b"a" * path.stat().st_size)
        with mock.patch.object(candidate, "archive_files") as extract:
            self.rejected("differs from the verified release")
            extract.assert_not_called()

    def test_duplicate_selected_input_cannot_choose_a_slice(self):
        self.package["source"]["inputs"].append(self.item.copy())
        self.release()
        self.rejected("Expected one")

    def test_wrong_modes_are_rejected(self):
        self.release(mode=0o644)
        self.rejected("incorrect mode")

    def test_identity_failures_precede_execution(self):
        for prefix in ("", "helper_"):
            for key, reason in (("sha256", "input for"), ("slice_sha256", "signed slice"),
                                ("slice_inspection", "inspection"), ("unsigned_sha256", "digest")):
                with self.subTest(field=prefix + key):
                    self.out = self.root / (prefix + key)
                    self.prepare()
                    self.item[prefix + key] = "invalid"
                    self.release()
                    self.rejected(reason)

    def test_signed_inputs_require_an_accepted_notarization_and_the_original_bytes(self):
        for field in ("signing", "helper_signing"):
            for key, value in (("notarization_status", "Invalid"), ("sha256", "0" * 64), ("size", 3)):
                with self.subTest(field=field, key=key):
                    self.out = self.root / (field + key)
                    self.prepare()
                    self.package[field][key] = value
                    self.release()
                    self.rejected("notarized program")

    def test_correct_signed_identities_do_not_replace_full_same_host_comparison(self):
        for name, prefix in ((EDITOR, ""), (HELPER, "helper_")):
            self.out = self.root / (name + "-changed")
            self.prepare()
            self.thin[name] = (name + "-extra|sig:thin").encode()
            self.item[prefix + "sha256"] = sha(self.thin[name])
            self.release()
            self.rejected("slice differs from the tested")

    def test_strict_helper_signature_failure_precedes_execution(self):
        self.release()
        self.fail_on = lambda a: a[0] == "codesign" and "--verify" in a and a[-1].name == HELPER
        self.rejected("command failed")

    def test_failed_pty_cannot_leave_a_passing_report(self):
        self.release()
        self.fail_on = lambda a: "--binary" in a
        with self.assertRaisesRegex(RuntimeError, "command failed"):
            self.replay()
        self.assertFalse((self.out / "supplemental.json").exists())

    def test_helper_must_be_the_same_after_replay(self):
        self.release()

        def change_helper(args):
            if "--binary" in args:
                args[-1].with_name(HELPER).write_bytes(b"changed")
            return False

        self.fail_on = change_helper
        with self.assertRaisesRegex(ValueError, "program changed during replay"):
            self.replay()
        self.assertFalse((self.out / "supplemental.json").exists())

    def test_archive_must_remain_unchanged_through_replay(self):
        self.release()

        def change_archive(args):
            if "--binary" in args:
                (self.assets / "universal.tar.gz").write_bytes(b"other")
            return False

        self.fail_on = change_archive
        with self.assertRaisesRegex(ValueError, "changed during replay"):
            self.replay()
        self.assertFalse((self.out / "supplemental.json").exists())
