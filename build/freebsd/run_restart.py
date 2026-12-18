#!/usr/bin/env python3
"""Cut power to a FreeBSD VM at each save boundary and verify recovery.

Each case boots the official FreeBSD 14.5 BASIC-CI image three times with a
new blank second disk, which the guest formats as UFS or ZFS;
`build/power_cut.py` describes the phases. The root disk is a QEMU snapshot,
so only the second disk keeps what a cut left. FreeBSD has no atomic
exchange, so every save takes the fallback publication.

With `--renumber`, every boot after the first cut mounts the UFS disk through
its `ufsid` label. That is another devfs node, so the files keep their inode
numbers under another device number, as when a boot finds the disks in
another order.
"""

from __future__ import annotations

import argparse
import functools
import json
import os
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import power_cut

FILESYSTEMS = {
    "ufs": {
        "size": "128M",
        # The syncer writes a changed file, directory or metadata block 30, 29
        # or 28 seconds after the change, and it advances once a second.
        "window": 27,
        "format": ["newfs", "-U", "-j", "<disk>"],
        "sync_guarantees": (
            "UFS2 with soft updates and journaling (newfs -U -j), the FreeBSD installer's "
            "default: metadata writes are delayed and ordered, and the syncer writes changed "
            "files, directories and metadata after kern.filedelay, kern.dirdelay and "
            "kern.metadelay seconds (30, 29 and 28). The journal lets fsck reclaim space and "
            "fix link counts after a crash; it does not replay directory changes. fsync of a "
            "file or directory writes that vnode with its dependencies. Each boot after a cut "
            "runs fsck_ffs -p, which replays the journal, before mounting."
        ),
    },
    "zfs": {
        # A vdev must hold at least 64 MiB.
        "size": "256M",
        # vfs.zfs.txg.timeout, 5 seconds by default.
        "window": 60,
        "format": ["zpool", "create", "-m", "/mnt", "hiewbie", "<disk>"],
        "sync_guarantees": (
            "OpenZFS with pool and dataset defaults (sync=standard) and vfs.zfs.txg.timeout=60: "
            "changes reach the pool when a transaction group is written, which does not happen "
            "during a case. fsync of a file or directory writes the intent log, which holds "
            "every namespace change and that file's writes; importing the pool replays it."
        ),
    },
}
BOOT_SECONDS = 300
# A fixed SMBIOS UUID gives every boot the same host ID, so the guest imports
# the pool as the host that last wrote it, without forcing.
UUID = "5e1c7a52-881b-4e5a-9d6c-0f6b2a1d4c3e"


def boot(arguments: argparse.Namespace, accel: str, disk: Path, publication: str, boundary: str,
         phase: str, label: str, log: Path) -> tuple[bytes, float]:
    """Log in on the serial console, run one phase, and cut power when it ends."""
    command = [
        "qemu-system-x86_64", "-machine", "q35", "-accel", accel,
        "-cpu", "host" if accel == "kvm" else "qemu64", "-m", "1024", "-smp", "2", "-uuid", UUID,
        "-drive", f"file={arguments.image},format=raw,if=virtio,snapshot=on",
        "-drive", f"file={disk},format=raw,if=virtio,cache=writeback",
        "-cdrom", str(arguments.media),
        "-display", "none", "-serial", "stdio", "-monitor", "none", "-nic", "none", "-no-reboot",
    ]
    window = FILESYSTEMS[arguments.filesystem]["window"]
    # The console echoes this line, so it spells no marker in full.
    line = (
        f"stty -echo; mount_cd9660 /dev/cd0 /media && /bin/sh /media/restart.sh {phase} {boundary} "
        f"{arguments.filesystem} {publication} {window} {mount_path(arguments)} "
        f"|| printf '\\nHIEWBIE_RESTART_%s=guest\\n' FAILED\r"
    )
    replies = ((rb"login: ", b"root\r"), (rb"root@[^\r\n]*# ", line.encode()))
    cut = power_cut.READY if phase == "prepare" else power_cut.EXIT
    return power_cut.boot(command, label, log, BOOT_SECONDS, replies, cut)


def mount_path(arguments: argparse.Namespace) -> str:
    """How the guest finds the test disk after the first cut."""
    return "ufsid" if arguments.renumber else "disk"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", required=True, type=Path)
    parser.add_argument("--media", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--work", required=True, type=Path)
    parser.add_argument("--filesystem", choices=sorted(FILESYSTEMS), default="ufs")
    parser.add_argument("--boundary", action="append", choices=power_cut.BOUNDARIES,
                        help="run only this boundary; repeat for more")
    parser.add_argument("--accel", choices=["auto", "kvm", "tcg"], default="auto",
                        help="QEMU accelerator; auto uses KVM when /dev/kvm is usable")
    parser.add_argument("--renumber", action="store_true",
                        help="after the first cut, mount the UFS disk under another device number")
    arguments = parser.parse_args()
    if arguments.renumber and arguments.filesystem != "ufs":
        parser.error("--renumber needs --filesystem ufs")
    filesystem = FILESYSTEMS[arguments.filesystem]
    accel = arguments.accel
    if accel == "auto":
        accel = "kvm" if os.access("/dev/kvm", os.R_OK | os.W_OK) else "tcg"
    plan = power_cut.plan(None, arguments.boundary, exchange=False)
    cases = []
    for publication, boundary in plan:
        disk = arguments.work / f"{power_cut.case_name(publication, boundary)}.img"
        disk.unlink(missing_ok=True)
        subprocess.run(["truncate", "-s", filesystem["size"], str(disk)], check=True)
        start = functools.partial(boot, arguments, accel, disk, publication, boundary)
        case = power_cut.run_case(publication, boundary, arguments.out, filesystem["window"], start)
        name = power_cut.case_name(publication, boundary)
        if arguments.renumber and not case.get("renumbered"):
            raise RuntimeError(f"{name}: the ufsid mount kept the device number; see {name}-verify.log")
        cases.append(case)
        disk.unlink()
    # Every boot reports the guest kernel, the mount and the flush settings.
    console = (arguments.out / f"{power_cut.case_name(*plan[-1])}-check.log").read_bytes()
    qemu = subprocess.run(["qemu-system-x86_64", "--version"], check=True, capture_output=True,
                          text=True).stdout.splitlines()[0]
    evidence = {
        "kind": "freebsd-restart-durability",
        "filesystem": arguments.filesystem,
        "guest_image": (arguments.out / "freebsd-inputs.sha256").read_text().splitlines()[1],
        "guest_kernel": power_cut.console_line(console, b"HIEWBIE_RESTART_KERNEL"),
        "guest_mount": power_cut.console_line(console, b"HIEWBIE_RESTART_MOUNT"),
        "guest_sysctl": [
            setting.decode() for setting in re.findall(rb"HIEWBIE_RESTART_SYSCTL (\S+)", console)
        ],
        "format_command": filesystem["format"],
        "qemu": qemu,
        "accelerator": accel,
        "disk": f"virtio-blk, raw image of {filesystem['size']}, cache=writeback",
        "mount_after_cut": (
            "the ufsid label of the disk, another devfs node and so another device number"
            if arguments.renumber else "the disk itself"
        ),
        "cut_window_seconds": filesystem["window"],
        "fault_model": power_cut.FAULT_MODEL,
        "sync_guarantees": filesystem["sync_guarantees"],
        "publication_paths": (
            "fallback: FreeBSD has no atomic exchange, so the save reserves the original in a "
            "private directory, syncs both directories and links the stage into the vacant path. "
            "path_taken is fallback when the guest reported the reservation."
        ),
        "cases": cases,
    }
    (arguments.out / "restart.json").write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
