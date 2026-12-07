#!/usr/bin/env python3
"""Enforce native large-file latency, memory, sparse-save, and cancellation budgets."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tempfile
import threading
import time

from pty_smoke import ESC, F5, F7, F10, PAGE_DOWN, PAGE_UP, PtySession
from pty_smoke import save_high_offset_block_transfers


MIB = 1024 * 1024
GIB = 1024 * MIB
TIERS = {
    "fast": {
        "dense_bytes": 64 * MIB,
        "sparse_bytes": 4 * GIB + 64 * MIB,
        "startup_seconds": 12.0,
        "goto_seconds": 2.5,
        "viewport_seconds": 1.0,
        "search_progress_seconds": 2.5,
        "cancel_seconds": 1.0,
        "transfer_seconds": 180.0,
        "peak_descendant_rss_bytes": 384 * MIB,
    },
    "scheduled": {
        "dense_bytes": 512 * MIB,
        "sparse_bytes": 16 * GIB + 64 * MIB,
        "startup_seconds": 20.0,
        "goto_seconds": 3.0,
        "viewport_seconds": 1.5,
        "search_progress_seconds": 3.0,
        "cancel_seconds": 1.0,
        "transfer_seconds": 300.0,
        "peak_descendant_rss_bytes": 512 * MIB,
    },
}


def source_commit(explicit: str | None) -> str:
    value = explicit or subprocess.check_output(
        ["git", "rev-parse", "HEAD"], text=True
    ).strip()
    if re.fullmatch(r"[0-9a-f]{40}", value) is None:
        raise ValueError("source commit must be an exact lowercase 40-digit Git hash")
    return value


def sha256(path: Path) -> str:
    result = hashlib.sha256()
    with path.open("rb") as stream:
        while chunk := stream.read(MIB):
            result.update(chunk)
    return result.hexdigest()


def atomic_json(path: Path, value: dict[str, object]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    staged = path.with_name(path.name + ".tmp")
    staged.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")
    staged.replace(path)


def _linux_processes() -> tuple[dict[int, int], dict[int, int]]:
    parents: dict[int, int] = {}
    rss: dict[int, int] = {}
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            stat = (entry / "stat").read_text()
            fields = stat[stat.rfind(")") + 2 :].split()
            parents[int(entry.name)] = int(fields[1])
            for line in (entry / "status").read_text().splitlines():
                if line.startswith("VmRSS:"):
                    rss[int(entry.name)] = int(line.split()[1]) * 1024
                    break
        except (FileNotFoundError, PermissionError, ProcessLookupError, ValueError):
            continue
    return parents, rss


def _ps_processes() -> tuple[dict[int, int], dict[int, int]]:
    process = subprocess.Popen(
        ["/bin/ps", "-axo", "pid=,ppid=,rss="],
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    )
    stdout, _ = process.communicate(timeout=2)
    if process.returncode:
        raise RuntimeError("ps could not report descendant memory")
    parents: dict[int, int] = {}
    rss: dict[int, int] = {}
    for line in stdout.splitlines():
        fields = line.split()
        if len(fields) != 3:
            continue
        pid, parent, resident_kib = map(int, fields)
        if pid == process.pid:
            continue
        parents[pid] = parent
        rss[pid] = resident_kib * 1024
    return parents, rss


def descendant_rss(root: int) -> int:
    parents, rss = _linux_processes() if Path("/proc").is_dir() else _ps_processes()
    descendants = {root}
    changed = True
    while changed:
        changed = False
        for pid, parent in parents.items():
            if parent in descendants and pid not in descendants:
                descendants.add(pid)
                changed = True
    descendants.remove(root)
    return sum(rss.get(pid, 0) for pid in descendants)


class ResourceSampler:
    def __init__(self) -> None:
        self.peak = 0
        self.samples = 0
        self.error: str | None = None
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._run, name="resource-sampler", daemon=True)

    def __enter__(self) -> ResourceSampler:
        self._thread.start()
        return self

    def __exit__(self, *_exc: object) -> None:
        self._stop.set()
        self._thread.join(timeout=2)
        if self._thread.is_alive():
            raise RuntimeError("resource sampler did not stop")

    def _run(self) -> None:
        while not self._stop.wait(0.1):
            try:
                current = descendant_rss(os.getpid())
                self.peak = max(self.peak, current)
                self.samples += 1
            except Exception as error:  # Retain evidence instead of hiding sampler loss.
                self.error = str(error)


def filesystem_type(path: Path) -> str:
    command = (
        ["stat", "-f", "-c", "%T", str(path)]
        if platform.system() == "Linux"
        else ["stat", "-f", "%T", str(path)]
    )
    try:
        return subprocess.check_output(command, text=True, stderr=subprocess.DEVNULL).strip()
    except (FileNotFoundError, subprocess.CalledProcessError):
        return "unknown"


def create_fixture(path: Path, length: int, *, sparse: bool) -> dict[str, object]:
    started = time.monotonic()
    if sparse:
        with path.open("wb") as stream:
            stream.write(b"large-file-budget\0")
            stream.seek(length - 4096)
            stream.write(bytes(range(255)) * 16 + bytes(16))
            stream.truncate(length)
    else:
        pattern = (bytes(range(255)) * (MIB // 255 + 1))[:MIB]
        with path.open("wb") as stream:
            remaining = length
            while remaining:
                chunk = pattern[: min(remaining, len(pattern))]
                stream.write(chunk)
                remaining -= len(chunk)
    status = path.stat()
    return {
        "logical_bytes": status.st_size,
        "allocated_bytes": status.st_blocks * 512,
        "creation_seconds": round(time.monotonic() - started, 6),
        "sparse": sparse,
    }


def measure_interaction(
    binary: Path, directory: Path, *, length: int, sparse: bool
) -> dict[str, object]:
    path = directory / ("sparse-navigation.bin" if sparse else "dense-navigation.bin")
    fixture = create_fixture(path, length, sparse=sparse)
    before = path.stat()
    high_offset = 4 * GIB + MIB if length > 4 * GIB + 2 * MIB else length // 2
    viewport: list[float] = []
    startup_started = time.monotonic()
    with PtySession(
        binary,
        path,
        f"large-file {'sparse' if sparse else 'dense'} resource budget",
        read_only=True,
        wait_for_startup=False,
        session_seconds=90,
    ) as session:
        session.wait_started()
        startup = time.monotonic() - startup_started

        started = time.monotonic()
        session.send(F5 + f"{high_offset:X}\r".encode(), "Goto the high-offset viewport")
        goto = time.monotonic() - started
        address = (
            f"{high_offset:08X}"
            if high_offset <= 0xFFFF_FFFF
            else f"{high_offset >> 32:08X}`{high_offset & 0xFFFF_FFFF:08X}"
        ).encode()
        session.expect_current_frame(address, "high-offset viewport was not retained")

        for key, label in [(PAGE_DOWN, "Page down"), (PAGE_UP, "Page up")] * 4:
            started = time.monotonic()
            session.send(key, label)
            viewport.append(time.monotonic() - started)

        session.send(F5 + b"0\r", "Return to the first byte")
        session.send(F7, "Open a no-hit search", expect_output=b"ASCII")
        output_start = len(session.output)
        started = time.monotonic()
        command = b"FF\r"
        if os.write(session.master, command) != len(command):
            session.fail("incomplete resource-search command write")
        deadline = min(session.deadline, time.monotonic() + 3.0)
        while session.output.find(b"Processing...", output_start) < 0:
            if time.monotonic() >= deadline:
                session.fail("resource search did not publish bounded progress")
            session.read_available(0.025)
        search_progress = time.monotonic() - started

        started = time.monotonic()
        session.send(ESC, "Cancel the large-file search", expect_output=b"Aborted by hacker")
        cancel = time.monotonic() - started
        session.send(ESC, "Dismiss the cancellation notice")
        session.send(F10, "Exit the unchanged resource fixture", expect_exit=True)
        session.finish()

    after = path.stat()
    if (
        not os.path.samestat(before, after)
        or before.st_size != after.st_size
        or before.st_mtime_ns != after.st_mtime_ns
        or before.st_blocks != after.st_blocks
    ):
        raise RuntimeError("large-file navigation changed the source fixture")
    return {
        **fixture,
        "startup_seconds": round(startup, 6),
        "goto_seconds": round(goto, 6),
        "high_offset": high_offset,
        "viewport_seconds": [round(value, 6) for value in viewport],
        "viewport_max_seconds": round(max(viewport), 6),
        "search_progress_seconds": round(search_progress, 6),
        "cancel_seconds": round(cancel, 6),
        "source_unchanged": True,
    }


def violations(report: dict[str, object], budgets: dict[str, object]) -> list[str]:
    failures: list[str] = []
    interactions = report.get("interactions")
    transfers = report.get("transfers")
    resources = report.get("resources")
    if not isinstance(interactions, dict):
        return ["interaction measurements are missing"]
    if not isinstance(transfers, list):
        return ["transfer measurements are missing"]
    if not isinstance(resources, dict):
        return ["resource measurements are missing"]
    for name in ("sparse", "dense"):
        measurement = interactions.get(name)
        if not isinstance(measurement, dict):
            failures.append(f"{name} interaction measurement is missing")
            continue
        for metric, budget in [
            ("startup_seconds", "startup_seconds"),
            ("goto_seconds", "goto_seconds"),
            ("viewport_max_seconds", "viewport_seconds"),
            ("search_progress_seconds", "search_progress_seconds"),
            ("cancel_seconds", "cancel_seconds"),
        ]:
            measured = measurement.get(metric)
            limit = budgets.get(budget)
            if not isinstance(measured, (int, float)) or not isinstance(
                limit, (int, float)
            ):
                failures.append(f"{name}.{metric} measurement or budget is missing")
            elif measured > limit:
                failures.append(
                    f"{name}.{metric}={measured} exceeds {limit}"
                )
    transfer_limit = budgets.get("transfer_seconds")
    for transfer in transfers:
        if not isinstance(transfer, dict) or not isinstance(
            transfer_limit, (int, float)
        ):
            failures.append("transfer measurement or budget is missing")
            continue
        elapsed = transfer.get("elapsed_seconds")
        action = transfer.get("action", "unknown")
        allocated = transfer.get("allocated_bytes_after")
        block = transfer.get("block_bytes")
        if not isinstance(elapsed, (int, float)):
            failures.append(f"transfer.{action} elapsed time is missing")
        elif elapsed > transfer_limit:
            failures.append(
                f"transfer.{action}={elapsed} exceeds {transfer_limit}"
            )
        if not isinstance(allocated, int) or not isinstance(block, int):
            failures.append(f"transfer.{action} allocation measurement is missing")
        elif allocated > 5 * block:
            failures.append(
                f"transfer.{action} materialized bytes outside the sparse budget"
            )
    peak = resources.get("peak_descendant_rss_bytes")
    peak_limit = budgets.get("peak_descendant_rss_bytes")
    if not isinstance(peak, int) or not isinstance(peak_limit, int):
        failures.append("peak descendant RSS measurement or budget is missing")
    elif peak > peak_limit:
        failures.append(
            f"peak descendant RSS {peak} exceeds {peak_limit}"
        )
    return failures


def run(options: argparse.Namespace) -> dict[str, object]:
    budgets = dict(TIERS[options.tier])
    core = json.loads(options.core_report.read_text())
    if core.get("passed") is not True:
        raise RuntimeError("instrumented source budget did not pass")
    root = options.workspace or Path(tempfile.mkdtemp(prefix="hiewbie-large-file-", dir="/tmp"))
    owned = options.workspace is None
    root.mkdir(parents=True, exist_ok=True)
    free_before = shutil.disk_usage(root).free
    required_free = int(budgets["dense_bytes"]) * 2 + 512 * MIB
    if free_before < required_free:
        raise RuntimeError(
            f"large-file tier needs {required_free} free bytes; only {free_before} available"
        )
    report: dict[str, object] = {
        "schema": 1,
        "tier": options.tier,
        "source_commit": source_commit(options.source_commit),
        "binary": {"sha256": sha256(options.binary), "name": options.binary.name},
        "machine": {
            "system": platform.system(),
            "release": platform.release(),
            "machine": platform.machine(),
            "python": platform.python_version(),
            "cpu_count": os.cpu_count(),
            "filesystem": filesystem_type(root),
            "free_bytes_before": free_before,
        },
        "budgets": budgets,
        "instrumented_source": core,
        "interactions": {},
        "transfers": [],
        "resources": {},
        "passed": False,
    }
    sampler: ResourceSampler | None = None
    try:
        with ResourceSampler() as sampler:
            report["interactions"] = {
                "sparse": measure_interaction(
                    options.binary,
                    root,
                    length=int(budgets["sparse_bytes"]),
                    sparse=True,
                ),
                "dense": measure_interaction(
                    options.binary,
                    root,
                    length=int(budgets["dense_bytes"]),
                    sparse=False,
                ),
            }
            report["transfers"] = save_high_offset_block_transfers(
                options.binary,
                root / "high-offset-transfers",
                session_seconds=int(budgets["transfer_seconds"]) + 180,
                save_seconds=int(budgets["transfer_seconds"]) + 60,
            )
        report["resources"] = {
            "peak_descendant_rss_bytes": sampler.peak,
            "samples": sampler.samples,
            "sampler_error": sampler.error,
        }
        if sampler.samples == 0 or sampler.error is not None:
            raise RuntimeError(f"resource sampler failed: {sampler.error or 'no samples'}")
        report["violations"] = violations(report, budgets)
        report["passed"] = not report["violations"]
        if report["violations"]:
            raise RuntimeError("; ".join(report["violations"]))
        return report
    except Exception as error:
        report["error"] = str(error)
        if sampler is not None:
            report["resources"] = {
                "peak_descendant_rss_bytes": sampler.peak,
                "samples": sampler.samples,
                "sampler_error": sampler.error,
            }
        raise
    finally:
        machine = report["machine"]
        if isinstance(machine, dict):
            machine["free_bytes_after"] = shutil.disk_usage(root).free
        atomic_json(options.output, report)
        if owned:
            shutil.rmtree(root, ignore_errors=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--core-report", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--tier", choices=tuple(TIERS), default="fast")
    parser.add_argument("--workspace", type=Path)
    parser.add_argument(
        "--source-commit",
        help="exact commit for a source tree copied without Git metadata",
    )
    options = parser.parse_args()
    options.binary = options.binary.resolve()
    if not options.binary.is_file() or not os.access(options.binary, os.X_OK):
        parser.error(f"binary is missing or not executable: {options.binary}")
    try:
        report = run(options)
    except Exception as error:
        raise SystemExit(f"Large-file benchmark failed: {error}") from error
    print(
        f"PASS: {options.tier} large-file budgets; peak descendant RSS "
        f"{report['resources']['peak_descendant_rss_bytes']} bytes"
    )


if __name__ == "__main__":
    main()
