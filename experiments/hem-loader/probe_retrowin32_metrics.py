#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Measure the generated HEM ABI fixture through a retrowin32 CLI build.

This probe measures whole-process latency. It does not claim per-command
latency for a retained production HEM instance.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import platform
import re
import statistics
import subprocess
import time
from pathlib import Path
from typing import Any


EXPECTED_EXIT = 20
EXPECTED_LINES = (
    "loaded PE32 DLL",
    "Hem_Load registered entry and unload",
    "two 64-bit gateway round trips and HEM unload passed",
    "FreeLibrary returned success",
    "reload retained guest state",
)
GUEST_TIME = re.compile(r"^(\d+) instrs in ([0-9.]+)\s*(ns|µs|ms|s):", re.MULTILINE)
RSS = re.compile(r"^\s*(\d+)\s+maximum resident set size$", re.MULTILINE)


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def percentile95(values: list[float]) -> float:
    if not values:
        raise ValueError("a percentile needs at least one sample")
    return sorted(values)[int((len(values) - 1) * 0.95)]


def check_run(result: subprocess.CompletedProcess[str]) -> float | None:
    if result.returncode != EXPECTED_EXIT:
        raise RuntimeError(f"expected exit {EXPECTED_EXIT}, got {result.returncode}")
    for line in EXPECTED_LINES:
        if line not in result.stdout:
            raise RuntimeError(f"missing expected guest output: {line}")
    match = GUEST_TIME.search(result.stdout + "\n" + result.stderr)
    if match is None:
        return None
    value = float(match.group(2))
    scale = {"ns": 0.001, "µs": 1.0, "ms": 1000.0, "s": 1_000_000.0}
    return value * scale[match.group(3)]


def invoke(interpreter: Path, root: Path) -> tuple[float, float | None, str]:
    started = time.perf_counter_ns()
    result = subprocess.run(
        [str(interpreter), "--exit-after", "200000", "host.exe"],
        cwd=root,
        check=False,
        capture_output=True,
        text=True,
        timeout=15,
    )
    wall_us = (time.perf_counter_ns() - started) / 1000
    guest_ms = check_run(result)
    return wall_us, guest_ms, result.stdout


def peak_rss(interpreter: Path, root: Path) -> int | None:
    timer = Path("/usr/bin/time")
    if platform.system() != "Darwin" or not timer.is_file():
        return None
    result = subprocess.run(
        [str(timer), "-lp", str(interpreter), "--exit-after", "200000", "host.exe"],
        cwd=root,
        check=False,
        capture_output=True,
        text=True,
        timeout=15,
    )
    check_run(result)
    match = RSS.search(result.stderr)
    if match is None:
        raise RuntimeError("missing maximum resident set size from /usr/bin/time")
    return int(match.group(1))


def execute(interpreter: Path, root: Path, repeats: int) -> dict[str, Any]:
    host = root / "host.exe"
    module = root / "hemprobe.dll"
    for path in (interpreter, host, module):
        if not path.is_file():
            raise ValueError(f"missing required file: {path.name}")

    cold_us, cold_guest_us, output = invoke(interpreter, root)
    wall: list[float] = []
    guest: list[float] = []
    for _ in range(repeats):
        wall_us, guest_ms, _ = invoke(interpreter, root)
        wall.append(wall_us)
        if guest_ms is not None:
            guest.append(guest_ms)

    return {
        "schema_version": 1,
        "status": "pass",
        "measurement_scope": "one new retrowin32 process and one generated host lifecycle per sample",
        "retained_instance_operation_latency": False,
        "platform": platform.platform(),
        "machine": platform.machine(),
        "python": platform.python_version(),
        "interpreter_sha256": sha256(interpreter),
        "host_sha256": sha256(host),
        "module_sha256": sha256(module),
        "cold_process_wall_us": cold_us,
        "cold_reported_guest_us": cold_guest_us,
        "warm_process_wall_us": {
            "count": len(wall),
            "p50": statistics.median(wall),
            "p95": percentile95(wall),
            "min": min(wall),
            "max": max(wall),
            "samples": wall,
        },
        "reported_guest_us": {
            "available_count": len(guest),
            "min": min(guest) if guest else None,
            "max": max(guest) if guest else None,
            "samples": guest,
        },
        "process_peak_rss_bytes": peak_rss(interpreter, root),
        "expected_exit": EXPECTED_EXIT,
        "first_stdout": output,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("interpreter", type=Path)
    parser.add_argument("fixture_directory", type=Path)
    parser.add_argument("--repeats", type=int, default=100)
    arguments = parser.parse_args()
    if not 20 <= arguments.repeats <= 1000:
        parser.error("--repeats must be between 20 and 1000")
    try:
        report = execute(
            arguments.interpreter.resolve(),
            arguments.fixture_directory.resolve(),
            arguments.repeats,
        )
    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
        parser.error(str(error))
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
