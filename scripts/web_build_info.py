"""One source identity for downloadable and hosted development browser builds."""

import os
import pathlib
import re
import subprocess
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[1]


def _verify_cloudflare_source(commit: str | None, injected: str, branch: str | None) -> None:
    if re.fullmatch(r"[0-9a-fA-F]{40}", injected):
        if injected != commit:
            raise ValueError("Cloudflare's source SHA does not match the checked-out commit.")
        return
    # Manual Workers Builds can supply the branch name in the commit variable.
    # Resolve only validated, explicit branch refs; never accept arbitrary revspecs.
    if commit is None or injected != branch:
        raise ValueError("Cloudflare's source SHA does not match the declared branch or checkout.")
    validation = subprocess.run(
        ["git", "check-ref-format", f"refs/heads/{branch}"], cwd=ROOT,
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    if validation.returncode:
        raise ValueError("Cloudflare's source branch is not a valid Git branch reference.")
    found = False
    for prefix in ("refs/remotes/origin/", "refs/heads/"):
        result = subprocess.run(
            ["git", "rev-parse", "--verify", "--quiet", "--end-of-options", prefix + branch],
            cwd=ROOT, text=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        )
        if result.returncode == 1:
            continue
        if result.returncode or result.stdout.strip() != commit:
            raise ValueError("Cloudflare's source branch does not match the checked-out commit.")
        found = True
    if not found:
        raise ValueError("Cloudflare's source branch has no explicit local or origin reference.")


def source_identity(*, require_commit: bool = False, channel: str = "development") -> dict:
    if channel not in {"development", "release-candidate"}:
        raise ValueError(f"Unsupported browser build channel: {channel}")
    try:
        commit = subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True, stderr=subprocess.DEVNULL,
        ).strip()
    except (subprocess.CalledProcessError, FileNotFoundError):
        commit = None
    if commit is not None and not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("The browser build needs a complete Git commit SHA.")
    if require_commit and commit is None:
        raise ValueError("A hosted browser build requires an identified Git checkout.")
    if channel == "release-candidate" and commit is not None:
        dirty = subprocess.check_output(
            ["git", "status", "--porcelain", "--untracked-files=normal"],
            cwd=ROOT,
            text=True,
        )
        if dirty:
            raise ValueError(
                "A browser release candidate requires a clean identified checkout."
            )
    injected = os.environ.get("WORKERS_CI_COMMIT_SHA")
    branch = os.environ.get("WORKERS_CI_BRANCH")
    if injected:
        _verify_cloudflare_source(commit, injected, branch)
    if not branch and commit is not None:
        branch = subprocess.check_output(
            ["git", "branch", "--show-current"], cwd=ROOT, text=True,
        ).strip() or "detached"
    toolchain = tomllib.loads((ROOT / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
    repository = "https://github.com/stokaro/hiewbie"
    return {
        "channel": channel,
        "production_branch": "main",
        "branch": branch or "local",
        "commit": commit,
        "source_url": f"{repository}/commit/{commit}" if commit else repository,
        "rust_toolchain": toolchain,
    }
