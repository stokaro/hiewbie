#!/usr/bin/env python3
"""Inject recoverable faults and a slow replacement in a disposable editor PTY."""

from __future__ import annotations

import argparse
import errno
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from pty_smoke import (DOWN, ESC, F2, F3, F4, F5, F7, F9, F10, FIXTURE_BYTES, HEIGHT, HOME, PAGE_DOWN,
                       PAGE_UP, UP, WIDTH, PtySession, SmokeFailure, fixture)


def build_injector(root: Path) -> dict[str, str]:
    source = Path(__file__).with_suffix(".c")
    mac = sys.platform == "darwin"
    library = root / ("faults.dylib" if mac else "faults.so")
    compiler = [os.environ.get("CC", "cc"), "-Wall", "-Wextra", "-Werror"]
    flags = ["-dynamiclib"] if mac else ["-shared", "-fPIC"]
    subprocess.run([*compiler, *flags, "-o", str(library), str(source), *([] if mac else ["-ldl"])],
                   check=True, timeout=30)
    return {"DYLD_INSERT_LIBRARIES" if mac else "LD_PRELOAD": str(library)}


def new_session(binary: Path, directory: Path, name: str, environment: dict[str, str]) -> tuple[PtySession, int]:
    path, mtime = fixture(directory)
    path = path.rename(directory / "lifecycle.bin")
    (directory / "hiew8.ini").write_text("[HiewIni 5.03]\nMouse = On\n", encoding="ascii")
    return PtySession(binary, path, name, kitty_keyboard=True, editor_environment=environment), mtime


def finish(session: PtySession, status: int = 0, diagnostic: bytes | None = None) -> None:
    session.finish(status, check_shell=True)
    for entered, restored in ((b"\x1b[?1002h", b"\x1b[?1002l"), (b"\x1b[?1006h", b"\x1b[?1006l"),
                              (b"\x1b[>15u", b"\x1b[<1u"), (b"\x1b[?1004h", b"\x1b[?1004l")):
        if entered not in session.output or session.output.rfind(restored) <= session.output.rfind(entered):
            session.fail(f"missing negotiation or restoration for {entered!r}")
    if diagnostic is not None:
        diagnostic_position = session.output.rfind(b"terminal error: " + diagnostic)
        if diagnostic_position <= session.output.rfind(b"\x1b[?1049l"):
            session.fail(f"original diagnostic missing after alternate-screen restoration: {diagnostic!r}")


def wait_for_marker(session: PtySession, marker: Path, *, present: bool) -> None:
    deadline = time.monotonic() + 2
    while marker.exists() != present:
        if time.monotonic() >= deadline or session.poll_editor() is not None:
            session.fail(f"fault injector did not reach {marker.name}")
        session.read_available(0.025)


def terminal_io_faults(binary: Path, root: Path, environment: dict[str, str]) -> None:
    io_error = os.strerror(errno.EIO).encode()
    cases = [("render", b"\t", io_error)]
    if sys.platform == "darwin":
        cases.extend([("read", b"\x1d", io_error), ("eof", b"\x1c", b"terminal input closed")])
    for name, key, diagnostic in cases:
        directory = root / name
        session, mtime = new_session(binary, directory, name, environment)
        with session:
            session.send(F7, "Acquire the Search cursor", expect_output=b"ASCII:")
            if name == "render":
                (directory / ".fail-frame").touch()
            session.send(key, "Inject the terminal failure", expect_exit=True)
            finish(session, 1, diagnostic)
            session.expect_file(FIXTURE_BYTES, mtime_ns=mtime)
        print(f"PASS: {name} failure preserves the diagnostic and restores the shell")


def save_fault(binary: Path, directory: Path, environment: dict[str, str]) -> None:
    session, mtime = new_session(binary, directory, "failed replacement", environment)
    with session:
        session.resize(132, 35)
        session.send(F3 + b"4E", "Edit the first byte without saving")
        (directory / ".fail-replacement").touch()
        diagnostic = os.strerror(errno.ENOSPC).encode()
        session.send(F9, "Fail the original file replacement", expect_output=diagnostic)
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime)
        session.send(ESC, "Discard the pending edit after the save error")
        session.send(F10, "Exit the editor", expect_exit=True)
        finish(session)
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime)
    print("PASS: failed replacement shows the disk error and leaves the source intact")


def slow_save(binary: Path, directory: Path, environment: dict[str, str], *, fail_render: bool) -> None:
    session, mtime = new_session(binary, directory, "held replacement", environment)
    expected = bytearray(b"N" + FIXTURE_BYTES[1:])
    with session:
        session.send(F3 + b"4E", "Stage an overwrite of the first byte")
        pause = directory / ".pause-replacement"
        pause.touch()
        try:
            before = len(session.output)
            session.send(F9, "Hold the replacement syscall",
                         expect_output=b"Finishing file replacement")
            save_updates = session.output[before:]
            written_rows = {int(row) for row in re.findall(rb"\x1b\[([0-9]+);[0-9]+H", save_updates)}
            if b"\x1b[2J" in save_updates or written_rows != {HEIGHT}:
                session.fail(f"slow save changed rows outside the command bar: {written_rows}")
            wait_for_marker(session, directory / ".replacing", present=True)
            if fail_render:
                marker = directory / ".fail-frame"
                marker.touch()
                session.set_size(100, 35)
                wait_for_marker(session, marker, present=False)
            else:
                previous_output = len(session.output)
                session.resize(100, 35)
                if b"Finishing file replacement" not in session.output[previous_output:]:
                    session.fail("the pending save did not redraw at the new size")
                session.send(ESC, "Consume late Escape", require_output=False)
                session.send(F5, "Defer Goto", require_output=False)
            session.expect_file(FIXTURE_BYTES, mtime_ns=mtime)
            if session.poll_editor() is not None:
                session.fail("the editor exited before joining the file worker")
        finally:
            pause.unlink(missing_ok=True)
        if fail_render:
            finish(session, 1, os.strerror(errno.EIO).encode())
        else:
            session.settle(require_output=True, output_marker=(previous_output, b"\x1b[2;2H"))
            session.send(b"10\r", "Confirm the deferred Goto")
            session.send(F3 + b"55", "Edit at the deferred destination")
            session.send(F9, "Save the second edit", commit_path=session.fixture)
            expected[0x10] = 0x55
            session.send(F10, "Exit after the saved edit", expect_exit=True)
            finish(session)
        session.expect_file(bytes(expected))
    print("PASS: renderer failure joins the write" if fail_render else
          "PASS: slow replacement redraws on resize, replays Goto, and saves the exact byte")


def slow_viewport(binary: Path, directory: Path, environment: dict[str, str]) -> None:
    """Delay every read of the viewed file while paging keys are queued."""
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "lifecycle.bin"
    contents = bytes(index % 251 for index in range(64 * 1024))
    path.write_bytes(contents)
    session = PtySession(binary, path, "slow viewport", kitty_keyboard=True, editor_environment=environment)
    with session:
        session.send(F4 + F2, "Select Hex mode", expect_output=b"PutBlk")
        log = directory / ".slow-read"
        log.touch()
        try:
            screen = TerminalScreen(WIDTH, HEIGHT)
            screen.feed(session.output)
            fed = len(session.output)
            started = time.monotonic()
            session.send(PAGE_DOWN * 4 + UP, "Queue paging while each viewport read is slow",
                         require_output=False, wait_for_quiet=False)
            # Four Hex pages of 23 rows, then one row back: 4 * 368 - 16.
            deadline = time.monotonic() + 10
            while True:
                screen.feed(session.output[fed:])
                fed = len(session.output)
                if "000005B0" in screen.lines()[0]:
                    break
                if time.monotonic() >= deadline or session.poll_editor() is not None:
                    session.fail(f"queued paging did not reach 5B0h: {screen.lines()[0]!r}")
                session.read_available(0.05)
            elapsed = time.monotonic() - started
            reads = log.stat().st_size
        finally:
            log.unlink(missing_ok=True)
        # One frame per event, and each Hex frame reads one viewport window.
        if not 5 <= reads <= 10:
            session.fail(f"five queued keys caused {reads} slow viewport reads")
        if elapsed < 0.5:
            session.fail(f"the injected read delay did not apply: {elapsed:.3f}s")
        session.send(F10, "Exit after the slow reads", expect_exit=True)
        session.finish(0, check_shell=True)
        session.expect_file(contents)
    print(f"PASS: five queued keys applied in order over {reads} slow reads in {elapsed:.2f}s")


def reserved_original_offer(binary: Path, directory: Path, environment: dict[str, str]) -> None:
    """Stop a fallback F9 before its link, then take the Recovery offer from
    the command line, Files and History (H05-03, EDIT-016, EDIT-017)."""
    directory.mkdir()
    source = directory / "lifecycle.bin"
    other = directory / "other.bin"
    source.write_bytes(FIXTURE_BYTES)
    other.write_bytes(b"other bytes")
    original = source.stat().st_ino
    staged = b"N" + FIXTURE_BYTES[1:]
    reserved = sorted([".hiewbie-recovery-*", ".hiewbie-reserve-*", ".hiewbie-reserve-*/original",
                       ".hiewbie-reserve-*/ready", ".hiewbie-save-*", "other.bin"])
    restored = sorted([".hiewbie-recovery-*", ".hiewbie-save-*", "lifecycle.bin", "other.bin"])
    cleared = ["lifecycle.bin", "other.bin"]

    def entries() -> list[str]:
        names = []
        for entry in directory.iterdir():
            name = entry.name
            if name.startswith(".hiewbie-reserve-"):
                names.extend(f".hiewbie-reserve-*/{inner.name}" for inner in entry.iterdir())
            for prefix in (".hiewbie-recovery-", ".hiewbie-reserve-", ".hiewbie-save-"):
                if name.startswith(prefix):
                    name = prefix + "*"
            names.append(name)
        return sorted(names)

    def expect_entries(expected: list[str], step: str) -> None:
        if entries() != expected:
            raise SmokeFailure(f"{step}: unexpected entries {entries()}")

    def expect_restored(step: str) -> None:
        expect_entries(restored, step)
        if source.read_bytes() != FIXTURE_BYTES or source.stat().st_ino != original:
            raise SmokeFailure(f"{step}: the original file is not back at its path")

    def clear_recovery() -> None:
        result = subprocess.run([str(binary), "--clear-recovery", "--", source.name], cwd=directory,
                                capture_output=True, timeout=10)
        if result.returncode != 0 or b"Recovery record cleared" not in result.stdout:
            raise SmokeFailure(f"--clear-recovery failed: {result.stderr[-400:]!r}")
        expect_entries(cleared, "Clear after the restore")

    def stop_before_link() -> None:
        markers = [directory / ".no-exchange", directory / ".pause-link"]
        for marker in markers:
            marker.touch()
        try:
            with PtySession(binary, source, "stop a fallback F9 before its link",
                            editor_environment=environment) as session:
                session.send(F3 + b"4E", "Edit the first byte")
                session.steps.append("Start F9 without an exchange")
                if os.write(session.master, F9) != len(F9):
                    session.fail("incomplete F9 write to the PTY")
                wait_for_marker(session, directory / ".linking", present=True)
                session.crash_editor()
        finally:
            for marker in [*markers, directory / ".linking"]:
                marker.unlink(missing_ok=True)
        expect_entries(reserved, "Stop before the link")
        reservation = next(directory.glob(".hiewbie-reserve-*"))
        if (reservation / "original").read_bytes() != FIXTURE_BYTES or (reservation / "ready").read_bytes() != staged:
            raise SmokeFailure("the stopped save left other bytes in its reservation")

    with PtySession(binary, other, "Recovery offer from Files and History", session_seconds=60) as lists:
        lists.send(F9, "Open Files", expect_output=b">UP---DIR<")
        lists.send(F10 + PAGE_UP + source.name.encode() + b"\r" + HOME + DOWN, "Select lifecycle.bin")
        stop_before_link()

        # The command line, from #903: Esc exits and names the reservation.
        with PtySession(binary, source, "Recovery offer at startup") as startup:
            startup.wait_for_screen("Move it back", "the startup offer was not shown")
            startup.send(ESC, "Keep the original reserved", expect_exit=True)
            startup.finish(1)
            if b"The original file is still in" not in startup.output:
                startup.fail("the startup refusal did not name the reservation")
        expect_entries(reserved, "Esc at startup")

        lists.send(b"\r", "Open the emptied Files entry")
        lists.wait_for_screen("Move it back", "the window did not offer the original file")
        lists.wait_for_screen("lifecycle.bin is missing.", "Files did not name the missing file")
        lists.send(ESC, "Keep the original reserved", expect_output=b".hiewbie-reserve-")
        lists.wait_for_screen("lifecycle.bin is missing. The original file is still in",
                              "Files did not report the reservation")
        expect_entries(reserved, "Esc in Files")
        lists.send(ESC, "Dismiss the message")
        lists.send(b"\r", "Open the entry again")
        lists.wait_for_screen("Move it back", "the window did not offer the original file")
        lists.send(b"y", "Move the original back", expect_output=b"Original file moved back")
        expect_restored("Y in Files")
        clear_recovery()

        lists.open_file(b"\t", "Return to other.bin", "other.bin")
        stop_before_link()
        lists.send(b"\x08", "Open History", expect_output=b"Mode  Offset")
        lists.send(HOME, "Select lifecycle.bin")
        lists.send(b"\r", "Open the emptied visit")
        lists.wait_for_screen("Move it back", "the window did not offer the original file")
        lists.send(b"n", "Keep the original reserved", expect_output=b".hiewbie-reserve-")
        expect_entries(reserved, "N in History")
        lists.send(ESC, "Dismiss the message")
        lists.send(b"\r", "Open the visit again")
        lists.wait_for_screen("Move it back", "the window did not offer the original file")
        lists.send(b"y", "Move the original back", expect_output=b"Original file moved back")
        expect_restored("Y in History")
        lists.send(F10, "Exit the restored file", expect_exit=True)
        lists.finish(0)
    clear_recovery()
    if source.read_bytes() != FIXTURE_BYTES or other.read_bytes() != b"other bytes":
        raise SmokeFailure("the offer changed the bytes of a file")
    print("PASS: a fallback F9 stopped before its link is offered back from the command line, Files and History")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    binary = parser.parse_args().binary.resolve()
    if sys.platform not in ("darwin", "linux"):
        parser.error("this fault injector supports macOS and Linux")
    if not binary.is_file() or not os.access(binary, os.X_OK):
        parser.error(f"binary is missing or not executable: {binary}")
    try:
        with tempfile.TemporaryDirectory(prefix="hiewbie-lifecycle-", dir="/tmp") as temporary:
            root = Path(temporary)
            environment = build_injector(root)
            terminal_io_faults(binary, root, environment)
            save_fault(binary, root / "save-error", environment)
            slow_save(binary, root / "resize", environment, fail_render=False)
            slow_save(binary, root / "worker-render-error", environment, fail_render=True)
            slow_viewport(binary, root / "slow-viewport", environment)
            reserved_original_offer(binary, root / "reserved-original", environment)
    except (OSError, SmokeFailure, subprocess.SubprocessError) as error:
        print(f"PTY lifecycle test failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
