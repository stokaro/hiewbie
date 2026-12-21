import hashlib
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest
from unittest import mock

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


def green_jobs(workflow):
    return [dict(job(name), steps=[job(s) for s in checks])
            for name, checks in candidate.required_checks(workflow).items()]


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
        jobs = {1: green_jobs("rust.yml"), 2: green_jobs("rust.yml") + [job("Signed macOS candidates", "skipped")]}
        self.assertEqual(self.select(runs, jobs), 2)

    def test_a_job_that_did_not_pass_is_missing_evidence(self):
        for outcome in ("skipped", "cancelled", "failure", "neutral", "timed_out"):
            with self.subTest(outcome=outcome), self.assertRaisesRegex(SystemExit, f"Native: {outcome}"):
                self.select([run(1)], {1: [job("Matrix"), job("Native", outcome)]})
        with self.assertRaisesRegex(SystemExit, "Native: in_progress"):
            self.select([run(1)], {1: [job("Native", None, "in_progress")]})

    def test_the_signing_job_may_be_skipped_only_in_the_rust_workflow(self):
        skipped = {1: green_jobs("rust.yml") + [job("Signed macOS candidates", "skipped")]}
        self.assertEqual(self.select([run(1)], skipped), 1)
        with self.assertRaisesRegex(SystemExit, "Signed macOS candidates: skipped"):
            self.select([run(1)], skipped, "web.yml")
        for state, result in (("completed", "failure"), ("in_progress", "skipped")):
            with self.subTest(state=state), self.assertRaisesRegex(SystemExit, "Signed macOS candidates"):
                self.select([run(1)], {1: green_jobs("rust.yml") + [job("Signed macOS candidates", result, state)]})

    def test_unknown_required_strategies_cannot_reduce_the_matrix(self):
        target = next(t for t in candidate.manifest()["targets"] if t["required"])
        target["ci"]["mode"] = "unassigned"
        with self.assertRaisesRegex(SystemExit, "No qualifying Rust job"):
            candidate.rust_checks([target])
        target["required"] = False
        self.assertEqual(list(candidate.rust_checks([target])), ["Read required target strategies"])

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

    def test_a_green_campaign_cannot_replace_the_portable_corpus_or_a_restart_guest(self):
        fuzz = "fuzz.yml"
        restart = "restart-durability.yml"
        campaign = dict(job("Bounded libFuzzer with AddressSanitizer"), steps=[
            job("Check campaign failure and deadline handling"), job("Run the bounded campaign"),
        ])
        guests = [
            dict(job(f"Cut power to {guest} at each save boundary"),
                 steps=[job("Test the shared power-cut driver"), job("Run each save boundary across two power cuts")])
            for guest in ("an ext4 guest", "an XFS guest", "a Btrfs guest")
        ]
        with self.assertRaisesRegex(SystemExit, "portable corpus"):
            self.select([run(1)], {1: [campaign]}, fuzz)
        with self.assertRaisesRegex(SystemExit, "Btrfs"):
            self.select([run(1)], {1: guests[:-1]}, restart)
        guests[-1]["steps"][-1]["conclusion"] = "skipped"
        with self.assertRaisesRegex(SystemExit, "Btrfs"):
            self.select([run(1)], {1: guests}, restart)

    def test_each_producer_needs_its_own_jobs_and_successful_checks(self):
        for workflow in candidate.WORKFLOWS:
            jobs = green_jobs(workflow)
            self.assertTrue(jobs, workflow)
            self.assertFalse(candidate.open_jobs(workflow, jobs + [job("Extra successful check")]))
            for index, required in enumerate(jobs):
                name = required["name"]
                rest = jobs[:index] + jobs[index + 1:]
                steps = required["steps"]
                self.assertTrue(steps, name)
                for bad in ([], [required, required], [dict(required, status="in_progress")],
                            [dict(required, steps=None)], [dict(required, steps=[job("Setup")])]):
                    with self.subTest(workflow=workflow, name=name):
                        self.assertTrue(candidate.open_jobs(workflow, rest + bad))
                for step in steps:
                    others = [s for s in steps if s != step]
                    for changes in ([], [step, step], [dict(step, status="in_progress")],
                                    [dict(step, conclusion="skipped")], [dict(step, conclusion="failure")]):
                        with self.subTest(workflow=workflow, name=name, step=step["name"], changes=changes):
                            bad = dict(required, steps=others + changes)
                            self.assertTrue(candidate.open_jobs(workflow, rest + [bad]))

    def test_the_target_manifest_selects_the_rust_and_freebsd_legs(self):
        jobs = candidate.required_checks("rust.yml")
        bsd = candidate.required_checks("freebsd-release.yml")
        self.assertIn("Packaged HEM originals · aarch64-pc-windows-msvc", jobs)
        self.assertIn("Read required target strategies", jobs)
        self.assertIn("Check the F11 example inventory and its recorded workflows",
                      jobs["Native · x86_64-unknown-linux-gnu"])
        for target in candidate.manifest()["targets"]:
            if not target["required"]:
                continue
            triple = target["triple"]
            if target["ci"]["mode"] == "native":
                checks = jobs[f"Native · {triple}"]
                self.assertIn("Check formatting, Clippy, and workspace tests", checks)
                if target["ci"]["pty"]:
                    self.assertIn("Exercise Unix terminal editing and cleanup", checks)
                else:
                    self.assertIn("Exercise native Windows prompts and lifecycle in ConPTY", checks)
            else:
                self.assertIn(f"Compile only · {triple} · {target['build']['package']}", jobs)
            if triple.endswith("-apple-darwin"):
                self.assertIn(f"Portable HEM qualification · {triple}", jobs)
                self.assertIn(f"HXE archive · {triple}", jobs)
            if triple.endswith("-unknown-freebsd"):
                minimum = target["runtime"]["minimum_versions"]["os"]
                self.assertIn(f"Qualify {triple} archive in FreeBSD {minimum}", bsd)

    def test_terminal_jobs_must_replay_each_application_on_both_architectures(self):
        workflow = "terminal-applications.yml"
        matrix = [
            ("Terminal.app and iTerm2", ("x86_64", "arm64"), "Replay the editor in each application"),
            ("Kitty", ("x86_64", "aarch64"), "Replay the editor in Kitty"),
            ("SSH and tmux", ("x86_64", "aarch64"),
             "Check P0 edits, resize and terminal restoration over all three transports"),
            ("Windows Terminal", ("x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"),
             "Replay the editor in Windows Terminal"),
        ]
        jobs = [
            dict(job(f"{name} · {arch}"), steps=[job("Build"), job(replay)])
            for name, architectures, replay in matrix for arch in architectures
        ]
        self.assertIn(workflow, candidate.WORKFLOWS)
        self.assertEqual(self.select([run(1, event="workflow_dispatch")], {1: jobs}, workflow), 1)
        for missing in jobs:
            others = [j for j in jobs if j != missing]
            replay = missing["steps"][-1]
            for replacement in [
                [], [missing, missing], [others[0]], [dict(missing, conclusion="skipped")],
                [dict(missing, status="in_progress")],
                [dict(missing, steps=[job("Build")])],
                [dict(missing, steps=[dict(replay, conclusion="skipped")])],
                [dict(missing, steps=[dict(replay, status="in_progress")])],
                [dict(missing, steps=[replay, replay])],
            ]:
                with self.subTest(name=missing["name"], replacement=replacement):
                    with self.assertRaisesRegex(SystemExit, "did not pass"):
                        self.select([run(1)], {1: others + replacement}, workflow)
        self.assertEqual(self.select([run(1), run(2)], {1: jobs, 2: jobs[:-1]}, workflow), 1)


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
            if target["runtime"]["system"] == "windows":
                self.write(f'windows-archive-{target["triple"]}', "archive-replay.json", target["triple"])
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

    def windows(self):
        def package(target, executable, commit, evidence, archive, helpers):
            self.assertEqual(commit, COMMIT)
            self.assertEqual(Path(evidence).read_text(), f"evidence {target}")
            target_row = next(row for row in self.targets["targets"] if row["triple"] == target)
            self.assertEqual([Path(helper).read_text() for helper in helpers],
                             [f"helper {target}"] * len(target_row["build"].get("helpers", [])))
            Path(archive).write_text(f"package of {Path(executable).read_text()}")

        candidate.windows(COMMIT, self.downloads, self.downloads / "windows-archive-zips", package)

    def assemble(self):
        if not (self.downloads / "windows-archive-zips").exists():
            self.windows()
        candidate.assemble(COMMIT, self.downloads, self.out)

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
                self.assertEqual((evidence / "windows-archive" / f"{triple}.json").read_text(), triple)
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
                path = self.downloads / f"hiewbie-windows-{target}" / "hiewbie-hem-host.exe"
                path.unlink()
                with self.assertRaisesRegex(SystemExit, "lacks .*hiewbie-hem-host.exe"):
                    self.windows()
                shutil.rmtree(self.downloads / "windows-archive-zips")
                path.write_text(f"helper {target}")

    def test_windows_assembly_copies_tested_bytes_and_requires_each_replay(self):
        self.windows()
        triple = "x86_64-pc-windows-msvc"
        source = self.downloads / f"hiewbie-windows-{triple}"
        (source / "hiewbie.exe").unlink()
        (source / "hiewbie-hem-host.exe").unlink()
        self.assemble()
        name = f"hiewbie-{self.version}-{triple}.zip"
        self.assertEqual((self.out / "assets" / name).read_text(), f"package of {triple}")
        for machine in ("aarch64", "x86_64"):
            self.out = self.root / machine
            report = self.downloads / f"windows-archive-{machine}-pc-windows-msvc" / "archive-replay.json"
            report.unlink()
            with self.assertRaisesRegex(SystemExit, f"lacks .*{machine}.*archive-replay.json"):
                self.assemble()
            report.write_text("restored")

    def test_a_missing_tested_zip_cannot_be_rebuilt_during_assembly(self):
        self.windows()
        triple = "aarch64-pc-windows-msvc"
        tested = self.downloads / "windows-archive-zips" / triple
        (tested / f"hiewbie-{self.version}-{triple}.zip").unlink()
        with self.assertRaisesRegex(SystemExit, "lacks .*aarch64-pc-windows-msvc.zip"):
            self.assemble()

    def test_an_existing_output_is_not_reused(self):
        self.out.mkdir()
        with self.assertRaises(FileExistsError):
            self.assemble()


class WindowsEngineTests(unittest.TestCase):
    def test_waits_for_a_windows_server_without_creating_containers(self):
        responses = [
            subprocess.CompletedProcess([], 1, "", "open //./pipe/docker_engine: file not found"),
            subprocess.TimeoutExpired("docker", 5),
            subprocess.CompletedProcess([], 0, "windows\r\n", ""),
        ]
        with mock.patch.object(subprocess, "run", side_effect=responses) as run_check:
            with mock.patch("time.sleep") as delay:
                candidate.wait_windows_engine("runner")
        self.assertEqual(delay.call_count, 2)
        self.assertEqual(run_check.call_count, 3)
        for call in run_check.call_args_list:
            self.assertEqual(call.args[0], ["docker", "--context", "runner", "version",
                                            "--format", "{{.Server.Os}}"])
            self.assertLessEqual(call.kwargs["timeout"], 5)

    def test_wrong_platform_stops_immediately(self):
        for os_name in ("linux", ""):
            with self.subTest(os=os_name), mock.patch.object(
                subprocess, "run", return_value=subprocess.CompletedProcess([], 0, os_name, "")
            ) as check:
                with self.assertRaisesRegex(SystemExit, "Windows"):
                    candidate.wait_windows_engine("runner")
                check.assert_called_once()

    def test_an_unavailable_server_stops_at_the_deadline(self):
        with mock.patch.object(subprocess, "run", return_value=subprocess.CompletedProcess(
            [], 1, "", "engine unavailable"
        )) as check, mock.patch("time.monotonic", side_effect=[0, 0, 60]), mock.patch("time.sleep") as delay:
            with self.assertRaisesRegex(SystemExit, "engine unavailable"):
                candidate.wait_windows_engine("runner")
        check.assert_called_once()
        delay.assert_not_called()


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
        self.assertIn("pattern: '{hiewbie,universal-runtime,hardware-replay,windows-archive}-*'",
                      (WORKFLOWS / "release-candidate.yml").read_text())

    def test_the_windows_helper_travels_to_the_assembler(self):
        self.assertIn("Copy-Item -LiteralPath $built -Destination target/evidence/conpty",
                      (WORKFLOWS / "rust.yml").read_text())
        self.assertIn("$helper = Join-Path $source 'hiewbie-hem-host.exe'",
                      (WORKFLOWS / "release-candidate.yml").read_text())

    def test_every_windows_target_replays_the_packaged_output_before_assembly(self):
        workflow = (WORKFLOWS / "release-candidate.yml").read_text()
        package, replay = workflow.split("\n  windows_replay:\n")
        replay, assemble = replay.split("\n  assemble:\n")
        self.assertIn("name: windows-archive-zips\n", package)
        self.assertIn("name: windows-archive-zips\n", replay)
        self.assertIn("name: windows-archive-${{ matrix.target }}\n", replay)
        self.assertIn("windows_replay", re.search(r"^    needs: .*", assemble, re.M)[0])
        targets = {row["triple"] for row in candidate.manifest()["targets"]
                   if row["required"] and row["runtime"]["system"] == "windows"}
        self.assertEqual(set(re.findall(r"^          - target: (\S+)$", replay, re.M)), targets)

    def test_both_17763_replays_require_the_windows_engine(self):
        workflow = (WORKFLOWS / "release-candidate.yml").read_text()
        minimum, archive = workflow.split("\n  windows_replay:\n")
        for step in (minimum.split("Replay the x64 executable on build 17763")[1],
                     archive.split("if ($x64) {")[-1]):
            self.assertEqual(step.count("wait-windows-engine"), 1)
            self.assertLess(step.index("wait-windows-engine"), step.index("docker create"))
            self.assertIn("if ($LASTEXITCODE -ne 0)", step.split("wait-windows-engine")[1].split("docker create")[0])

    def test_every_gated_workflow_runs_on_main(self):
        for workflow in candidate.WORKFLOWS:
            with self.subTest(workflow=workflow):
                self.assertRegex((WORKFLOWS / workflow).read_text(), r"  push:\n    branches: \[main\]\n")

    def test_terminal_gate_tracks_the_actual_job_and_step_names(self):
        terminal = (WORKFLOWS / candidate.TERMINALS).read_text()
        self.assertIn("  workflow_dispatch:\n", terminal)
        self.assertIn(f"      - '.github/workflows/{candidate.TERMINALS}'\n",
                      (WORKFLOWS / "release-candidate.yml").read_text())
        jobs = re.split(r"^  \w+:\n", terminal.partition("\njobs:\n")[2], flags=re.M)
        for name, replay in candidate.TERMINAL_REPLAYS.items():
            with self.subTest(name=name):
                title, machine = name.split(" · ")
                key = "target" if machine.endswith("-msvc") else "machine"
                label = f"name: {title} · ${{{{ matrix.{key} }}}}"
                matching = [job for job in jobs if label in job]
                self.assertEqual(len(matching), 1, label)
                self.assertIn(f"{key}: {machine}\n", matching[0])
                self.assertIn(f"- name: {replay}\n", matching[0])

    @staticmethod
    def job_names(workflow, block):
        """Expand only the names used on pushes and manual dispatches."""
        template = re.search(r"^    name: (.+)$", block, re.M)[1]
        if workflow == "rust.yml" and "${{ matrix.target }}" in template:
            return {
                template.replace("${{ matrix.target }}", row["triple"])
                .replace("${{ matrix.package }}", row["build"]["package"])
                for row in candidate.manifest()["targets"] if row["required"]
            }
        if match := re.search(r"\$\{\{ matrix\.(machine|target|guest) \}\}", template):
            entries = re.findall(rf"^ +(?:- )?{match[1]}: (.+)$", block, re.M)
            return {template.replace(match[0], entry) for entry in entries}
        tier = "${{ github.event_name == 'schedule' && 'Scheduled' || 'Fast' }}"
        return {template.replace(tier, "Fast")}

    def test_the_gate_tracks_qualification_steps_in_every_workflow(self):
        selector = (WORKFLOWS / "release-candidate.yml").read_text()
        for workflow in candidate.WORKFLOWS:
            source = (WORKFLOWS / workflow).read_text()
            self.assertIn(f"      - '.github/workflows/{workflow}'\n", selector)
            blocks = re.split(r"^  [\w-]+:\n", source.partition("\njobs:\n")[2], flags=re.M)[1:]
            jobs = [(self.job_names(workflow, block), block) for block in blocks]
            for name, checks in candidate.required_checks(workflow).items():
                with self.subTest(workflow=workflow, job=name):
                    matching = [block for names, block in jobs if name in names]
                    self.assertEqual(len(matching), 1, name)
                    for check in checks:
                        self.assertEqual(matching[0].count(f"- name: {check}\n"), 1, check)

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
