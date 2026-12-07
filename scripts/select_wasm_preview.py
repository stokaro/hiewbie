#!/usr/bin/env python3
"""Select an exact tested pull-request head for a privileged WASM preview."""

from __future__ import annotations

import json
import os
import pathlib
import re
import sys
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass


COMMIT = re.compile(r"[0-9a-f]{40}")
REPOSITORY = re.compile(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+")
CONTROL = re.compile(r"[\x00-\x1f\x7f]")


@dataclass(frozen=True)
class Preview:
    eligible: bool
    reason: str
    branch: str = ""
    commit: str = ""


def required_environment(name: str) -> str:
    value = os.environ.get(name, "")
    if not value:
        raise ValueError(f"missing required environment variable {name}")
    if CONTROL.search(value):
        raise ValueError(f"invalid control character in {name}")
    return value


def select_preview(
    pull_request: object,
    *,
    repository: str,
    tested_commit: str,
    browser_gate_succeeded: bool,
) -> Preview:
    if not isinstance(pull_request, dict):
        raise ValueError("GitHub returned an invalid pull request")
    state = pull_request.get("state")
    base = pull_request.get("base")
    head = pull_request.get("head")
    labels = pull_request.get("labels")
    if (
        not isinstance(base, dict)
        or not isinstance(head, dict)
        or not isinstance(labels, list)
    ):
        raise ValueError("GitHub omitted required pull-request fields")

    head_repository = head.get("repo")
    if not browser_gate_succeeded:
        return Preview(False, "packaged Chromium editor gate did not succeed")
    if state != "open":
        return Preview(False, "pull request is not open")
    if base.get("ref") != "main":
        return Preview(False, "pull request does not target main")
    if (
        not isinstance(head_repository, dict)
        or head_repository.get("full_name") != repository
    ):
        return Preview(False, "pull request comes from a fork or deleted repository")
    if head.get("sha") != tested_commit:
        return Preview(False, "pull-request head changed after the browser test")
    if not any(
        isinstance(label, dict) and label.get("name") == "wasm-deploy"
        for label in labels
    ):
        return Preview(False, "pull request does not carry wasm-deploy")

    branch = head.get("ref")
    if (
        not isinstance(branch, str)
        or not branch
        or len(branch) > 255
        or CONTROL.search(branch)
    ):
        raise ValueError("GitHub returned an invalid head branch")
    return Preview(True, "exact tested labeled head", branch, tested_commit)


def github_request(endpoint: str, token: str) -> object:
    request = urllib.request.Request(
        endpoint,
        headers={
            "Accept": "application/vnd.github+json",
            "Authorization": f"Bearer {token}",
            "User-Agent": "hiewbie-wasm-preview/1",
            "X-GitHub-Api-Version": "2022-11-28",
        },
    )
    with urllib.request.urlopen(request, timeout=30) as response:
        return json.load(response)


def repository_endpoint(repository: str) -> str:
    owner, name = repository.split("/", 1)
    return (
        "https://api.github.com/repos/"
        f"{urllib.parse.quote(owner, safe='')}/{urllib.parse.quote(name, safe='')}"
    )


def fetch_pull_request(repository: str, number: int, token: str) -> object:
    return github_request(f"{repository_endpoint(repository)}/pulls/{number}", token)


def browser_gate_succeeded(repository: str, run_id: int, token: str) -> bool:
    payload = github_request(
        f"{repository_endpoint(repository)}/actions/runs/{run_id}/jobs?filter=latest",
        token,
    )
    if not isinstance(payload, dict) or not isinstance(payload.get("jobs"), list):
        raise ValueError("GitHub returned invalid workflow jobs")
    return any(
        isinstance(job, dict)
        and job.get("name") == "Packaged editor in Chromium"
        and job.get("conclusion") == "success"
        for job in payload["jobs"]
    )


def write_outputs(path: pathlib.Path, preview: Preview) -> None:
    fields = {
        "eligible": "true" if preview.eligible else "false",
        "reason": preview.reason,
        "branch": preview.branch,
        "commit": preview.commit,
    }
    if any(CONTROL.search(value) for value in fields.values()):
        raise ValueError("preview output contains a control character")
    with path.open("a", encoding="utf-8") as output:
        for name, value in fields.items():
            output.write(f"{name}={value}\n")


def main() -> int:
    try:
        repository = required_environment("HIEWBIE_REPOSITORY")
        tested_commit = required_environment("HIEWBIE_TESTED_COMMIT")
        run_id_text = required_environment("HIEWBIE_BROWSER_RUN_ID")
        number_text = required_environment("HIEWBIE_PR_NUMBER")
        token = required_environment("GITHUB_TOKEN")
        output_path = pathlib.Path(required_environment("GITHUB_OUTPUT"))
        if not REPOSITORY.fullmatch(repository):
            raise ValueError("HIEWBIE_REPOSITORY must be owner/name")
        if not COMMIT.fullmatch(tested_commit):
            raise ValueError("HIEWBIE_TESTED_COMMIT must be a lowercase 40-character SHA-1")
        if (
            not run_id_text.isascii()
            or not run_id_text.isdecimal()
            or int(run_id_text) < 1
        ):
            raise ValueError("HIEWBIE_BROWSER_RUN_ID must be a positive integer")
        if (
            not number_text.isascii()
            or not number_text.isdecimal()
            or int(number_text) < 1
        ):
            raise ValueError("HIEWBIE_PR_NUMBER must be a positive integer")
        gate_succeeded = browser_gate_succeeded(repository, int(run_id_text), token)
        pull_request = fetch_pull_request(repository, int(number_text), token)
        preview = select_preview(
            pull_request,
            repository=repository,
            tested_commit=tested_commit,
            browser_gate_succeeded=gate_succeeded,
        )
        write_outputs(output_path, preview)
    except (OSError, ValueError, urllib.error.URLError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    print(f"WASM preview: {preview.reason}.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
