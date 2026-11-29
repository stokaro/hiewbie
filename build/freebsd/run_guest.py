"""Drive the FreeBSD serial console and editor's guest PTYs with bounded waits."""

import os
from pathlib import Path
import re
import selectors
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from pty_smoke import ESC, F3, F5, F9, TERMINAL_MODES

MAX_CONSOLE_BYTES = 2 * 1024 * 1024
TERM_RESTORED = rb"HIEWBIE_TERM_RESTORED"
GUEST_FAILURE = rb"(?:^|\n)HIEWBIE_GUEST_FAILED=([0-9]+)\r?\n"
SGR = rb"(?:\x1b\[[0-9;]*m)*"


class Console:
    def __init__(self, process, log):
        self.process = process
        self.log = log
        self.selector = selectors.DefaultSelector()
        self.selector.register(process.stdout, selectors.EVENT_READ)
        self.buffer = bytearray()
        self.received = 0

    def expect(self, pattern, timeout=15):
        deadline = time.monotonic() + timeout
        while True:
            match = re.search(pattern, self.buffer)
            failure = re.search(GUEST_FAILURE, self.buffer)
            if failure and (match is None or failure.start() < match.start()):
                raise RuntimeError(f"guest qualification exited with status {failure[1].decode('ascii')}")
            if match:
                received = bytes(self.buffer[:match.end()])
                del self.buffer[:match.end()]
                return received
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not self.selector.select(remaining):
                raise RuntimeError(f"guest console timed out waiting for {pattern!r}")
            chunk = os.read(self.process.stdout.fileno(), 65536)
            if not chunk:
                raise RuntimeError(f"guest console closed waiting for {pattern!r}")
            self.received += len(chunk)
            if self.received > MAX_CONSOLE_BYTES:
                raise RuntimeError("guest console exceeded output budget")
            self.log.write(chunk)
            self.log.flush()
            self.buffer.extend(chunk)

    def send(self, value):
        self.process.stdin.write(value)
        self.process.stdin.flush()

    def close(self):
        self.selector.close()
        if self.process.poll() is None:
            self.send(b"\x01x")  # Quit through QEMU's owned serial multiplexer.
            self.process.wait(timeout=5)


def expect_restoration(machine):
    output = machine.expect(TERM_RESTORED)
    for _, restored, name in TERMINAL_MODES:
        if restored not in output:
            raise RuntimeError(f"guest editor failed to restore {name}")


def qualify(machine):
    machine.expect(rb"login: ", timeout=120)
    machine.send(b"root\r")
    machine.expect(rb"root@[^\r\n]*# ", timeout=20)
    machine.send(
        b"stty -echo; (mount_cd9660 /dev/cd0 /mnt && /bin/sh /mnt/guest.sh prepare) "
        b"|| printf '\\nHIEWBIE_GUEST_FAILED=%s\\n' \"$?\"\r"
    )

    machine.expect(rb"HIEWBIE_DECODE", timeout=120)
    machine.expect(rb"EB" + SGR + rb" 00 C3")
    machine.send(b"\r")
    machine.expect(rb"jmps")
    machine.send(ESC)
    expect_restoration(machine)

    machine.expect(rb"HIEWBIE_EDIT")
    machine.expect(rb"00" + SGR + rb" 01 02 03")
    machine.send(F3)
    machine.expect(rb"EDITMODE")
    machine.send(b"7F" + F9)
    machine.expect(rb"Edit")
    machine.send(ESC)
    expect_restoration(machine)

    machine.expect(rb"HIEWBIE_CANCEL")
    machine.expect(rb"7F" + SGR + rb" 01 02 03")
    machine.send(F3)
    machine.expect(rb"EDITMODE")
    machine.send(b"AB" + ESC)
    machine.expect(rb"Edit")
    machine.send(ESC)
    expect_restoration(machine)

    machine.expect(rb"HIEWBIE_SPARSE")
    machine.expect(rb"sparse\.bin")
    machine.send(F5)
    machine.expect(rb"\x1b\[\?25h")
    machine.send(b"100000010\r")
    machine.expect(rb"A" + SGR + rb"FTER-4G-FREEBSD")
    machine.send(ESC)
    expect_restoration(machine)
    machine.expect(rb"\r?\nHIEWBIE_RUNTIME_JSON=\{[^\r\n]+\}\r?\n")
    machine.send(b"poweroff\r")
    machine.process.wait(timeout=30)
    if machine.process.returncode:
        raise RuntimeError(f"QEMU returned {machine.process.returncode}")


def main():
    guest, disk, iso, log = sys.argv[1:]
    if guest == "amd64":
        command = ["qemu-system-x86_64", "-machine", "q35,accel=tcg", "-cpu", "qemu64",
                   "-cdrom", iso, "-boot", "c"]
    elif guest == "arm64":
        command = ["qemu-system-aarch64", "-machine", "virt,accel=tcg", "-cpu", "cortex-a72",
                   "-bios", "/usr/share/qemu-efi-aarch64/QEMU_EFI.fd",
                   "-device", "virtio-scsi-device", "-drive", f"file={iso},if=none,media=cdrom,id=media",
                   "-device", "scsi-cd,drive=media"]
    else:
        raise SystemExit(f"unknown FreeBSD guest machine {guest!r}")
    with open(log, "wb") as evidence:
        process = subprocess.Popen(
            [
                *command,
                "-m", "1024", "-smp", "2", "-drive",
                f"file={disk},format=raw,if=virtio,snapshot=on",
                "-display", "none", "-serial", "mon:stdio",
                "-monitor", "none", "-nic", "none", "-no-reboot",
            ],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        )
        machine = Console(process, evidence)
        try:
            qualify(machine)
        finally:
            machine.close()


if __name__ == "__main__":
    main()
