"""Drive the FreeBSD serial console and editor's guest PTYs with bounded waits."""

import os
from pathlib import Path
import re
import selectors
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from pty_smoke import ESC, F2, F3, F4, F5, F9, F10, TERMINAL_MODES
from terminal_screen import TerminalScreen

MAX_CONSOLE_BYTES = 2 * 1024 * 1024
TERM_RESTORED = rb"HIEWBIE_TERM_RESTORED"
GUEST_FAILURE = rb"(?:^|\n)HIEWBIE_GUEST_FAILED=([0-9]+)\r?\n"
# From the device scenario to the first editor session the guest checks file
# metadata and runs the test suites and every example plugin.
SUITE_TIMEOUT_SECONDS = {
    "amd64": 120,
    # Full-system AArch64 TCG needs about two minutes for them.
    "arm64": 420,
}
SHUTDOWN_TIMEOUT_SECONDS = {
    "amd64": 30,
    # Full-system AArch64 TCG can take more than 30 seconds to finish an
    # orderly FreeBSD poweroff after all runtime evidence has been emitted.
    "arm64": 90,
}


class Console:
    def __init__(self, process, log):
        self.process = process
        self.log = log
        self.selector = selectors.DefaultSelector()
        self.selector.register(process.stdout, selectors.EVENT_READ)
        self.buffer = bytearray()
        self.received = 0
        self.screen = TerminalScreen(80, 25)

    def _check_failure(self):
        failure = re.search(GUEST_FAILURE, self.buffer)
        if failure:
            status = failure[1].decode("ascii")
            raise RuntimeError(f"guest qualification exited with status {status}")

    def _receive(self, deadline, description):
        """Record the next console output. Returns false once QEMU closed it."""
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not self.selector.select(remaining):
            raise RuntimeError(f"guest console timed out waiting for {description}")
        chunk = os.read(self.process.stdout.fileno(), 65536)
        if not chunk:
            return False
        self.received += len(chunk)
        if self.received > MAX_CONSOLE_BYTES:
            raise RuntimeError("guest console exceeded output budget")
        self.log.write(chunk)
        self.log.flush()
        self.buffer.extend(chunk)
        self.screen.feed(chunk)
        return True

    def _read(self, deadline, description):
        if not self._receive(deadline, description):
            raise RuntimeError(f"guest console closed waiting for {description}")

    def wait_for_poweroff(self, timeout):
        """Wait for QEMU to exit and record what the guest prints until then.

        An unread console would fill its pipe and stop QEMU, and the log would
        not say how far a shutdown came.
        """
        deadline = time.monotonic() + timeout
        self._check_failure()
        while self._receive(deadline, "the guest to power off"):
            self._check_failure()
        self.process.wait(timeout=5)
        if self.process.returncode:
            raise RuntimeError(f"QEMU returned {self.process.returncode}")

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
            self._read(deadline, repr(pattern))

    def expect_screen(self, expected, timeout=15):
        deadline = time.monotonic() + timeout
        while True:
            self._check_failure()
            if self.screen.contains(expected):
                return
            self._read(deadline, f"screen text {expected!r}")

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


def exercise_geom_device(machine):
    line = machine.expect(rb"HIEWBIE_GEOM_NODE=/dev/md[0-9]+\r?\n", timeout=120)
    match = re.search(rb"HIEWBIE_GEOM_NODE=(/dev/md[0-9]+)", line)
    node = match[1]
    for action in (b"CANCEL", b"WRITE"):
        machine.expect(rb"HIEWBIE_GEOM_" + action)
        machine.expect_screen("regular.bin")
        machine.send(F9)
        machine.expect_screen("Files")
        # Alt+F3 lists the devices as HIEW does; F3 there types a path.
        machine.send(b"\x1b[1;3R")
        machine.expect_screen(" Devices ")
        machine.send(F3)
        machine.expect_screen("Path  ")
        machine.send(node + F3)
        machine.expect_screen("advisory lock")
        machine.expect_screen("Sector  logical 512")
        machine.send(b"\r")
        machine.expect_screen("Device RW")
        machine.send(F4 + F2)
        machine.expect_screen("48 49 45 57")
        machine.send(F3 + b"A5")
        machine.expect_screen("EDITMODE")
        machine.send(F9)
        machine.expect_screen("Write sectors in place")
        if action == b"CANCEL":
            machine.send(ESC)
            machine.expect_screen("Pending edits retained")
            machine.send(ESC)
        else:
            machine.send(b"y")
            machine.expect_screen("A5 49 45 57")
        machine.expect_screen("Quit")
        machine.send(F10)
        expect_restoration(machine)


def expect_suites(machine, timeout):
    """Wait until the suites end, and print how much of the limit they took."""
    start = time.monotonic()
    machine.expect(rb"HIEWBIE_DECODE", timeout=timeout)
    print(f"Guest suites took {time.monotonic() - start:.0f} of {timeout} seconds.", flush=True)


def qualify(machine, suite_timeout, shutdown_timeout):
    machine.expect(rb"login: ", timeout=120)
    machine.send(b"root\r")
    machine.expect(rb"root@[^\r\n]*# ", timeout=20)
    # The shell may drop keys typed before its next prompt, so the same command
    # powers the guest off.
    machine.send(
        b"stty -echo; (mount_cd9660 /dev/cd0 /mnt && /bin/sh /mnt/guest.sh prepare && poweroff) "
        b"|| printf '\\nHIEWBIE_GUEST_FAILED=%s\\n' \"$?\"\r"
    )

    exercise_geom_device(machine)
    expect_suites(machine, suite_timeout)
    machine.expect_screen("EB 00 C3")
    machine.send(b"\r")
    machine.expect(rb"jmps")
    machine.send(ESC)
    expect_restoration(machine)

    machine.expect(rb"HIEWBIE_EDIT")
    machine.expect_screen("00 01 02 03")
    machine.send(F3)
    machine.expect(rb"EDITMODE")
    machine.send(b"7F" + F9)
    # This PTY runs as nobody. Even an ordinary file is indistinguishable
    # from one with a hidden system attribute.
    risk = "Replacement may lose hidden system xattrs."
    machine.expect_screen(risk)
    machine.send(ESC)
    machine.expect_screen("Save canceled")
    machine.send(F9)
    machine.expect_screen(risk)
    machine.send(b"\x1bs")
    machine.expect_screen("Save Copy As")
    machine.send(b"edit-copy.bin\r")
    machine.expect_screen("copy saved")
    machine.send(F9)
    machine.expect_screen(risk)
    machine.send(b"y")
    machine.expect_screen("3Edit")
    machine.send(ESC)
    expect_restoration(machine)

    machine.expect(rb"HIEWBIE_CANCEL")
    machine.expect_screen("7F 01 02 03")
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
    machine.expect_screen("AFTER-4G-FREEBSD")
    machine.send(ESC)
    expect_restoration(machine)
    machine.expect(rb"\r?\nHIEWBIE_RUNTIME_JSON=\{[^\r\n]+\}\r?\n")
    machine.wait_for_poweroff(shutdown_timeout)


def guest_command(guest, iso, accel):
    """The QEMU machine for a guest. KVM runs the x64 guest on the host CPU."""
    if accel not in {"tcg", "kvm"}:
        raise SystemExit(f"HIEWBIE_QEMU_ACCEL must be tcg or kvm, not {accel!r}")
    if guest == "amd64":
        cpu = "host" if accel == "kvm" else "qemu64"
        return ["qemu-system-x86_64", "-machine", f"q35,accel={accel}", "-cpu", cpu,
                "-cdrom", iso, "-boot", "c"]
    if guest == "arm64":
        # GitHub's ARM64 runners have no KVM, so this guest stays emulated.
        if accel != "tcg":
            raise SystemExit("the ARM64 FreeBSD guest runs only under TCG")
        return ["qemu-system-aarch64", "-machine", "virt,accel=tcg", "-cpu", "cortex-a72",
                "-bios", "/usr/share/qemu-efi-aarch64/QEMU_EFI.fd",
                "-device", "virtio-scsi-device", "-drive", f"file={iso},if=none,media=cdrom,id=media",
                "-device", "scsi-cd,drive=media"]
    raise SystemExit(f"unknown FreeBSD guest machine {guest!r}")


def main():
    guest, disk, iso, log = sys.argv[1:]
    command = guest_command(guest, iso, os.environ.get("HIEWBIE_QEMU_ACCEL", "tcg"))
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
            qualify(machine, SUITE_TIMEOUT_SECONDS[guest], SHUTDOWN_TIMEOUT_SECONDS[guest])
        finally:
            machine.close()


if __name__ == "__main__":
    main()
