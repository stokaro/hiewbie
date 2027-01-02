#!/usr/bin/env python3
"""Keep the prerelease `nightly` at the newest commit of main that passed every check.

`start` runs on main. It selects the commit and starts the release candidate for
it on a branch, because a workflow can only start on a branch or a tag. Most changes
do not start the checks of the terminal applications, so `start` does that first
when nothing else is missing. `publish`
runs on that branch, after the candidate passed the gate of a release. It replaces
the files of the prerelease. A file has `nightly` in place of the version, so a link
to it stays valid. No version tag and no version release is touched.
"""

import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

import publish_release as release

sys.path.insert(0, str(release.ROOT / "build"))
import release_candidate  # noqa: E402

REPO = release.REPO
TAG = "nightly"
BRANCH = "nightly-build"
WORKFLOW = "nightly.yml"
WORKFLOW_FILES = ".github/workflows"
# How far back a commit can be when the newer ones have an incomplete set of checks.
COMMITS = 40
# The checks that run on main only after a change of the terminal. They take 45 minutes.
TERMINALS = release_candidate.TERMINALS
POLL_SECONDS, WAIT_SECONDS = 60, 90 * 60
# A new file has this in front of its name until the old one is gone.
STAGED = "new-"

SYSTEMS = {"macos": "macOS", "windows": "Windows", "linux": "GNU/Linux", "freebsd": "FreeBSD", "browser": "Browser"}
MACHINES = {"x86_64": "x64", "aarch64": "ARM64", "riscv64gc": "RISC-V 64"}
APPLE_MACHINES = {"x86_64": "Intel", "aarch64": "Apple silicon"}


def expect_run(ref: str) -> str:
    """The commit of this run, which has to be on `ref` of the repository itself."""
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=release.ROOT, text=True).strip()
    if (os.environ["GITHUB_REPOSITORY"] != REPO or os.environ["GITHUB_REF"] != ref
            or os.environ["GITHUB_SHA"] != commit):
        raise SystemExit(f"Expected a run on {ref} of {REPO}.")
    return commit


def workflow_tree(commit: str) -> str:
    """GitHub refuses a branch that brings other workflow files than main has."""
    return subprocess.check_output(
        ["git", "rev-parse", f"{commit}:{WORKFLOW_FILES}"], cwd=release.ROOT, text=True,
    ).strip()


def terminal_runs(commit: str) -> list[dict]:
    return release.api(f"actions/workflows/{TERMINALS}/runs?head_sha={commit}&per_page=100")["workflow_runs"]


def passed(commit: str) -> bool:
    """Whether every check passed, or only the one that `start` can add has no run."""
    for workflow in (*(name for name in release_candidate.WORKFLOWS if name != TERMINALS), TERMINALS):
        try:
            release_candidate.select_run(REPO, workflow, commit)
        except SystemExit as problem:
            print(f"{commit[:8]}: {problem}")
            # A run that failed or was canceled is not started again.
            return workflow == TERMINALS and not terminal_runs(commit)
    return True


def keep(reason: str) -> None:
    """Say on the page of the run that newer commits wait, because the run itself is green."""
    print(f"::warning title=The nightly build stays as it is::{reason}")


def select_commit(head: str, published: str | None) -> str | None:
    """The newest checked commit, or none when that one is published already."""
    commits = subprocess.check_output(
        ["git", "log", "--first-parent", "--format=%H", f"--max-count={COMMITS}", head],
        cwd=release.ROOT, text=True,
    ).split()
    workflows = workflow_tree(head)
    for commit in commits:
        if commit == head == published:
            print(f"{commit[:8]} is published, and main has nothing newer.")
            return None
        if commit == published:
            keep(f"{commit[:8]} is published, and no newer commit passed every check.")
            return None
        if workflow_tree(commit) != workflows:
            keep(f"No newer commit passed every check, and main has other workflow files than {commit[:8]}.")
            return None
        if passed(commit):
            return commit
    keep(f"None of the last {len(commits)} commits passed every check.")
    return None


def published_commit() -> str | None:
    return release.tag_commit(TAG) if release.find_release(TAG) else None


def check_terminals(commit: str) -> None:
    """Run the missing checks on the branch of the build and wait for them."""
    release.gh("workflow", "run", TERMINALS, "--repo", REPO, "--ref", BRANCH)
    print(f"Started {TERMINALS} on {commit}.", flush=True)
    deadline = time.monotonic() + WAIT_SECONDS
    while time.monotonic() < deadline:
        time.sleep(POLL_SECONDS)
        try:
            runs = terminal_runs(commit)
        except subprocess.CalledProcessError:
            # One lost answer does not end the wait.
            continue
        if runs and all(run["status"] == "completed" for run in runs):
            # This stops the build when the run is not green.
            release_candidate.select_run(REPO, TERMINALS, commit)
            return
    raise SystemExit(f"{TERMINALS} did not end on {commit} within {WAIT_SECONDS // 60} minutes.")


def start() -> None:
    commit = select_commit(expect_run("refs/heads/main"), published_commit())
    if commit is None:
        return
    branches = release.api(f"git/matching-refs/heads/{BRANCH}")
    ref = f"refs/heads/{BRANCH}"
    if any(row["ref"] == ref for row in branches):
        release.gh("api", "--method", "DELETE", f"repos/{REPO}/git/{ref}")
    release.gh("api", "--method", "POST", f"repos/{REPO}/git/refs", "-f", f"ref={ref}", "-f", f"sha={commit}")
    if not terminal_runs(commit):
        check_terminals(commit)
    release.gh("workflow", "run", WORKFLOW, "--repo", REPO, "--ref", BRANCH)
    print(f"Started the nightly build of {commit}.")


def public_name(name: str, version: str) -> str:
    prefix = f"hiewbie-{version}-"
    if not name.startswith(prefix):
        raise SystemExit(f"Unexpected archive name {name}.")
    return f"hiewbie-{TAG}-{name.removeprefix(prefix)}"


def rename_files(candidate: release.Candidate, version: str, output: Path) -> dict[str, tuple[int, str]]:
    """Copy the verified files to their public names, with a checksum list for them."""
    files = {}
    for row in candidate.record["assets"]:
        name = public_name(row["name"], version)
        shutil.copyfile(candidate.assets / row["name"], output / name)
        files[name] = (row["size"], row["sha256"])
    sums = "".join(f"{digest}  {name}\n" for name, (_, digest) in sorted(files.items())).encode()
    (output / "SHA256SUMS").write_bytes(sums)
    files["SHA256SUMS"] = (len(sums), hashlib.sha256(sums).hexdigest())
    for name, pair in files.items():
        with (output / name).open("rb") as handle:
            release.check_file(handle, pair)
    return files


def link(name: str, text: str) -> str:
    return f"[{text}](https://github.com/{REPO}/releases/download/{TAG}/{name})"


def notes(commit: str, date: str, version: str, files, manifest: dict) -> str:
    # The next workspace version can reach main before its release tag exists.
    stable = release.api("releases/latest")["tag_name"]
    if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", stable):
        raise SystemExit("Expected a stable version tag for the nightly comparison.")
    rows: dict[str, list[str]] = {}
    for target in manifest["targets"]:
        name = public_name(target["artifact_template"].replace("{version}", version), version)
        if name not in files:
            continue
        system, machine = target["runtime"]["system"], target["triple"].split("-")[0]
        machines = APPLE_MACHINES if system == "macos" else MACHINES
        text = "Web ZIP" if system == "browser" else machines[machine]
        rows.setdefault(SYSTEMS[system], []).append(link(name, text))
    for item in manifest["supplemental_artifacts"]:
        name = public_name(item["artifact_template"].replace("{version}", version), version)
        if name in files:
            rows.setdefault(SYSTEMS["macos"], []).append(link(name, "Universal"))
    table = "\n".join(f"| {system} | {' · '.join(links)} |" for system, links in rows.items())
    return (
        f"Built on {date} from [{commit[:8]}](https://github.com/{REPO}/commit/{commit}) of `main`. "
        f"See the [changes since {stable}](https://github.com/{REPO}/compare/{stable}...{commit}).\n\n"
        "This is the newest state of the program and not a release. It passed the same checks as a release. "
        "The files are replaced after a night with a new checked commit, and the links stay the same.\n\n"
        f"| System | Download |\n| --- | --- |\n{table}\n\n"
        f"Compare the SHA-256 digest of a file with its line in {link('SHA256SUMS', '`SHA256SUMS`')}. "
        "Keep the editor and its helper together. "
        f"`hiewbie --version` prints `hiewbie {version} ({commit[:10]})`. Copy this line into a "
        f"[bug report](https://github.com/{REPO}/issues)."
    )


def check_nightly(row: dict) -> None:
    if (row.get("tag_name") != TAG or row.get("draft") is not False or row.get("prerelease") is not True
            or row["author"]["login"] != "github-actions[bot]"):
        raise SystemExit("Refusing to change a release that this workflow did not make.")


def uploads(row: dict) -> dict[str, dict]:
    return {asset["name"]: asset for asset in row["assets"]}


def matches(asset: dict, pair: tuple[int, str]) -> bool:
    return asset.get("state") == "uploaded" and (asset.get("size"), asset.get("digest")) == (pair[0], f"sha256:{pair[1]}")


def delete_asset(asset: dict) -> None:
    release.gh("api", "--method", "DELETE", f"repos/{REPO}/releases/assets/{asset['id']}")


def replace_files(row: dict, files: dict[str, tuple[int, str]], directory: Path) -> None:
    """Upload every file under another name first, so each link is only gone for a moment."""
    endpoint = f"releases/{row['id']}"
    for name, asset in uploads(row).items():
        if name.startswith(STAGED):
            delete_asset(asset)
    with tempfile.TemporaryDirectory() as temporary:
        staged = Path(temporary)
        for name in files:
            shutil.copyfile(directory / name, staged / (STAGED + name))
        release.gh("release", "upload", TAG, "--repo", REPO, *(str(staged / (STAGED + name)) for name in sorted(files)))
    present = uploads(release.api(endpoint))
    for name, pair in files.items():
        if STAGED + name not in present or not matches(present[STAGED + name], pair):
            raise SystemExit(f"The upload of {name} differs from the verified file.")
    for name in sorted(files):
        if name in present:
            delete_asset(present[name])
        release.api(f"releases/assets/{present[STAGED + name]['id']}", "--method", "PATCH", "-f", f"name={name}")
    for name, asset in present.items():
        if name not in files and not name.startswith(STAGED):
            delete_asset(asset)


def publish(path: Path, date: str) -> None:
    commit = expect_run(f"refs/heads/{BRANCH}")
    candidate = release.load_candidate(path, os.environ["VERIFICATION_SHA256"], commit, TAG)
    version = candidate.record["version"]
    manifest = json.loads((release.ROOT / "build/targets.json").read_bytes())
    with tempfile.TemporaryDirectory() as temporary:
        directory = Path(temporary)
        files = rename_files(candidate, version, directory)
        title, body = f"Nightly build {date}", notes(commit, date, version, files, manifest)
        row = release.find_release(TAG)
        if row is None:
            release.gh("release", "create", TAG, "--repo", REPO, "--target", commit, "--prerelease", "--latest=false",
                       "--title", title, "--notes", body, *(str(directory / name) for name in sorted(files)))
        else:
            check_nightly(row)
            # Nothing has changed yet when GitHub refuses to move the tag.
            release.api(f"git/refs/tags/{TAG}", "--method", "PATCH", "-f", f"sha={commit}", "-F", "force=true")
            replace_files(row, files, directory)
            release.api(f"releases/{row['id']}", "--method", "PATCH", "-f", f"name={title}", "-f", f"body={body}",
                        "-F", "prerelease=true", "-f", "make_latest=false")
    row = release.find_release(TAG)
    if row is None:
        raise SystemExit("Cannot find the nightly build after its publication.")
    check_nightly(row)
    present = uploads(row)
    if present.keys() != files.keys() or not all(matches(present[name], pair) for name, pair in files.items()):
        raise SystemExit("The published files differ from the verified ones.")
    if release.tag_commit(TAG) != commit:
        raise SystemExit("The tag of the nightly build has another commit.")
    print(f"Published {row['html_url']} at {commit}.")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    commands.add_parser("start")
    command = commands.add_parser("publish")
    command.add_argument("candidate", type=Path)
    command.add_argument("--date", required=True)
    args = parser.parse_args()
    if args.action == "start":
        start()
    else:
        publish(args.candidate, args.date)


if __name__ == "__main__":
    main()
