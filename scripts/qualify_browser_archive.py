#!/usr/bin/env python3
"""Qualify one exact browser candidate and retain a machine-readable report."""

import argparse
import hashlib
import json
import locale
import os
import pathlib
import platform
import re
import subprocess
import sys
import time
import zipfile
from datetime import datetime, timezone

from build_online import REQUIRED


ROOT = pathlib.Path(__file__).resolve().parents[1]
SCHEMA = 1
# How much of a failed replay's log the job log shows. The replay prints the
# failing step, its page state and the browser's last output at the end.
LOG_TAIL_LINES = 80
REPLAY_MARKERS = {
    "portable_workflow": (
        "PASS: Chromium opened a local file, switched Text/Hex/Decode, followed and returned "
        "from a branch, assembled an instruction, searched and canceled a scan, edited with "
        "undo/redo, canceled a download, downloaded exact screen and patch bytes, ran a local "
        "extension with exact output, and replayed a named edit and download above 4 GiB."
    ),
    "file_set_workflow": (
        "PASS: Chromium searched an explicit file set, revalidated navigation, reported failure "
        "and cancellation, applied reviewed exclusions, exported exact independent copies, and "
        "left every source File unchanged."
    ),
    "static_only": (
        "PASS: Chromium requested only packaged same-origin assets and blob downloads; ordinary "
        "use required no application network service."
    ),
}


def digest(path: pathlib.Path) -> str:
    result = hashlib.sha256()
    with path.open("rb") as stream:
        while chunk := stream.read(1024 * 1024):
            result.update(chunk)
    return result.hexdigest()


def parse_browser_version(output: str) -> tuple[str, str]:
    normalized = output.strip()
    match = re.search(r"(?<!\d)(\d+\.\d+\.\d+\.\d+)(?!\d)", normalized)
    if not match:
        raise ValueError(f"Browser did not report a four-part version: {normalized!r}")
    if "Google Chrome for Testing" in normalized or "Google Chrome" in normalized:
        family = "Google Chrome"
    elif "Chromium" in normalized:
        family = "Chromium"
    else:
        raise ValueError(f"Unrecognized browser family: {normalized!r}")
    return family, match.group(1)


# Notices every browser archive carries besides the per-package records.
FIXED_NOTICES = frozenset({
    "notices/inventory.json", "notices/dependencies.txt", "notices/rust/COPYRIGHT-library.html",
    "notices/native-encodings/ICU-LICENSE.txt", "notices/native-encodings/source-notices.txt",
    "notices/native-encodings/manifest.json",
})


def check_notice_inventory(package: zipfile.ZipFile, names: set[str]) -> int:
    """Match the archive's notice files against its dependency inventory."""
    present = lambda name: name in names and bool(package.read(name))
    if not present("notices/inventory.json"):
        raise ValueError("Browser candidate lacks its notice inventory.")
    inventory = json.loads(package.read("notices/inventory.json"))
    if (inventory.get("application"), inventory.get("target")) != ("hiewbie-web", "wasm32-unknown-unknown"):
        raise ValueError("The notice inventory does not describe the WebAssembly editor graph.")
    listed = set(FIXED_NOTICES)
    for name in FIXED_NOTICES:
        if not present(name):
            raise ValueError(f"Browser candidate lacks required notice {name}.")
    records = inventory.get("registry_packages") or []
    for record in records:
        package_id = f"{record.get('package')} {record.get('version')}"
        if not record.get("notices"):
            raise ValueError(f"{package_id} has no retained notice.")
        if str(record.get("locked_source", "")).startswith("path+") and not record.get("source_revision"):
            raise ValueError(f"Vendored {package_id} has no upstream revision.")
        for name in record["notices"]:
            if not present(name) or name in listed:
                raise ValueError(f"{package_id} notice {name} is missing, empty, or shared.")
            listed.add(name)
    unlisted = sorted(name for name in names if name.startswith("notices/") and name not in listed)
    if unlisted:
        raise ValueError(f"Notice files outside the inventory: {', '.join(unlisted)}")
    return len(records)


def inspect_archive(archive: pathlib.Path, required_channel: str) -> dict:
    with zipfile.ZipFile(archive) as package:
        entries = [entry for entry in package.infolist() if not entry.is_dir()]
        names = {entry.filename for entry in entries}
        if len(entries) != len(names):
            raise ValueError("Browser candidate contains duplicate archive paths.")
        missing = REQUIRED - names
        if missing:
            raise ValueError(
                "Browser candidate is incomplete: " + ", ".join(sorted(missing))
            )
        for name in names:
            path = pathlib.PurePosixPath(name)
            if path.is_absolute() or ".." in path.parts or "\\" in name:
                raise ValueError(f"Unsafe browser candidate path: {name}")
        if package.read("hiewbie_web.wasm")[:8] != b"\x00asm\x01\x00\x00\x00":
            raise ValueError("Browser candidate does not contain a WebAssembly module.")
        identity = json.loads(package.read("build-info.json"))
        if identity.get("channel") != required_channel:
            raise ValueError(
                f"Browser candidate channel is {identity.get('channel')!r}, "
                f"expected {required_channel!r}."
            )
        if not re.fullmatch(r"[0-9a-f]{40}", str(identity.get("commit", ""))):
            raise ValueError("Browser candidate lacks an exact source commit.")
        notices = sorted(name for name in names if name.startswith("notices/"))
        packages = check_notice_inventory(package, names)
    return {
        "name": archive.name,
        "sha256": digest(archive),
        "size": archive.stat().st_size,
        "build": identity,
        "asset_count": len(entries),
        "notice_count": len(notices),
        "notice_packages": packages,
    }


def version_numbers(value: str) -> tuple[int, ...]:
    if not re.fullmatch(r"\d+(?:\.\d+)+", value):
        raise ValueError(f"Invalid numeric browser version: {value!r}")
    return tuple(int(part) for part in value.split("."))


def print_log_tail(log: pathlib.Path, output: str) -> None:
    """Show the end of a failed replay, so the job log names the cause."""
    lines = output.splitlines()[-LOG_TAIL_LINES:]
    print(f"Last {len(lines)} lines of {log.name}:", file=sys.stderr)
    for line in lines:
        print(f"  {line}", file=sys.stderr)
    sys.stderr.flush()


def write_json(path: pathlib.Path, value: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    staged = path.with_name(path.name + ".tmp")
    staged.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")
    staged.replace(path)


def qualify(options: argparse.Namespace) -> dict:
    started = time.monotonic()
    report = {
        "schema": SCHEMA,
        "recorded_at": datetime.now(timezone.utc).isoformat(),
        "artifact": inspect_archive(options.archive, options.require_channel),
        "fixture": {
            "id": "packaged-browser-replay-v1",
            "path": "scripts/web_smoke.mjs",
            "sha256": digest(ROOT / "scripts/web_smoke.mjs"),
            "required_checks": sorted(REPLAY_MARKERS),
        },
        "environment": {
            "system": platform.system(),
            "release": platform.release(),
            "machine": platform.machine(),
            "locale": locale.setlocale(locale.LC_ALL, None),
            "python": platform.python_version(),
        },
        "result": {"status": "failed", "checks": {}},
    }
    log = options.log or options.output.with_suffix(".log")
    log.parent.mkdir(parents=True, exist_ok=True)
    try:
        raw_version = subprocess.check_output(
            [str(options.browser), "--version"], text=True, stderr=subprocess.STDOUT
        ).strip()
        family, version = parse_browser_version(raw_version)
        if options.expected_family and family != options.expected_family:
            raise ValueError(
                f"Browser family is {family!r}, expected {options.expected_family!r}."
            )
        if options.expected_version and version != options.expected_version:
            raise ValueError(
                f"Browser version is {version!r}, expected {options.expected_version!r}."
            )
        if options.minimum_version and version_numbers(version) < version_numbers(
            options.minimum_version
        ):
            raise ValueError(
                f"Browser version {version} is below minimum {options.minimum_version}."
            )
        node_version = subprocess.check_output(
            [str(options.node), "--version"], text=True, stderr=subprocess.STDOUT
        ).strip()
        report["browser"] = {
            "family": family,
            "version": version,
            "reported": raw_version,
            "executable": pathlib.Path(options.browser).name,
            "process_sandbox": (
                "disabled-for-unprivileged-runner"
                if options.disable_browser_sandbox
                else "browser-default"
            ),
        }
        report["environment"]["node"] = node_version
        command = [
            str(options.node),
            str(ROOT / "scripts/web_smoke.mjs"),
            str(options.archive),
            str(options.browser),
            str(options.screenshot),
        ]
        if options.disable_browser_sandbox:
            command.append("--no-sandbox")
        environment = dict(os.environ)
        environment.update({"LANG": "C.UTF-8", "LC_ALL": "C.UTF-8"})
        try:
            replay = subprocess.run(
                command,
                cwd=ROOT,
                env=environment,
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                timeout=options.timeout,
            )
        except subprocess.TimeoutExpired as error:
            output = error.stdout or ""
            if isinstance(output, bytes):
                output = output.decode("utf-8", "replace")
            log.write_text(output)
            report["result"].update({"log": log.name, "log_sha256": digest(log)})
            print_log_tail(log, output)
            raise RuntimeError(
                f"Packaged replay did not finish in {options.timeout} seconds"
            ) from error
        log.write_text(replay.stdout)
        checks = {
            name: marker in replay.stdout for name, marker in REPLAY_MARKERS.items()
        }
        report["result"].update(
            {
                "exit_code": replay.returncode,
                "checks": checks,
                "log": log.name,
                "log_sha256": digest(log),
                "screenshot": options.screenshot.name,
            }
        )
        if replay.returncode or not all(checks.values()):
            print_log_tail(log, replay.stdout)
            missing = [name for name, passed in checks.items() if not passed]
            raise RuntimeError(
                f"Packaged replay exited {replay.returncode}; missing checks: {missing}"
            )
        if not options.screenshot.is_file():
            raise RuntimeError("Packaged replay did not retain its edit screenshot.")
        report["result"].update(
            {
                "status": "passed",
                "screenshot_sha256": digest(options.screenshot),
            }
        )
    except Exception as error:
        report["result"]["error"] = str(error)
        raise
    finally:
        report["result"]["duration_seconds"] = round(time.monotonic() - started, 3)
        write_json(options.output, report)
    return report


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", required=True, type=pathlib.Path)
    parser.add_argument("--browser", required=True, type=pathlib.Path)
    parser.add_argument("--output", required=True, type=pathlib.Path)
    parser.add_argument("--screenshot", required=True, type=pathlib.Path)
    parser.add_argument("--log", type=pathlib.Path)
    parser.add_argument("--node", default="node", type=pathlib.Path)
    parser.add_argument("--expected-family", default="Google Chrome")
    parser.add_argument("--expected-version")
    parser.add_argument("--minimum-version", default="120.0.6099.109")
    parser.add_argument(
        "--disable-browser-sandbox",
        action="store_true",
        help=(
            "Disable Chrome's process sandbox when an unprivileged runner cannot "
            "install the Chrome for Testing SUID helper."
        ),
    )
    parser.add_argument("--require-channel", default="release-candidate")
    parser.add_argument("--timeout", default=900, type=int)
    options = parser.parse_args()
    try:
        report = qualify(options)
    except Exception as error:
        raise SystemExit(f"Browser qualification failed: {error}") from error
    print(
        f"Qualified {report['artifact']['sha256']} on "
        f"{report['browser']['family']} {report['browser']['version']}"
    )


if __name__ == "__main__":
    main()
