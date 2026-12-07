#!/usr/bin/env python3
"""Trigger one exact Cloudflare Workers Build without executing target code."""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request


COMMIT = re.compile(r"[0-9a-f]{40}")
CONTROL = re.compile(r"[\x00-\x1f\x7f]")


def required_environment(name: str) -> str:
    value = os.environ.get(name, "")
    if not value:
        raise ValueError(f"missing required environment variable {name}")
    if CONTROL.search(value):
        raise ValueError(f"invalid control character in {name}")
    return value


def parse_arguments() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("--branch", required=True)
    parser.add_argument("--commit", required=True)
    return parser.parse_args()


def validate_target(branch: str, commit: str) -> None:
    if not branch or len(branch) > 255 or CONTROL.search(branch):
        raise ValueError("branch must be 1 through 255 printable characters")
    if not COMMIT.fullmatch(commit):
        raise ValueError("commit must be a lowercase 40-character SHA-1")


def trigger_build(branch: str, commit: str) -> str:
    validate_target(branch, commit)
    account = required_environment("CLOUDFLARE_ACCOUNT_ID")
    token = required_environment("CLOUDFLARE_API_TOKEN")
    trigger = required_environment("CLOUDFLARE_BUILD_TRIGGER_ID")
    endpoint = (
        "https://api.cloudflare.com/client/v4/accounts/"
        f"{urllib.parse.quote(account, safe='')}/builds/triggers/"
        f"{urllib.parse.quote(trigger, safe='')}/builds"
    )
    request = urllib.request.Request(
        endpoint,
        data=json.dumps(
            {"branch": branch, "commit_hash": commit}, separators=(",", ":")
        ).encode(),
        headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
            "User-Agent": "hiewbie-wasm-deploy/1",
        },
        method="POST",
    )
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            payload = json.load(response)
    except urllib.error.HTTPError as error:
        body = error.read().decode(errors="replace")[:2000]
        raise RuntimeError(f"Cloudflare build trigger returned HTTP {error.code}: {body}") from error
    if not isinstance(payload, dict) or payload.get("success") is not True:
        raise RuntimeError("Cloudflare build trigger did not report success")
    result = payload.get("result")
    build_uuid = result.get("build_uuid") if isinstance(result, dict) else None
    if not isinstance(build_uuid, str) or not build_uuid:
        raise RuntimeError("Cloudflare build trigger omitted build_uuid")
    return build_uuid


def main() -> int:
    arguments = parse_arguments()
    try:
        build_uuid = trigger_build(arguments.branch, arguments.commit)
    except (OSError, ValueError, RuntimeError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    print(
        f"Triggered Cloudflare build {build_uuid} for "
        f"{arguments.branch}@{arguments.commit}."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
