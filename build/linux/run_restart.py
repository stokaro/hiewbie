#!/usr/bin/env python3
"""Cut power to a disposable Linux VM at each save boundary and verify recovery.

Each case formats a new ext4 disk and boots the guest three times. The first
boot pauses a save at one boundary and loses power. The second verifies the
source and the record, writes a recovery copy, clears the record, and loses
power. The third checks that the copy and the clear were durable.
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import selectors
import signal
import subprocess
import time

BOUNDARIES = [
    "before-checkpoint-sync",
    "before-checkpoint-publish",
    "after-checkpoint",
    "during-staging",
    "before-replace",
    "before-replaced-sync",
    "before-reopen",
    "after-save",
    "after-copy",
]
BOOT_SECONDS = 240
MAX_CONSOLE_BYTES = 4 * 1024 * 1024
RESULT = re.compile(
    rb"HIEWBIE_RESTART_RESULT boundary=(\S+) source=(\S+) record=(\S+) stages=(\d+) checkpoints=(\d+)"
)
CHECK = re.compile(rb"HIEWBIE_RESTART_CHECK boundary=(\S+) stages=(\d+) checkpoints=(\d+)")
FAILED = re.compile(rb"HIEWBIE_RESTART_FAILED=(.+?)\r?\n")
EXIT = re.compile(rb"HIEWBIE_RESTART_EXIT=(\d+)\r?\n")


def boot(arguments: argparse.Namespace, disk: Path, phase: str, boundary: str, log: Path) -> tuple[bytes, float]:
    """Run one boot. Prepare and verify boots are killed when their phase ends."""
    command = [
        "qemu-system-x86_64", "-machine", "q35", "-cpu", "max", "-accel", "tcg",
        "-m", "768", "-smp", "2",
        "-kernel", str(arguments.kernel), "-initrd", str(arguments.initrd),
        "-append", f"console=ttyS0 rdinit=/init loglevel=3 panic=5 "
                   f"hiewbie.phase={phase} hiewbie.boundary={boundary}",
        "-drive", f"file={disk},format=raw,if=virtio,cache=writeback",
        "-monitor", "none", "-serial", "stdio", "-display", "none", "-nic", "none", "-no-reboot",
    ]
    started = time.monotonic()
    process = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT)
    selector = selectors.DefaultSelector()
    selector.register(process.stdout, selectors.EVENT_READ)
    console = bytearray()
    killed = False
    try:
        while True:
            if time.monotonic() - started > BOOT_SECONDS:
                raise RuntimeError(f"{boundary} {phase}: the guest did not finish in {BOOT_SECONDS}s")
            if selector.select(0.1):
                chunk = os.read(process.stdout.fileno(), 65536)
                if not chunk:
                    break
                console += chunk
                if len(console) > MAX_CONSOLE_BYTES:
                    raise RuntimeError(f"{boundary} {phase}: console output exceeded its bound")
                if failure := FAILED.search(console):
                    tail = bytes(console[-2048:]).decode(errors="replace")
                    raise RuntimeError(f"{boundary} {phase}: guest failed at {failure[1].decode()}:\n{tail}")
                ended = (b"HIEWBIE_RESTART_READY" in console if phase == "prepare"
                         else phase == "verify" and EXIT.search(console) is not None)
                if ended:
                    # The power cut: no guest code runs after this signal.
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
    if phase != "check" and not killed:
        raise RuntimeError(f"{boundary} {phase}: the guest stopped before the power cut")
    return bytes(console), time.monotonic() - started


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kernel", required=True, type=Path)
    parser.add_argument("--initrd", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--work", required=True, type=Path)
    parser.add_argument("--boundary", action="append", choices=BOUNDARIES,
                        help="run only this boundary; repeat for more")
    arguments = parser.parse_args()
    cases = []
    for boundary in arguments.boundary or BOUNDARIES:
        disk = arguments.work / f"{boundary}.img"
        disk.unlink(missing_ok=True)
        subprocess.run(["truncate", "-s", "64M", str(disk)], check=True)
        subprocess.run(["mkfs.ext4", "-q", "-F", "-E", "lazy_itable_init=0,lazy_journal_init=0",
                        str(disk)], check=True)
        _, prepared = boot(arguments, disk, "prepare", boundary, arguments.out / f"{boundary}-prepare.log")
        console, verified = boot(arguments, disk, "verify", boundary, arguments.out / f"{boundary}-verify.log")
        status = EXIT.search(console)
        result = RESULT.search(console)
        if status is None or status[1] != b"0" or result is None or result[1].decode() != boundary:
            raise RuntimeError(f"{boundary}: verification failed; see {boundary}-verify.log")
        checked_console, checked = boot(arguments, disk, "check", boundary,
                                        arguments.out / f"{boundary}-check.log")
        checked_status = EXIT.search(checked_console)
        check = CHECK.search(checked_console)
        if checked_status is None or checked_status[1] != b"0" or check is None or check[1].decode() != boundary:
            raise RuntimeError(f"{boundary}: the recovery result was not durable; see {boundary}-check.log")
        mount = re.search(rb"HIEWBIE_RESTART_MOUNT (.*?)\r?\n", console)
        kernel = re.search(rb"HIEWBIE_RESTART_KERNEL (.*?)\r?\n", console)
        case = {
            "boundary": boundary,
            "source": result[2].decode(),
            "record": result[3].decode(),
            "stage_files": int(result[4]),
            "checkpoint_files": int(result[5]),
            "stage_files_after_recovery": int(check[2]),
            "checkpoint_files_after_recovery": int(check[3]),
            "seconds": round(prepared + verified + checked, 1),
        }
        cases.append(case)
        print(f"PASS: {boundary}: {case['source']} source, record {case['record']}", flush=True)
        disk.unlink()
    qemu = subprocess.run(["qemu-system-x86_64", "--version"], check=True, capture_output=True,
                          text=True).stdout.splitlines()[0]
    mkfs = subprocess.run(["mkfs.ext4", "-V"], capture_output=True, text=True)
    evidence = {
        "kind": "linux-restart-durability",
        "guest_kernel": kernel[1].decode() if kernel else None,
        "guest_mount": mount[1].decode() if mount else None,
        "mkfs": (mkfs.stdout or mkfs.stderr).splitlines()[0],
        "qemu": qemu,
        "disk": "virtio-blk, raw image, cache=writeback, TCG",
        "fault_model": (
            "QEMU is killed with SIGKILL once the guest reports the boundary, and again after "
            "recovery has copied and cleared the record. The guest page cache and any I/O not yet "
            "submitted are lost. Writes that QEMU already passed to the host persist, because the "
            "host does not crash, so loss of a volatile device cache is not modeled."
        ),
        "sync_guarantees": (
            "ext4 data=ordered with commit=60: fsync of a file or directory commits the running "
            "journal transaction; nothing else commits it during a case."
        ),
        "cases": cases,
    }
    (arguments.out / "restart.json").write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
