#!/usr/bin/env python3
"""Run the desktop probe on generated files and check the bytes on the disk.

    python3 experiments/desktop-host/qualify.py --probe PROGRAM --site DIRECTORY --output REPORT

The window is visible for the run. `--sandbox` signs a copy for the macOS App
Sandbox first, which the Mac App Store requires.
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import plistlib
import random
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
PLUGIN = HERE.parents[1] / "examples/plugins/same-bytes/same-bytes.hxe"
MEBIBYTE = 1 << 20
# Copies of ABCD at 24h and of WXYZ at 40h give the plugin something to find.
HEAD = b"ABCD" + bytes(20) + b"WXYZ" + bytes(8) + b"ABCD" + bytes(24) + b"WXYZ" + bytes(444)
EDIT_OFFSET, EDIT_BYTE = 8, 0xE7
CASES = {"small": 1024, "dense-1g": 1 << 30, "sparse-4g": (4 << 30) + 33}


def create(path: Path, size: int) -> None:
    with path.open("wb") as file:
        file.write(HEAD)
        if path.stem.startswith("dense"):
            # Random bytes, so that a search cannot skip a hole.
            block = random.Random(7).randbytes(16 * MEBIBYTE)
            while file.tell() < size:
                file.write(block[:size - file.tell()])
        elif os.name == "nt":
            file.flush()
            subprocess.run(["fsutil", "sparse", "setflag", str(path)], check=True, capture_output=True)
        file.truncate(size)


def processes() -> dict[int, tuple[int, str]]:
    """Resident memory and name of each process."""
    if os.name == "nt":
        script = "Get-Process | ForEach-Object { \"$($_.Id) $($_.WorkingSet64 / 1KB) $($_.ProcessName)\" }"
        text = subprocess.run(["powershell", "-NoProfile", "-Command", script], check=True,
                              capture_output=True, text=True).stdout
    else:
        text = subprocess.run(["ps", "-axo", "pid=,rss=,comm="], check=True, capture_output=True, text=True).stdout
    rows = (line.split(None, 2) for line in text.splitlines() if line.strip())
    return {int(row[0]): (int(float(row[1].replace(",", "."))), Path(row[2]).name) for row in rows if len(row) == 3}


def watch(before: set[int], stop: threading.Event, peak: dict[str, int]) -> None:
    """Keep the highest memory of the program and of the WebView that it starts."""
    while not stop.wait(0.5):
        now: dict[str, int] = {}
        for pid, (kibibytes, name) in processes().items():
            if pid not in before and any(part in name.lower() for part in ("hiewbie", "webkit", "webview")):
                now[name] = now.get(name, 0) + kibibytes // 1024
        total = sum(now.values())
        if total > peak.get("total_mib", 0):
            peak.clear()
            peak.update(now, total_mib=total)


def run(program: Path, site: Path, path: Path) -> dict[str, object]:
    size = path.stat().st_size
    before = set(processes())
    stop, peak = threading.Event(), {}
    watcher = threading.Thread(target=watch, args=(before, stop, peak))
    watcher.start()
    started = time.monotonic()
    try:
        done = subprocess.run(
            [program, site, path, "--probe", HERE / "probe.mjs", "--extension", PLUGIN],
            capture_output=True, text=True, encoding="utf-8", timeout=120 if size < MEBIBYTE else 600,
            env={**os.environ, "HIEWBIE_PROBE_TRACE": "1"})
        output, log = done.stdout, done.stderr
    except subprocess.TimeoutExpired as error:
        output, log = "", (error.stderr or b"").decode("utf-8", "replace")
    finally:
        stop.set()
        watcher.join()
    seconds = round(time.monotonic() - started, 1)
    report = json.loads(output) if output.strip() else {"error": "no report"}
    if "error" in report:
        report["log"] = log[-3000:].splitlines()
    with path.open("rb") as file:
        head = file.read(len(HEAD))
    expected = bytearray(HEAD)
    expected[EDIT_OFFSET] = EDIT_BYTE
    report["file_on_disk"] = "as edited" if head == expected and path.stat().st_size == size else "WRONG"
    report["files_left"] = sorted(item.name for item in path.parent.iterdir())
    if "search_whole_file_ms" in report:
        report["search_by_native_engine_ms"] = int(subprocess.run(
            [program, "--native-search", path], check=True, capture_output=True, text=True).stdout)
    report["peak_memory"] = peak
    report["process_seconds"] = seconds
    return report


def sandboxed(program: Path, root: Path, readable: list[Path]) -> Path:
    """Sign a copy for the App Sandbox. Exceptions replace the open panel,
    which a script cannot answer; a store build cannot have them."""
    contents = root / "Probe.app/Contents"
    (contents / "MacOS").mkdir(parents=True)
    binary = Path(shutil.copy2(program, contents / "MacOS" / program.name))
    (contents / "Info.plist").write_bytes(plistlib.dumps({
        "CFBundleIdentifier": "invalid.example.hiewbie-desktop-probe", "CFBundleExecutable": binary.name,
        "CFBundlePackageType": "APPL", "CFBundleName": "Probe",
    }))
    entitlements = root / "entitlements.plist"
    entitlements.write_bytes(plistlib.dumps({
        "com.apple.security.app-sandbox": True,
        "com.apple.security.network.client": True,
        "com.apple.security.temporary-exception.files.absolute-path.read-write":
            [f"{path.resolve()}/" for path in readable],
    }))
    subprocess.run(["codesign", "--force", "--sign", "-", "--entitlements", entitlements, root / "Probe.app"], check=True)
    return binary


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--probe", type=Path, required=True)
    parser.add_argument("--site", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--sandbox", action="store_true")
    parser.add_argument("--case", choices=CASES, action="append")
    options = parser.parse_args()
    result: dict[str, object] = {
        "system": platform.platform(), "machine": platform.machine(), "sandbox": options.sandbox,
        "program_bytes": options.probe.stat().st_size,
        "site_bytes": sum(item.stat().st_size for item in options.site.rglob("*") if item.is_file()),
    }
    failed = False
    with tempfile.TemporaryDirectory() as name:
        root = Path(name)
        program, site = options.probe.resolve(), options.site.resolve()
        files = root / "files"
        files.mkdir()
        if options.sandbox:
            program = sandboxed(program, root, [root, site, HERE.parents[1]])
        for case in options.case or CASES:
            path = files / f"{case}.bin"
            create(path, CASES[case])
            report = result[case] = run(program, site, path)
            failed |= "error" in report or report["file_on_disk"] != "as edited" or report["files_left"] != [path.name]
            print(case, json.dumps(report, indent=1, ensure_ascii=False), flush=True)
            path.unlink()
            if failed:
                break
    options.output.write_text(json.dumps(result, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    return int(failed)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.exit(main())
