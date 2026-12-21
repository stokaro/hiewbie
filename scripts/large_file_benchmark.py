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

from pty_smoke import (
    DOWN, ESC, F2, F3, F4, F5, F7, F10, HEIGHT, PAGE_DOWN, PAGE_UP,
    SHIFT_F7, UP, WIDTH, PtySession,
)
from pty_smoke import bracketed_paste, save_high_offset_block_transfers
from terminal_screen import TerminalScreen


MIB = 1024 * 1024
GIB = 1024 * MIB
SEARCH_PATTERN_BYTES = 4096
REPETITIVE_SEARCH_TRIALS = 3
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
    try:
        if platform.system() == "Linux":
            return subprocess.check_output(
                ["stat", "-f", "-c", "%T", str(path)], text=True, stderr=subprocess.DEVNULL
            ).strip()
        if platform.system() == "Darwin":
            usage = subprocess.check_output(["df", "-P", str(path)], text=True)
            mount_point = usage.splitlines()[-1].split(maxsplit=5)[-1]
            mounts = subprocess.check_output(["/sbin/mount"], text=True)
            for line in mounts.splitlines():
                description, _, options = line.rpartition(" (")
                if description.partition(" on ")[2] == mount_point:
                    return options.rstrip(")").split(",", 1)[0]
    except (FileNotFoundError, subprocess.CalledProcessError):
        pass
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


def measure_decode(session: PtySession, length: int) -> dict[str, object]:
    """Measure completed PTY actions, including a redraw at the last byte."""
    end = length - 1
    address = f"{end:08X}" if end <= 0xFFFF_FFFF else f"{end >> 32:08X}`{end & 0xFFFF_FFFF:08X}"
    timings: dict[str, list[float]] = {}

    def record(action: str, started: float) -> None:
        timings.setdefault(action, []).append(round(time.monotonic() - started, 6))

    started = time.monotonic()
    session.send(F4 + F3, "Enter Decode", expect_output=b"a32")
    record("enter", started)
    started = time.monotonic()
    session.send(F5 + f"{end:X}\r".encode(), "Decode the last file byte")
    session.wait_until(
        lambda lines, _: "a32" in lines[0] and address in lines[0],
        "Decode missed the last byte",
    )
    record("goto", started)
    for name, key in [("page_up", PAGE_UP), ("page_down", PAGE_DOWN)]:
        started = time.monotonic()
        session.send(key, f"Decode {name}")
        record(name, started)
    for width, height in [(100, 35), (WIDTH, HEIGHT)]:
        started = time.monotonic()
        session.resize(width, height)
        record("resize", started)
    # Anchor the short row again after the page movement.
    session.send(F5 + f"{end:X}\r".encode(), "Return to the final Decode row")
    for name, key in [("up", UP), ("down", DOWN)] * 4:
        started = time.monotonic()
        session.send(key, f"Decode {name} at EOF")
        record(name, started)
    session.wait_until(
        lambda lines, _: "a32" in lines[0] and address in lines[0],
        "Decode lost the last byte after resize and repeated movement",
    )
    session.send(F4 + F2, "Restore Hex before searching")
    return {"last_offset": end, "timings_seconds": timings}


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

        decode = measure_decode(session, length)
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
        "decode": decode,
        "viewport_seconds": [round(value, 6) for value in viewport],
        "viewport_max_seconds": round(max(viewport), 6),
        "search_progress_seconds": round(search_progress, 6),
        "cancel_seconds": round(cancel, 6),
        "source_unchanged": True,
    }


def measure_repetitive_search(binary: Path, directory: Path, length: int) -> dict[str, object]:
    path = directory / "repetitive-search.bin"
    prefix = b"\xff\xfe" + "ZAAAZ".encode("utf-16-le")
    chunk = b"A\0" * (MIB // 2)
    with path.open("wb") as stream:
        stream.write(prefix)
        remaining = length - len(prefix)
        while remaining:
            data = chunk[:remaining]
            stream.write(data)
            remaining -= len(data)
    before = path.stat()
    digest = sha256(path)
    timings: dict[str, list[dict[str, float]]] = {}
    cases = (
        ("masked_hex", "hex", b"5A00", b"??" * (SEARCH_PATTERN_BYTES - 1) + b"FF"),
        ("utf16le_text", "text", b"Z", b"A" * (SEARCH_PATTERN_BYTES // 2 - 1) + b"B"),
    )
    for label, mode, seed, pattern in cases:
        with PtySession(binary, path, f"maximum-length {label} cancellation", read_only=True,
                        editor_options=("--mode", mode)) as session:
            viewport = TerminalScreen(WIDTH, HEIGHT)
            consumed = 0

            def screen() -> tuple[str, ...]:
                nonlocal consumed
                viewport.feed(session.output[consumed:])
                consumed = len(session.output)
                return viewport.lines()

            def wait_for_offset(address: str, description: str) -> tuple[str, ...]:
                deadline = min(session.deadline, time.monotonic() + 3.0)
                while time.monotonic() < deadline:
                    frame = screen()
                    if address in frame[0]:
                        return frame
                    session.read_available(0.025)
                session.fail(description)

            timings[label] = []
            for _ in range(REPETITIVE_SEARCH_TRIALS):
                session.send(F5 + b"0\r", "Return to the start of the repetitive file")
                session.send(F7 + PAGE_UP + seed + b"\r", "Find the first short query hit")
                completed = wait_for_offset("00000002", "the short query did not find the first expected byte")

                session.send(F7 + PAGE_UP, "Open and clear the long-search field")
                session.send(bracketed_paste(pattern), "Enter a maximum-length no-hit query")
                # H07-05. Repeat retries the interrupted request. Both scans
                # must show progress and honor the same cancellation budget.
                trial = {}
                for keys, prefix in ((b"\r", ""), (SHIFT_F7, "retry_")):
                    start = time.monotonic()
                    session.send(keys, "Scan for the long pattern", expect_output=b"Processing...",
                                 wait_for_quiet=False, action_seconds=3.0)
                    trial[prefix + "search_progress_seconds"] = round(time.monotonic() - start, 6)
                    start = time.monotonic()
                    session.send(ESC, "Cancel while the long search is active",
                                 expect_output=b"Aborted by hacker", wait_for_quiet=False)
                    trial[prefix + "cancel_seconds"] = round(time.monotonic() - start, 6)
                    session.send(ESC, "Dismiss the canceled search")
                    restored = screen()
                    if "00000002" not in restored[0] or restored[1:-2] != completed[1:-2]:
                        session.fail("canceling the long query changed the saved cursor or body rows")

                # F7 still offers the last completed pattern. Submit it
                # again and verify its original continuation independently.
                session.send(F5 + b"0\r", "Return to the beginning before reopening Search")
                session.send(F7 + b"\r", "Resubmit the completed short query")
                wait_for_offset("00000002", "the short query was lost after canceling the long scan")
                session.send(SHIFT_F7, "Repeat the resubmitted query")
                wait_for_offset("0000000A", "the short query did not continue from its first hit")
                timings[label].append(trial)
            session.send(F10, "Exit the read-only search fixture", expect_exit=True)
            session.finish()
    after = path.stat()
    if not os.path.samestat(before, after) or before.st_mtime_ns != after.st_mtime_ns or sha256(path) != digest:
        raise RuntimeError("canceling the repetitive search changed the source fixture")
    return {
        "logical_bytes": before.st_size,
        "allocated_bytes": before.st_blocks * 512,
        "pattern_bytes": SEARCH_PATTERN_BYTES,
        "input": "UTF-16LE BOM and ZAAAZ followed by repeated A code units",
        "timings": timings,
        "prior_hit": 2,
        "repeated_hit_after_resubmit": 10,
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
        decode = measurement.get("decode")
        samples = decode.get("timings_seconds") if isinstance(decode, dict) else None
        for action, count in [
            ("enter", 1), ("goto", 1), ("page_up", 1), ("page_down", 1),
            ("resize", 2), ("up", 4), ("down", 4),
        ]:
            values = samples.get(action) if isinstance(samples, dict) else None
            limit = budgets.get("goto_seconds" if action == "goto" else "viewport_seconds")
            if (
                not isinstance(values, list) or len(values) != count
                or not isinstance(limit, (int, float))
                or not all(isinstance(value, (int, float)) and 0 <= value for value in values)
            ):
                failures.append(f"{name}.decode.{action} measurements or budget are missing")
            elif max(values) > limit:
                failures.append(f"{name}.decode.{action}={max(values)} exceeds {limit}")
    repetitive = interactions.get("repetitive_search")
    timings = repetitive.get("timings") if isinstance(repetitive, dict) else None
    for name in ("masked_hex", "utf16le_text"):
        samples = timings.get(name) if isinstance(timings, dict) else None
        if not isinstance(samples, list) or len(samples) != REPETITIVE_SEARCH_TRIALS:
            failures.append(f"repetitive_search.{name} measurements are missing")
            continue
        for metric in ("search_progress_seconds", "cancel_seconds",
                       "retry_search_progress_seconds", "retry_cancel_seconds"):
            values = [sample.get(metric) if isinstance(sample, dict) else None for sample in samples]
            limit = budgets.get(metric.removeprefix("retry_"))
            if not isinstance(limit, (int, float)) or not all(
                type(value) in (int, float) and value >= 0 for value in values
            ):
                failures.append(f"repetitive_search.{name}.{metric} measurement or budget is missing")
            elif max(values) > limit:
                failures.append(f"repetitive_search.{name}.{metric}={max(values)} exceeds {limit}")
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
    for size in ("small", "large"):
        analysis = core.get(size, {}).get("analysis", {})
        if not all(analysis.get(stage) for stage in ("parser", "decode", "reference_step")):
            raise RuntimeError(f"missing {size} analysis counters, regenerate the core report")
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
                "repetitive_search": measure_repetitive_search(
                    options.binary, root, int(budgets["dense_bytes"])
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
