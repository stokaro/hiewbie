#!/usr/bin/env python3
"""Publish the exact release-candidate files, then check the public downloads."""

import argparse
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib

from replay_packages import check_archive_list, check_publication, missing_uploads, upload_inventory


ROOT = Path(__file__).resolve().parents[1]
REPO = "stokaro/hiewbie"


def gh(*args, output=subprocess.PIPE):
    return subprocess.run(
        ["gh", *args], stdout=output, stdin=subprocess.DEVNULL, check=True,
    ).stdout


def api(endpoint: str, *options):
    return json.loads(gh("api", f"repos/{REPO}/{endpoint}", *options))


def tag_commit(tag: str) -> str:
    """Resolve the tag itself even when a branch has the same name."""
    ref = api(f"git/ref/tags/{tag}")["object"]
    if ref["type"] == "tag":
        ref = api(f"git/tags/{ref['sha']}")["object"]
    if ref["type"] != "commit":
        raise SystemExit("The release tag must identify a commit.")
    return ref["sha"]


def check_file(handle, expected: tuple[int, str]) -> None:
    size, digest = expected
    if (type(size) is not int or size <= 0 or os.fstat(handle.fileno()).st_size != size
            or hashlib.file_digest(handle, "sha256").hexdigest() != digest):
        raise SystemExit("File differs from the verified release candidate.")


@dataclass(frozen=True)
class Candidate:
    tag: str
    commit: str
    assets: Path
    record: dict
    sums: bytes
    report_hash: str

    def check_directory(self, directory: Path) -> None:
        files = upload_inventory(self.record, self.sums)
        if directory.is_symlink() or {p.name for p in directory.iterdir()} != files.keys():
            raise SystemExit("Expected the complete release inventory.")
        for name, pair in files.items():
            path = directory / name
            if path.is_symlink() or not path.is_file():
                raise SystemExit(f"Expected a regular release file for {name}.")
            with path.open("rb") as handle:
                check_file(handle, pair)

    def check_tag(self) -> None:
        if tag_commit(self.tag) != self.commit:
            raise SystemExit("The remote release tag changed.")


def workspace_version() -> str:
    return tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]


def read_candidate(path: Path, report_hash: str) -> Candidate:
    """Read the candidate of a stable version tag."""
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    tag = "v" + workspace_version()
    if (os.environ["GITHUB_REPOSITORY"] != REPO or os.environ["GITHUB_EVENT_NAME"] != "push"
            or os.environ["GITHUB_REF"] != "refs/tags/" + tag or os.environ["GITHUB_SHA"] != commit
            or not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag)):
        raise SystemExit("Expected a stable version tag on the checked-out hiewbie commit.")
    return load_candidate(path, report_hash, commit, tag)


def load_candidate(path: Path, report_hash: str, commit: str, tag: str) -> Candidate:
    """Bind the downloaded artifact to the successful gate in the preceding job."""
    version = workspace_version()
    report = (path / "verification.json").read_bytes()
    if hashlib.sha256(report).hexdigest() != report_hash:
        raise SystemExit("Verification report differs from the gate output.")
    record = json.loads(report)
    if record.get("commit") != commit or record.get("version") != version:
        raise SystemExit("Candidate commit or version differs from the checkout.")
    assets = path / "assets"
    sums = (assets / "SHA256SUMS").read_bytes()
    manifest = json.loads((ROOT / "build/targets.json").read_bytes())
    check_archive_list(manifest, version, record.get("assets"), sums.decode("ascii"))
    for row in record["assets"]:
        if not re.fullmatch(r"hiewbie-[a-z0-9._-]+\.(zip|tar\.gz)", row["name"]):
            raise SystemExit("Invalid release archive name.")
    candidate = Candidate(tag, commit, assets, record, sums, report_hash)
    candidate.check_directory(assets)
    return candidate


def find_release(tag: str):
    # The public tag endpoint omits drafts. An API error must stop the job.
    pages = api("releases?per_page=100", "--paginate", "--slurp")
    matches = [r for page in pages for r in page if r["tag_name"] == tag]
    if len(matches) > 1:
        raise SystemExit("Multiple releases have the same tag.")
    return matches[0] if matches else None


def draft_assets(release: dict, candidate: Candidate, notes: str) -> set[str]:
    body = release.get("body")
    if (release.get("tag_name") != candidate.tag or release.get("target_commitish") != candidate.commit
            or release.get("draft") is not True or release.get("prerelease") is not False
            or release["author"]["login"] != "github-actions[bot]"
            or not isinstance(body, str) or body.replace("\r\n", "\n").strip() != notes
            or release.get("name") != f"hiewbie {candidate.tag}"):
        raise SystemExit("Refusing to modify an unrelated or edited draft.")
    return missing_uploads(release.get("assets"), candidate.record, candidate.sums)


def publish(candidate: Candidate) -> None:
    """Resume only an identical draft. Never replace or delete an uploaded file."""
    tag = candidate.tag
    highlights = ROOT / "docs" / "releases" / f"{tag[1:]}.md"
    summary = highlights.read_text(encoding="utf-8").strip() if highlights.is_file() else ""
    notes = (summary + "\n\n" if summary else "") + (
        f"Built from [{candidate.commit[:8]}](https://github.com/{REPO}/commit/{candidate.commit}). "
        "Check each archive against SHA256SUMS. Keep the native editor and helper together."
        f"\n\n<!-- hiewbie verification: {candidate.report_hash} -->"
    )
    candidate.check_tag()
    release = find_release(tag)
    if release is None:
        gh("release", "create", tag, "--repo", REPO, "--draft", "--verify-tag", "--target",
           candidate.commit, "--title", f"hiewbie {tag}", "--notes", notes)
        release = find_release(tag)
        if release is None:
            raise SystemExit("Cannot find the new draft.")
    if release.get("draft") is False:
        check_publication(release, candidate.commit, candidate.record, candidate.sums)
        print(f"Release {tag} already matches. Checking its downloads again.")
        return

    draft_id = release["id"]
    endpoint = f"releases/{draft_id}"
    missing = draft_assets(release, candidate, notes)
    if missing:
        candidate.check_tag()
        gh("release", "upload", tag, "--repo", REPO, *(str(candidate.assets / n) for n in sorted(missing)))
    release = api(endpoint)
    if release["id"] != draft_id or draft_assets(release, candidate, notes):
        raise SystemExit("The original draft is missing release assets.")
    expected = upload_inventory(candidate.record, candidate.sums)
    for asset in release["assets"]:
        with tempfile.TemporaryFile() as output:
            gh("api", f"repos/{REPO}/releases/assets/{asset['id']}",
               "-H", "Accept: application/octet-stream", output=output)
            output.seek(0)
            check_file(output, expected[asset["name"]])

    # The download can take minutes. Recheck both the draft and the tag.
    current = api(endpoint)
    if current["id"] != draft_id or draft_assets(current, candidate, notes) or {
        a["id"]: a["name"] for a in current["assets"]
    } != {a["id"]: a["name"] for a in release["assets"]}:
        raise SystemExit("Draft assets changed during verification.")
    candidate.check_tag()
    published = api(endpoint, "--method", "PATCH", "-F", "draft=false")
    check_publication(published, tag_commit(tag), candidate.record, candidate.sums)
    print(f"Published {published['html_url']}")


def download(candidate: Candidate, output: Path) -> None:
    """Run on a separate read-only runner before repeating the release gate."""
    candidate.check_tag()
    output.mkdir()
    gh("release", "download", candidate.tag, "--repo", REPO, "--dir", str(output))
    candidate.check_directory(output)
    release = api(f"releases/tags/{candidate.tag}")
    check_publication(release, tag_commit(candidate.tag), candidate.record, candidate.sums)
    print(f"Verified the published files for {candidate.tag} at {candidate.commit}.")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("publish", "download"))
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    candidate = read_candidate(args.candidate, os.environ["VERIFICATION_SHA256"])
    if args.action == "publish":
        publish(candidate)
    elif args.output is None:
        parser.error("download requires --output")
    else:
        download(candidate, args.output)


if __name__ == "__main__":
    main()
