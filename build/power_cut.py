"""Boundaries, guest markers and the power-cut loop shared by the restart drivers.

`build/linux/run_restart.py` and `build/freebsd/run_restart.py` boot a
disposable guest three times for each case. The first boot pauses a save at a
boundary and loses power. The second verifies the source and the record,
moves a reserved original back to an empty path, writes a recovery copy,
clears the record, and loses power. The third checks that the restore, the
copy and the clear were durable. The guest's
`file::recovery::tests::restart_durability_case` decides what each boundary
may leave behind; the host only records what the guest reports.
"""

from __future__ import annotations

import os
from pathlib import Path
import re
import selectors
import signal
import subprocess
import time

# Every boundary in save order, ending with Save Copy As.
BOUNDARIES = [
    "before-checkpoint-sync",
    "before-checkpoint-publish",
    "after-checkpoint",
    "during-staging",
    "before-replace",
    "before-link",
    "before-replaced-sync",
    "before-reopen",
    "after-save",
    "after-copy",
]
# Boundaries of the fallback publication, which reserves the original and links
# the stage into the vacant path. At `before-link` the path is vacant.
FALLBACK_BOUNDARIES = ["before-link", "before-replaced-sync", "before-reopen", "after-save"]
# Boundaries that a save reaches only after its publication returned. The
# publication tries the exchange first and reserves the original only when the
# filesystem refuses it, so reaching these without the reservation report
# means that the exchange succeeded.
PUBLISHED = {"before-replaced-sync", "before-reopen", "after-save"}
PUBLICATIONS = ["exchange", "fallback"]

MAX_CONSOLE_BYTES = 4 * 1024 * 1024
RESULT = re.compile(
    rb"HIEWBIE_RESTART_RESULT boundary=(\S+) source=(\S+) record=(\S+) stages=(\d+) checkpoints=(\d+)"
    rb" reservations=(\d+)"
)
CHECK = re.compile(
    rb"HIEWBIE_RESTART_CHECK boundary=(\S+) stages=(\d+) checkpoints=(\d+) reservations=(\d+)"
)
FAILED = re.compile(rb"HIEWBIE_RESTART_FAILED=(.+?)\r?\n")
EXIT = re.compile(rb"HIEWBIE_RESTART_EXIT=(\d+)\r?\n")
READY = re.compile(rb"HIEWBIE_RESTART_READY\r?\n")
UPTIME = re.compile(rb"HIEWBIE_RESTART_UPTIME (mounted|cut)=([0-9.]+)\r?\n")
RESERVED = b"HIEWBIE_RESTART_PUBLICATION fallback"
DEVICE = re.compile(rb"HIEWBIE_RESTART_DEVICE (\S+)\r?\n")

FAULT_MODEL = (
    "QEMU is killed with SIGKILL once the guest reports the boundary, and again after recovery "
    "has restored a reserved original, copied and cleared the record. The guest page cache and "
    "any I/O not yet submitted are lost. Writes that QEMU already passed to the host persist, "
    "because the host does not crash, so loss of a volatile device cache is not modeled."
)


def plan(publications: list[str] | None, selected: list[str] | None,
         exchange: bool = True) -> list[tuple[str, str]]:
    """Return the (publication, boundary) cases to run, in order.

    With an exchange, the exchange publication runs every boundary but
    `before-link`, and the fallback publication reruns its own boundaries with
    the exchange disabled. Without one, every save takes the fallback, so each
    boundary runs once with it.
    """
    if not exchange:
        publications = ["fallback"]
        boundaries = {"fallback": BOUNDARIES}
    else:
        boundaries = {
            "exchange": [boundary for boundary in BOUNDARIES if boundary != "before-link"],
            "fallback": FALLBACK_BOUNDARIES,
        }
    return [
        (publication, boundary)
        for publication in dict.fromkeys(publications or ["exchange"])
        for boundary in boundaries[publication]
        if not selected or boundary in selected
    ]


def case_name(publication: str, boundary: str) -> str:
    """Name a case. Exchange cases and boundaries before publication keep their historical names."""
    return f"fallback-{boundary}" if publication == "fallback" and boundary in FALLBACK_BOUNDARIES else boundary


def mounted_seconds(console: bytes, label: str, window: float) -> float:
    """Return how long the disk was mounted before the power cut.

    The filesystem keeps unsynced changes in memory for `window` seconds unless
    a sync writes them, so every cut must come sooner.
    """
    times = {name.decode(): float(value) for name, value in UPTIME.findall(console)}
    if set(times) != {"mounted", "cut"}:
        raise RuntimeError(f"{label}: the guest did not report its mount time")
    seconds = times["cut"] - times["mounted"]
    if seconds >= window:
        raise RuntimeError(f"{label}: the cut came {seconds:.1f}s after mounting, not before {window}s")
    return seconds


def boot(command: list[str], label: str, log: Path, timeout: float,
         replies: tuple[tuple[bytes, bytes], ...] = (), cut: re.Pattern | None = None) -> tuple[bytes, float]:
    """Run QEMU and kill it once the console matches `cut`: the power cut.

    Each reply is typed once its pattern appears after the previous match.
    The console echoes typed text, so a reply must not contain a marker.
    Without `cut` the guest must stop by itself. Returns the console and the
    elapsed seconds.
    """
    started = time.monotonic()
    process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT)
    selector = selectors.DefaultSelector()
    selector.register(process.stdout, selectors.EVENT_READ)
    console = bytearray()
    pending = [(re.compile(pattern), reply) for pattern, reply in replies]
    cursor = 0
    killed = False
    try:
        while True:
            if time.monotonic() - started > timeout:
                raise RuntimeError(f"{label}: the guest did not finish in {timeout}s")
            if selector.select(0.1):
                chunk = os.read(process.stdout.fileno(), 65536)
                if not chunk:
                    break
                console += chunk
                if len(console) > MAX_CONSOLE_BYTES:
                    raise RuntimeError(f"{label}: console output exceeded its bound")
                if failure := FAILED.search(console, cursor):
                    tail = bytes(console[-2048:]).decode(errors="replace")
                    raise RuntimeError(f"{label}: guest failed at {failure[1].decode()}:\n{tail}")
                while pending and (match := pending[0][0].search(console, cursor)):
                    cursor = match.end()
                    process.stdin.write(pending.pop(0)[1])
                    process.stdin.flush()
                if not pending and cut is not None and cut.search(console, cursor):
                    # No guest code runs after this signal.
                    process.send_signal(signal.SIGKILL)
                    killed = True
                    break
            elif process.poll() is not None:
                break
    finally:
        log.write_bytes(bytes(console))
        if process.poll() is None:
            process.kill()
        process.wait()
        process.stdin.close()
        process.stdout.close()
        selector.close()
    if cut is not None and not killed:
        raise RuntimeError(f"{label}: the guest stopped before the power cut")
    return bytes(console), time.monotonic() - started


def run_case(publication: str, boundary: str, out: Path, window: float, start) -> dict:
    """Boot one case three times and return its result.

    `start(phase, label, log)` boots the guest for one phase and returns its
    console and elapsed seconds. The prepare and verify boots end in a power
    cut.
    """
    name = case_name(publication, boundary)
    prepared_console, prepared = start("prepare", f"{name} prepare", out / f"{name}-prepare.log")
    console, verified = start("verify", f"{name} verify", out / f"{name}-verify.log")
    devices = [device_number(prepared_console)]
    same_device(name, "verify", devices, console)
    status = EXIT.search(console)
    result = RESULT.search(console)
    if status is None or status[1] != b"0" or result is None or result[1].decode() != boundary:
        raise RuntimeError(f"{name}: verification failed; see {name}-verify.log")
    checked_console, checked = start("check", f"{name} check", out / f"{name}-check.log")
    same_device(name, "check", devices, checked_console)
    checked_status = EXIT.search(checked_console)
    check = CHECK.search(checked_console)
    if checked_status is None or checked_status[1] != b"0" or check is None or check[1].decode() != boundary:
        raise RuntimeError(f"{name}: the recovery result was not durable; see {name}-check.log")
    reserved = RESERVED in prepared_console
    if reserved:
        path = "fallback"
    elif boundary in PUBLISHED:
        path = "exchange"
    else:
        path = None
    if publication == "fallback" and boundary in FALLBACK_BOUNDARIES and not reserved:
        raise RuntimeError(f"{name}: the save did not take the fallback reservation")
    case = {
        "publication": publication,
        "boundary": boundary,
        "path_taken": path,
        "source": result[2].decode(),
        "record": result[3].decode(),
        "stage_files": int(result[4]),
        "checkpoint_files": int(result[5]),
        "reservations": int(result[6]),
        "stage_files_after_recovery": int(check[2]),
        "checkpoint_files_after_recovery": int(check[3]),
        "reservations_after_recovery": int(check[4]),
        "mounted_seconds_before_cut": [
            round(mounted_seconds(prepared_console, f"{name} prepare", window), 1),
            round(mounted_seconds(console, f"{name} verify", window), 1),
        ],
        "seconds": round(prepared + verified + checked, 1),
    }
    if devices[0] is not None:
        case["device_numbers"] = devices
    print(f"PASS: {name}: {case['source']} source, record {case['record']}, "
          f"publication {path or 'not reached'}", flush=True)
    return case


def device_number(console: bytes) -> str | None:
    """Return the device number that the guest reported for the test mount."""
    found = DEVICE.search(console)
    return found[1].decode() if found else None


def same_device(name: str, phase: str, devices: list[str | None], console: bytes) -> None:
    """Stop a case whose test filesystem changed device number between boots.

    A recovery record names its files by device and inode number, so recovery
    after such a boot no longer matches them, whatever the cut left on disk.
    """
    devices.append(device_number(console))
    if devices[-1] != devices[0]:
        raise RuntimeError(
            f"{name}: the test filesystem changed device number from {devices[0]} to "
            f"{devices[-1]} between boots, and recovery records compare it; see {name}-{phase}.log"
        )


def console_line(console: bytes, marker: bytes) -> str | None:
    """Return the rest of the first console line that starts with `marker`."""
    found = re.search(re.escape(marker) + rb" (.*?)\r?\n", console)
    return found[1].decode(errors="replace") if found else None
