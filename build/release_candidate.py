#!/usr/bin/env python3
"""Find the tested artifacts of one commit and lay them out for verify-release.

`runs` selects a green run of every workflow that main needs and refuses a run
with a job that did not pass. `wait-windows-engine` checks the Windows
container service before each x64 replay. `windows` packages the promoted inputs
before the final ZIP replays. `assemble` copies the tested archives and their
evidence to the names that `cargo xtask verify-release` reads. The release
gate decides whether the candidate is complete.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time
import tomllib

ROOT = Path(__file__).resolve().parents[1]

TERMINALS = "terminal-applications.yml"
# One macOS job drives both applications. Each Linux transport job exercises
# tmux, SSH and SSH to tmux. A green build alone cannot replace the replay.
TERMINAL_REPLAYS = {
    "Terminal.app and iTerm2 · x86_64": "Replay the editor in each application",
    "Terminal.app and iTerm2 · arm64": "Replay the editor in each application",
}
for machine in ("x86_64", "aarch64"):
    TERMINAL_REPLAYS[f"Kitty · {machine}"] = "Replay the editor in Kitty"
    TERMINAL_REPLAYS[f"SSH and tmux · {machine}"] = (
        "Check P0 edits, resize and terminal restoration over all three transports"
    )
    TERMINAL_REPLAYS[f"Windows Terminal · {machine}-pc-windows-msvc"] = (
        "Replay the editor in Windows Terminal"
    )

# The value names the runs in the workflow outputs.
WORKFLOWS = {
    "rust.yml": "rust",
    "web.yml": "web",
    "riscv-release.yml": "riscv",
    "freebsd-release.yml": "freebsd",
    "fuzz.yml": "fuzz",
    "large-file-resources.yml": "large_files",
    "restart-durability.yml": "restart",
    TERMINALS: "terminals",
}
# A job that another workflow owns. Every other skipped job is missing evidence.
NOT_REQUIRED = {("rust.yml", "Signed macOS candidates")}
EVENTS = {"push", "workflow_dispatch"}


def manifest():
    return json.loads((ROOT / "build/targets.json").read_text())


def workspace_version():
    return tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]


def api(path):
    result = subprocess.run(
        ["gh", "api", path], check=True, stdin=subprocess.DEVNULL, capture_output=True, text=True,
    )
    return json.loads(result.stdout)


def rust_checks(targets):
    """Derive the native and compile-only job names from the build matrix."""
    jobs = {"Read required target strategies": ("Derive matrices from the manifest",)}
    for row in targets:
        if not row["required"]:
            continue
        triple = row["triple"]
        system = row["runtime"]["system"]
        cpu = row["runtime"]["machine"]
        mode = row["ci"]["mode"]
        if mode == "check":
            compile_checks = [
                "Check target compilation without linking or runtime claims",
                "Check both portable assembler candidates for the target",
            ]
            if system == "browser":
                compile_checks.extend((
                    "Link and run the standalone WebAssembly assembler probe",
                    "Rebuild the example analysis plugin and compare its bytes",
                    "Test the NES cartridge plugin",
                    "Rebuild the NES cartridge plugin and compare its bytes",
                ))
            else:
                compile_checks.append("Check the standalone HXE utility for native targets")
            jobs[f"Compile only · {triple} · {row['build']['package']}"] = tuple(compile_checks)
            continue
        if mode != "native":
            raise SystemExit(f"No qualifying Rust job for {triple} ({mode})")
        steps = [
            "Verify native compiler architecture",
            "Check formatting, Clippy, and workspace tests",
            "Run the text assembler evaluation",
            "Build and exercise the native command",
            "Inspect the exact native artifact and record compiled capabilities",
            "Run the example extensions",
            "Verify portable patch reconstruction and malformed inputs",
            "Verify native encoding generation and source notices",
            "Check the HIEW comparison plan against its record",
            "Check the paired HIEW oracle and settings inventory offline",
            "Check the HEM corpus manifest and commands offline",
            "Check the HEM corpus runner and its report offline",
            "Check the packaged Windows HEM replay offline",
        ]
        if row["ci"]["pty"]:
            steps.extend(("Test Unix PTY supervision and failure detection",
                          "Exercise Unix terminal editing and cleanup"))
        if system == "macos":
            jobs[f"HXE archive · {triple}"] = ("Test the macOS archive without signing or publishing",)
            jobs[f"Portable HEM qualification · {triple}"] = (
                "Verify native compiler architecture", "Replay every exact portable HEM qualification profile",
            )
            steps.append("Patch and reopen a disposable macOS disk image")
            if cpu == "aarch64":
                steps.extend(("Verify the native Rust selectors in the requirement replay",
                              "Inject native terminal and save failures", "Check current stable Rust warnings"))
        elif system == "windows":
            steps.extend(("Run HEM modules through the 32-bit helper",
                          "Exercise native Windows prompts and lifecycle in ConPTY",
                          "Package and exercise the extracted Windows archive"))
            if cpu == "aarch64":
                jobs[f"Packaged HEM originals · {triple}"] = (
                    "Exercise the packaged editor and helper in an isolated Windows VM",
                )
            if cpu == "x86_64":
                steps.append("Save a sparse Windows file beyond 4 GiB")
        elif system == "linux" and cpu == "x86_64":
            steps.extend(("Patch and reopen a disposable Linux loop device",
                          "Check the F11 example inventory and its recorded workflows",
                          "Scan a sparse PE file beyond 4 GiB",
                          "Replay structural history and save on a sparse Linux file beyond 4 GiB",
                          "Copy and move 16 MiB across 4 GiB through a Linux PTY",
                          "Inject native terminal and save failures"))
        jobs[f"Native · {triple}"] = tuple(steps)
    return jobs


def required_checks(workflow):
    """Require the checks that establish coverage even if a workflow stays green."""
    if workflow == "rust.yml":
        return rust_checks(manifest()["targets"])
    if workflow == "freebsd-release.yml":
        return {
            f"Qualify {t['triple']} archive in FreeBSD {t['runtime']['minimum_versions']['os']}":
                ("Test the bounded guest driver", "Build, package, and exercise the FreeBSD guest")
            for t in manifest()["targets"] if t["required"] and t["runtime"]["system"] == "freebsd"
        }
    if workflow == TERMINALS:
        return {name: (replay,) for name, replay in TERMINAL_REPLAYS.items()}
    return {
        "web.yml": {
            "Packaged editor in Chromium": (
                "Check the browser module and package the local site",
                "Replay Wasm extensions in the standard package without HEM",
                "Qualify the candidate on the runner browser",
                "Qualify the same candidate on Chrome 120",
                "Verify the online hosting package",
            ),
        },
        "riscv-release.yml": {
            "Qualify GNU archive in Ubuntu RISC-V": ("Build, package, and boot the minimum runtime",),
        },
        "fuzz.yml": {
            "Bounded libFuzzer with AddressSanitizer": (
                "Check campaign failure and deadline handling", "Run the bounded campaign",
            ),
            "Execute the portable corpus in WASM": ("Execute the corpus without host imports",),
        },
        "large-file-resources.yml": {
            # Only push and workflow_dispatch runs are eligible, never schedule.
            "Fast sparse and dense replay": (
                "Check the benchmark harness",
                "Build the native editor and record source-read budgets",
                "Enforce native latency, memory, sparse-save and cancellation budgets",
            ),
        },
        "restart-durability.yml": {
            f"Cut power to {guest} at each save boundary": (
                "Test the shared power-cut driver", "Run each save boundary across two power cuts",
            )
            for guest in ("an ext4 guest", "an XFS guest", "a Btrfs guest")
        },
    }[workflow]


def open_jobs(workflow, jobs):
    """Jobs of a run that do not count as passed."""
    problems = [
        f'{job["name"]}: {job["conclusion"] or job["status"]}'
        for job in jobs
        if job["status"] != "completed" or (
            job["conclusion"] != "success"
            and not (job["conclusion"] == "skipped" and (workflow, job["name"]) in NOT_REQUIRED)
        )
    ]
    for name, checks in required_checks(workflow).items():
        matches = [job for job in jobs if job["name"] == name]
        if len(matches) != 1:
            problems.append(f"{name}: expected one job, got {len(matches)}")
            continue
        steps = matches[0].get("steps") or []
        for check in checks:
            found = [step for step in steps if step["name"] == check]
            if len(found) != 1 or found[0]["status"] != "completed" or found[0]["conclusion"] != "success":
                problems.append(f"{name}: expected one successful step {check!r}")
    return sorted(problems)


def select_run(repository, workflow, commit, fetch=api):
    """The newest complete run of the repository's own code at this commit."""
    listing = fetch(
        f"repos/{repository}/actions/workflows/{workflow}/runs?head_sha={commit}&per_page=100"
    )["workflow_runs"]
    runs = [
        run for run in listing
        if run["head_sha"] == commit and run["event"] in EVENTS
        and (run.get("head_repository") or {}).get("full_name") == repository
    ]
    if not runs:
        raise SystemExit(f"{workflow} has no run on {commit}")
    problems = []
    for run in sorted(runs, key=lambda run: run["id"], reverse=True):
        if run["status"] != "completed" or run["conclusion"] != "success":
            problems.append(f'run {run["id"]} is {run["conclusion"] or run["status"]}')
            continue
        listing = fetch(f'repos/{repository}/actions/runs/{run["id"]}/jobs?per_page=100')
        jobs = listing["jobs"]
        if not jobs or listing["total_count"] != len(jobs):
            problems.append(f'run {run["id"]} has an incomplete list of jobs')
            continue
        failed = open_jobs(workflow, jobs)
        if not failed:
            return run["id"]
        problems.append(f'run {run["id"]} has {", ".join(failed)}')
    raise SystemExit(f"{workflow} did not pass on {commit}: {'; '.join(problems)}")


def sources(target, commit):
    """Artifact directory and evidence file for a native build."""
    triple = target["triple"]
    system = target["runtime"]["system"]
    if system == "macos":
        return f"hiewbie-macos-{triple}", f"runtime-{triple}-minimum/runtime-verified.json"
    if system == "windows":
        return f"hiewbie-windows-{triple}", "runtime-verified.json"
    if system == "freebsd":
        return f"hiewbie-{triple}-{commit}", "runtime-verified.json"
    if triple.startswith("riscv64gc-"):
        return f"hiewbie-riscv-{commit}", "runtime-verified.json"
    if system == "linux":
        return f"hiewbie-linux-{triple}", "runtime-verified.json"
    raise SystemExit(f"No workflow produces {triple}")


def copy(source, destination):
    if source.is_symlink() or not source.is_file():
        raise SystemExit(f"The candidate lacks {source}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)


def package(target, executable, commit, evidence, archive, helpers=()):
    options = [argument for helper in helpers for argument in ("--helper", helper)]
    subprocess.run(
        ["cargo", "xtask", "package", "--target", target, "--artifact", executable,
         "--commit", commit, "--evidence", evidence, "--archive", archive, *options],
        check=True, cwd=ROOT, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
    )


def windows(commit, downloads, out, repackage=package):
    """Build the final ZIPs once. Each minimum host extracts its own ZIP."""
    out.mkdir(parents=True)
    for row in manifest()["targets"]:
        if not row["required"] or row["runtime"]["system"] != "windows":
            continue
        triple = row["triple"]
        directory, record = sources(row, commit)
        source = downloads / directory
        destination = out / triple
        copy(source / record, destination / record)
        editor = source / "hiewbie.exe"
        helpers = [source / helper["file"] for helper in row["build"].get("helpers", [])]
        for path in (editor, *helpers):
            if path.is_symlink() or not path.is_file():
                raise SystemExit(f"The candidate lacks {path}")
        archive = destination / row["artifact_template"].replace("{version}", workspace_version())
        repackage(triple, editor, commit, destination / record, archive, helpers)


def assemble(commit, downloads, out):
    out.mkdir(parents=True)
    assets, evidence = out / "assets", out / "evidence"
    assets.mkdir()
    evidence.mkdir()
    targets = manifest()
    version = workspace_version()

    def name(row):
        return row["artifact_template"].replace("{version}", version)

    for target in (row for row in targets["targets"] if row["required"]):
        triple = target["triple"]
        if target["runtime"]["system"] == "browser":
            directory = downloads / f"hiewbie-browser-{commit}"
            copy(directory / "hiewbie-web.zip", assets / name(target))
            for report in ("browser-current.json", "browser-minimum.json"):
                copy(directory / report, evidence / report)
            continue
        directory, record = sources(target, commit)
        directory = downloads / directory
        copy(directory / record, evidence / f"{triple}.json")
        if target["runtime"]["system"] == "windows":
            directory = downloads / "windows-archive-zips" / triple
            copy(downloads / f"windows-archive-{triple}" / "archive-replay.json",
                 evidence / "windows-archive" / f"{triple}.json")
        copy(directory / name(target), assets / name(target))
        if target["runtime"].get("hardware_replay"):
            # The same run replays the archive on a hosted runner's own CPU.
            copy(downloads / f"hardware-replay-{triple}" / "hardware-replay.json",
                 evidence / "hardware-replay" / f"{triple}.json")
    for supplement in (row for row in targets["supplemental_artifacts"] if row["required"]):
        copy(downloads / "hiewbie-universal-macos" / name(supplement), assets / name(supplement))
        for triple in supplement["inputs"]:
            copy(downloads / f"universal-runtime-{triple}" / "runtime.json",
                 evidence / "universal-apple-darwin" / f"{triple}.json")
    (assets / "SHA256SUMS").write_text("".join(
        f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}\n"
        for path in sorted(assets.iterdir())
    ))


def wait_windows_engine(context):
    """The hosted runner can start a step before the Docker pipe is ready."""
    deadline = time.monotonic() + 60
    error = "no reply"
    while (remaining := deadline - time.monotonic()) > 0:
        try:
            result = subprocess.run(
                ["docker", "--context", context, "version", "--format", "{{.Server.Os}}"],
                stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=min(5, remaining),
            )
        except subprocess.TimeoutExpired:
            error = "Docker version request timed out"
        else:
            if result.returncode == 0:
                if result.stdout.strip() != "windows":
                    raise SystemExit("Expected a Windows Docker engine for the Hyper-V replay.")
                return
            error = result.stderr.strip() or f"Docker exited with {result.returncode}"
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            break
        print("Waiting for the Windows Docker engine.", flush=True)
        time.sleep(min(2, remaining))
    raise SystemExit(f"Windows Docker engine unavailable after 60 seconds: {error}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="operation", required=True)
    engine = commands.add_parser("wait-windows-engine")
    engine.add_argument("--context", required=True)
    runs = commands.add_parser("runs")
    runs.add_argument("--repository", required=True)
    runs.add_argument("--commit", required=True)
    for operation in ("windows", "assemble"):
        layout = commands.add_parser(operation)
        layout.add_argument("--downloads", type=Path, required=True)
        layout.add_argument("--out", type=Path, required=True)
        layout.add_argument("--commit", required=True)
    args = parser.parse_args()
    if args.operation == "wait-windows-engine":
        wait_windows_engine(args.context)
        return
    if args.operation != "runs":
        operation = windows if args.operation == "windows" else assemble
        operation(args.commit, args.downloads.resolve(), args.out.resolve())
        return
    selected = {
        output: select_run(args.repository, workflow, args.commit)
        for workflow, output in WORKFLOWS.items()
    }
    print(json.dumps(selected, indent=2))
    if path := os.environ.get("GITHUB_OUTPUT"):
        with open(path, "a") as output:
            for key, run in selected.items():
                output.write(f"{key}={run}\n")


if __name__ == "__main__":
    main()
