"""One source identity for downloadable and hosted development browser builds."""

import os
import pathlib
import re
import subprocess
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[1]


def source_identity(*, require_commit: bool = False) -> dict:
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
    injected = os.environ.get("WORKERS_CI_COMMIT_SHA")
    if injected and injected != commit:
        raise ValueError("Cloudflare's source SHA does not match the checked-out commit.")
    branch = os.environ.get("WORKERS_CI_BRANCH")
    if not branch and commit is not None:
        branch = subprocess.check_output(
            ["git", "branch", "--show-current"], cwd=ROOT, text=True,
        ).strip() or "detached"
    toolchain = tomllib.loads((ROOT / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
    repository = "https://github.com/stokaro/hiewbie"
    return {
        "channel": "development",
        "production_branch": "main",
        "branch": branch or "local",
        "commit": commit,
        "source_url": f"{repository}/commit/{commit}" if commit else repository,
        "rust_toolchain": toolchain,
    }
