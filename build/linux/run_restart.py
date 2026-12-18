#!/usr/bin/env python3
"""Cut power to a disposable Linux VM at each save boundary and verify recovery.

Each case formats a new disk (ext4 by default, or XFS or Btrfs) and boots the
guest three times; `build/power_cut.py` describes the phases. The fallback
publication reruns the publication boundaries with the exchange disabled, so
that the save reserves the original and links the stage into the vacant path.
"""

from __future__ import annotations

import argparse
import functools
import json
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import power_cut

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


def boot(arguments: argparse.Namespace, disk: Path, publication: str, boundary: str, phase: str,
         label: str, log: Path) -> tuple[bytes, float]:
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
    # The check boot powers itself off.
    cut = {"prepare": power_cut.READY, "verify": power_cut.EXIT}.get(phase)
    return power_cut.boot(command, label, log, BOOT_SECONDS, cut=cut)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kernel", required=True, type=Path)
    parser.add_argument("--initrd", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--work", required=True, type=Path)
    parser.add_argument("--filesystem", choices=sorted(FILESYSTEMS), default="ext4")
    parser.add_argument("--publication", action="append", choices=power_cut.PUBLICATIONS,
                        help="publication path to qualify; repeat for both (default: exchange)")
    parser.add_argument("--boundary", action="append", choices=power_cut.BOUNDARIES,
                        help="run only this boundary; repeat for more")
    arguments = parser.parse_args()
    filesystem = FILESYSTEMS[arguments.filesystem]
    plan = power_cut.plan(arguments.publication, arguments.boundary)
    if not plan:
        parser.error("no selected boundary applies to the selected publication")
    cases = []
    for publication, boundary in plan:
        disk = arguments.work / f"{power_cut.case_name(publication, boundary)}.img"
        disk.unlink(missing_ok=True)
        subprocess.run(["truncate", "-s", filesystem["size"], str(disk)], check=True)
        subprocess.run([*filesystem["mkfs"], str(disk)], check=True)
        start = functools.partial(boot, arguments, disk, publication, boundary)
        cases.append(power_cut.run_case(publication, boundary, arguments.out, COMMIT_SECONDS, start))
        disk.unlink()
    # Every boot reports the guest kernel and the mount.
    console = (arguments.out / f"{power_cut.case_name(*plan[-1])}-check.log").read_bytes()
    qemu = subprocess.run(["qemu-system-x86_64", "--version"], check=True, capture_output=True,
                          text=True).stdout.splitlines()[0]
    mkfs = subprocess.run(filesystem["version"], capture_output=True, text=True)
    evidence = {
        "kind": "linux-restart-durability",
        "filesystem": arguments.filesystem,
        "guest_kernel": power_cut.console_line(console, b"HIEWBIE_RESTART_KERNEL"),
        "guest_mount": power_cut.console_line(console, b"HIEWBIE_RESTART_MOUNT"),
        "guest_sysctl": filesystem["sysctl"],
        "mkfs": (mkfs.stdout or mkfs.stderr).splitlines()[0],
        "mkfs_command": [*filesystem["mkfs"], "<image>"],
        "qemu": qemu,
        "disk": f"virtio-blk, raw image of {filesystem['size']}, cache=writeback, TCG",
        "fault_model": power_cut.FAULT_MODEL,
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
