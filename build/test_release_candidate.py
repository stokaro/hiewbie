import hashlib
from pathlib import Path
import re
import tempfile
import unittest

import release_candidate as candidate

COMMIT = "0123456789abcdef0123456789abcdef01234567"
REPOSITORY = "owner/hiewbie"
WORKFLOWS = candidate.ROOT / ".github/workflows"


def run(number, **changes):
    return {
        "id": number, "head_sha": COMMIT, "event": "push", "status": "completed",
        "conclusion": "success", "head_repository": {"full_name": REPOSITORY}, **changes,
    }


def job(name, conclusion="success", status="completed"):
    return {"name": name, "conclusion": conclusion, "status": status}


class RunSelectionTests(unittest.TestCase):
    def select(self, runs, jobs, workflow="rust.yml"):
        def fetch(path):
            if "/workflows/" in path:
                self.assertIn(f"/workflows/{workflow}/runs?head_sha={COMMIT}", path)
                return {"workflow_runs": runs}
            found = jobs[int(re.search(r"/runs/(\d+)/jobs", path)[1])]
            return found if isinstance(found, dict) else {"jobs": found, "total_count": len(found)}

        return candidate.select_run(REPOSITORY, workflow, COMMIT, fetch)

    def test_the_newest_complete_run_is_selected(self):
        runs = [run(1), run(3, conclusion="cancelled"), run(2, event="workflow_dispatch")]
        jobs = {1: [job("Native")], 2: [job("Native"), job("Signed macOS candidates", "skipped")]}
        self.assertEqual(self.select(runs, jobs), 2)

    def test_a_job_that_did_not_pass_is_missing_evidence(self):
        for outcome in ("skipped", "cancelled", "failure", "neutral", "timed_out"):
            with self.subTest(outcome=outcome), self.assertRaisesRegex(SystemExit, f"Native: {outcome}"):
                self.select([run(1)], {1: [job("Matrix"), job("Native", outcome)]})
        with self.assertRaisesRegex(SystemExit, "Native: in_progress"):
            self.select([run(1)], {1: [job("Native", None, "in_progress")]})

    def test_the_signing_job_may_be_skipped_only_in_the_rust_workflow(self):
        skipped = {1: [job("Native"), job("Signed macOS candidates", "skipped")]}
        self.assertEqual(self.select([run(1)], skipped), 1)
        with self.assertRaisesRegex(SystemExit, "Signed macOS candidates: skipped"):
            self.select([run(1)], skipped, "web.yml")

    def test_an_unfinished_or_empty_run_is_refused(self):
        with self.assertRaisesRegex(SystemExit, "run 1 is in_progress"):
            self.select([run(1, status="in_progress", conclusion=None)], {})
        with self.assertRaisesRegex(SystemExit, "incomplete list of jobs"):
            self.select([run(1)], {1: []})
        with self.assertRaisesRegex(SystemExit, "incomplete list of jobs"):
            self.select([run(1)], {1: {"jobs": [job("Native")], "total_count": 101}})

    def test_other_code_does_not_count(self):
        for change in ({"event": "pull_request"}, {"head_sha": "f" * 40}, {"head_repository": None},
                       {"head_repository": {"full_name": "fork/hiewbie"}}):
            with self.subTest(change=change), self.assertRaisesRegex(SystemExit, "has no run"):
                self.select([run(1, **change)], {1: [job("Native")]})


class AssemblyTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.downloads = self.root / "downloads"
        self.out = self.root / "candidate"
        self.version = candidate.workspace_version()
        self.targets = candidate.manifest()
        self.expected = {"SHA256SUMS"}
        for target in self.targets["targets"]:
            name = target["artifact_template"].replace("{version}", self.version)
            self.expected.add(name)
            if target["runtime"]["system"] == "browser":
                directory = f"hiewbie-browser-{COMMIT}"
                self.write(directory, "hiewbie-web.zip", "browser")
                self.write(directory, "browser-current.json", "current")
                self.write(directory, "browser-minimum.json", "minimum")
                continue
            directory, record = candidate.sources(target, COMMIT)
            self.write(directory, record, f'evidence {target["triple"]}')
            asset = "hiewbie.exe" if target["runtime"]["system"] == "windows" else name
            self.write(directory, asset, target["triple"])
            for helper in target["build"].get("helpers", []):
                self.write(directory, helper["file"], f'helper {target["triple"]}')
            if target["runtime"].get("hardware_replay"):
                self.write(f'hardware-replay-{target["triple"]}', "hardware-replay.json",
                           f'replay {target["triple"]}')
        for supplement in self.targets["supplemental_artifacts"]:
            name = supplement["artifact_template"].replace("{version}", self.version)
            self.expected.add(name)
            self.write("hiewbie-universal-macos", name, "universal")
            for triple in supplement["inputs"]:
                self.write(f"universal-runtime-{triple}", "runtime.json", f"universal {triple}")

    def write(self, directory, name, text):
        path = self.downloads / directory / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def assemble(self):
        def package(target, executable, commit, evidence, archive, helpers):
            self.assertEqual(commit, COMMIT)
            self.assertEqual(Path(evidence).read_text(), f"evidence {target}")
            target_row = next(row for row in self.targets["targets"] if row["triple"] == target)
            self.assertEqual([Path(helper).read_text() for helper in helpers],
                             [f"helper {target}"] * len(target_row["build"].get("helpers", [])))
            Path(archive).write_text(f"package of {Path(executable).read_text()}")

        candidate.assemble(COMMIT, self.downloads, self.out, package)

    def test_every_required_asset_and_record_gets_its_name(self):
        self.assemble()
        assets = self.out / "assets"
        self.assertEqual({path.name for path in assets.iterdir()}, self.expected)
        sums = dict(reversed(line.split("  ")) for line in (assets / "SHA256SUMS").read_text().splitlines())
        self.assertEqual(set(sums), self.expected - {"SHA256SUMS"})
        for name, digest in sums.items():
            self.assertEqual(hashlib.sha256((assets / name).read_bytes()).hexdigest(), digest)
        evidence = self.out / "evidence"
        for target in self.targets["targets"]:
            triple = target["triple"]
            if target["runtime"]["system"] == "browser":
                continue
            self.assertEqual((evidence / f"{triple}.json").read_text(), f"evidence {triple}")
            if target["runtime"]["system"] == "windows":
                name = target["artifact_template"].replace("{version}", self.version)
                self.assertEqual((assets / name).read_text(), f"package of {triple}")
        replays = {path.name for path in (evidence / "hardware-replay").iterdir()}
        self.assertEqual(replays, {"aarch64-unknown-linux-gnu.json"})
        self.assertEqual((evidence / "hardware-replay" / "aarch64-unknown-linux-gnu.json").read_text(),
                         "replay aarch64-unknown-linux-gnu")
        self.assertEqual((evidence / "browser-minimum.json").read_text(), "minimum")
        for triple in self.targets["supplemental_artifacts"][0]["inputs"]:
            self.assertEqual(
                (evidence / "universal-apple-darwin" / f"{triple}.json").read_text(), f"universal {triple}",
            )

    def test_a_missing_file_or_a_link_stops_the_assembly(self):
        record = self.downloads / f"hiewbie-riscv-{COMMIT}" / "runtime-verified.json"
        content = record.read_text()
        record.unlink()
        with self.assertRaisesRegex(SystemExit, "lacks .*riscv.*runtime-verified.json"):
            self.assemble()
        (self.root / "elsewhere").write_text(content)
        record.symlink_to(self.root / "elsewhere")
        self.out = self.root / "second"
        with self.assertRaisesRegex(SystemExit, "lacks .*runtime-verified.json"):
            self.assemble()

    def test_an_emulated_linux_arm64_minimum_needs_its_hardware_replay(self):
        (self.downloads / "hardware-replay-aarch64-unknown-linux-gnu" / "hardware-replay.json").unlink()
        with self.assertRaisesRegex(SystemExit, "lacks .*hardware-replay-aarch64-unknown-linux-gnu"):
            self.assemble()

    def test_a_windows_archive_needs_its_helper(self):
        for target in ("x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"):
            with self.subTest(target=target):
                self.out = self.root / f"candidate-{target}"
                path = self.downloads / f"hiewbie-windows-{target}" / "hiewbie-hem-host.exe"
                path.unlink()
                with self.assertRaisesRegex(SystemExit, "lacks .*hiewbie-hem-host.exe"):
                    self.assemble()
                path.write_text(f"helper {target}")

    def test_an_existing_output_is_not_reused(self):
        self.out.mkdir()
        with self.assertRaises(FileExistsError):
            self.assemble()


class WorkflowTests(unittest.TestCase):
    """The artifact names are the interface between the workflows."""

    def test_the_producers_upload_the_names_that_the_assembler_reads(self):
        for workflow, name in [
            ("web.yml", "hiewbie-browser-${{ github.sha }}"),
            ("riscv-release.yml", "hiewbie-riscv-${{ steps.qualify.outputs.commit }}"),
            ("freebsd-release.yml", "hiewbie-${{ matrix.target }}-${{ steps.qualify.outputs.commit }}"),
            ("linux-release.yml", "hiewbie-linux-${{ matrix.target }}"),
            ("linux-release.yml", "hardware-replay-${{ matrix.target }}"),
            ("macos-release.yml", "hiewbie-macos-${{ matrix.target }}"),
            ("rust.yml", "native-conpty-${{ matrix.target }}"),
            ("release-candidate.yml", "hiewbie-windows-x86_64-pc-windows-msvc"),
        ]:
            with self.subTest(workflow=workflow, name=name):
                self.assertIn(f"name: {name}\n", (WORKFLOWS / workflow).read_text())

    def test_x64_guests_run_under_kvm_and_arm64_guests_stay_emulated(self):
        for workflow, x64, arm64 in [
            ("linux-release.yml", "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"),
            ("freebsd-release.yml", "x86_64-unknown-freebsd", "aarch64-unknown-freebsd"),
        ]:
            text = (WORKFLOWS / workflow).read_text()
            with self.subTest(workflow=workflow):
                self.assertIn(f"- target: {x64}\n            accel: kvm\n", text)
                self.assertIn(f"- target: {arm64}\n            accel: tcg\n", text)
                self.assertIn("devices=(--device /dev/kvm)", text)
                self.assertIn('--env "HIEWBIE_QEMU_ACCEL=$QEMU_ACCEL"', text)

    def test_the_hardware_replay_reaches_the_assembler(self):
        linux = (WORKFLOWS / "linux-release.yml").read_text()
        replays = [row for row in candidate.manifest()["targets"] if row["runtime"].get("hardware_replay")]
        for row in replays:
            with self.subTest(target=row["triple"]):
                self.assertIn(f'- target: {row["triple"]}\n            runner: '
                              f'{row["runtime"]["hardware_replay"]["runner"]}\n', linux)
        self.assertIn("pattern: '{hiewbie,universal-runtime,hardware-replay}-*'",
                      (WORKFLOWS / "release-candidate.yml").read_text())

    def test_the_windows_helper_travels_to_the_assembler(self):
        self.assertIn("Copy-Item -LiteralPath $built -Destination target/evidence/conpty",
                      (WORKFLOWS / "rust.yml").read_text())
        self.assertIn("$helper = Join-Path $source 'hiewbie-hem-host.exe'",
                      (WORKFLOWS / "release-candidate.yml").read_text())

    def test_every_gated_workflow_runs_on_main(self):
        for workflow in candidate.WORKFLOWS:
            with self.subTest(workflow=workflow):
                self.assertRegex((WORKFLOWS / workflow).read_text(), r"  push:\n    branches: \[main\]\n")

    def test_the_workflow_reads_only_selected_runs(self):
        text = (WORKFLOWS / "release-candidate.yml").read_text()
        outputs = set(re.findall(r"needs\.runs\.outputs\.(\w+)", text))
        self.assertTrue(outputs)
        self.assertLessEqual(outputs, set(candidate.WORKFLOWS.values()))
        self.assertEqual(outputs, set(re.findall(r"steps\.select\.outputs\.(\w+)", text)))
        self.assertEqual(text.count("tags: ['v*']"), 1)
        self.assertNotIn("tags:", (WORKFLOWS / "macos-release.yml").read_text())

    def test_single_artifacts_extract_into_the_assembler_input_directories(self):
        workflows = (WORKFLOWS / "release-candidate.yml").read_text()
        steps = re.split(r"^      - name: ", workflows, flags=re.MULTILINE)
        for output, artifact in [("web", "hiewbie-browser"), ("riscv", "hiewbie-riscv")]:
            with self.subTest(artifact=artifact):
                step, = [step for step in steps if f"run-id: ${{{{ needs.runs.outputs.{output} }}}}" in step]
                name = artifact + "-${{ github.sha }}"
                self.assertIn(f"          name: {name}\n", step)
                self.assertIn(f"          path: ${{{{ runner.temp }}}}/downloads/{name}\n", step)


if __name__ == "__main__":
    unittest.main()
