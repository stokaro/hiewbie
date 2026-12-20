#!/usr/bin/env python3
"""Find the tested artifacts of one commit and lay them out for verify-release.

`runs` selects a green run of every workflow that main needs and refuses a run
with a job that did not pass. `windows` packages the promoted Windows inputs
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


def open_jobs(workflow, jobs):
    """Jobs of a run that do not count as passed."""
    problems = [
        f'{job["name"]}: {job["conclusion"] or job["status"]}'
        for job in jobs
        if job["conclusion"] != "success"
        and not (job["conclusion"] == "skipped" and (workflow, job["name"]) in NOT_REQUIRED)
    ]
    if workflow == TERMINALS:
        for name, replay in TERMINAL_REPLAYS.items():
            matches = [job for job in jobs if job["name"] == name]
            if len(matches) != 1:
                problems.append(f"{name}: expected one job, got {len(matches)}")
                continue
            matched = matches[0]
            steps = [step for step in matched.get("steps", []) if step["name"] == replay]
            if (matched["status"] != "completed" or len(steps) != 1 or steps[0]["status"] != "completed"
                    or steps[0]["conclusion"] != "success"):
                problems.append(f"{name}: missing or incomplete replay")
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="operation", required=True)
    runs = commands.add_parser("runs")
    runs.add_argument("--repository", required=True)
    runs.add_argument("--commit", required=True)
    for operation in ("windows", "assemble"):
        layout = commands.add_parser(operation)
        layout.add_argument("--downloads", type=Path, required=True)
        layout.add_argument("--out", type=Path, required=True)
        layout.add_argument("--commit", required=True)
    args = parser.parse_args()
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
