#!/usr/bin/env python3
"""Replay the source rebuild in an offline, disposable FreeBSD guest."""

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "build" / "freebsd"))
from run_guest import Console, SHUTDOWN_TIMEOUT_SECONDS, guest_command
from replay import verified_checks


def main() -> None:
    guest, work, out = sys.argv[1:]
    work, out = Path(work), Path(out)
    accel = os.environ.get("HIEWBIE_QEMU_ACCEL", "tcg")
    command = guest_command(guest, str(work / "media.iso"), accel)
    expected_machine = {"amd64": "amd64", "arm64": "aarch64"}[guest]
    with (out / "guest.log").open("wb") as log, subprocess.Popen(
        [
            *command, "-m", "1024", "-smp", "2",
            "-drive", f"file={work / 'freebsd.raw'},format=raw,if=virtio,snapshot=on",
            "-display", "none", "-serial", "mon:stdio", "-monitor", "none",
            "-nic", "none", "-no-reboot",
        ],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
    ) as process:
        console = Console(process, log)
        try:
            console.expect(rb"login: ", timeout=300)
            console.send(b"root\r")
            console.expect(rb"root@[^\r\n]*# ")
            console.send(
                b"stty -echo; (mount_cd9660 /dev/cd0 /mnt && "
                b"printf '\\nHEM_OS=%s\\n' \"$(uname -srp)\" && "
                b"su -m nobody -c '/mnt/probe /mnt/xorblock.so' > /tmp/hem-denied 2>&1; "
                b"test \"$?\" -ne 0 && grep -q 'Usage:' /tmp/hem-denied && "
                b"su -m nobody -c '/mnt/probe --allow-native-execution /mnt/xorblock.so' && "
                b"printf '\\nHEM_OK\\n' && poweroff) "
                b"|| printf '\\nHIEWBIE_GUEST_FAILED=%s\\n' \"$?\"\r"
            )
            result = console.expect(rb"(?:^|\n)HEM_OK\r?\n", timeout=90)
            console.wait_for_poweroff(SHUTDOWN_TIMEOUT_SECONDS[guest])
        finally:
            console.close()
    lines = result.decode("ascii", errors="replace").splitlines()
    kernel = next(line.removeprefix("HEM_OS=") for line in lines if line.startswith("HEM_OS="))
    if not re.fullmatch(rf"FreeBSD 14\.5-RELEASE[^ ]* {expected_machine}", kernel):
        raise SystemExit(f"Unexpected guest identity {kernel}")
    report = json.loads((out / "build.json").read_text())
    report.update(
        qualification="probe-replay",
        execution="qemu-kvm" if accel == "kvm" else "qemu-tcg",
        kernel=kernel,
        probe_sha256=hashlib.sha256((work / "media" / "probe").read_bytes()).hexdigest(),
        grant_required=True,
        checks=verified_checks("\n".join(lines)),
    )
    (out / "report.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
