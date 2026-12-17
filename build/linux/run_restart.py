#!/usr/bin/env python3
"""Cut power to a disposable Linux VM at each save boundary and verify recovery.

Each case formats a new disk (ext4 by default, or XFS or Btrfs) and boots the
guest three times. The first boot pauses a save at one boundary and loses
power. The second verifies the source and the record, writes a recovery copy,
clears the record, and loses power. The third checks that the copy and the
clear were durable. The fallback publication reruns the publication boundaries
with the exchange disabled, so that the save reserves the original and links
the stage into the vacant path.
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
# Boundaries with the exchange disabled. Earlier boundaries do not depend on
# the publication path.
FALLBACK_BOUNDARIES = [
    "before-link",
    "before-replaced-sync",
    "before-reopen",
    "after-save",
]
# Boundaries that a save reaches only after its publication returned. The
# publication tries the exchange first and reserves the original only when the
# filesystem refuses it, so reaching these without the reservation report
# means that the exchange succeeded.
PUBLISHED = {"before-replaced-sync", "before-reopen", "after-save"}
# Each mount keeps unsynced metadata in memory for up to 60 seconds unless a
# sync writes it. Every cut must come sooner than that after mounting.
COMMIT_SECONDS = 60
FILESYSTEMS = {
    "ext4": {
        "size": "64M",
        "mkfs": ["mkfs.ext4", "-q", "-F", "-E", "lazy_itable_init=0,lazy_journal_init=0"],
        "version": ["mkfs.ext4", "-V"],
        "options": f"commit={COMMIT_SECONDS}",
        "sysctl": None,
        "sync_guarantees": (
            "ext4 data=ordered with commit=60: fsync of a file or directory commits the running "
            "journal transaction; nothing else commits it during a case."
        ),
    },
    "xfs": {
        "size": "64M",
        "mkfs": ["mkfs.xfs", "-q", "-f"],
        "version": ["mkfs.xfs", "-V"],
        "options": "defaults",
        # XFS has no commit interval option. Its log worker forces the log
        # at this interval, 30 seconds by default.
        "sysctl": f"fs.xfs.xfssyncd_centisecs={COMMIT_SECONDS * 100}",
        "sync_guarantees": (
            "XFS delayed logging with fs.xfs.xfssyncd_centisecs=6000: metadata changes collect in "
            "memory until a log force writes them as one checkpoint, and recovery replays "
            "checkpoints in order. fsync of a file or directory forces the log up to that inode's "
            "last change, which includes every earlier change; the periodic log force does not run "
            "during a case."
        ),
    },
    "btrfs": {
        # mkfs.btrfs refuses a device below about 109 MiB.
        "size": "128M",
        "mkfs": ["mkfs.btrfs", "-q", "-f"],
        "version": ["mkfs.btrfs", "-V"],
        "options": f"commit={COMMIT_SECONDS}",
        "sysctl": None,
        "sync_guarantees": (
            "Btrfs with commit=60: a transaction commit writes every change. fsync of a file or "
            "directory normally writes only that inode's changes to the tree log, which the next "
            "mount replays, and commits the whole transaction only in some cases. Unlike ext4 and "
            "XFS, an fsync therefore need not make other unsynced changes durable. No periodic "
            "commit runs during a case."
        ),
    },
}
BOOT_SECONDS = 240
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
UPTIME = re.compile(rb"HIEWBIE_RESTART_UPTIME (mounted|cut)=([0-9.]+)\r?\n")
RESERVED = b"HIEWBIE_RESTART_PUBLICATION fallback"


def mounted_seconds(console: bytes, boundary: str, phase: str) -> float:
    """Return how long the disk was mounted before the power cut."""
    times = {name.decode(): float(value) for name, value in UPTIME.findall(console)}
    if set(times) != {"mounted", "cut"}:
        raise RuntimeError(f"{boundary} {phase}: the guest did not report its mount time")
    seconds = times["cut"] - times["mounted"]
    if seconds >= COMMIT_SECONDS:
        raise RuntimeError(f"{boundary} {phase}: the cut came {seconds:.1f}s after mounting")
    return seconds


def boot(arguments: argparse.Namespace, disk: Path, publication: str, phase: str, boundary: str,
         log: Path) -> tuple[bytes, float]:
    """Run one boot. Prepare and verify boots are killed when their phase ends."""
    filesystem = FILESYSTEMS[arguments.filesystem]
    sysctl = f" hiewbie.sysctl={filesystem['sysctl']}" if filesystem["sysctl"] else ""
    command = [
        "qemu-system-x86_64", "-machine", "q35", "-cpu", "max", "-accel", "tcg",
        "-m", "768", "-smp", "2",
        "-kernel", str(arguments.kernel), "-initrd", str(arguments.initrd),
        "-append", f"console=ttyS0 rdinit=/init loglevel=3 panic=5 "
                   f"hiewbie.phase={phase} hiewbie.boundary={boundary} "
                   f"hiewbie.filesystem={arguments.filesystem} "
                   f"hiewbie.options={filesystem['options']}{sysctl} "
                   f"hiewbie.publication={publication}",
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
    parser.add_argument("--filesystem", choices=sorted(FILESYSTEMS), default="ext4")
    parser.add_argument("--publication", action="append", choices=["exchange", "fallback"],
                        help="publication path to qualify; repeat for both (default: exchange)")
    parser.add_argument("--boundary", action="append", choices=sorted({*BOUNDARIES, *FALLBACK_BOUNDARIES}),
                        help="run only this boundary; repeat for more")
    arguments = parser.parse_args()
    filesystem = FILESYSTEMS[arguments.filesystem]
    plan = [
        (publication, boundary)
        for publication in dict.fromkeys(arguments.publication or ["exchange"])
        for boundary in (BOUNDARIES if publication == "exchange" else FALLBACK_BOUNDARIES)
        if not arguments.boundary or boundary in arguments.boundary
    ]
    if not plan:
        parser.error("no selected boundary applies to the selected publication")
    cases = []
    kernel = mount = None
    for publication, boundary in plan:
        # Exchange cases keep their historical names.
        name = boundary if publication == "exchange" else f"{publication}-{boundary}"
        disk = arguments.work / f"{name}.img"
        disk.unlink(missing_ok=True)
        subprocess.run(["truncate", "-s", filesystem["size"], str(disk)], check=True)
        subprocess.run([*filesystem["mkfs"], str(disk)], check=True)
        prepared_console, prepared = boot(arguments, disk, publication, "prepare", boundary,
                                          arguments.out / f"{name}-prepare.log")
        console, verified = boot(arguments, disk, publication, "verify", boundary,
                                 arguments.out / f"{name}-verify.log")
        status = EXIT.search(console)
        result = RESULT.search(console)
        if status is None or status[1] != b"0" or result is None or result[1].decode() != boundary:
            raise RuntimeError(f"{name}: verification failed; see {name}-verify.log")
        checked_console, checked = boot(arguments, disk, publication, "check", boundary,
                                        arguments.out / f"{name}-check.log")
        checked_status = EXIT.search(checked_console)
        check = CHECK.search(checked_console)
        if checked_status is None or checked_status[1] != b"0" or check is None or check[1].decode() != boundary:
            raise RuntimeError(f"{name}: the recovery result was not durable; see {name}-check.log")
        mount = re.search(rb"HIEWBIE_RESTART_MOUNT (.*?)\r?\n", console)
        kernel = re.search(rb"HIEWBIE_RESTART_KERNEL (.*?)\r?\n", console)
        reserved = RESERVED in prepared_console
        if reserved:
            path = "fallback"
        elif boundary in PUBLISHED:
            path = "exchange"
        else:
            path = None
        if publication == "fallback" and boundary in {*PUBLISHED, "before-link"} and not reserved:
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
                round(mounted_seconds(prepared_console, boundary, "prepare"), 1),
                round(mounted_seconds(console, boundary, "verify"), 1),
            ],
            "seconds": round(prepared + verified + checked, 1),
        }
        cases.append(case)
        print(f"PASS: {name}: {case['source']} source, record {case['record']}, "
              f"publication {path or 'not reached'}", flush=True)
        disk.unlink()
    qemu = subprocess.run(["qemu-system-x86_64", "--version"], check=True, capture_output=True,
                          text=True).stdout.splitlines()[0]
    mkfs = subprocess.run(filesystem["version"], capture_output=True, text=True)
    evidence = {
        "kind": "linux-restart-durability",
        "filesystem": arguments.filesystem,
        "guest_kernel": kernel[1].decode() if kernel else None,
        "guest_mount": mount[1].decode() if mount else None,
        "guest_sysctl": filesystem["sysctl"],
        "mkfs": (mkfs.stdout or mkfs.stderr).splitlines()[0],
        "mkfs_command": [*filesystem["mkfs"], "<image>"],
        "qemu": qemu,
        "disk": f"virtio-blk, raw image of {filesystem['size']}, cache=writeback, TCG",
        "fault_model": (
            "QEMU is killed with SIGKILL once the guest reports the boundary, and again after "
            "recovery has copied and cleared the record. The guest page cache and any I/O not yet "
            "submitted are lost. Writes that QEMU already passed to the host persist, because the "
            "host does not crash, so loss of a volatile device cache is not modeled."
        ),
        "sync_guarantees": filesystem["sync_guarantees"],
        "publication_paths": (
            "exchange: renameat2(RENAME_EXCHANGE), falling back only if the filesystem refuses it. "
            "fallback: the exchange is reported as unsupported, so the save reserves the original "
            "in a private directory, syncs both directories and links the stage into the vacant "
            "path. path_taken is fallback when the guest reported the reservation, and exchange "
            "when a boundary after publication was reached without it."
        ),
        "cases": cases,
    }
    (arguments.out / "restart.json").write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
