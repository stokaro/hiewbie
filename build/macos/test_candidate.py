"""Archive regressions independent of Apple tools and credentials."""

import errno
import hashlib
import io
import json
from pathlib import Path
import re
import tarfile
import tempfile
import unittest
from unittest import mock

import candidate
import check_extensions


REVISION = "0" * 40


def fake_apple_tools(inspection_status="complete"):
    """Model lipo, codesign and xtask inspect on fake Mach-O files.

    A fake universal file is JSON mapping architectures to slice text, and a
    signature is everything after "|sig:" in a slice.
    """
    def command(args, log=None):
        args = [str(value) for value in args]
        if args[0] == "lipo" and "-thin" in args:
            data = Path(args[1]).read_bytes()
            architecture = args[args.index("-thin") + 1]
            slices = json.loads(data) if data.startswith(b"{") else {architecture: data.decode()}
            Path(args[args.index("-output") + 1]).write_text(slices[architecture])
        elif args[:2] == ["codesign", "--remove-signature"]:
            path = Path(args[2])
            path.write_bytes(path.read_bytes().split(b"|sig:")[0])
        elif args[:3] == ["cargo", "xtask", "inspect"]:
            binary = Path(args[args.index("--artifact") + 1])
            return json.dumps({"status": inspection_status, "identity": {
                "target": args[args.index("--target") + 1],
                "source_commit": args[args.index("--commit") + 1],
                "sha256": candidate.digest(binary), "size": binary.stat().st_size,
            }})
        elif "--capabilities" in args:
            return json.dumps({"capabilities": [{
                "id": "extensions.hem", "status": "limited",
                "backend": {"name": "hiewbie-hem-portable-host"},
            }]})
        return ""
    return command


class CandidateTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.archive = self.root / "hiewbie-0.1.0-aarch64-apple-darwin.tar.gz"
        self.stem = self.archive.name.removesuffix(".tar.gz")
        # The replays model a hosted runner, which is a virtual machine.
        host = mock.patch.object(candidate, "host", return_value=("virtual-machine", "Apple M1 (Virtual)"))
        self.host = host.start()
        self.addCleanup(host.stop)

    def archive_with(self, entries):
        with tarfile.open(self.archive, "w:gz") as tar:
            for name, data, kind in entries:
                header = tarfile.TarInfo(name)
                header.type = kind
                header.mode = 0o755 if name.endswith((
                    "/hiewbie", "/hiewbie-hem-portable-host"
                )) else 0o644
                header.size = len(data)
                tar.addfile(header, io.BytesIO(data))

    def test_normal_archive_returns_bytes_and_mode(self):
        self.archive_with([(self.stem + "/hiewbie", b"signed", tarfile.REGTYPE)])
        self.assertEqual(candidate.archive_files(self.archive), {"hiewbie": (b"signed", 0o755)})

    def test_hxe_replay_only_runs_the_extracted_build(self):
        names = ("hiewbie", "hiewbie-hem-portable-host")
        for name in names:
            (self.root / name).write_bytes(name.encode())
        self.archive_with([(self.stem + "/" + name, name.encode(), tarfile.REGTYPE)
                           for name in names])

        def check_run(args):
            self.assertEqual(args[:2], ["sh", "build/extension-check.sh"])
            binary, modules = args[2:4]
            self.assertNotEqual(binary.parent, self.root)
            self.assertEqual(binary.read_bytes(), b"hiewbie")
            self.assertEqual((binary.parent / names[1]).read_bytes(), names[1].encode())
            self.assertTrue((modules / "zip-entries.hxe").is_file())
            return "checked"

        with mock.patch.object(candidate, "run", side_effect=check_run) as execute, mock.patch("builtins.print"):
            check_extensions.replay(self.archive, self.root)
            execute.assert_called_once()
            self.assertFalse(execute.call_args.args[0][2].exists())

        for name in names:
            with self.subTest(name=name), mock.patch.object(candidate, "run") as execute:
                (self.root / name).write_bytes(b"changed")
                with self.assertRaisesRegex(ValueError, "differs from the native build"):
                    check_extensions.replay(self.archive, self.root)
                execute.assert_not_called()
                (self.root / name).write_bytes(name.encode())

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
        helper = b"signed helper"
        (self.root / "hiewbie-hem-portable-host").write_bytes(helper)
        (self.root / "helper-signing").mkdir()
        (self.root / "helper-signing/signing.json").write_text(json.dumps({
            "notarization_status": "Accepted", "sha256": hashlib.sha256(helper).hexdigest(),
            "size": len(helper),
        }))
        changed = b"different executable"
        metadata = {"files": {
            "hiewbie": {"sha256": hashlib.sha256(changed).hexdigest(), "size": len(changed)},
            "hiewbie-hem-portable-host": {
                "sha256": hashlib.sha256(helper).hexdigest(), "size": len(helper)
            },
        }}
        self.archive_with([
            (self.stem + "/hiewbie", changed, tarfile.REGTYPE),
            (self.stem + "/hiewbie-hem-portable-host", helper, tarfile.REGTYPE),
            (self.stem + "/package.json", json.dumps(metadata).encode(), tarfile.REGTYPE),
        ])
        candidate.checksum(self.archive)
        with mock.patch.object(candidate, "require_native"), mock.patch.object(candidate, "run") as run:
            with self.assertRaisesRegex(ValueError, "differs from notarized bytes"):
                candidate.verify("aarch64-apple-darwin", self.root)
            run.assert_not_called()

    def make_signed_fixture(self, target, *, universal=False, tested_code=b"code"):
        binary = b"code|sig:universal" if universal else b"signed executable"
        helper = b"helper|sig:universal" if universal else b"signed helper"
        sha256 = hashlib.sha256(binary).hexdigest()
        helper_sha256 = hashlib.sha256(helper).hexdigest()
        (self.root / "hiewbie").write_bytes(binary)
        (self.root / "hiewbie-hem-portable-host").write_bytes(helper)
        (self.root / "signing").mkdir()
        (self.root / "helper-signing").mkdir()
        (self.root / "signing/signing.json").write_text(json.dumps({
            "notarization_status": "Accepted", "sha256": sha256, "size": len(binary),
        }))
        (self.root / "helper-signing/signing.json").write_text(json.dumps({
            "notarization_status": "Accepted", "sha256": helper_sha256, "size": len(helper),
        }))
        identity = {"target": target, "source_commit": REVISION, "sha256": sha256, "size": len(binary)}
        baseline = candidate.target_config(target)["runtime"]["id"]
        metadata = {"files": {
            "hiewbie": {"sha256": sha256, "size": len(binary), "mode": 0o755},
            "hiewbie-hem-portable-host": {
                "sha256": helper_sha256, "size": len(helper), "mode": 0o755
            },
        }}
        if universal:
            metadata.update({"kind": "macos-universal-signing-candidate", "source": {
                "commit": REVISION, "inputs": [{
                    "target": target, "source_commit": REVISION, "slice_sha256": sha256,
                    "unsigned_sha256": hashlib.sha256(tested_code).hexdigest(),
                    "helper_slice_sha256": helper_sha256,
                    "helper_unsigned_sha256": hashlib.sha256(b"helper").hexdigest(),
                }],
            }})
        else:
            metadata.update({"identity": identity, "baseline_id": baseline})
            (self.root / "inspected.json").write_text(json.dumps({
                "identity": identity, "state": "inspected", "inspection": {"baseline_id": baseline},
            }))
        self.archive_with([
            (self.stem + "/hiewbie", binary, tarfile.REGTYPE),
            (self.stem + "/hiewbie-hem-portable-host", helper, tarfile.REGTYPE),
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
                self.assertIn(
                    Path(args[1]).read_bytes(),
                    {b"signed executable", b"signed helper"},
                )
                architecture_checks.append(args[option + 1])
            if "--capabilities" in args:
                return json.dumps({"capabilities": [{
                    "id": "extensions.hem", "status": "limited",
                    "backend": {"name": "hiewbie-hem-portable-host"},
                }]})
            return ""

        with (mock.patch.object(candidate, "require_native"),
              mock.patch.object(candidate, "commit", return_value=REVISION),
              mock.patch.object(candidate, "run", side_effect=native_command)):
            candidate.verify(target, self.root)
        self.assertEqual(architecture_checks, ["arm64", "arm64"])
        report = json.loads((self.root / f"runtime-{target}/runtime.json").read_text())
        self.assertFalse(report["minimum_runtime_tested"])

    def test_minimum_run_requires_the_selected_release(self):
        target = "aarch64-apple-darwin"
        for version in ("", "11.0", "14.8.2", "16.0", "26.1", "150.1"):
            with (self.subTest(version=version), mock.patch.object(candidate, "require_native"),
                  mock.patch.object(candidate.platform, "mac_ver", return_value=(version, (), "arm64")),
                  mock.patch.object(candidate, "signed_identity") as signing):
                with self.assertRaisesRegex(ValueError, "requires macOS 15"):
                    candidate.verify(target, self.root, minimum_runtime=True)
                signing.assert_not_called()

    def test_minimum_report_preserves_the_architecture_package_identity(self):
        target = "aarch64-apple-darwin"
        identity = self.make_signed_fixture(target)

        def fail_pty(args, log=None):
            if args[0] == candidate.sys.executable:
                raise RuntimeError("failed PTY replay")
            if "--capabilities" in args:
                return json.dumps({"capabilities": [{
                    "id": "extensions.hem", "status": "limited",
                    "backend": {"name": "hiewbie-hem-portable-host"},
                }]})
            return ""

        with (mock.patch.object(candidate, "require_native"),
              mock.patch.object(candidate.platform, "mac_ver", return_value=("15.8.3", (), "arm64")),
              mock.patch.object(candidate, "commit", return_value=REVISION),
              mock.patch.object(candidate, "run") as native):
            native.side_effect = fail_pty
            with self.assertRaisesRegex(RuntimeError, "failed PTY replay"):
                candidate.verify(target, self.root, minimum_runtime=True)
            reports = self.root / f"runtime-{target}-minimum"
            self.assertFalse((reports / "runtime-verified.json").exists())
            native.side_effect = lambda args, log=None: (
                json.dumps({"capabilities": [{
                    "id": "extensions.hem", "status": "limited",
                    "backend": {"name": "hiewbie-hem-portable-host"},
                }]}) if "--capabilities" in args else ""
            )
            candidate.verify(target, self.root, minimum_runtime=True)
        summary = json.loads((reports / "runtime.json").read_text())
        self.assertTrue(summary["minimum_runtime_tested"])
        self.assertEqual(summary["sha256"], identity["sha256"])
        self.assertEqual(summary["archive_sha256"], candidate.digest(self.archive))
        self.assertEqual(summary["class"], "virtual-machine")
        self.assertEqual((reports / "host.txt").read_text(),
                         "class: virtual-machine\ncpu: Apple M1 (Virtual)\nmacos: 15.8.3\n")
        evidence = json.loads((reports / "runtime-verified.json").read_text())
        self.assertEqual(evidence["state"], "runtime-verified")
        self.assertEqual(evidence["runtime"]["identity"], identity)
        environment = evidence["runtime"]["environment"]
        self.assertEqual(environment["class"], "virtual-machine")
        self.assertEqual(environment["description"],
                         "macOS 15.8.3 on Apple M1 (Virtual), a virtual machine, at the selected 15.0 baseline")
        self.assertEqual(evidence["runtime"]["environment"]["versions"], {"os": "15.8.3"})
        self.assertTrue(evidence["runtime"]["minimum_runtime_tested"])
        self.assertIn("terminal-cleanup", evidence["runtime"]["checks"])

    def test_universal_readme_points_to_the_releases_and_names_the_commit(self):
        # The same immutable archive is tested first and can be published later.
        archive = self.root / "hiewbie-1.2.3-universal-apple-darwin.tar.gz"
        (self.root / "payload").mkdir()
        (self.root / "source.json").write_text(json.dumps({
            "version": "1.2.3", "artifact": archive.name, "commit": REVISION,
        }))
        for name in ("hiewbie", "hiewbie-hem-portable-host"):
            (self.root / name).write_bytes(name.encode())
        with (mock.patch.object(candidate, "commit", return_value=REVISION),
              mock.patch.object(candidate, "signed_identity", return_value={}),
              mock.patch.object(candidate, "check_signed_slices")):
            candidate.universal_package(self.root)
        files = candidate.archive_files(archive)
        readme = files["README.txt"][0]
        self.assertIn(b"Requires macOS 15 or later.", readme)
        self.assertIn(b"https://github.com/stokaro/hiewbie/releases\n", readme)
        self.assertIn(b"Source commit: " + REVISION.encode(), readme)
        self.assertIn(b"SHA256SUMS", readme)
        self.assertNotIn(b"remains unqualified", readme)
        metadata = json.loads(files["package.json"][0])
        self.assertFalse(metadata["minimum_runtime_verified"])
        self.assertEqual(metadata["files"]["README.txt"]["sha256"], hashlib.sha256(readme).hexdigest())

    def test_archive_job_allows_the_full_build_timeout_and_the_replay(self):
        workflow = (candidate.ROOT / ".github/workflows/rust.yml").read_text()
        job = re.search(r"^  macos_hxe:\n(.*?)(?=^  \w+:)", workflow, re.MULTILINE | re.DOTALL)[1]
        minutes, = re.findall(r"^    timeout-minutes: (\d+)$", job, re.MULTILINE)
        self.assertGreaterEqual(int(minutes) * 60, candidate.BUILD_SECONDS + 15 * 60)

    def test_universal_job_allows_the_full_pty_timeout_and_evidence_upload(self):
        workflow = (candidate.ROOT / ".github/workflows/macos-release.yml").read_text(encoding="utf-8")
        job = workflow.split("\n  verify-universal:\n", 1)[1]
        job = re.split(r"^  \S", job, maxsplit=1, flags=re.MULTILINE)[0]
        self.assertIn("candidate.py verify --minimum-runtime", job)
        minutes, = re.findall(r"^    timeout-minutes: (\d+)$", job, re.MULTILINE)
        with mock.patch.object(candidate.subprocess, "run") as process:
            process.return_value.returncode = 0
            candidate.run(["python3", "-u", "scripts/pty_smoke.py", "--binary", "hiewbie"])
        # Leave time for checkout, signature checks and uploading the slice's report.
        self.assertGreaterEqual(int(minutes) * 60, process.call_args.kwargs["timeout"] + 5 * 60)

    def test_universal_minimum_report_keeps_the_executed_architecture(self):
        target = "x86_64-apple-darwin"
        self.make_signed_fixture(target, universal=True)
        with (mock.patch.object(candidate, "require_native"),
              mock.patch.object(candidate.platform, "mac_ver", return_value=("15.7.9", (), "x86_64")),
              mock.patch.object(candidate, "commit", return_value=REVISION),
              mock.patch.object(candidate, "run", side_effect=fake_apple_tools())):
            candidate.verify(target, self.root, minimum_runtime=True)
        reports = self.root / f"runtime-{target}-minimum"
        self.assertFalse((reports / "runtime-verified.json").exists())
        summary = json.loads((reports / "runtime.json").read_text())
        self.assertTrue(summary["minimum_runtime_tested"])
        self.assertEqual(summary["target"], target)
        self.assertEqual(summary["class"], "virtual-machine")
        self.assertEqual(summary["archive_sha256"], candidate.digest(self.archive))

    def test_universal_verifier_requires_the_native_slice_of_the_tested_input(self):
        target = "x86_64-apple-darwin"
        self.make_signed_fixture(target, universal=True, tested_code=b"other code")
        tools = fake_apple_tools()
        executed = []

        def command(args, log=None):
            executed.append(str(args[0]))
            return tools(args, log)

        with (mock.patch.object(candidate, "require_native"),
              mock.patch.object(candidate, "commit", return_value=REVISION),
              mock.patch.object(candidate, "run", side_effect=command)):
            with self.assertRaisesRegex(ValueError, "slice does not match its tested input"):
                candidate.verify(target, self.root)
        self.assertEqual(executed, ["lipo", "codesign"])

    def test_unsigned_universal_slices_must_be_the_tested_inputs(self):
        inputs = {"aarch64-apple-darwin": "arm code|sig:a", "x86_64-apple-darwin": "x86 code|sig:x"}
        binaries = []
        for target, data in inputs.items():
            binaries.append(self.root / target)
            binaries[-1].write_text(data)
        universal = self.root / "hiewbie"
        universal.write_text(json.dumps({"arm64": inputs["aarch64-apple-darwin"],
                                         "x86_64": inputs["x86_64-apple-darwin"]}))
        provenance = [{"target": target} for target in inputs]
        with mock.patch.object(candidate, "run", side_effect=fake_apple_tools()):
            candidate.record_input_slices(universal, provenance, binaries, "unsigned_sha256")
            self.assertEqual([item["unsigned_sha256"] for item in provenance],
                             [hashlib.sha256(b"arm code").hexdigest(), hashlib.sha256(b"x86 code").hexdigest()])
            universal.write_text(json.dumps({"arm64": inputs["aarch64-apple-darwin"], "x86_64": "rebuilt"}))
            with self.assertRaisesRegex(ValueError, "x86_64-apple-darwin slice differs"):
                candidate.record_input_slices(
                    universal, provenance, binaries, "unsigned_sha256"
                )

    def test_signed_universal_slices_match_inputs_without_signatures_and_pass_inspection(self):
        universal = self.root / "hiewbie"
        universal.write_text(json.dumps({"arm64": "arm code|sig:u", "x86_64": "x86 code|sig:u"}))
        source = {"commit": REVISION, "inputs": [
            {"target": "aarch64-apple-darwin", "unsigned_sha256": hashlib.sha256(b"arm code").hexdigest()},
            {"target": "x86_64-apple-darwin", "unsigned_sha256": hashlib.sha256(b"x86 code").hexdigest()},
        ]}
        with mock.patch.object(candidate, "run", side_effect=fake_apple_tools()):
            candidate.check_signed_slices(
                universal, source, self.root / "slices",
                unsigned_key="unsigned_sha256", slice_key="slice_sha256",
                inspection_key="slice_inspection", report_prefix=""
            )
        self.assertEqual([item["slice_sha256"] for item in source["inputs"]],
                         [hashlib.sha256(b"arm code|sig:u").hexdigest(), hashlib.sha256(b"x86 code|sig:u").hexdigest()])
        report = json.loads((self.root / "slices/x86_64-apple-darwin-inspection.json").read_text())
        self.assertEqual(report["identity"]["target"], "x86_64-apple-darwin")
        for tools, changed, message in [
            (fake_apple_tools(), "x86 rebuilt|sig:u", "does not match its tested input"),
            (fake_apple_tools("mismatch"), "x86 code|sig:u", "did not pass inspection"),
        ]:
            with self.subTest(message=message):
                universal.write_text(json.dumps({"arm64": "arm code|sig:u", "x86_64": changed}))
                with (tempfile.TemporaryDirectory() as reports,
                      mock.patch.object(candidate, "run", side_effect=tools)):
                    with self.assertRaisesRegex(ValueError, message):
                        candidate.check_signed_slices(
                            universal, source, Path(reports) / "slices",
                            unsigned_key="unsigned_sha256", slice_key="slice_sha256",
                            inspection_key="slice_inspection", report_prefix=""
                        )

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


class HostTests(unittest.TestCase):
    """kern.hv_vmm_present decides the class; the kernel must define it."""

    def probe(self, flags):
        def flag(name, meaning):
            return flags[name]
        with (mock.patch.object(candidate, "sysctl_flag", side_effect=flag),
              mock.patch.object(candidate, "cpu_name", return_value="Apple M1 (Virtual)")):
            return candidate.host()

    def test_a_hypervisor_makes_a_virtual_machine_and_bare_metal_is_native(self):
        self.assertEqual(self.probe({b"kern.hv_vmm_present": True}),
                         ("virtual-machine", "Apple M1 (Virtual)"))
        self.assertEqual(self.probe({b"kern.hv_vmm_present": False}), ("native", "Apple M1 (Virtual)"))

    def test_an_unknown_hypervisor_state_is_refused(self):
        with self.assertRaisesRegex(ValueError, "does not report whether it runs under a hypervisor"):
            self.probe({b"kern.hv_vmm_present": None})

    @unittest.skipUnless(candidate.platform.system() == "Darwin", "reads this Mac's kernel")
    def test_this_mac_reports_a_class_and_a_cpu(self):
        runtime_class, cpu = candidate.host()
        self.assertIn(runtime_class, {"native", "virtual-machine"})
        self.assertTrue(cpu)


if __name__ == "__main__":
    unittest.main()
