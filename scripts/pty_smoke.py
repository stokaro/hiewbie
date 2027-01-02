#!/usr/bin/env python3
"""Exercise the native editor through a real Unix PTY using only the stdlib.

Run after `cargo build --package hiewbie --locked`:
    python3 scripts/pty_smoke.py --binary target/debug/hiewbie

`--jobs 2` splits the scenarios between two processes. Optionally write an asciicast v2 recording of the successful edit/save scenario:
    python3 scripts/pty_smoke.py --binary target/debug/hiewbie \
        --record docs/recordings/native-editor.cast

Fixtures are generated, all subprocesses and output buffers are bounded, and
only the owned PTY is modified. This is Unix PTY evidence, not Windows ConPTY
coverage or evidence for individual graphical terminal applications.
"""

from __future__ import annotations

import argparse
import base64
import codecs
from collections.abc import Callable, Iterable, Iterator
import contextlib
import errno
import functools
import hashlib
import http.server
import inspect
import json
from itertools import count
import os
import re
from pathlib import Path
import select
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import threading
import time
from typing import TYPE_CHECKING
import zipfile
import zlib

from patch_verify import apply_patch as reproduce_patch
from hxe import manifest as hxe_manifest, module_bytes as hxe_module, pack_fixture

if TYPE_CHECKING:
    from terminal_screen import TerminalScreen

if os.name == "posix":
    import fcntl
    import pty
    import termios


WIDTH = 80
HEIGHT = 25
SESSION_SECONDS = 20.0
ACTION_SECONDS = 2.0
EXIT_SECONDS = 5.0
# The supervisor outlives its session deadline by this much before it ends
# the editor, so the harness reports the timeout first.
SUPERVISOR_GRACE_SECONDS = 5.0
# A commit waits for the recovery checkpoint flush and atomic replacement.
# Hosted macOS runners occasionally take longer than an ordinary action.
COMMIT_SECONDS = 10.0
STARTUP_ANALYSIS_SECONDS = 10.0
NATIVE_CANCEL_SECONDS = 1.0
MAX_OUTPUT_BYTES = 512 * 1024
FAILURE_TAIL_BYTES = 4096
ACTIVE_READ_BYTES = 512
FIXTURE_BYTES = bytes(range(256)) * 4
FIXTURE_NAME = "данные-é.bin"

ESC = b"\x1b"
F1 = b"\x1bOP"
F2 = b"\x1bOQ"
F3 = b"\x1bOR"
F4 = b"\x1bOS"
F5 = b"\x1b[15~"
F6 = b"\x1b[17~"
F7 = b"\x1b[18~"
F8 = b"\x1b[19~"
ALT_F4 = b"\x1b[1;3S"
ALT_F5 = b"\x1b[15;3~"
ALT_F6 = b"\x1b[17;3~"
ALT_F8 = b"\x1b[19;3~"
F9 = b"\x1b[20~"
F10 = b"\x1b[21~"
F11 = b"\x1b[23~"
SHIFT_F7 = b"\x1b[18;2~"
KITTY_ESC = b"\x1b[27u"
UP = b"\x1b[A"
DOWN = b"\x1b[B"
LEFT = b"\x1b[D"
RIGHT = b"\x1b[C"
HOME = b"\x1b[H"
END = b"\x1b[F"
PAGE_UP = b"\x1b[5~"
PAGE_DOWN = b"\x1b[6~"
BACKSPACE = b"\x7f"
CTRL_E = b"\x05"
CTRL_G = b"\x07"
CTRL_S = b"\x13"
CTRL_T = b"\x14"
CTRL_U = b"\x15"
PASTE = b"\x1b[200~AA\x13\x1b[20~\x1bZZ\x1b[201~"

LEAVE_ALTERNATE_SCREEN = b"\x1b[?1049l"
TERMINAL_MODES = (
    (b"\x1b[?1049h", LEAVE_ALTERNATE_SCREEN, "alternate screen"),
    (b"\x1b[?2004h", b"\x1b[?2004l", "bracketed paste"),
    (b"\x1b[?25l", b"\x1b[?25h", "cursor visibility"),
)
EDITOR_STOPPED = 0x10000
EDITOR_SIGNALS = {
    b"S": signal.SIGTSTP,
    b"C": signal.SIGCONT,
    b"T": signal.SIGTERM,
    b"I": signal.SIGINT,
    b"H": signal.SIGHUP,
}
CURSOR_VISIBILITY = re.compile(rb"\x1b\[\?25[hl]")
CELL_DIFF_END = b"\x1b[39m\x1b[49m\x1b[59m\x1b[0m"


def bracketed_paste(data: bytes) -> bytes:
    return b"\x1b[200~" + data + b"\x1b[201~"


def catalog_command_keys(command_id: str) -> bytes:
    """Open Commands and submit a complete ID as one filter change.

    Redrawing the command list after every character of a long ID can
    consume the action deadline before the editor reaches Enter.
    """
    return F1 + b"/" + bracketed_paste(command_id.encode("ascii")) + b"\r"


def extension_command_keys(name: str) -> bytes:
    return catalog_command_keys(f"extension.{name}")


CTRL_F10 = b"\x1b[21;5~"


def save_state(session: "PtySession", label: str, **options) -> None:
    """Ctrl+F10 asks for the state file name, as in HIEW."""
    session.send(CTRL_F10, f"{label}: name the state file", expect_output=b"Save state file name")
    session.send(b"\r", label, **options)


class SmokeFailure(RuntimeError):
    """A failed observable editor or terminal invariant."""


def file_stat(path: Path) -> os.stat_result | None:
    try:
        return path.stat()
    except FileNotFoundError:
        return None


def publication_redrawn(output: bytearray, start: int) -> bool:
    """Wait for the settled frame after all observed publication notices.

    The terminal backend resets styles at the end of each nonempty cell diff.
    A finishing or published notice must be followed by the cell changes that
    remove it after the scoped writer has joined.
    """
    notice = max(
        output.rfind(marker, start)
        for marker in (b"Finishing", b"Published")
    )
    if notice < 0:
        return True
    frame_end = output.find(CELL_DIFF_END, notice)
    return frame_end != -1 and output.find(CELL_DIFF_END, frame_end + len(CELL_DIFF_END)) != -1


def child_session() -> None:
    """Give the supervisor a controlling terminal and its own process group.

    This pre-exec hook only calls Unix session/terminal APIs. The harness is
    single-threaded, and stdin already refers to the slave PTY at this point.
    """
    os.setsid()
    fcntl.ioctl(0, termios.TIOCSCTTY, 0)


def supervise_editor(
    status_fd: int, release_fd: int, session_seconds: float, arguments: list[str]
) -> int:
    """Own the controlling session until the parent validates terminal cleanup.

    Darwin revokes a controlling terminal when its session leader exits. The
    editor therefore inherits this supervisor's session and foreground group.
    Only the supervisor inherits these pipes. It reports stops and the exact
    signed exit status, relays test signals, and waits for validation. EOF cancels.
    The parent passes its remaining session time, which may exceed the default.
    """
    editor: subprocess.Popen[bytes] | None = None
    deadline = time.monotonic() + session_seconds + SUPERVISOR_GRACE_SECONDS
    reported = False
    try:
        editor = subprocess.Popen(arguments, close_fds=True)
        while time.monotonic() < deadline:
            if editor.returncode is None:
                pid, wait_status = os.waitpid(editor.pid, os.WNOHANG | os.WUNTRACED)
                if pid and os.WIFSTOPPED(wait_status):
                    os.write(status_fd, struct.pack("!i", EDITOR_STOPPED))
                elif pid:
                    editor.returncode = os.waitstatus_to_exitcode(wait_status)
            if editor.returncode is not None and not reported:
                # Four bytes fit atomically in the status pipe.
                os.write(status_fd, struct.pack("!i", editor.returncode))
                os.close(status_fd)
                status_fd = -1
                reported = True
            ready, _, _ = select.select([release_fd], [], [], 0.025)
            if ready:
                command = os.read(release_fd, 1)
                if command == b"K" and not reported:
                    editor.kill()
                    continue
                if command in EDITOR_SIGNALS and not reported:
                    with contextlib.suppress(ProcessLookupError):
                        editor.send_signal(EDITOR_SIGNALS[command])
                    continue
                if reported and command == b"Q":
                    return subprocess.run(
                        ["/bin/sh", "-c", 'IFS= read -r line && [ "$line" = lifecycle ] && printf "shell-ready\\n"'],
                        timeout=1.0,
                        check=False,
                    ).returncode
                return 0 if reported and command == b"V" else 1
        return 1
    finally:
        # Parent cancellation closes release_fd's writer. Reap the editor before
        # exiting the controlling session; a group-kill remains the outer bound.
        if editor is not None and editor.poll() is None:
            editor.terminate()
            try:
                editor.wait(timeout=1.0)
            except subprocess.TimeoutExpired:
                editor.kill()
                editor.wait(timeout=1.0)
        for descriptor in (status_fd, release_fd):
            if descriptor >= 0:
                os.close(descriptor)


class PtySession:
    def __init__(
        self,
        binary: Path,
        fixture: Path,
        name: str,
        *,
        read_only: bool = False,
        record: bool = False,
        start_in_picker: bool = False,
        additional_files: tuple[str, ...] = (),
        editor_options: tuple[str, ...] | None = None,
        kitty_keyboard: bool = False,
        answer_keyboard_query: bool = True,
        answer_device_attributes: bool = True,
        cursor_status: tuple[int, bool] | None = None,
        inherited_private_modes: tuple[int, ...] = (),
        wait_for_startup: bool = True,
        editor_environment: dict[str, str] | None = None,
        session_seconds: float = SESSION_SECONDS,
        startup_input: bytes = b"",
        late_input: bytes = b"",
    ) -> None:
        self.binary = binary
        self.fixture = fixture
        self.name = name
        self.read_only = read_only
        self.record = record
        self.start_in_picker = start_in_picker
        self.additional_files = additional_files
        if editor_options is None:
            # Most editor scenarios exercise Hex. Picker and argument tests
            # exercise their own startup policies.
            editor_options = () if start_in_picker or additional_files else ("--mode", "hex")
        self.editor_options = editor_options
        self.kitty_keyboard = kitty_keyboard
        self.answer_keyboard_query = answer_keyboard_query
        self.answer_device_attributes = answer_device_attributes
        self.cursor_status = cursor_status
        self.inherited_private_modes = inherited_private_modes
        inherited_sequences = {f"\x1b[?{number}h".encode() for number in inherited_private_modes}
        self.session_modes = tuple(mode for mode in TERMINAL_MODES if mode[0] not in inherited_sequences)
        self.wait_for_startup = wait_for_startup
        self.editor_environment = editor_environment
        self.keyboard_query_answered = False
        self.last_device_reply = 0
        # Send typeahead with the first terminal reply, before the editor can
        # draw a file-specific prompt. No timer or scheduling race is needed.
        self.startup_input = startup_input
        # What the terminal sent before it saw the end of the session.
        self.late_input = late_input
        self.master: int | None = None
        self.slave: int | None = None
        self.process: subprocess.Popen[bytes] | None = None
        self.status_reader: int | None = None
        self.release_writer: int | None = None
        self.status_bytes = bytearray()
        self.editor_returncode: int | None = None
        self.editor_stopped = False
        self.original_termios: list | None = None
        self.output = bytearray()
        self.last_action_output_start = 0
        self.last_output = time.monotonic()
        self.events: list[list] = []
        self.steps: list[str] = []
        self.decoder = codecs.getincrementaldecoder("utf-8")("replace")
        self.started = time.monotonic()
        self.deadline = self.started + session_seconds

    def __enter__(self) -> PtySession:
        try:
            self.master, self.slave = pty.openpty()
            self.set_size(WIDTH, HEIGHT)
            self.original_termios = termios.tcgetattr(self.slave)
            os.set_blocking(self.master, False)
            arguments = [str(self.binary), *self.editor_options]
            if self.read_only:
                arguments.append("--read-only")
            if not self.start_in_picker:
                arguments.extend(["--", self.fixture.name, *self.additional_files])
            if self.editor_environment:
                overrides = [f"{key}={value}" for key, value in self.editor_environment.items()]
                arguments = ["/usr/bin/env", *overrides, *arguments]
            environment = dict(os.environ, TERM="xterm-256color")
            # The controlled terminal/recording has a stable color capability.
            environment.pop("NO_COLOR", None)
            self.status_reader, status_writer = os.pipe()
            release_reader, self.release_writer = os.pipe()
            os.set_blocking(self.status_reader, False)
            try:
                self.process = subprocess.Popen(
                    [
                        sys.executable,
                        str(Path(__file__).resolve()),
                        "--pty-supervisor",
                        str(status_writer),
                        str(release_reader),
                        f"{max(0.0, self.deadline - time.monotonic()):.3f}",
                        *arguments,
                    ],
                    stdin=self.slave,
                    stdout=self.slave,
                    stderr=self.slave,
                    cwd=self.fixture.parent,
                    env=environment,
                    preexec_fn=child_session,
                    close_fds=True,
                    pass_fds=(status_writer, release_reader),
                )
            finally:
                os.close(status_writer)
                os.close(release_reader)
            if self.wait_for_startup:
                self.wait_started()
            return self
        except BaseException:
            self.close()
            raise

    def __exit__(self, *_exc: object) -> None:
        self.close()

    def fail(self, message: str) -> None:
        tail = bytes(self.output[-FAILURE_TAIL_BYTES:]).decode("utf-8", "replace")
        recent = " -> ".join(self.steps[-8:]) or "startup"
        raise SmokeFailure(
            f"{self.name}: {message}\n"
            f"Recent actions: {recent}\n"
            f"PTY output tail (escaped, at most {FAILURE_TAIL_BYTES} bytes):\n{tail!r}"
        )

    def event(self, kind: str, text: str) -> None:
        if self.record and text:
            self.events.append([round(time.monotonic() - self.started, 6), kind, text])

    def poll_editor(self) -> int | None:
        """Read the editor status independently of its deliberately live owner."""
        if self.status_reader is not None:
            while len(self.status_bytes) < 4:
                try:
                    chunk = os.read(self.status_reader, 4 - len(self.status_bytes))
                except BlockingIOError:
                    break
                except InterruptedError:
                    continue
                if not chunk:
                    self.fail("PTY supervisor closed its pipe without an editor exit status")
                self.status_bytes.extend(chunk)
            if len(self.status_bytes) == 4:
                status = struct.unpack("!i", self.status_bytes)[0]
                self.status_bytes.clear()
                if status == EDITOR_STOPPED:
                    self.editor_stopped = True
                else:
                    self.editor_returncode = status
                    os.close(self.status_reader)
                    self.status_reader = None
        if self.process is None or self.process.poll() is not None:
            self.fail("PTY supervisor exited before terminal restoration was validated")
        return self.editor_returncode

    def read_available(self, wait: float = 0.0, *, max_bytes: int | None = None) -> int:
        if self.master is None:
            return 0
        ready, _, _ = select.select([self.master], [], [], max(0.0, wait))
        if not ready:
            return 0
        read = 0
        while max_bytes is None or read < max_bytes:
            try:
                size = 65536 if max_bytes is None else min(65536, max_bytes - read)
                chunk = os.read(self.master, size)
            except BlockingIOError:
                break
            except InterruptedError:
                continue
            except OSError as error:
                if error.errno == errno.EIO:
                    break
                raise
            if not chunk:
                break
            read += len(chunk)
            if len(self.output) + len(chunk) > MAX_OUTPUT_BYTES:
                self.fail(f"terminal output exceeded {MAX_OUTPUT_BYTES} bytes")
            self.output.extend(chunk)
            self.last_output = time.monotonic()
            self.event("o", self.decoder.decode(chunk))
            if (
                self.keyboard_query_answered
                and self.answer_device_attributes
                and b"\x1b[c" in self.output[-len(chunk) - 2:]
            ):
                os.write(self.master, self.late_input + b"\x1b[?62;52;c")
                self.last_device_reply = len(self.output)
            if (
                self.answer_keyboard_query
                and not self.keyboard_query_answered
                and b"\x1b[?u\x1b[c" in self.output
            ):
                self.keyboard_query_answered = True
                reply = b"\x1b[?62;52;c" if self.answer_device_attributes else b""
                if self.kitty_keyboard:
                    reply = b"\x1b[?0u" + reply
                if self.cursor_status is not None:
                    style, visible = self.cursor_status
                    reply = f"\x1bP1$r{style} q\x1b\\\x1b[?25;{1 if visible else 2}$y".encode() + reply
                for number in self.inherited_private_modes:
                    if f"\x1b[?{number}$p".encode() not in self.output:
                        self.fail(f"missing inherited private mode query for {number}")
                    reply = f"\x1b[?{number};1$y".encode() + reply
                os.write(self.master, reply + self.startup_input)
        return read

    def wait_started(self) -> None:
        self.wait_terminal_modes()
        self.settle(require_output=False)

    def wait_terminal_modes(self) -> None:
        """Wait for raw terminal ownership without waiting for startup work.

        Cancellation scenarios use this boundary to enqueue Escape after the
        editor owns input but before a fast background preparation can publish.
        A loaded macOS Intel runner once needed more than 5 seconds to start a
        debug build, so the bound only catches a hang.
        """
        deadline = min(self.deadline, time.monotonic() + 15.0)
        while time.monotonic() < deadline:
            self.read_available(0.05)
            returncode = self.poll_editor()
            if returncode is not None:
                self.fail(f"editor exited during startup with {returncode}")
            if all(entered in self.output for entered, _, _ in self.session_modes):
                current = termios.tcgetattr(self.slave)
                if current[3] & (termios.ICANON | termios.ECHO):
                    self.fail("interactive session did not disable canonical input and echo")
                return
        self.fail("startup deadline expired before terminal modes were acquired")

    def settle(
        self,
        *,
        require_output: bool,
        commit: tuple[Path, os.stat_result | None, int] | None = None,
        output_marker: tuple[int, bytes] | None = None,
        wait_for_quiet: bool = True,
        action_seconds: float = ACTION_SECONDS,
    ) -> None:
        """Drain responses to a batch, including delayed bare-Esc decoding.

        Ordinary actions settle after a quiet output window. A commit also
        waits for the filesystem change and the end of the finishing dialog,
        when present. A marker waits for the indicated cells from this action
        even after a quiet window.
        An active operation can return on its marker, or on its first output
        without one, to allow input during redraws.
        """
        started = time.monotonic()
        deadline = min(self.deadline, started + action_seconds)
        last_output = started
        received = False
        while time.monotonic() < deadline:
            read_limit = ACTIVE_READ_BYTES if not wait_for_quiet else None
            if self.read_available(0.025, max_bytes=read_limit):
                received = True
                last_output = time.monotonic()
            returncode = self.poll_editor()
            if returncode is not None:
                self.read_available()
                self.fail(f"unexpected editor exit with {returncode}")
            marker_seen = (
                output_marker is not None
                and self.output.find(output_marker[1], output_marker[0]) != -1
            )
            started_drawing = received if output_marker is None else marker_seen
            if not wait_for_quiet and started_drawing and commit is None:
                return
            now = time.monotonic()
            if (
                now - started >= 0.15
                and now - last_output >= 0.08
                and (received or not require_output)
                and (output_marker is None or marker_seen)
            ):
                if commit is None:
                    return
                path, previous, output_start = commit
                current = file_stat(path)
                if (
                    current is not None
                    and (previous is None or not os.path.samestat(previous, current))
                    and publication_redrawn(self.output, output_start)
                ):
                    return
        if output_marker is not None and self.output.find(output_marker[1], output_marker[0]) == -1:
            self.fail(f"action deadline expired waiting for terminal output {output_marker[1]!r}")
        if commit is not None:
            self.fail(
                f"action deadline expired while waiting for the committed file {commit[0].name} "
                "and its publication frame"
            )
        self.fail("action deadline expired while waiting for terminal output to settle")

    def send(
        self,
        data: bytes,
        label: str,
        *,
        require_output: bool = True,
        expect_exit: bool = False,
        commit_path: Path | None = None,
        expect_output: bytes | None = None,
        wait_for_quiet: bool = True,
        action_seconds: float | None = None,
    ) -> None:
        default_exit = expect_exit and action_seconds is None and commit_path is None
        if action_seconds is None:
            action_seconds = ACTION_SECONDS if commit_path is None else COMMIT_SECONDS
        self.steps.append(label)
        self.event("m", label)
        if self.poll_editor() is not None:
            self.fail("cannot send input to an exited application")
        self.last_action_output_start = len(self.output)
        commit = (
            None if commit_path is None else (commit_path, file_stat(commit_path), len(self.output))
        )
        if commit is not None and data in (F9, CTRL_S) and expect_output is None:
            # The replacement can be visible on disk before the editor adopts it.
            # Wait for the view bar even when no intermediate progress was rendered.
            expect_output = b"Quit"
        output_marker = None if expect_output is None else (len(self.output), expect_output)
        deadline = min(self.deadline, time.monotonic() + action_seconds)
        pending = memoryview(data)
        while pending:
            if time.monotonic() >= deadline:
                self.fail("deadline expired while writing PTY input")
            try:
                written = os.write(self.master, pending)
                pending = pending[written:]
            except BlockingIOError:
                select.select([], [self.master], [], 0.025)
            except InterruptedError:
                continue
        if expect_exit:
            self.wait_for_editor_exit(
                action_seconds, restore_from=self.last_action_output_start if default_exit else None
            )
            return
        self.settle(
            require_output=require_output,
            commit=commit,
            output_marker=output_marker,
            wait_for_quiet=wait_for_quiet,
            action_seconds=action_seconds,
        )

    def wait_for_markers(
        self,
        start: int,
        markers: Iterable[bytes],
        failure: Callable[[bytes], str],
        *,
        strip_sgr: bool = False,
    ) -> None:
        """Wait within one action deadline until every marker follows `start`.

        A redraw can arrive after the first quiet window, for example when the
        cooperative Analyze frame is drawn before the requested file title.
        """
        deadline = min(self.deadline, time.monotonic() + ACTION_SECONDS)
        for marker in markers:
            while True:
                output = self.output[start:]
                if strip_sgr:
                    # SGR changes may split a glyph sequence without moving the cursor.
                    output = re.sub(rb"\x1b\[[0-9;]*m", b"", output)
                if marker in output:
                    break
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    self.fail(failure(marker))
                self.read_available(min(0.025, remaining))
                if self.poll_editor() is not None:
                    self.read_available()
                    if marker not in self.output[start:]:
                        self.fail(f"editor exited before {failure(marker)}")

    def wait_for_screen(
        self,
        text: str,
        failure: str,
        *,
        width: int = WIDTH,
        height: int = HEIGHT,
        action_seconds: float = ACTION_SECONDS,
        start: int = 0,
    ) -> TerminalScreen:
        """Wait within one action deadline until a rendered row contains `text`.

        A pane can draw its title, go quiet, and draw its contents later. The
        returned screen includes output from `start` through the latest read.
        """
        from terminal_screen import TerminalScreen

        screen = TerminalScreen(width, height)
        fed = start
        deadline = min(self.deadline, time.monotonic() + action_seconds)
        while True:
            screen.feed(bytes(self.output[fed:]))
            fed = len(self.output)
            if any(text in row for row in screen.lines()):
                return screen
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                actual = "\n".join(screen.lines())
                self.fail(f"{failure}. Actual screen: {actual!r}")
            self.read_available(min(0.025, remaining))
            if self.poll_editor() is not None:
                self.read_available()
                screen.feed(bytes(self.output[fed:]))
                if not any(text in row for row in screen.lines()):
                    self.fail(f"editor exited before {failure}")
                return screen

    def discard_hex_edit(self, label: str) -> None:
        # A cursor-shape reset can precede the restored bytes by a quiet
        # interval. Wait for this action to replace F10 Trunc with Quit.
        self.send(ESC, label, expect_output=b"Quit")

    def save_hex_patch(self, digits: bytes, label: str, path: Path) -> None:
        # Draw edit mode before saving so the return of Quit marks adoption
        # of the published file, even if the save never draws a progress dialog.
        self.send(F3 + digits, "Stage Hex patch", expect_output=b"EDITMODE")
        self.send(F9, label, commit_path=path)

    def current_frame_output(self) -> bytes:
        """Return the output for a complete redraw instead of an ANSI diff."""
        frame = len(self.output)
        self.resize(WIDTH + 1, HEIGHT)
        redrawn = bytes(self.output[frame:])
        self.resize(WIDTH, HEIGHT)
        return redrawn

    def open_file(self, data: bytes, action: str, name: str) -> None:
        """Send the keys that open a file and wait for its name in the title.

        Only the cells that differ from the previous title are drawn, so the
        name need not be in the output.
        """
        self.send(data, action)
        self.wait_until(lambda lines, _: name in lines[0], f"the title does not name {name}")

    def expect_current_frame(self, expected: bytes, description: str) -> None:
        """Redraw the screen until it has the text, within one action deadline.

        A dialog and the text typed into it can have frames of their own, so the
        first redraw may come before the editor has read all of the input.
        """
        deadline = min(self.deadline, time.monotonic() + ACTION_SECONDS)
        while expected not in self.current_frame_output():
            if time.monotonic() >= deadline:
                self.fail(description)

    def shows_window(self, data: bytes, label: str, window: str, result: str) -> bool:
        """Send `data`, and tell whether `window` appears before `result`.

        A progress window is due after 150 ms. A release build on a fast machine can have
        the result before that, and then there is nothing to cancel. An action that
        takes a second has to show the window.
        """
        from terminal_screen import TerminalScreen

        screen = TerminalScreen(WIDTH, HEIGHT)
        fed = len(self.output)
        screen.feed(bytes(self.output))
        started = time.monotonic()
        # A visible window can close during the ordinary 80 ms quiet period.
        # Let the caller send Esc as soon as the progress text is drawn.
        self.send(data, label, require_output=False, wait_for_quiet=False)
        deadline = min(self.deadline, started + COMMIT_SECONDS)
        while True:
            screen.feed(bytes(self.output[fed:]))
            fed = len(self.output)
            if any(window in row for row in screen.lines()):
                return True
            elapsed = time.monotonic() - started
            if any(result in row for row in screen.lines()):
                if elapsed > 1:
                    self.fail(f"{label}: the result came after {elapsed:.1f} s without {window!r}")
                print(f"{label}: ready before the window was due", flush=True)
                return False
            if time.monotonic() >= deadline:
                self.fail(f"{label}: neither {window!r} nor {result!r} appeared")
            self.read_available(0.025)
            if self.poll_editor() is not None:
                self.fail(f"{label}: the editor exited")

    def wait_until(
        self, shown: Callable[[tuple[str, ...], tuple[int, int]], bool], failure: str,
        *, wait_for_quiet: bool = True, action_seconds: float = ACTION_SECONDS,
        observe_transitions: bool = False, width: int = WIDTH,
    ) -> tuple[tuple[str, ...], tuple[int, int]]:
        """Wait within one action deadline for the rows and the caret that `shown` accepts.

        A form, its caret and each typed character can have a frame of their own,
        so a quiet terminal does not mean that the last one has arrived. The
        returned frame is quiet by default. Progress scenarios may act on the
        first matching frame while the editor is still redrawing.
        """
        from terminal_screen import TerminalScreen

        screen = TerminalScreen(width, HEIGHT)
        fed = 0
        if observe_transitions:
            # The prior actions establish the current screen, but their frames
            # cannot satisfy a transition requested for this action. Replaying
            # every earlier byte with a full screen snapshot at each position
            # also makes this wait grow with the whole PTY session.
            fed = self.last_action_output_start
            screen.feed(bytes(self.output[:fed]))
        deadline = min(self.deadline, time.monotonic() + action_seconds)
        while True:
            pending = bytes(self.output[fed:])
            if observe_transitions:
                for value in pending:
                    screen.feed(bytes((value,)))
                    fed += 1
                    state = (screen.lines(), screen.cursor())
                    if shown(*state) and not wait_for_quiet:
                        return state
            else:
                screen.feed(pending)
                fed = len(self.output)
            state = (screen.lines(), screen.cursor())
            if shown(*state) and (not wait_for_quiet
                                 or not self.read_available(self.last_output + 0.08 - time.monotonic())):
                return state
            remaining = deadline - time.monotonic()
            if remaining <= 0 or self.poll_editor() is not None:
                self.fail(f"{failure}; the first row is {state[0][0]!r}")
            if fed == len(self.output):
                read_limit = ACTIVE_READ_BYTES if not wait_for_quiet else None
                self.read_available(min(0.025, remaining), max_bytes=read_limit)

    def wait_for_draft(self, title: str, text: str) -> tuple[tuple[str, ...], tuple[int, int]]:
        """Wait for a form that shows `text` with the caret on its last character."""
        def drafted(lines: tuple[str, ...], caret: tuple[int, int]) -> bool:
            row, column = caret
            return (any(title in line for line in lines)
                    and lines[row][:column].endswith(text[:-1]) and lines[row][column] == text[-1])

        return self.wait_until(drafted, f"{title} did not show the draft {text} and its caret")

    def send_signal(self, command: bytes) -> None:
        if self.poll_editor() is not None or self.release_writer is None:
            self.fail("cannot signal an exited application")
        self.steps.append(EDITOR_SIGNALS[command].name)
        os.write(self.release_writer, command)

    def wait_stopped(self) -> None:
        deadline = min(self.deadline, time.monotonic() + ACTION_SECONDS)
        self.editor_stopped = False
        while not self.editor_stopped:
            if self.poll_editor() is not None:
                self.fail("editor exited while waiting for suspension")
            if time.monotonic() >= deadline:
                self.fail("editor did not suspend before the action deadline")
            self.read_available(0.025)
        self.read_available()

    def set_size(self, width: int, height: int) -> None:
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack("HHHH", height, width, 0, 0))

    def resize(self, width: int, height: int) -> None:
        label = f"resize to {width}x{height}"
        self.steps.append(label)
        self.event("m", label)
        self.event("r", f"{width}x{height}")
        # The controlling PTY sends SIGWINCH to the child's foreground group.
        self.set_size(width, height)
        self.settle(require_output=True)

    def expect_file(self, expected: bytes, *, mtime_ns: int | None = None) -> None:
        with self.fixture.open("rb") as saved:
            actual = saved.read(len(expected) + 1)
        if actual != expected:
            differences = [
                index
                for index, (left, right) in enumerate(zip(actual, expected))
                if left != right
            ][:8]
            self.fail(
                f"file bytes differ at {differences}; "
                f"actual length {self.fixture.stat().st_size}, expected {len(expected)}"
            )
        if mtime_ns is not None and self.fixture.stat().st_mtime_ns != mtime_ns:
            self.fail("file modification time differs from the expected timestamp")

    def verify_termios_restored(self) -> None:
        """Observe the completed canonical transition without rewriting flags.

        Darwin sets the kernel PENDIN state when raw mode returns to canonical.
        A nonblocking read processes that state before reporting an empty queue.
        See XNU 43a90889846e00bfb5cf1d255cdc0a701a1e05a4, tty.c:1358-1391,
        2073-2088, and 2117-2188. Keep every termios field in the exact comparison.
        """
        flags = fcntl.fcntl(self.slave, fcntl.F_GETFL)
        try:
            fcntl.fcntl(self.slave, fcntl.F_SETFL, flags | os.O_NONBLOCK)
            try:
                pending = os.read(self.slave, 1)
            except BlockingIOError:
                pending = b""
        finally:
            fcntl.fcntl(self.slave, fcntl.F_SETFL, flags)
        if pending:
            self.fail(f"unexpected input remained after editor exit: {pending!r}")
        if termios.tcgetattr(self.slave) != self.original_termios:
            self.fail("termios attributes were not restored exactly")

    def wait_for_supervisor(self, timeout: float, *, capture: bool) -> int:
        """Reap while consuming PTY output, including canonical-mode echo.

        Darwin's session-leader exit calls ttywait before revoking the terminal.
        Waiting without reading the master can therefore block exit itself.
        Cleanup discards fixed-size chunks so a prior output-budget failure is
        not raised again while the owned processes are being reaped.
        """
        deadline = time.monotonic() + timeout
        while True:
            returncode = self.process.poll()
            remaining = deadline - time.monotonic()
            if returncode is None and remaining <= 0:
                raise subprocess.TimeoutExpired(self.process.args, timeout)
            wait = min(0.025, max(0.0, remaining)) if returncode is None else 0.0
            if capture:
                self.read_available(wait)
            elif self.master is not None:
                ready, _, _ = select.select([self.master], [], [], wait)
                if ready:
                    try:
                        os.read(self.master, 65536)
                    except (BlockingIOError, InterruptedError):
                        pass
                    except OSError as error:
                        if error.errno != errno.EIO:
                            raise
            if returncode is not None:
                return returncode

    def wait_for_editor_exit(
        self, timeout: float = EXIT_SECONDS, *, restore_from: int | None = None
    ) -> int:
        """Wait for the supervisor's status while still answering terminal queries."""
        deadline = min(self.deadline, time.monotonic() + timeout)
        while (returncode := self.poll_editor()) is None:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                if restore_from is not None:
                    self.fail("action deadline expired before the editor left the alternate screen")
                replied = self.last_device_reply > self.last_action_output_start
                self.fail(f"exit deadline expired waiting for editor status (device reply sent={replied})")
            ready, _, _ = select.select([self.master, self.status_reader], [], [], remaining)
            if self.master in ready:
                self.read_available()
                # The late-input drain alone may take the full two seconds of
                # an ordinary key. Start the bounded exit wait once, only on
                # this action's restoration, keeping explicit deadlines intact.
                if restore_from is not None and self.output.find(LEAVE_ALTERNATE_SCREEN, restore_from) != -1:
                    deadline = min(self.deadline, time.monotonic() + EXIT_SECONDS)
                    restore_from = None
        self.read_available()
        return returncode

    def finish(self, expected_status: int = 0, *, check_shell: bool = False) -> None:
        returncode = self.wait_for_editor_exit()
        if returncode != expected_status:
            self.fail(f"expected editor exit {expected_status}, received {returncode}")
        # Keep the controlling session leader alive through this exact assertion.
        # Skipping ENOTTY would hide both harness errors and failed restoration.
        self.verify_termios_restored()
        for entered, restored, name in self.session_modes:
            if self.cursor_status is not None and not self.cursor_status[1] and name == "cursor visibility":
                entered, restored = restored, entered
            if self.output.rfind(restored) <= self.output.rfind(entered):
                self.fail(f"missing final {name} restoration sequence")
        self.finish_supervisor(check_shell=check_shell)

    def crash_editor(self) -> None:
        """Crash the owned editor and require its exact signal exit status."""
        if self.poll_editor() is not None:
            self.fail("cannot crash an editor that has already exited")
        self.steps.append("Kill the owned editor")
        os.write(self.release_writer, b"K")
        returncode = self.wait_for_editor_exit()
        if returncode != -signal.SIGKILL:
            self.fail(f"expected editor SIGKILL, received {returncode}")
        self.finish_supervisor()

    def finish_supervisor(self, *, check_shell: bool = False) -> None:
        os.write(self.release_writer, b"Q" if check_shell else b"V")
        if check_shell:
            os.write(self.master, b"lifecycle\n")
        os.close(self.release_writer)
        self.release_writer = None
        try:
            supervisor_code = self.wait_for_supervisor(2.0, capture=True)
        except subprocess.TimeoutExpired:
            self.fail("PTY supervisor did not exit after terminal validation")
        if supervisor_code != 0:
            self.fail(f"PTY supervisor exited with {supervisor_code} after validation")
        if check_shell and b"shell-ready\r\n" not in self.output:
            self.fail("the shell did not read and answer input after editor cleanup")
        self.event("o", self.decoder.decode(b"", final=True))

    def close(self) -> None:
        try:
            if self.release_writer is not None:
                os.close(self.release_writer)
                self.release_writer = None
            if self.process is not None and self.process.poll() is None:
                try:
                    # EOF lets the supervisor terminate and reap its child first.
                    self.wait_for_supervisor(3.0, capture=False)
                except subprocess.TimeoutExpired:
                    with contextlib.suppress(ProcessLookupError):
                        os.killpg(self.process.pid, signal.SIGTERM)
                    try:
                        self.wait_for_supervisor(1.0, capture=False)
                    except subprocess.TimeoutExpired:
                        with contextlib.suppress(ProcessLookupError):
                            os.killpg(self.process.pid, signal.SIGKILL)
                        self.wait_for_supervisor(1.0, capture=False)
        finally:
            for descriptor in (self.master, self.slave, self.status_reader):
                if descriptor is not None:
                    os.close(descriptor)
            self.master = None
            self.slave = None
            self.status_reader = None


def fixture(directory: Path) -> tuple[Path, int]:
    directory.mkdir()
    path = directory / FIXTURE_NAME
    path.write_bytes(FIXTURE_BYTES)
    # Compare the filesystem's actual precision, not the requested precision.
    fixed_ns = 1_700_000_000_123_456_789
    os.utime(path, ns=(fixed_ns, fixed_ns))
    return path, path.stat().st_mtime_ns


@contextlib.contextmanager
def file_recording_workspace(parent: Path) -> Iterator[Path]:
    """Give the file-list recording a synthetic path before rendering it."""
    for number in count():
        name = "hiewbie-files-demo" if number == 0 else f"hiewbie-files-demo-{number}"
        directory = parent / name
        try:
            directory.mkdir(mode=0o700)
            break
        except FileExistsError:
            continue
    try:
        yield directory
    finally:
        shutil.rmtree(directory)


def file_picker(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    path, mtime_ns = fixture(directory)
    nested = directory / "alpha"
    nested.mkdir()
    target = nested / "chosen.bin"
    target.write_bytes(b"abc")
    path.chmod(0o640)
    target.chmod(0o644)
    nested.chmod(0o750)
    for entry in (target, nested):
        os.utime(entry, ns=(mtime_ns, mtime_ns))
    with PtySession(binary, path, "startup and F9 file picker", record=record, start_in_picker=True) as session:
        def expect_input(data: bytes, label: str, *checks: bytes) -> None:
            before = len(session.output)
            session.send(data, label)
            session.wait_for_markers(
                before, checks, lambda code: f"missing file picker output {code!r} after {label}"
            )

        if b">UP---DIR<" not in session.output or b"alpha" not in session.output:
            session.fail("startup did not list the working directory")
        for field in (b"Mode      ", b"drwxr-x---", b"-rw-r-----"):
            if field not in session.output:
                session.fail(f"startup did not display POSIX mode field {field!r}")
        expect_input(F10, "Open the file mask dialog", b"Enter filter", b"\x1b[4 q")
        expect_input(b"\x1b[5~*.bin\r", "Apply the mask and restore cursor shape", b"\x1b[0 q")
        session.send(DOWN, "Select the child directory")
        expect_input(b"\r", "Enter the child directory", b"chosen.bin")
        session.send(DOWN, "Select the child file")
        expect_input(b"\r", "Open the selected file", b"chosen.bin")
        expect_input(F9, "Reopen Files from the selected document", b">UP---DIR<")
        session.send(ESC, "Cancel Files and preserve the document")
        session.send(b"\r", "Switch the opened file from Text to Hex")
        session.send(F3, "Start editing the selected file")
        session.send(b"A5", "Change the selected file's first byte")
        session.send(F9, "In edit mode F9 saves the selected file", commit_path=target)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        if target.read_bytes() != b"\xa5bc":
            session.fail("F9 did not save exactly the selected file's first byte")
        # Cursor-addressed differential updates refer to the original cells.
        # Keep the wire output intact because the fixture path was synthesized.
        return session.events


def file_picker_continuation(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    path, mtime_ns = fixture(directory)
    contents = b"continued-page-data"
    for index in range(16_387):
        (directory / f"{index:05}.bin").write_bytes(contents)
    with os.scandir(directory) as entries:
        names = [entry.name for entry in entries]
    target = next(name for name in names[16_384:] if name != path.name)
    target_path = directory / target
    target_mtime = target_path.stat().st_mtime_ns

    with PtySession(binary, path, "large directory continuation", record=record, start_in_picker=True) as session:
        if b"+ F12 More" not in session.output:
            # Alternate-screen negotiation can finish before the directory's first frame.
            session.settle(require_output=False, output_marker=(0, b"+ F12 More"))
        session.send(F10, "Open Files filter", expect_output=b"Enter filter")
        session.send(PAGE_UP + target.encode("ascii") + b"\r", "Apply a mask for a later entry")
        session.send(PAGE_DOWN, "Continue past the first directory batch", expect_output=target.encode("ascii"))
        session.send(b"\r", "Open the matching file", expect_output=contents)
        start = len(session.output)
        session.send(F9, "Return to the current Files batch", expect_output=b">UP---DIR<")
        if target.encode("ascii") not in session.output[start:]:
            session.fail("reopening Files lost the continued batch")
        session.send(ESC, "Cancel Files")
        session.send(ESC, "Exit the file view", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        if target_path.read_bytes() != contents or target_path.stat().st_mtime_ns != target_mtime:
            session.fail("directory continuation changed the selected file")
        return session.events


ARCHIVES = Path(__file__).resolve().parents[1] / "tests" / "fixtures" / "archives"


def press(session: PtySession, keys: bytes, label: str, shown: str) -> None:
    """Send keys and wait until the drawn screen has the text."""
    session.send(keys, label)
    session.wait_until(lambda rows, _: any(shown in row for row in rows), f"the screen lacks {shown!r}")


def saved_edit_undo(binary: Path, directory: Path) -> None:
    """Save a byte twice, start again, and take back one save and then all."""
    directory.mkdir(parents=True)
    path = directory / "program.bin"
    path.write_bytes(b"ABCD")
    state = {"XDG_STATE_HOME": str(directory / "state")}
    options = ("--mode=hex", "--save-edit-undo=on")
    for digits, saved in ((b"58", b"XBCD"), (b"59", b"YBCD")):
        with PtySession(binary, path, "save a byte and keep the old one",
                        editor_options=options, editor_environment=state) as session:
            shown = f"{digits.decode()} 42 43 44"
            press(session, F3 + digits, "Change the first byte", shown)
            session.send(F9, "Save the byte", commit_path=path)
            session.send(F10, "Exit", expect_exit=True)
            session.expect_file(saved)
            session.finish()
    kept = list((directory / "state/hiewbie/undo").iterdir())
    if len(kept) != 1:
        raise SmokeFailure(f"expected one record of the old bytes, found {kept}")
    with PtySession(binary, path, "take a saved edit back after a restart",
                    editor_options=options, editor_environment=state) as session:
        session.send(F3, "Start an edit")
        press(session, F3, "Take the byte one save back", "58 42 43 44")
        session.send(b"\x1b[H", "Return to the byte")
        press(session, F1 + b"/first value\r", "Take the first value", "41 42 43 44")
        session.send(F9, "Save the first value", commit_path=path)
        session.send(F10, "Exit", expect_exit=True)
        session.expect_file(b"ABCD")
        session.finish()


def alert_sound(binary: Path, directory: Path) -> None:
    """Count the bells of red windows with the sound off, on and off again."""
    directory.mkdir(parents=True)
    path = directory / "program.bin"
    path.write_bytes(b"ABCD")
    alert = "The file has no such name"
    with PtySession(binary, path, "ring for a red window", editor_options=("--mode=hex",)) as session:
        def bells(label: str) -> int:
            before = session.output.count(b"\a")
            press(session, F5 + b"zz\r", label, alert)
            press(session, b"\x1b", "Close the window", "zz")
            press(session, b"\x1b", "Leave the field", "41 42 43 44")
            return session.output.count(b"\a") - before

        for label, keys, expected in (
            ("A wrong name without the sound", b"", 0),
            ("The same with the sound", b"\x1bb", 1),
            ("The same with the sound off again", b"\x1bb", 0),
        ):
            if keys:
                press(session, keys, "Switch the sound", "Sound on" if expected else "Sound off")
            found = bells(label)
            if found != expected:
                raise SmokeFailure(f"{label}: expected {expected} bells, found {found}")
        session.send(F10, "Exit", expect_exit=True)
        session.expect_file(b"ABCD")
        session.finish()


ARCHIVE_MENU = "Open the archive itself"


def archive_members(binary: Path, directory: Path) -> None:
    """Choose in the menu, open a member, save an edit as a new file and return."""
    directory.mkdir(parents=True)
    archive = directory / "tools.zip"
    shutil.copyfile(ARCHIVES / "tools.zip", archive)
    untouched = archive.read_bytes()
    with zipfile.ZipFile(archive) as reference:
        program = reference.read("HELLO.EXE")
    copy = directory / "EDITED.EXE"

    with PtySession(binary, archive, "open the archive itself", editor_options=()) as session:
        session.settle(require_output=False, output_marker=(0, ARCHIVE_MENU.encode()))
        press(session, DOWN + b"\r", "Open the archive and not a file from it", "PK")
        press(session, F4 + F2, "Show the archive in Hex", "50 4B 03 04")
        press(session, F9, "Open Files over the archive", ">UP---DIR<")
        press(session, b"\r", "Ask again for the open archive", ARCHIVE_MENU)
        press(session, DOWN + b"\r", "Return to the open archive", "50 4B 03 04")
        session.send(ESC, "Leave the archive", expect_exit=True)
        session.finish()

    with PtySession(binary, archive, "open an archive member", editor_options=()) as session:
        session.settle(require_output=False, output_marker=(0, ARCHIVE_MENU.encode()))
        press(session, b"\r", "List the files of the archive", "HELLO.EXE")
        session.send(DOWN * 2, "Select the program in the archive")
        press(session, b"\r", "Open the member", "Archive RO")
        press(session, F4 + F2, "Show the member in Hex", "4D 5A")
        press(session, F8, "Show the header of the member", "Entry point")
        session.send(ESC, "Close the header")
        session.send(F3 + b"58", "Change the first byte in memory")
        press(session, F9, "Refuse to write into the archive", "Alt-S saves a copy")
        press(session, b"\x1bs", "Open Save Copy As", "Save Copy As")
        session.send(
            bracketed_paste(os.fsencode(copy)) + b"\r",
            "Save the edited member as a new file",
            commit_path=copy,
            expect_output=b"copy saved",
        )
        if copy.read_bytes() != b"X" + program[1:]:
            session.fail("the copy is not the member with the edit")
        session.send(ESC + F10, "Discard the edit and exit", expect_exit=True)
        session.finish()
    if archive.read_bytes() != untouched:
        raise SmokeFailure("the archive changed")

    with PtySession(binary, archive, "walk through nested archives", editor_options=()) as session:
        session.settle(require_output=False, output_marker=(0, ARCHIVE_MENU.encode()))
        press(session, b"\r", "List the files of the archive", "inner.zip")
        session.send(END, "Select the archive in the archive")
        press(session, b"\r", "Ask for the archive in the archive", ARCHIVE_MENU)
        session.send(ESC, "Close the menu")
        press(session, b"\r", "Ask again", ARCHIVE_MENU)
        press(session, b"\r", "List the nested archive", "tools.zip/inner.zip")
        press(session, HOME + b"\r", "Return to the outer archive", "HELLO.EXE")
        press(session, HOME + b"\r", "Leave the archive", "tools.zip")
        session.send(ESC, "Leave without a document", expect_exit=True)
        session.finish()

    setup = directory / "setup.exe"
    shutil.copyfile(ARCHIVES / "setup.exe", setup)
    with PtySession(binary, setup, "choose between a program and its archive", editor_options=()) as session:
        session.settle(require_output=False, output_marker=(0, b"Open the program itself"))
        press(session, b"\r", "Open the program", "MZ")
        press(session, F9, "Open Files over the program", ">UP---DIR<")
        press(session, b"\r", "Ask again for the open program", "Open the program itself")
        press(session, DOWN + b"\r", "List the archive behind the program", "deep")
        session.send(ESC, "Close Files")
        session.send(ESC, "Leave the program", expect_exit=True)
        session.finish()


def archive_password(binary: Path, directory: Path) -> None:
    """A wrong password asks again, and the right one opens the member."""
    directory.mkdir(parents=True)
    archive = directory / "locked.zip"
    shutil.copyfile(ARCHIVES / "locked.zip", archive)

    with PtySession(binary, archive, "open an encrypted archive member", editor_options=()) as session:
        session.settle(require_output=False, output_marker=(0, ARCHIVE_MENU.encode()))
        press(session, b"\r", "List the files of the archive", "--Time--")
        press(session, END + b"\r", "Open an encrypted member", " Password ")
        session.send(b"wrong", "Type a wrong password")
        session.wait_until(
            lambda rows, _: any("*****" in row for row in rows), "the password is not shown as asterisks"
        )
        press(session, b"\r", "Try the wrong password", "The password is wrong")
        press(session, F2, "Show the wrong password", "wrong░")
        press(session, F2, "Hide it again", "*****░")
        start = len(session.output)
        press(session, b"\x7f" * 5 + b"open sesame\r", "Correct the password", "Archive RO")
        if b"sesame" in session.output[start:]:
            session.fail("the password was drawn")
        session.send(ESC, "Leave the member", expect_exit=True)
        session.finish()


def file_picker_changed_entry(binary: Path, directory: Path) -> None:
    path, mtime_ns = fixture(directory)
    target = directory / "selected.bin"
    held = directory / "original.bin"
    target.write_bytes(b"first revision")
    target_mtime = target.stat().st_mtime_ns
    with PtySession(binary, path, "Files retries a missing selected entry") as session:
        session.send(F9, "Open Files over the active document", expect_output=b">UP---DIR<")
        session.send(F10 + PAGE_UP + b"selected.bin\r" + HOME + DOWN, "Select the filtered file")
        target.rename(held)
        session.send(b"\r", "Refuse the now missing path", expect_output=b"(os error 2)")
        session.send(ESC, "Dismiss the failed open and keep the selected row")
        session.expect_current_frame(path.name.encode(), "failed Files open replaced the active document")

        target.write_bytes(b"new-selected-file")
        replacement_mtime = target.stat().st_mtime_ns
        session.send(b"\r", "Open the current contents of the same selected path",
                     expect_output=b"new-selected-file")
        session.send(F10, "Exit the newly opened file", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        if held.read_bytes() != b"first revision" or held.stat().st_mtime_ns != target_mtime:
            session.fail("retrying Files changed the earlier revision")
        if target.read_bytes() != b"new-selected-file" or target.stat().st_mtime_ns != replacement_mtime:
            session.fail("retrying Files changed the replacement")


def unicode_file_visits(binary: Path, directory: Path) -> None:
    # Drive a real argv, Files, and History round trip with distinct
    # supplementary characters in names that otherwise differ by one cell.
    root = directory / "資料-🦀"
    root.mkdir(parents=True)
    first, second = root / "同-😀.bin", root / "同-😁.bin"
    first.write_bytes(b"first")
    second.write_bytes(b"second")
    stamps = [path.stat().st_mtime_ns for path in (first, second)]
    with PtySession(
        binary, first, "Unicode paths through Files and History", read_only=True,
        editor_options=("--mode", "hex", "--offset", "2"),
    ) as session:
        def check(name: str, offset: int) -> None:
            marker = f"{offset:08X}│"
            frame = session.wait_for_screen(marker, "History lost its Hex position")
            # TerminalScreen reserves a trailing cell for wide glyphs.
            title = frame.lines()[0]
            if name not in title.replace(" ", "") or marker not in title:
                session.fail("the selected file or offset changed")

        check(first.name, 2)
        session.send(RIGHT, "Move to the next byte")
        check(first.name, 3)
        session.send(F9, "Show both Unicode paths", expect_output=b">UP---DIR<")
        listing = session.wait_for_screen("😁", "Files lost the second Unicode name")
        for path in (first, second):
            if not any(path.name in line.replace(" ", "") for line in listing.lines()[1:]):
                session.fail("Files lost a distinct Unicode entry")
        session.send(END, "Select the second file")
        session.send(b"\r", "Open the file from Files", expect_output=b"second")
        session.send(F4 + F2, "Select Hex on the second file")
        session.send(RIGHT, "Keep a different offset for the second file")
        check(second.name, 1)
        session.send(b"\t", "Restore the first file through History")
        check(first.name, 3)
        session.send(b"\t", "Restore the second file through History")
        check(second.name, 1)
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(b"first", mtime_ns=stamps[0])
        if second.read_bytes() != b"second" or second.stat().st_mtime_ns != stamps[1]:
            session.fail("file navigation changed the second file")


def file_history(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    from terminal_screen import TerminalScreen

    first, mtime_ns = fixture(directory)
    second = directory / "b.bin"
    third = directory / "c.bin"
    second.write_bytes(b"second")
    third.write_bytes(b"third")
    second_mtime = second.stat().st_mtime_ns
    third_mtime = third.stat().st_mtime_ns
    with PtySession(
        binary, first, "command-line documents and visit history",
        record=record, additional_files=(second.name, third.name),
    ) as session:
        def expect_input(data: bytes, label: str, *checks: bytes) -> None:
            before = len(session.output)
            session.send(data, label)
            session.wait_for_markers(
                before, checks, lambda code: f"missing history output {code!r} after {label}"
            )

        def capture() -> tuple[str, ...]:
            screen = TerminalScreen(WIDTH, HEIGHT)
            screen.feed(session.output)
            return screen.lines()

        session.send(F4 + F2, "Select Hex on the first file", expect_output=b"PutBlk")
        session.send(F5, "Open Goto on the first file")
        session.send(b"200\r", "Keep Hex at offset 200 on the first file")
        expect_input(b"\x1b[20;5~", "Show the three command-line files", b"3 files", b"c.bin")
        session.send(DOWN, "Select the second command-line file")
        selected = capture()
        session.send(F1, "F1 leaves the argument list active", require_output=False)
        if capture() != selected or "1Help" in selected[-1]:
            session.fail("The argument list exposed Help or changed its cells after F1")
        expect_input(b"\r", "Open the second file", b"b.bin", b"second")
        expect_input(b"\x1b[24;5~", "Open the next command-line file", b"third")
        expect_input(b"\t", "Cycle to the prior visit", b"second")
        expect_input(b"\t", "Restore the first file in Hex", b"00000200")
        expect_input(b"\x08", "Open the last positions dialog", b"Mode  Offset")
        session.send(F2, "Show basenames in the history")
        session.send(ESC, "Cancel history and keep the restored file")
        session.send(F9, "Open Files on the restored document")
        expect_input(F9, "Switch from Files to History", b"00000200")
        session.send(ESC, "Close the file overlays")
        session.send(F1 + b"\t" + RIGHT, "Open the Ctrl function menu without a modified key")
        session.send(DOWN * 7, "Select the previous command-line file", expect_output=b"F11 PrvFil")
        expect_input(b"\r", "Wrap backward through the command menu", b"third")
        expect_input(b"\x1b[24;5~", "Reopen the first argument with the shortcut", FIXTURE_NAME.encode())
        session.send(F1, "Check that the reopened argument starts in Text", expect_output=b"[Text]")
        session.send(ESC, "Close Text Help")
        expect_input(b"\x1b[23;5~", "Wrap backward to the last argument", b"third")
        expect_input(b"\x1b[20;5~", "Show the arguments again", b"3 files")
        session.send(HOME + ESC, "Cancel the list on the first argument")
        current = capture()
        if "c.bin" not in current[0] or "third" not in current[1]:
            session.fail("Canceling the argument list changed the active document")
        expect_input(b"\x1b[24;5~", "Move next from the canceled highlight", b"second")
        if "b.bin" not in capture()[0]:
            session.fail("the title does not name the next file")
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        if (second.read_bytes() != b"second" or third.read_bytes() != b"third"
                or second.stat().st_mtime_ns != second_mtime or third.stat().st_mtime_ns != third_mtime):
            session.fail("file navigation changed bytes or timestamps")
        return session.events


def bounded_file_visits(binary: Path, directory: Path) -> None:
    """A leaked descriptor per switch must exhaust the budget during this replay."""
    directory.mkdir()
    first = directory / "first.txt"
    second = directory / "second.txt"
    first.write_bytes(b"Alpha")
    second.write_bytes(b"BRAVO")
    mtime = first.stat().st_mtime_ns
    other_mtime = second.stat().st_mtime_ns
    # Limit only the editor. Pass paths as arguments so shell syntax in a
    # checkout name never becomes executable. Leave the PTY supervisor alone.
    with PtySession(
        Path("/bin/sh"), first, "repeated file and encoding dialogs",
        editor_options=("-c", 'ulimit -S -n 32 && exec "$@"', "editor", str(binary)),
        additional_files=(second.name,), read_only=True, session_seconds=60.0,
    ) as session:
        for index in range(40):
            if index % 5 == 0:
                session.send(F8 + F2, "Open the encoding catalog", expect_output=b"Native encodings")
                session.send(b"1251" + F1, "Filter and open Help", expect_output=b"[Encoding]")
                session.send(ESC, "Return to the filtered picker", expect_output=b"Windows-1251")
                session.send(ESC, "Cancel the encoding choice")
            expected = b"BRAVO" if index % 2 == 0 else b"Alpha"
            session.send(b"\x1b[24;5~", f"Ctrl+F12 switch {index + 1}", expect_output=expected)
        session.send(ESC, "Exit the original file", expect_exit=True)
        session.finish()
        session.expect_file(b"Alpha", mtime_ns=mtime)
        if second.read_bytes() != b"BRAVO" or second.stat().st_mtime_ns != other_mtime:
            session.fail("switching files changed the second document")


def settings_profiles(binary: Path, directory: Path) -> None:
    directory.mkdir()
    raw = directory / "profile.bin"
    config = directory / "settings.json"
    state = directory / "session.json"
    source = bytes(range(32))
    raw.write_bytes(source)
    profile = {
        "version": 1,
        "active": "reading",
        "profiles": {
            "reading": {
                "startup": "hex",
                "raw_decoder": "x86-16",
                "theme": "high-contrast",
                "text": {"encoding": "utf-8", "newline": "lf", "wrap": False, "tabs": False},
                "kbd_flush": True,
                "aliases": [
                    {"context": "hex-view", "key": "Alt+Shift+F2", "command": "navigate.open-goto"},
                ],
            }
        },
    }
    config.write_text(json.dumps(profile), encoding="utf-8")
    config_option = "--config=" + str(config)
    ctrl_f10 = b"\x1b[21;5~"
    alias_goto = b"\x1b[1;4Q"
    with PtySession(binary, raw, "profile alias, typeahead override and separate state",
                    editor_options=(config_option, "/SAV=" + str(state), "--kbd-flush=off")) as session:
        if b"\x1b[38;2;" not in session.output:
            session.fail("the high-contrast palette did not emit explicit RGB")
        session.send(F1, "Discover the profile alias in Help", expect_output=b"Alt-Shift-F2")
        session.send(b" ", "Run the alias through Help", expect_output=b"\x1b[?25h")
        session.send(ESC, "Cancel Goto")
        session.send(alias_goto, "Run the configured key from Hex view", expect_output=b"\x1b[?25h")
        session.send(ESC, "Cancel the dialog")
        session.send(RIGHT * 4, "Keep all four queued keys with the CLI override")
        session.send(ctrl_f10, "Propose the /SAV file with Ctrl+F10", expect_output=b"Save state file name")
        session.send(F1, "Show F9 Files after the first key", expect_output=b"Files")
        session.send(F9, "List the state folder", expect_output=b"FilHis")
        session.send(ESC, "Return to the state prompt", expect_output=b"Save state file name")
        before = len(session.output)
        session.send(b"\r", "Write the proposed /SAV file", commit_path=state)
        if b"Session positions saved" in session.output[before:]:
            session.fail("HIEW writes the state file without a message")
        entry = json.loads(state.read_bytes())["visits"][0]
        if (entry["offset"], entry["mode"]) != (4, "hex"):
            session.fail(f"unexpected saved offset or mode {entry}")
        session.send(F10, "Exit and persist the session state", expect_exit=True)
        session.expect_file(source)
        session.finish()

    with PtySession(binary, raw, "restore state and discard queued typeahead",
                    editor_options=(config_option, "--state=" + str(state))) as session:
        if b"00000004" not in session.output:
            session.fail("the saved Hex position was not restored")
        session.send(RIGHT * 4, "Discard three queued ordinary keys with KbdFlush On")
        session.send(F10, "Exit after the typeahead test", expect_exit=True)
        session.finish()
        entry = json.loads(state.read_bytes())["visits"][0]
        if entry["offset"] != 5:
            session.fail(f"KbdFlush did not keep precisely one key: {entry}")

    with PtySession(binary, raw, "press each key as soon as the frame of the last one arrives",
                    editor_options=(config_option, "--state=" + str(state), "--mode=hex")) as session:
        # A key that follows a visible frame is not typeahead (#1303).
        for turn in range(60):
            session.send(LEFT if turn % 2 else RIGHT, f"Fast key {turn + 1} with KbdFlush On",
                         wait_for_quiet=False)
        session.send(F10, "Exit after the fast keys", expect_exit=True)
        session.finish()

    with PtySession(binary, raw, "CLI position and decoder have precedence",
                    editor_options=(config_option, "--state=" + str(state), "--mode=code",
                                    "--offset=1", "--arch=auto", "--kbd-flush=off")) as session:
        if b"a32" not in session.output:
            # The first quiet startup frame can still be the cooperative
            # analysis overlay on slower Intel macOS runners. Wait for the
            # requested Decode view instead of treating output silence as
            # completion of the background analysis.
            session.settle(
                require_output=False,
                output_marker=(0, b"a32"),
                action_seconds=STARTUP_ANALYSIS_SECONDS,
            )
        if b"a32" not in session.output or b"00000001" not in session.output:
            session.fail("explicit --arch=auto, --mode, or --offset lost precedence")
        session.send(F10, "Keep the explicit startup position", expect_exit=True)
        session.finish()

    for name in ("profile.bin", "profile.exe"):
        fixture = directory / name
        if name.endswith(".exe"):
            fixture.write_bytes(pe_fixture_bytes())
        expected = b"a64" if name.endswith(".exe") else b"a16"
        with PtySession(binary, fixture, "decoder profile keeps detected architecture",
                        editor_options=(config_option, "--mode=code", "--kbd-flush=off")) as session:
            if expected not in session.output:
                # Cooperative startup analysis may still own the viewport after
                # terminal initialization, especially on the Intel macOS runner.
                # Wait for the inferred profile itself instead of relying on the
                # first quiet output window to mean that analysis has finished.
                session.settle(
                    require_output=False,
                    output_marker=(0, expected),
                    action_seconds=STARTUP_ANALYSIS_SECONDS,
                )
            if expected not in session.output:
                session.fail(f"expected decoder {expected!r} in the startup title")
            session.send(F10, "Exit the Decode view", expect_exit=True)
            session.finish()

    for theme in ("classic", "high-contrast", "monochrome", "forest"):
        raw.write_bytes(source)
        options = (config_option, "--theme=" + theme, "--kbd-flush=off")
        with PtySession(binary, raw, f"same edits with the {theme} palette",
                        editor_options=options) as session:
            if theme == "forest":
                sgr = re.findall(rb"\x1b\[([0-9;]+)m", session.output)
                for rgb in (b"48;2;24;37;34", b"48;2;41;71;63", b"38;2;215;255;186"):
                    if not any(b";" + rgb + b";" in b";" + params + b";" for params in sgr):
                        session.fail(f"the Forest palette did not emit {rgb!r}")
            session.send(b"*" + RIGHT * 2 + b"*", "Mark the same block")
            if theme != "classic" and b"MARKED" not in session.output:
                session.fail("the accessible title did not identify a marked block")
            session.send(b"*", "Clear the block")
            session.send(F3, "Enter editing")
            session.send(b"EE", "Stage one exact byte")
            if theme != "classic" and b"DIR" not in session.output:
                session.fail("the accessible title did not show pending bytes")
            session.expect_file(source)
            session.send(F9, "Commit the same byte in every palette", commit_path=raw)
            session.expect_file(source[:2] + b"\xEE" + source[3:])
            session.send(F10, "Exit the editor", expect_exit=True)
            session.finish()
        with PtySession(binary, raw, f"read-only and invalid Goto with {theme}",
                        read_only=True, editor_options=options) as session:
            if theme != "classic" and b"READONLY" not in session.output:
                session.fail("the accessible title did not identify read-only access")
            session.send(F5 + b"FFFF\r", "Reject the same invalid offset", expect_output=b"Jump out of file")
            session.send(ESC, "Close the message and keep the entry")
            session.send(ESC, "Cancel the failed prompt")
            session.send(F10, "Exit the read-only editor", expect_exit=True)
            session.finish()

    broken = directory / "broken.json"
    broken.write_text('{"version":99,"active":"reading","profiles":{}}', encoding="utf-8")
    with PtySession(binary, raw, "unknown profile schema leaves a usable view",
                    editor_options=("--config=" + str(broken), "--mode=hex")) as session:
        if b"unsupported configuration version 99" not in session.output:
            session.fail("the config fallback did not identify the unsupported version")
        session.send(F10, "Exit normally after falling back", expect_exit=True)
        session.finish()


def later_ini_profiles(binary: Path, directory: Path) -> None:
    directory.mkdir()
    ini = directory / "mixed.ini"
    original = (
        b"[HiewIni 5.03]\nTab=On\nWrap=On\ntabSize=4\nColorCodeComment=0x2e\n"
        b"SaveEditUndo=On\nHexLineWidth=24\nFutureKey=private-value\n"
    )
    ini.write_bytes(original)
    raw = directory / "columns.txt"
    source = b"A\tB" + b"z" * 140 + b"\r\nsecond\r\n"
    raw.write_bytes(source)
    select = "--ini=" + str(ini)
    # The Text body has 79 cells in this PTY. The first row consumes two
    # bytes before the B, then 79 minus the tab stop, including the B.
    for extra, stop in [((), 8), (("--ini-mode=later",), 4),
                        (("--ini-mode=later", "--tab-size=5"), 5)]:
        with PtySession(binary, raw, f"Text tab stop {stop}", read_only=True,
                        editor_options=(select, "--mode=text", *extra)) as session:
            marker = "A" + " " * (stop - 1) + "B"
            first = session.wait_for_screen(marker, "wrong initial Text tab stop")
            if not first.lines()[1][1:].startswith(marker):
                session.fail("the tab was measured from the scrollbar")
            session.send(DOWN, "Advance one wrapped Text row")
            session.wait_for_screen(f"{2 + WIDTH - 1 - stop:08X}", "wrong Text offset after Down")
            session.send(UP, "Return to the first Text row")
            session.wait_for_screen(marker, "Up did not restore the tabbed row")
            session.send(F10, "Exit the read-only Text view", expect_exit=True)
            session.expect_file(source)
            session.finish()
    code = bytes.fromhex("C9 60 68 41 42 43 44 C2 41 42 90")
    raw.write_bytes(code)
    with PtySession(binary, raw, "Opt-in Decode comment color", read_only=True,
                    editor_options=(select, "--mode=code", "--arch=x86-32",
                                    "--ini-mode=later")) as session:
        frame = session.wait_for_screen("'BA'", "missing immediate on return")
        if "leave" not in frame.lines()[1] or "pushad" not in frame.lines()[2]:
            session.fail("comment colors disturbed instructions without operands")
        # DOS 2Eh is bright yellow on green in the classic terminal palette.
        if b"\x1b[38;5;11;48;5;2m'DCBA'" not in session.output:
            session.fail("the imported color did not reach the immediate comment")
        if b"private-value" in session.output:
            session.fail("an INI notice exposed a private value")
        session.send(F10, "Exit the read-only Decode view", expect_exit=True)
        session.expect_file(code)
        session.finish()
    if ini.read_bytes() != original:
        raise SmokeFailure("viewing the file rewrote the mixed INI")


def startup_modes(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    directory.mkdir()
    raw = directory / "initial.bin"
    program = directory / "entry.exe"
    raw_data, program_data = b"A" * 20 + b"\r\n" + b"A" * 12 + b"B", pe_fixture_bytes()
    raw.write_bytes(raw_data)
    program.write_bytes(program_data)
    bytes_path = directory / "bytes.bin"
    bytes_data = b"\x00\x90\x93\xffABC"
    bytes_path.write_bytes(bytes_data)
    for path, data, options, expected in (
        (raw, raw_data, (), (b"LnFeed", b"A" * 20)),
        (bytes_path, bytes_data, (), (b"LnFeed", b"ABC")),
        (program, program_data, (), (b"LnFeed", b"MZ")),
        (raw, raw_data, ("/Oh=0",), (b"00000000:", b"41 41")),
        (raw, raw_data, ("/Ot=END",), (b"00000000", b"Wrap", b"A" * 20)),
        (program, program_data, ("/Oc=OEP",), (b"40001000", b"jmps")),
    ):
        mtime = path.stat().st_mtime_ns
        label = " ".join(options) if options else f"default Text for {path.name}"
        with PtySession(binary, path, f"startup {label}", read_only=True,
                        editor_options=options) as session:
            frame = session.current_frame_output()
            for marker in expected:
                if marker not in frame:
                    session.fail(f"missing startup frame marker {marker!r}")
            session.send(ESC, "Exit startup view", expect_exit=True)
            session.finish()
            session.expect_file(data, mtime_ns=mtime)

    first_hex = directory / "first-hex.bin"
    next_hex = directory / "next-hex.bin"
    first_bytes, next_bytes = b"A" * 1800, b"B" * 2048
    first_hex.write_bytes(first_bytes)
    next_hex.write_bytes(next_bytes)
    first_hex_mtime, next_hex_mtime = first_hex.stat().st_mtime_ns, next_hex.stat().st_mtime_ns
    with PtySession(binary, first_hex, "Last legacy option controls the argument viewport",
                    read_only=True, editor_options=("/Ot=END", "/Oh=ZZ", "/Oh=241"),
                    additional_files=(next_hex.name,)) as session:
        session.wait_until(
            lambda lines, _caret: "00000240:" in lines[1]
            and all("00000230:" not in line for line in lines),
            "Hex cold start did not place the target row at the top",
        )
        session.send(LEFT, "Move to the first byte of the top row")
        session.send(LEFT, "Scroll back by one row")
        before = len(session.output)
        session.resize(81, HEIGHT)
        if b"00000230:" not in session.output[before:]:
            session.fail("Hex did not scroll a row when the cursor crossed the top")
        session.open_file(b"\x1b[24;5~", "Open the next argument", "next-hex.bin")
        before = len(session.output)
        session.resize(WIDTH, HEIGHT)
        frame = session.output[before:]
        if b"00000240:" not in frame or b"00000230:" in frame:
            session.fail("the next Hex argument did not open with the target row at the top")
        session.open_file(b"\x1b[23;5~", "Restore the first argument", "first-hex.bin")
        before = len(session.output)
        session.resize(81, HEIGHT)
        frame = session.output[before:]
        if b"00000240:" not in frame or b"00000230:" in frame:
            session.fail("reopening the first Hex argument did not reapply the legacy offset")
        session.send(LEFT * 2, "Move above the legacy offset again")
        session.send(b"\x1b[20;5~", "Open the argument list on the current file", expect_output=b"2 files")
        session.send(b"\r", "Select the current argument")
        before = len(session.output)
        session.resize(WIDTH, HEIGHT)
        frame = session.output[before:]
        if b"00000240:" not in frame or b"00000230:" in frame:
            session.fail("selecting the current argument did not reapply the legacy offset")
        session.send(ESC, "Exit Hex", expect_exit=True)
        session.finish()
        session.expect_file(first_bytes, mtime_ns=first_hex_mtime)
        if next_hex.read_bytes() != next_bytes or next_hex.stat().st_mtime_ns != next_hex_mtime:
            session.fail("Hex argument navigation changed the second source")

    newer = directory / "second.bin"
    lines = b"".join(f"LINE-{number}\r\n".encode() for number in range(41))
    newer.write_bytes(lines)
    first_mtime, second_mtime = raw.stat().st_mtime_ns, newer.stat().st_mtime_ns
    with PtySession(binary, raw, "Apply startup to a file already opened through Files", read_only=True,
                    editor_options=("/Ot=END",), additional_files=(newer.name,)) as session:
        session.send(F9, "Open Files", expect_output=b">UP---DIR<")
        session.send(F10, "Open the Files mask", expect_output=b"Enter filter")
        session.send(PAGE_UP + b"second.bin\r", "Select a mask for the second file")
        session.send(DOWN, "Select the second file")
        session.send(b"\r", "Open the second file through Files at zero", expect_output=b"LINE-0")
        session.send(b"\x1b[20;5~", "Open the argument list with the current file selected",
                     expect_output=b"2 files")
        session.send(b"\r", "Select the same path through the argument list")
        before = len(session.output)
        session.resize(81, HEIGHT)
        if b"LINE-18" not in session.output[before:] or b"00000098" not in session.output[before:]:
            session.fail("explicit argument selection did not apply startup to the active file")
        session.send(ESC, "Exit the Files and arguments session", expect_exit=True)
        session.finish()
        session.expect_file(raw_data, mtime_ns=first_mtime)
        if newer.read_bytes() != lines or newer.stat().st_mtime_ns != second_mtime:
            session.fail("explicit argument selection changed the active source")

    with PtySession(binary, raw, "Text at EOF for each argument", read_only=True, record=record,
                    editor_options=("/Ot=END",), additional_files=(newer.name,)) as session:
        session.send(DOWN, "Save the second Text row as the first file's position")
        session.open_file(b"\x1b[24;5~", "Open the next argument at its own EOF", "second.bin")
        before = len(session.output)
        session.resize(81, HEIGHT)
        if b"LINE-18" not in session.output[before:] or b"00000098" not in session.output[before:]:
            session.fail("the next argument did not open on its last full Text page")
        session.send(F4 + F2, "Switch from the last Text page to Hex")
        before = len(session.output)
        session.resize(WIDTH, HEIGHT)
        frame = session.output[before:]
        if b"00000090:" not in frame or b"00000000:" in frame:
            session.fail("Hex did not start on the aligned row of the previous Text viewport")
        session.open_file(b"\x1b[23;5~", "Restore the first file", "initial.bin")
        before = len(session.output)
        session.resize(81, HEIGHT)
        if b"00000000" not in session.output[before:] or b"Wrap" not in session.output[before:]:
            session.fail("reopening the first argument did not reapply the legacy Text end position")
        session.send(ESC, "Exit the argument session", expect_exit=True)
        session.finish()
        session.expect_file(raw_data, mtime_ns=first_mtime)
        if newer.read_bytes() != lines or newer.stat().st_mtime_ns != second_mtime:
            session.fail("startup or argument navigation changed the second source")
        return sanitized_events(session.events, str(directory.resolve()))


def file_lifecycle(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    directory.mkdir()
    current = directory / "current.bin"
    prior = directory / "prior.bin"
    moved = directory / "moved.bin"
    current.write_bytes(b"first-source-data")
    prior.write_bytes(b"prior-source-data")
    prior_mtime = prior.stat().st_mtime_ns
    with PtySession(binary, current, "reread, reload and leave", record=record,
                    additional_files=(prior.name,)) as session:
        session.open_file(b"\x1b[24;5~", "Visit the other command-line file", "prior.bin")
        session.open_file(b"\x1b[23;5~", "Return to the first file", "current.bin")
        session.send(F4 + F2, "Select Hex on the reopened file", expect_output=b"PutBlk")
        session.send(F3 + b"42A", "Stage an edit and leave one nibble pending")
        session.send(b"\x1b[21;3~", "Reject Leave during edit", expect_output=b"Save with F9 or discard")
        session.expect_file(b"first-source-data")
        session.send(ESC, "Discard the edit before refreshing")
        current.write_bytes(b"reread-HERE!data")
        session.send(b"\x1b[1;5S", "Reread in-place changes")
        before = len(session.output)
        session.resize(81, HEIGHT)
        if b"eread-HERE!data" not in session.output[before:]:
            session.fail("ReRead did not display the updated contents")
        current.rename(moved)
        current.write_bytes(b"replacement-HERE")
        replacement_mtime = current.stat().st_mtime_ns
        session.send(b"\x1b[1;5S", "Reject a different file identity", expect_output=b"replacement file")
        session.send(b"\x1b[1;3S", "Explicitly reload the replacement")
        before = len(session.output)
        session.resize(WIDTH, HEIGHT)
        if b"eplacement-HERE" not in session.output[before:]:
            session.fail("ReLoad did not display the replacement contents")
        session.open_file(b"\x1b[21;3~", "Leave the current file and return to the last visit", "prior.bin")
        session.send(b"\x1b[21;3~", "Leave keeps the last file open", require_output=False)
        before = len(session.output)
        session.resize(81, HEIGHT)
        if b"prior.bin" not in session.output[before:] or b">UP---DIR<" in session.output[before:]:
            session.fail("Leave changed the last open file")
        session.send(F10, "Exit the last visit without changing its timestamp", expect_exit=True)
        session.finish()
        session.expect_file(b"replacement-HERE", mtime_ns=replacement_mtime)
        if moved.read_bytes() != b"reread-HERE!data" or prior.read_bytes() != b"prior-source-data":
            session.fail("file lifecycle commands changed the other files")
        if prior.stat().st_mtime_ns != prior_mtime:
            session.fail("leaving rewrote the previous file's timestamp")
        return sanitized_events(session.events, str(directory.resolve()))


def stored_file_paths(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    path, mtime_ns = fixture(directory)
    first = directory / "one"
    second = directory / "two"
    first.mkdir()
    second.mkdir()
    (first / "one-only.bin").write_bytes(b"first location")
    (second / "two-only.bin").write_bytes(b"second location")
    with PtySession(binary, path, "Files roots and stored directories", record=record) as session:
        session.send(F9, "Open Files for the active document")
        session.send(HOME + DOWN + b"\r", "Enter the first directory", expect_output=b"one-only.bin")
        session.send(b"\x1b[1;5P", "Store the first directory with Ctrl+F1", require_output=False)
        session.send(HOME + b"\r", "Go up to the parent listing")
        session.send(HOME + DOWN * 2 + b"\r", "Enter the second directory", expect_output=b"two-only.bin")
        session.send(b"\x1b[1;5R", "Store the second directory with Ctrl+F3", require_output=False)
        session.send(b"\x1b[1;5Q", "Recall the first directory with Ctrl+F2")
        before = len(session.output)
        session.resize(81, HEIGHT)
        if b"one-only.bin" not in session.output[before:]:
            session.fail("Ctrl+F2 did not restore the first directory")
        session.send(b"\x1b[1;5S", "Recall the second directory with Ctrl+F4")
        before = len(session.output)
        session.resize(WIDTH, HEIGHT)
        if b"two-only.bin" not in session.output[before:]:
            session.fail("Ctrl+F4 did not restore the second directory")
        session.send(b"\x1b[1;3P", "Open the host root chooser", expect_output=b"Select")
        session.send(ESC, "Cancel the root chooser and stay in the current directory")
        before = len(session.output)
        session.resize(81, HEIGHT)
        if b"two-only.bin" not in session.output[before:]:
            session.fail("canceling the root chooser changed the directory")
        session.send(ESC, "Cancel Files and return to the active document")
        session.resize(WIDTH, HEIGHT)
        session.send(F9, "Reopen Files in the same process", expect_output=b"two-only.bin")
        session.send(CTRL_G, "Open Files Help without a function key", expect_output=b"[FileList]")
        # Nine plain and nine Alt commands precede Ctrl+F1 Store and Ctrl+F2 recal0.
        session.send(HOME + DOWN * 19, "Select the first recall command in Files Help")
        session.expect_current_frame(b"recal0", "Files Help did not show the first recall command")
        session.send(b" ", "Recall the first slot through Files Help")
        session.expect_current_frame(b"one-only.bin", "Help did not restore the first stored path")
        session.send(ESC, "Cancel Files again")
        session.send(ESC, "Exit without changing the file", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        events = sanitized_events(session.events, str(directory.resolve()))

    with PtySession(binary, path, "Files slots after restart") as session:
        session.send(F9, "Open Files in a new process", expect_output=b">UP---DIR<")
        for key in (b"\x1b[1;5Q", b"\x1b[1;5S"):
            session.send(key, "Try to recall a previous process's path slot", require_output=False)
            frame = session.current_frame_output()
            if b"one-only.bin" in frame or b"two-only.bin" in frame:
                session.fail("a path slot survived the process restart")
            if path.name.encode() not in frame:
                session.fail("an empty path slot moved Files away from the working directory")
        session.send(ESC, "Cancel Files in the new process")
        session.send(F10, "Exit the new process", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
    return events


def history_alternate_and_file_information(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    from terminal_screen import TerminalScreen

    path, mtime_ns = fixture(directory)
    previous = directory / "prior.bin"
    alternate = directory / "alternate.bin"
    original_visit = directory / "held.bin"
    previous.write_bytes(b"first visit")
    alternate.write_bytes(b"new target")
    previous_mtime = previous.stat().st_mtime_ns
    alternate_mtime = alternate.stat().st_mtime_ns
    with PtySession(binary, path, "file information and alternate history opening", record=record,
                    additional_files=(previous.name,)) as session:
        session.send(F1 + b"i", "Open the license panel through Help", expect_output=b"MIT")
        session.send(F2, "Open contextual file information", expect_output=b"Modified UTC")
        session.send(ESC, "Return to the Help that opened the panel", expect_output=b"Tab lists modifier keys")
        session.send(b"i", "Open the license panel again", expect_output=b"MIT")
        session.send(b"i", "Open the same file information with an ordinary key", expect_output=b"Modified UTC")
        session.send(ESC, "Return to Help again", expect_output=b"Tab lists modifier keys")
        session.send(ESC, "Return to the document")
        session.open_file(b"\x1b[24;5~", "Visit prior.bin", "prior.bin")
        session.send(b"\x1b[23;5~", "Return to the initial file")
        session.send(b"\x08" + DOWN, "Select the prior visit in History", expect_output=b"Mode  Offset")
        previous.rename(original_visit)
        session.send(b"\r", "Refuse the missing visited file", expect_output=b"File not found")
        session.send(ESC, "Dismiss the alert and retain the History selection")
        session.send(ESC, "Return to the same document without selecting the missing file")
        session.expect_current_frame(path.name.encode(), "History lost the active file after refusal")

        previous.write_bytes(b"new-revision")
        replacement_mtime = previous.stat().st_mtime_ns
        session.send(b"\x1b[24;5~", "Open the next argument from the original argument index",
                     expect_output=b"prior.bin")
        session.expect_current_frame(b"new-revision", "navigation did not open the replacement bytes")
        session.send(b"\x1b[23;5~", "Return to the initial argument")
        session.send(b"\x08" + DOWN, "Select the replaced visit in History", expect_output=b"Mode  Offset")
        session.send(b"\x1b[13;5u", "Open the alternate field with Ctrl+Enter", expect_output="░".encode())
        session.send(ESC, "Cancel the alternate field and keep the selected visit")
        session.send(F4, "Reopen the field with the legacy fallback", expect_output="░".encode())
        session.send(ESC, "Return to the selected History row")
        session.send(CTRL_G, "Open History Help without F1", expect_output=b"[HistoryFiles]")
        session.send(DOWN + b" ", "Open the alternate path from Help", expect_output="░".encode())
        session.send(b"missing.bin\r", "Replace the prefilled path and reject the missing target", expect_output=b"File not found")
        session.send(ESC, "Dismiss the alert and recover the same path draft", expect_output=b"missing.bin")
        session.send(LEFT * 2, "Move the caret inside the recovered draft")
        before_help = TerminalScreen(WIDTH, HEIGHT)
        before_help.feed(session.output)
        for help_key in (F1, CTRL_G):
            session.send(help_key, "Open Help for the alternate path field", expect_output=b"[History path]")
            session.send(bracketed_paste(b"unwanted.bin\r" + F9), "Keep pasted input inside Help",
                         require_output=False)
            session.send(b"\r", "Close Help without opening the draft", expect_output=b"missing.bin")
            restored = TerminalScreen(WIDTH, HEIGHT)
            restored.feed(session.output)
            if (restored.cursor() != before_help.cursor()
                    or not restored.contains("missing.bin")
                    or restored.contains("unwanted.bin")):
                session.fail("History path Help changed the draft or its caret")
            session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(CTRL_U + bracketed_paste(b"alternate.bin"), "Replace the invalid draft")
        session.open_file(b"\r", "Open the confirmed alternate file", "alternate.bin")
        session.expect_current_frame(b"new target", "alternate file contents were not displayed")
        session.send(ESC, "Exit without changing either file", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        for checked, expected, stamp in (
            (original_visit, b"first visit", previous_mtime),
            (previous, b"new-revision", replacement_mtime),
            (alternate, b"new target", alternate_mtime),
        ):
            if checked.read_bytes() != expected or checked.stat().st_mtime_ns != stamp:
                session.fail("opening through History modified a file or its timestamp")
        return sanitized_events(session.events, str(directory.resolve()))


def file_panel_commands(binary: Path, directory: Path) -> None:
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "execute Files and History commands from Help") as session:
        session.send(F9, "Open the file list", expect_output=b">UP---DIR<")
        session.send(ALT_F5, "Identify the selected file")
        window = session.wait_for_screen("File information", "Alt+F5 opened no window").lines()
        for label in ("File size", "Modified UTC", "Type"):
            if not any(label in row for row in window):
                session.fail(f"the file information has no {label}")
        session.send(ESC, "Return to the same row of the list")
        session.send(F1, "Open Files Help", expect_output=b"[FileList]")
        session.send(DOWN * 13 + b" ", "Run Info from Files Help")
        session.wait_for_screen("File information", "Files Help did not open Info")
        session.send(ESC, "Return to Files from Info")
        session.send(F1, "Reopen Files Help", expect_output=b"[FileList]")
        (directory / "arrived.bin").write_bytes(b"new listing")
        session.send(DOWN * 12 + b" ", "Run ReRead without Alt+F4", expect_output=b"arrived.bin")
        session.send(F1, "Reopen Files Help", expect_output=b"[FileList]")
        session.send(DOWN * 7 + b" ", "Open History from Help", expect_output=b"Mode  Offset")
        session.send(F1, "Open History Help", expect_output=b"[HistoryFiles]")
        session.send(DOWN * 4 + b" ", "Return to Files from History Help", expect_output=b">UP---DIR<")
        session.send(ESC + ESC, "Close Files and the document", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)


def start_options_in_files(binary: Path, directory: Path) -> None:
    """Open a file from Files without and with the options of the command line."""
    directory.mkdir(parents=True)
    first, second = directory / "first.bin", directory / "second.bin"
    first.write_bytes(bytes(range(256)))
    second.write_bytes(bytes(reversed(range(256))))
    alt_f9 = b"\x1b[20;3~"
    with PtySession(binary, first, "reuse the start options in Files",
                    editor_options=("/Oh=20",)) as session:
        press(session, F9, "Open Files", "second.bin")
        press(session, DOWN + b"\r", "Open the other file", "second.bin")
        session.wait_until(lambda rows, _: "00000000" in rows[0], "a new file starts at zero")
        press(session, F9, "Open Files again", "first.bin")
        press(session, alt_f9 + b"\r", "Switch the options on and open the file", "second.bin")
        session.wait_until(
            lambda rows, _: "00000020" in rows[0] and any("DF DE DD DC" in row for row in rows),
            "the file did not open in Hex at the offset of the command line")
        session.send(F10, "Exit", expect_exit=True)
        session.finish()
    if first.read_bytes() != bytes(range(256)) or second.read_bytes() != bytes(reversed(range(256))):
        raise SmokeFailure("opening a file changed it")


def screen_bookmarks(binary: Path, directory: Path, *, record: bool) -> list[list]:
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "screen bookmarks", record=record) as session:
        def expect_input(data: bytes, label: str, *checks: bytes) -> None:
            before = len(session.output)
            session.send(data, label)
            session.wait_for_markers(
                before, checks, lambda code: f"missing bookmark output {code!r} after {label}"
            )

        diamond = "♦".encode()
        session.send(F5, "Open Goto in Hex view")
        session.send(b"22E\r", "Set the first bookmark position")
        expect_input(b"+", "Save the first Hex screen", diamond)
        session.send(RIGHT, "Move to the second bookmark position")
        expect_input(b"+", "Save a second numbered Hex screen", diamond)
        session.send(b"\x1b[1;5H", "Go to the first file byte")
        # The terminal diff rewrites only changed digits of the 80-column title.
        expect_input(b"\x1b1", "Restore the first Hex screen", b"\x1b[1;59H22E", diamond)
        expect_input(b"\x1b2", "Restore the second Hex screen", b"\x1b[1;61HF", diamond)
        session.send(b"\x1b-", "Delete the second bookmark")
        session.send(b"\r", "Switch to Code and its separate bookmark table")
        expect_input(b"+", "Store a Code position independently", diamond)
        session.send(b"\x1b0", "Clear all mode tables")
        session.send(ESC, "Exit the view", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        return session.events


def revision_bound_annotations(binary: Path, directory: Path) -> None:
    path, mtime_ns = fixture(directory)
    sidecar = path.with_name(path.name + ".hiewbie-meta.json")
    f12 = b"\x1b[24~"
    shift_f12 = b"\x1b[24;2~"
    ctrl_f3 = b"\x1b[1;5R"
    ctrl_f4 = b"\x1b[1;5S"
    ctrl_f5 = b"\x1b[15;5~"

    def screen_text(session: PtySession) -> str:
        from terminal_screen import TerminalScreen

        screen = TerminalScreen(WIDTH, HEIGHT)
        screen.feed(session.output)
        return "\n".join(screen.lines())

    def expect(session: PtySession, marker: str, message: str, *,
               title: bool = False, present: bool = True) -> None:
        deadline = min(session.deadline, time.monotonic() + ACTION_SECONDS)
        while True:
            text = screen_text(session)
            if title:
                text = text.split("\n", 1)[0]
            if (marker in text) == present:
                return
            if time.monotonic() >= deadline:
                session.fail(f"{message}. Actual screen: {text!r}")
            session.read_available(0.025)

    with PtySession(binary, path, "save annotations without writing to the source", read_only=True) as session:
        session.settle(require_output=False, output_marker=(0, b"Quit"))
        session.send(F5 + b"22E\r", "Locate the named byte")
        session.send(shift_f12, "Open the name field")
        session.send(b"EntryAlpha\r", "Name a byte")
        session.send(b";AuditNote\r", "Add a comment")
        session.send(b"+", "Store the original Hex viewport")
        session.send(b"\x1bm", "Open the color palette", expect_output=b"Color: 70")
        session.send(LEFT * 6 + UP * 6, "Choose attribute 1A", expect_output=b"Color: 1A")
        session.send(b"\r", "Color the current byte green")
        session.send(F5 + b"230\r", "Locate a byte for a palette attribute")
        session.send(b"\x1bm", "Reopen the palette at the last color", expect_output=b"Color: 1A")
        session.send(DOWN * 3 + RIGHT * 5, "Choose attribute 4F", expect_output=b"Color: 4F")
        session.send(b"\r", "Color the byte white on red")
        session.send(f12, "Review names, comments, and ranges", expect_output=b"EntryAlpha")
        expect(session, "AuditNote", "Comment is missing from Names")
        expect(session, "Green", "Color mark is missing from Names")
        expect(session, "Color 4F", "Attribute mark is missing from Names")
        session.send(F1, "Open Names Help", expect_output=b"[Names]")
        # Help lists Ctrl+F3 Bkmark after the eleven HIEW functions and
        # Ctrl+F2 Colors.
        session.send(DOWN * 12 + b" ", "Opt into bookmark persistence through Help")
        expect(session, "Bookmarks are saved", "Help did not keep the bookmarks with the names")
        session.send(ESC, "Close Names")
        save_state(session, "Checkpoint the sidecar", commit_path=sidecar,
                   expect_output=b"Annotation sidecar saved")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(ESC, "Exit the read-only editor", expect_exit=True)
        session.finish()
        saved = json.loads(sidecar.read_text(encoding="utf-8"))
        if saved["version"] != 4 or {"kind": "color", "value": 0x4F} not in [
            entry["value"] for entry in saved["metadata"]["annotations"]
        ]:
            session.fail("The attribute mark did not save as sidecar version 4")

    with PtySession(binary, path, "restore a matching annotation revision") as session:
        session.settle(require_output=False, output_marker=(0, b"Quit"))
        session.send(b"\x1b1", "Restore the numbered screen")
        expect(session, "0000022E", "Bookmark did not restore the saved Hex position", title=True)
        session.send(F5 + b"0\r", "Return to the first byte")
        expect(session, "00000000", "Goto did not finish before color navigation", title=True)
        session.send(b"\x1bn", "Navigate to the next color mark")
        expect(session, "0000022E", "Next color mark did not navigate", title=True)
        session.send(f12 + b"\r", "Follow the restored name")
        expect(session, "0000022E", "Name did not navigate", title=True)
        session.send(shift_f12 + b"EntryEdited\r", "Rename the restored entry")
        # Names selects the entry at the cursor; sorted by text, the comment comes first.
        session.send(f12, "Reopen Names on the renamed entry")
        expect(session, "EntryEdited", "The list did not show the renamed entry")
        session.send(b"\x1b[3~", "Remove the saved comment")
        expect(session, "AuditNote", "Removed comment remained in Names", present=False)
        session.send(ESC, "Close Names before publishing")
        save_state(session, "Publish the renamed entry and deleted comment", commit_path=sidecar,
                   expect_output=b"Annotation sidecar saved")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()

    path.write_bytes(FIXTURE_BYTES[:-1])
    replacement_mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "quarantine a stale annotation revision") as session:
        session.settle(require_output=False, output_marker=(0, b"Quit"))
        expect(session, "Stale annotations", "Mismatched revision was silently applied")
        session.send(f12, "Inspect the stale sidecar")
        session.send(b"\r", "Try following the stale name")
        expect(session, "Stale annotation", "Stale name was allowed to navigate")
        session.send(ESC, "Close the message")
        old_sidecar = sidecar.read_bytes()
        session.send(ctrl_f3, "Change the bookmark policy of the stale sidecar")
        expect(session, "Bookmarks are saved", "Ctrl+F3 did not change the bookmark policy")
        session.send(ctrl_f3 + ESC, "Restore the policy and close Names")
        save_state(session, "Try to save without reconciling")
        expect(session, "Use F12 then Ctrl-F4", "A stale revision allowed a sidecar save")
        if sidecar.read_bytes() != old_sidecar:
            session.fail("The stale sidecar changed before reconciliation")
        # The note replaces a red question, so its bytes can arrive in pieces.
        session.send(f12 + ctrl_f4 + b"y", "Explicitly reconcile the revision")
        expect(session, "Ctrl-F5 moves", "Ctrl+F4 did not keep the stale entries")
        # Typed letters select the first entry that starts with them.
        session.send(ESC, "Close the reconciliation note")
        session.send(b"E" + ctrl_f5, "Reattach the name to the current byte")
        session.send(ESC, "Close Names")
        save_state(session, "Save the explicitly reconciled metadata", commit_path=sidecar,
                   expect_output=b"Annotation sidecar saved")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES[:-1], mtime_ns=replacement_mtime)

    with PtySession(binary, path, "rebase sidecar after an explicit structural save") as session:
        session.settle(require_output=False, output_marker=(0, b"Quit"))
        session.send(F5 + b"0\r" + F3 + b"\x0258", "Insert one byte before the reattached name")
        session.expect_file(FIXTURE_BYTES[:-1], mtime_ns=replacement_mtime)
        session.send(F9, "Commit the structural change", commit_path=path)
        with_insert = b"X" + FIXTURE_BYTES[:-1]
        session.expect_file(with_insert)
        after_edit_mtime = path.stat().st_mtime_ns
        save_state(session, "Publish annotation rebasing", commit_path=sidecar,
                   expect_output=b"Annotation sidecar saved")
        session.expect_file(with_insert, mtime_ns=after_edit_mtime)
        session.send(F10, "Keep the new source timestamp and exit", expect_exit=True)
        session.finish()

    with PtySession(binary, path, "reopen rebased metadata") as session:
        session.settle(require_output=False, output_marker=(0, b"Quit"))
        session.send(f12, "Inspect the rebased name")
        expect(session, "00000001  EntryEdited", "Saved metadata lost the rebased offset")
        session.send(b"E\r", "Follow the reattached name to the surviving byte")
        expect(session, "00000001", "Rebased name did not navigate to the surviving byte", title=True)
        session.send(F10, "Exit after the follow", expect_exit=True)
        session.finish()

    sidecar.write_bytes(b"not JSON")
    with PtySession(binary, path, "open raw bytes with malformed metadata") as session:
        session.settle(require_output=False, output_marker=(0, b"Quit"))
        expect(session, "Annotation sidecar ignored", "Malformed sidecar did not produce visible fallback")
        session.send(F5 + b"22E\r", "Navigate raw bytes despite malformed metadata")
        expect(session, "0000022E", "Malformed metadata blocked raw Goto", title=True)
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
    if sidecar.read_bytes() != b"not JSON":
        raise RuntimeError("The invalid sidecar was overwritten")


def navigation_return(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    path = directory / "return.bin"
    generated = bytearray(b"." * 0xB00)
    for offset, label in [
        (0x20, b"OPEN-ORIGIN"),
        (0x1B0, b"FIRST-ORIGIN"),
        (0x590, b"SEARCH-ORIGIN"),
        (0x950, b"NEEDLE"),
    ]:
        generated[offset:offset + len(label)] = label
    data = bytes(generated)
    path.write_bytes(data)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "view Backspace cycles Goto origins and Search hits", record=record) as session:
        def expect_text(action: bytes, label: str, expected: bytes, *, ready: bytes | None = None) -> None:
            before = len(session.output)
            session.send(action, label, expect_output=ready)
            output = re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]", b"", session.output[before:])
            if expected not in output:
                session.fail(f"missing viewport text {expected!r} after {label}")

        expect_text(F5 + b"22E\r", "Scroll Hex to the first position", b"FIRST-ORIGIN")
        expect_text(F5 + b"600\r", "Goto a second Hex viewport", b"SEARCH-ORIGIN")
        # The input dialog echoes NEEDLE before the search. Wait until the
        # Hex view's DatRef slot returns before checking the result.
        expect_text(F7 + b"4E4545444C45\r", "Search for the later byte sequence",
                    b"NEEDLE", ready=b"DatRef")
        session.send(F4 + F3, "Switch to Decode at the search result")
        expect_text(BACKSPACE, "Backspace restores the saved Hex Search hit", b"NEEDLE")
        session.send(F5, "Open Goto without selecting another destination")
        session.send(ESC, "Cancel Goto without adding another history entry")
        expect_text(BACKSPACE, "Backspace restores the first Hex viewport", b"FIRST-ORIGIN")
        expect_text(BACKSPACE, "Backspace reaches the opening screen", b"OPEN-ORIGIN")
        expect_text(BACKSPACE, "Backspace wraps to the newest Search hit", b"NEEDLE")
        session.send(ESC, "Exit without editing", expect_exit=True)
        session.finish()
        session.expect_file(data, mtime_ns=mtime_ns)
        return session.events


def reference_navigation_return(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "references.bin"
    target = 0x980
    generated = bytearray(b"\xcc" * 0xB00)
    generated[0x20:0x25] = b"\xe9" + struct.pack("<i", target - 0x25)
    generated[0x460:0x465] = b"\xe8" + struct.pack("<i", target - 0x465)
    marker = b"REFERENCE-HOME"
    generated[target + 1:target + 1 + len(marker)] = marker
    original = bytes(generated)
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "reference navigation return", read_only=True) as session:
        session.send(F4 + F2 + F5 + b"980\r", "Open the target in Hex", expect_output=marker)
        session.send(F6, "Find the first reference and open Decode", expect_output=b"jmp")
        session.send(b"\x1b[17;5~", "Find the next reference", expect_output=b"call")
        session.send(BACKSPACE, "Begin the Decode hit cycle at the latest hit", require_output=False)
        session.send(BACKSPACE, "Cycle to the earlier reference", expect_output=b"jmp")
        session.send(b"0", "Use the same hit cycle with the JumpTable key", expect_output=b"call")
        session.send(F4 + F2, "Go back to Hex without changing its saved reference origin")
        session.send(BACKSPACE, "Recover the original Hex viewport", expect_output=marker)
        session.send(BACKSPACE, "Return from Goto to the opening Hex viewport")
        session.send(ESC, "Exit the read-only view", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime_ns)

    with PtySession(binary, path, "reference search through the command catalog", read_only=True) as session:
        session.send(b"\r", "Open Decode before starting a reference search")
        # As in HIEW, continuing before any F6 search shows No target.
        session.send(
            catalog_command_keys("analysis.next-reference"), "Continue with no current scan",
            expect_output=b"No target",
        )
        session.send(ESC, "Close the message")
        session.send(F4 + F2 + F5 + b"980\r", "Open the target in Hex", expect_output=marker)
        session.send(
            catalog_command_keys("analysis.find-references"), "Find the first reference from the catalog",
            expect_output=b"jmp",
        )
        session.send(
            catalog_command_keys("analysis.next-reference"), "Continue without Ctrl+F6", expect_output=b"call",
        )
        session.send(ESC, "Exit the read-only view", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime_ns)

    with PtySession(binary, path, "contextual Help in the reference list", read_only=True) as session:
        session.send(F4 + F2 + F5 + b"980\r", "Open the target in Hex", expect_output=marker)
        session.send(
            catalog_command_keys("analysis.reference-list"), "Open the reference-list arguments",
            expect_output=b"raw_pointers",
        )
        session.send(b"\r", "Find references using the default scope", expect_output=b"2 hits")
        session.send(DOWN, "Select the later call", require_output=False)
        screen = TerminalScreen(WIDTH, HEIGHT)
        screen.feed(session.output)
        results = screen.lines()
        before_help = len(session.output)
        session.send(CTRL_G, "Open reference-list Help through the legacy binding", expect_output=b"[Reference results]")
        session.send(PAGE_DOWN, "Page inside Help without paging the results", require_output=False)
        session.send(ESC, "Restore the selected reference")
        screen.feed(session.output[before_help:])
        if screen.lines() != results:
            session.fail("closing Help changed the result page or selection")
        session.send(b"\r", "Follow the selected call", expect_output=b"call")
        session.expect_current_frame(b"00000460", "the selected reference did not open at its exact source")
        session.send(BACKSPACE, "Return to the reference list", expect_output=b"References to")
        session.send(b"\r", "Reopen the selected call after returning", expect_output=b"call")
        session.expect_current_frame(b"00000460", "Backspace lost the selected call")
        session.send(BACKSPACE, "Return to the same reference list", expect_output=b"References to")
        session.send(ESC, "Close references and keep the original position")
        session.expect_current_frame(b"00000980", "closing the list lost the exact Hex target")
        session.expect_current_frame(marker, "closing the list lost the target bytes")
        session.send(ESC, "Exit the read-only view", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime_ns)


def decode_eof_context(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "decode-eof.bin"
    source = b"\x90" * 1800
    path.write_bytes(source)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "Decode context at EOF", editor_options=("/Oc=END",)) as session:
        if b"000005BD:" not in session.output or b"00000707:" not in session.output:
            session.fail("Decode startup did not show the full final page")
        session.send(LEFT * 2, "Move into the previous instruction row")
        session.send(PAGE_DOWN, "Select the final instruction")
        before = len(session.output)
        session.resize(WIDTH + 1, HEIGHT)
        if b"000005BD:" not in session.output[before:]:
            session.fail("Decode Page Down replaced the current final page")
        session.resize(WIDTH, HEIGHT)
        session.send(b"\x1b[1;5H", "Return to the first byte")
        session.send(F5 + b"707\r", "Go to the last byte")
        before = len(session.output)
        session.resize(WIDTH + 1, HEIGHT)
        if b"00000662:" not in session.output[before:]:
            session.fail("Decode Goto did not put the selected byte halfway down")
        session.send(BACKSPACE, "Restore the first page")
        before = len(session.output)
        session.resize(WIDTH, HEIGHT)
        if b"00000000:" not in session.output[before:]:
            session.fail("Decode Backspace did not recover the viewport before Goto")
        session.send(b"\x1b[18;5~", "Find a different byte and reach EOF")
        before = len(session.output)
        session.resize(WIDTH + 1, HEIGHT)
        if b"00000662:" not in session.output[before:]:
            session.fail("Decode Other did not open the same centered EOF viewport")
        session.send(ESC, "Exit Decode", expect_exit=True)
        session.finish()
        session.expect_file(source, mtime_ns=mtime)

    source = bytes.fromhex("83 C0 01") * 600
    path.write_bytes(source)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "Decode Up at the top row",
                    editor_options=("--mode", "code", "--arch", "x86-16", "--raw")) as session:
        session.send(b"\x1b[1;5F", "Reach the last byte")
        session.wait_until(lambda rows, _: "000006C6:" in rows[1], "wrong last Decode page")
        session.send(UP * 21, "Reach the first visible instruction")
        session.wait_until(lambda rows, _: "000006C6" in rows[0], "Up did not reach the top")
        for top in (0x6C3, 0x6C0, 0x6BD):
            session.send(UP, "Reveal one preceding instruction")
            session.wait_until(
                lambda rows, _, top=top: (
                    f"{top:08X}" in rows[0]
                    and all(f"{top + 3 * i:08X}: 83C001" in row
                            for i, row in enumerate(rows[1:-1]))
                ),
                f"Decode Up lost instruction alignment at {top:X}h",
            )
        session.send(ESC, "Exit Decode", expect_exit=True)
        session.finish()
        session.expect_file(source, mtime_ns=mtime)


def decode_x86(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    path = directory / "decode.bin"
    data = bytes.fromhex("EB 00") * 14 + bytes.fromhex("C3")
    path.write_bytes(data)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "automatic x86 Decode and visible branch shortcuts", record=record) as session:
        def expect_input(value: bytes, label: str, *checks: bytes) -> None:
            before = len(session.output)
            session.send(value, label)
            session.wait_for_markers(
                before,
                checks,
                lambda check: f"missing Decode output {check!r} after {label}",
                strip_sgr=True,
            )

        expect_input(b"\r", "Enter Decode on ordinary raw bytes", b"a32", b"jmps", "--↓A".encode())
        expect_input(b"a", "Use the tenth visible branch", b"\x1b[1;60H14")
        expect_input(b"0", "Return to the saved byte", b"\x1b[1;60H00")
        expect_input(b"\x1b[1;5P", "Select the 64-bit x86 decoder", b"64")
        session.send(ESC, "Exit without editing", expect_exit=True)
        session.finish()
        session.expect_file(data, mtime_ns=mtime_ns)
        return session.events


def jump_table_navigation(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    first = directory / "branches.bin"
    second = directory / "second.bin"
    data = bytes.fromhex("EB 00") * 14 + bytes.fromhex("C3")
    for path in (first, second):
        path.write_bytes(data)
    first_mtime = first.stat().st_mtime_ns
    second_mtime = second.stat().st_mtime_ns
    default_ini = directory / "hiew8.ini"
    explicit_ini = directory / "branch keys.ini"
    default_data = b'[HiewIni 5.03]\r\nJumpTable = "YBT"\r\n'
    explicit_data = b'[HiewIni 5.03]\r\nJumpTable = "ZQS"\r\n'
    default_ini.write_bytes(default_data)
    explicit_ini.write_bytes(explicit_data)
    with PtySession(binary, first, "JumpTable from the working directory") as session:
        before = len(session.output)
        session.send(b"\r", "Use the working-directory configuration")
        changed = re.sub(rb"\x1b\[[0-9;]*m", b"", session.output[before:])
        if "--↓B".encode() not in changed or "--↓T".encode() not in changed:
            session.fail("working-directory hiew8.ini did not set the Decode labels")
        session.send(ESC, "Exit the default configuration session", expect_exit=True)
        session.finish()
    with PtySession(
        binary, first, "configured JumpTable follows and returns",
        record=record, additional_files=(second.name,),
        editor_options=("--mode", "hex", f"/INI={explicit_ini.name}"),
    ) as session:
        def expect_input(action: bytes, label: str, *checks: bytes) -> None:
            before = len(session.output)
            session.send(action, label)
            session.wait_for_markers(
                before,
                checks,
                lambda check: f"missing JumpTable output {check!r} after {label}",
                strip_sgr=True,
            )

        expect_input(b"\r", "Enter Decode with the explicit JumpTable", "--↓Q".encode(), "--↓S".encode())
        expect_input("Ы".encode(), "Follow the second label using its Cyrillic key", b"\x1b[1;61H4")
        session.send(b"0", "The old default return key has no mapping", require_output=False)
        expect_input(b"z", "Use the configured return key", b"\x1b[1;61H0")
        before = len(session.output)
        session.send(
            b"\x1b[24;5~",
            "Switch to the next command-line file",
            expect_output=b"second.bin",
            action_seconds=60.0,
        )
        changed = re.sub(rb"\x1b\[[0-9;]*m", b"", session.output[before:])
        if b"second.bin" not in changed:
            session.fail("missing JumpTable output b'second.bin' after file switch")
        expect_input(F4 + F3, "The new file uses the same JumpTable", "--↓Q".encode(), "--↓S".encode())
        session.send(ESC, "Exit without editing", expect_exit=True)
        session.finish()
        session.expect_file(data, mtime_ns=first_mtime)
        if second.read_bytes() != data or second.stat().st_mtime_ns != second_mtime:
            session.fail("navigation changed the second file")
        if default_ini.read_bytes() != default_data or explicit_ini.read_bytes() != explicit_data:
            session.fail("navigation modified the INI files")
        return session.events



def invalid_jump_table_navigation(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "invalid-keys.exe"
    original = pe_fixture_bytes()
    path.write_bytes(original)
    opening_mtime = path.stat().st_mtime_ns
    invalid_ini = directory / "invalid.ini"
    invalid_data = b'[HiewIni 5.03]\r\nJumpTable = "ZQQ"\r\n'
    invalid_ini.write_bytes(invalid_data)
    with PtySession(binary, path, "invalid JumpTable keeps default follow and return",
                    editor_options=("--mode", "decode", "--ini", invalid_ini.name)) as session:
        def expect_position(suffix: str, *, branch_label: bool = False) -> None:
            lines, _ = session.wait_until(lambda lines, _: f"00000001`{suffix}" in lines[0],
                                          f"expected mapped JumpTable address {suffix}")
            if branch_label and not any("--↓1" in line for line in lines):
                session.fail("the rendered branch did not use the fallback label")

        session.settle(require_output=False, output_marker=(0, b"JumpTable keys must be distinct"))
        session.send(F5 + b".140001000\r", "Go to the mapped entry point")
        expect_position("40001000", branch_label=True)
        session.send(b"1", "Follow the fallback branch label")
        expect_position("40001006")
        session.send(b"0", "Return through the fallback label")
        expect_position("40001000", branch_label=True)
        session.send(F10, "Exit after navigation", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=opening_mtime)
        if invalid_ini.read_bytes() != invalid_data:
            session.fail("navigation modified the invalid configuration")


def mixed_mapped_navigation(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    source = mixed_navigation_pe_bytes()
    first = directory / "nav.exe"
    second = directory / "other.exe"
    first.write_bytes(source)
    second.write_bytes(source)
    first_mtime = first.stat().st_mtime_ns
    second_mtime = second.stat().st_mtime_ns
    for kind, keys, follow, back in (("valid", b"ZQS", b"q", b"z"), ("invalid", b"ZQQ", b"1", b"0")):
        ini = directory / f"{kind}.ini"
        config = b'[HiewIni 5.03]\r\nJumpTable = "' + keys + b'"\r\n'
        ini.write_bytes(config)
        with PtySession(binary, first, f"mapped navigation and {kind} JumpTable", read_only=True,
                        additional_files=(second.name,),
                        editor_options=("--mode=decode", "--offset=200", f"--ini={ini.name}"),
                        session_seconds=35.0) as session:
            screen = TerminalScreen(WIDTH, HEIGHT)
            consumed = 0

            def expect(address: str, *, marked: bool | None = None) -> str:
                nonlocal consumed
                (title, row, *_), _ = session.wait_until(
                    lambda lines, _: f"{address}│" in lines[0], f"expected title address {address!r}")
                screen.feed(session.output[consumed:])
                consumed = len(session.output)
                if marked is not None and ("♦" in title) != marked:
                    session.fail(f"unexpected bookmark slot at address {address!r}")
                return row

            session.send(F5 + b".140001000\r", "Select the mapped PE entry")
            # The title had this address before Goto too. Only Goto puts the
            # entry in the middle, with the end of the headers above it.
            session.wait_until(lambda lines, _: ".400001EA:" in lines[1], "Goto did not place the PE entry")
            entry = expect("00000001`40001000")
            session.send(follow, "Follow the visible branch label")
            expect("00000001`40001006")
            session.send(back, "Return to the mapped branch and its first visible row")
            if expect("00000001`40001000") != entry:
                session.fail("branch return did not restore the mapped Decode viewport")
            session.send(b"+", "Save Decode slot one")

            session.send(F5 + b".140001006\r", "Go to the mapped destination")
            expect("00000001`40001006")
            session.send(F6, "Find the first reference to the mapped destination")
            if expect("00000001`40001000", marked=True) != entry:
                session.fail("the first reference did not use the same Code context as Goto")
            session.send(b"\x1b[17;5~", "Find the second reference", expect_output=b"jmp")
            recent = expect("00000001`40001040", marked=True)
            if ".400001FA: 0000" not in recent:
                session.fail("the second reference split the preceding mapped header rows")
            if ".40001040:" not in screen.lines()[12]:
                session.fail("the second reference was not placed on the middle Code row")
            session.send(BACKSPACE, "Start cycling at the latest reference", require_output=False)
            if expect("00000001`40001040") != recent:
                session.fail("starting the reference cycle changed its viewport")
            session.send(BACKSPACE, "Cycle to the first mapped reference")
            if expect("00000001`40001000") != entry:
                session.fail("cycling references did not restore the earlier viewport")

            session.send(F4 + F2 + F5 + b"206\r", "Use the mapped destination as a Hex reference target")
            before_reference = expect("00000001`40001006")
            if ".40000140:" not in before_reference:
                session.fail("Hex Goto did not put the reference target on the expected page")
            session.send(F6, "Find a Code reference from the Hex destination", expect_output=b"jmp")
            expect("00000001`40001000")
            session.send(F4 + F2, "Return to Hex with the Code reference selected", expect_output=b"DatRef")
            if ".40000140:" not in expect("00000001`40001000"):
                session.fail("returning from the Code reference lost the first Hex row")

            session.send(F4 + F1, "Visit Text immediately after the centered Hex reference", expect_output=b"LnFeed")
            session.send(b"\r", "Cycle back to the same Hex reference")
            session.wait_until(lambda lines, _: "DatRef" in lines[-1], "Hex bar did not return after Text")
            if ".40000140:" not in expect("00000001`40001000"):
                session.fail("an immediate Text visit moved the centered Hex reference")

            for action, description, address, top in (
                (b"\x1b[17;5~", "Next reference", "40001040", "40000180"),
                (F4 + F1, "Immediate Text visit", "40001000", "40000140"),
                (F5 + b".140001000\r", "Explicit Goto to the same byte", "40001000", "400001E0"),
                (DOWN + UP, "Move away and back", "40001000", "400001E0"),
                (F4 + ESC, "Cancel the mode chooser", "40001000", "400001E0"),
            ):
                session.send(F4 + F3 + F5 + b".140001006\r", "Select the reference target in Code")
                expect("00000001`40001006")
                session.send(F6, "Find a reference from Code", expect_output=b"jmp")
                expect("00000001`40001000")
                session.send(action, description)
                session.send(F4 + F2, "Inspect the resulting Hex viewport", expect_output=b"DatRef")
                if f".{top}:" not in expect(f"00000001`{address}"):
                    session.fail(f"incorrect first Hex row after {description}")

            for starting_mode in (F3, F2):
                session.send(F4 + starting_mode + F5 + b".1400010A0\r" + F6,
                             "Find the reference beyond the long padding run", expect_output=b"jmp")
                if ".40001146:" not in expect("00000001`400011E0"):
                    session.fail("reference context changed the grouping of preceding padding")
                if ".400011E0:" not in screen.lines()[12]:
                    session.fail("the late reference was not placed on the middle Code row")
                session.send(F4 + F2, "Return to Hex after the late reference", expect_output=b"DatRef")
                if ".40001120:" not in expect("00000001`400011E0"):
                    session.fail("returning from the late reference lost the first Hex row")

            session.send(F5 + b"220\r", "Move to physical offset 220h in Hex")
            expect("00000001`40001020", marked=False)
            session.send(b"+", "Save a different position in Hex slot one")
            hex_bookmark = expect("00000001`40001020", marked=True)
            session.send(F7 + b"D1E2F3C4\r", "Search for the generated byte pattern", expect_output=b"DatRef")
            hit = expect("00000001`40001088")
            session.send(BACKSPACE, "Return to the last Search hit", require_output=False)
            if expect("00000001`40001088") != hit:
                session.fail("Search history did not restore the same first Hex row")
            session.send(F5 + b"210\r", "Move before the last hit without replacing the search")
            session.send(SHIFT_F7, "Repeat from the last hit instead of the current cursor", expect_output=b"DatRef")
            expect("00000001`400010A8")
            session.send(b"\x1b1", "Select Hex slot one")
            if expect("00000001`40001020", marked=True) != hex_bookmark:
                session.fail("the Hex bookmark did not restore its first visible row")
            session.send(F4 + F3 + b"\x1b1", "Select the independent Decode slot one")
            expect("00000001`40001000", marked=True)

            session.open_file(b"\x1b[24;5~", "Open the next argument", "other.exe")
            session.send(F4 + F2 + F5 + b"210\r", "Select a known Hex address in the second document")
            session.send(SHIFT_F7, "Shift+F7 opens an empty Search instead of the previous file's query", expect_output=b"Text:")
            session.send(ESC, "Close Search without a query")
            session.send(b"\x1b1", "Attempt to use the previous file's bookmark", require_output=False)
            expect("00000001`40001010", marked=False)
            session.open_file(b"\t", "Restore the first file through History", "nav.exe")
            expect("00000001`40001000", marked=True)
            session.send(F4 + F2 + SHIFT_F7, "Resume the original visit's byte search", expect_output=b"DatRef")
            expect("00000001`400010C8", marked=True)
            session.send(b"\x1b1", "Recall the first visit's Hex bookmark")
            if expect("00000001`40001020", marked=True) != hex_bookmark:
                session.fail("Tab did not retain the original bookmark viewport")
            session.send(F10, "Exit after the mixed navigation replay", expect_exit=True)
            session.finish()
            session.expect_file(source, mtime_ns=first_mtime)
            if second.read_bytes() != source or second.stat().st_mtime_ns != second_mtime:
                session.fail("mixed navigation modified the second document")
            if ini.read_bytes() != config:
                session.fail("mixed navigation modified the JumpTable configuration")


def edit_save(binary: Path, directory: Path, *, record: bool) -> list[list]:
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "edit/save and paste rejection", record=record) as session:
        session.expect_current_frame(b"FRO", "fresh document did not show FRO")
        session.send(F4, "F4: choose view without switching immediately")
        if b"\x1b[6n" in session.output:
            session.fail("full-screen startup queried the terminal cursor position")
        session.send(UP, "select Text in the mode menu")
        session.send(b"\r", "Enter: confirm Text view")
        session.send(b"\r", "Enter: return to Hex")
        session.send(b"\r", "Enter: switch to Code")
        session.send(b"\r", "Enter: switch to Text")
        session.send(b"\r", "Enter: return to Hex")
        session.send(F5, "F5: goto dialog")
        session.send(b"10\r", "goto hexadecimal offset 10")
        session.send(F3, "F3: begin hex editing")
        session.expect_current_frame(b"FWO EDITMODE", "first edit did not show FWO and the edit state")
        session.send(b"7F", "overwrite one byte with 7F")
        session.send(b"AA", "overwrite a second byte for Backspace restoration")
        session.send(BACKSPACE, "Backspace: restore the previous original byte")
        session.send(RIGHT * 2, "move to a third byte")
        session.send(b"BB", "overwrite a third byte for F3 restoration")
        session.send(LEFT * 2, "return to that third byte")
        session.send(F3, "F3: restore the original current byte")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(PASTE, "reject bracketed paste containing save and Escape keys")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(F9, "F9: save the one-byte transaction", commit_path=path, expect_output=b"Quit")
        session.expect_current_frame(b"FUO", "verified save did not show FUO")
        expected = bytearray(FIXTURE_BYTES)
        expected[0x10] = 0x7F
        session.expect_file(bytes(expected))

        session.send(CTRL_G, "Ctrl+G: goto dialog fallback")
        session.send(b"32t\r", "goto decimal offset 32")
        session.send(CTRL_E, "Ctrl+E: begin edit fallback")
        session.expect_current_frame(b"FUO EDITMODE", "a second edit lost the updated access token")
        session.send(b"\t", "Tab: ASCII entry")
        session.send(b"Z", "overwrite one ASCII byte with Z")
        session.expect_file(bytes(expected))
        # The replacement can be visible on disk while the save still owns Escape.
        session.send(CTRL_S, "Ctrl+S: save fallback", commit_path=path, expect_output=b"Quit")
        expected[32] = ord("Z")
        session.expect_file(bytes(expected))
        session.send(ESC, "Escape: exit from view and restore opening mtime", expect_exit=True)
        session.finish()
        session.expect_file(bytes(expected), mtime_ns=mtime_ns)
        events = sanitized_events(session.events, str(path.parent.resolve()))

    with PtySession(binary, path, "reopen saved document") as reopened:
        reopened.expect_current_frame(b"FRO", "reopening a saved file did not reset the access token")
        reopened.send(ESC, "Exit the reopened document", expect_exit=True)
        reopened.finish()
        reopened.expect_file(bytes(expected), mtime_ns=mtime_ns)
    return events


def quit_with_saved_timestamp(binary: Path, directory: Path) -> None:
    path, original_mtime = fixture(directory)
    expected = b"Z" + FIXTURE_BYTES[1:]
    with PtySession(binary, path, "F10 keeps the modification time of a saved edit") as session:
        session.send(F3 + b"5A", "Change the first byte in Hex edit")
        session.send(F9, "Save from Hex edit", commit_path=path)
        session.expect_file(expected)
        saved_mtime = path.stat().st_mtime_ns
        if saved_mtime == original_mtime:
            session.fail("F9 did not advance the modification time")
        session.send(F10, "F10: exit from view and keep the saved mtime", expect_exit=True)
        session.finish()
        session.expect_file(expected, mtime_ns=saved_mtime)


def configured_mtime_on_close(binary: Path, directory: Path) -> None:
    directory.mkdir()
    for enabled in (True, False):
        choice = "On" if enabled else "Off"
        path, original_mtime = fixture(directory / choice)
        config = path.parent / "timestamp.ini"
        config_data = f"[HiewIni 5.03]\nRestoreMtime = {choice}\n"
        config.write_text(config_data, encoding="ascii")
        expected = b"Z" + FIXTURE_BYTES[1:]
        with PtySession(
            binary, path, f"Escape with RestoreMtime {choice}",
            editor_options=("--mode", "hex", "--ini", config.name),
        ) as session:
            session.send(F3 + b"5A", "Change the first byte in Hex edit")
            session.send(F9, "Save from Hex edit", commit_path=path)
            saved_mtime = path.stat().st_mtime_ns
            if saved_mtime == original_mtime:
                session.fail("F9 did not advance the modification time")
            session.send(ESC, "Exit through view Escape", expect_exit=True)
            session.finish()
            session.expect_file(expected, mtime_ns=original_mtime if enabled else saved_mtime)
            if config.read_text(encoding="ascii") != config_data:
                session.fail("the editor changed the INI file")


def structural_edit(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    path = directory / "structural.bin"
    source = b"ABCDE"
    path.write_bytes(source)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "insert, truncate, delete, and save", record=record) as session:
        def expect_input(data: bytes, label: str, output: bytes) -> None:
            start = len(session.output)
            session.send(data, label)
            session.wait_for_markers(start, (output,), lambda code: f"{label} did not show {code!r}")

        session.send(F4 + F2 + F5 + b"2\r", "Select Hex and go to offset 2")
        session.send(F3, "Enter Hex overwrite mode")
        expect_input(b"\x02", "Ctrl+B selects insert mode", b"INSERT")
        session.send(b"58", "Insert X before C")
        session.expect_file(source, mtime_ns=mtime)
        expect_input(F10, "Open the truncate question", b"Truncate file")
        session.send(F1 + F9 + b"\r", "Check that only Y and N answer the question", require_output=False)
        session.expect_file(source, mtime_ns=mtime)
        session.send(ESC, "Cancel truncation")
        session.send(F10 + b"y", "Confirm truncation at offset 3")
        session.send(b"\x1a\x19", "Undo and redo truncation")
        session.expect_file(source, mtime_ns=mtime)
        session.send(F9, "Save the insertion and truncation", commit_path=path)
        session.expect_file(b"ABX")

        saved_mtime = path.stat().st_mtime_ns
        session.send(F5 + b"0\r*" + RIGHT + b"*", "Mark the first two bytes")
        expect_input(b"\x1b[1;2Q", "Open the marked-block deletion question", b"Delete block")
        session.send(b"y", "Stage deletion of the first two bytes")
        session.expect_file(b"ABX", mtime_ns=saved_mtime)
        session.send(ESC, "Discard the staged deletion")
        session.expect_file(b"ABX", mtime_ns=saved_mtime)

        session.send(F3 + b"\x02\x1b[1;5F21", "Enter insert mode and append ! at EOF")
        session.send(F9, "Save and verify the appended byte", commit_path=path)
        session.expect_file(b"ABX!")
        session.send(ESC, "Exit Hex view", expect_exit=True)
        session.finish()
        return sanitized_events(session.events, str(path.parent.resolve()))


def structural_confirmation_matrix(binary: Path, directory: Path) -> None:
    directory.mkdir()
    original = bytes.fromhex("90 91 92 93 94 95 96 97")
    insert = b"\x1b[1;2R"
    delete = b"\x1b[1;2Q"
    for mode in ("hex", "decode"):
        for width, height in ((80, 25), (100, 30)):
            path = directory / f"{mode}-{width}.bin"
            path.write_bytes(original)
            mtime = path.stat().st_mtime_ns
            options = ("--mode", mode, "--arch", "x86-64", "--raw")
            with PtySession(binary, path, f"structural {mode} at {width}x{height}",
                            editor_options=options, session_seconds=35) as session:
                if (width, height) != (WIDTH, HEIGHT):
                    session.resize(width, height)
                session.send(F5 + b"2\r" + insert, "Open Insert at offset two",
                             expect_output=b"byte(s)")
                session.send(b"2 A5" + ESC, "Discard the count and fill draft")
                session.expect_file(original, mtime_ns=mtime)
                session.send(insert + b"2 A5\r", "Confirm a filled run", expect_output=b"Length")
                session.expect_file(original, mtime_ns=mtime)
                session.send(ESC, "Discard the pending run")
                session.expect_file(original, mtime_ns=mtime)
                session.send(F5 + b"4\r*" + F5 + b"2\r*", "Fix a reversed mark from offsets two through four")
                session.send(delete, "Review the inclusive deletion", expect_output=b"Delete block")
                session.send(b"n", "Decline the deletion")
                session.send(delete, "Check that N retains the same mark", expect_output=b"Delete block")
                session.send(b"Y", "Stage the deletion")
                session.expect_file(original, mtime_ns=mtime)
                session.send(ESC, "Discard the pending deletion")
                session.send(F5 + b"0\r" + F3 + F10, "Review truncate at zero", expect_output=b"Truncate file")
                session.send(ESC, "Keep editing after cancel")
                session.send(b"A5", "Stage a complete first-byte overwrite")
                session.send(RIGHT * 2 + F10, "Review truncate with a pending overwrite", expect_output=b"Truncate file")
                session.send(b"y", "Stage truncate over the pending overwrite")
                session.expect_file(original, mtime_ns=mtime)
                session.send(b"\x1a\x19", "Undo and redo only the truncation")
                session.send(F9, "Save the remaining bytes", commit_path=path)
                session.expect_file(bytes.fromhex("A5 91"))
                if mode == "hex":
                    session.send(F3 + b"\x02\x1b[1;5F" + F10,
                                 "Review truncation at the Hex insertion EOF", expect_output=b"Truncate file")
                    session.send(b"y", "Confirm the no-op truncation at EOF")
                    session.expect_file(bytes.fromhex("A5 91"))
                    session.send(ESC, "Leave the empty edit transaction")
                session.send(F5 + b"0\r" + F3 + b"B6", "Overwrite after saving the shorter file")
                session.expect_file(bytes.fromhex("A5 91"))
                session.send(F9, "Save the subsequent edit", commit_path=path)
                session.expect_file(bytes.fromhex("B6 91"))
                session.send(F10, "Exit the view", expect_exit=True)
                session.finish()

            with PtySession(binary, path, f"read-only structural {mode} at {width}x{height}",
                            editor_options=options, read_only=True) as session:
                if (width, height) != (WIDTH, HEIGHT):
                    session.resize(width, height)
                session.send(F3, "Refuse edit mode for the read-only input", expect_output=b"read-only")
                session.send(F10, "Quit from the read-only view", expect_exit=True)
                session.finish()
                session.expect_file(bytes.fromhex("B6 91"))


def structural_restore(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "source-origin.bin"
    original = b"ABCDE"
    saved = b"ABXCDE"
    path.write_bytes(original)
    original_mtime = path.stat().st_mtime_ns

    with PtySession(binary, path, "restore around an unsaved insertion") as session:
        def pending_insert() -> None:
            session.send(F4 + F2 + F5 + b"2\r", "Select Hex and go to offset 2")
            session.send(F3 + b"\x0258", "Insert X at offset 2")

        pending_insert()
        start = len(session.output)
        session.send(BACKSPACE, "Try restoring the previous inserted byte")
        if b"inserted byte has no saved source value" not in session.output[start:]:
            session.fail("Backspace did not report that the inserted byte has no source")
        session.send(ESC, "Discard the insertion")
        session.expect_file(original, mtime_ns=original_mtime)

        pending_insert()
        start = len(session.output)
        session.send(LEFT + F3, "Try restoring the current inserted byte")
        if b"inserted byte has no saved source value" not in session.output[start:]:
            session.fail("F3 did not report that the inserted byte has no source")
        session.expect_file(original, mtime_ns=original_mtime)
        session.send(F9, "Save the insertion as a new source baseline", commit_path=path)
        session.expect_file(saved)
        session.send(F10, "Quit the saved view", expect_exit=True)
        session.finish()

    with PtySession(binary, path, "restore an inserted byte after reopening") as session:
        saved_mtime = path.stat().st_mtime_ns
        session.send(F4 + F2 + F5 + b"2\r", "Reopen Hex and go to the saved inserted byte")
        session.send(F3 + b"5A" + BACKSPACE, "Overwrite X and restore it with Backspace")
        session.send(b"59" + LEFT * 2 + F3, "Overwrite X again and restore it with F3")
        session.send(F9, "Finish the clean edit")
        session.expect_file(saved, mtime_ns=saved_mtime)
        session.send(F10, "Quit the restored view", expect_exit=True)
        session.finish()


def cancel_staged_save(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "sparse.bin"
    size = (1 << 32) + 33
    with path.open("wb") as fixture:
        fixture.write(b"AB")
        fixture.truncate(size)
    original = path.stat()
    if original.st_blocks * 512 >= size:
        print("SKIP: save cancellation fixture requires a sparse filesystem")
        return

    with PtySession(binary, path, "save one byte in place and keep the file") as session:
        session.send(F4 + F2 + F3 + b"59", "Overwrite the first byte")
        # An in-place write keeps the inode and can be visible before the editor
        # accepts Escape as Quit. Wait for the view bar from F9 itself.
        session.send(F9, "Save in place", expect_output=b"Quit", action_seconds=COMMIT_SECONDS)
        with path.open("rb") as fixture:
            if fixture.read(2) != b"YB":
                session.fail("the overwritten byte did not reach the file")
        session.send(ESC, "Exit after the save", expect_exit=True)
        session.finish()
    current = path.stat()
    if (
        not os.path.samestat(original, current)
        or current.st_size != size
        or current.st_blocks * 512 >= size
        or list(directory.iterdir()) != [path]
    ):
        raise SmokeFailure("the overwrite of one byte replaced or filled the sparse file")
    original = current

    # An insertion moves the rest of the file, so this save writes a complete copy.
    with PtySession(binary, path, "cancel save staging and retain the edit") as session:
        session.send(F4 + F2 + F3 + b"\x02" + b"58", "Insert X with the Ctrl+B mode toggle")
        # Wait for the private stage to contain bytes before sending Escape.
        if os.write(session.master, F9) != len(F9):
            session.fail("incomplete F9 write to the PTY")
        deadline = min(session.deadline, time.monotonic() + ACTION_SECONDS)
        while time.monotonic() < deadline:
            if any(
                (metadata := file_stat(stage)) is not None and metadata.st_size >= 2
                for stage in directory.glob(".hiewbie-save-*")
            ):
                break
            session.read_available(0.025)
        else:
            session.fail("save did not write staging data")
        cancel_started = time.monotonic()
        session.send(ESC, "Cancel an active save", expect_output=b"Save canceled")
        cancel_elapsed = time.monotonic() - cancel_started
        if cancel_elapsed > NATIVE_CANCEL_SECONDS:
            session.fail(f"save cancellation took {cancel_elapsed:.3f}s on the native sparse fixture")
        current = path.stat()
        with path.open("rb") as fixture:
            original_prefix = fixture.read(2)
        if (
            not os.path.samestat(original, current)
            or current.st_mtime_ns != original.st_mtime_ns
            or current.st_size != size
            or original_prefix != b"YB"
            or list(directory.iterdir()) != [path]
        ):
            session.fail("canceled save modified the source or left a temporary file")

        session.send(F10 + b"y", "Shorten the still-open edit to one byte")
        session.send(F9, "Save the retained edit", commit_path=path)
        session.expect_file(b"X")
        session.send(ESC, "Exit after saving", expect_exit=True)
        session.finish()
    print(
        f"PASS: one byte is saved in place beyond 4 GiB; Escape cancels native save staging in "
        f"{cancel_elapsed:.3f}s including PTY settling; a retry retains the edit"
    )


def recover_interrupted_save(binary: Path, directory: Path) -> None:
    directory.mkdir()
    source = directory / "interrupted.bin"
    output = directory / "recovered.bin"
    prefix = b"ABCD"
    tail = b"end"
    gap = 256 * 1024 * 1024
    zeros = bytes(1024 * 1024)

    with source.open("wb") as file:
        file.write(prefix)
        file.seek(gap, os.SEEK_CUR)
        file.write(tail)
    opened = source.stat()
    if opened.st_blocks * 512 >= opened.st_size:
        print("SKIP: interrupted-save fixture requires a sparse filesystem")
        return

    def expected_digest(start: bytes) -> bytes:
        digest = hashlib.sha256(start)
        for _ in range(gap // len(zeros)):
            digest.update(zeros)
        digest.update(tail)
        return digest.digest()

    def file_digest(path: Path) -> bytes:
        digest = hashlib.sha256()
        with path.open("rb") as file:
            while chunk := file.read(len(zeros)):
                digest.update(chunk)
        return digest.digest()

    def recovery_command(*args: str, message: bytes, succeeds: bool = True) -> None:
        result = subprocess.run(
            [str(binary), *args, "--", source.name],
            cwd=directory,
            capture_output=True,
            timeout=SESSION_SECONDS,
        )
        response = result.stdout if succeeds else result.stderr
        if (result.returncode == 0) != succeeds or message not in response:
            raise SmokeFailure(
                f"interrupted-save CLI returned {result.returncode} for {args[0]}: "
                f"{bytes(response[-FAILURE_TAIL_BYTES:])!r}"
            )

    with PtySession(binary, source, "crash an actual F9 save during staging") as session:
        session.send(F4 + F2 + F5 + b"2\r", "Select Hex and go to offset 2")
        session.send(F3 + b"\x02" + b"58", "Insert X with the Ctrl+B mode toggle")
        session.steps.append("Start F9 replacement")
        if os.write(session.master, F9) != len(F9):
            session.fail("incomplete F9 write to the PTY")
        deadline = min(session.deadline, time.monotonic() + ACTION_SECONDS)
        while time.monotonic() < deadline:
            records = tuple(directory.glob(".hiewbie-recovery-*.json"))
            stages = tuple(directory.glob(".hiewbie-save-*"))
            metadata = file_stat(stages[0]) if len(stages) == 1 else None
            if len(records) == 1 and metadata is not None and 0 < metadata.st_size < opened.st_size:
                journal, stage = records[0], stages[0]
                session.crash_editor()
                break
            session.read_available(0.025)
        else:
            session.fail("did not observe a checkpoint alongside a partially written stage")

    current = source.stat()
    if not os.path.samestat(opened, current) or current.st_mtime_ns != opened.st_mtime_ns:
        raise SmokeFailure("the interrupted precommit save changed the named source or its mtime")
    if file_digest(source) != expected_digest(prefix):
        raise SmokeFailure("the interrupted save changed the opening source bytes")

    recovery_command("--recovery", message=b"checkpoint can reconstruct")
    record = journal.read_bytes()
    corrupt = record[:-1] + bytes([record[-1] ^ 1])
    journal.write_bytes(corrupt)
    recovery_command("--recover-copy", output.name, message=b"digest", succeeds=False)
    recovery_command("--clear-recovery", message=b"digest", succeeds=False)
    if output.exists() or not stage.exists() or not journal.exists():
        raise SmokeFailure("corrupt recovery unexpectedly published bytes or removed the stage")
    journal.write_bytes(record)

    with PtySession(binary, source, "startup recognizes the interrupted save") as session:
        # The first quiet startup frame may still be Analyze.
        session.wait_for_screen(
            "An earlier edit was not saved", "restart did not report the earlier edit"
        )
        session.send(F4 + F2, "Select Hex")
        session.send(F3, "Ask before editing the unresolved source")
        session.wait_for_screen("1 byte inserted at 00000002", "the question does not show the edit")
        session.send(F1, "Show the files of the earlier edit")
        session.wait_for_screen(stage.name, "Help does not name the unfinished copy")
        session.send(ESC, "Return to the question")
        session.wait_for_screen("(Y)es, (N)o or (C)ancel ?", "missing question after Help")
        session.send(ESC, "Keep the earlier edit and do not edit")
        session.send(ESC, "Leave the source unchanged", expect_exit=True)
        session.finish()
    if not journal.exists() or not stage.exists():
        raise SmokeFailure("cancel removed the files of the earlier edit")

    recovery_command("--recover-copy", source.name, message=b"separate recovery output", succeeds=False)
    recovery_command("--recover-copy", output.name, message=b"Recovery copy published")
    recovery_command("--recover-copy", output.name, message=b"already exists", succeeds=False)
    expected = expected_digest(b"ABXCD")
    if output.stat().st_size != opened.st_size + 1 or file_digest(output) != expected:
        raise SmokeFailure("recovered bytes differ from the single intended insertion")
    recovery_command("--clear-recovery", message=b"Recovery record cleared")
    if journal.exists() or stage.exists():
        raise SmokeFailure("clearing recovery left the checkpoint or partial stage")

    # The same files can be answered for in the editor.
    for answer in (b"n", b"y"):
        journal.write_bytes(record)
        with PtySession(binary, source, "settle the interrupted save in the editor") as session:
            session.wait_for_screen("An earlier edit was not saved", "missing earlier edit")
            session.send(F4 + F2, "Select Hex")
            session.send(F3, "Ask before editing")
            session.wait_for_screen("1 byte inserted at 00000002", "the question does not show the edit")
            session.send(answer, "Answer the question")
            session.wait_for_screen(
                "41 42 58 43-44" if answer == b"y" else "41 42 43 44-00",
                "the answer opened other bytes",
            )
            if journal.exists():
                session.fail("the settled record is still there")
            session.send(ESC, "Discard the edit")
            session.send(ESC, "Leave the source unchanged", expect_exit=True)
            session.finish()
        if file_digest(source) != expected_digest(prefix):
            raise SmokeFailure("settling the earlier edit changed the source")

    with PtySession(binary, output, "adopt the recovered file as a new source") as session:
        session.send(F4 + F2 + F5 + b"2\r", "Go to the recovered inserted byte")
        session.send(F3 + b"59" + BACKSPACE, "Overwrite X and restore it from the recovered baseline")
        session.send(F9, "Finish the clean edit")
        session.send(F10, "Close the recovered file", expect_exit=True)
        session.finish()
    if file_digest(output) != expected or file_digest(source) != expected_digest(prefix):
        raise SmokeFailure("reopening recovery changed bytes or reapplied the insertion")
    print("PASS: process crash during F9, CLI recovery, corruption refusal, and exact reopen")


def recovery_copy(binary: Path, directory: Path) -> None:
    directory.mkdir()
    source_directory = directory / "source"
    source_directory.mkdir()
    original = source_directory / "data.bin"
    original.write_bytes(b"AB")
    held = directory / "held"
    output = directory / "recovered.bin"

    with PtySession(binary, original, "save a recovery copy after source path conflict") as session:
        session.send(F4 + F2 + F3 + b"58", "Stage a Hex overwrite at the first byte")
        source_directory.rename(held)
        source_directory.mkdir()
        original.write_bytes(b"external")
        session.send(F9, "Refuse the conflicting source replacement", expect_output=b"Save failed")
        session.send(b"\x1bs", "Open Save Copy As", expect_output=b"Save Copy As")
        session.send(ESC, "Cancel the copy prompt")
        if output.exists():
            session.fail("canceling the copy prompt created an output")
        session.send(b"\x1bs", "Reopen Save Copy As", expect_output=b"Save Copy As")
        existing = directory / "existing.bin"
        existing.write_bytes(b"keep")
        session.send(bracketed_paste(os.fsencode(existing)) + b"\r", "Refuse a preexisting copy path", expect_output=b"save refused")
        if existing.read_bytes() != b"keep":
            session.fail("the copy changed the existing output")
        session.send(CTRL_U, "Clear the restored copy draft")
        session.send(bracketed_paste(b"ignored\r" + F9), "Reject pasted save commands")
        session.expect_current_frame(b"Paste contains control characters", "Save Copy As accepted pasted commands")
        session.send(bracketed_paste(os.fsencode(output)[:-1] + b"x"), "Paste the copy path as data")
        session.send(CTRL_G, "Open Save Copy As Help without F1", expect_output=b"[StringEdit]")
        session.send(b"\r", "Close Help without writing the draft")
        if output.exists():
            session.fail("pasting a filename published a copy")
        session.send(
            LEFT + b"n\r",
            "Correct the path at the caret and publish the copy",
            commit_path=output,
            expect_output=b"copy saved",
        )
        session.send(b"\x1bs" + PAGE_DOWN, "View the successful copy in history", expect_output=b"History")
        session.send(ESC, "Cancel history")
        session.send(ESC, "Cancel the new copy prompt")
        if output.read_bytes() != b"XB":
            session.fail("the recovery copy lost pending byte changes")
        session.expect_file(b"external")
        if (held / original.name).read_bytes() != b"AB":
            session.fail("the original source object changed during recovery")
        session.send(ESC, "Discard the still-open edit")
        session.send(ESC, "Exit the original view", expect_exit=True)
        session.finish()

    with PtySession(binary, output, "reopen a published recovery copy") as session:
        session.expect_file(b"XB")
        session.send(ESC, "Exit the recovered view", expect_exit=True)
        session.finish()
    print("PASS: source conflict, Save Copy As, and exact recovery reopen")


def linked_save_copy(binary: Path, directory: Path) -> None:
    directory.mkdir()
    root = directory / "symlink"
    root.mkdir()
    original = root / "original.bin"
    original.write_bytes(b"AB")
    alias = root / "alias.bin"
    alias.symlink_to(original.name)
    notice = b"Symbolic link."
    output = root / "copy.bin"
    with PtySession(binary, alias, "linked file save policy and recovery copy") as session:
        # A slow host can pause inside the first frame, so wait for it.
        session.wait_for_markers(
            0, [notice], lambda _: "the replacement restriction was absent on open"
        )
        session.send(F3 + b"58", "Edit the first byte of the linked file")
        session.send(F9, "Refuse replacement of the linked file", expect_output=notice)
        session.send(b"\x1bs", "Open Save Copy As", expect_output=b"Save Copy As")
        session.send(b"copy.bin\r", "Write the pending bytes to a new path", commit_path=output)
        if output.read_bytes() != b"XB" or original.read_bytes() != b"AB":
            session.fail("copy output is incorrect or the linked original changed")
        if not alias.is_symlink():
            session.fail("the source link was replaced")
        session.send(ESC, "Discard the pending edit")
        session.send(ESC, "Exit the linked file", expect_exit=True)
        session.finish()

    root = directory / "hardlink"
    root.mkdir()
    names = [root / "first.bin", root / "second.bin"]
    names[0].write_bytes(b"AB")
    os.link(*names)
    with PtySession(binary, names[1], "edit a file with two names") as session:
        session.send(F3, "Start an edit")
        session.wait_until(
            lambda rows, _: any("The file has several names." in row for row in rows),
            "the edit did not tell about the other name",
        )
        if b"F9 cannot replace it" in session.output:
            print("SKIP: this file system does not take a write in place")
            session.send(ESC, "Leave the edit")
            session.send(ESC, "Exit", expect_exit=True)
            session.finish()
            return
        press(session, b"58", "Change the first byte", "58 42")
        session.send(F9, "Write into the file")
        session.wait_until(
            lambda _rows, _caret: names[1].read_bytes() == b"XB",
            "the change did not reach the file",
        )
        session.wait_until(
            lambda rows, _: "EDITMODE" not in rows[0], "the edit did not end with the save"
        )
        session.send(F10, "Exit", expect_exit=True)
        session.finish()
        if [name.read_bytes() for name in names] != [b"XB", b"XB"]:
            session.fail("the change is not under both names")
        if not os.path.samefile(*names) or len(list(root.iterdir())) != 2:
            session.fail("the save replaced one of the names")
    print("PASS: a symbolic link keeps its file, and a hard link gets the change")


def integer_cursor_replay(binary: Path, directory: Path) -> None:
    directory.mkdir()
    original = bytes(range(0x40, 0x80))
    for slot, x, size in ((F4, 44, 1), (F5, 35, 2), (F6, 17, 4)):
        path = directory / f"bits-{size}.bin"
        path.write_bytes(original)
        mtime = path.stat().st_mtime_ns
        with PtySession(binary, path, f"Bit cursor and apply for {size} bytes",
                        editor_options=("/Oh=0",)) as session:
            session.send(F3 + slot, "Open on the high bit")
            session.wait_until(lambda _, caret: caret == (12, x), "wrong high bit")
            session.send(F2 + F3 + b"2", "Invert, restore the next bit and ignore a non-bit")
            session.wait_until(
                lambda rows, caret: caret == (12, x + 2) and rows[12][x:x + 8] == f"{original[size - 1] ^ 128:08b}",
                "the selected bit or value was lost",
            )
            session.send(F9, "Accept the field and resume Hex at the following byte")
            session.wait_until(lambda _, caret: caret == (1, 13 + 3 * size), "wrong Hex position")
            session.expect_file(original, mtime_ns=mtime)
            session.send(F9, "Publish the staged field", commit_path=path)
            expected = bytearray(original)
            expected[size - 1] ^= 128
            session.expect_file(bytes(expected))
            session.send(F10, "Exit after the save", expect_exit=True)
            session.finish()

    for slot, x, size in ((b"\x1b[1;3R", 34, 4), (b"\x1b[1;3S", 29, 8)):
        path = directory / f"values-{size}.bin"
        path.write_bytes(original)
        with PtySession(binary, path, f"Integer overwrite for {size} bytes",
                        editor_options=("/Oh=0",)) as session:
            session.send(F3 + slot + b"12" + LEFT + b"3G", "Overwrite a digit and ignore G")
            session.wait_until(
                lambda rows, caret: caret == (12, x + 2) and rows[12][x:x + 3] == "13░",
                "integer overwrite inserted an extra digit",
            )
            session.send(ESC + slot + b"81\r", "Cancel, reopen and stage 81h")
            session.wait_until(lambda _, caret: caret == (1, 13 + 3 * size), "wrong next byte")
            session.expect_file(original)
            session.send(F9, "Save the accepted value", commit_path=path)
            session.expect_file((0x81).to_bytes(size, "little") + original[size:])
            session.send(F10, "Exit after the save", expect_exit=True)
            session.finish()

    path = directory / "pending.bin"
    path.write_bytes(original)
    with PtySession(binary, path, "The bit field sees an incomplete byte",
                    editor_options=("/Oh=0",)) as session:
        session.send(F3 + b"A" + F4 + F2 + F9, "Invert the high bit of the visible A0h")
        session.wait_until(
            lambda rows, caret: caret == (1, 17) and rows[1][13:15] == "20",
            "the bit field lost the pending high digit or low caret",
        )
        session.send(ESC + F10, "Discard the byte and exit", expect_exit=True)
        session.finish()
        session.expect_file(original)


def held_page_key(binary: Path, directory: Path) -> None:
    """Every waiting press moves the cursor, and only some of them get a frame."""
    directory.mkdir()
    path = directory / "held.bin"
    path.write_bytes(bytes((at * 37 >> 5) & 0xFF for at in range(1 << 18)))
    with PtySession(binary, path, "Hold a key", editor_options=("--mode", "hex")) as session:
        def offset(rows: tuple[str, ...]) -> int:
            return int(re.findall(r"\b[0-9A-F]{8}\b", rows[0])[0], 16)

        # The first and the last row are bars.
        page = (HEIGHT - 2) * 16
        start = len(session.output)
        session.send(PAGE_DOWN, "Show the next page")
        session.wait_until(lambda rows, _caret: offset(rows) == page, "Page Down did not move")
        frame = len(session.output) - start
        presses = 100
        start = len(session.output)
        session.send(PAGE_DOWN * presses, "Hold Page Down")
        session.wait_until(
            lambda rows, _caret: offset(rows) == page * (presses + 1),
            "a waiting Page Down was lost",
        )
        written = len(session.output) - start
        if written > frame * presses // 2:
            session.fail(f"{presses} waiting presses wrote {written} bytes, one writes {frame}")
        session.send(F10, "Exit", expect_exit=True)
        session.finish()


def decode_digit_boundaries(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "short.bin"
    original = b"\x93" * 3
    path.write_bytes(original)
    with PtySession(binary, path, "Decode high digit and EOF append",
                    editor_options=("/Oc=1",)) as session:
        session.send(F3 + b"F" + BACKSPACE, "Restore byte zero and keep F3h at byte one")
        session.wait_until(
            lambda rows, caret: "00000000" in rows[0] and caret == (1, 13) and "F3" in rows[2],
            "Decode lost the adjacent digit on Backspace",
        )
        session.send(F9, "Save the retained digit", commit_path=path)
        session.expect_file(b"\x93\xf3\x93")
        session.send(F10, "Finish the first edit", expect_exit=True)
        session.finish()

    with PtySession(binary, path, "Decode reopen and append",
                    editor_options=("/Oc=2",)) as session:
        session.send(F3 + b"F" + F3, "Restore the last byte")
        session.wait_until(
            lambda rows, caret: "00000003" in rows[0] and caret[1] == 13,
            "Decode did not reach the blank low digit at EOF",
        )
        session.send(LEFT + b"57", "Append at the high digit")
        session.expect_file(b"\x93\xf3\x93")
        session.send(F9, "Publish the appended byte", commit_path=path)
        session.expect_file(b"\x93\xf3\x93\x57")
        session.send(F10, "Exit the second visit", expect_exit=True)
        session.finish()


def integer_edit(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    path = directory / "integers.bin"
    source = bytes([0xA5, 2, 3, 4, 5, 6, 7, 8, 9, 0xAC])
    path.write_bytes(source)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "bit and typed integer edits", record=record) as session:
        def expect_input(data: bytes, label: str, output: bytes) -> None:
            start = len(session.output)
            session.send(data, label)
            session.wait_for_markers(start, (output,), lambda code: f"{label} did not show {code!r}")

        session.send(F4 + F2 + F5 + b"1\r" + F3, "Enter Hex edit at unaligned offset 1")
        expect_input(F5, "Open the Word bit editor", "▌ 0302".encode())
        session.send(F2 + LEFT, "Toggle bit 15 and reselect it in the draft")
        expect_input(b"\x1bOP", "Open nested bit-edit Help", b"[BitsEdit]")
        session.send(DOWN * 3 + b" ", "Restore bit 15 through Help", expect_output="▌ 0302".encode())
        session.send(ESC, "Cancel the bit draft")
        session.expect_file(source, mtime_ns=mtime)

        expect_input(F4, "Open the Byte bit editor", "00000010 ▌ 02".encode())
        session.send(F2 + F9, "Toggle bit 7 and stage one byte")
        session.send(b"\x144", "Use Ctrl+T at the byte after the applied field")
        expect_input(b"100000000\r", "Reject a 33-bit value", b"selected")
        session.send(CTRL_U + bracketed_paste(b"0x11223344"), "Paste the Dword draft")
        session.send(bracketed_paste(b"\x1b[20~\r"), "Reject a control sequence in the value",
                     expect_output=b"control")
        # HIEW's value field has no Help or function keys; Enter applies it.
        session.send(F1 + F9, "Leave the unsubmitted value with F1 and F9", require_output=False)
        session.send(b"\r", "Stage the little-endian Dword")
        session.send(b"\x144" + PAGE_DOWN, "Recall a Dword from its own history", expect_output=b"History")
        session.send(b"\r", "Pick the value without applying it")
        session.send(ESC, "Cancel the recalled value")
        session.send(b"\x1a\x19", "Undo and redo the entire Dword")
        session.expect_file(source, mtime_ns=mtime)
        session.send(F9, "Save the pending Byte and Dword edits", commit_path=path)
        expected = bytes([0xA5, 0x82, 0x44, 0x33, 0x22, 0x11, 7, 8, 9, 0xAC])
        session.expect_file(expected)

        session.send(F5 + b"2\r" + F3, "Start a separate edit transaction at offset two")
        expect_input(b"\x1b[1;3S", "Open the Qword value editor with Alt+F4", b"AC09080711223344")
        session.send(b"-1\r", "Stage signed minus one across eight bytes")
        session.expect_file(expected)
        session.send(F9, "Save the Qword", commit_path=path)
        session.expect_file(bytes([0xA5, 0x82]) + bytes([0xFF]) * 8)
        session.send(ESC, "Exit Hex view", expect_exit=True)
        session.finish()
        return sanitized_events(session.events, str(path.parent.resolve()))


def multi_file_search(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    def expect_frame(session: PtySession, marker: str) -> None:
        session.wait_until(
            lambda rows, _: any(marker in row for row in rows),
            f"missing {marker!r} in the rendered search panel",
        )

    first, _ = fixture(directory)
    second = directory / "second.bin"
    second.write_bytes(b"0magic1magic2")
    with PtySession(
        binary, first, "file-set search with a pending edit",
        additional_files=(second.name,), editor_options=("--mode", "hex"),
    ) as session:
        session.send(F7, "Open the ordinary search panel")
        session.send(F10, "Switch to the explicit file-set panel", expect_output=b"Find in files")
        session.send(ESC, "Return from setup without opening any other file")
        session.send(F3 + b"A5", "Stage one byte in the original visit")
        session.send(catalog_command_keys("search.files"), "Open multi-file search from the live edit",
                     expect_output=b"Find in files")
        session.send(b"magc" + LEFT, "Leave the query caret before the last character")
        session.send(F1, "Open setup Help", expect_output=b"File-set search setup")
        session.send(b"\x1b[200~ignored\r\x1b[201~", "Keep terminal paste out of setup Help",
                     require_output=False)
        session.send(DOWN + b" ", "Choose UTF-8 from the F3 Help row")
        expect_frame(session, "Pattern: UTF-8")
        session.send(b"\x1b[2~i\r", "Insert at the restored caret and review")
        expect_frame(session, "2 files to scan")
        expect_frame(session, "magic")
        session.send(F1, "Open review Help", expect_output=b"File-set review")
        session.send(b" ", "Toggle diagnostics with the F8 Help row")
        expect_frame(session, "2 files to scan")
        session.send(F8, "Return to the reviewed file list with physical F8")
        expect_frame(session, "second.bin")
        session.send(b"\r", "Scan both reviewed files", expect_output=b"Complete: 2/2 files")
        session.send(b"\r", "Inspect the first matching offset", expect_output=b"Search result is read-only")
        session.expect_file(FIXTURE_BYTES)
        if second.read_bytes() != b"0magic1magic2":
            session.fail("opening a result changed the matched file")
        session.send(ESC, "Return to the same results", expect_output=b"Find in files")
        second.write_bytes(b"0magic1XXXXX2")
        session.send(DOWN, "Select the other hit from the original scan")
        session.send(b"\r", "Reject the changed target")
        expect_frame(session, "File changed after the file set was reviewed")
        session.send(ESC, "Return to the original pending transaction")
        session.expect_file(FIXTURE_BYTES)
        session.send(F9, "Save the preserved original edit", commit_path=first)
        session.expect_file(bytes([0xA5]) + FIXTURE_BYTES[1:])
        if second.read_bytes() != b"0magic1XXXXX2":
            session.fail("saving the original visit changed the matched file")
        session.send(ESC, "Exit Hex view", expect_exit=True)
        session.finish()

    first.write_bytes(FIXTURE_BYTES)
    sparse = directory / "sparse.bin"
    with sparse.open("wb") as stream:
        stream.truncate(128 * 1024 * 1024)
    with PtySession(
        binary, first, "cancel a running file-set scan",
        additional_files=(sparse.name,), editor_options=("--mode", "hex"),
    ) as session:
        session.send(F7, "Open the ordinary search panel")
        session.send(F10, "Switch to the explicit file-set panel", expect_output=b"Find in files")
        session.send(b"DE AD BE EF\r", "Prepare the sparse search")
        expect_frame(session, "2 files to scan")
        session.send(b"\r", "Start scanning")
        expect_frame(session, "Running:")
        session.send(ESC, "Cancel before the sparse scan finishes")
        expect_frame(session, "Canceled:")
        session.expect_file(FIXTURE_BYTES)
        if sparse.stat().st_size != 128 * 1024 * 1024:
            session.fail("cancellation changed the sparse source length")
        session.send(ESC, "Close the canceled result panel")
        session.send(ESC, "Exit Hex view", expect_exit=True)
        session.finish()


def compare_files(binary: Path, directory: Path) -> None:
    """Walk the differences of two files, pair them behind a gap, and write the report."""
    directory.mkdir(parents=True)
    left = directory / "old.bin"
    right = directory / "new.bin"
    # No block comes twice, so the search for the insertion has one answer.
    before = b"".join(hashlib.sha256(bytes([number])).digest() for number in range(128))
    after = bytearray(before)
    after[0x10] ^= 0xFF
    after[0x200:0x200] = b"\x90" * 0x20
    left.write_bytes(before)
    right.write_bytes(after)
    report = directory / "report.json"

    with PtySession(
        binary, left, "compare two files", editor_options=("--mode=hex",)
    ) as session:
        session.send(b"\x1bd", "Alt+D asks for the other file")
        session.wait_for_screen("Compare with the file", "the file window did not open")
        session.send(str(right).encode() + b"\r", "Open the other file")
        session.wait_for_screen("00000000 of 00001020", "the lower half is missing")
        session.send(F7, "Find the first difference")
        session.wait_for_screen("1 byte differs at equal offsets", "the changed byte was not found")
        session.send(F7, "Find the next difference")
        session.wait_for_screen("00000200 of 00001000", "the gap was not found")
        session.send(F3, "Move only one file")
        session.wait_for_screen("not linked", "the files still move together")
        session.send(b"\t" + F5, "Ask for an offset of the lower file")
        session.wait_for_screen("Offset:", "the offset was not asked for")
        session.send(b"220\r", "Go behind the gap")
        session.wait_for_screen("00000220 of 00001020", "the lower cursor did not move")
        session.send(F4, "Pair the bytes at both cursors")
        session.wait_for_screen("200 belongs to 220", "the anchor is missing")
        session.send(F7, "Look for more differences")
        session.wait_for_screen("No difference behind the cursor", "the rest is not equal")
        session.send(F2, "Ask for the name of the report")
        session.wait_for_screen("New file:", "the name was not asked for")
        session.send(str(report).encode() + b"\r", "Write the report", commit_path=report)
        session.wait_for_screen("The differences are in the file", "the report did not finish")
        # A build replaces the lower file. The anchor and the place stay.
        built = directory / "built.bin"
        built.write_bytes(bytes(after) + b"\x77")
        os.replace(built, right)
        session.send(F9, "Read both files again")
        session.wait_for_screen("Both files were read again", "the new file was not read")
        session.wait_for_screen("00000220 of 00001021  1 anchor", "the place was lost")
        session.send(F7, "Find the new byte")
        session.wait_for_screen("1 byte only below", "the new byte was not found")
        session.send(F8, "Forget the anchor")
        session.wait_for_screen("00001021  by offset", "the anchor is still there")
        session.send(F10, "Find the insertion")
        session.wait_for_screen("1 new anchor: 33 bytes inserted, 0 removed, 1 changed", "the insertion was not found")
        if right.read_bytes() != bytes(after) + b"\x77":
            session.fail("the comparison changed the new file")
        session.send(ESC, "Return to the editor")
        session.send(F10, "Exit", expect_exit=True)
        session.finish()

    right.write_bytes(after)
    found = json.loads(report.read_text())
    shown = [
        (part["kind"], part["left_offset"], part["right_offset"], part["length"])
        for part in found["differences"]
    ]
    if shown != [("changed", 0x10, 0x10, 1), ("right-only", 0x200, 0x200, 0x20)]:
        raise SmokeFailure(f"the report has other differences: {shown}")
    printed = subprocess.run(
        # The editor has the real path of the open file, and a temporary directory can be a link.
        [binary, "--compare", left.resolve(), right, "--anchor", "200:220", "--json"],
        check=True,
        capture_output=True,
        timeout=ACTION_SECONDS,
    )
    if json.loads(printed.stdout) != found:
        raise SmokeFailure("the command and the editor write different reports")
    if left.read_bytes() != before or right.read_bytes() != bytes(after):
        raise SmokeFailure("the comparison changed a file")


def native_replacement(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    first = directory / "first.bin"
    second = directory / "second.bin"
    original = b"ababa-aba"
    first.write_bytes(original)
    second.write_bytes(original)
    ctrl_f3 = b"\x1b[1;5R"

    def expect_frame(session: PtySession, marker: str) -> None:
        screen = TerminalScreen(WIDTH, HEIGHT)
        screen.feed(session.output)
        deadline = min(session.deadline, time.monotonic() + ACTION_SECONDS)
        while not any(marker in line for line in screen.lines()):
            if time.monotonic() >= deadline:
                session.fail(f"missing {marker!r} in the rendered replacement workflow")
            before = len(session.output)
            session.read_available(0.025)
            screen.feed(session.output[before:])

    with PtySession(binary, first, "Ctrl-F3 single-file replacement") as session:
        session.send(ctrl_f3, "Open the Search window with a replacement part")
        expect_frame(session, "─ Replace ─")
        session.send(F2, "Use backward search to find the overlap")
        expect_frame(session, "[Backward")
        session.send(b"61 62 61\r", "Move to the replacement part")
        session.send(b"58" + F9, "F9 Review scans the file and previews one byte for three")
        expect_frame(session, "Review replacements")
        expect_frame(session, "overlaps earlier hit")
        session.send(F9, "Request confirmation")
        session.send(F1, "Explain the confirmation", expect_output=b"Confirm replacement")
        session.send(b"\r", "Dismiss Help without applying the plan")
        expect_frame(session, "Apply the selected ranges")
        session.send(b"\r", "Enter does not confirm", require_output=False)
        session.expect_file(original)
        session.send(ESC, "Cancel before applying")
        session.expect_file(original)
        if (directory / ".first.bin.hiewbie-replace-backup").exists():
            session.fail("a canceled preview wrote a backup")
        session.send(F9 + b"y", "Confirm the same reviewed plan", commit_path=first)
        expect_frame(session, "Selected files finished.")
        session.expect_file(b"Xba-X")
        if (directory / ".first.bin.hiewbie-replace-backup").read_bytes() != original:
            session.fail("the recovery copy did not preserve the original bytes")
        session.send(ESC, "Return to the search results")
        session.send(ESC, "Return to the updated file")
        session.send(ESC, "Exit Hex view", expect_exit=True)
        session.finish()

    with PtySession(binary, second, "Ctrl-F3 read-only preview", read_only=True) as session:
        session.send(ctrl_f3, "Open the same Replace window read-only")
        session.send(b"61 62 61\r", "Move to the replacement part")
        session.send(b"58" + F9, "Run the same search and preview the blocked write")
        expect_frame(session, "editor was opened read-only")
        session.send(F1, "Explain unavailable replacement actions", expect_output=b"Replacement review")
        session.send(DOWN + b" ", "The unavailable Apply row stays in Help")
        expect_frame(session, "No writable matches are included")
        expect_frame(session, "Replacement review")
        session.send(ESC, "Return to the read-only preview")
        session.send(F9, "The read-only preview offers no apply", require_output=False)
        session.expect_file(original)
        session.send(ESC, "Return to the read-only search results")
        session.send(ESC, "Return to the read-only file")
        session.send(ESC, "Exit the read-only editor", expect_exit=True)
        session.finish()

    # FK-52. A run commits at the total. The exit key then determines
    # whether the file keeps that time or gets its opening time back.
    cases = (
        ("all", b"", b"a", b"Xbaba-Xba", 2),
        ("one", b"y", b"n", b"Xbaba-aba", 1),
        ("partial", b"y", b"\r", b"Xbaba-aba", 1),
        ("skip", b"n", b"n", original, 0),
        ("rest", b"n", b"a", b"ababa-Xba", 1),
    )
    for name, first_answer, last_answer, expected, count in cases:
        for exit_name, exit_key in (("Esc", ESC), ("F10", F10)):
            path = directory / f"{name}-{exit_name}.bin"
            path.write_bytes(original)
            os.utime(path, (1_089_368_430, 1_089_368_430))
            opened = path.stat().st_mtime_ns
            with PtySession(binary, path, f"Ctrl-F3 {name} then {exit_name}") as session:
                session.send(ctrl_f3, "Open the Search window for the run")
                session.send(b"61 62 61\r", "Move to the replacement part")
                session.send(b"58\r", "Start the run at the first byte in the view")
                expect_frame(session, "(Y)es, (N)o, (A)ll ?")
                if first_answer:
                    session.send(first_answer, "Answer the first question")
                    expect_frame(session, "(Y)es, (N)o, (A)ll ?")
                session.expect_file(original, mtime_ns=opened)
                session.send(last_answer, "Finish the run", commit_path=path if count else None)
                expect_frame(session, f"Total replaces: {count}" if count else "Target not found")
                session.expect_file(expected, mtime_ns=None if count else opened)
                written = path.stat().st_mtime_ns
                if count and written == opened:
                    session.fail("the total appeared without a new modification time")
                session.send(ESC, "Close the result")
                session.send(exit_key, "Exit Hex view", expect_exit=True)
                session.finish()
                session.expect_file(expected, mtime_ns=opened if exit_key == ESC else written)

    left = directory / "left.bin"
    right = directory / "right.bin"
    left.write_bytes(b"a_a")
    right.write_bytes(b"a")
    with PtySession(
        binary, left, "multi-file replacement exclusions",
        additional_files=(right.name,), editor_options=("--mode", "hex"),
    ) as session:
        session.send(F7 + F10, "Open Find in files")
        session.send(b"61\r", "Review both argument files")
        expect_frame(session, "2 files to scan")
        session.send(b"\r", "Find all matching bytes")
        expect_frame(session, "Complete: 2/2 files")
        session.send(F1, "Open results Help", expect_output=b"File-set results")
        session.send(DOWN + b" ", "Run F9 from results Help")
        expect_frame(session, "Review replacements")
        session.send(b"b", "Enter the start of the replacement draft")
        session.send(F1, "Open replacement input Help", expect_output=b"Replacement input")
        session.send(b"\x1b[200~bad\r\x1b[201~", "Ignore paste while replacement Help owns input",
                     require_output=False)
        session.send(b" ", "Choose UTF-8 from the F3 Help row")
        expect_frame(session, "Encoding: UTF-8")
        session.send(b"b\r", "Preview the preserved draft and second byte")
        expect_frame(session, "Not started")
        session.send(b" ", "Exclude the first hit in the left file")
        session.send(PAGE_DOWN, "Move to the right file")
        session.send(F1, "Open replacement review Help", expect_output=b"Replacement review")
        session.send(b" ", "Exclude the entire right file through the F4 Help row")
        expect_frame(session, "Excluded")
        session.send(F1, "Open the replacement actions again", expect_output=b"Replacement review")
        session.send(DOWN + b" ", "Run F9 from Help to open final confirmation")
        expect_frame(session, "Apply the selected ranges")
        session.expect_file(b"a_a")
        session.send(b"y", "Apply the remaining selected hit", commit_path=left)
        expect_frame(session, "Selected files finished.")
        session.expect_file(b"a_bb")
        if right.read_bytes() != b"a" or (directory / ".right.bin.hiewbie-replace-backup").exists():
            session.fail("the excluded file or its recovery path changed")
        if (directory / ".left.bin.hiewbie-replace-backup").read_bytes() != b"a_a":
            session.fail("the recovery copy did not preserve the source bytes")
        session.send(ESC, "Return to the file-set results")
        session.send(ESC, "Return to the updated file")
        session.send(ESC, "Exit Hex view", expect_exit=True)
        session.finish()


def names_transfer(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    reference = Path(__file__).resolve().parents[1] / "tests/fixtures/hiew_names"
    directory.mkdir()
    source = directory / "fixture.exe"
    initial = pe_fixture_bytes()
    if initial != (reference / "reverse-pe.bin").read_bytes():
        raise AssertionError("the generated PE differs from the Windows HIEW reference input")
    source.write_bytes(initial)
    namet = (
        b" 00000204  raw_point\r\n 00000204 *Caf\x82 and Greek \xE9\r\n"
        b".00000001`40001000  virtual_point\r\n.00000001`40001000 *virtual_note\r\n"
    )
    (directory / "source.namet").write_bytes(namet)
    (directory / "public.namet").write_bytes(
        b" 00000204  raw_point\r\n.00000001`40001000  virtual_point\r\n"
    )
    (directory / "broken.namet").write_bytes(b"0204 first\n0204 ambiguous\n")
    (directory / "utf8.namet").write_bytes(b"\xEF\xBB\xBF 00000204  Caf\xC3\xA9\r\n")
    target = directory / "export.namet"
    binary_names = directory / "export.names"
    malformed_binary = directory / "malformed.names"
    map_path = directory / "public.map"
    sidecar = directory / "fixture.exe.hiewbie-meta.json"
    f12 = b"\x1b[24~"
    shift_f12 = b"\x1b[24;2~"

    def expect_frame(session: PtySession, marker: str) -> None:
        deadline = min(session.deadline, time.monotonic() + ACTION_SECONDS)
        while True:
            screen = TerminalScreen(WIDTH, HEIGHT)
            screen.feed(session.output)
            if any(marker in line for line in screen.lines()):
                return
            if time.monotonic() >= deadline:
                session.fail(f"missing {marker!r} in the rendered names workflow")
            session.read_available(0.025)

    def import_text(session: PtySession, path: bytes, label: str) -> None:
        session.send(f12 + path + b"\r", label)
        expect_frame(session, " Shift offsets ")
        session.send(b"\r", "Import at distance +0")

    with PtySession(binary, source, "HIEW Names transfer", read_only=True) as session:
        session.send(f12, "Open Names")
        session.send(F10, "Open the Load prompt")
        expect_frame(session, "fixture.names░")
        # The folder list starts on the document, as in HIEW 8.63.
        session.send(F9, "List the folder of the offered path", expect_output=b"UP---DIR")
        session.send(b"\r", "Put the selected file into the field")
        expect_frame(session, "fixture.exe░")
        session.send(ESC, "Close the Load prompt")
        session.send(F1, "Open contextual Names Help", expect_output=b"[Names]")
        # Help lists F12 Import after F2 to F11.
        session.send(DOWN * 9 + b" ", "Open the NAMET path prompt through Help")
        expect_frame(session, "fixture.namet")
        expect_frame(session, "9Files")
        session.send(bracketed_paste(b"source.namet"), "Paste the input path over the offered one")
        session.send(bracketed_paste(b" \r" + F9), "Pasted keys cannot submit the path",
                     require_output=False)
        expect_frame(session, "source.namet░")
        session.send(b"\r", "Read the NAMET input")
        expect_frame(session, " Shift offsets ")
        session.send(ESC, "Cancel at the distance without importing")
        expect_frame(session, "╔═+;══════")
        if sidecar.exists():
            session.fail("canceling an import wrote a sidecar")
        # HIEW 8.63 reports the lines it skips and imports the others.
        import_text(session, b"utf8.namet", "Read a NAMET file with a byte order mark")
        expect_frame(session, "Syntax on line 1:")
        session.send(b" ", "Close the report")
        import_text(session, b"source.namet", "Import names and comments at both addresses")
        expect_frame(session, "4 names are imported")
        session.send(b" ", "Close the count")
        expect_frame(session, "Café and Greek Θ")
        expect_frame(session, "virtual_point")
        import_text(session, b"broken.namet", "Skip records at the addresses of existing names")
        expect_frame(session, "Collision on line 2: 0204 ambiguous")
        session.send(b" ", "Close the report")
        session.send(shift_f12 + b"export.namet\r", "Write a new NAMET file", commit_path=target)
        if not target.is_file() or target.read_bytes() != namet:
            session.fail("the exported text did not match the independent NAMET fixture")
        session.send(shift_f12 + b"export.namet\r", "Ask before replacing the NAMET file")
        expect_frame(session, " File already exists... ")
        session.send(ESC, "Keep the existing NAMET file")
        session.send(F11 + b"export.names\r", "Store binary Names", commit_path=binary_names)
        binary_bytes = binary_names.read_bytes()
        if binary_bytes != (reference / "reverse-pe.names").read_bytes():
            session.fail("the binary output differs from the file verified in Windows HIEW 8.63")
        damaged = bytearray(binary_bytes)
        damaged[28] ^= 1
        malformed_binary.write_bytes(damaged)
        session.send(F10 + b"malformed.names\r", "Reject a changed binary Names checksum")
        expect_frame(session, "Invalid data")
        session.send(ESC, "Return to the existing annotations")
        # Stored names clear without a question.
        session.send(F8, "Clear the stored names")
        expect_frame(session, "╔═+;══════")
        session.send(F10 + b"export.names\r", "Load the stored names and comments")
        expect_frame(session, "Café and Greek Θ")
        expect_frame(session, "virtual_point")
        if sidecar.exists():
            session.fail("a Names file key wrote a sidecar")
        session.send(ESC, "Close Names")
        save_state(session, "Save the normal revision-bound sidecar", commit_path=sidecar,
                   expect_output=b"Annotation sidecar saved")
        session.expect_file(initial)
        session.send(ESC, "Exit the read-only editor", expect_exit=True)
        session.finish()

    saved_names = sidecar.read_bytes()
    with PtySession(binary, source, "reopen transferred names", read_only=True) as session:
        session.send(f12, "Open the restored sidecar")
        expect_frame(session, "Café and Greek Θ")
        expect_frame(session, "virtual_point")
        session.send(shift_f12 + b"public.map\r", "Reject MAP export when comments would be lost")
        expect_frame(session, "Use NAMET for comments")
        if map_path.exists():
            session.fail("a rejected MAP export created a file")
        session.send(ESC, "Return to Names")
        session.send(F8, "Clear the names restored from the sidecar")
        import_text(session, b"public.namet", "Import the public names fixture")
        expect_frame(session, "2 names are imported")
        session.send(b" ", "Close the count")
        session.send(shift_f12 + b"public.map\r", "Write a new public-symbol MAP", commit_path=map_path)
        expected_map = (
            b" hiewbie annotations\r\n\r\n Preferred load address is 0000000140000000\r\n\r\n"
            b" Address Publics by Value Rva+Base Lib:Object\r\n\r\n"
            b" 0001:00000000 virtual_point 0000000140001000 hiewbie:annotations\r\n"
            b" 0001:00000004 raw_point 0000000140001004 hiewbie:annotations\r\n"
        )
        if map_path.read_bytes() != expected_map:
            session.fail("the MAP export did not use the fixture's section and flat addresses")
        session.send(f12 + b"public.map\r", "Review the exported MAP at the same backing bytes")
        expect_frame(session, "file 200 ")
        expect_frame(session, "file 204 ")
        session.send(F1, "Open Help over the map review", expect_output=b"[Names review]")
        session.send(bracketed_paste(b" \r" + F9), "Pasted keys cannot apply the review",
                     require_output=False)
        expect_frame(session, "[Names review]")
        session.send(b" ", "Merge through the review Help")
        expect_frame(session, "raw_point")
        session.send(f12 + b"public.map\r", "Review the MAP again")
        expect_frame(session, "file 204 ")
        session.send(F3, "Replace the names and comments with the MAP")
        expect_frame(session, "raw_point")
        session.send(ESC, "Close Names")
        session.send(ESC, "Review the unsaved annotations before exit")
        expect_frame(session, "Unsaved annotations")
        session.send(b"d", "Discard the visit's changes and exit", expect_exit=True)
        session.finish()
        session.expect_file(initial)
        if sidecar.read_bytes() != saved_names:
            session.fail("exporting a MAP changed the saved annotation sidecar")

    # H22-17: without a sidecar, hiewbie offers HIEW's <file>.names.
    sibling = directory / "fixture.names"
    sibling.write_bytes(binary_bytes)
    sidecar.unlink()
    with PtySession(binary, source, "skip the Names file beside the document",
                    read_only=True) as session:
        expect_frame(session, "Import names from fixture.names")
        expect_frame(session, "(Y)es or (N)o ?")
        session.send(b"n", "Skip the Names file this time")
        session.send(f12, "Open Names without the skipped names")
        expect_frame(session, "╔═+;══════")
        session.send(ESC, "Close the empty Names list")
        session.send(ESC, "Exit without an annotation question", expect_exit=True)
        session.finish()
    if sidecar.exists():
        raise AssertionError("skipping the Names file wrote a sidecar")
    with PtySession(binary, source, "import the Names file beside the document",
                    read_only=True) as session:
        expect_frame(session, "Import names from fixture.names")
        session.send(b"y", "Import the Names file", commit_path=sidecar)
        expect_frame(session, "4 names are imported from fixture.names")
        session.send(f12, "List the imported names")
        expect_frame(session, "Café and Greek Θ")
        expect_frame(session, "virtual_point")
        session.send(ESC, "Close Names")
        session.send(ESC, "Exit without an annotation question", expect_exit=True)
        session.finish()
        session.expect_file(initial)
    if sibling.read_bytes() != binary_bytes:
        raise AssertionError("importing the Names file changed it")


def names_association(binary: Path, directory: Path) -> None:
    """#193: the sidecar keeps the external Names file of F10 and F11, and a
    profile can import the linker map beside a PE file."""
    from terminal_screen import TerminalScreen

    reference = Path(__file__).resolve().parents[1] / "tests/fixtures/hiew_names"
    folder = directory / "names"
    folder.mkdir(parents=True)
    source = directory / "app.exe"
    initial = pe_fixture_bytes()
    source.write_bytes(initial)
    shared = folder / "имена.names"
    shared.write_bytes((reference / "reverse-pe.names").read_bytes())
    sidecar = directory / "app.exe.hiewbie-meta.json"
    f12 = b"\x1b[24~"

    def expect_frame(session: PtySession, marker: str) -> None:
        deadline = min(session.deadline, time.monotonic() + ACTION_SECONDS)
        while True:
            screen = TerminalScreen(WIDTH, HEIGHT)
            screen.feed(session.output)
            if any(marker in line for line in screen.lines()):
                return
            if time.monotonic() >= deadline:
                session.fail(f"missing {marker!r} in the rendered names workflow")
            session.read_available(0.025)

    with PtySession(binary, source, "load an external Names file", read_only=True) as session:
        session.send(f12, "Open Names")
        session.send(F10, "Open the Load prompt")
        expect_frame(session, "app.names░")
        session.send(bracketed_paste("names/имена.names".encode()), "Paste the external path")
        session.send(b"\r", "Load the external Names file")
        expect_frame(session, "virtual_point")
        session.send(ESC, "Close Names")
        save_state(session, "Save the sidecar with the path", commit_path=sidecar,
                   expect_output=b"Annotation sidecar saved")
        session.send(ESC, "Exit without an annotation question", expect_exit=True)
        session.finish()
        session.expect_file(initial)
    saved = json.loads(sidecar.read_bytes())
    if saved["version"] != 7 or saved["metadata"]["names_file"] != {"relative": "names/имена.names"}:
        raise AssertionError(f"the sidecar holds another Names file path: {saved}")

    # The folder moves with its files, and the Names file is gone.
    moved = directory / "moved"
    moved.mkdir()
    for path in (source, sidecar):
        path.rename(moved / path.name)
    source, sidecar = moved / source.name, moved / sidecar.name
    with PtySession(binary, source, "propose the external Names file", read_only=True) as session:
        session.send(f12, "Open the names of the sidecar")
        expect_frame(session, "virtual_point")
        session.send(F10, "Open the Load prompt with the stored path")
        expect_frame(session, "имена.names░")
        session.send(b"\r", "Report the missing file")
        expect_frame(session, "Couldn't open file")
        session.send(ESC, "Close the message")
        expect_frame(session, "virtual_point")
        session.send(ESC, "Close Names")
        session.send(ESC, "Exit without an annotation question", expect_exit=True)
        session.finish()

    # The path belongs to the revision: a replaced file does not get it.
    before = sidecar.read_bytes()
    replaced = bytearray(initial)
    replaced[0x3F0] ^= 0xFF
    source.unlink()
    source.write_bytes(replaced)
    with PtySession(binary, source, "withhold the path for a replaced file", read_only=True) as session:
        session.send(f12, "Open the stale names")
        session.send(b"\x1b[1;5S", "Reconcile the names with the replaced file")
        session.send(b"y", "Keep the reviewed names")
        session.send(ESC, "Close the message")
        session.send(F10, "Open the Load prompt without the stored path")
        expect_frame(session, "app.names░")
        session.send(ESC, "Close the Load prompt")
        session.send(ESC, "Close Names")
        session.send(ESC, "Review the unsaved annotations before exit")
        expect_frame(session, "Unsaved annotations")
        session.send(b"d", "Discard the reconciled names", expect_exit=True)
        session.finish()
        session.expect_file(bytes(replaced))
    if sidecar.read_bytes() != before:
        raise AssertionError("opening a replaced file changed its sidecar")

    mapped = directory / "linked.exe"
    mapped.write_bytes(initial)
    linker_map = directory / "linked.map"
    map_text = (
        b" linked\r\n\r\n Timestamp is 00000000 (Thu Jan  1 00:00:00 1970)\r\n\r\n"
        b" Preferred load address is 0000000140000000\r\n\r\n"
        b" Address Publics by Value Rva+Base Lib:Object\r\n\r\n"
        b" 0001:00000000 map_entry 0000000140001000 f a.obj\r\n"
        b" 0001:00000004 folded_a 0000000140001004 f a.obj\r\n"
        b" 0001:00000004 folded_b 0000000140001004 f a.obj\r\n"
    )
    linker_map.write_bytes(map_text)
    mapped_sidecar = directory / "linked.exe.hiewbie-meta.json"
    with PtySession(binary, mapped, "leave the linker map as HIEW 8.63 does", read_only=True,
                    editor_options=("--profile=hiew-8.63", "--mode=hex")) as session:
        session.send(f12, "Open Names")
        expect_frame(session, "╔═+;══════")
        session.send(ESC, "Close the empty Names list")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
    if mapped_sidecar.exists():
        raise AssertionError("the hiew-8.63 profile imported a linker map")
    with PtySession(binary, mapped, "refuse the linker map at the question",
                    read_only=True) as session:
        expect_frame(session, "Import names from linked.map")
        expect_frame(session, "(Y)es or (N)o ?")
        session.send(b"n", "Skip the linker map this time")
        session.send(f12, "Open Names")
        expect_frame(session, "╔═+;══════")
        session.send(ESC, "Close the empty Names list")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
    if mapped_sidecar.exists():
        raise AssertionError("a refused linker map wrote a sidecar")
    with PtySession(binary, mapped, "accept the linker map at the question",
                    read_only=True) as session:
        expect_frame(session, "Import names from linked.map")
        session.send(b"y", "Import the linker map", commit_path=mapped_sidecar)
        expect_frame(session, "2 names are imported from linked.map, 1 left out")
        session.send(ESC, "Exit without an annotation question", expect_exit=True)
        session.finish()
        session.expect_file(initial)
    mapped_sidecar.unlink()
    profile = directory / "map.json"
    profile.write_text(json.dumps({
        "version": 1, "active": "map", "profiles": {"map": {"autoload_map": "always"}},
    }))
    options = (f"--config={profile}", "--mode=hex")
    with PtySession(binary, mapped, "import the linker map without a question", read_only=True,
                    editor_options=options) as session:
        expect_frame(session, "2 names are imported from linked.map, 1 left out")
        session.send(f12, "List the names of the map")
        expect_frame(session, "map_entry")
        expect_frame(session, "folded_a")
        session.send(ESC, "Close Names")
        session.send(ESC, "Exit without an annotation question", expect_exit=True)
        session.finish()
        session.expect_file(initial)
    if not mapped_sidecar.is_file() or linker_map.read_bytes() != map_text:
        raise AssertionError("the linker map was changed or its names were not saved")
    mapped_sidecar.unlink()
    linker_map.write_bytes(map_text.replace(b"is 00000000", b"is 5f000000"))
    with PtySession(binary, mapped, "refuse the map of another build", read_only=True,
                    editor_options=options) as session:
        expect_frame(session, "linked.map: The map is from another build of this file")
        session.send(ESC, "Exit without an annotation question", expect_exit=True)
        session.finish()
        session.expect_file(initial)
    if mapped_sidecar.exists():
        raise AssertionError("a refused linker map wrote a sidecar")


def search_repeat(binary: Path, directory: Path, *, record: bool) -> list[list]:
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "Shift+F7 repeat after a canceled direction", record=record) as session:
        session.send(F5 + b"2FF\r", "Goto hexadecimal offset 2FF")
        session.send(F7, "F7: open the two-field search dialog")
        session.send(F2, "F2: change search direction to backward")
        session.send(b"00\r", "Find a zero byte backward at offset 200")
        session.send(F7, "Reopen Search with the accepted query", expect_output=b"00 ")
        session.send(bracketed_paste(b"FF"), "Replace the prefilled search bytes", expect_output=b"FF")
        session.send(F2, "Change the draft to forward", expect_output=b"Forward")
        # HIEW 8.63 keeps the canceled direction for the repeat (FK-42).
        session.send(ESC, "Cancel the new query and keep its direction")
        session.send(PAGE_UP, "Move the cursor away from the last hit")
        session.send(F5 + b"100\r", "Goto 100 without resetting the search continuation")
        session.send(SHIFT_F7, "Shift+F7: repeat the zero query forward from the last hit")
        session.send(F3, "F3: edit the repeated search result")
        session.send(b"9D", "Replace only the match at offset 300")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(F9, "F9: save the repeated-search edit", commit_path=path)
        expected = bytearray(FIXTURE_BYTES)
        expected[0x300] = 0x9D
        session.expect_file(bytes(expected))
        session.send(ESC, "Escape: exit from view", expect_exit=True)
        session.finish()
        session.expect_file(bytes(expected))
        return sanitized_events(session.events, str(path.parent.resolve()))

def search_masks(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    directory.mkdir()
    path = directory / "masks.bin"
    original = bytes([0, 0xA1, 0x20, 0x3F, 0xA0, 0xB0, 0x2F])
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "Hex masks and repeat search") as session:
        session.send(F4 + F2, "Select Hex")
        session.send(F7, "Open the Hex search field")
        session.send(b"A? \x1b? ?F", "Enter nibble masks and an Alt+? byte wildcard")
        session.send(b"\r", "Find the first matching range")
        session.send(SHIFT_F7, "Repeat the same masked query")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(F3 + b"77", "Replace the byte at the repeated hit")
        session.send(F9, "Explicitly save the one-byte edit", commit_path=path)
        session.send(F10, "Exit after saving", expect_exit=True)
        session.finish()
        session.expect_file(original[:4] + b"\x77" + original[5:])

    path = directory / "whole-byte.bin"
    original = b"!aQa--A?A--AZA"
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "whole-byte masks in both search fields", record=record) as session:
        session.send(F4 + F2, "Select Hex")
        session.send(F7, "Open the Hex field")
        before = len(session.output)
        preview = b"\x1b[38;5;0;48;5;7m"
        session.send(b"41 \x1b? 41", "Show the wildcard in the character preview",
                     expect_output=b"\x1b[12;16H" + preview + b"A")
        updates = session.output[before:]
        if any(f"\x1b[12;{column}H".encode() + preview + glyph not in updates
               for column, glyph in ((14, b"A"), (15, b"?"))):
            session.fail("the bridged Hex mask did not render A?A in the Text field")
        session.send(b"\t", "Focus the character field and enable case folding", expect_output=b"noCase")
        session.send(b"\t\t", "Round-trip the mask through Hex", require_output=False)
        session.send(b"\r", "Find the first match using character case folding")
        session.send(SHIFT_F7, "Repeat the wildcard query")
        session.send(F3 + b"77", "Stage a marker at the second match")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(F9, "Save exactly the marker at offset six", commit_path=path)
        session.send(F10, "Exit after saving", expect_exit=True)
        session.finish()
        session.expect_file(original[:6] + b"w" + original[7:])
        return sanitized_events(session.events, str(directory.resolve()))



def text_search_placement(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    directory.mkdir()
    path = directory / "search-lines.txt"
    original = "".join(
        f"line {line:02d} {'xyzNEEDLEtail' if line in (6, 35, 65) else 'plain text'}\r\n"
        for line in range(70)
    ).encode()
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "Text search results in context", record=record) as session:
        session.send(F4 + F1, "Select Text")
        session.send(F7, "Open Search with Even and Asm visible", expect_output=b"Asm")
        session.send(b"NEEDLE\r", "Highlight the already visible result", expect_output=b"38;5;4;48;5;7mNEEDLE")
        phase = len(session.output)
        session.resize(WIDTH + 1, HEIGHT)
        if b"line 00 plain text" not in session.output[phase:]:
            session.fail("an already visible hit displaced the first line")
        session.send(DOWN, "Scroll one row down from the visible Text origin")
        phase = len(session.output)
        session.resize(WIDTH, HEIGHT)
        if b"line 01 plain text" not in session.output[phase:]:
            session.fail("scrolling after a hit skipped the rows above that hit")
        session.send(UP, "Scroll back to the first row")
        phase = len(session.output)
        session.resize(WIDTH + 1, HEIGHT)
        if b"line 00 plain text" not in session.output[phase:]:
            session.fail("scrolling back after a hit did not restore the first row")
        session.send(SHIFT_F7, "Repeat to an offscreen result", expect_output=b"NEEDLE")
        phase = len(session.output)
        session.resize(WIDTH, HEIGHT)
        if b"line 24 plain text" not in session.output[phase:]:
            session.fail("the offscreen hit did not retain the preceding lines")
        phase = len(session.output)
        session.send(BACKSPACE, "The current hit is the first history entry", require_output=False)
        if len(session.output) != phase:
            session.fail("returning to the current hit changed the viewport")
        session.send(BACKSPACE, "Return to the first result and its viewport")
        phase = len(session.output)
        session.resize(WIDTH + 1, HEIGHT)
        if b"line 00 plain text" not in session.output[phase:]:
            session.fail("returning to the earlier hit lost its saved viewport")
        session.send(b"\x1b[1;5F", "Display the last Text page")
        phase = len(session.output)
        session.resize(WIDTH, HEIGHT)
        if b"line 47 plain text" not in session.output[phase:]:
            session.fail("Ctrl+End did not display the last complete page")
        session.send(F7 + F2 + b"NEEDLE\r", "Search backward for an already visible hit")
        phase = len(session.output)
        session.resize(WIDTH + 1, HEIGHT)
        if b"line 54 plain text" not in session.output[phase:] or b"00000525" not in session.output[phase:]:
            session.fail("backward search from the last page did not center the hit")
        session.send(PAGE_UP, "Page up relative to the centered Text viewport")
        phase = len(session.output)
        session.resize(WIDTH, HEIGHT)
        if b"line 31 plain text" not in session.output[phase:] or b"0000026F" not in session.output[phase:]:
            session.fail("Page Up did not page from the displayed rows")
        session.send(SHIFT_F7, "Repeat backward to the preceding visible hit")
        phase = len(session.output)
        session.resize(WIDTH + 1, HEIGHT)
        if b"line 24 plain text" not in session.output[phase:] or b"000002CA" not in session.output[phase:]:
            session.fail("backward repeat did not center its visible hit")
        session.send(F10, "Exit the viewer", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime_ns)
        return sanitized_events(session.events, str(path.parent.resolve()))



def text_search_from_last_page(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "nav-search.bin"
    original = b"A0\r\nxA1\r\nxyA\r\nA3\r\nAA4\r\nend\r\n"
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "Text search from the short file's last page",
                    read_only=True, editor_options=("--mode", "text")) as session:
        screen = TerminalScreen(WIDTH, HEIGHT)
        consumed = 0

        def wait_for_offset(offset: int) -> tuple[str, ...]:
            nonlocal consumed
            deadline = min(session.deadline, time.monotonic() + ACTION_SECONDS)
            while time.monotonic() < deadline:
                screen.feed(session.output[consumed:])
                consumed = len(session.output)
                lines = screen.lines()
                if f"{offset:08X}" in lines[0]:
                    return lines
                session.read_available(0.025)
            session.fail(f"the Text title did not show offset {offset:X}")

        first_page = wait_for_offset(0)[1:7]
        if [line[1:].rstrip() for line in first_page] != ["A0", "xA1", "xyA", "A3", "AA4", "end"]:
            session.fail("the fixture did not display the six complete Text rows")
        session.send(b"\x1b[1;5F", "Display the last Text page", require_output=False)
        if wait_for_offset(0)[1:7] != first_page:
            session.fail("Ctrl+End changed the visible body of the short file")
        session.send(F7 + F2 + b"a\r", "Start a new backward query from the last page")
        if wait_for_offset(0x13)[1:7] != first_page:
            session.fail("the backward hit changed the visible body")
        session.send(F5 + PAGE_UP + b"0\r", "Goto zero without changing repeat")
        wait_for_offset(0)
        session.send(SHIFT_F7, "Find the preceding A after Goto")
        wait_for_offset(0x12)
        for key_sequence, boundary in ((b"\x1b[1;5H", "start"), (b"\x1b[1;5F", "end")):
            session.send(key_sequence, f"Navigate to the {boundary}", require_output=False)
            wait_for_offset(0)
            session.send(SHIFT_F7, f"Restart backward repeat after going to the {boundary}")
            if wait_for_offset(0x13)[1:7] != first_page:
                session.fail("the backward reset changed the visible body")
        session.send(b"\x1b[1;5F", "Return to the last Text page")
        wait_for_offset(0)
        session.send(F7 + F2 + b"a\r", "Start a new forward query at the visible start",
                     expect_output=b"38;5;4;48;5;7mA")
        if wait_for_offset(0)[1:7] != first_page:
            session.fail("the forward hit changed the visible body")
        session.send(SHIFT_F7, "Find the next A")
        wait_for_offset(5)
        session.send(F5 + PAGE_UP + b"2\r", "Goto the first Text row without changing repeat")
        wait_for_offset(0)
        session.send(SHIFT_F7, "Find the third A after Goto")
        wait_for_offset(0x0B)
        session.send(UP, "Scroll up from the displayed page, starting at offset zero")
        if wait_for_offset(0)[1:7] != first_page:
            session.fail("Up after the hit changed the visible body")
        session.send(SHIFT_F7, "Find the fourth A after scrolling")
        wait_for_offset(0x0E)
        # A canceled draft keeps its direction for the repeat, as in HIEW 8.63 (FK-42).
        for direction, label, previous_hit, next_hit in (
            (b"", b"Forward", 0x0E, 0x12),
            (F2, b"Backward", 0x12, 0x0E),
        ):
            session.send(F7 + PAGE_UP + direction + b"2", "Replace the query draft",
                         expect_output=label)
            session.send(ESC, "Cancel the replacement query")
            if wait_for_offset(previous_hit)[1:7] != first_page:
                session.fail("canceling the replacement query changed the Text page")
            session.send(SHIFT_F7, "Repeat the prior query in the draft's direction")
            if wait_for_offset(next_hit)[1:7] != first_page:
                session.fail("the preserved query changed the visible body")
        session.send(F10, "Exit the read-only file", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime_ns)


def search_assembly_workflow(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "assembled-search.bin"
    original = bytes([0x90, 0x8B, 0xC3, 0xCC, 0xC3])
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "Search assembler", record=False) as session:
        session.send(F4 + F2, "Select Hex")
        session.send(F7 + b"CC", "Draft a one-byte search prefix")
        session.send(F7, "Open the nested assembler", expect_output=b"CodeSize: 32, CommandSelect: Off")
        session.send(F10, "Keep file-set search inactive inside the assembler", require_output=False)
        session.send(F2 + F4, "Switch to 64-bit and enable encoding selection")
        session.send(b"ret\r", "Append RET and keep the assembler open")
        session.send(ESC, "Return to Search and keep the two-byte pattern")
        session.send(b"\r", "Find the assembled pattern at offset 3")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(F3 + b"77", "Stage a byte at the hit")
        session.send(F9, "Save the byte at the hit", commit_path=path)
        session.send(F7 + F10, "Open file-set search from the Search footer", expect_output=b"Find in files")
        session.send(ESC, "Return to the current document")
        session.send(F7 + F1, "Open contextual Search Help", expect_output=b"Open file-set search")
        session.send(DOWN * 6 + b" ", "Run Files through the ordinary-key fallback", expect_output=b"Find in files")
        session.send(ESC, "Cancel file-set search")
        session.send(F10, "Exit the viewer", expect_exit=True)
        session.finish()
        session.expect_file(original[:3] + b"\x77" + original[4:])


def instruction_mask_search(binary: Path, directory: Path) -> None:
    """H19. Decode submits a mask on Enter and repeats in the chosen direction."""
    directory.mkdir()
    path = directory / "asm-mask.bin"
    original = bytes.fromhex("90 C3 90 C2 03 00 90 CB 90 CA 04 00 90 CF 90 C3")
    path.write_bytes(original)
    stamp = path.stat().st_mtime_ns
    with PtySession(binary, path, "Decode instruction masks",
                    editor_options=("--mode", "decode", "--raw", "--arch", "x86-16")) as session:
        session.send(F7 + F7, "Open F7 Asm from Decode", expect_output=b"CodeSize")
        for char in b"*ret*":
            session.send(bytes([char]), "Type one mask character")
        session.wait_for_screen("*ret*", "the complete mask was not visible")
        for index, hit in enumerate((1, 3, 7, 9, 13, 15)):
            session.send(SHIFT_F7 if index else b"\r", "Find the next return")
            title = f"{hit:08X}│"
            frame = session.wait_for_screen(title, f"missing return at {hit:X}")
            if title not in frame.lines()[0] or frame.contains("Illegal instruction"):
                session.fail("the mask stayed in the assembler or selected the wrong return")
        session.send(SHIFT_F7, "Repeat at the final Decode row", require_output=False)
        session.send(F7 + F7, "Reopen the completed mask")
        session.wait_for_screen("*ret*", "F7 Asm lost the previous mask")
        session.send(b"n?p", "Replace the prefilled mask")
        if session.wait_for_screen("n?p", "the new draft was not visible").contains("*ret*"):
            session.fail("typing appended to the previous mask")
        session.send(ESC + ESC, "Discard the draft")
        # H19-01. Use the same start in both directions. The three-byte
        # return at 03h must not be split into separate candidate bytes.
        for backward, hits in ((False, (9, 13)), (True, (7, 3))):
            session.send(F5 + b"8\r", "Go to 08h")
            session.wait_for_screen("00000008│", "missing search origin")
            session.send(F7, "Open Search")
            if backward:
                session.send(F2, "Reverse the mask direction")
            session.wait_for_screen("Backward" if backward else "Forward", "wrong direction")
            session.send(F7, "Open Asm", expect_output=b"CodeSize")
            session.send(b"*ret*", "Replace the draft with the return mask")
            session.wait_for_screen("*ret*", "missing return mask")
            for key, offset in zip((b"\r", SHIFT_F7), hits):
                session.send(key, "Find the return in the requested direction")
                title = f"{offset:08X}│"
                frame = session.wait_for_screen(title, "missing directional return")
                if title not in frame.lines()[0] or frame.contains("Target not found"):
                    session.fail("the mask did not honor the selected direction")
        session.send(F10, "Exit after search", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=stamp)


def semantic_instruction_search(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "semantic-search.bin"
    size = 128 * 1024 * 1024
    # Each near jump reaches 80h, but its stored displacement depends on its offset.
    first, second, third = 0x11, 0x25, 0x39
    prefix = bytearray(b"\x90" * (third + 6))
    prefix[first:first + 6] = b"\xe9\x6a\x00\x00\x00\xc3"
    prefix[second:second + 6] = b"\xe9\x56\x00\x00\x00\xc3"
    prefix[third:third + 6] = b"\xe9\x42\x00\x00\x00\xc3"
    with path.open("wb") as source:
        source.write(prefix)
        source.truncate(size)
    original = path.stat()
    with PtySession(binary, path, "semantic instruction search", read_only=True,
                    editor_options=("--mode", "hex", "--arch", "x86-32", "--raw")) as session:
        def expect_hit(offset: int, width: int) -> None:
            start = len(session.output)
            session.resize(width, HEIGHT)
            if f"{offset:08X}".encode() not in session.output[start:]:
                session.fail(f"expected the semantic search hit at {offset:X}")

        session.send(F7, "Open Search", expect_output=b"Hex:")
        session.send(CTRL_G, "Open Search Help without F1", expect_output=b"[FindEdit]")
        session.send(DOWN * 3 + b" ", "Run Asm through Search Help without F7", expect_output=b"ByCmd")
        session.send(CTRL_G, "Open assembler Help without F1", expect_output=b"[Search assembler]")
        session.send(ESC, "Return to the same search assembler", expect_output=b"ByCmd")
        session.send(b"jmp 80 / ret\r", "Preview the slash sequence at offset zero",
                     expect_output=b"E9 7B 00 00 00 C3")
        session.send(ESC, "Close the assembler and keep the sequence")
        session.send(b"\r", "Search for the sequence using its target address")
        expect_hit(first, WIDTH + 1)
        session.send(SHIFT_F7, "Repeat with a different stored displacement")
        expect_hit(second, WIDTH)

        session.send(F7 + CTRL_U + F7, "Clear the completed query and open the assembler")
        session.send(b"int3\r", "Preview an instruction absent from the source", expect_output=b"CC")
        session.send(ESC, "Close the assembler and keep the new instruction")
        session.send(
            b"\r",
            "Start a semantic scan of the sparse tail",
            expect_output=b"Processing...",
            wait_for_quiet=False,
        )
        session.send(ESC, "Cancel the active instruction search", expect_output=b"Aborted by hacker")
        session.send(ESC, "Dismiss the cancellation notice")
        expect_hit(second, WIDTH + 1)
        session.send(SHIFT_F7, "Resume the previous completed sequence after cancellation")
        expect_hit(third, WIDTH)

        session.send(F7 + b"90", "Replace the prefilled sequence in the draft")
        start = len(session.output)
        session.send(PAGE_DOWN, "Open completed search history", expect_output=b"ByCmd] jmp")
        if b"int3" in session.output[start:]:
            session.fail("a canceled instruction scan appeared in completed search history")
        session.send(b"\r", "Recall the completed source at the current address")
        start = len(session.output)
        session.resize(WIDTH + 1, HEIGHT)
        if b"E9 42 00 00 00 C3" not in session.output[start:]:
            session.fail("history recall did not reassemble the full sequence at the current address")
        session.send(ESC, "Dismiss the recalled draft without running it")
        session.send(F10, "Exit the read-only editor", expect_exit=True)
        session.finish()

    current = path.stat()
    if (
        not os.path.samestat(original, current)
        or current.st_size != size
        or current.st_mtime_ns != original.st_mtime_ns
    ):
        raise SmokeFailure("semantic search changed the source file identity, size, or mtime")
    with path.open("rb") as source:
        if source.read(len(prefix)) != prefix or any(
            chunk.strip(b"\x00") for chunk in iter(lambda: source.read(1024 * 1024), b"")
        ):
            raise SmokeFailure("semantic search changed the source bytes")


def decode_opcode_column(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "opcode.bin"
    data = bytes.fromhex("8D 80 78 56 34 12 74 01 CC C3")
    path.write_bytes(data)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "Decode opcode column",
                    editor_options=("--mode", "code", "--arch", "x86-32", "--raw")) as session:
        def expect_row(name: str, marker: bytes) -> None:
            capture = directory / name
            session.send(b"\x1bp", "Capture the Decode viewport")
            session.send(name.encode() + b"\r", "Save the captured rows", commit_path=capture)
            row = capture.read_bytes().split(b"\n", 1)[0]
            if marker not in row:
                session.fail(f"wrong opcode column in {name}: {row!r}")

        # An 80-column row shows 11 of at most 15 bytes.
        expect_row("fixed.txt", b"8D8078563412" + b" " * 11 + b"lea")
        for shown in (12, 13, 14, 15):
            session.send(b"\x1b[1;5C", f"Display {shown} instruction bytes")
        session.send(b"\x1b[1;5C", "Wrap the opcode column to zero bytes")
        expect_row("zero.txt", b"00000000:  lea")
        session.send(b"\x1b[1;5C", "Display the first instruction byte")
        expect_row("one.txt", b"00000000: 8D lea")
        session.send(F3, "Open Decode edit with the full opcode column")
        expect_row("edit.txt", b"8D8078563412" + b" " * 19 + b"lea")
        session.send(ESC, "Leave editing and restore the view column")
        expect_row("return.txt", b"00000000: 8D lea")
        session.send(F10, "Exit without changing the file", expect_exit=True)
        session.finish()
        session.expect_file(data, mtime_ns=mtime)

    with PtySession(
        binary, path, "Decode opcode column at the minimum size",
        editor_options=("--mode", "code", "--arch", "x86-32", "--base", "0x100000000",
                        "--offset", "5"),
    ) as session:
        before = len(session.output)
        session.resize(23, 5)
        compact = re.sub(rb"\x1b\[[0-9;]*m", b"", session.output[before:])
        if b"32 .00000001`00000005" not in compact or b"12 lea" not in compact:
            session.fail("compact Decode lost the profile, selected byte, or mnemonic")
        session.send(F3, "Edit the selected byte in the compact opcode column")
        session.send(b"4", "Change its high nibble", expect_output=b"42")
        session.send(ESC, "Discard the nibble")
        before = len(session.output)
        session.resize(100, 35)
        wide = re.sub(rb"\x1b\[[0-9;]*m", b"", session.output[before:])
        if b"8D8078563412" not in wide:
            session.fail("widening Decode did not restore the full opcode column")
        session.send(F10, "Exit without changing the file", expect_exit=True)
        session.finish()
        session.expect_file(data, mtime_ns=mtime)


def held_shift_search(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "repeat search using held Shift", kitty_keyboard=True, record=record) as session:
        session.send(F4 + F2, "Select Hex")
        session.send(F7, "Open the Hex search field")
        session.send(b"414243\r", "Highlight the first three-byte match", expect_output=b"38;5;4;48;5;7m41")
        session.send(b"\x1b[57382;2u", "Repeat via F19 with the Shift flag and no Shift edge")
        session.send(b"\x1b[57441u", "Press Shift independently", expect_output=b"xtSr")
        session.send(F7, "Repeat with a bare F7 while Shift is held")
        session.send(b"\x1b[57382u", "Repeat with the extended F19")
        session.send(b"\x1b[57441;2:3u", "Release Shift", expect_output=b"Mode")
        session.send(F3 + b"77", "Change the byte at the fourth match")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(F9, "Save the result byte explicitly", commit_path=path)
        session.send(F10, "Exit after saving", expect_exit=True)
        session.finish()
        offset = 3 * 256 + 0x41
        session.expect_file(FIXTURE_BYTES[:offset] + b"\x77" + FIXTURE_BYTES[offset + 1:])
        return sanitized_events(session.events, str(path.parent.resolve()))


def reverse_and_other_search(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    directory.mkdir()
    path = directory / "direction-other.bin"
    original = b"aaaabaaa"
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "reverse a pattern search after finding a different byte", record=record) as session:
        session.send(F7 + b"6161\r", "Find the first occurrence of 61 61")
        session.send(SHIFT_F7, "Skip the overlapping occurrence and find the match at offset 2")
        session.send(b"\x1b[18;5~", "Ctrl+F7 finds a different byte")
        redraw = len(session.output)
        session.resize(WIDTH + 1, HEIGHT)
        if b"00000004" not in session.output[redraw:]:
            session.fail("Ctrl+F7 did not land on the first different byte at offset 4")
        session.send(BACKSPACE, "Return to the pattern hit")
        session.send(b"\x1b[18;3~", "Alt+F7 reverses the saved search", expect_output="↑".encode())
        session.send(SHIFT_F7, "Find the overlapping occurrence at offset 1 in reverse")
        session.send(F3 + b"77", "Stage a marker at the reversed match")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(F9, "Save only that marker", commit_path=path)
        session.expect_file(original[:1] + b"w" + original[2:])
        session.send(F10, "Exit after saving", expect_exit=True)
        session.finish()
        return sanitized_events(session.events, str(path.parent.resolve()))


def search_chunk_boundaries(binary: Path, directory: Path) -> None:
    directory.mkdir()
    literal = bytearray(b"x" * 0x30000)
    for offset, match in ((0xFFFE, b"AQA"), (0x10020, b"A!A"), (0x1FFFF, b"AZA")):
        literal[offset:offset + 3] = match
    aligned = bytearray(b"q\0" * (0x30000 // 2))
    for offset in (0xFFFE, 0x10020, 0x1FFFF, 0x2FFF9):
        aligned[offset:offset + 4] = b"A\0B\0"

    for mode, data, actions in (
        ("hex", bytes(literal), (
            (F7 + b"41 \x1b? 41\r", 0xFFFE),
            (SHIFT_F7, 0x10020),
            (SHIFT_F7, 0x1FFFF),
            (b"\x1b[18;3~\x1b[1;5F" + SHIFT_F7, 0x1FFFF),
            (SHIFT_F7, 0x10020),
            (SHIFT_F7, 0xFFFE),
        )),
        ("text", bytes(aligned), (
            (F8 + DOWN + b"\r" + F7 + b"AB\r", 0xFFFE),
            (SHIFT_F7, 0x10020),
            (b"\x1b[1;5H" + F7 + F6 + b"AB\r", 0x1FFFF),
            (SHIFT_F7, 0x2FFF9),
        )),
    ):
        path = directory / f"{mode}.bin"
        path.write_bytes(data)
        mtime_ns = path.stat().st_mtime_ns
        with PtySession(binary, path, f"{mode} search spanning 64 KiB reads",
                        editor_options=("--mode", mode)) as session:
            for keys, expected in actions:
                session.send(keys, f"Search to physical offset {expected:X}h", require_output=False)
                # A slow search draws "Processing..." and can go quiet before
                # its result.
                screen = session.wait_for_screen(
                    f"{expected:08X}│",
                    f"wrong search result at a scan boundary, expected {expected:X}h",
                )
                if screen.contains("Target not found"):
                    session.fail(f"the search at {expected:X}h reported a miss")
            session.send(F10, "Exit after search", expect_exit=True)
            session.finish()
            session.expect_file(data, mtime_ns=mtime_ns)


    # H07-04. A new mark supersedes the block captured at the first hit.
    # Leave the cursor at the far end of each mark before requesting repeat
    # so a stale frame cannot satisfy the expected hit at its beginning.
    path = directory / "new-mark.bin"
    path.write_bytes(literal)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "Block repeat after replacing the mark",
                    editor_options=("--mode", "hex")) as session:
        def mark(start: bytes, end: bytes) -> None:
            for bound in (start, end):
                session.send(F5 + PAGE_UP + bound + b"\r*", "Mark a physical block endpoint")

        mark(b"FFFE", b"10022")
        session.send(b"[" + F7 + F4 + b"41 \x1b? 41\r", "Find AQA inside the first mark")
        session.wait_for_screen("0000FFFE│", "missed the first cross-chunk match")
        session.send(b"*", "Clear the original mark")
        mark(b"1FFFF", b"20002")
        session.wait_for_screen("00020002│", "the replacement mark did not reach its last byte")
        session.send(SHIFT_F7, "Repeat from the start of the replacement mark")
        hit = session.wait_for_screen("0001FFFF│", "repeat did not find AZA in the new mark")
        if hit.contains("Target not found"):
            session.fail("the new mark reported a miss instead of AZA")
        session.send(SHIFT_F7, "Exhaust the replacement mark")
        miss = session.wait_for_screen("Target not found", "repeat escaped the new mark")
        if "00020002│" not in miss.lines()[0]:
            session.fail("the miss title did not use the end of the new mark")
        session.send(ESC + F10, "Dismiss the miss and exit", expect_exit=True)
        session.finish()
        session.expect_file(bytes(literal), mtime_ns=mtime_ns)


def search_miss_boundary(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "search-miss.bin"
    original = b"A" * 0x640
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "search miss title and viewport restoration",
                    editor_options=("--mode", "hex", "--offset", "100")) as session:
        session.send(F7 + b"5A\r", "Scan forward for a missing byte", expect_output=b"Target not found")
        before = len(session.output)
        session.resize(81, HEIGHT)
        if b"0000063F" not in session.output[before:] or b"00000000:" not in session.output[before:]:
            session.fail("the completed scan did not show its boundary over the original Hex rows")
        session.send(F10, "Dismiss the alert without quitting")
        before = len(session.output)
        session.resize(WIDTH, HEIGHT)
        if b"00000100" not in session.output[before:] or b"Target not found" in session.output[before:]:
            session.fail("dismissing the alert did not restore the title")
        session.send(F10, "Exit the document", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime_ns)


def different_byte_endpoints(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "one-byte-run.bin"
    original = b"A" * 0x44C
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "Other at the file boundaries", read_only=True,
                    editor_options=("--mode", "hex")) as session:
        session.send(F5 + b"100\r", "Set the starting offset")
        session.send(b"\x1b[18;5~", "Ctrl+F7 advances to the last byte")
        start = len(session.output)
        session.resize(WIDTH + 1, HEIGHT)
        if b"0000044B" not in session.output[start:] or b"00000390:" not in session.output[start:]:
            session.fail("Other did not select and center its forward endpoint")
        session.send(BACKSPACE, "Restore the starting view")
        session.send(b"\x1b[18;3~", "Alt+F7 reverses search direction")
        session.send(b"\x1b[18;5~", "Ctrl+F7 backward reports None", expect_output=b"None")
        session.send(LEFT, "Dismiss None without moving left")
        start = len(session.output)
        session.resize(WIDTH, HEIGHT)
        if b"00000100" not in session.output[start:] or b"None" in session.output[start:]:
            session.fail("dismissing None changed the starting position or retained the alert")
        session.send(F10, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime_ns)


def other_zero_miss(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "zero-tail.bin"
    source = b"A" + b"\0" * 1799
    path.write_bytes(source)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "Other at a zero byte", editor_options=("/Oh=241",)) as session:
        session.send(b"\x1b[18;5~", "Show the forward Other miss", expect_output=b"None")
        redraw = len(session.output)
        session.resize(WIDTH + 1, HEIGHT)
        frame = session.output[redraw:]
        if b"00000708" not in frame or b"00000240:" not in frame:
            session.fail("Other did not show logical EOF while preserving the Hex viewport")
        session.send(F10, "Dismiss the alert without quitting")
        redraw = len(session.output)
        session.resize(WIDTH, HEIGHT)
        frame = session.output[redraw:]
        if b"00000241" not in frame or b"00000240:" not in frame or b"None" in frame:
            session.fail("dismissing Other did not preserve the original position and viewport")
        session.send(F10, "Exit Hex", expect_exit=True)
        session.finish()
        session.expect_file(source, mtime_ns=mtime)


def encoded_text_search(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    directory.mkdir()
    path = directory / "encoded-search.bin"
    query = "a🙂"
    original = b"\xff\xfe\xff" + ("A🙂" + query).encode("utf-16-le") + b"\xff" + query.encode("utf-16-le")
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "UTF-16 source-encoded search", record=record) as session:
        session.send(F4 + F1, "Select Text and detect the UTF-16 BOM")
        session.send(F7, "Open the character field", expect_output=b"noCase")
        session.send(F6, "Switch the search to odd file offsets", expect_output=b"Odd")
        session.send(query.encode(), "Encode the query as UTF-16LE", expect_output=b"3D D8 42 DE")
        session.send(b"\t\t", "Round-trip the query through the Hex field", require_output=False)
        session.send(b"\r", "Find the case-folded match")
        session.send(SHIFT_F7, "Repeat with the same UTF-16 alignment")
        session.send(F4 + F2, "Inspect the matched offset in Hex")
        session.send(F3 + b"77", "Stage a marker at the repeated hit")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(F9, "Save only that marker", commit_path=path)
        session.expect_file(original[:9] + b"\x77" + original[10:])
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        return sanitized_events(session.events, str(path.parent.resolve()))


def cancel_sparse_scans(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "scans.bin"
    size = (1 << 32) + 17
    with path.open("wb") as file:
        file.truncate(size)
    original = path.stat()
    if original.st_blocks * 512 >= size:
        print("SKIP: scan cancellation requires a sparse filesystem")
        return

    for label, command in [
        ("byte search", b"FF\r"),
        ("masked search", b"FF ?? A?\r"),
        ("reference search", F6),
        ("strings", b"\x1b[17;3~"),
    ]:
        with PtySession(binary, path, f"cancel {label} beyond 4 GiB", read_only=True) as session:
            session.send(F4 + F2, "Select Hex")
            has_query_history = label in ("byte search", "masked search")
            if has_query_history:
                session.send(F7 + b"00\r", "Complete a query before canceling another")
                session.send(F7, "Open Search")
            def wait_for_progress(keys: bytes) -> None:
                before = len(session.output)
                marker = b"Scanning" if label == "strings" else b"Processing..."
                if os.write(session.master, keys) != len(keys):
                    session.fail("incomplete scan command write to the PTY")
                deadline = min(session.deadline, time.monotonic() + ACTION_SECONDS)
                while session.output.find(marker, before) < 0:
                    if time.monotonic() >= deadline:
                        session.fail("did not see scan progress")
                    session.read_available(0.025)

            wait_for_progress(command)
            if label == "strings":
                session.send(F9, "Open Filter during the scan", expect_output=b"Filter")
                wait_for_progress(ESC)

            started = time.monotonic()
            if label == "strings":
                session.send(ESC, "Cancel collection")
            else:
                session.send(ESC, "Cancel search", expect_output=b"Aborted by hacker")
            elapsed = time.monotonic() - started
            if elapsed > NATIVE_CANCEL_SECONDS:
                session.fail(f"{label} cancellation took {elapsed:.3f}s on the sparse fixture")
            if label != "strings":
                session.send(ESC, "Dismiss the cancellation notice")
            if has_query_history:
                # H07-05. The previous 00 would match immediately. Repeat
                # must instead scan for the interrupted, absent pattern.
                wait_for_progress(SHIFT_F7)
                session.send(ESC, "Stop the retried pattern", expect_output=b"Aborted by hacker")
                session.send(ESC, "Dismiss the second cancellation notice")
                session.send(F7, "Open Search after cancellation")
                session.send(PAGE_DOWN, "Open completed query history", require_output=False)
                # History lists bare patterns inside the Search frame, as in HIEW 8.63 (FK-44).
                screen = session.wait_for_screen("\u2551 00 ", "the completed query is missing from history")
                if any("\u2551 FF" in row for row in screen.lines()):
                    session.fail("a canceled query appeared in completed history")
                session.send(ESC, "Close query history")
                # FK-59. A terminal without key release events sends Alt+S as
                # Escape and the letter. Shift arrives as a capital letter.
                for keys, count in ((b"\x1bs", 16), (b"\x1bS", 48), (F9, 16), (F9, 48)):
                    session.send(keys, f"Take {count} bytes at the cursor")
                    # The field has room for 16 bytes and scrolls for 48.
                    session.wait_until(
                        lambda lines, _caret, count=count: any(
                            row.count("00 ") == 16 if count == 16 else row.count("00 ") > 16
                            for row in lines[11:14]
                        ),
                        f"Search did not take {count} bytes",
                    )
                session.send(F8, "Go to where the search stopped")
                lines, _caret = session.wait_until(
                    lambda lines, _caret: "The search stopped at" in "\n".join(lines),
                    "GoStop did not leave Search",
                )
                if "The search stopped at 0000000000000000" in "\n".join(lines):
                    session.fail("GoStop returned to the origin of the search")
            session.send(F10, "Exit Hex without changing the source", expect_exit=True)
            session.finish()
        print(f"PASS: Escape cancels native {label} beyond 4 GiB in {elapsed:.3f}s")

    current = path.stat()
    if (
        not os.path.samestat(original, current)
        or current.st_size != size
        or current.st_mtime_ns != original.st_mtime_ns
        or current.st_blocks != original.st_blocks
    ):
        raise SmokeFailure("a canceled scan changed the sparse fixture")


def block_workflow(binary: Path, directory: Path, *, record: bool) -> list[list]:
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "reverse block, scoped search, and export", record=record) as session:
        session.send(F5 + b"5\r", "Goto file offset 5")
        session.send(b"*", "Start the block at offset 5")
        session.send(LEFT * 3, "Extend the block backward to offset 2")
        session.send(b"*", "Finalize inclusive block 2–5")
        session.send(b"[", "Go to the first block byte")
        session.send(F7 + F4, "F4 in Search selects the marked block")
        session.send(b"03\r", "Find byte 03 within the block")
        session.send(SHIFT_F7, "The next copy of 03 lies outside the block")
        session.send(ESC, "Dismiss the search error")
        session.send(F3 + b"A6", "Change the scoped match at offset 3")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(F9, "Save exactly the scoped match", commit_path=path)
        expected = bytearray(FIXTURE_BYTES)
        expected[3] = 0xA6
        session.expect_file(bytes(expected))
        saved_mtime = path.stat().st_mtime_ns

        session.send(F2 + b"canceled.bin", "Open PutBlk with a test destination")
        session.send(ESC, "Cancel the export before committing")
        if (directory / "canceled.bin").exists():
            session.fail("canceling the block form created a destination")

        session.send(F2 + bracketed_paste(b"extract.bix") + LEFT + b"n\r", "Paste and correct the output file")
        session.send(b"\r", "Confirm the default output offset zero")
        output = directory / "extract.bin"
        session.send(b"\r", "Select raw bytes and write the block", commit_path=output)
        block = bytes(expected[2:6])
        if output.read_bytes() != block:
            session.fail("new output does not contain exactly the selected block")

        session.send(F2 + PAGE_DOWN, "Open the export path history", expect_output=b"History")
        session.send(b"\r\r", "Recall and choose the same existing output file")
        session.send(b"*\r", "Select append at the output offset")
        session.send(b"\r", "Stage confirmation for the existing output")
        session.send(F1, "Open the output confirmation Help", expect_output=b"[Update export file]")
        session.send(b"\r", "Close Help without confirming the update")
        session.send(bracketed_paste(b"\rY"), "Try to paste through export confirmation", require_output=False)
        if output.read_bytes() != block:
            session.fail("the output changed before explicit confirmation")
        session.send(b"y", "Confirm append and commit", commit_path=output)
        if output.read_bytes() != block * 2:
            session.fail("append changed or misplaced bytes in the existing output")

        folder = directory / "output folder"
        folder.mkdir()
        selected = folder / "picked.bin"
        previous = b"HEAD----TAIL"
        selected.write_bytes(previous)
        selected_mtime = selected.stat().st_mtime_ns

        session.send(F2 + b"output folder/picked.bin" + LEFT, "Draft an existing path at an interior caret")
        draft = session.wait_for_draft("Write block", "output folder/picked.bin")
        session.send(F9, "Open Files for the output directory", expect_output=b">UP---DIR<")
        session.send(HOME + b"\r", "Return to the parent directory", expect_output=b"output folder")
        session.send(b"\r", "Enter the directory with spaces again", expect_output=b"picked.bin")
        session.send(ESC, "Cancel the picker without changing the draft")
        session.wait_until(lambda *shown: shown == draft,
                           "Canceling output selection changed the block form or its caret")
        session.send(F9, "Reopen Files directly", expect_output=b">UP---DIR<")
        session.send(b"\r", "Choose the highlighted output file through F9")
        direct = session.wait_until(lambda lines, caret: "picked.bin" in lines[caret[0]][:caret[1]],
                                    "File selection did not restore the output form with the selected path")
        session.send(CTRL_G, "Open Write block Help", expect_output=b"Choose an output file")
        session.send(DOWN + b" ", "Open the same picker through Help", expect_output=b">UP---DIR<")
        session.send(b"\r", "Choose the highlighted output file through Help")
        session.wait_until(lambda *shown: shown == direct, "F9 and Help returned different output drafts")
        if not any("Write block" in line for line in direct[0]):
            session.fail("File selection did not restore the output form with the selected path")
        if selected.read_bytes() != previous or selected.stat().st_mtime_ns != selected_mtime:
            session.fail("File selection wrote to the destination")
        session.send(b"\r4\r\r", "Review writing the block at output offset four")
        if selected.read_bytes() != previous or selected.stat().st_mtime_ns != selected_mtime:
            session.fail("The destination changed before overwrite confirmation")
        session.send(b"y", "Confirm the checked write", commit_path=selected)
        if selected.read_bytes() != b"HEAD" + block + b"TAIL":
            session.fail("The selected destination lost bytes outside the written block")
        session.expect_file(bytes(expected), mtime_ns=saved_mtime)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()
        return sanitized_events(session.events, str(path.parent.resolve()))


def extensions(binary: Path, directory: Path) -> None:
    path, mtime_ns = fixture(directory)
    helper_name = (
        "hiewbie-hem-host.exe" if os.name == "nt" else "hiewbie-hem-portable-host"
    )
    helper_status = (
        b"No HEM modules in"
        if binary.parent.joinpath(helper_name).is_file()
        else b"HEM helper is not installed"
    )
    filename = "界" * 34 + "-last.hxe"
    (directory / filename).write_bytes(pack_fixture(
        "hiewbie-extension 4\nkind=operation\nid=demo\nname=Local complement\noperation=invert-block\n",
    ))
    with PtySession(binary, path, "portable extension catalog and exact save") as session:
        session.send(F5 + b"1\r*" + RIGHT * 2 + b"*", "Mark bytes 1 through 3")
        session.send(F11, "Open the catalog with F11", expect_output=helper_status)
        session.send(ESC, "Close the catalog")
        before = len(session.output)
        session.resize(95, HEIGHT)
        footer = re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]", b"", session.output[before:])
        caption = b"C-n Hem" if sys.platform == "darwin" else b"11Hem"
        if caption not in footer:
            session.fail(f"the wide extension slot did not display {caption!r}")
        session.send(mouse_click(94, HEIGHT - 1), "Open Hem at the far right of a 95-column window",
                     expect_output=helper_status)
        session.send(ESC, "Close the catalog at 95 columns")
        session.resize(127, HEIGHT)
        session.send(mouse_click(116, HEIGHT - 1), "Open Hem at the end of its 127-column slot",
                     expect_output=helper_status)
        session.send(ESC, "Close the catalog after mouse activation")
        session.resize(WIDTH, HEIGHT)
        session.send(b"\x0e", "Open with Ctrl+N at 80 columns", expect_output=helper_status)
        session.send(F1, "Open extension list Help", expect_output=b"[Extensions]")
        session.send(b" ", "Choose Load from Help", expect_output=b"Path:")
        session.send(bracketed_paste(filename.encode()), "Paste the path without loading it")
        session.send(bracketed_paste(b"\r\x1b[21~"), "Reject embedded Enter and F10 in the path",
                     expect_output=b"control")
        session.send(F1, "Open path Help", expect_output=b"[StringEdit]")
        session.send(ESC, "Restore the path draft")
        session.send(b"\r", "Load the explicit path", expect_output=b"Local complement")
        session.send(F6, "Inspect a filename wider than the Info box")
        info = session.wait_for_screen("block operation", "Extension Info did not open")
        # Only the path rows in this box. The catalog can repeat the name.
        rows = list(info.lines())
        top = next(i for i, row in enumerate(rows) if "═Local complement═" in row)
        left = rows[top].index("╔") + 1
        right = rows[top].index("╗")
        shown = ""
        for row in rows[top + 1:]:
            if "Local complement" in row:
                break
            shown += row[left:right].replace(" ", "")
        if not shown.endswith(filename):
            session.fail("Info dropped cells from the extension path")
        session.send(ESC, "Return to the same extension")
        session.send(F2 + PAGE_DOWN, "Open successful manifest history", expect_output=b"History")
        session.send(b"\r", "Recall the path without loading it again")
        session.send(ESC, "Return to the catalog")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(b"\r", "Stage the selected extension")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(b"\x1a\x19", "Undo and redo the single extension transaction")
        session.send(F9, "Save the extension edit", commit_path=path)
        expected = bytearray(FIXTURE_BYTES)
        expected[1:4] = bytes([0xfe, 0xfd, 0xfc])
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()


def spinning_plugin() -> bytes:
    """Encode a plugin ABI 1 module whose analysis never returns."""

    def uleb(value: int) -> bytes:
        out = bytearray()
        while True:
            byte = value & 0x7F
            value >>= 7
            out.append(byte | (0x80 if value else 0))
            if not value:
                return bytes(out)

    def section(kind: int, body: bytes) -> bytes:
        return bytes([kind]) + uleb(len(body)) + body

    def name(text: str) -> bytes:
        return uleb(len(text)) + text.encode("ascii")

    exports = [("memory", 2, 0), ("hiewbie_abi", 0, 0), ("hiewbie_input", 0, 1),
               ("hiewbie_analyze", 0, 2), ("hiewbie_output", 0, 3)]
    bodies = [
        b"\x00\x41\x01\x0b",                  # i32.const 1
        b"\x00\x41\x80\x80\x02\x0b",          # i32.const 32768
        b"\x00\x03\x40\x0c\x00\x0b\x41\x00\x0b",  # loop br 0 end; i32.const 0
        b"\x00\x41\x00\x0b",                  # i32.const 0
    ]
    return b"".join([
        b"\0asm\x01\0\0\0",
        section(1, b"\x02\x60\x00\x01\x7f\x60\x01\x7f\x01\x7f"),
        section(3, b"\x04\x00\x01\x01\x00"),
        section(5, b"\x01\x01\x01\x02"),
        section(7, uleb(len(exports)) + b"".join(name(n) + bytes([k, i]) for n, k, i in exports)),
        section(10, uleb(len(bodies)) + b"".join(uleb(len(b)) + b for b in bodies)),
    ])


def wasm_analysis(binary: Path, directory: Path) -> None:
    path, mtime_ns = fixture(directory)
    source = bytearray(b"\x90" * 0x40)
    source[0x10:0x14] = b"\xcc" * 4
    source[0x38:0x40] = b"\xcc" * 8
    path.write_bytes(source)
    os.utime(path, ns=(mtime_ns, mtime_ns))
    example = Path(__file__).resolve().parents[1] / "examples/plugins/int3-runs"
    for file in ("int3-runs.hxe",):
        shutil.copyfile(example / file, directory / file)
    spin = spinning_plugin()
    (directory / "spin.hxe").write_bytes(pack_fixture(
        "hiewbie-extension 4\nkind=plugin\nid=spin\nname=Spinning analysis\nversion=1.0.0\ninput=window\n",
        spin,
    ))
    def on_screen(session: PtySession, marker: str, message: str,
                  seconds: float = ACTION_SECONDS, *,
                  size: tuple[int, int] = (WIDTH, HEIGHT), start: int = 0) -> list[str]:
        screen = session.wait_for_screen(
            marker, message, width=size[0], height=size[1], start=start, action_seconds=seconds,
        )
        return list(screen.lines())

    with PtySession(binary, path, "Wasm analysis on a worker, findings, and cancellation") as session:
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "int3-runs.hxe").encode()) + b"\r",
                     "Load and verify the example module", expect_output=b"Int3")
        session.send(ESC, "Finish one-time installation")
        session.send(extension_command_keys("int3-runs.find"),
                     "Run the contributed analysis command on a worker")
        on_screen(session, "2 int3 runs of 4 or more bytes", "The findings did not appear")
        session.send(F3, "Mark the findings in the views")
        on_screen(session, "Marked 2 findings", "F3 did not mark the findings")
        session.send(F4, "Keep the findings as comments")
        on_screen(session, "Added 2 comments", "F4 did not keep the findings")
        session.send(DOWN + b"\r", "Jump to the second finding", expect_output=b"00000038")
        on_screen(session, "; [int3-runs] int3 padding",
                  "The comment did not appear at the cursor")
        # H22-02: the label of a temporary mark shows on the status line.
        on_screen(session, "▼[int3-runs] int3 padding",
                  "The mark's label did not appear on the status line")
        save_state(session, "Save the comments in the sidecar")
        on_screen(session, "Annotation sidecar saved", "Ctrl+F10 did not save the comments")
        session.send(F11 + F2, "Reopen the manifest path", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "spin.hxe").encode()) + b"\r",
                     "Load a module whose analysis never returns",
                     expect_output=b"Spinning")
        session.send(b"\r", "Start the endless analysis")
        on_screen(session, "Running the analysis extension", "The worker progress did not appear")
        session.send(ESC, "Cancel it between fuel slices")
        on_screen(session, "Extension canceled; the document is unchanged",
                  "Cancellation did not return to the catalog")
        session.send(ESC, "Close the catalog")
        session.expect_file(bytes(source), mtime_ns=mtime_ns)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # The comments outlive the editor. The marks do not.
    with PtySession(binary, path, "Findings kept as comments after a restart") as session:
        session.send(b"\x1b[24~", "Open Names")
        on_screen(session, "00000038 ;[int3-runs] int3 padding", "Names did not list the kept finding")
        session.send(ESC, "Close Names")
        session.expect_file(bytes(source), mtime_ns=mtime_ns)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()
    # A later scenario edits this file and would have to save the sidecar too.
    path.with_name(path.name + ".hiewbie-meta.json").unlink()

    # A module's own view lists header fields; a row goes to its bytes.
    header = bytearray(0xB0)
    header[0:2] = b"MZ"
    header[0x08] = 4
    header[0x3C:0x40] = (0x80).to_bytes(4, "little")
    header[0x80:0x84] = b"PE\0\0"
    header[0x84:0x86] = (0x8664).to_bytes(2, "little")
    pe_path = directory / "pe-header.bin"
    pe_path.write_bytes(header)
    os.utime(pe_path, ns=(mtime_ns, mtime_ns))
    view_example = Path(__file__).resolve().parents[1] / "examples/plugins/mz-header"
    for file in ("mz-header.hxe",):
        shutil.copyfile(view_example / file, directory / file)
    # The module keeps its folded sections. Do not touch the user's own state.
    state = {"XDG_STATE_HOME": str(directory / "state")}

    def close_magic_alert(session: PtySession) -> None:
        # The optional header magic is zero, so HIEW's alert comes first
        # (HDR-09); its key does nothing else.
        on_screen(session, "Unknow header magic: 0000", "HIEW's open alert did not appear")
        session.send(ESC, "Close HIEW's open alert")

    with PtySession(binary, pe_path, "Wasm module view, sideways scroll, and field navigation",
                    editor_environment=state) as session:
        close_magic_alert(session)
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "mz-header.hxe").encode()) + b"\r",
                     "Load and verify the view example", expect_output=b"MZ and PE")
        session.send(ESC, "Finish one-time installation")
        session.send(extension_command_keys("mz-header.inspect"),
                     "Run the header view through the contributed command")
        on_screen(session, "00000000 e_magic", "The module view did not appear")
        on_screen(session, "'Tab' = findings", "The view did not offer the findings")
        # The module redraws its view for Space and Enter on a section title.
        session.send(b" ", "Fold the DOS header section")
        on_screen(session, "+ DOS header", "Space did not fold the section")
        session.send(b"\r", "Unfold the section")
        on_screen(session, "- DOS header", "Enter did not unfold the section")
        on_screen(session, "00000000 e_magic", "The unfolded section did not show its fields")
        # Its manifest also names function keys, in the bar and in the help.
        on_screen(session, "5Fold   6Unfold", "The bar does not show the keys of the module")
        session.send(F5, "Fold both sections with the first key")
        on_screen(session, "+ PE file header", "F5 did not fold both sections")
        session.send(F5, "Press a key that does nothing now")
        on_screen(session, "Both sections are folded", "The view did not say why the key does nothing")
        session.send(F1, "Read the help of the module")
        on_screen(session, "F6       - Unfold - Unfold both sections", "The help does not list the key")
        session.send(ESC, "Return to the view")
        session.send(F6, "Unfold both sections with the second key")
        on_screen(session, "00000000 e_magic", "F6 did not unfold both sections")
        session.send(RIGHT, "Scroll the view rows sideways")
        on_screen(session, "00000000               5A4D  'MZ'", "The view rows did not scroll")
        session.send(LEFT + b"\t", "Show the signature findings")
        on_screen(session, "00000080     4  PE signature", "The findings did not replace the view")
        session.send(b"\t" + END, "Return to the view and select the last field")
        on_screen(session, "00000096 Characteristics", "The last field row was not shown")
        session.send(b"\r", "Go to the field bytes")
        on_screen(session, "00000096\u2502", "Enter did not go to the field")
        # A row's command runs on its range after the view closes.
        session.send(b"\x1b[1;5H", "Return to the DOS header")
        session.send(extension_command_keys("mz-header.inspect"),
                     "Run the contributed header command again")
        on_screen(session, "00000000 e_magic", "The module view did not appear again")
        session.send(DOWN * 20, "Select the DOS program row")
        on_screen(session, "Enter shows the address in Decode", "The row did not name its command")
        session.send(b"\r", "Decode the DOS program after the view closes")
        on_screen(session, "0000000000000040  00  .", "The command did not show the program in Decode")
        session.expect_file(bytes(header), mtime_ns=mtime_ns)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # The folded section outlives the editor, until F8 in F6 Info removes it.
    kept = directory / "state/hiewbie/extensions/extension-mz-header.data"
    for action in ("Keep a folded section", "Restore it after a restart"):
        with PtySession(binary, pe_path, action, editor_environment=state) as session:
            close_magic_alert(session)
            session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
            session.send(bracketed_paste(str(directory / "mz-header.hxe").encode()) + b"\r",
                         "Load and verify the view example", expect_output=b"MZ and PE")
            session.send(b"\r", "Run the view example")
            if action == "Keep a folded section":
                on_screen(session, "- DOS header", "The section did not start unfolded")
                session.send(b" ", "Fold the DOS header section")
                on_screen(session, "+ DOS header", "Space did not fold the section")
                session.send(ESC, "Return to the catalog")
            else:
                on_screen(session, "+ DOS header", "The section did not start folded")
                if kept.read_bytes() != b"\x01\x01":
                    raise AssertionError("The editor stored other private data than the module gave it")
                session.send(ESC + F6, "Open Info for the view example")
                on_screen(session, "8Forget", "Info did not offer F8")
                session.send(F8, "Ask to forget the private data")
                on_screen(session, "Forget the saved decisions and data", "F8 did not ask first")
                if not kept.exists():
                    raise AssertionError("F8 removed the private data before Y")
                session.send(b"y", "Forget the private data")
                on_screen(session, "Removed the private data", "Y did not remove the private data")
                if kept.exists():
                    raise AssertionError("Y left the private data file")
                session.send(ESC, "Close Info")
            session.send(ESC, "Close the catalog")
            session.expect_file(bytes(header), mtime_ns=mtime_ns)
            session.send(ESC, "Exit from view", expect_exit=True)
            session.finish()

    # A module with input=document finds the directory at the end of an archive
    # and reads the next page when a key asks for it.
    archive = directory / "archive.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as output:
        for index in range(400):
            entry = zipfile.ZipInfo(f"entry-{index:03}.txt", (1980, 1, 1, 0, 0, 0))
            output.writestr(entry, b"x" * (1024 * 1024 if index == 0 else 64))
    archive_bytes = archive.read_bytes()
    with zipfile.ZipFile(archive) as entries:
        last = entries.getinfo("entry-399.txt").header_offset
    os.utime(archive, ns=(mtime_ns, mtime_ns))
    zip_example = Path(__file__).resolve().parents[1] / "examples/plugins/zip-entries"
    for file in ("zip-entries.hxe",):
        shutil.copyfile(zip_example / file, directory / file)
    with PtySession(binary, archive, "Wasm module that reads the whole document") as session:
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "zip-entries.hxe").encode()) + b"\r",
                     "Load and verify the document example", expect_output=b"ZIP entries")
        on_screen(session, "Analyze the whole file", "The catalog did not say what the module reads")
        session.send(ESC, "Finish one-time installation")
        session.send(extension_command_keys("zip-entries.browse"),
                     "Browse the archive through the contributed command")
        on_screen(session, "entry-000.txt", "The archive entries did not appear")
        on_screen(session, "of 400 entries; n and p change the page", "The page summary did not appear")
        session.send(b"n", "Read the next page")
        on_screen(session, "-400 of 400 entries", "The next page did not appear")
        session.send(END, "Select the last entry")
        on_screen(session, "entry-399.txt", "The last entry was not shown")
        session.send(b"\r", "Go to its local header")
        on_screen(session, f"{last:08X}\u2502", "Enter did not go to the local header")
        session.expect_file(archive_bytes, mtime_ns=mtime_ns)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # The header command opens the installed extension that names the format.
    readers = directory / "reader-config" / "hiewbie" / "extensions"
    readers.mkdir(parents=True)
    for file in ("zip-entries.hxe",):
        shutil.copyfile(zip_example / file, readers / file)
    with PtySession(binary, archive, "Wasm module opened by the header command",
                    editor_options=("--mode", "hex"),
                    editor_environment={"XDG_CONFIG_HOME": str(directory / "reader-config")}) as session:
        session.settle(require_output=False, output_marker=(0, b"Quit"))
        session.send(F8, "Open the header of an archive")
        on_screen(session, "entry-000.txt", "F8 did not open the extension for archives")
        session.send(F8, "Ask for the editor's own page")
        # A file without an executable header opens HIEW's MZ window (FK-19).
        on_screen(session, " at 00000000 ", "F8 did not return to the editor's own page")
        session.send(ESC, "Close the page")
        session.send(F8, "Open the archive again")
        on_screen(session, "entry-000.txt", "The second F8 did not open the extension")
        session.send(ESC, "Return to the view without the catalog")
        session.expect_file(archive_bytes, mtime_ns=mtime_ns)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # A module can give each finding a color.
    image = directory / "pixel.png"
    image_bytes = bytes.fromhex(
        "89504e470d0a1a0a0000000d49484452000000010000000108000000003a7e9b55"
        "0000000a49444154789c6368000000820081000000000000000049454e44ae426082")
    image.write_bytes(image_bytes)
    os.utime(image, ns=(mtime_ns, mtime_ns))
    png_example = Path(__file__).resolve().parents[1] / "examples/plugins/png-chunks"
    for file in ("png-chunks.hxe",):
        shutil.copyfile(png_example / file, readers / file)
    with PtySession(binary, image, "Wasm module that colors fields",
                    editor_options=("--mode", "hex"),
                    editor_environment={"XDG_CONFIG_HOME": str(directory / "reader-config")}) as session:
        session.settle(require_output=False, output_marker=(0, b"Quit"))
        session.send(F8, "Open the chunks of the image")
        on_screen(session, "3 chunks; 1 wrong CRC", "F8 did not list the chunks")
        session.send(F3, "Color the fields in the view")
        on_screen(session, "Marked 9 findings", "F3 did not mark the fields")
        # The screen model has no styles. Light cyan is 96 in the 16-color
        # palette and color 14 in the larger one.
        start = len(session.output)
        session.send(ESC, "Return to the view")
        deadline = min(session.deadline, time.monotonic() + ACTION_SECONDS)
        colored = re.compile(rb"\x1b\[(?:[0-9;]*;)?(?:96|38;5;14)(?:;[0-9;]*)?m")
        while not colored.search(session.output, start):
            if time.monotonic() >= deadline:
                session.fail("The view did not show a type in its color")
            session.read_available(0.025)
        session.expect_file(image_bytes, mtime_ns=mtime_ns)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # An extension that follows the cursor marks copies of the bytes there
    # after each move, without a key of its own.
    repeated = directory / "repeated.bin"
    repeated_bytes = bytearray(0x80)
    for offset, value in ((0x00, b"ABCD"), (0x18, b"WXYZ"), (0x24, b"ABCD"), (0x40, b"WXYZ")):
        repeated_bytes[offset:offset + 4] = value
    repeated.write_bytes(repeated_bytes)
    os.utime(repeated, ns=(mtime_ns, mtime_ns))
    same_example = Path(__file__).resolve().parents[1] / "examples/plugins/same-bytes"
    for file in ("same-bytes.hxe",):
        shutil.copyfile(same_example / file, directory / file)
    with PtySession(binary, repeated, "Wasm module that follows the cursor") as session:
        session.send(F4 + F2, "Open Hex")
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "same-bytes.hxe").encode()) + b"\r",
                     "Load and verify the following example")
        # The renderer rewrites only changed cells, so read the screen.
        on_screen(session, "•  Same bytes nearby", "The following example did not load")
        session.send(F3, "Follow the cursor")
        on_screen(session, "Same bytes nearby follows the cursor", "The catalog did not confirm following")
        # The screen model has no styles, so look for the underline itself.
        session.send(ESC, "Close the catalog and mark the copy at 24", expect_output=b"\x1b[4m")
        session.send(F5 + b"18\r", "Mark the copy of the other value", expect_output=b"\x1b[4m")
        session.send(F11, "Open the catalog again")
        on_screen(session, "Same bytes nearby", "The followed extension left the catalog")
        session.send(DOWN + DOWN, "Select the followed extension")
        on_screen(session, "follows the cursor", "The catalog did not show the state")
        session.send(F3, "Stop following")
        on_screen(session, "no longer follows the cursor", "F3 did not stop following")
        session.send(ESC, "Close the catalog")
        session.expect_file(bytes(repeated_bytes), mtime_ns=mtime_ns)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # What a module derives goes only to the new file the user names.
    output_example = Path(__file__).resolve().parents[1] / "examples/plugins/copy-as-c"
    for file in ("copy-as-c.hxe",):
        shutil.copyfile(output_example / file, directory / file)
    header_path = directory / "block.h"
    with PtySession(binary, path, "Wasm module output, refused and saved") as session:
        session.send(F5 + b"0F\r*" + F5 + b"10\r*", "Mark bytes 0Fh and 10h")
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "copy-as-c.hxe").encode()) + b"\r",
                     "Load and verify the output example", expect_output=b"C array")
        session.send(b"\r", "Run the output example on the marked block")
        on_screen(session, "Output: 96 bytes of text", "The results did not offer the output")
        session.send(F2, "Ask for the output path")
        on_screen(session, "A new file with 96 bytes of text", "The output prompt did not open")
        session.send(bracketed_paste(str(path).encode()) + b"\r", "Try to replace the open document")
        on_screen(session, "this path is the open document", "The open document was not refused")
        session.send(ESC + F2 + bracketed_paste(str(header_path).encode()) + b"\r", "Save the output")
        on_screen(session, "Saved 96 bytes to", "The output was not saved")
        derived = header_path.read_text(encoding="ascii")
        if not derived.endswith(f"data[2] = {{\n    0x{source[0x0F]:02x}, 0x{source[0x10]:02x},\n}};\n"):
            raise AssertionError(f"The module output is wrong: {derived!r}")
        session.send(F2 + bracketed_paste(str(header_path).encode()) + b"\r", "Try to replace the saved output")
        on_screen(session, "the file exists; choose a new path", "The existing file was not refused")
        if header_path.read_text(encoding="ascii") != derived:
            raise AssertionError("A refused save changed the existing file")
        session.send(F2, "Add the output to the end of the file")
        on_screen(session, "Appended 96 bytes to", "The output was not appended")
        if header_path.read_text(encoding="ascii") != derived * 2:
            raise AssertionError("The appended output is wrong")
        session.send(ESC + ESC, "Return to the view")
        session.expect_file(bytes(source), mtime_ns=mtime_ns)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # A module that declares arguments runs only after the user entered them.
    values_example = Path(__file__).resolve().parents[1] / "examples/plugins/dwords-in-range"
    for file in ("dwords-in-range.hxe",):
        shutil.copyfile(values_example / file, directory / file)
    addresses = directory / "addresses.bin"
    address_bytes = bytes(8) + struct.pack("<I", 0x401000) + bytes(4) + struct.pack("<I", 0x402000)
    addresses.write_bytes(address_bytes)
    addresses_mtime = addresses.stat().st_mtime_ns
    with PtySession(binary, addresses, "Wasm module with entered values") as session:
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "dwords-in-range.hxe").encode()) + b"\r",
                     "Load and verify the example with values")
        on_screen(session, "has values", "The example with values did not load")
        session.send(ESC, "Finish one-time installation")
        session.send(extension_command_keys("dwords-in-range.find"),
                     "Open the form through the contributed command")
        on_screen(session, "Dwords in a range needs values", "The form did not open")
        on_screen(session, "40FFFF", "The form did not start with the manifest defaults")
        session.send(b"401000\t" + bracketed_paste(b"4Z1FFF") + b"\r", "Try a value that is not a number")
        on_screen(session, "Highest value: enter hex, or decimal with t", "The wrong value was not refused")
        session.send(b"\x7f" * 6 + b"401FFF\r", "Correct the value and run the module")
        on_screen(session, "1 dwords in the range", "The module did not use the entered values")
        on_screen(session, "dword 00401000", "The finding is missing")
        session.send(ESC, "Close the command results and return to the view")
        session.send(extension_command_keys("dwords-in-range.find"),
                     "Open the contributed command again")
        on_screen(session, "401FFF", "The form forgot the last values")
        session.send(ESC, "Cancel the contributed command form")
        session.expect_file(address_bytes, mtime_ns=addresses_mtime)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # A choice changes with the arrows.
    choice_example = Path(__file__).resolve().parents[1] / "examples/plugins/block-sum"
    for file in ("block-sum.hxe",):
        shutil.copyfile(choice_example / file, directory / file)
    with PtySession(binary, addresses, "Wasm module with a choice") as session:
        session.send(b"*" + RIGHT * 3 + b"*", "Mark a block")
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "block-sum.hxe").encode()) + b"\r",
                     "Load and verify the example with a choice")
        on_screen(session, "Checksum of the block", "The example with a choice did not load")
        session.send(b"\r", "Open the form")
        on_screen(session, "< CRC-32 >", "The form did not start with the first choice")
        session.send(RIGHT * 3, "Choose the fourth value")
        on_screen(session, "< Sum of bytes >", "The arrows did not change the choice")
        session.send(b"\x1bOP", "Open Help over the form")
        on_screen(session, "Computes one checksum of the marked block.", "F1 did not show the help of the module")
        session.send(ESC, "Return to the form")
        session.send(b"\r", "Run the module with the choice")
        on_screen(session, "Sum of bytes: 00000000", "The module did not get the choice")
        session.send(ESC, "Return to the catalog")
        session.send(ESC, "Return to the view")
        session.expect_file(address_bytes, mtime_ns=addresses_mtime)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # One module calls the service of another one.
    for name in ("base64-text", "base64-decoder"):
        service_example = Path(__file__).resolve().parents[1] / "examples/plugins" / name
        for file in (f"{name}.hxe",):
            shutil.copyfile(service_example / file, directory / file)
    encoded = directory / "encoded.bin"
    encoded.write_bytes(b"\0aHR0cDovL2V4YW1wbGUuY29tLw==\0")
    with PtySession(binary, encoded, "Wasm module with a service of another module") as session:
        for name, marker in (("base64-decoder", "Serves other extensions"),
                             ("base64-text", "uses a service")):
            session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
            session.send(bracketed_paste(str(directory / f"{name}.hxe").encode()) + b"\r",
                         f"Load {name}")
            on_screen(session, marker, f"{name} did not load")
            if name == "base64-decoder":
                session.send(ESC, "Close the catalog")
        session.send(ESC, "Finish one-time installation")
        session.send(extension_command_keys("base64-text.inspect"),
                     "Find base64 through the contributed command")
        on_screen(session, "http://example.com/", "The decoded text did not appear")
        session.send(ESC, "Return to the view")
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # A long run says how far it is, and Escape still ends it.
    entropy_example = Path(__file__).resolve().parents[1] / "examples/plugins/entropy-map"
    for file in ("entropy-map.hxe",):
        shutil.copyfile(entropy_example / file, directory / file)
    huge = directory / "huge.bin"
    with huge.open("wb") as file:
        file.truncate(1 << 32)
    with PtySession(binary, huge, "Wasm module with a long run") as session:
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "entropy-map.hxe").encode()) + b"\r",
                     "Load and verify the entropy example")
        on_screen(session, "can take minutes", "The catalog does not name the long run")
        # The screen does not get quiet: the progress changes all the time.
        session.send(b"\r", "Start reading 4 GiB", wait_for_quiet=False)
        on_screen(session, " of 4096 MiB", "The module's progress did not appear")
        session.send(ESC, "Cancel the long run")
        on_screen(session, "Extension canceled; the document is unchanged",
                  "Escape did not end the long run")
        session.send(ESC, "Close the catalog")
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()
    # The parts that are done appear while the run goes on, and stay after it.
    with huge.open("wb") as file:
        file.truncate(1 << 29)
    with PtySession(binary, huge, "Wasm module that shows results early", session_seconds=60) as session:
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "entropy-map.hxe").encode()) + b"\r",
                     "Load the entropy example for a shorter run")
        on_screen(session, "can take minutes", "The catalog does not name the long run")
        session.send(b"\r", "Start reading 512 MiB", wait_for_quiet=False)
        on_screen(session, "Esc stops and keeps these results", "No part appeared early", 20)
        on_screen(session, "00400000 00400000 ....", "The second part did not appear early", 20)
        session.send(ESC, "Stop the run")
        screen = session.wait_for_screen("Not complete", "the stopped run has no results")
        if not screen.contains("00400000 00400000 ...."):
            session.fail("a stopped run lost the parts that were done")
        session.send(DOWN + b"\r", "Go to the second part")
        on_screen(session, "00400000│", "The row of a stopped run did not go to its part")
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()
    huge.unlink()
    with PtySession(binary, addresses, "Wasm module that reads the whole file") as session:
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "entropy-map.hxe").encode()) + b"\r",
                     "Load the entropy example again")
        on_screen(session, "can take minutes", "The catalog does not name the long run")
        session.send(b"\r", "Read a small file")
        on_screen(session, "parts have more than 7.50 bits per byte", "The map did not appear")
        session.send(ESC + ESC, "Return to the view")
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # A value can be a file. The module gets its content.
    list_example = Path(__file__).resolve().parents[1] / "examples/plugins/pattern-list"
    for file in ("pattern-list.hxe",):
        shutil.copyfile(list_example / file, directory / file)
    patterns = directory / "patterns.txt"
    patterns.write_text("low address: 00 10 40 ??\n", encoding="ascii")
    with PtySession(binary, addresses, "Wasm module with a file the user names") as session:
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "pattern-list.hxe").encode()) + b"\r",
                     "Load and verify the pattern example")
        on_screen(session, "has values", "The pattern example did not load")
        session.send(ESC, "Finish one-time installation")
        session.send(extension_command_keys("pattern-list.find"),
                     "Open the file argument through the contributed command")
        on_screen(session, "Enter the path of a file, at most 1 MiB", "The form does not ask for a path")
        session.send(bracketed_paste(str(directory).encode()) + b"\r", "Try a directory")
        on_screen(session, "Pattern file: ", "The directory was not refused")
        session.send(b"\x15" + bracketed_paste(str(patterns).encode()) + b"\r", "Name the file")
        on_screen(session, "1 matches of 1 patterns", "The module did not get the file")
        on_screen(session, "low address", "The finding has no name from the file")
        session.send(ESC, "Close the command results and return to the view")
        session.expect_file(address_bytes, mtime_ns=addresses_mtime)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # The user names the profile that describes a microcode ROM.
    microcode = Path(__file__).resolve().parents[1] / "plugins/microcode"
    profile = directory / "intel-8086.ucode.json"
    shutil.copyfile(microcode / "microcode.hxe", directory / "microcode.hxe")
    shutil.copyfile(microcode / "profiles/intel-8086.ucode.json", profile)
    rom = directory / "rom.bin"
    rom_bytes = bytes.fromhex("78 90 16 8F 88 0E")
    rom.write_bytes(rom_bytes)
    with PtySession(binary, rom, "Microcode plugin with a profile the user names") as session:
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "microcode.hxe").encode()) + b"\r",
                     "Load and verify the microcode plugin")
        on_screen(session, "can take minutes", "The microcode plugin did not load")
        session.send(b"\r", "Open the field of the profile")
        on_screen(session, "Enter the path of a file, at most 1 MiB", "The form does not ask for a profile")
        session.send(bracketed_paste(str(profile).encode()) + b"\r", "Name the profile")
        on_screen(session, "SIGMA -> tmpB | CY 8", "The first word was not decoded")
        on_screen(session, "M -> tmpC | UNC 15", "The second word was not decoded")
        session.send(DOWN * 3 + b"\r", "Go to the second word")
        on_screen(session, "00000003│", "The row did not go to its word")
        session.expect_file(rom_bytes)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # A larger file is read in parts.
    diff_example = Path(__file__).resolve().parents[1] / "examples/plugins/file-diff"
    for file in ("file-diff.hxe",):
        shutil.copyfile(diff_example / file, directory / file)
    other = directory / "other.bin"
    other.write_bytes(address_bytes[:4] + bytes([address_bytes[4] ^ 0xff]) + address_bytes[5:]
                      + bytes(2 * 1024 * 1024))
    with PtySession(binary, addresses, "Wasm module that compares with a large file") as session:
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "file-diff.hxe").encode()) + b"\r",
                     "Load and verify the comparison example")
        on_screen(session, "has values", "The comparison example did not load")
        session.send(ESC, "Finish one-time installation")
        session.send(extension_command_keys("file-diff.compare"),
                     "Open the comparison through the contributed command")
        on_screen(session, "Enter the path of a file, at most 64 MiB", "The form does not name the limit")
        session.send(bracketed_paste(str(other).encode()) + b"\r", "Name the file")
        on_screen(session, "1 difference; the other file has 2097152 more bytes",
                  "The module did not compare the files")
        session.send(ESC, "Return to the view")
        session.expect_file(address_bytes, mtime_ns=addresses_mtime)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # A map fits the window, and each of its characters goes to its own bytes.
    map_example = Path(__file__).resolve().parents[1] / "examples/plugins/byte-map"
    for file in ("byte-map.hxe",):
        shutil.copyfile(map_example / file, directory / file)
    mapped = directory / "mapped.bin"
    # Two bytes in each of the 61 x 17 characters that an 80 x 25 window shows.
    mapped_bytes = bytes(61 * 17) + b"\xff" * (61 * 17)
    mapped.write_bytes(mapped_bytes)
    with PtySession(binary, mapped, "Wasm module that draws a map of the window",
                    editor_options=("--mode", "hex")) as session:
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "byte-map.hxe").encode()) + b"\r",
                     "Load and verify the map example")
        on_screen(session, "fits the window", "The catalog does not say that the view fits the window")
        session.send(b"\r", "Run the module")
        on_screen(session, "000007A0 " + "f" * 61 + " ", "The map does not fill 17 rows of 61 characters")
        on_screen(session, "2 bytes in a character", "The map did not divide the file")
        # The editor draws the whole screen after a resize.
        start = len(session.output)
        session.resize(100, 34)
        wide = on_screen(session, "1 byte in a character", "The module did not draw the map again",
                         size=(100, 34), start=start)
        rows = [line for line in wide if re.search(r" [.f]{81} ", line)]
        if len(rows) != 25:
            session.fail(f"The wide map has {len(rows)} full rows")
        start = len(session.output)

        def shows(marker: str, message: str) -> list[str]:
            return on_screen(session, marker, message, start=start)

        session.resize(WIDTH, HEIGHT)
        shows("2 bytes in a character", "The map did not return to its first size")
        session.send(DOWN + RIGHT + RIGHT, "Select the third character of the second row")
        shows("0000007E .", "The selected character does not show its address")
        session.send(b"+", "Enlarge the map there")
        shows("1 byte in a character", "The module did not enlarge the map")
        session.send(b"0", "Show the whole file")
        shows("2 bytes in a character", "The module did not show the whole file")
        rows = shows("0000007E .", "The selected place did not stay")
        line = next(index for index, row in enumerate(rows) if "0000007E ." in row)
        column = rows[line].index("0000007E .") + 9
        # SGR mouse reports count from 1. The fifth character of the row.
        click = f"\x1b[<0;{column + 5};{line + 1}M\x1b[<0;{column + 5};{line + 1}m".encode()
        session.send(click, "Click another character")
        shows("00000082 .", "A click did not select the character")
        session.send(click + click, "Go to it with a double click")
        shows("00000082│", "A double click did not go to the bytes of the character")
        session.expect_file(mapped_bytes)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # A module that declares reads=names gets the names of the open document.
    names_example = Path(__file__).resolve().parents[1] / "examples/plugins/names-to-header"
    for file in ("names-to-header.hxe",):
        shutil.copyfile(names_example / file, directory / file)
    names_path = directory / "names.h"
    with PtySession(binary, addresses, "Wasm module that reads the names",
                    editor_options=("--mode", "hex")) as session:
        session.settle(require_output=False, output_marker=(0, b"Quit"))
        session.send(F5 + b"8\r", "Go to the first address")
        session.send(b"\x1b[24;2~", "Open the name field")
        session.send(b"lookup table\r", "Name the byte")
        on_screen(session, "lookup table", "The name did not appear")
        save_state(session, "Save the name in the sidecar")
        on_screen(session, "Annotation sidecar saved", "Ctrl+F10 did not save the name")
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "names-to-header.hxe").encode()) + b"\r",
                     "Load and verify the names example")
        on_screen(session, "reads names, has output", "The catalog does not say that the module reads names")
        session.send(ESC, "Finish one-time installation")
        session.send(extension_command_keys("names-to-header.export"),
                     "Export the names through the contributed command")
        on_screen(session, "1 name as a C header", "The module did not get the name")
        session.send(F2 + bracketed_paste(str(names_path).encode()) + b"\r", "Save the header")
        on_screen(session, "Saved ", "The header was not saved")
        saved_names = names_path.read_text(encoding="ascii")
        if not saved_names.endswith("*/\n#define lookup_table 0x8 /* file offset */\n"):
            raise AssertionError(f"The header is wrong: {saved_names!r}")
        session.send(ESC, "Close the results")
        session.expect_file(address_bytes, mtime_ns=addresses_mtime)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # A module that declares reads=image gets the sections of an executable.
    section_example = Path(__file__).resolve().parents[1] / "examples/plugins/section-entropy"
    for file in ("section-entropy.hxe",):
        shutil.copyfile(section_example / file, directory / file)
    program = directory / "sections.exe"
    program_bytes = pe_goto_alignment_fixture(pe32_plus=True)
    program.write_bytes(program_bytes)
    program_mtime = program.stat().st_mtime_ns
    with PtySession(binary, program, "Wasm module that reads the sections",
                    editor_options=("--mode", "hex")) as session:
        session.send(b"\x1b[1;3P", "Display physical file offsets")
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "section-entropy.hxe").encode()) + b"\r",
                     "Load and verify the section example")
        on_screen(session, "reads sections", "The catalog does not say that the module reads sections")
        session.send(ESC, "Finish one-time installation")
        session.send(extension_command_keys("section-entropy.analyze"),
                     "Analyze the sections through the contributed command")
        on_screen(session, "bits per byte in sections.exe", "The module did not get the file name")
        session.send(DOWN + b"\r", "Go to the second section")
        on_screen(session, "00000A00│", "The row did not go to the section")
        session.expect_file(program_bytes, mtime_ns=program_mtime)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # A module can suggest names. F4 keeps them, and the sidecar saves them.
    nm_example = Path(__file__).resolve().parents[1] / "examples/plugins/nm-names"
    for file in ("nm-names.hxe",):
        shutil.copyfile(nm_example / file, directory / file)
    symbols = directory / "symbols.txt"
    symbols.write_text("0000000140001010 T run_once\n0000000140002004 D lookup\n                 U exit\n",
                       encoding="ascii")
    with PtySession(binary, program, "Wasm module that suggests names",
                    editor_options=("--mode", "hex")) as session:
        session.send(b"\x1b[1;3P", "Display physical file offsets")
        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "nm-names.hxe").encode()) + b"\r",
                     "Load and verify the naming example")
        on_screen(session, "reads sections, has values", "The naming example did not load")
        session.send(ESC, "Finish one-time installation")
        session.send(extension_command_keys("nm-names.import"),
                     "Import names through the contributed command")
        on_screen(session, "Output of nm", "The form does not ask for the list")
        session.send(bracketed_paste(str(symbols).encode()) + b"\r", "Name the list")
        on_screen(session, "00000210     1  run_once · name", "The results do not list the name")
        session.send(F4, "Keep the names")
        on_screen(session, "Added 2 names", "F4 did not keep the names")
        session.send(DOWN + b"\r", "Go to the second name")
        on_screen(session, "00000A04│", "The row did not go to the named byte")
        on_screen(session, "[nm-names] lookup", "The name did not appear at the cursor")
        save_state(session, "Save the names in the sidecar")
        on_screen(session, "Annotation sidecar saved", "Ctrl+F10 did not save the names")
        session.expect_file(program_bytes, mtime_ns=program_mtime)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()
    with PtySession(binary, program, "Names of a Wasm module after a restart") as session:
        session.send(b"\x1b[24~", "Open Names")
        on_screen(session, ".00000001`40001010  [nm-names] run_once", "Names did not list the kept name")
        session.send(ESC, "Close Names")
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # The first F11 loads the extension directory under the configuration
    # directory, in file-name order, and lists manifests that failed.
    installed = directory / "config" / "hiewbie" / "extensions"
    installed.mkdir(parents=True)
    for file in ("int3-runs.hxe",):
        shutil.copyfile(example / file, installed / file)
    (installed / "zz-broken.hxe").write_text("not a manifest\n", encoding="ascii")
    with PtySession(binary, path, "Extension directory discovery, unload, and rescan",
                    editor_environment={"XDG_CONFIG_HOME": str(directory / "config")}) as session:
        session.send(F11, "Open the catalog and load the extension directory")
        on_screen(session, "1 hidden; F5 shows it", "The catalog did not count the failed manifest")
        session.send(F5, "Show what is not loaded, as HIEW's Hidden")
        on_screen(session, "zz-broken.hxe (not loaded)", "The failed manifest was not listed")
        session.send(DOWN + DOWN, "Select the installed analysis")
        on_screen(session, "Analyze up to 64 KiB from the cursor · v1.0.0",
                  "The installed analysis did not show its version")
        session.send(b"\r", "Run the installed analysis")
        on_screen(session, "2 int3 runs of 4 or more bytes", "The installed analysis did not run")
        session.send(ESC, "Return to the catalog")
        session.send(F9, "Unload the installed analysis")
        on_screen(session, "Unloaded Int3 padding runs; F10 loads it again", "The analysis did not unload")
        session.send(F10, "Load the same file again")
        on_screen(session, "Loaded Int3 padding runs", "F10 did not load the analysis again")
        session.send(F9, "Unload the installed analysis again")
        session.send(F4, "Rescan the extension directory")
        on_screen(session, "Rescanned: 1 loaded, 1 not loaded", "The rescan did not reload the directory")
        session.send(ESC, "Close the catalog")
        session.expect_file(bytes(source), mtime_ns=mtime_ns)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # An edit extension proposes bytes; nothing changes until the user
    # confirms, and the confirmed bytes stay pending until F9.
    edit_example = Path(__file__).resolve().parents[1] / "examples/plugins/int3-to-nop"
    for file in ("int3-to-nop.hxe",):
        shutil.copyfile(edit_example / file, directory / file)
    expected = bytearray(source)
    expected[0x10:0x14] = b"\x90" * 4
    expected[0x38:0x40] = b"\x90" * 8
    with PtySession(binary, path, "Wasm edit proposal, consent, and save") as session:
        session.send(F5 + b"8\r*" + F5 + b"3F\r*", "Mark bytes 8 to 3Fh")
        session.send(F11 + F2, "Open the manifest path", expect_output=b"Path:")
        session.send(bracketed_paste(str(directory / "int3-to-nop.hxe").encode()) + b"\r",
                     "Load the edit example", expect_output=b"NOP")
        session.send(ESC, "Finish one-time installation")
        session.send(extension_command_keys("int3-to-nop.replace"),
                     "Run the contributed transform on the marked block")
        on_screen(session, "Int3 padding to NOP proposes changes", "The proposal was not shown")
        on_screen(session, "12 bytes in 2 ranges, 00000010-0000003F", "The proposal summary is wrong")
        session.send(ESC, "Discard the proposal")
        on_screen(session, "Changes discarded; the document is unchanged",
                  "Discarding did not keep the findings")
        session.expect_file(bytes(source), mtime_ns=mtime_ns)
        session.send(ESC, "Close the findings and return to the editor")
        session.send(extension_command_keys("int3-to-nop.replace"),
                     "Run the contributed transform again")
        on_screen(session, "Apply the changes", "The second proposal was not shown")
        session.send(b"\r", "Apply the proposal")
        on_screen(session, "Staged 12 changed bytes", "The proposal was not staged")
        session.expect_file(bytes(source), mtime_ns=mtime_ns)
        session.send(F9, "Save the staged bytes", commit_path=path)
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()

    # With capability=resize the proposal can change the length of the file.
    hex_path = directory / "hex.txt"
    hex_path.write_bytes(b"4D 5A 90 00 tail")
    hex_example = Path(__file__).resolve().parents[1] / "examples/plugins/hex-to-bytes"
    with PtySession(binary, hex_path, "Wasm proposal that shortens the file") as session:
        session.send(F4 + F2 + F5 + b"0\r*" + F5 + b"A\r*", "Mark the text in Hex")
        session.send(F11 + F2, "Open the manifest path", expect_output=b"Path:")
        session.send(bracketed_paste(str(hex_example / "hex-to-bytes.hxe").encode()) + b"\r",
                     "Load the resize example")
        on_screen(session, "proposes edits, can resize", "The catalog did not name the capability")
        session.send(ESC, "Finish one-time installation")
        session.send(extension_command_keys("hex-to-bytes.decode"),
                     "Run the contributed decoder on the marked block")
        on_screen(session, "-11 +4 bytes in 1 range, 00000000-0000000A", "The proposal summary is wrong")
        on_screen(session, "The file gets 7 bytes shorter; what follows moves",
                  "The review did not say that bytes move")
        session.send(b"\r", "Apply the proposal")
        on_screen(session, "Staged -11 +4 bytes", "The proposal was not staged")
        session.send(F9, "Save the shorter file", commit_path=hex_path)
        session.expect_file(b"MZ\x90\x00 tail")
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()


def block_fill(binary: Path, directory: Path, *, record: bool) -> list[list]:
    from terminal_screen import TerminalScreen

    path, mtime_ns = fixture(directory)
    alt_f2 = b"\x1b[1;3Q"
    with PtySession(binary, path, "repeat a pattern over the marked block", record=record) as session:
        screen = TerminalScreen(WIDTH, HEIGHT)
        consumed = 0

        def draft_caret(text: str) -> tuple[int, int]:
            nonlocal consumed
            screen.feed(session.output[consumed:])
            consumed = len(session.output)
            row, column = screen.cursor()
            if text not in screen.lines()[row]:
                session.fail(f"the active caret is not in the field displaying {text!r}")
            return row, column

        session.send(F5 + b"4\r", "Goto offset 4")
        session.send(b"*" + LEFT * 2 + b"*", "Mark offsets 2–4 in reverse")
        session.send(alt_f2, "Open FilBlk", expect_output=b"Hex:")
        session.send(b"00", "Draft a Hex pattern")
        initial_caret = draft_caret("Hex: 00")
        session.send(PAGE_DOWN, "Open the initially empty pattern history", expect_output=b"History")
        session.send(bracketed_paste(b"FF"), "Keep the draft while empty history owns input", require_output=False)
        session.send(ESC, "Return to the first Hex draft")
        if draft_caret("Hex: 00") != initial_caret:
            session.fail("canceling empty pattern history moved the draft caret")
        session.send(PAGE_DOWN + b"\r", "Select the empty history without applying a fill")
        draft_caret("Hex:")
        if screen.contains("Hex: 00"):
            session.fail("accepting empty history did not clear the pattern draft")
        session.send(ESC, "Cancel the draft")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)

        session.send(alt_f2, "Open FilBlk again", expect_output=b"Hex:")
        session.send(F1, "Open Fill Help", expect_output=b"[Fill block]")
        session.send(DOWN + b" ", "Run the assembler from Help", expect_output=b"CodeSize: 16")
        session.send(b"\x1b[200~NP\x1b[201~", "Paste the nested assembly draft")
        session.send(LEFT + b"\x1b[2~O\r", "Insert the missing letter and append one NOP")
        session.send(b"stcZZ" + LEFT * 2, "Place the caret inside a new assembly draft")
        caret = draft_caret("stcZZ")
        session.send(b"\x1bx", "Trim the assembly draft with Alt+X")
        if draft_caret("stc") != caret or screen.contains("stcZZ"):
            session.fail("trimming assembly did not keep its caret at the end of the retained source")
        for rejected, error in ((b"nop\r" + F9, b"control"), ("é".encode(), b"ASCII"),
                                (b"n" * 257, b"limit")):
            session.send(bracketed_paste(rejected), "Reject unsafe input in the active assembler", expect_output=error)
            if draft_caret("stc") != caret:
                session.fail("rejecting assembly paste moved the caret")
        session.send(F1, "Open nested field Help", expect_output=b"[Fill assembler]")
        session.send(bracketed_paste(b"\r" + F9), "Ignore pasted commands while Help owns input", require_output=False)
        session.send(ESC, "Return to the nested assembly draft")
        if draft_caret("stc") != caret:
            session.fail("closing assembly Help moved the caret")
        session.send(PAGE_DOWN, "Open nested assembly history", expect_output=b"History")
        session.send(ESC, "Cancel history and keep the assembly draft")
        if draft_caret("stc") != caret:
            session.fail("canceling assembly history moved the caret")
        session.send(PAGE_DOWN + b"\r", "Recall the previously assembled NOP without resubmitting")
        draft_caret("NOP")
        session.send(ESC, "Return from assembly to the fill form")
        session.send(bracketed_paste(b"AB"), "Paste byte AB into the Hex pattern")
        caret = draft_caret("90 AB")
        session.send(bracketed_paste(b"EF?"), "Reject malformed Hex paste atomically",
                     expect_output=b"'?' is not a hex digit")
        if draft_caret("90 AB") != caret or screen.contains("90 AB EF"):
            session.fail("invalid Hex paste changed the fill bytes or caret")
        session.send(b"\r", "Stage the repeated pattern")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(F9, "Commit the marked block", commit_path=path)
        expected = bytearray(FIXTURE_BYTES)
        expected[2:5] = b"\x90\xAB\x90"
        session.expect_file(bytes(expected))
        session.send(alt_f2, "Open Fill again with the accepted pattern", expect_output=b"Hex:")
        draft_caret("Hex: 90 AB")
        session.send(b"C8", "Replace the previous pattern by typing the first digit")
        draft_caret("Hex: C8")
        session.send(PAGE_DOWN + b"\r", "Recall the previously accepted bytes without filling")
        draft_caret("Hex: 90 AB")
        session.send(ESC, "Cancel the recalled pattern")
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()
        return sanitized_events(session.events, str(path.parent.resolve()))


def crypt_transform(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "crypt.bin"
    program_path = directory / "xor.cry"
    export_path = directory / "output.bin"
    original = bytes(range(16))
    transformed = bytes([0, 1, 0x57, 0x56, 0x51, 0x50, *range(6, 16)])
    program = b"XOR AL,55\nLOOP 1"
    alt_f3 = b"\x1b[1;3R"
    control_f7 = b"\x1b[18;5~"
    path.write_bytes(original)

    with PtySession(binary, path, "Crypt block cancel, preview, apply, undo, and commit") as session:
        def reject_paste(data: bytes, error: str, retained: str) -> None:
            session.send(bracketed_paste(data), f"Reject Crypt paste with {error}")
            screen = TerminalScreen(WIDTH, HEIGHT)
            screen.feed(session.output)
            frame = "\n".join(screen.lines())
            if error not in frame or retained not in frame:
                session.fail("Crypt did not report the paste error and keep the original draft")

        session.send(F5 + b"2\r", "Goto 2")
        session.send(b"*" + RIGHT * 3 + b"*", "Mark offsets 2 through 5")
        session.send(alt_f3, "Open CryBlk with the marked range", expect_output=b"Byte/Forward")
        session.send(bracketed_paste(program.replace(b"\n", b"\r\n")),
                     "Paste the two-line Crypt program with CRLF", expect_output=b"LOOP")
        reject_paste(b"XOR AL,00\r" + F9, "control character", "LOOP 1")
        session.send(b"\r", "Open the instruction field on the empty line")
        reject_paste(b"XOR AL,00\nLOOP 1", "one Crypt instruction", "LOOP 1")
        session.send(ESC, "Close the instruction field")
        session.expect_file(original)
        session.send(CTRL_G, "Open Crypt program Help without a function key", expect_output=b"[Crypt program]")
        session.send(bracketed_paste(b"XOR AL,00\r" + F9), "Keep the program while Help owns input", require_output=False)
        session.send(DOWN * 6 + b" ", "Choose Store with arrows and Space", expect_output=b"Store Crypt program")
        session.send(os.fsencode(program_path) + b"\r", "Save program to a new file", expect_output=b"stored")
        if program_path.read_bytes() != b"[HiewCrypt 7.40]\r\n.Byte\r\n.Forward\r\nXOR AL,55\r\nLOOP 1\r\n":
            session.fail("Crypt program did not round-trip the original file format")
        session.send(F1, "Reopen Crypt program Help", expect_output=b"[Crypt program]")
        session.send(DOWN * 5 + b" ", "Choose Exit with arrows and Space")
        session.wait_for_screen("+0000  57 56", "Exit showed no preview")
        session.expect_file(original)
        session.send(ESC, "Cancel preview and return to the program", expect_output=b"LOOP")
        session.expect_file(original)
        session.send(F7, "Rerun the same preview")
        session.wait_for_screen("+0000  57 56", "F7 showed no preview")
        session.send(b"\r", "Explicitly apply the entire output as pending data")
        session.expect_file(original)
        session.send(b"\x1a", "Undo one Crypt transaction")
        session.expect_file(original)
        session.send(b"\x19", "Redo one Crypt transaction")
        session.send(F9, "Persist transformed bytes", commit_path=path)
        session.expect_file(transformed)
        session.send(ESC, "Exit after the save", expect_exit=True)
        session.finish()

    with PtySession(binary, path, "Crypt edit settings and load after reopen") as session:
        session.send(F3, "Enter Hex edit")
        session.send(control_f7, "Open CrySet", expect_output=b"Byte/Forward")
        session.send(F10, "Choose Load", expect_output=b"Load Crypt program")
        session.send(os.fsencode(program_path) + b"\r", "Load the stored program", expect_output=b"LOOP")

        def expect_window(text: str, register: str, failure: str) -> None:
            screen = TerminalScreen(WIDTH, HEIGHT)
            screen.feed(session.output)
            frame = "\n".join(screen.lines())
            if text not in frame or register not in frame:
                session.fail(failure)

        session.send(F11, "Trace one instruction on the registers")
        expect_window("  2→LOOP 1", "rax=00000000`00000055", "Trace did not run XOR AL,55 and move the start line")
        session.send(b"-", "Move the start line back with Minus")
        expect_window("  1→XOR AL,55", "rax=00000000`00000055", "Minus did not move the start line")
        session.expect_file(transformed)
        session.send(F7, "Exit and retain the loaded settings")
        session.send(F7, "Invoke Crypt and preview the value at the cursor", expect_output=b"+0000")
        session.send(ESC, "Discard the preview")
        session.send(ESC, "Close the Crypt draft")
        session.send(ESC, "Leave editing")
        session.expect_file(transformed)
        session.send(ESC, "Exit the reopened document", expect_exit=True)
        session.finish()

    with PtySession(binary, path, "read-only Crypt export", read_only=True) as session:
        session.send(F5 + b"2\r", "Goto 2")
        session.send(b"*" + RIGHT * 3 + b"*", "Mark the transformed bytes")
        session.send(alt_f3, "Open read-only CryBlk", expect_output=b"Byte/Forward")
        session.send(bracketed_paste(program) + F7, "Preview the inverse")
        session.wait_for_screen("+0000  02 03", "the read-only file has no preview")
        session.send(b"\r", "Refuse to apply to the read-only source", expect_output=b"read-only")
        session.send(F1, "Open Crypt preview Help", expect_output=b"[Crypt preview]")
        session.send(b" ", "Choose Export without a function key", expect_output=b"Export Crypt preview")
        session.send(os.fsencode(path) + b"\r", "Refuse the source as output", expect_output=b"document")
        session.send(CTRL_U + os.fsencode(export_path) + b"\r", "Export only the preview bytes", commit_path=export_path)
        if export_path.read_bytes() != original[2:6]:
            session.fail("Crypt export contains unexpected bytes")
        session.expect_file(transformed)
        session.send(ESC, "Dismiss the preview")
        session.send(ESC, "Dismiss the draft")
        session.send(ESC, "Exit read-only view", expect_exit=True)
        session.finish()


def crypt_goerr(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "crypt-error.bin"
    original = bytes(range(16))
    path.write_bytes(original)

    with PtySession(binary, path, "Crypt error jumps to the physical program line") as session:
        session.send(RIGHT * 2 + b"*" + RIGHT * 3 + b"*", "Mark offsets 2 through 5")
        session.send(b"\x1b[1;3R", "Open CryBlk", expect_output=b"Byte/Forward")
        session.send(bracketed_paste(b"; note\nMOV BL,0\n\nDIV BL"), "Draft a runtime error")
        session.send(F7, "Detect division by zero", expect_output=b"Division")
        session.send(UP + UP, "Select a line before the problem")
        session.send(F1, "Open contextual program Help", expect_output=b"GoErr")
        session.send(DOWN * 4 + b" ", "Go to error using Help", expect_output=b"Division")
        session.send(b"\r", "Edit the failing instruction", expect_output=b"DIV BL")
        session.send(HOME + b";\r", "Comment out the failing instruction")
        session.send(ESC, "Close the instruction field")
        session.send(F7, "Preview the unchanged block", expect_output=b"Export")
        screen = TerminalScreen(WIDTH, HEIGHT)
        screen.feed(session.output)
        if not any("+0000  02 03 04 05" in line for line in screen.lines()):
            session.fail("Corrected Crypt program changed the preview bytes")
        session.expect_file(original)
        session.send(ESC, "Dismiss preview")
        session.send(ESC, "Close Crypt")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()


def block_transfer(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    path = directory / "copy.bin"
    original = b"ABCDEFGHIJKL"
    path.write_bytes(original)
    copy_key = b"\x1b[15;2~"
    move_key = b"\x1b[17;2~"
    with PtySession(binary, path, "overlap-safe copy and move", record=record) as session:
        session.send(F4 + F2, "Select Hex")
        session.send(RIGHT * 2 + b"*" + RIGHT * 2 + b"*" + LEFT, "Mark bytes 2 through 4, then position at 3")
        session.send(copy_key, "Confirm overlapping copy", expect_output=b"Copy and overwrite block")
        session.send(F1, "Open block transfer Help", expect_output=b"[Block transfer]")
        session.send(b"y\x02\r", "Dismiss Help without changing placement or staging", expect_output=b"Copy and overwrite block")
        session.send(b"n", "Cancel the first confirmation")
        session.expect_file(original)
        session.send(copy_key, "Open copy again with the same mark", expect_output=b"Copy and overwrite block")
        session.send(b"y", "Stage the copy")
        session.expect_file(original)
        session.send(b"\x1a", "Undo the whole copy")
        session.send(b"\x19", "Redo the whole copy")
        session.send(F9, "Save the copied bytes", commit_path=path)
        session.expect_file(b"ABCCDEGHIJKL")
        session.send(ESC, "Exit Hex view", expect_exit=True)
        session.finish()
        copy_events = sanitized_events(session.events, str(directory.resolve()))

    reopened = directory / "move.bin"
    reopened.write_bytes(original)
    with PtySession(binary, reopened, "insert a block after removing it", record=record) as session:
        session.send(F4 + F2, "Select Hex")
        session.send(RIGHT * 4 + b"*" + LEFT * 2 + b"*" + RIGHT * 6, "Mark in reverse and position at 8")
        session.send(b"\x1b[2~", "Choose insertion before opening the transfer")
        session.send(move_key, "Confirm the insertion move", expect_output=b"Move and insert block")
        session.send(b"y", "Stage one insertion move")
        session.expect_file(original)
        session.send(F9, "Save the moved bytes", commit_path=reopened)
        session.expect_file(b"ABFGHCDEIJKL")
        session.send(ESC, "Exit the moved file", expect_exit=True)
        session.finish()

    with PtySession(binary, reopened, "read the moved bytes after reopen", read_only=True) as session:
        session.send(F4 + F2, "Inspect the persisted bytes in Hex")
        # Startup analysis and the mode chooser can leave unchanged Hex cells
        # in earlier terminal-buffer frames. Force one complete redraw so this
        # assertion checks the current screen rather than an ANSI diff stream.
        session.expect_current_frame(
            b"46 47-48 43 44 45", "reopened Hex view did not display the saved move"
        )
        session.send(ESC, "Exit the reopened read-only view", expect_exit=True)
        session.finish()
    return copy_events


def decode_block_transfers(binary: Path, directory: Path) -> None:
    directory.mkdir()
    original = bytes.fromhex("90 91 92 93 94 95 96 97 6A 2A C3 90")
    source = original[2:5]
    cases = [
        ("copy", b"\x1b[15;2~", 3, "overwrite", original[:3] + source + original[6:]),
        ("move", b"\x1b[17;2~", 8, "insert", original[:2] + original[5:8] + source + original[8:]),
        ("no-op move", b"\x1b[17;2~", 3, "insert", None),
    ]
    for width, height in ((80, 25), (100, 30)):
        for action, transfer, offset, placement, expected in cases:
            path = directory / f"{action}-{width}.bin"
            path.write_bytes(original)
            mtime = path.stat().st_mtime_ns
            with PtySession(
                binary, path, f"Decode {action} at {width}x{height}",
                editor_options=("--mode", "decode", "--arch", "x86-64", "--raw"),
                session_seconds=35,
            ) as session:
                if (width, height) != (WIDTH, HEIGHT):
                    session.resize(width, height)
                session.send(F5 + b"4\r*", "Mark the higher instruction address")
                session.send(F5 + b"2\r*", "Fix a reversed inclusive range")
                session.send(F5 + f"{offset:X}\r".encode(), "Go to a checked instruction boundary")
                if placement == "insert":
                    session.send(b"\x1b[2~", "Choose insertion placement")
                verb = "Copy" if action == "copy" else "Move"
                prompt = f"{verb} and {placement} block".encode()
                session.send(transfer, "Open the Decode transfer confirmation", expect_output=prompt)
                session.send(F1, "Open the transfer Help", expect_output=b"[Block transfer]")
                session.send(ESC, "Close Help and keep placement", expect_output=prompt)
                session.send(b"n", "Cancel the transfer")
                session.expect_file(original, mtime_ns=mtime)
                session.send(transfer, "Retry the transfer with the same mark", expect_output=prompt)
                session.send(b"y", "Confirm the checked transfer")
                session.expect_file(original, mtime_ns=mtime)
                if expected is not None:
                    session.send(b"\x1a", "Undo one transfer")
                    session.send(b"\x19", "Redo one transfer")
                    session.expect_file(original, mtime_ns=mtime)
                    session.send(F9, "Persist the transfer", commit_path=path)
                    session.expect_file(expected)
                session.send(F10, "Exit the Decode view", expect_exit=True)
                session.finish()


def save_high_offset_block_transfers(
    binary: Path,
    directory: Path,
    *,
    session_seconds: int = 120,
    save_seconds: int = 90,
) -> list[dict[str, object]]:
    directory.mkdir()
    results: list[dict[str, object]] = []
    source = (1 << 32) - 4096
    block_size = 16 * 1024 * 1024
    destination = source + block_size + 8192
    tail = destination + block_size + 8192
    original_size = tail + 4096
    source_window = b"BLOCKSRC" + bytes(range(8, 256))
    chunk = source_window * 4096
    guards = {
        source - 16: b"before-source",
        source + block_size: b"after-source",
        destination - 16: b"before-target",
        destination: b"previous-target",
        tail: b"end-guard",
    }

    def check_file(session: PtySession, size: int, windows: dict[int, bytes]) -> None:
        if session.fixture.stat().st_size != size:
            session.fail(f"unexpected file length, expected {size:X}h")
        with session.fixture.open("rb") as file:
            for offset, expected in windows.items():
                file.seek(offset)
                if file.read(len(expected)) != expected:
                    session.fail(f"unexpected file bytes at {offset:X}h")

    for action, key, placement in [
        ("copy", b"\x1b[15;2~", "insert"),
        ("move", b"\x1b[17;2~", "overwrite"),
    ]:
        path = directory / f"sparse-{action}.bin"
        with path.open("wb") as file:
            for offset, guard in guards.items():
                file.seek(offset)
                file.write(guard)
            file.seek(source)
            for _ in range(block_size // len(chunk)):
                file.write(chunk)
            file.truncate(original_size)
        original = path.stat()
        if original.st_blocks * 512 > 4 * block_size:
            raise SmokeFailure("successful high-offset transfers require a sparse filesystem")

        moved_start = destination - block_size if action == "move" else destination
        if action == "copy":
            expected_size = original_size + block_size
            expected_windows = {
                source - 16: guards[source - 16],
                source: source_window,
                source + block_size: guards[source + block_size],
                destination - 16: guards[destination - 16],
                destination + block_size: guards[destination],
                tail + block_size: guards[tail],
            }
        else:
            expected_size = original_size - block_size
            expected_windows = {
                source - 16: guards[source - 16],
                source: guards[source + block_size],
                moved_start - 16: guards[destination - 16],
                tail - block_size: guards[tail],
            }

        def pending_length(session: PtySession, expected: int) -> None:
            # Insert placement lets Ctrl+End select logical EOF. A redraw
            # then exposes the exact offset without relying on an ANSI diff.
            session.send(b"\x1b[1;5F", "Go to the logical EOF", require_output=False)
            frame = len(session.output)
            session.resize(WIDTH + 1, HEIGHT)
            address = f"{expected >> 32:08X}`{expected & 0xFFFF_FFFF:08X}".encode()
            if address not in session.output[frame:]:
                session.fail(f"the logical EOF differs from {expected:X}h")
            session.resize(WIDTH, HEIGHT)

        started = time.monotonic()
        with PtySession(
            binary,
            path,
            f"save sparse block {action} across 4 GiB",
            session_seconds=session_seconds,
        ) as session:
            session.send(F5 + f"{source + block_size - 1:X}\r*".encode(), "Mark the last source byte")
            session.send(F5 + f"{source:X}\r*".encode(), "Fix the reversed inclusive source range")
            session.send(F5 + f"{destination:X}\r".encode(), "Select the raw destination offset")
            if placement == "insert":
                session.send(b"\x1b[2~", "Select insertion placement")
            session.send(key, f"Review sparse {action}", expect_output=f"{action.title()} and {placement} block".encode())
            session.send(b"y", f"Stage one {action}", expect_output=b"F9 saves | Esc discards")
            if placement == "overwrite":
                session.send(b"\x1b[2~", "Enable the logical EOF position in Hex edit")
            pending_length(session, expected_size)
            check_file(session, original_size, {**guards, source: source_window})
            session.send(b"\x1a", f"Undo the entire {action}")
            pending_length(session, original_size)
            session.send(b"\x19", f"Redo the entire {action}")
            pending_length(session, expected_size)
            check_file(session, original_size, {**guards, source: source_window})
            if path.stat().st_mtime_ns != original.st_mtime_ns:
                session.fail("the pending transaction touched the file before F9")
            session.send(
                F9,
                f"Save the {action}",
                commit_path=path,
                action_seconds=save_seconds,
            )
            session.send(F10, "Exit the editor after adoption", expect_exit=True)
            session.finish()

        with PtySession(
            binary, path, f"reopen sparse block {action}", read_only=True,
            editor_options=(f"/Oh={moved_start:X}",),
        ) as reopened:
            check_file(reopened, expected_size, expected_windows)
            if b"BLOCKSRC" not in reopened.output:
                reopened.fail(f"Hex did not display the block at {moved_start:X}h")
            with path.open("rb") as file:
                file.seek(moved_start)
                for _ in range(block_size // len(chunk)):
                    if file.read(len(chunk)) != chunk:
                        reopened.fail("the saved block differs from the original 16 MiB fixture")
            if path.stat().st_blocks * 512 > 5 * block_size:
                reopened.fail("sparse save materialized bytes outside the transfer")
            reopened.send(F10, "Exit the reopened read-only document", expect_exit=True)
            reopened.finish()
        elapsed = time.monotonic() - started
        print(f"PASS: one {action}, Undo/Redo, save, and reopen across 4 GiB ({elapsed:.3f}s)")
        saved = path.stat()
        results.append({
            "action": action,
            "elapsed_seconds": round(elapsed, 6),
            "logical_bytes_before": original_size,
            "logical_bytes_after": expected_size,
            "allocated_bytes_after": saved.st_blocks * 512,
            "block_bytes": block_size,
            "source_offset": source,
            "destination_offset": destination,
            "reopened_offset": moved_start,
        })
    return results


def cancel_large_block_edits(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "sparse-block.bin"
    length = (1 << 32) + 1
    destination = length + 16
    with path.open("wb") as fixture:
        fixture.write(b"AB")
        fixture.seek(destination)
        fixture.write(b"XY")
        fixture.truncate(destination + length)
    original = path.stat()
    if original.st_blocks * 512 >= original.st_size:
        print("SKIP: block cancellation requires a sparse filesystem")
        return

    operations = [
        ("fill", b"\x1b[1;3Q", b"Hex:", b"\r", b"Block fill canceled"),
        ("copy", b"\x1b[15;2~", b"Copy and overwrite block", b"y", b"Block transfer canceled"),
        ("move", b"\x1b[17;2~", b"Move and overwrite block", b"y", b"Block transfer canceled"),
    ]
    for name, key, prompt, confirm, canceled in operations:
        with PtySession(binary, path, f"cancel a sparse block {name} beyond 4 GiB") as session:
            session.send(F4 + F2, "Select Hex")
            session.send(b"*", "Mark the first source byte")
            session.send(F5 + f"{length - 1:X}\r".encode(), "Goto the last source byte")
            session.send(b"*", "Finish marking the sparse block")
            session.send(F5 + f"{destination:X}\r".encode(), "Goto the destination beyond 4 GiB")
            session.send(key, f"Open block {name}", expect_output=prompt)
            if name == "fill":
                session.send(b"5A", "Draft a replacement pattern")
            before = len(session.output)
            # Read the first progress frame without waiting for quiet output.
            if os.write(session.master, confirm) != len(confirm):
                session.fail("incomplete confirmation write to the PTY")
            deadline = min(session.deadline, time.monotonic() + ACTION_SECONDS)
            while session.output.find(b"Checking the block", before) < 0:
                if time.monotonic() >= deadline:
                    session.fail(f"block {name} did not show checked bytes before publication")
                session.read_available(0.025)
            started = time.monotonic()
            session.send(ESC, f"Cancel the active block {name}", expect_output=canceled)
            elapsed = time.monotonic() - started
            if elapsed > NATIVE_CANCEL_SECONDS:
                session.fail(f"block {name} cancellation took {elapsed:.3f}s on the sparse fixture")
            session.send(ESC, "Exit with no edit transaction", expect_exit=True)
            session.finish()
            current = path.stat()
            with path.open("rb") as fixture:
                source_bytes = fixture.read(2)
                fixture.seek(destination)
                destination_bytes = fixture.read(2)
            if (
                not os.path.samestat(original, current)
                or original.st_size != current.st_size
                or original.st_mtime_ns != current.st_mtime_ns
                or original.st_blocks != current.st_blocks
                or (source_bytes, destination_bytes) != (b"AB", b"XY")
            ):
                session.fail(f"canceled block {name} changed the source file")
        print(f"PASS: Escape cancels an active sparse block {name} beyond 4 GiB in {elapsed:.3f}s")


def block_import(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    destination = directory / "destination.bin"
    source = directory / "source.bin"
    destination.write_bytes(b"abcd")
    source.write_bytes(b"wXYZt")
    original_time = destination.stat().st_mtime_ns
    source_time = source.stat().st_mtime_ns
    get_block = b"\x1b[1;5Q"
    with PtySession(binary, destination, "Ctrl+F2 reviewed block import") as session:
        session.send(F4 + F2, "Select Hex")
        session.send(b"*" + RIGHT + b"*", "Mark offsets 0–1 with the destination cursor at 1")
        session.send(get_block, "Open GetBlk", expect_output=b"Read block")
        session.send(bracketed_paste(b"source.binzz") + LEFT * 2 + b"\x1bx", "Trim the pasted path")
        screen = TerminalScreen(WIDTH, HEIGHT)
        screen.feed(session.output)
        caret = screen.cursor()
        consumed = len(session.output)
        session.send(bracketed_paste(b"\r" + F10), "Reject pasted commands in the import path")
        screen.feed(session.output[consumed:])
        if (not screen.contains("Paste contains control characters")
                or not screen.contains("source.bin░") or screen.cursor() != caret):
            session.fail("the rejected paste changed the import path or caret")
        session.send(b"\r1\r2\r", "Review the trimmed source path and range", expect_output=b"00000002")
        session.expect_file(b"abcd", mtime_ns=original_time)
        session.send(ESC, "Cancel the reviewed import")
        session.expect_file(b"abcd", mtime_ns=original_time)

        session.send(get_block + bracketed_paste(b"source.bn") + LEFT + CTRL_T + b"i\r", "Insert into the path without changing block placement")
        session.send(bracketed_paste("界".encode()), "Reject non-ASCII numeric paste", expect_output=b"ASCII")
        session.send(bracketed_paste(b"1") + b"\r" + bracketed_paste(b"2") + b"\r", "Review the pasted offset and length", expect_output=b"00000002")
        session.send(F1, "Open import review Help", expect_output=b"[Review block import]")
        session.send(b"\r", "Close Help without staging bytes")
        session.send(bracketed_paste(b"\r"), "Keep the reviewed import unconfirmed", require_output=False)
        session.expect_file(b"abcd", mtime_ns=original_time)
        session.send(b"\r", "Stage the overwrite", expect_output=b"2 imported bytes")
        session.expect_file(b"abcd", mtime_ns=original_time)
        screen = TerminalScreen(WIDTH, HEIGHT)
        screen.feed(session.output)
        if not screen.contains("61 58 59 64"):
            session.fail("the imported bytes did not begin at the cursor inside the marked range")
        session.send(b"\x1a", "Undo the whole import")
        session.send(b"\x19", "Redo the whole import")
        session.send(F9, "Save the reviewed overwrite", commit_path=destination)
        session.expect_file(b"aXYd")

        # As in HIEW, GetBlk needs a marked block; insertion still starts at the cursor.
        session.send(b"**", "Mark a one-byte block at the cursor")
        session.send(get_block, "Open GetBlk for insertion", expect_output=b"Read block")
        session.send(b"\x02", "Select insertion placement without Insert", expect_output=b"Insert")
        for label in ("path", "offset", "length"):
            session.send(PAGE_DOWN, f"Open the import {label} history", expect_output=b"History")
            session.send(b"\r", f"Recall the import {label}")
            if label != "length":
                session.send(b"\r", f"Accept the import {label} and advance")
        session.send(b"\r", "Review the recalled range and insertion placement", expect_output=b"00000002")
        session.send(b"\r", "Stage the insertion", expect_output=b"2 imported bytes")
        session.expect_file(b"aXYd")
        session.send(F9, "Save the reviewed insertion", commit_path=destination)
        session.expect_file(b"aXYXYd")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
    if source.read_bytes() != b"wXYZt" or source.stat().st_mtime_ns != source_time:
        raise AssertionError("block import changed its source file")
    with PtySession(binary, destination, "read-only GetBlk", read_only=True) as session:
        session.send(F4 + F2, "Select Hex")
        before = len(session.output)
        session.send(get_block, "Reject GetBlk in read-only view")
        if b"Read block" in session.output[before:]:
            session.fail("read-only GetBlk opened a mutable import session")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(b"aXYXYd")


def block_xor(binary: Path, directory: Path) -> None:
    """Get and Put with XOR, each with a second pass that restores the bytes."""
    directory.mkdir()
    current = directory / "current.bin"
    other = directory / "other.bin"
    original, key = b"abcdefgh", bytes(range(0x10, 0x16))
    current.write_bytes(original)
    other.write_bytes(key)
    # Bytes 1 to 3 of the key go to the cursor at 2.
    combined = bytearray(original)
    for index in range(3):
        combined[2 + index] ^= key[1 + index]
    # The marked bytes 0 to 2 go to offset 3 of the other file.
    written = bytearray(key)
    for index in range(3):
        written[3 + index] ^= combined[index]
    with PtySession(binary, current, "XOR in GetBlk and PutBlk") as session:
        session.send(F4 + F2, "Select Hex")
        session.send(b"*" + RIGHT * 2 + b"*", "Mark offsets 0 to 2")
        session.send(b"\x1b[1;5Q", "Open GetBlk", expect_output=b"Read block")
        session.send(F8, "Switch GetBlk to XOR", expect_output=b"XOR")
        session.send(b"other.bin\r1\r3\r", "Review three bytes of the other file", expect_output=b"00000003")
        session.send(b"\r", "Stage the XOR", expect_output=b"3 imported bytes")
        session.expect_file(original)
        session.send(F9, "Save the combined bytes", commit_path=current)
        session.expect_file(bytes(combined))
        for expected, label in ((written, "Combine"), (key, "Restore")):
            session.send(F2, "Open PutBlk", expect_output=b"Write block")
            session.send(F8, "Switch PutBlk to XOR", expect_output=b"XOR with the bytes")
            session.send(b"other.bin\r3\r", f"{label} the bytes of the other file", expect_output=b"XOR into the existing file")
            session.send(b"y", "Confirm the change of the file", expect_output=b"3 block bytes")
            if other.read_bytes() != bytes(expected):
                session.fail(f"{label}: the other file has {other.read_bytes().hex()}")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(bytes(combined))


def previous_block_and_print(binary: Path, directory: Path) -> None:
    directory.mkdir()
    source = directory / "prior.bin"
    destination = directory / "current.bin"
    dump = directory / "printed.txt"
    original = b"@ABCDEFGHIJKLMNO"
    source.write_bytes(original)
    destination.write_bytes(b"01234567")
    source_time = source.stat().st_mtime_ns
    with PtySession(binary, source, "print and import the previous file's marked block",
                    additional_files=(destination.name,)) as session:
        session.send(F4 + F2, "Open the previous file in Hex")
        session.send(RIGHT * 5 + b"*" + LEFT * 3 + b"*", "Fix a reversed mark from offsets two through five")
        session.send(b"\x1b[1;2S", "Open Shift+F4 PrtBlk", expect_output=b"save to clipboard")
        session.send(b"printed.txt\r", "Save the marked block as a text dump", commit_path=dump)
        assert dump.read_bytes() == (
            b" 00000000:        42 43-44 45      -           -               BCDE          \r\n"
        )
        session.open_file(b"\x1b[24;5~", "Open the second argument", "current.bin")
        session.send(F4 + F2, "Select Hex on the second file")
        session.send(RIGHT + b"\x1b[1;5Q", "Open Read block at offset one", expect_output=b"Read block")
        session.send(b"\x02" + F1, "Open Read block Help in insertion mode", expect_output=b"[Read block]")
        session.send(bracketed_paste(b" \r" + F9), "Pasted keys cannot run PrevBlk or save",
                     require_output=False)
        session.expect_current_frame(b"[Read block]", "pasted keys closed or activated Read block Help")
        session.send(b" ", "Review the captured source using the first Help row", expect_output=b"prior.bin")
        session.send(F1, "Open Help during the previous-file review", expect_output=b"[Review block import]")
        session.send(b"\r", "Close Help without confirming the import")
        assert destination.read_bytes() == b"01234567"
        session.send(b"\r", "Stage the exact marked bytes", expect_output=b"4 imported bytes")
        session.send(b"\x1a\x19", "Undo and redo the single import")
        assert destination.read_bytes() == b"01234567"
        session.send(F9, "Save the imported range", commit_path=destination)
        assert destination.read_bytes() == b"0BCDE1234567"
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
    assert source.read_bytes() == original
    assert source.stat().st_mtime_ns == source_time


def mouse_block_marking(binary: Path, directory: Path) -> None:
    path, mtime = fixture(directory)

    def click(column: int) -> bytes:
        report = f"\x1b[<0;{column + 1};2"
        return (report + "M" + report + "m").encode()

    anchor, edge = click(28), click(22)
    drag = b"\x1b[<0;29;2M\x1b[<32;23;2M\x1b[<0;23;2m"
    with PtySession(binary, path, "mouse block marking") as session:
        session.send(F4 + F2, "Select Hex")
        session.send(drag, "Drag from byte five back to byte three")
        session.send(b"]", "Follow the dragged block to its last byte", require_output=False)
        before = len(session.output)
        session.resize(WIDTH + 1, HEIGHT)
        if b"00000005" not in session.output[before:]:
            session.fail("the dragged block did not retain byte five as its last boundary")
        session.send(b"[", "Follow the dragged block to its first byte", require_output=False)
        before = len(session.output)
        session.resize(WIDTH, HEIGHT)
        if b"00000003" not in session.output[before:]:
            session.fail("the dragged block did not retain byte three as its first boundary")
        session.send(edge * 2, "Clear the dragged block", expect_output=b"cleared")
        session.send(anchor, "Click byte five once")
        session.resize(WIDTH, HEIGHT + 1)
        before = len(session.output)
        session.send(anchor, "Click once after resize", require_output=False)
        if b"Marking block" in session.output[before:]:
            session.fail("a click before resize was counted toward a new block mark")
        session.send(F4, "Open the mode chooser")
        session.send(ESC, "Cancel the chooser")
        session.send(anchor * 2, "Start a block at byte five", expect_output=b"00000001/1")
        session.send(edge * 2, "Fix the reversed block at byte three", expect_output=b"marked | [ first")
        session.send(edge * 2, "Clear the fixed block", expect_output=b"cleared")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime)


def encoded_text_edit(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    directory.mkdir()
    path = directory / "generated.txt"
    original = "éX\n".encode()
    expected = "中🦀X\n".encode()
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "encoded Text editing", record=record) as session:
        session.send(F4 + b"\x1bOP", "Select Text", expect_output=b"LnFeed")
        for discard in (True, False):
            session.send(CTRL_E, "Enter encoded Text editing", expect_output=b"TEXT ENTRY")
            session.send("中".encode(), "Replace the two-byte character with a three-byte character")
            if discard:
                session.send(b"\x1b[2~", "Insert switches to Text insertion", expect_output=b"SERT")
            else:
                session.send(b"\x1f", "Open Text Edit Help with Ctrl+/", expect_output=b"Ctrl-B")
                session.send(ESC, "Return to the pending Text edit")
                session.send(b"\x02", "Ctrl+B switches to Text insertion", expect_output=b"SERT")
            session.send("🦀".encode(), "Insert a four-byte character")
            session.expect_file(original, mtime_ns=mtime_ns)
            if discard:
                session.send(ESC, "Discard both pending edits")
                session.expect_file(original, mtime_ns=mtime_ns)
                session.send(F5 + b"0\r", "Return to the first character")
            else:
                session.send(CTRL_S, "Save the encoded edits without a function key", commit_path=path)
                session.expect_file(expected)
                saved_frame = len(session.output)
                session.send(b"\x1b[1;5H", "Show the decoded saved line", expect_output="🦀".encode())
                if "中".encode() not in session.output[saved_frame:]:
                    session.fail("saved UTF-8 line did not display the replacement")
        session.send(F10, "Quit after saving", expect_exit=True)
        session.finish()
        session.expect_file(expected)
        return sanitized_events(session.events, str(directory.resolve()))


def malformed_text_raw_edit(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    for profile, original, bad_offset, raw_input, repaired, visible in (
        ("utf8", b"\xc0\xae|e\xcc\x81|\xe7\x95\x8c\r\nLast\xc3", 0, b"2",
         b"\xc2\xae", "®"),
        ("utf16", b"\xff\xfe\x00\xd8" + "|e\u0301|界\r\nLast".encode("utf-16le") + b"\xc3", 2,
         b"25", b"\x02\x58", "堂"),
    ):
        path = directory / f"{profile}.txt"
        path.write_bytes(original)
        mtime_ns = path.stat().st_mtime_ns
        expected = original[:bad_offset] + repaired + original[bad_offset + len(repaired):]
        with PtySession(binary, path, f"repair a malformed {profile} sequence through raw Text edit",
                        editor_options=("--mode", "text")) as session:
            screen = TerminalScreen(WIDTH, HEIGHT)
            consumed = 0

            def expect_frame(text: str) -> None:
                nonlocal consumed
                session.wait_until(lambda lines, _: any(text in line for line in lines),
                                   f"missing {text!r} in the settled frame")
                screen.feed(session.output[consumed:])
                consumed = len(session.output)

            if profile == "utf8":
                session.send(F8 + b"\x1b[4~\r", "Select Utf-8 despite malformed input")
            for discard in (True, False):
                session.send(CTRL_E, "Enter encoded Text editing", expect_output=b"TEXT ENTRY")
                if bad_offset:
                    session.send(RIGHT * bad_offset, "Move to the malformed source unit")
                session.send(b"Z", "Refuse to replace an undecodable character as text")
                expect_frame("Selected bytes are malformed")
                session.send(b"\t", "Use the raw byte grid")
                expect_frame("HEX ENTRY")
                session.send(RIGHT + raw_input, "Repair the selected bytes digit by digit")
                session.expect_file(original, mtime_ns=mtime_ns)
                if discard:
                    session.send(ESC, "Discard the raw repair")
                    session.expect_file(original, mtime_ns=mtime_ns)
                    session.send(F5 + b"0\r", "Return to the first physical byte")
                else:
                    session.send(F9, "Save the raw repair explicitly", commit_path=path)
                    session.expect_file(expected)
                    session.send(b"\x1b[1;5H", "Display the repaired Unicode character")
                    expect_frame(visible)
            session.send(F10, "Quit after checking the exact bytes", expect_exit=True)
            session.finish()
            session.expect_file(expected)


def native_encoding_catalog(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    """Generated UTF-32 fixture; picker changes and discarded edits never write it."""
    directory.mkdir()
    path = directory / "native-encodings.bin"
    original = "\ufeffA😀B\r\nC".encode("utf-32le")
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns

    def decoded_text(lines: list[str], _caret: object) -> bool:
        # The catalog can leave this row uncovered, so it need not be redrawn.
        screen = "\n".join(lines)
        return "A😀" in screen and "Native encodings" not in screen

    with PtySession(binary, path, "native encoding catalog and UTF-32", record=record) as session:
        session.send(F4 + F1, "Select Text with UTF-32 BOM detection", expect_output="😀".encode())
        session.send(F8 + F2, "Open the searchable native catalog", expect_output=b"Native encodings")
        session.send(b"1251", "Filter by numeric Windows code page")
        session.expect_current_frame(b"windows-1251", "numeric filter did not select Windows-1251")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(ESC, "Cancel the preview without changing the view")
        session.wait_until(decoded_text, "canceling the catalog did not restore the Text view")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(F8 + F2, "Reopen native encodings", expect_output=b"Native encodings")
        session.send(b"utf-32le", "Select explicit UTF-32LE")
        session.expect_current_frame(b"utf-32le", "name filter did not select UTF-32LE")
        session.send(b"\r", "Apply only the view setting")
        session.wait_until(decoded_text, "UTF-32LE did not decode the document")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(CTRL_E, "Begin a reversible native text transaction", expect_output=b"TEXT ENTRY")
        session.send(F5 + b"8\r", "Go to the source byte of the non-BMP character")
        session.send("Ж".encode(), "Stage a strict UTF-32 scalar replacement")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(ESC, "Discard the staged native edit")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(ESC, "Exit with the source unchanged", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime_ns)
        return sanitized_events(session.events, str(directory.resolve()))


def statistical_text_detection(binary: Path, directory: Path) -> None:
    directory.mkdir()
    phrase = "Příliš žluťoučký kůň úpěl ďábelské ódy.\n"
    legacy = phrase.encode("cp1250") * 10
    source = directory / "windows-1250.txt"
    source.write_bytes(legacy)
    mtime = source.stat().st_mtime_ns
    with PtySession(binary, source, "Auto recognizes a qualified Windows-1250 file",
                    read_only=True, editor_options=("--mode", "text")) as session:
        session.wait_until(lambda lines, _caret: phrase.strip() in "\n".join(lines), "Auto Text did not decode Windows-1250")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(legacy, mtime_ns=mtime)

    source = directory / "embedded-text.bin"
    embedded = b"MZ\0\0" + legacy
    source.write_bytes(embedded)
    mtime = source.stat().st_mtime_ns
    with PtySession(binary, source, "Detect a marked text range inside a binary", read_only=True) as session:
        session.send(F4 + F2, "Enter Hex")
        session.send(F5 + b"4\r*", "Start a block at the embedded text")
        session.send(F5 + f"{len(embedded) - 1:X}".encode() + b"\r*", "Finish the block at EOF")
        session.send(F4 + F1, "Return to Text with the block retained")
        session.send(F8 + F7, "Inspect the marked encoding", expect_output=b"Windows-1250")
        session.expect_current_frame(b"Selection 0x4", "detection review must report the block offset")
        session.send(ESC + ESC, "Close the review and the encoding picker")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(embedded, mtime_ns=mtime)


def iso_text_patch(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "iso-2022-jp-patch.bin"
    original = b"pre\x1b$B$\x22$\x24\x1b(BZ"
    revised = b"preA\x1b$B$\x24\x1b(BZ"
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "review an ISO-2022-JP Text edit") as session:
        session.send(F4 + F1, "Enter Text")
        session.send(F8 + F2, "Open the encoding catalog", expect_output=b"Native encodings")
        session.send(bracketed_paste(b"iso-2022-jp") + b"\r", "Select ISO-2022-JP")
        session.wait_until(lambda lines, _caret: "preあ い Z" in lines[1], "source must decode before editing")
        for apply in (False, True):
            session.send(CTRL_E, "Open a checked Text edit", expect_output=b"ISO-2022-JP text")
            session.send(b"6\t2\t" + bracketed_paste(b"A") + b"\r", "Review actual splice")
            session.expect_current_frame(b"Source 0x3 + 0x5", "expanded physical range is missing")
            session.expect_current_frame(b"41 1B 24 42", "review must show exact replacement bytes")
            session.expect_file(original, mtime_ns=mtime_ns)
            session.send(b"\r" if apply else ESC, "Apply the review" if apply else "Cancel the review")
            session.expect_file(original, mtime_ns=mtime_ns)
        # Native Text Edit uses the raw entry grid. The decoded line returns
        # after saving, and the edited source bytes are checked independently.
        session.wait_until(lambda lines, _caret: "EDIT RW DIRTY" in lines[1], "the review did not stage an edit")
        session.send(b"\x1a", "Undo one checked patch")
        session.wait_until(lambda lines, _caret: "EDIT RW CLEAN" in lines[1], "one undo did not clear the edit")
        session.send(b"\x19", "Redo one checked patch")
        session.wait_until(lambda lines, _caret: "EDIT RW DIRTY" in lines[1], "one redo did not restore the edit")
        session.send(CTRL_S, "Save the checked edit", commit_path=path)
        session.expect_file(revised)
        session.wait_until(lambda lines, _caret: "preAい Z" in lines[1], "the saved edit changed the decoded suffix")
        session.send(F10, "Exit after saving", expect_exit=True)
        session.finish()
        session.expect_file(revised)

    roman = b"\x1b(JY\\~\x1b(BZ"
    with_katakana = roman[:4] + b"\x1b(I1\x1b(J" + roman[4:]
    cases = (
        ("insert", roman, b"4\t0\t" + bracketed_paste("ｱ".encode()),
         b"1B 28 49 31 1B 28 4A", with_katakana),
        ("delete", with_katakana, b"4\t4\t", b"(empty)", with_katakana[:4] + with_katakana[8:]),
    )
    for action, original, form, replacement, expected in cases:
        path = directory / f"iso-2022-jp-{action}.bin"
        path.write_bytes(original)
        mtime_ns = path.stat().st_mtime_ns
        with PtySession(binary, path, f"ISO-2022-JP {action}") as session:
            session.send(F4 + F1, "Enter Text")
            session.send(F8 + F2, "Open the encoding catalog", expect_output=b"Native encodings")
            session.send(bracketed_paste(b"iso-2022-jp") + b"\r", "Select ISO-2022-JP")
            session.send(CTRL_E, f"Open the checked {action} form", expect_output=b"ISO-2022-JP text")
            session.send(form + b"\r", f"Review the {action}")
            session.wait_until(lambda lines, _caret: any(replacement.decode() in line for line in lines),
                               f"the {action} review did not show the exact replacement")
            session.expect_file(original, mtime_ns=mtime_ns)
            session.send(b"\r", f"Stage the {action}")
            session.send(CTRL_S, f"Save the {action}", commit_path=path)
            session.expect_file(expected)
            session.send(F10, "Exit after saving", expect_exit=True)
            session.finish()


def prepare_cold_iso_patch(session: PtySession) -> None:
    cold = (1 << 32) + 1
    # A quiet interval after any digit can precede the final field redraw.
    # Start the preparation clock only after the replacement is visible.
    session.send(f"{cold:X}\t1\tZ".encode(), "Fill a cold high-offset patch",
                 expect_output=b"Z", action_seconds=8.0)
    # Progress is a transient frame: on a loaded Intel runner the editor can
    # draw and clear it within one PTY read. Replay the differential redraw
    # transitions and cancel only after the actual indexing frame appears.
    # A late redraw from the last typed character can otherwise satisfy
    # send() before Enter has reached the editor. Wait for the preparation
    # frame from Enter itself before observing the transient index frame.
    session.send(b"\r", "Prepare a cold high-offset patch",
                 expect_output=b"Checking decoder context", wait_for_quiet=False, action_seconds=8.0)


def distant_iso_patch_cancel(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "sparse-iso-2022-jp.bin"
    base = (1 << 32) + 32
    tail = b"\x1b(BX\x1b$B$\x22$\x24$\x26\x1b(BZ"
    with path.open("wb") as source:
        source.write(b"HEAD\n")
        source.seek(base)
        source.write(tail)
    before = path.stat()
    with PtySession(binary, path, "cancel ISO-2022-JP patch preparation above 4 GiB",
                    session_seconds=35.0) as session:
        session.send(F4 + F1, "Enter Text")
        session.send(F8 + F2, "Open the encoding catalog", expect_output=b"Native encodings")
        session.send(bracketed_paste(b"iso-2022-jp") + b"\r", "Select ISO-2022-JP")
        session.send(CTRL_E, "Open the checked patch form", expect_output=b"ISO-2022-JP text")
        prepare_cold_iso_patch(session)
        session.wait_until(
            lambda lines, _caret: any("Indexing decoder context" in line for line in lines),
            "the cold patch must show indexing progress",
            wait_for_quiet=False,
            observe_transitions=True,
        )
        session.send(ESC, "Cancel before indexing completes")
        session.wait_until(lambda lines, _caret: "HEAD" in lines[1] and "EDIT " not in lines[0],
                           "cancel must return to the original unedited viewport")

        session.send(CTRL_E, "Open another checked patch", expect_output=b"ISO-2022-JP text")
        session.send(f"{base + 9:X}\t2\tZ\r".encode(), "Review a patch with a nearby designation")
        session.wait_until(lambda lines, _caret: any("1B 28 42 5A 1B 24 42" in line for line in lines)
                           and any(f"Source 0x{base + 9:X} + 0x2" in line for line in lines),
                           "review must retain the full 64-bit offset and show the replacement",
                           action_seconds=8.0)
        session.send(ESC, "Cancel the high-offset review")
        session.send(F10, "Exit without saving", expect_exit=True)
        session.finish()
    after = path.stat()
    assert (after.st_mtime_ns, after.st_size) == (before.st_mtime_ns, before.st_size)
    with path.open("rb") as source:
        assert source.read(5) == b"HEAD\n"
        source.seek(base)
        assert source.read(len(tail)) == tail


def progressive_text_index(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "iso-2022-jp-seek.bin"
    target = 0x300001
    data = bytearray(b"\x1b$B" + b"$\x22" * (2 * 1024 * 1024))
    data[target + 1] = 0x24
    original = bytes(data)
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    def paste(value: bytes) -> bytes:
        return b"\x1b[200~" + value + b"\x1b[201~"

    with PtySession(binary, path, "progressive ISO-2022-JP Text index",
                    read_only=True, session_seconds=65.0) as session:
        session.send(F4 + F1, "Enter Text")
        session.send(F8 + F2, "Open the encoding catalog", expect_output=b"Native encodings")
        session.send(paste(b"iso-2022-jp"), "Filter the ISO-2022-JP profile")
        session.send(b"\r", "Apply ISO-2022-JP", expect_output="あ".encode(), action_seconds=8.0)
        session.send(F5 + paste(f"{target:X}".encode()) + b"\r", "Seek to the cold Text position",
                     expect_output=b"Text indexing", wait_for_quiet=False, action_seconds=8.0)
        session.send(ESC, "Cancel indexing and keep the requested physical position",
                     expect_output=b"Showing raw bytes", action_seconds=8.0)
        session.wait_until(lambda lines, _caret: f"{target - 1:08X}" in "\n".join(lines[1:]),
                           "Hex should expose the row containing the requested byte")
        session.send(F4 + F1, "Resume indexing from the retained checkpoints",
                     expect_output="い".encode(), action_seconds=40.0)
        session.send(ESC, "Exit the read-only editor", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime)


def stateful_text_search(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "iso-2022-jp-search.bin"
    original = b"prefix Z\x1b(JQ\nZQ\nZ\x1b(BQ"
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "ISO-2022-JP decoded Text search", read_only=True) as session:
        def wait_hit(offset: int) -> None:
            session.wait_until(lambda lines, _caret: f"{offset:08X}" in lines[0],
                               f"the Text title should show the match at {offset:X}")

        session.send(F4 + F1, "Enter Text")
        session.send(F8 + F2, "Open the encoding catalog", expect_output=b"Native encodings")
        session.send(bracketed_paste(b"iso-2022-jp"), "Filter for ISO-2022-JP")
        session.send(b"\r", "Apply ISO-2022-JP")
        session.wait_for_screen("prefix ZQ", "the source should render after the Roman designation")
        session.send(F7, "Open Text search")
        session.send(b"ZQ\r", "Find text across a Roman designation")
        wait_hit(7)
        session.send(SHIFT_F7, "Repeat over adjacent ASCII text")
        wait_hit(0xD)
        session.send(SHIFT_F7, "Repeat across the next designation")
        wait_hit(0x10)
        session.send(b"\x1b[1;5F", "Anchor the next backward search at the end of Text", require_output=False)
        session.send(F7 + F2, "Open a backward Text search", expect_output=b"Backward")
        session.send(bracketed_paste(b"ZQ") + b"\r", "Find the latest equivalent text")
        wait_hit(0x10)
        session.send(SHIFT_F7, "Repeat backward by physical match start")
        wait_hit(0xD)
        session.send(ESC, "Exit with the source unchanged", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime)


def text_translation_table(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "legacy.txt"
    original = b"Z\x81\n\x80"
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    header = b"HiewXlat\0" + bytes(5) + bytes((5, 0x40))
    output = bytearray(range(256))
    output[0x80:0x82] = b"Qq"
    input_map = bytearray(range(256))
    input_map[ord("Q")] = 0x80
    case_map = bytearray(range(256))
    case_map[0x80] = case_map[0x81] = 0x90
    title = b"Generated XLT".ljust(16, b"\0")
    (directory / "hiew.xlt").write_bytes(header + title + output + input_map + case_map)
    with PtySession(binary, path, "Text F8 translation, chart, and search") as session:
        session.send(F4 + b"\x1bOP", "Select Text", expect_output="Zü".encode())
        session.send(F8, "Open the translation chooser", expect_output=b"Generated XLT")
        session.send(b"\x1bOP", "Open table F1 Help", expect_output=b"XlatTable")
        session.send(ESC, "Return to the F8 chooser", expect_output=b"Select table")
        session.send(DOWN + F9, "Preview the external table without applying", expect_output=b"80  Q")
        session.send(PAGE_UP, "Preview the previous single-byte table", expect_output=b"As Is")
        session.send(RIGHT, "Preview the next foreground color", expect_output=b"Color: 71")
        session.send(b"\x1bOP", "Chart F1 opens its own Help", expect_output=b"XlatChart")
        session.send(ESC, "Return from chart Help", expect_output="80  Ç".encode())
        session.send(b"\r", "Return from the chart without selecting As Is", expect_output=b"Select table")
        session.send(F8, "Next applies the following confirmed table", expect_output=b"Q")
        session.send(b"\x1b[19;5~", "Open the separate encoding list", expect_output=b"UTF-16BE")
        session.send(ESC, "Return to Text", expect_output=b"LnFeed")

        def check_match(name: str, offset: int) -> None:
            snapshot = directory / name
            session.send(b"\x1bp", "Capture the match position")
            session.send(F2, "Include the title in a full UTF-8 export")
            session.send(name.encode() + b"\r", "Export the match frame", commit_path=snapshot)
            if f"{offset:08X}".encode() not in snapshot.read_bytes().split(b"\n", 1)[0]:
                session.fail(f"Text search did not reach raw byte {offset}")

        session.send(F7, "Open Text F7", expect_output=b"Text:")
        session.send(b"Q", "Translate the typed glyph to byte 80", expect_output=b"80")
        before = len(session.output)
        session.send(F3, "The XLT prompt leaves F3 unbound", require_output=False)
        if len(session.output) != before:
            session.fail("F3 changed the XLT search prompt")
        session.send(b"\r", "Find the case-equivalent byte 81")
        check_match("folded.txt", 1)
        session.send(F8 + HOME + b"\r", "Switch from the generated table to As Is")
        session.send(F7, "Show the stored search byte under As Is", expect_output=b"80")
        session.send(ESC, "Keep the completed search and close the draft")
        session.send(F8 + DOWN + b"\r", "Restore the generated translation table")
        session.send(F5 + b"0\r", "Reset the next search to the start")
        session.send(F7 + b"Q\t", "Confirm the same pattern from Hex", expect_output=b"80")
        session.send(b"\r", "Find byte 80 exactly")
        check_match("exact.txt", 3)
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime)

    destination = directory / "translated.bin"
    prefix = b"\x80 existing"
    destination.write_bytes(prefix)
    with PtySession(binary, path, "F2 translated XLT block export", read_only=True) as session:
        session.send(F4 + F2, "Select Hex")
        session.send(RIGHT + b"*" + RIGHT * 2 + b"*", "Fix the three-byte mark")
        session.send(
            F2 + b"translated.bin\r*\r",
            "Open the table chooser with append selected",
            expect_output=b"Generated XLT",
        )
        session.send(DOWN, "Choose the XLT output map", expect_output=b"distinct source bytes")
        session.send(b"\r", "Request confirmation for the existing destination", expect_output=b"Write into the existing file")
        if destination.read_bytes() != prefix:
            session.fail("translated export wrote before confirmation")
        session.send(b"y", "Commit the translated append", commit_path=destination)
        if destination.read_bytes() != prefix + b"q\nQ":
            session.fail("translated append changed the prefix or wrote different bytes")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime)


def text_repeat_after_xlt(binary: Path, directory: Path) -> None:
    """H07-06 and H07-07 keep the hit and the comparison rules until a new F7."""
    def table(name: bytes, glyphs: bytes, fold: bool) -> bytes:
        output = bytearray(range(256))
        output[0x80:0x82] = glyphs
        input_map = bytearray(range(256))
        input_map[glyphs[0]], input_map[glyphs[1]] = 0x80, 0x81
        case = bytearray(range(256))
        if fold:
            case[0x80] = case[0x81] = 0x90
        return name.ljust(16, b"\0") + output + input_map + case

    directory.mkdir()
    data = b"!\x80-\x81"
    header = b"HiewXlat\0" + bytes(5) + bytes((5, 0x40))
    for fold_z in (False, True):
        sample = directory / ("folded" if fold_z else "distinct")
        sample.mkdir()
        source = sample / "test.bin"
        source.write_bytes(data)
        stamp = source.stat().st_mtime_ns
        tables = table(b"Map Q", b"Qq", True) + table(b"Map Z", b"Zz", fold_z)
        (sample / "hiew.xlt").write_bytes(header + tables)
        with PtySession(binary, source, "Repeat after a display table change",
                        editor_options=("--mode", "text")) as session:
            session.send(F8 + HOME + DOWN + b"\r", "Select Map Q")
            session.wait_for_screen("!Q-q", "Map Q was not applied")
            session.send(F7 + b"Q\r", "Find Q")
            session.wait_for_screen("00000001│", "The first Q was not found")
            session.send(F8 + DOWN + b"\r", "Switch to Map Z")
            changed = session.wait_for_screen("!Z-z", "Map Z was not applied")

            if "00000001│" not in changed.lines()[0]:
                session.fail("Switching the table lost the first hit")
            session.send(SHIFT_F7, "Repeat with the Map Q case rule")
            hit = session.wait_for_screen("00000003│", "The Map Q repeat lost its case rule")
            if hit.contains("Target not found"):
                session.fail("The last byte was a miss instead of a hit")
            session.send(b"\x1b[1;5H", "Return to the first byte")
            session.wait_for_screen("00000000│", "The old search left a dialog open")
            session.send(F7 + b"Z\r", "Start a new search using Map Z")
            session.wait_for_screen("00000001│", "A new search did not use Map Z")
            session.send(SHIFT_F7, "Repeat with the Map Z case rule")
            # A miss and a hit at EOF both show 03h. Check the dialog too.
            expected = "00000003│" if fold_z else "Target not found"
            result = session.wait_for_screen(expected, "Wrong case after new search")

            if "00000003│" not in result.lines()[0] or result.contains("Target not found") == fold_z:
                session.fail("A fresh search reused the old case rule")
            if not fold_z:
                session.send(ESC, "Dismiss the expected miss")
            session.send(F10, "Exit without changing the source", expect_exit=True)
            session.finish()
            session.expect_file(data, mtime_ns=stamp)


def text_code_page(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "odd.txt"
    original = b"!" + "First\r\nЖé€░\r\nLast".encode("utf-16le")
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "Text CodePg") as session:
        session.send(F4 + b"\x1bOP", "Select Text", expect_output=b"LnFeed")
        session.send(F8 + DOWN, "Highlight legacy Unicode", expect_output=b"CodePg")
        session.send(F1, "Open the table's contextual Help", expect_output=b"XlatTable")
        # HIEW's Help order: F4, F6, F8, F9, then Native and Detect.
        session.send(DOWN + b" ", "Stage odd alignment through Help", expect_output=b"Odd")
        session.send(F1, "Reopen Help at the selected table", expect_output=b"XlatTable")
        session.send(b" ", "Open the numeric code page through Help",
                     expect_output=b"Unicode codepage:")
        session.send(b"99999\r", "Reject the unrecognized page", expect_output=b"Invalid codepage")
        session.send(b"\r", "Return to the input", expect_output=b"Unicode codepage:")
        session.send(ESC, "Cancel the invalid entry", expect_output=b"CodePg")
        session.send(F4 + bracketed_paste(b"1251"), "Paste the numeric code-page draft")
        session.send(bracketed_paste(b"1\r"), "Reject pasted Enter in CodePg",
                     expect_output=b"control")
        session.send(ESC, "Dismiss the paste error while keeping the draft")
        session.send(b"\r", "Stage page 1251", expect_output=b"1251/Odd")
        session.send(b"\r", "Apply page and alignment", expect_output="╞eê-".encode())
        session.send(F8 + F4 + PAGE_DOWN, "Show the registered empty CodePg history",
                     expect_output=b"No history exists")
        session.send(b"\r", "Dismiss the alert and retain the accepted 1251 preset")
        before = len(session.output)
        session.send(LEFT, "Move the caret inside the retained code page")
        moves = re.findall(rb"\x1b\[\d+;\d+H", session.output[before:])
        if not moves:
            session.fail("CodePg did not move its native caret")
        caret = moves[-1]
        before = len(session.output)
        session.send(F1, "Help still belongs to CodePg", expect_output=b"[StringEdit]")
        visibility = CURSOR_VISIBILITY.findall(session.output[before:])
        if not visibility or visibility[-1] != b"\x1b[?25l":
            session.fail("CodePg left its caret visible over Help")
        before = len(session.output)
        session.send(ESC, "Restore the same caret in CodePg")
        moves = re.findall(rb"\x1b\[\d+;\d+H", session.output[before:])
        if not moves or moves[-1] != caret:
            session.fail("closing Help moved the CodePg caret")
        session.send(ESC, "Cancel the code-page field")
        session.send(ESC, "Close the table picker")
        session.send(DOWN, "Scroll to the converted row", expect_output="╞eê-".encode())
        snapshot = directory / "frame.txt"
        session.send(b"\x1bp", "Capture the Text frame")
        session.send(F2, "Include the title in a full UTF-8 export")
        session.send(b"frame.txt\r", "Write the captured frame", commit_path=snapshot)
        if b"0000000F" not in snapshot.read_bytes().split(b"\n", 1)[0]:
            session.fail("the converted row did not start at original UTF-16 byte 15")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime)


def utf16_text_lines(binary: Path, directory: Path) -> None:
    directory.mkdir()
    for endian in ("le", "be"):
        path = directory / f"utf16-{endian}.txt"
        original = "\ufeffStart\r\nЖ🙂\nFinish".encode(f"utf-16-{endian}")
        path.write_bytes(original)
        mtime = path.stat().st_mtime_ns
        with PtySession(binary, path, f"UTF-16 {endian.upper()} by BOM") as session:
            before = len(session.output)
            session.send(F4 + b"\x1bOP", "Select Text", expect_output=b"Finish")
            output = session.output[before:]
            if b"Start" not in output or "Ж🙂".encode() not in output:
                session.fail("UTF-16 rows or the surrogate pair did not display")
            session.send(DOWN, "Move to the next UTF-16 row", expect_output="Ж🙂".encode())
            session.send(UP, "Return to the first UTF-16 row", expect_output=b"Start")
            session.send(ESC, "Exit", expect_exit=True)
            session.finish()
            session.expect_file(original, mtime_ns=mtime)


def unicode_text_lines(binary: Path, directory: Path) -> None:
    directory.mkdir()
    for name, delimiter in (("lf", "\n"), ("crlf", "\r\n"), ("cr", "\r")):
        path = directory / f"{name}.txt"
        original = f"Привет{delimiter}мир 界{delimiter}конец".encode()
        path.write_bytes(original)
        mtime = path.stat().st_mtime_ns
        with PtySession(binary, path, f"Unicode Text with {name.upper()}") as session:
            before = len(session.output)
            session.send(F4 + b"\x1bOP", "Select Text", expect_output="конец".encode())
            rendered = session.output[before:]
            if not all(word.encode() in rendered for word in ("Привет", "мир 界", "конец")):
                session.fail(f"Text did not display the expected UTF-8 rows for {name}")
            if any(glyph.encode() in rendered for glyph in ("♪", "◙")):
                session.fail(f"Text displayed a {name} delimiter as a PC glyph")
            session.send(DOWN, "Move to the second logical line")
            session.send(ESC, "Exit the unmodified file", expect_exit=True)
            session.finish()
            session.expect_file(original, mtime_ns=mtime)

    path = directory / "wrapped-wide.txt"
    original = "界".encode() * 8000 + b"\x80"
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    row_bytes = 39 * 3
    origin = 100 * row_bytes
    with PtySession(binary, path, "backward wrapped Unicode beyond the read window",
                    editor_options=("--mode", "text", "--offset", f"{origin:X}")) as session:
        session.send(F2, "Wrap wide characters to the viewport")
        session.send(DOWN, "Advance one wrapped row")
        session.send(UP, "Return to the same byte at 80 columns")
        start = len(session.output)
        session.resize(81, HEIGHT)
        if f"{origin:08X}".encode() not in session.output[start:]:
            session.fail("wide Text Up did not recover the complete row")
        session.resize(23, HEIGHT)
        session.send(UP, "Move back a row at the narrowest document width")
        start = len(session.output)
        session.resize(WIDTH, HEIGHT)
        if f"{origin - 11 * 3:08X}".encode() not in session.output[start:]:
            session.fail("narrow Text Up split a source character or used the old width")
        session.send(ESC, "Exit the unmodified file", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime)


def backward_text_at_tab(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "long-tabbed-line.txt"
    origin = 0x3000
    content = "".join(f"{index:04X}:abcdefghijklmnopqrstuvwxyz!" for index in range(1024))
    data = bytearray(b"Header\r\n" + content.encode("ascii") + b"\r\nEnd\r\n")
    data[origin - 43] = 0x09
    original = bytes(data)
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns

    # The origin lies beyond the bounded backward scan from the preceding
    # CRLF. Up measures five cells for the tab, and display uses eight-column
    # stops. Record the next rendered row independently of the backward step.
    cases = (
        (80, 25, False, 11780, 12286, 15),
        (100, 35, False, 11780, 12286, 27),
        (80, 25, True, 12213, 12285, 8),
        (100, 35, True, 12193, 12289, 13),
    )
    for width, height, wrap, previous, next_row, filled in cases:
        policy = "wrapped" if wrap else "unwrapped"
        with PtySession(binary, path, f"backward {policy} tab at {width}x{height}",
                        editor_options=("--mode", "text", "--offset", f"{origin:X}"),
                        session_seconds=45.0) as session:
            # Startup can pause on the Analyze frame after the terminal takes
            # over. Wait for the requested offset before changing the view.
            session.settle(
                require_output=False,
                output_marker=(0, f"{origin:08X}".encode()),
                action_seconds=30.0,
            )
            redraw = 0
            if (width, height) != (WIDTH, HEIGHT):
                redraw = len(session.output)
                session.resize(width, height)
            if wrap:
                session.send(F2, "Wrap Text at the viewport margin")
            screen = TerminalScreen(width, height)
            screen.feed(session.output[redraw:])
            if f"{origin:08X}" not in screen.lines()[0]:
                session.fail(f"the mid-line startup offset {origin:X} was not retained")

            before = len(session.output)
            session.send(UP, "Move backward across the tab beyond the read window")
            screen.feed(session.output[before:])
            rows = screen.lines()
            if f"{previous:08X}" not in rows[0]:
                session.fail(f"Up did not reach the expected raw offset {previous:X}")
            columns = width - 1
            first = original[previous:next_row].decode("ascii").expandtabs(8)
            # The remaining visible rows contain only printable ASCII. With
            # wrap off, each synthetic row advances by 512 source bytes.
            stride = columns if wrap else 512
            expected = [first[:columns]]
            for index in range(height - 3):
                start = next_row + index * stride
                expected.append(original[start:start + columns].decode("ascii"))
            for index, (row, want) in enumerate(zip(rows[1:-1], expected, strict=True), start=1):
                if row[1:] != want:
                    session.fail(f"Text row {index} at {width}x{height} lost its alignment")
            track = "".join(row[0] for row in rows[1:-1])
            if track != "↑" + "▓" * filled + "░" * (height - 5 - filled) + "↓▼":
                session.fail(f"unexpected PercentBar after Up: {track}")
            session.send(ESC, "Exit the unmodified file", expect_exit=True)
            session.finish()
            session.expect_file(original, mtime_ns=mtime)


def modifier_help(binary: Path, directory: Path) -> None:
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "legacy input modifier layers and license") as session:
        session.send(F4 + F2, "Select Hex")
        session.send(b"\x1f", "Open editor Help with legacy Ctrl+/", expect_output=b"Tab lists modifier keys")
        session.send(b"\t", "Show Shift functions", expect_output=b"Shift function keys")
        session.send(RIGHT, "Show Ctrl functions", expect_output=b"Ctrl")
        session.send(RIGHT, "Show Alt functions", expect_output=b"Alt")
        session.send(b"i", "Show the hiewbie license", expect_output=b"MIT")
        session.send(ESC, "Return from License")
        session.send(LEFT, "Return to the Ctrl layer")
        session.send(LEFT, "Return to the Shift layer")
        # Hex has no Shift+F1, as in HIEW 8.63, so the first row is DelBlk.
        session.send(DOWN + b"\r", "Run Shift+F3 from the menu", expect_output=b"byte(s)")
        session.send(ESC, "Cancel Insert")
        session.send(b"\x01", "Open the decoder profiles", expect_output=b"Endian")
        session.send(CTRL_G, "Open decoder Help without F1", expect_output=b"[Decoder]")
        session.send(ESC, "Return to the same decoder profile")
        session.send(b"3v3000", "Draft a raw base from the selected decoder")
        session.send(F1, "Open Raw base field Help", expect_output=b"[StringEdit]")
        session.send(ESC, "Return to the raw base draft", expect_output=b"3000")
        session.send(ESC, "Cancel the draft and return to the decoder", expect_output=b"Endian")
        session.send(b"v4000\r", "Apply a raw base and return to the same decoder", expect_output=b"Endian")
        session.send(ESC, "Close decoder profiles")
        session.send(F1 + b"\t" + LEFT, "Open the plain command index", expect_output=b"Plain")
        session.send(DOWN * 4, "Select Goto in the plain command index")
        session.send(b"\r", "Run plain F5 without pressing F5", expect_output=b"\x1b[?25h")
        session.send(ESC, "Close the Goto field")
        session.send(F1, "Open Help again", expect_output=b"[Hex]")
        session.send(DOWN * 13, "Select the Goto row in Help")
        session.send(b" ", "Run Goto from Help", expect_output=b"\x1b[?25h")
        session.send(ESC, "Cancel the Goto field opened from Help")
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)


def named_command_index(binary: Path, directory: Path) -> None:
    path, _ = fixture(directory)
    with PtySession(binary, path, "native named command index") as session:
        session.send(F1 + b"/view.choose-mode\r", "Open the mode picker without F4",
                     expect_output=b"Select mode")
        session.send(F2, "Select Hex from the mode picker")
        session.send(F1 + b"/search.open\r", "Open Search without F7", expect_output=b"Forward")
        session.send(F1, "Open contextual Search Help", expect_output=b"[FindEdit]")
        session.send(ESC, "Return to the named Search prompt")
        session.send(ESC, "Cancel the search prompt")
        direct_export = directory / "shortcut.txt"
        named_export = directory / "catalog.txt"
        session.send(b"\x1bp", "Capture Hex through the shortcut")
        session.send(b"shortcut.txt\r", "Write the shortcut snapshot", commit_path=direct_export)
        session.send(F1 + b"/view.export-screen\r", "Capture Hex through the catalog")
        session.send(b"catalog.txt\r", "Write the catalog snapshot", commit_path=named_export)
        if named_export.read_bytes() != direct_export.read_bytes():
            session.fail("the catalog exported its overlay instead of the same Hex viewport")
        session.send(F1 + b"\t/", "Open the catalog through the modifier menu", expect_output=b"Commands")
        session.send(b"edit.begin\r", "Start an edit through the catalog", expect_output=b"EDITMODE")
        session.send(b"A", "Enter the first Hex digit")
        session.send(
            F1 + b'/edit.open-integer\r\x15\x1b[200~{"editor":"byte-bits"}\x1b[201~\r',
            "Open the bit editor from the catalog with a pending Hex digit",
            expect_output=b"\x1b[13;45H",
        )
        session.send(ESC, "Cancel the bit editor", expect_output=b"\x1b[2;15H")
        session.send(b"5", "Complete the same Hex byte")
        session.expect_file(FIXTURE_BYTES)
        session.send(F1 + b"/navigate.goto\r", "Open named Goto", expect_output=b"(required)")
        session.send(b"\r", "Reject a missing offset", expect_output=b"missing")
        session.send(
            b'\x15\x1b[200~{"offset":"0x3"}\x1b[201~\r',
            "Run named Goto after an explicit submit",
        )
        session.send(LEFT, "Move away from the accepted catalog offset")
        session.send(F1 + b"/", "Open the command filter again", expect_output=b"Commands")
        session.send(b"\x1b[6~", "Open command filter history", expect_output=b"History")
        session.send(b"\r", "Recall the filter without opening the argument form", expect_output=b"navigate.goto")
        session.send(b"\r", "Open the recalled command form", expect_output=b"(required)")
        session.send(F1, "Open argument Help", expect_output=b"[Command arguments]")
        session.send(b"\r", "Close argument Help without submitting", expect_output=b"(required)")
        session.send(b"\x1b[6~", "Recall JSON for this command", expect_output=b"History")
        session.send(b"\r", "Restore JSON without dispatch", expect_output=b"0x3")
        session.send(b"\r", "Run the recalled Goto", expect_output=b"\x1b[2;23H")
        session.send(
            F1 + b'/edit.write-byte\r\x15\x1b[200~{"byte":254}\x1b[201~\r',
            "Stage a byte through the common editor",
        )
        session.expect_file(FIXTURE_BYTES)
        session.send(F1 + b"/file.save\r", "Save via the native persistence path", commit_path=path)
        session.send(F10, "Exit after saving", expect_exit=True)
        session.finish()
        expected = bytearray(FIXTURE_BYTES)
        expected[0] = 0xA5
        expected[3] = 0xFE
        session.expect_file(bytes(expected))


def patch_round_trip(binary: Path, directory: Path) -> None:
    """Export an edit, apply it to another copy in the editor and by command."""
    directory.mkdir(parents=True)
    names = ["edited.bin", "editor.bin", "command.bin"]
    edited, editor, command = (directory / name for name in names)
    source = bytes(range(256)) * 512
    for path in (edited, editor, command):
        path.write_bytes(source)
    patch = directory / "changes.hbp"
    with PtySession(binary, edited, "export a patch", editor_options=("--mode=hex",)) as session:
        press(session, F3 + b"AABB", "Change two bytes", "AA BB 02 03")
        session.send(CTRL_U, "Open the list", expect_output=b"Was at")
        session.send(F2, "Open the export prompt", expect_output=b"Export patch")
        session.send(b"changes.hbp\r", "Export the change", commit_path=patch)
        session.wait_for_screen("Patch exported", "the export did not finish")
        session.send(ESC, "Close the list")
        session.send(ESC, "Drop the edit")
        session.send(F10, "Exit", expect_exit=True)
        session.finish()
    expected = b"\xaa\xbb" + source[2:]
    with PtySession(binary, editor, "import a patch", editor_options=("--mode=hex",)) as session:
        session.send(CTRL_U, "Open the empty list", expect_output=b"No pending changes")
        session.send(F4, "Open the import prompt", expect_output=b"Import patch")
        session.send(b"changes.hbp\r", "Apply the patch")
        session.wait_for_screen("1 change is in the edit. F9 saves it.", "the patch was not applied")
        session.expect_file(source)
        session.send(ESC, "Close the list")
        session.send(F9, "Save the change", commit_path=editor)
        session.send(F10, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(expected)
    subprocess.run([binary, "--apply-patch", patch, command], check=True, timeout=30,
                   stdout=subprocess.DEVNULL)
    if command.read_bytes() != expected:
        raise SmokeFailure("--apply-patch wrote other bytes")
    print("PASS: an exported patch applies in the editor and by command")


def patch_groups(binary: Path, directory: Path) -> None:
    """Make two groups, leave without a save, and compose them again in new sessions."""
    directory.mkdir(parents=True)
    path = directory / "grouped.bin"
    source = bytes(range(256)) * 16
    path.write_bytes(source)
    stored = directory / "grouped.bin.hiewbie-groups.json"
    both = bytearray(source)
    both[0:2], both[0x102:0x104] = b"\xaa\xbb", b"\xcc\xdd"
    second_only = bytearray(source)
    second_only[0x102:0x104] = b"\xcc\xdd"
    options = ("--mode=hex",)

    def groups(session: PtySession, shown: str) -> None:
        session.send(CTRL_U, "Open the pending changes")
        session.wait_for_screen("Was at   Now at", "the changes did not open")
        session.send(F5, "Open the groups")
        session.wait_for_screen("First at", "the groups did not open")
        session.wait_for_screen(shown, "the window does not show the groups")

    def export(session: PtySession, name: str, expected: bytes) -> None:
        patch = directory / name
        session.send(F2, "Open the export prompt", expect_output=b"Export patch")
        session.send(name.encode() + b"\r", "Export the chosen groups", commit_path=patch)
        session.wait_for_screen("Patch exported", "the export did not finish")
        result = directory / f"{name}.bin"
        reproduce_patch(path, patch, result)
        if result.read_bytes() != expected:
            session.fail("the patch does not have the bytes of the chosen groups")

    with PtySession(binary, path, "name two patch groups", editor_options=options) as session:
        press(session, F3 + b"AABB", "Change two bytes", "AA BB 02 03")
        groups(session, "No groups.")
        session.send(F2, "Ask for a name", expect_output=b"Name of the group")
        session.send(b"Skip the check\r", "Name the first group", commit_path=stored)
        session.wait_for_screen("[x] Skip the check", "the first group is missing")
        session.send(ESC, "Return to the pending changes")
        session.send(ESC, "Return to the edit")
        session.send(DOWN * 16, "Go sixteen rows down")
        press(session, b"CCDD", "Change two more bytes", "00 01 CC DD")
        groups(session, "[x] Skip the check")
        session.send(F2, "Ask for a name", expect_output=b"Name of the group")
        session.send(b"Second\r", "Name the second group", commit_path=stored)
        session.wait_for_screen("[x] Second", "the second group is missing")
        session.send(F4, "Ask for a note", expect_output=b" Note ")
        session.send(b"For the old format\r", "Describe the second group", commit_path=stored)
        session.send(ESC, "Return to the pending changes")
        export(session, "both.hbp", bytes(both))
        session.send(ESC, "Return to the edit")
        session.send(ESC, "Drop the edit")
        session.send(F10, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(source)
    kept = stored.read_bytes()
    with PtySession(binary, path, "compose the groups again", editor_options=options) as session:
        groups(session, "chosen on")
        session.send(F5, "Switch on what was on")
        session.wait_for_screen("[x] Skip the check", "the choice did not come back")
        session.send(b" ", "Switch the first group off", commit_path=stored)
        session.wait_for_screen("[ ] Skip the check", "the group is still on")
        session.send(DOWN, "Select the second group")
        session.wait_for_screen("For the old format", "the description is missing")
        session.expect_file(source)
        session.send(ESC, "Return to the pending changes")
        export(session, "second.hbp", bytes(second_only))
        session.send(ESC, "Return to the edit")
        session.send(F9, "Save the second group", commit_path=path)
        session.expect_file(bytes(second_only))
        # The save did not end the groups: the second goes off, the first on.
        groups(session, "[x] Second")
        session.send(b" ", "Switch the first group on", commit_path=stored)
        session.send(DOWN + b" ", "Switch the second group off", commit_path=stored)
        session.wait_for_screen("[ ] Second", "the saved group did not go off")
        session.send(ESC, "Return to the pending changes")
        session.send(ESC, "Return to the edit")
        session.send(F9, "Save the first group", commit_path=path)
        session.expect_file(b"\xaa\xbb" + source[2:])
        session.send(F10, "Exit", expect_exit=True)
        session.finish()
    # Another file under the same name, and then a damaged groups file.
    path.write_bytes(bytes(len(source)))
    with PtySession(binary, path, "groups of another file", editor_options=options) as session:
        groups(session, "other contents of this file")
        session.send(b" ", "Try to switch a group", require_output=False)
        session.send(F7, "Try to accept the file")
        session.wait_for_screen("has other bytes at 0", "the editor accepted another file")
        session.send(ESC + ESC, "Close both windows")
        session.send(F10, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(bytes(len(source)))
    damaged = kept[: len(kept) // 2]
    stored.write_bytes(damaged)
    with PtySession(binary, path, "a damaged groups file", editor_options=options) as session:
        session.send(CTRL_U, "Open the pending changes", expect_output=b"Was at")
        session.send(F5, "Open the groups")
        session.wait_for_screen("The groups file cannot be used", "the editor used a damaged file")
        session.send(F10, "Exit", expect_exit=True)
        session.finish()
    if stored.read_bytes() != damaged:
        raise SmokeFailure("the editor changed a groups file that it could not read")
    print("PASS: patch groups survive a new session, a save and another choice")


def macro_over_the_file(binary: Path, directory: Path) -> None:
    """Record a change of one row, apply it to all rows below, and save once."""
    directory.mkdir(parents=True)
    path = directory / "rows.bin"
    source = bytes([0x33]) * (16 * 3000)
    path.write_bytes(source)
    record = F1 + b"."
    with PtySession(binary, path, "apply a macro to the file", editor_options=("--mode=hex",)) as session:
        session.send(record, "Start the recording")
        press(session, F3 + b"41", "Change the first byte", "41 33 33 33")
        session.send(b"\x1b[B\x1b[H", "Go to the next row")
        session.send(record, "End the recording")
        session.send(F1 + b"-", "Open the list", expect_output=b"Delay(ms)")
        session.send(F3, "Apply the macro to the rest of the file")
        session.wait_until(
            lambda rows, _: any("Applied 2999 times, 2999 changes." in row for row in rows),
            "the macro did not reach the end of the file",
        )
        session.expect_file(source)
        session.send(F9, "Save all changes", commit_path=path)
        session.send(F10, "Leave")
        session.send(b"n", "Drop the recording", expect_exit=True)
        session.finish()
        session.expect_file((b"A" + b"3" * 15) * 3000)
    print("PASS: one macro changes 3,000 rows, and one F9 saves them")


def macro_recording(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "macro-input.bin"
    original = b"ABCD"
    path.write_bytes(original)
    destination = directory / "recording.json"
    with PtySession(binary, path, "semantic macro round trip") as session:
        session.send(F4 + F2, "Select Hex")
        session.send(F1 + b".", "Start recording", expect_output=b"Recording commands")
        session.send(F5 + b"2\r", "Capture an address prompt that will be removed")
        session.send(F5 + b"1\r", "Capture a completed address prompt")
        session.send(F3 + b"FE", "Record the accepted byte")
        session.send(F1 + b".", "Stop recording", expect_output=b"Recorded")
        session.send(F1 + b"-", "Open the macro slots", expect_output=b"Delay(ms)")
        session.expect_current_frame(b"*0 .S    4        400", "slot 0 did not take the recording")
        session.send(CTRL_G, "Open macro list Help with ordinary keys", expect_output=b"[Macro list]")
        session.send(b"\r", "Dismiss Help without changing the slot")
        session.expect_current_frame(b"*0 .S    4        400", "Help changed the slot")
        session.send(b"i", "Inspect the recording", expect_output=b"navigate.file-target")
        session.send(CTRL_G, "Open macro step Help with ordinary keys", expect_output=b"[Macro steps]")
        session.send(b"x" + ESC, "Dismiss Help without deleting the selected step", expect_output=b"navigate.file-target")
        session.send(CTRL_G + b" ", "Reject moving the first step up from Help", expect_output=b"[Macro steps]")
        session.send(DOWN * 2 + b" ", "Delete the superseded Goto from Help")
        session.send(DOWN + b"u", "Move Begin Edit before the retained Goto")
        session.expect_file(original)
        session.send(ESC, "Return to the macro list")
        session.expect_current_frame(b"*0 .S    3        400", "the step list did not change the slot")
        session.send(F5 + bracketed_paste(b"x" * 129), "Reject an oversized macro name")
        session.expect_current_frame(b"Paste exceeds the field limit", "macro name accepted an oversized paste")
        session.send(ESC, "Close the error window")
        session.send(bracketed_paste(b"Discarded"), "Draft a name without applying it",
                     expect_output=b"Discarded")
        session.send(CTRL_G, "Open macro name Help through the fallback", expect_output=b"[StringEdit]")
        session.send(bracketed_paste(b"ignored\r") + ESC, "Ignore paste in Help and restore the draft")
        session.expect_current_frame(b"Discarded", "Help did not restore the macro name draft")
        session.send(ESC, "Cancel the draft macro name")
        session.send(F5 + b"Fixture patch\r", "Name the recording", expect_output=b"patch")
        session.expect_current_frame(b"*0 .S    3        400 Fixture patch", "Rename did not name the slot")
        session.send(F9 + bracketed_paste(b"recording.json\r"), "Reject a newline in the store path")
        session.expect_current_frame(b"Paste contains control characters", "macro store accepted a pasted newline")
        session.send(ESC, "Close the error window")
        session.send(bracketed_paste(b"recording.json"), "Draft the accepted store path",
                     expect_output=b"recording.json")
        if destination.exists():
            session.fail("pasting the store path published a macro without confirmation")
        session.send(b"\r", "Store the recording to a new path", commit_path=destination)
        saved_recording = destination.read_bytes()
        session.expect_current_frame(b" 0 .S    3        400 recording.json", "Store did not name the slot")
        session.send(F9 + b"new.json\x1b[6~", "Open successful store path history", expect_output=b"History")
        session.send(b"\r", "Recall the path without storing", expect_output=b"\x1b[?25h")
        session.send(b"\r", "Refuse to replace the stored macro")
        if destination.read_bytes() != saved_recording or (directory / "new.json").exists():
            session.fail("recalling a store path published a macro")
        session.send(ESC, "Close the error window")
        session.send(ESC, "Cancel the macro filename")
        session.send(ESC, "Close the macro list")
        session.send(ESC, "Discard the original staged edit")
        session.expect_file(original)
        # One write on purpose: the keys and the paste can arrive while the
        # analysis refresh after the discard still runs, and the editor must
        # replay the paste after the keys that open the prompt (#1031).
        session.send(F1 + b"-" + END + F10 + bracketed_paste(b"recording.json\x13"),
                     "Reject control input in the load path", expect_output=b"Load macro from file")
        session.expect_current_frame(b"Paste contains control characters",
                                     "the load prompt lost or accepted the typed-ahead paste")
        session.send(ESC, "Close the error window")
        session.send(bracketed_paste(b"recording.json"), "Draft the load path without loading",
                     expect_output=b"recording.json")
        session.expect_current_frame(b"Load macro from file", "pasting the path submitted the load prompt")
        session.send(b"\r", "Load the stored recording into slot 8")
        session.expect_current_frame(b" 8 .S    3        400 recording.json", "Load did not fill slot 8")
        session.send(F10 + b"\x1b[6~", "Open successful load path history", expect_output=b"History")
        session.send(b"\r", "Recall the load path without loading the macro", expect_output=b"\x1b[?25h")
        session.send(b"\r", "Explicitly load the stored path")
        session.expect_current_frame(b" 8 .S    3        400 recording.json", "Load changed the slot columns")
        session.send(b"\r", "Play slot 8 into an ordinary edit", expect_output=b"3 commands")
        session.expect_file(original)
        session.send(F9, "Save the replayed edit explicitly", commit_path=path)
        session.send(F10, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(b"A\xfeCD")

    script = json.loads(destination.read_text())
    ids = [step["id"] for step in script["commands"]]
    if ids != ["edit.begin", "navigate.file-target", "edit.write-byte"]:
        raise SmokeFailure(f"unexpected recorded commands: {ids!r}")
    if script.get("name") != "Fixture patch":
        raise SmokeFailure("the stored macro lost its name")
    if script.get("playback") != {"delay_ms": 400, "stop_on_search_miss": True}:
        raise SmokeFailure(f"the stored macro lost the columns of slot 0: {script.get('playback')!r}")
    script["inspect"] = {"offset": 0, "length": len(original)}
    destination.write_text(json.dumps(script))
    identical = directory / "independent.bin"
    identical.write_bytes(original)
    result = subprocess.run(
        [binary, "--replay-commands", destination, identical],
        capture_output=True, check=True, timeout=10,
    )
    replay = json.loads(result.stdout)
    if replay["bytes"] != list(b"A\xfeCD") or identical.read_bytes() != original:
        raise SmokeFailure("headless replay differs from the terminal recording")


    # Start at a different explicit offset. The saved initial state takes
    # precedence and the first interactive F9 is still the only disk write.
    startup = directory / "startup.json"
    # Remove the Goto so only the recorded initial offset can
    # override --offset and choose the byte written below.
    startup.write_text(json.dumps({**script, "commands": [script["commands"][0], script["commands"][2]]}))
    # --replay-offset replaces the recorded offset of a headless replay
    # (MAC-05); the input stays unchanged.
    result = subprocess.run(
        [binary, "--replay-commands", startup, identical, "--replay-offset", "2"],
        capture_output=True, check=True, timeout=10,
    )
    if json.loads(result.stdout)["bytes"] != list(b"AB\xfeD") or identical.read_bytes() != original:
        raise SmokeFailure("--replay-offset did not move the headless replay")
    with PtySession(
        binary, identical, "startup macro",
        editor_options=("--offset", "3", "--macro", startup.name),
    ) as session:
        # The first quiet startup frame can still be Analyze.
        session.wait_until(
            lambda lines, _: any("2 commands" in line for line in lines),
            "the explicit startup macro did not run",
        )
        session.expect_file(original)
        session.send(F9, "Save the startup macro edit explicitly", commit_path=identical)
        session.send(F10, "Exit from view", expect_exit=True)
        session.finish()
        session.expect_file(b"\xfeBCD")

    # --replay-offset also replaces the recorded offset of --macro.
    moved = directory / "startup-moved.bin"
    moved.write_bytes(original)
    with PtySession(
        binary, moved, "startup macro at a given offset",
        editor_options=("--macro", startup.name, "--replay-offset", "1"),
    ) as session:
        session.wait_until(
            lambda lines, _: any("2 commands" in line for line in lines),
            "the moved startup macro did not run",
        )
        session.expect_file(original)
        session.send(F9, "Save the moved startup macro edit", commit_path=moved)
        session.send(F10, "Exit from view", expect_exit=True)
        session.finish()
        session.expect_file(b"A\xfeCD")

    failed = directory / "startup-fail.bin"
    failed.write_bytes(original)
    script["commands"].append({"id": "edit.delete-bytes", "arguments": {"length": 100}})
    destination.write_text(json.dumps(script))
    with PtySession(
        binary, failed, "failed startup macro",
        editor_options=("--mode", "hex", "--macro", destination.name), wait_for_startup=False,
    ) as session:
        session.finish(expected_status=1)
        if b"startup macro: command 4 (edit.delete-bytes)" not in session.output:
            session.fail("startup macro error did not identify the failed step")
        session.expect_file(original)


def kitty_modifier_help(binary: Path, directory: Path) -> None:
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "Kitty keyboard modifier events", kitty_keyboard=True) as session:
        session.send(F4 + F2, "Select Hex")
        session.send(b"\x1b[47;5u", "Open editor Help with Kitty Ctrl+/", expect_output=b"[Hex]")
        session.send(KITTY_ESC, "Close editor Help")
        session.send(b"\x1b[57441u", "Press left Shift", expect_output=b"Insert")
        session.send(b"\x1b[57447u", "Press right Shift", require_output=False)
        session.send(b"\x1b[57441;2:3u", "Release left Shift", require_output=False)
        before = len(session.output)
        session.send(b"\x1b[57447;2:3u", "Release right Shift", expect_output=b"Mode")
        if b"Insert" in session.output[before:]:
            session.fail("releasing both Shift keys did not restore the regular bar")
        if sys.platform == "darwin":
            session.send(b"\x1b[1;9B", "Cmd+Down goes to the last file byte", expect_output=b"3FF")
        session.send(b"\x1b[57444;9u", "Press Cmd", require_output=False)
        if sys.platform == "darwin":
            session.send(UP, "A held Cmd plus Up returns to the first file byte", expect_output=b"000")
        session.send(b"\x1b[57444;9:3u", "Release Cmd", require_output=False)
        session.send(b"\x1b[57443u", "Press Option", expect_output=b"String")
        session.send(b"\x1b[57442;7u", "Press Ctrl with Option held", expect_output=b"MIT")
        session.send(b"\x1b[105;7u", "I hides the license panel while both are held", expect_output=b"PutBlk")
        session.send(b"\x1b[13;7u", "The next key shows the panel again", expect_output=b"MIT")
        session.send(b"\x1b[57443;7:3u", "Release Option to hide the panel", expect_output=b"GetBlk")
        session.send(b"\x1b[57442;5:3u", "Release Ctrl", require_output=False)
        session.send(b"\x1b[57442u", "Press Ctrl", expect_output=b"Base")
        # ReRead and Mode share a cell. The redraw can emit only "Mod".
        # Every cell in Search differs from the Ctrl layer's Other slot.
        session.send(b"\x1b[O", "Lose focus while Ctrl is held", expect_output=b"Search")
        session.send(b"\x1b[27u", "Exit from view", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        push = session.output.find(b"\x1b[>15u")
        pop = session.output.find(b"\x1b[<1u")
        if not 0 <= push < pop < session.output.find(b"\x1b[?1049l"):
            session.fail("keyboard mode was not pushed and popped inside the alternate screen")
        if session.output.count(b"\x1b[?1004h") != 1 or session.output.count(b"\x1b[?1004l") != 1:
            session.fail("focus reporting was not acquired and released exactly once")


def macos_command_arrows(binary: Path, directory: Path) -> None:
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "macOS Cmd arrows on a legacy VT") as session:
        session.send(F4 + F2, "Select Hex")
        session.send(b"\x1b[1;9B", "Cmd+Down goes to the last file byte", expect_output=b"3FF")
        session.send(b"\x1b[1;9A", "Cmd+Up returns to the first file byte", expect_output=b"000")
        session.send(F10, "Exit from view", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)


def overwrite_nibbles(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    original = b"\x93" * 1024
    for mode in ("hex", "decode"):
        for low in (False, True):
            path = directory / f"{mode}-{'low' if low else 'high'}.bin"
            path.write_bytes(original)
            mtime = path.stat().st_mtime_ns
            with PtySession(
                binary, path, "overwrite one nibble without repainting the viewport",
                editor_options=("--mode", mode, "--arch", "x86-64", "--raw"),
            ) as session:
                session.resize(100, 50)
                session.send(F3, "Begin editing", expect_output=b"\x1b[?25h")
                if low:
                    session.send(RIGHT, "Move to the low nibble")
                before = len(session.output)
                session.send(b"2" if low else b"5", "Overwrite one digit")
                delta = session.output[before:]
                written_rows = {
                    int(row) for row in re.findall(rb"\x1b\[([0-9]+);[0-9]+H", delta)
                }
                # A completed byte advances the caret and can update the title,
                # the Hex glyph or the Decode operands. All other rows are stable.
                expected_rows = {1, 2, 3} if mode == "decode" and low else {1, 2}
                if b"\x1b[2J" in delta or len(delta) > 256 or written_rows - expected_rows:
                    session.fail(f"editing one nibble changed unrelated cells: {delta!r}")
                if b"\x1b[?25h" in delta or b"\x1b[?25l" in delta:
                    session.fail("editing one nibble reset the active caret's visibility")
                session.expect_file(original)
                if not low:
                    before = len(session.output)
                    session.send(b"g ", "Ignore non-hex characters without hiding the high digit",
                                 require_output=False)
                    if len(session.output) != before:
                        session.fail("non-hex characters changed the preview or caret")
                if mode == "hex" and not low:
                    before = len(session.output)
                    session.send(BACKSPACE, "Keep the pending high digit at offset zero", require_output=False)
                    if len(session.output) != before:
                        session.fail("Backspace at offset zero changed the preview or caret")
                if not low:
                    screen = TerminalScreen(100, 50)
                    screen.feed(session.output)
                    draft, caret = screen.lines()[:-2], screen.cursor()
                    before = len(session.output)
                    session.send(PASTE, "Reject pasted commands without clearing the high digit",
                                 expect_output=b"Paste rejected")
                    screen.feed(session.output[before:])
                    if (screen.lines()[:-2], screen.cursor()) != (draft, caret):
                        session.fail("rejected paste changed the document preview or caret")
                    session.expect_file(original, mtime_ns=mtime)
                before = len(session.output)
                session.send(
                    F9, "Save without typing the other digit", commit_path=path, expect_output=b"Quit",
                )
                saved = session.output[before:]
                save_rows = {
                    int(row) for row in re.findall(rb"\x1b\[([0-9]+);[0-9]+H", saved)
                }
                # Save can restore the row covered by the paste notice and update the footer.
                notice_rows = {49} if not low else set()
                if b"\x1b[2J" in saved or save_rows - (expected_rows | notice_rows | {50}):
                    session.fail(f"F9 save repainted unrelated rows: {sorted(save_rows)}")
                session.expect_file((b"\x92" if low else b"\x53") + original[1:])
                session.send(F10, "Exit from view", expect_exit=True)
                session.finish()


def xor_edit_patterns(binary: Path, directory: Path) -> None:
    directory.mkdir()
    original = bytes.fromhex("00 01 7F 80 AA 55 FE FF 41 42 43 44")
    expected = bytes.fromhex("00 01 7F D1 F0 55 FE FF 41 42 43 44")
    for mode in ("hex", "decode"):
        path = directory / f"xor-{mode}.bin"
        path.write_bytes(original)
        other = directory / f"next-{mode}.bin"
        other.write_bytes(original)
        with PtySession(binary, path, f"XOR pattern in {mode} edit",
                        additional_files=(other.name,),
                        editor_options=("--mode", mode, "--offset", "3", "--raw")) as session:
            session.send(F3, "Begin byte editing")
            session.send(F8, "Open the XOR pattern", expect_output=b"XOR string")
            session.send(b"QZ\r", "Accept the pattern separately from applying it")
            session.expect_file(original)
            session.send(F8, "Apply at offset 3")
            session.expect_file(original)
            session.send(F9, "Save the exact edit", commit_path=path, expect_output=b"Quit")
            session.expect_file(expected)
            session.send(F3, "Start a new edit")
            session.send(b"\x1b[19;5~", "Ctrl+F8 reopens the accepted pattern", expect_output=b"XOR string")
            session.send(ESC, "Leave the accepted pattern in place")
            session.send(F8, "Apply the retained pattern")
            session.send(ESC, "Discard the second transaction")
            session.expect_file(expected)
            session.open_file(b"\x1b[24;5~", "Ctrl+F12 switches to the next argument", other.name)
            session.send(F3, "Begin editing the second file")
            session.send(F8, "Apply the same session pattern in the next file")
            session.send(F9, "Save the second file", commit_path=other, expect_output=b"Quit")
            if other.read_bytes() != expected:
                session.fail("XOR in the second file did not apply at its configured startup offset")
            session.expect_file(expected)
            session.send(F10, "Exit", expect_exit=True)
            session.finish()


def utf8_edit_across_hex_rows(binary: Path, directory: Path) -> None:
    """H25-02. Edit the continuation at 20h through a change in row width."""

    def check(width: int, glyph: str, digits: str, column: int | None = None) -> None:
        stride = 32 if width == 160 else 16
        row = 32 // stride + 1
        start = 14 + 3 * stride

        # Each key of one action can have a frame of its own.
        def shown(lines: tuple[str, ...], caret: tuple[int, int]) -> bool:
            return (lines[row - 1][start:start + stride] == "A" * (stride - 1) + glyph
                    and lines[row][start:start + 2] == ".Z"
                    and "00000020:" in lines[row] and lines[row][13:18] == digits + " 5A"
                    and column in (None, caret[1]) and (column is None or caret[0] == row))

        session.wait_until(
            shown,
            f"expected {glyph} with the bytes {digits} 5A and the caret at column {column}",
            width=width,
        )

    directory.mkdir()
    path = directory / "split.bin"
    original = b"A" * 31 + b"\xc3\xa9Z"
    expected = b"A" * 31 + b"\xc3\xb1Z"
    path.write_bytes(original)
    stamp = path.stat().st_mtime_ns
    options = ("--mode", "hex", "--offset", "0")
    with PtySession(binary, path, "Edit a UTF-8 continuation", editor_options=options) as session:
        session.resize(160, HEIGHT)
        session.send(ALT_F8 + END + b"\r" + DOWN + F3, "Edit the first byte on row two")
        check(160, "é", "A9", 13)
        session.send(b"B", "Preview B9 on the next row")
        check(160, "ù", "B9", 14)
        session.resize(80, HEIGHT)
        check(80, "ù", "B9", 14)
        session.send(b"1", "Finish B1 and advance to Z")
        check(80, "ñ", "B1", 16)
        session.resize(160, HEIGHT)
        check(160, "ñ", "B1", 16)
        session.discard_hex_edit("Restore both rows")
        check(160, "é", "A9")
        session.expect_file(original, mtime_ns=stamp)
        session.send(F3 + b"B1", "Repeat the replacement at 20h")
        check(160, "ñ", "B1", 16)
        session.expect_file(original, mtime_ns=stamp)
        session.send(F9, "Commit only B1", commit_path=path)
        session.send(F10, "Exit after the save", expect_exit=True)
        session.finish()
        session.expect_file(expected)
    stamp = path.stat().st_mtime_ns
    with PtySession(binary, path, "Reopen in narrow Hex", editor_options=options) as session:
        session.send(ALT_F8 + END + b"\r", "Display the saved character")
        check(80, "ñ", "B1")
        session.send(F10, "Exit without changing the saved bytes", expect_exit=True)
        session.finish()
        session.expect_file(expected, mtime_ns=stamp)


def hex_translation_tables(binary: Path, directory: Path) -> None:
    def expect_glyphs(session: PtySession, glyphs: str) -> None:
        # Tab can draw the character caret before the following overwrite
        # has reached the recovery journal and the Hex row.
        session.wait_until(
            lambda rows, _: rows[1][62:].startswith(glyphs),
            f"expected Hex glyphs {glyphs!r} in the character column",
        )

    def expect_word(session: PtySession, row: int, column: int, word: str, digit: int) -> None:
        session.wait_until(
            lambda rows, caret: rows[row][column:column + 4] == word and caret == (row, column + digit),
            f"expected {word} with the caret on digit {digit} at {row},{column}",
        )

    def reopen(path: Path, expected: bytes, digits: str) -> None:
        stamp = path.stat().st_mtime_ns
        with PtySession(binary, path, "Reopen translated save as raw bytes",
                        editor_options=("--mode", "hex", "--offset", "0")) as session:
            session.wait_for_screen(digits, "wrong bytes after reopening the saved file")
            session.send(F10, "Exit the reopened file", expect_exit=True)
            session.finish()
            session.expect_file(expected, mtime_ns=stamp)

    directory.mkdir()
    path = directory / "table.bin"
    original = b"AB" + "é€".encode() + b"CD"
    path.write_bytes(original)
    opening_mtime = path.stat().st_mtime_ns
    header = b"HiewXlat\0".ljust(14, b"\0") + b"\x05\x40"
    name = b"Fixture map".ljust(16, b"\0")
    identity = bytes(range(256))
    output = bytearray(identity)
    output[ord("A")] = ord("x")
    output[ord("B")] = ord("y")
    input_map = bytearray(identity)
    input_map[ord("q")] = ord("B")
    (directory / "hiew.xlt").write_bytes(header + name + output + input_map + identity)
    ini = directory / "tables.ini"
    ini.write_text("[HiewIni 5.03]\n", encoding="ascii")

    with PtySession(binary, path, "Hex Alt+F8 display, one-byte input, and persistence",
                    editor_options=("--mode", "hex", "--ini", ini.name)) as session:
        session.send(ALT_F8, "Open the Hex table chooser", expect_output=b"Select table")
        session.send(END + b"\r", "Select Utf-8", expect_output="é.€..".encode())
        expect_glyphs(session, "ABé.€..CD")
        session.expect_file(original, mtime_ns=opening_mtime)
        session.send(ALT_F8 + HOME + DOWN + b"\r", "Select the generated XLT")
        expect_glyphs(session, "xy")
        session.send(F3, "Start Hex editing", expect_output=b"EDITMODE")
        session.send(ALT_F8, "Open the edit table chooser", expect_output=b"Fixture map")
        session.send(HOME + ESC, "Discard a different table selection")
        session.send(b"\tq", "Write q through the XLT input map", expect_output=b"42")
        expect_glyphs(session, "yy")
        session.expect_file(original, mtime_ns=opening_mtime)
        session.send(F9, "Store only the mapped byte", commit_path=path, expect_output=b"Quit")
        expected = b"B" + original[1:]
        session.expect_file(expected)
        session.send(F10, "Exit after the save", expect_exit=True)
        session.finish()
        session.expect_file(expected)

    # H03-01. Change the mapping inside a transaction. Canceling the edit
    # restores its bytes, while the confirmed display table stays active.
    path = directory / "xlt-edit.bin"
    original = b"ABCD"
    path.write_bytes(original)
    opening_mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "Hex XLT inside EDITMODE",
                    editor_options=("--mode", "hex", "--ini", ini.name)) as session:
        session.send(F3 + ALT_F8 + HOME + DOWN + b"\r", "Confirm XLT during the edit")
        expect_glyphs(session, "xyCD")
        session.send(b"\tq", "Encode the new character with the selected input map")
        expect_glyphs(session, "yyCD")
        session.discard_hex_edit("Discard the mapped byte")
        expect_glyphs(session, "xyCD")
        session.expect_file(original, mtime_ns=opening_mtime)
        session.send(F3 + ALT_F8 + HOME + b"\r", "Switch back to As Is in EDITMODE")
        expect_glyphs(session, "ABCD")
        session.send(ALT_F8 + DOWN + b"\r", "Apply the XLT again before saving")
        session.send(b"\tq", "Overwrite only the first byte")
        expect_glyphs(session, "yyCD")
        session.expect_file(original, mtime_ns=opening_mtime)
        session.send(F9, "Commit one translated byte", commit_path=path)
        session.send(F10, "Exit the saved XLT edit", expect_exit=True)
        session.finish()
        session.expect_file(b"BBCD")
    reopen(path, b"BBCD", "42 42 43 44")

    # H25-02. The C3 at the end of row one needs the A9 on row two.
    path = directory / "utf8.bin"
    original = bytes.fromhex("41 d096 42 c3a9 43 e282ac 44 f09f9982 c3 a9 45 ff 46 c2 47 80 48 c2")
    path.write_bytes(original)
    opening_mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "UTF-8 across Hex rows",
                    editor_options=("--mode", "hex")) as session:
        session.send(ALT_F8 + END + b"\r", "Select Utf-8 with a split sequence")
        session.wait_until(
            lambda rows, _: [row[62:78].rstrip() for row in rows[1:3]]
            == ["AЖ.Bé.C€..D?...é", ".E.F.G.H."],
            "the UTF-8 lead cell, fallback or continuation moved a byte",
        )
        session.send(F10, "Exit after viewing the original bytes", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=opening_mtime)

    # H25-03. The two leading zeros in the last word have no backing byte.
    path = directory / "words.bin"
    original = bytes.fromhex("4100 e900 4200 3401 1004 00d8 ffff 4300 4400 4500 46")
    path.write_bytes(original)
    opening_mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "Hex Unicode OEM partial word",
                    editor_options=("--mode", "hex")) as session:
        session.send(ALT_F8 + END + UP + b"\r", "Select Unicode OEM/Even")
        session.wait_until(
            lambda rows, _: rows[2][13:32] == "0044 0045 0046     ",
            "the last word needs a zero high byte only in the digit column",
        )
        session.send(F5 + b"14\r" + F3, "Edit the last physical byte")
        expect_word(session, 2, 23, "0046", 2)
        session.send(b"5", "Preview the high nibble of the existing byte")
        expect_word(session, 2, 23, "0056", 3)
        session.send(b"A", "Complete the final byte")
        session.discard_hex_edit("Cancel both digits of the last byte")
        session.wait_until(lambda rows, _: rows[2][23:27] == "0046",
                           "Esc did not restore the last word")
        session.expect_file(original, mtime_ns=opening_mtime)
        session.send(F3 + b"5A", "Overwrite only the final byte")
        session.wait_until(lambda rows, _: rows[2][23:27] == "005A",
                           "the last word gained an editable high byte")
        session.expect_file(original, mtime_ns=opening_mtime)
        session.send(F9, "Save the byte without its display padding", commit_path=path)
        expected = original[:-1] + b"\x5a"
        session.expect_file(expected)
        session.send(F10, "Exit after the save", expect_exit=True)
        session.finish()
        session.expect_file(expected)
    reopen(path, expected, "44 00 45 00-5A")

    # H25-01. Little-endian display order does not change write order.
    path = directory / "selected.bin"
    path.write_bytes(original)
    opening_mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "Unicode OEM physical byte progression",
                    editor_options=("--mode", "hex")) as session:
        session.send(ALT_F8 + END + UP + b"\r" + F3, "Start editing byte zero")
        expect_word(session, 1, 13, "0041", 2)
        session.send(b"5", "Preview the first digit of byte zero")
        expect_word(session, 1, 13, "0051", 3)
        session.send(b"2", "Complete 52 and advance to byte one")
        expect_word(session, 1, 13, "0052", 0)
        session.discard_hex_edit("Discard the replacement")
        session.wait_until(lambda rows, _: rows[1][13:17] == "0041",
                           "Esc did not restore the first word")
        session.expect_file(original, mtime_ns=opening_mtime)
        session.send(F3 + b"52", "Repeat the same replacement")
        session.send(F9, "Save byte zero", commit_path=path)
        expected = b"\x52" + original[1:]
        session.send(F10, "Exit after the save", expect_exit=True)
        session.finish()
        session.expect_file(expected)
    reopen(path, expected, "52 00 E9 00")

    # A character covers a word, but the Hex digits still select bytes.
    for width, col in ((80, 54), (160, 94)):
        path = directory / f"word-input-{width}.bin"
        original = b"A\x04A\x04A\x04"
        expected = b"X\0Y\0A\x04"
        path.write_bytes(original)
        stamp = path.stat().st_mtime_ns
        with PtySession(binary, path, f"Unicode OEM character entry at {width}",
                        editor_options=("--mode", "hex", "--offset", "0")) as session:
            if width != WIDTH:
                session.resize(width, HEIGHT)
            session.send(ALT_F8 + END + UP + b"\r" + F3 + b"\tX", "Replace the first word")
            frame = session.wait_for_screen("0058 0441 0441", "first word was split", width=width)
            if frame.cursor() != (1, col + 1) or frame.lines()[1][13:27] != "0058 0441 0441":
                session.fail("one character did not replace one word and advance one cell")
            session.send(b"Y" + BACKSPACE, "Restore the previous complete word")
            session.wait_for_screen("0058 0441 0441", "Backspace restored only half a word", width=width)
            session.send(LEFT + F3, "Restore the first word with F3")
            session.wait_for_screen("0441 0441 0441", "F3 left a dirty half-word", width=width)
            session.send(HOME + b"XY\x1a", "Undo one complete character")
            session.wait_for_screen("0058 0441 0441", "Undo split a character", width=width)
            session.send(b"\x19", "Redo one complete character")
            session.wait_for_screen("0058 0059 0441", "Redo split a character", width=width)
            session.discard_hex_edit("Cancel the word edits")
            session.expect_file(original, mtime_ns=stamp)
            session.send(F3 + b"\tXY", "Repeat the edit from the first byte")
            session.expect_file(original, mtime_ns=stamp)
            session.send(F9, "Commit the character pair", commit_path=path)
            session.expect_file(expected)
            session.send(F10, "Exit the saved file", expect_exit=True)
            session.finish()
            session.expect_file(expected)
        reopen(path, expected, "58 00 59 00-41 04")

    for original, expected in ((b"A\x04B", b"A\x04X"), (b"A\x04B\x04", b"A\x04B\x04X\0")):
        path = directory / f"word-end-{len(original)}.bin"
        path.write_bytes(original)
        stamp = path.stat().st_mtime_ns
        with PtySession(binary, path, "Unicode OEM character at End",
                        editor_options=("--mode", "hex", "--offset", "0")) as session:
            session.send(ALT_F8 + END + UP + b"\r" + F3 + b"\t" + END + b"X",
                         "Edit the partial word or append at an empty word")
            session.send(b"Y" + BACKSPACE, "Append a second character and retract only that append")
            session.expect_file(original, mtime_ns=stamp)
            session.send(F9, "Commit exactly the selected bytes", commit_path=path)
            session.expect_file(expected)
            session.send(F10, "Exit the saved file", expect_exit=True)
            session.finish()
            session.expect_file(expected)



def page_during_edit(binary: Path, directory: Path) -> None:
    directory.mkdir()
    # At 80x25 the first screen holds 23 rows of 16 bytes or 23 alternating
    # one- and three-byte instructions. INC and PUSH are both one byte here.
    original = bytes.fromhex("50 83 C0 01") * 256
    for mode, next_page, back in (("hex", 0x170, 0x161), ("code", 0x2D, 0x2C)):
        path = directory / f"{mode}.bin"
        path.write_bytes(original)
        stamp = path.stat().st_mtime_ns
        options = ("--mode", mode, "--raw", "--arch=x86-32", "--kbd-flush=off")
        with PtySession(binary, path, f"page during {mode} edit", editor_options=options) as session:
            session.send(F3 + b"4", "Change only the high digit")
            session.send(PAGE_DOWN + b"2", "Keep the low digit on the next page")
            session.send(PAGE_UP + b"5A", "Overwrite a byte on the preceding page")
            session.expect_file(original, mtime_ns=stamp)
            session.send(F9, "Save all three edits together", commit_path=path)
            expected = bytearray(original)
            expected[0] = 0x40
            expected[next_page] = (original[next_page] & 0xF0) | 2
            expected[back] = 0x5A
            session.expect_file(bytes(expected))
            session.send(F10, "Exit after paging in edit", expect_exit=True)
            session.finish()
            session.expect_file(bytes(expected))


def hex_eof_append_and_reedit(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "eof.bin"
    original = bytes.fromhex("10 23 45 67 89")
    path.write_bytes(original)
    opening_mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "Hex append and source restore after save",
                    editor_options=("--mode", "hex")) as session:
        session.send(F5 + b"4\r" + F3 + RIGHT + RIGHT, "Enter Hex edit at EOF")
        session.send(b"5", "Stage a new byte with a zero low digit", expect_output=b"50")
        session.send(RIGHT, "Move from the low digit to the new EOF")
        session.expect_file(original, mtime_ns=opening_mtime)
        session.send(F9, "Save the appended byte from EOF", commit_path=path)
        saved = original + b"P"
        session.expect_file(saved)
        saved_mtime = path.stat().st_mtime_ns

        session.send(F3 + BACKSPACE, "Reenter at EOF and restore the last saved byte")
        session.send(b"1" + F3, "Restore the appended byte to its saved value and advance")
        session.send(b"\tFC", "Stage two more bytes from the ASCII column")
        session.expect_file(saved, mtime_ns=saved_mtime)
        session.send(ESC, "Discard the second transaction")
        session.send(F10, "Exit with the timestamp of the completed save", expect_exit=True)
        session.finish()
        session.expect_file(saved, mtime_ns=saved_mtime)


def hex_backspace_pending_digit(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "nibble-return.bin"
    original = bytes(range(16))
    path.write_bytes(original)
    with PtySession(binary, path, "Backspace retains the current high digit and restores the previous byte",
                    editor_options=("--mode", "hex")) as session:
        session.send(F5 + b"1\r" + F3 + b"AAF", "Change byte one and the high digit at byte two")
        session.send(BACKSPACE, "Restore byte one and keep the high digit at byte two", expect_output=b"\x1b[2;18H")
        session.send(b"1", "Confirm the unchanged low digit at byte one")
        session.expect_file(original)
        session.send(F9, "Save the single retained digit", commit_path=path)
        session.expect_file(original[:2] + b"\xf2" + original[3:])
        session.send(F10, "Exit the view", expect_exit=True)
        session.finish()


def hex_pending_digit_at_row_boundary(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    source_directory = directory / "source"
    source_directory.mkdir(parents=True)
    path = source_directory / "boundary.bin"
    held = directory / "held"
    other = directory / "replacement"
    original = b"\x93" * 64
    replacement = b"separate file at the original path"
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "retain a Hex nibble across a row and failed save",
                    editor_options=("--mode", "hex")) as session:
        screen = TerminalScreen(WIDTH, HEIGHT)
        consumed = 0

        def verify_bytes(tail: str, next_byte: str) -> None:
            # A pause in the output can come before the frame that answers the
            # last key, for example while a resize is still being redrawn.
            nonlocal consumed
            deadline = min(session.deadline, time.monotonic() + ACTION_SECONDS)
            while True:
                screen.feed(session.output[consumed:])
                consumed = len(session.output)
                rows = screen.lines()
                if rows[1][55:60] == tail and rows[2][13:15] == next_byte:
                    return
                if time.monotonic() >= deadline:
                    session.fail(f"unexpected contents across the Hex row boundary: {rows[1:3]!r}")
                session.read_available(0.025)

        session.send(F5 + b"E\r" + F3 + b"81A", "Stage a byte and the high digit at the end of the row",
                     expect_output=b"\x1b[2;60H")
        verify_bytes("81 A3", "93")
        session.send(F1, "Open Help over the last digit of the row")
        session.send(ESC, "Cancel Help and return to the same digit", expect_output=b"\x1b[2;60H")
        verify_bytes("81 A3", "93")
        session.send(RIGHT, "Cross to the high digit at the start of the next row",
                     expect_output=b"\x1b[3;14H")
        verify_bytes("81 A3", "93")
        session.send(LEFT, "Return to the edited low digit", expect_output=b"\x1b[2;60H")
        session.send(F3, "Restore the byte from the source and move to the next row",
                     expect_output=b"\x1b[3;14H")
        verify_bytes("81 93", "93")
        session.send(b"B", "Stage only the high digit on the next row", expect_output=b"\x1b[3;15H")
        verify_bytes("81 93", "B3")
        session.expect_file(original, mtime_ns=mtime)

        # Move the containing directory so restoring the path leaves the
        # original file's change time and revision fingerprint intact.
        source_directory.rename(held)
        source_directory.mkdir()
        path.write_bytes(replacement)
        replacement_mtime = path.stat().st_mtime_ns
        session.send(F9, "Refuse to complete the pending edit against a replacement",
                     expect_output=b"the source file changed or was replaced")
        screen.feed(session.output[consumed:])
        if not screen.contains("<bytes unavailable>") or not screen.contains("EDITMODE"):
            session.fail("the source read failure did not leave the transaction open")
        session.expect_file(replacement, mtime_ns=replacement_mtime)
        held_file = held / path.name
        if held_file.read_bytes() != original or held_file.stat().st_mtime_ns != mtime:
            session.fail("the refused save changed the original file")

        source_directory.rename(other)
        held.rename(source_directory)
        session.resize(WIDTH + 1, HEIGHT)
        consumed = len(session.output)
        session.resize(WIDTH, HEIGHT)
        screen = TerminalScreen(WIDTH, HEIGHT)
        if b"\x1b[3;15H" not in session.output[consumed:]:
            session.fail("the failed read lost the pending low-digit caret")
        verify_bytes("81 93", "B3")
        session.expect_file(original, mtime_ns=mtime)
        session.send(ESC, "Discard the retained transaction")
        verify_bytes("93 93", "93")
        session.send(F10, "Exit the unmodified source", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime)
        other_file = other / path.name
        if other_file.read_bytes() != replacement or other_file.stat().st_mtime_ns != replacement_mtime:
            session.fail("discard changed the replacement file")


def search_single_digit(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "search-digit.bin"
    original = b"A\x04B@@"
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "Hex Search zero fills a final low digit",
                    editor_options=("--mode", "hex")) as session:
        session.send(F7, "Open Hex Search")
        session.send(b"4", "Preview 40 while the low digit is still editable", expect_output=b"40")
        session.send(b"\r", "Find the first exact byte at offset three", expect_output=b"\x1b[1;61H\x1b[38;5;0;48;5;7m3")
        session.send(SHIFT_F7, "Repeat the same byte at offset four", expect_output=b"\x1b[1;61H\x1b[38;5;0;48;5;7m4")
        session.send(F10, "Exit without editing", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime)


def tab_assembly(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "tab-editor.bin"
    original = b"\x90" * 256
    path.write_bytes(original)
    with PtySession(
        binary, path, "Tab edits the decoded instruction",
        editor_options=("--mode", "decode", "--arch", "x86-64", "--raw"),
    ) as session:
        session.send(F3, "Begin Decode editing")
        session.send(b"\t", "Tab opens the assembler", expect_output=b"CommandSelect: Off")
        session.send(PAGE_UP + bracketed_paste(b"int3x") + LEFT + b"\x1bx", "Trim a pasted instruction")
        session.send(bracketed_paste(b"\r" + F10), "Reject pasted commands in the assembler",
                     expect_output=b"control characters")
        session.expect_file(original)
        session.send(ESC, "Dismiss the clipboard error")
        session.send(b"\r", "Stage INT3", expect_output=b"CC")
        session.send(ESC, "Leave the assembler")
        session.expect_file(original)
        session.send(F9, "Save the assembled byte", commit_path=path)
        session.expect_file(b"\xcc" + original[1:])
        session.send(F10, "Exit from view", expect_exit=True)
        session.finish()



def decode_cancel_origin(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "cancel.exe"
    original = pe_fixture_bytes()
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "Decode Escape restores the entry byte",
                    editor_options=("/Oc=200",)) as session:
        for move, suffix in ((b"57", "201"), (DOWN, "202")):
            session.send(F3, "Enter Decode edit", expect_output=b"EDITMODE")
            session.wait_until(
                lambda rows, _caret: "EDITMODE a64 PE+ 00000000`00000200" in rows[0],
                "Decode edit did not start at the original physical byte",
            )
            session.send(move, "Change a byte or move to the next instruction")
            session.wait_until(
                lambda rows, _caret: f"EDITMODE a64 PE+ 00000000`00000{suffix}" in rows[0],
                "the edit did not move to the expected physical byte",
            )
            session.send(ESC, "Discard and show the original mapped byte")
            session.wait_until(
                lambda rows, _caret: "FWO -------- a64 PE+.00000001`40001000" in rows[0]
                and "EB04" in rows[1],
                "Decode discard did not restore the title and first instruction",
            )
            session.expect_file(original, mtime_ns=mtime)
        session.send(F10, "Exit the unchanged file", expect_exit=True)
        session.finish()


def decode_header_nop(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "nop-header.exe"
    original = pe_fixture_bytes()
    expected = b"\x90\x90" + original[2:]
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "Decode header NOP preserves edit coordinates",
                    editor_options=("--mode", "decode")) as session:
        for discard in (True, False):
            session.send(F3, "Enter Decode edit at the start of the PE32+ image", expect_output=b"EDITMODE")
            session.send(b"\x1b[1;3Q", "Alt+F2 fills the selected instruction with NOPs")
            session.wait_until(
                lambda rows, _caret: (
                    "EDITMODE a64 PE+ 00000000`00000000" in rows[0]
                    and "9090" in rows[1] and "nop" in rows[1] and "[rax],al" in rows[2]
                ),
                "the NOP overwrite did not retain the x86-64 decoder, cursor, and physical rows",
            )
            session.expect_file(original, mtime_ns=mtime)
            if discard:
                session.send(ESC, "Discard and show the original mapped PE32+ view")
                session.wait_until(
                    lambda rows, _caret: "EDITMODE" not in rows[0] and "a64 PE+" in rows[0]
                    and "4D5A" in rows[1],
                    "discard did not restore the mapped PE view and original opcode bytes",
                )
                session.expect_file(original, mtime_ns=mtime)
            else:
                session.send(F9, "Save and re-inspect the changed signature", commit_path=path)
                session.wait_until(
                    lambda rows, _caret: "EDITMODE" not in rows[0] and "PE+" not in rows[0]
                    and "9090" in rows[1],
                    "save did not publish the overwrite and retire the former PE interpretation",
                )
                session.expect_file(expected)
        session.send(F10, "Exit the saved file", expect_exit=True)
        session.finish()


def tall_text_viewport(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "tall.txt"
    lines = [f"Line {row:03} · Text" for row in range(90)]
    lines[48] = "zzzzzzzzz"
    lines[49] = "YYYYYYYYY"
    original = "\n".join(lines).encode()
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "fill every row in a tall Text viewport") as session:
        session.send(F4 + b"\x1bOP", "Select Text", expect_output=b"LnFeed")
        before = len(session.output)
        session.resize(WIDTH, 51)
        if lines[48].encode() not in session.output[before:]:
            session.fail("Text left the last content row blank after resizing")
        session.send(DOWN, "Scroll one line", expect_output=lines[49].encode())
        session.send(ESC, "Exit the unmodified file", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime)


def percentbar_mouse(binary: Path, directory: Path) -> None:
    path, mtime = fixture(directory)
    with PtySession(binary, path, "PercentBar jumps and returns") as session:
        session.send(F4 + F2, "Select Hex")
        session.send(F5 + b"35\r", "Navigate to file offset 35h")
        session.send(b"\x1b[<0;1;13M\x1b[<0;1;13m", "Click the middle track row", expect_output=b"210")
        session.send(b"\x1b[<1;1;13M\x1b[<1;1;13m", "Return with the middle button", expect_output=b"035")
        session.resize(WIDTH, 8)
        session.send(b"\x1b[<0;1;5M\x1b[<0;1;5m", "Click the last track row after resize", expect_output=b"300")
        session.send(BACKSPACE, "Return with Backspace", expect_output=b"035")
        session.send(b"\x1b[<0;1;7M\x1b[<0;1;7m", "Click the separate end marker", expect_output=b"3FF")
        session.send(BACKSPACE, "Return from the end marker", expect_output=b"035")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime)


def empty_percentbar(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "empty.bin"
    path.touch()
    mtime = path.stat().st_mtime_ns
    for mode in ("hex", "text"):
        with PtySession(binary, path, f"Empty {mode} PercentBar", read_only=True,
                        editor_options=("--mode", mode)) as session:
            frame_start = 0
            for width, height in ((WIDTH, HEIGHT), (100, 35)):
                if (width, height) != (WIDTH, HEIGHT):
                    frame_start = len(session.output)
                    session.resize(width, height)
                screen = TerminalScreen(width, height)
                screen.feed(session.output[frame_start:])
                before = screen.lines()
                if "00000000" not in before[0] or "empty.bin" not in before[0]:
                    session.fail(f"empty {mode} did not open at offset zero at {width}x{height}")
                if mode == "hex" and "00000000:" not in before[1]:
                    session.fail("empty Hex did not display the initial offset row")
                if mode == "text" and "LnFeed" not in before[-1]:
                    session.fail("empty Text did not display its line-feed command")

                for row in (0, 1, height // 2, height - 3, height - 2):
                    gestures = (("click", mouse_click(0, row)), ("return", mouse_click(0, row, button=1)))
                    for name, keys in gestures:
                        start = len(session.output)
                        session.send(keys, f"PercentBar {name} at row {row}", require_output=False)
                        screen.feed(session.output[start:])
                        if screen.lines() != before:
                            session.fail(f"empty {mode} changed after {name} at row {row} at {width}x{height}")
            session.send(F10, "Exit the empty file", expect_exit=True)
            session.finish()
            session.expect_file(b"", mtime_ns=mtime)


def native_mouse(binary: Path, directory: Path) -> None:
    path, mtime_ns = fixture(directory)
    enable = (b"\x1b[?1002h", b"\x1b[?1006h")
    disable = (b"\x1b[?1006l", b"\x1b[?1002l")
    click_low = b"\x1b[<0;15;2M"
    wheel_down = b"\x1b[<65;14;2M"

    with PtySession(binary, path, "native mouse byte editing and capture") as session:
        if not all(mode in session.output for mode in enable):
            session.fail("the terminal did not enable normal mouse tracking and SGR coordinates")
        session.send(F5 + b"35\r", "Navigate away from the beginning")
        session.send(b"\x1b[<1;14;2M", "Middle click returns to the navigation origin")
        session.send(F3, "Begin editing")
        session.send(b"11", "Edit byte zero after returning")
        session.send(click_low, "Click the low digit of byte zero")
        session.send(b"A", "Replace just that digit")
        session.send(wheel_down, "Advance one rendered Hex row with the wheel")
        session.send(b"D3", "Edit byte 17")
        session.send(b"\x1bOP", "Open edit Help")
        session.send(click_low + wheel_down, "Ignore pointer input while Help is active", require_output=False)
        session.send(ESC, "Close Help")
        session.send(b"B2", "Edit the next byte with the cursor left in place")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(F9, "Commit exactly the three touched bytes", commit_path=path)
        expected = bytearray(FIXTURE_BYTES)
        expected[0], expected[17], expected[18] = 0x1A, 0xD3, 0xB2
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit and release the mouse", expect_exit=True)
        session.finish()
        for start, end in zip(enable, reversed(disable)):
            if session.output.rfind(end) <= session.output.find(start):
                session.fail(f"mouse protocol was not restored after enabling {start!r}")

    config = directory / "mouse-off.ini"
    config.write_text("[HiewIni 5.03]\nMouse = Off\n")
    with PtySession(binary, path, "INI disables native mouse capture",
                    editor_options=("--mode", "hex", "--ini", config.name)) as session:
        session.send(F3, "Begin editing with mouse capture disabled")
        session.send(b"\x1b[<0;18;2M", "Ignore an injected click on the second byte", require_output=False)
        session.send(b"E7", "Edit the first byte using the keyboard")
        session.send(F9, "Save the keyboard edit", commit_path=path)
        expected[0] = 0xE7
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit using the keyboard", expect_exit=True)
        session.finish()
        if any(mode in session.output for mode in enable + disable):
            session.fail("Mouse = Off changed the terminal's mouse protocols")


def mouse_click(column: int, row: int, *, button: int = 0) -> bytes:
    position = f"\x1b[<{button};{column + 1};{row + 1}"
    return (position + "M" + position + "m").encode()


def modal_mouse(binary: Path, directory: Path) -> None:
    path, mtime = fixture(directory)
    with PtySession(binary, path, "mouse in the mode chooser and contextual Help") as session:
        session.send(F4, "Open the mode chooser", expect_output=b"Select mode")
        session.send(mouse_click(37, 11) * 2, "Open Text with two clicks", expect_output=b"LnFeed")
        session.send(F4, "Reopen the mode chooser", expect_output=b"Select mode")
        session.send(mouse_click(52, 9), "Close the chooser without selecting", expect_output=b"LnFeed")

        session.send(F4 + F2, "Switch back to Hex with the keyboard")
        session.send(F7 + b"\t", "Focus the text field in Search")
        session.send(b"\x1bOP", "Open Search Help", expect_output=b"[FindEdit]")
        before = len(session.output)
        # HIEW's FindEdit Help frame starts on row 4, so its [x] is on row 3.
        session.send(mouse_click(74, 3), "Close only Help with the pointer", expect_output=b"\x1b[?25h")
        restored = session.output[before:]
        if b"\x1b[12;14H" not in restored:
            session.fail("closing Help did not restore the Search text-field caret")
        session.send(ESC, "Cancel Search")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime)


def file_list_mouse(binary: Path, directory: Path) -> None:
    path, mtime = fixture(directory)
    alpha = directory / "alpha"
    alpha.mkdir()
    chosen = alpha / "chosen.bin"
    chosen.write_bytes(b"picked one")
    alternate = alpha / "zeta.bin"
    alternate.write_bytes(b"alternate payload")

    with PtySession(binary, path, "mouse in startup Files and History", start_in_picker=True) as session:
        listing = mouse_click(30, 5)
        session.send(listing * 2, "Open a directory with two clicks", expect_output=b"chosen.bin")
        session.open_file(listing * 2, "Open a file with two clicks", "chosen.bin")
        session.expect_current_frame(b"picked one", "opened file contents were not displayed")
        session.send(F9, "Return to Files", expect_output=b">UP---DIR<")
        session.open_file(mouse_click(30, 6) * 2, "Open another file", "zeta.bin")
        session.expect_current_frame(b"alternate payload", "alternate file contents were not displayed")
        session.send(b"\x08", "Open History", expect_output=b"Mode  Offset")
        session.open_file(listing * 2, "Reopen the earlier file from History", "chosen.bin")
        session.expect_current_frame(b"picked one", "history file contents were not displayed")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime)

    argument = directory / "argument.bin"
    argument.write_bytes(b"chosen argument")
    with PtySession(
        binary, path, "mouse in command-line file selection", additional_files=(argument.name,)
    ) as session:
        session.send(b"\x1b[20;5~", "Open the arguments list", expect_output=b"argument.bin")
        session.open_file(mouse_click(39, 5) * 2, "Open the second argument", "argument.bin")
        session.expect_current_frame(b"chosen argument", "argument file contents were not displayed")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime)


def native_cursor(binary: Path, directory: Path, *, record: bool) -> list[list]:
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "native edit and search carets", record=record) as session:
        def expect_input(data: bytes, label: str, *codes: bytes) -> None:
            before = len(session.output)
            # Caret shape and visibility can arrive in separate writes.
            # Wait for the final expected control before checking the whole action.
            session.send(data, label, expect_output=codes[-1])
            output = session.output[before:]
            for code in codes:
                if code not in output:
                    session.fail(f"missing native cursor output {code!r} after {label}")

        expect_input(F3, "Begin Hex edit at the high nibble", b"\x1b[4 q", b"\x1b[2;14H")
        expect_input(b"A", "Advance to the pending byte's low nibble", b"\x1b[2;15H")
        expect_input(b"\x1bOP", "Open Help over the pending edit", b"[HexEdit]", b"\x1b[?25l")
        session.send(bracketed_paste(b"\r" + F9 + ESC), "Ignore pasted keys in Help", require_output=False)
        expect_input(ESC, "Restore the pending low-nibble caret after Help", b"\x1b[4 q", b"\x1b[2;15H")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        expect_input(b"\t", "Switch to the ASCII overwrite column", b"\x1b[2;63H")
        expect_input(ESC, "Discard edit and restore the terminal cursor shape", b"\x1b[0 q", b"\x1b[?25l")
        expect_input(F7, "Open the Search Hex field with a native underline", b"\x1b[4 q", b"\x1b[14;14H")
        expect_input(b"\t", "Move the caret to the text search field", b"\x1b[12;14H")
        expect_input(b"\x1bOP", "Open Help over the active Search field", b"[FindEdit]", b"\x1b[?25l")
        expect_input(b"\r", "Dismiss Help and restore the Search caret", b"\x1b[4 q", b"\x1b[12;14H")
        expect_input(ESC, "Close Search and return to paired byte selection", b"\x1b[0 q", b"\x1b[?25l")
        expect_input(F5, "Open inline Goto at the first body row", b"\x1b[4 q", b"\x1b[2;2H")
        expect_input(ESC, "Close Goto and restore the terminal cursor shape", b"\x1b[0 q", b"\x1b[?25l")
        session.send(b"\x1bOP", "Open contextual Help")
        session.send(ESC, "Close Help")
        session.send(F4, "Open the mode chooser")
        session.send(ESC, "Close the mode chooser")
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        return sanitized_events(session.events, str(path.parent.resolve()))


def cursor_modes(binary: Path, directory: Path) -> None:
    """The caret shows insert mode in fields, and a profile can change or keep it."""
    path, mtime = fixture(directory)
    insert, underline, bar, block, reset = (
        b"\x1b[2~", b"\x1b[4 q", b"\x1b[6 q", b"\x1b[2 q", b"\x1b[0 q")
    with PtySession(binary, path, "insert mode of a field and the last result") as session:
        session.send(F5, "Open Goto in overwrite mode", expect_output=underline)
        session.send(insert, "Insert mode has a block", expect_output=block)
        session.send(insert, "Overwrite mode has the underline", expect_output=underline)
        session.send(insert, "Leave Goto in insert mode", expect_output=block)
        session.send(ESC, "Close Goto and restore the cursor", expect_output=reset)
        session.send(F5, "The next Goto opens in overwrite mode", expect_output=underline)
        session.send(ESC, "Close Goto", expect_output=reset)
        session.send(b"\x1b=", "Open Calculator", expect_output=b" Calculator ")
        session.send(b"5*4\r", "Calculate 14h", expect_output=b"\x1b[13;11H20")
        session.send(b"\x1b[5~$+10\r", "Use the last result", expect_output=b"\x1b[13;11H36")
        session.send(ESC, "Close Calculator", expect_output=reset)
        session.send(F5 + b"$", "Enter the result in Goto", expect_output=b"0000000000000024h")
        session.send(b"\r", "Go to the result", expect_output=reset)
        session.send(ESC, "Exit", expect_exit=True)
        session.finish(check_shell=True)
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime)

    def options(name: str, profile: dict) -> tuple[str, ...]:
        config = directory / f"{name}.json"
        config.write_text(json.dumps({"version": 1, "active": "own", "profiles": {"own": profile}}))
        return ("--config", str(config), "--mode", "hex")

    shapes = options("shapes", {
        "cursor": {"overwrite": "bar", "insert": "underline", "edit": "block"},
        "line_edit_mode": "insert",
    })
    with PtySession(binary, path, "cursor shapes of a profile", editor_options=shapes) as session:
        session.send(F5, "Open Goto in insert mode", expect_output=underline)
        session.send(insert, "Switch this field to overwrite mode", expect_output=bar)
        session.send(ESC, "Close Goto", expect_output=reset)
        session.send(F3, "Edit bytes with their own shape", expect_output=block)
        session.send(ESC, "Leave the edit", expect_output=reset)
        session.send(ESC, "Exit", expect_exit=True)
        session.finish(check_shell=True)
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime)

    for name, keep, environment, shaped in (
        ("always", "always", None, False),
        ("terminal", "windows-terminal", {"WT_SESSION": "test"}, False),
        ("elsewhere", "windows-terminal", None, True),
    ):
        with PtySession(binary, path, f"keep the cursor: {name}",
                        editor_options=options(name, {"cursor": {"keep": keep}}),
                        editor_environment=environment) as session:
            session.send(F5, "Open Goto", expect_output=b"\x1b[?25h")
            session.send(insert + b"7", "Type in insert mode")
            session.send(ESC, "Close Goto", expect_output=b"\x1b[?25l")
            session.send(ESC, "Exit", expect_exit=True)
            changed = any(shape in session.output for shape in (underline, bar, block, reset))
            if changed != shaped:
                session.fail("the profile did not decide who shapes the cursor")
            session.finish(check_shell=True)
            session.expect_file(FIXTURE_BYTES, mtime_ns=mtime)


def hex_exit_caret(binary: Path, directory: Path) -> None:
    """Check the VT stream, including the interval before the next complete screen."""
    original = b"\x6f\x01AB" + b"!" * 124
    for name, width, height, options in (
        ("narrow", 80, 25, ()),
        ("tall", 100, 35, ()),
        ("wide", 160, 25, ()),
        ("classic", 160, 25, ("--hiew-layout",)),
    ):
        path = directory / f"{name}.bin"
        path.write_bytes(original)
        stamp = path.stat().st_mtime_ns
        args = ("--mode", "hex", "--offset", "0", *options)
        with PtySession(binary, path, f"Hex exit caret ({name})", editor_options=args,
                        cursor_status=(2, True)) as session:
            if width != WIDTH:
                session.resize(width, height)

            def leave(key: bytes, selected: bytes, expected: bytes) -> None:
                start = len(session.output)
                reset = b"\x1b[2 q"  # The inherited steady block would cover one digit.
                hide = b"\x1b[?25l"
                byte = b"\x1b[38;5;4;48;5;7m" + selected
                session.send(key, f"Return to the whole byte {selected!r}",
                             commit_path=path if key == F9 else None, expect_output=b"Quit")
                session.wait_for_markers(start, (reset, hide, byte),
                                         lambda code: f"Hex exit omitted {code!r}")
                output = session.output[start:]
                if (output.index(reset) < max(output.index(hide), output.index(byte))
                        or b"\x1b[?25h" in output):
                    session.fail("the terminal exposed a block on one digit before Hex view")
                session.expect_file(expected, mtime_ns=stamp if key == ESC else None)

            def edit(digits: bytes, x: int) -> None:
                start = len(session.output)
                session.send(F3 + digits, f"Edit up to column {x}", expect_output=b"EDITMODE")
                session.wait_for_markers(
                    start, (b"\x1b[4 q", b"\x1b[?25h", f"\x1b[2;{x + 1}H".encode()),
                    lambda code: f"Hex edit omitted {code!r}",
                )

            edit(b"", 13)
            leave(ESC, b"6F", original)
            edit(b"5", 14)
            leave(ESC, b"6F", original)
            edit(b"52", 16)
            leave(F9, b"01", b"R" + original[1:])
            edit(b"4", 17)
            leave(F9, b"41", b"RA" + original[2:])
            session.send(F10, "Exit after repeated editing", expect_exit=True)
            session.finish(check_shell=True)
            session.expect_file(b"RA" + original[2:])


def inherited_cursor(binary: Path, directory: Path) -> None:
    path, mtime = fixture(directory)
    hex_exit_caret(binary, directory)
    with PtySession(binary, path, "restore a hidden bar cursor", cursor_status=(6, False)) as session:
        session.send(F7, "Open Search with the active underline", expect_output=b"\x1b[4 q")
        session.send(ESC, "Close Search and restore the inherited bar", expect_output=b"\x1b[6 q")
        if b"\x1b[0 q" in session.output:
            session.fail("a reported cursor style was replaced with the terminal default")
        session.send(ESC, "Exit and leave the inherited cursor hidden", expect_exit=True)
        session.finish(check_shell=True)
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime)


def inherited_private_modes(binary: Path, directory: Path) -> None:
    path, mtime = fixture(directory)
    with PtySession(
        binary, path, "restore inherited VT modes", kitty_keyboard=True,
        inherited_private_modes=(1049, 2004, 1004, 1003, 1016),
    ) as session:
        def expect_mouse_restored(start: int) -> None:
            output = session.output[start:]
            for current, inherited in [(1002, 1003), (1006, 1016)]:
                reset = output.find(f"\x1b[?{current}l".encode())
                restored = output.find(f"\x1b[?{inherited}h".encode())
                if reset == -1 or restored <= reset:
                    session.fail(f"mouse mode {inherited} was not restored after releasing {current}")

        session.send(F7, "Open Search before suspend", expect_output=b"Forward")
        start = len(session.output)
        session.send_signal(b"S")
        session.wait_stopped()
        session.verify_termios_restored()
        expect_mouse_restored(start)
        start = len(session.output)
        session.send_signal(b"C")
        session.settle(require_output=True, output_marker=(start, b"Forward"))
        for number in (1002, 1006):
            if f"\x1b[?{number}h".encode() not in session.output[start:]:
                session.fail(f"mouse mode {number} was not reacquired on resume")
        start = len(session.output)
        session.send_signal(b"T")
        session.finish(-signal.SIGTERM, check_shell=True)
        expect_mouse_restored(start)
        for number in (1049, 2004, 1004):
            if any(f"\x1b[?{number}{suffix}".encode() in session.output for suffix in ("h", "l")):
                session.fail(f"session modified inherited private mode {number}")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime)


def hex_eof_cursor(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "eof.bin"
    original = b"ABCDE"
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "Hex EOF cursor and overwrite bounds") as session:
        session.send(F4 + F2 + F5 + b"4\r", "Select the last byte of the file")
        session.send(RIGHT, "Select the blank cells beyond the final byte")
        session.send(F3, "Begin edit at EOF", expect_output=b"\x1b[2;29H")
        before = len(session.output)
        session.send(b"G", "Ignore a non-hex digit at EOF", require_output=False)
        if len(session.output) != before:
            session.fail("non-hex input changed the EOF caret or screen")
        session.expect_file(original, mtime_ns=mtime)
        session.send(LEFT, "Move back to the final low digit", expect_output=b"\x1b[2;27H")
        session.send(b"9", "Overwrite the final low digit and move to EOF", expect_output=b"\x1b[2;29H")
        session.send(BACKSPACE, "Restore the last byte from EOF", expect_output=b"\x1b[2;26H")
        session.send(F3, "Restore the last byte and advance to EOF", expect_output=b"\x1b[2;29H")
        session.send(ESC, "Discard and recover the original EOF selection")
        session.expect_file(original, mtime_ns=mtime)
        session.send(F3, "Begin editing again at EOF", expect_output=b"\x1b[2;29H")
        session.send(BACKSPACE + b"5A", "Stage Z at the last byte and advance", expect_output=b"\x1b[2;29H")
        session.expect_file(original, mtime_ns=mtime)
        session.send(F9, "Save the last byte without extending the file", commit_path=path)
        session.expect_file(b"ABCDZ")
        session.send(F10, "Exit the saved view", expect_exit=True)
        session.finish()


def terminal_key_report(binary: Path, directory: Path) -> None:
    path, mtime_ns = fixture(directory)

    def wire(sequence: bytes) -> bytes:
        return b"VT bytes " + sequence.hex(" ").upper().encode("ascii")

    for kitty, answer_attributes in ((True, True), (True, False), (False, False)):
        with PtySession(
            binary,
            path,
            "terminal key diagnostic",
            start_in_picker=True,
            editor_options=("--key-report",),
            kitty_keyboard=kitty,
            answer_keyboard_query=kitty,
            answer_device_attributes=answer_attributes,
        ) as session:
            expected_transport = b"Kitty (CSI-u)" if kitty else b"legacy VT"
            if expected_transport not in session.output:
                session.settle(require_output=True, output_marker=(0, expected_transport))
            if kitty:
                session.send(b"\x1b[57441u", "Press Left Shift", expect_output=b"LeftShift")
                session.send(b"\x1b[57441;2:3u", "Release Left Shift", expect_output=b"Release")
                session.send(b"\x1b[", "Send the first fragment of CSI-u", require_output=False)
                session.send(b"97;3:2u", "Complete a repeat of Alt+A", expect_output=b"Repeat")
                expected_wire = (b"\x1b[57441;2:3u", b"\x1b[97;3:2u")
                associated = b"\x1b[120;5;113:122u"
                session.send(associated, "Decode a shortcut carrying associated text", expect_output=b"CONTROL")
                long_wire = b"\x1b[" + b"0" * 64 + b"57447u"
                session.send(long_wire, "Decode a shortcut over the capture limit", expect_output=b"RightShift")
            else:
                session.send(b"\x1ba", "Legacy Alt+A", expect_output=b"ALT")
                session.send(SHIFT_F7, "Legacy Shift+F7", expect_output=b"F(7)")
                expected_wire = (b"\x1ba", SHIFT_F7)
                associated = None
                long_wire = None
            plain_text = b"\x1b[122u" if kitty else b"z"
            session.send(plain_text, "Report ordinary typing without the character", expect_output=b"omitted")
            option_text = b"\x1b[233;3u" if kitty else b"\x1b" + "é".encode()
            session.send(option_text, "Omit a character produced with Option")
            unknown = b"\x1b[99~"
            session.send(unknown[:3], "Begin an unsupported CSI key", require_output=False)
            session.send(unknown[3:], "Report the unknown key without raw input", expect_output=b"unknown")
            secret = b"paste-must-not-appear"
            session.send(
                b"\x1b[200~" + secret + unknown + b"\x1b\r\x1b[21~\x1b[201~",
                "Report bracketed paste without its bytes",
                expect_output=b"bracketed",
            )
            escape = b"\x1b[27u" if kitty else ESC
            session.send(escape, "Report Esc alone", expect_output=b"code=Esc")
            session.send(escape, "Print the report to the restored terminal", expect_exit=True)
            session.finish()
            restored = session.output.rfind(b"\x1b[?1049l")
            report = session.output[restored:]
            for text in (b"terminal key report", expected_transport, b"code=Esc", b"text key", b"content omitted"):
                if text not in report:
                    session.fail(f"missing report entry {text!r} after terminal restoration")
            if report.count(b"unknown VT sequence (content omitted)") != 1 or wire(unknown) in report:
                session.fail("the diagnostic lost or disclosed an unsupported VT sequence")
            for sequence in (*expected_wire, escape):
                if wire(sequence) not in report:
                    session.fail(f"missing exact shortcut sequence {wire(sequence)!r}")
            if wire(plain_text) in report or (associated is not None and wire(associated) in report):
                session.fail("the diagnostic recorded ordinary or associated text bytes")
            if "é".encode() in session.output or wire(option_text) in report:
                session.fail("the diagnostic exposed non-ASCII text produced with Option")
            if report.count(b"text key (content omitted)") != 2:
                session.fail("the diagnostic did not record both redacted typing events")
            if long_wire is not None and wire(long_wire[:5]) in report:
                session.fail("the diagnostic exceeded the wire capture limit")
            for line in report.splitlines():
                if b"content omitted" in line and b"VT bytes" in line:
                    session.fail("the diagnostic attached wire bytes to a redacted entry")
            if secret in session.output or path.name.encode() in session.output or b"Char('z')" in session.output:
                session.fail("the diagnostic exposed typed, pasted, or file data")
            session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)


def terminal_application_keys(binary: Path, directory: Path) -> None:
    """Startup queries and Shift+F7 as recorded in Terminal.app and iTerm2."""
    directory.mkdir(exist_ok=True)
    path = directory / "repeated.bin"
    original = b"ABC|abc|ABC"
    path.write_bytes(original)
    for name, program, kitty, sequence in (
        ("Terminal.app", "Apple_Terminal", False, b"\x1b[28~"),
        ("iTerm2", "iTerm.app", True, b"\x1b[18:0;2~"),
    ):
        application = {"TERM_PROGRAM": program}
        with PtySession(binary, path, f"Shift+F7 from {name}", editor_options=("--mode", "hex"),
                        kitty_keyboard=kitty, editor_environment=application) as session:
            # Terminal.app prints the end of each query. Nothing of it may stay
            # on the primary screen.
            startup = session.output[:session.output.index(b"\x1b[?1049h")]
            if not startup.startswith(b"\x1b7\x1bP$q q") or not startup.endswith(b"\x1b8\x1b[K"):
                session.fail(f"the editor did not erase its queries: {bytes(startup)!r}")
            session.send(F7 + b"414243\r", "Find the first match")
            session.send(sequence, "Repeat the search with Shift+F7")
            session.wait_until(lambda lines, _: "00000008" in lines[0], f"{name} did not repeat the search")
            session.send(ESC if not kitty else KITTY_ESC, "Exit from view", expect_exit=True)
            session.finish()
            session.expect_file(original)
    # Over a slow connection the release of Esc and of the mouse button arrive
    # after the editor is gone. The shell must get neither.
    late = b"\x1b[27;1:3u\x1b[<0;70;25m"
    with PtySession(binary, path, "Reports that arrive after the end", editor_options=("--mode", "hex"),
                    kitty_keyboard=True, late_input=late) as session:
        session.send(KITTY_ESC, "Exit from view", expect_exit=True)
        session.finish(check_shell=True)
        after = session.output[session.output.rfind(b"\x1b[?1049l"):]
        if b"27;1:3u" in after or b"0;70;25" in after:
            session.fail("the shell got a report of the terminal")
        session.expect_file(original)
    # A terminal that answered during startup can stop answering later. The
    # editor drains late input before restoring the original terminal settings.
    with PtySession(binary, path, "No final device attributes reply", kitty_keyboard=True) as session:
        session.answer_device_attributes = False
        start = len(session.output)
        session.send(F10, "Exit while the terminal is silent", expect_exit=True)
        session.finish(check_shell=True)
        restored = session.output.find(LEAVE_ALTERNATE_SCREEN, start)
        if restored < 0 or b"\x1b[c" not in session.output[restored:]:
            session.fail("the terminal did not receive the closing device attributes query")
        session.expect_file(original)
    # Terminal.app sends the codes of F13 to F20 for Shift with F5 to F12. They are
    # the keys F13 to F20 in other terminals.
    codes = (25, 26, 28, 29, 31, 32, 33, 34)
    for program, first, modifiers in (("Apple_Terminal", 5, "SHIFT"), ("", 13, "0x0")):
        with PtySession(binary, path, "The key report names the shifted keys", start_in_picker=True,
                        editor_options=("--key-report",),
                        editor_environment={"TERM_PROGRAM": program}) as session:
            session.send(b"".join(b"\x1b[%d~" % code for code in codes), "Send eight function keys")
            session.send(ESC, "Report Esc alone", expect_output=b"code=Esc")
            session.send(ESC, "Print the report", expect_exit=True)
            session.finish()
            report = session.output[session.output.rfind(b"\x1b[?1049l"):].decode()
            for slot, code in enumerate(codes, first):
                wire = f"\x1b[{code}~".encode().hex(" ").upper()
                if not re.search(rf"code=F\({slot}\)[^\n]*{modifiers}[^\n]*VT bytes {wire}", report):
                    session.fail(f"the report does not show F{slot} for code {code}: {report!r}")


def legacy_function_key_layers(binary: Path, directory: Path) -> None:
    """Decode all 48 xterm function-key chords: F1-F12 plain, Shift, Alt and Ctrl."""
    path, mtime_ns = fixture(directory)
    codes = {5: 15, 6: 17, 7: 18, 8: 19, 9: 20, 10: 21, 11: 23, 12: 24}
    chords = []
    for parameter, modifiers in ((1, "0x0"), (2, "SHIFT"), (3, "ALT"), (5, "CONTROL")):
        for slot in range(1, 13):
            if slot <= 4:
                final = b"PQRS"[slot - 1:slot]
                wire = b"\x1bO" + final if parameter == 1 else b"\x1b[1;%d" % parameter + final
            elif parameter == 1:
                wire = b"\x1b[%d~" % codes[slot]
            else:
                wire = b"\x1b[%d;%d~" % (codes[slot], parameter)
            chords.append((slot, modifiers, wire))
    with PtySession(binary, path, "Every function key in each modifier layer", start_in_picker=True,
                    editor_options=("--key-report",), editor_environment={"TERM_PROGRAM": ""}) as session:
        for start in range(0, len(chords), 12):
            batch = chords[start:start + 12]
            # The list scrolls, so later layers redraw only the changed cells.
            session.send(b"".join(wire for _, _, wire in batch), "Send one modifier layer",
                         require_output=start == 0, expect_output=b"F(12)" if start == 0 else None)
        session.send(ESC, "Report Esc alone", expect_output=b"Esc")
        session.send(ESC, "Print the report", expect_exit=True)
        session.finish()
        report = session.output[session.output.rfind(b"\x1b[?1049l"):].decode()
        if report.count("key code=F(") != len(chords):
            session.fail(f"the report does not list exactly {len(chords)} function keys: {report!r}")
        for slot, modifiers, wire in chords:
            hex_wire = wire.hex(" ").upper()
            if not re.search(rf"code=F\({slot}\) modifiers=KeyModifiers\({modifiers}\)[^\n]*VT bytes {hex_wire}\r?\n",
                             report):
                session.fail(f"the report does not show F{slot} with {modifiers} for {hex_wire}: {report!r}")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)


def unix_legacy_escape(binary: Path, directory: Path) -> None:
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "legacy Escape followed by a function key") as session:
        session.send(F5 + b"12", "Stage a Goto without accepting it")
        session.send(ESC + F7, "Cancel Goto and immediately open Search", expect_output=b"Text:")
        session.send(ESC + ESC, "Close Search and exit without changing the file", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)


def kitty_modal_modifiers(binary: Path, directory: Path) -> None:
    """Replay the five held layers in the dialog inventory through the PTY."""
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "Held modifiers in dialogs", kitty_keyboard=True,
                    editor_options=("--mode", "hex")) as session:
        def check(name: str, opening: bytes, marker: str, *, ctrl: bool = False,
                  caret: bool = False) -> None:
            session.send(opening, f"Open {name}")
            before, position = session.wait_until(
                lambda rows, _: any(marker in row for row in rows) and "1Help" in rows[-1],
                f"{name} did not open")
            press = b"\x1b[57442u" if ctrl else b"\x1b[57441u"
            release = b"\x1b[57442;5:3u" if ctrl else b"\x1b[57441;2:3u"
            modifier = b"5" if ctrl else b"2"
            for reset, label in ((release, "release"), (b"\x1b[O\x1b[I", "focus change")):
                session.send(press, f"Hold the modifier in {name}", require_output=False)
                # The patch bar keeps Export in both layers. At 80 columns
                # Names has no room for its Shift+F12 slot.
                if name != "patch review":
                    session.wait_until(lambda rows, _: "1Help" not in rows[-1],
                                       f"{name} did not show the held layer")
                session.send(b"\x1b[20;" + modifier + b"~\x1b[27;" + modifier + b"u",
                             f"Modified F9 and Escape leave {name} open", require_output=False)
                session.send(reset, f"Reset {name} by {label}", require_output=False)
                session.send(F1, f"Open ordinary Help after {label} in {name}")
                session.wait_until(lambda rows, _: rows[:-1] != before[:-1],
                                   f"No contextual Help after {label} in {name}")
                session.send(KITTY_ESC, f"Return from {name} Help")
                session.wait_until(lambda rows, cursor: rows == before and (not caret or cursor == position),
                                   f"{label} changed the {name} selection, footer or caret")

        check("Base list", b"\x18", "+00000000", ctrl=True)
        check("Base value", b"1", "║ 1░", ctrl=True, caret=True)
        check("Search Files", KITTY_ESC * 2 + F7 + F10 + b"abc" + LEFT,
              "Query: abc", caret=True)
        check("Names", KITTY_ESC + b"\x1b[24~", "╔═+;═══")
        check("patch review", KITTY_ESC + F3 + b"44A" + CTRL_U, "Was at   Now at")
        session.send(KITTY_ESC, "Return to the pending high nibble")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(F9, "Save once from the document", commit_path=path)
        session.expect_file(b"\x44\xa1" + FIXTURE_BYTES[2:])
        session.send(F10, "Exit after the save", expect_exit=True)
        session.finish(check_shell=True)


def kitty_files_history_layers(binary: Path, directory: Path) -> None:
    """Hold Ctrl, Alt and Shift in Files and History, which show HIEW's layers."""
    path, mtime_ns = fixture(directory)
    other = directory / "other.bin"
    other_bytes = bytes(range(256)) * 3
    other.write_bytes(other_bytes)
    other_mtime = other.stat().st_mtime_ns
    ctrl, ctrl_up = b"\x1b[57442u", b"\x1b[57442;5:3u"
    alt, alt_up = b"\x1b[57443u", b"\x1b[57443;3:3u"
    shift, shift_up = b"\x1b[57441u", b"\x1b[57441;2:3u"
    with PtySession(binary, path, "Held layers in Files and History", kitty_keyboard=True) as session:
        def bar(text: str, failure: str) -> tuple[str, ...]:
            return session.wait_until(lambda rows, _: text in rows[-1], failure)[0]

        def hold(press: bytes, name: str, layer: str) -> None:
            session.send(press, f"Hold {name}", require_output=False)
            bar(layer, f"{name} did not show the HIEW layer")

        session.send(F5 + b"2A0\r", "Go to offset 2A0 in Hex")
        session.send(F9, "Open Files", expect_output=b">UP---DIR<")
        session.send(F3, "Sort Files by name", require_output=False)
        hold(ctrl, "Ctrl in Files",
             " 1Store  2recal0 3Store  4recal1 5Store  6recal2 7Store  8recal3 9StaOn 10Home  ")
        session.send(b"\x1b[20;5~", "Keep the mode and offset with Ctrl+F9", require_output=False)
        bar(" 9StaOff10Home", "Ctrl+F9 did not name the next action StaOff")
        session.send(ctrl_up, "Release Ctrl in Files", require_output=False)
        bar(" 1Help", "Files did not return to its plain layer after Ctrl")
        hold(alt, "Alt in Files",
             " 1Drive  2Drive  3Device 4ReRead 5Info   6SizeKb 7Archiv 8Bytes  9ArgOn 10      ")
        session.send(b"\x1b[17;3~", "Show sizes in K with Alt+F6", require_output=False)
        session.wait_until(
            lambda rows, _: any("1,000 K│" in row for row in rows)
            and any("0,750 K│" in row for row in rows),
            "Alt+F6 did not show the sizes in K")
        session.send(alt_up, "Release Alt in Files", require_output=False)
        bar(" 1Help", "Files did not return to its plain layer after Alt")
        session.send(shift, "Hold Shift in Files", require_output=False)
        session.wait_until(
            lambda rows, _: not any(label in rows[-1] for label in ("Help", "Store", "Drive")),
            "Files did not show a blank Shift layer")
        session.send(shift_up, "Release Shift in Files", require_output=False)
        bar(" 1Help", "Files did not return to its plain layer after Shift")

        session.send(HOME + DOWN + b"\r", "Open other.bin with the kept state")
        session.wait_until(
            lambda rows, _: "other.bin" in rows[0] and "000002A0" in rows[0]
            and any("000002A0" in row for row in rows[1:-1]),
            "Files did not keep Hex at 2A0 for the next file")

        ctrl_layer = " 1       2       3       4       5MrkAll 6       7       8DelAll 9      10      "
        session.send(ctrl, "Hold Ctrl in the view", require_output=False)
        session.send(b"\x1b[127;5u", "Open History with Ctrl+Backspace", expect_output=b"Mode  Offset")
        bar(ctrl_layer, "History opened with Ctrl held did not show its Ctrl layer")
        session.send(ctrl_up, "Release Ctrl in History", require_output=False)
        bar(" 1Help", "History did not return to its plain layer after Ctrl")
        session.send(F2, "Show the file names in History")
        session.wait_until(lambda rows, _: any(FIXTURE_NAME in row for row in rows),
                           "History did not list the first file")
        hold(ctrl, "Ctrl in History", ctrl_layer)
        session.send(b"\x1b[15;5~", "Mark every file with Ctrl+F5", require_output=False)
        session.wait_until(lambda rows, _: sum("•" in row for row in rows) == 2,
                           "Ctrl+F5 did not mark both files")
        session.send(b"\x1b[19;5~", "Delete the other entries with Ctrl+F8", require_output=False)
        session.wait_until(
            lambda rows, _: not any(FIXTURE_NAME in row for row in rows)
            and any("•" in row and "other.bin" in row for row in rows),
            "Ctrl+F8 did not keep only the current file and its mark")
        session.send(ctrl_up, "Release Ctrl in History", require_output=False)
        bar(" 1Help", "History did not return to its plain layer after Ctrl")
        hold(alt, "Alt in History",
             " 1       2       3       4       5UnMark 6       7       8       9      10      ")
        session.send(b"\x1b[15;3~", "Remove the marks with Alt+F5", require_output=False)
        session.wait_until(lambda rows, _: not any("•" in row for row in rows),
                           "Alt+F5 did not remove the mark")
        session.send(alt_up, "Release Alt in History", require_output=False)
        bar(" 1Help", "History did not return to its plain layer after Alt")
        session.send(KITTY_ESC, "Close History")
        session.send(F10, "Exit without changing either file", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        if other.read_bytes() != other_bytes or other.stat().st_mtime_ns != other_mtime:
            session.fail("Files or History changed the other file")


def kitty_modified_dialog_escape(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "Kitty Escape in editor dialogs", kitty_keyboard=True) as session:
        def capture() -> tuple[tuple[str, ...], tuple[int, int]]:
            screen = TerminalScreen(WIDTH, HEIGHT)
            screen.feed(session.output)
            return screen.lines(), screen.cursor()

        session.send(F4 + F2, "Select Hex")
        session.send(F5 + b"1A2B" + LEFT, "Type a Goto draft and move its caret left")
        draft = session.wait_for_draft("", "1A2B")
        session.send(b"\x1b[27;3u", "Press Alt+Escape in Goto", require_output=False)
        if capture() != draft:
            session.fail("Alt+Escape changed the Goto draft or caret")
        session.send(KITTY_ESC, "Cancel Goto with unmodified Escape")
        session.wait_until(lambda lines, _: not any("1A2B" in row for row in lines),
                           "unmodified Escape did not discard the Goto draft")

        session.send(F4 + DOWN, "Select Decode in the mode chooser")
        chooser = session.wait_until(lambda lines, _: any("Select mode" in row for row in lines),
                                     "F4 did not open the mode chooser")[0]
        session.send(b"\x1b[27;2u", "Press Shift+Escape in the mode chooser", require_output=False)
        if capture()[0] != chooser:
            session.fail("Shift+Escape changed the mode chooser or selected option")
        session.send(KITTY_ESC, "Cancel the mode chooser with unmodified Escape")
        session.wait_until(
            lambda lines, _: not any("Select mode" in row for row in lines) and "00 01 02 03-04" in lines[1],
            "unmodified Escape did not return to Hex")
        session.send(F3 + b"44", "Stage an edit before opening the export dialogs")
        output = directory / "snapshot.txt"
        output.write_bytes(b"existing screen")
        copy = directory / "copy.bin"
        for command, name, title in (
            (b"\x10", output.name, "Save screen"),
            (b"\x1bs", copy.name, "Save Copy As"),
        ):
            session.send(command + name.encode() + LEFT, f"Draft a path for {title}")
            draft = session.wait_for_draft(title, name)
            session.send(b"\x1b[27;3u", f"Press Alt+Escape in {title}", require_output=False)
            if capture() != draft:
                session.fail(f"Alt+Escape changed the {title} draft or caret")
            session.send(CTRL_G, f"Open {title} Help without F1")
            help_frame = session.wait_until(lambda lines, _: lines != draft[0],
                                            f"{title} Help did not open")
            session.send(b"\x1b[27;2u", f"Press Shift+Escape in {title} Help", require_output=False)
            if capture() != help_frame:
                session.fail(f"Shift+Escape closed {title} Help")
            session.send(KITTY_ESC, f"Return from {title} Help to the same draft")
            session.wait_until(lambda *shown: shown == draft,
                               f"plain Escape from Help did not restore the {title} draft and caret")
            if title == "Save screen":
                session.send(b"\r", "Review replacing the existing screen export")
                review = session.wait_until(lambda lines, _: any("Replace the existing file" in row for row in lines),
                                            "screen export did not ask before replacing the output")
                session.send(b"\x1b[27;3u", "Press Alt+Escape in overwrite review", require_output=False)
                if capture() != review:
                    session.fail("Alt+Escape closed the screen overwrite review")
                session.send(KITTY_ESC, "Answer No and return to the path")
            session.send(KITTY_ESC, f"Cancel {title} with unmodified Escape")
            session.wait_until(lambda lines, _: any("EDITMODE" in row for row in lines),
                               f"canceling {title} did not restore the pending edit")
        if output.read_bytes() != b"existing screen" or copy.exists():
            session.fail("canceling export modified or created a destination")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(F9, "Explicitly save the staged byte", commit_path=path)
        session.expect_file(b"D" + FIXTURE_BYTES[1:])
        session.send(F10, "Exit after saving", expect_exit=True)
        session.finish()


def unix_job_control(binary: Path, directory: Path) -> None:
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "Unix job control during a pending edit", kitty_keyboard=True) as session:
        active_modes = TERMINAL_MODES + (
            (b"\x1b[?1002h", b"\x1b[?1002l", "mouse reporting"),
            (b"\x1b[?1006h", b"\x1b[?1006l", "mouse coordinates"),
            (b"\x1b[>15u", b"\x1b[<1u", "Kitty keyboard"),
            (b"\x1b[?1004h", b"\x1b[?1004l", "focus reporting"),
        )
        session.send(F3, "Begin a Hex edit")
        session.send(b"A", "Type one nibble", expect_output=b"\x1b[2;15H")
        session.send(b"\x1bOP", "Open Help above the pending edit", expect_output=b"[HexEdit]")
        before = len(session.output)
        session.send_signal(b"S")
        session.wait_stopped()
        session.verify_termios_restored()
        for entered, restored, name in active_modes:
            if entered not in session.output[:before] or restored not in session.output[before:]:
                session.fail(f"editor did not restore {name} before the process stopped")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)

        session.set_size(100, 29)
        before = len(session.output)
        session.send_signal(b"C")
        session.settle(require_output=True, output_marker=(before, b"[HexEdit]"))
        for entered, _, name in active_modes:
            if entered not in session.output[before:]:
                session.fail(f"editor did not reactivate {name} after resuming")
        session.send(ESC, "Return to the pending Hex digit", expect_output=b"\x1b[2;15H")
        session.send(b"B", "Complete the same pending byte")
        session.send(F9, "Save the edit", commit_path=path)
        session.expect_file(b"\xab" + FIXTURE_BYTES[1:])

        session.send(F7, "Open Search", expect_output=b"Forward")
        before = len(session.output)
        session.send_signal(b"T")
        session.finish(-signal.SIGTERM)
        for _, restored, name in active_modes:
            if restored not in session.output[before:]:
                session.fail(f"editor did not restore {name} after SIGTERM")
        session.expect_file(b"\xab" + FIXTURE_BYTES[1:])

    for command in (b"I", b"H"):
        with PtySession(binary, path, "Unix signal in the startup file browser", start_in_picker=True) as session:
            session.send_signal(command)
            session.finish(-EDITOR_SIGNALS[command])
            session.expect_file(b"\xab" + FIXTURE_BYTES[1:])



def calculator(binary: Path, directory: Path, *, record: bool) -> list[list]:
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "calculator preserves pending Hex input", record=record) as session:
        def expect_input(data: bytes, label: str, *checks: bytes) -> None:
            before = len(session.output)
            session.send(data, label)
            # Input redraws may arrive before the evaluation or dialog update.
            session.wait_for_markers(
                before, checks, lambda code: f"missing calculator output {code!r} after {label}"
            )

        session.send(F3, "Start a Hex overwrite")
        session.send(b"A", "Type one pending hex digit")
        expect_input(b"\x1b=", "Alt+= opens Calculator", b" Calculator ", b"\x1b[11;7H")
        expect_input(b"1+2*3\r", "Evaluate the expression", b"\x1b[13;11H7", b"\x1b[14;72H111")
        expect_input(b"\x1bOP", "F1 opens calculator help", b"[Calculator]", b"\x1b[?25l")
        expect_input(ESC, "Restore the expression caret", b"\x1b[4 q", b"\x1b[11;12H")
        expect_input(PAGE_UP + b"7FFFFFFFFFFFFFFF+1" + CTRL_E, "Ctrl+E checks signed overflow", b"[checked i64]", b"Error:", b"overflow")
        expect_input(b"\r", "Enter evaluates the same expression with wrapping arithmetic", b"-9223372036854775808")
        expect_input(PAGE_UP + b"@W:le\r", "Read the same two bytes in little-endian order", b"256")
        expect_input(PAGE_UP + b"@W:be\r", "Read the same two bytes in big-endian order", b"\x1b[13;11H1  ")
        expect_input(PAGE_UP + b"@W:be+@W:le" + CTRL_E, "Combine explicit orders in checked arithmetic", b"[checked i64]", b"257")
        # A partial ANSI redraw can retain cells already on screen within "checks".
        expect_input(b"\x1bOP\x1b[F", "Read endian and checked-mode Help", b"@W:le / @W:be", b"Ctrl-E", b"overflow")
        expect_input(ESC, "Restore the mixed-order expression caret after Help", b"\x1b[4 q", b"\x1b[11;18H")
        expect_input(PAGE_UP + b"@W:middle\r", "Reject an unsupported byte order", b"Error:", b":le", b":be", b"tag")
        expect_input(b"\x1b[5~1/0\r", "Page Up clears the expression before testing division by zero", b"Division")
        expect_input(ESC, "Return to the pending low nibble", b"\x1b[2;15H")
        session.send(b"5", "Complete the pending byte")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        expect_input(b"\x0c", "Ctrl+L reopens Calculator and restores its result", b"Error:", b"Division", b"zero")
        session.send(ESC, "Close Calculator before selecting the completed edit")
        session.send(LEFT * 2, "Return to the completed pending byte")
        session.send(b"\x0c", "Reopen Calculator over the logical edit")
        expect_input(PAGE_UP + b"@W:be\r", "Big-endian reads include the pending A5 byte", b"Sig:42241")
        session.send(ESC, "Close Calculator")
        session.send(ESC, "Discard the Hex edit")
        session.send(ESC, "Exit without modifying the file", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        return sanitized_events(session.events, str(path.parent.resolve()))


def numeric_prompt_help(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "numeric.bin"
    original = b"!BCD" * 16
    path.write_bytes(original)
    ctrl_g = b"\x07"
    with PtySession(binary, path, "numeric prompts and legacy Help fallback") as session:
        def capture() -> tuple[tuple[str, ...], tuple[int, int]]:
            screen = TerminalScreen(WIDTH, HEIGHT)
            screen.feed(session.output)
            return screen.lines(), screen.cursor()

        def check_help(title: bytes) -> None:
            draft = capture()
            if "Help" not in draft[0][-1]:
                session.fail("the numeric prompt footer did not expose Help")
            session.send(F2 + F3 + F8 + F9 + F10, "Ignore the covered editor commands", require_output=False)
            if capture() != draft:
                session.fail("a covered editor command changed the field or caret")
            session.send(ctrl_g, "Open contextual Help without F1", expect_output=title)
            session.send(b"\x1b[200~123\r\x1b[201~", "Keep pasted data outside the covered field", require_output=False)
            session.send(b"\r", "Return from Help without submitting the field")
            if capture() != draft:
                session.fail("Help changed the numeric draft, footer, or active caret")
            session.expect_file(original)

        session.send(F5 + b"12" + LEFT, "Open Goto and leave the caret inside the expression")
        check_help(b"[StringEdit]")
        session.send(ESC, "Cancel Goto")
        session.send(b"\x013v", "Open the decoder's raw base input", expect_output=b"Raw virtual base")
        session.send(b"\x1b[200~3000\x1b[201~" + LEFT, "Stage an address at an interior caret")
        rows, caret = capture()
        if "3000" not in rows[caret[0]]:
            session.fail("The pasted raw base is missing from the active field")
        for data, error in (
            (b"5000\r" + F9, "control characters"),
            ("é".encode(), "requires ASCII"),
            (b"1" * 65, "exceeds the field limit"),
        ):
            session.send(b"\x1b[200~" + data + b"\x1b[201~", "Reject invalid raw base paste")
            updated, current = capture()
            if not any(error in row for row in updated):
                session.fail(f"The raw base prompt did not report {error}")
            if current != caret or updated[caret[0]] != rows[caret[0]]:
                session.fail("A rejected paste changed the raw base draft or caret")
            session.expect_file(original)
        session.send(ESC, "Cancel the pasted address", expect_output=b"Endian")
        if any("Raw base" in row and "3000" in row for row in capture()[0]):
            session.fail("Paste applied the raw base before confirmation")
        session.send(ESC, "Close the decoder profile")
        session.send(F3 + b"B", "Begin editing with one pending high digit", expect_output=b"EDITMODE")
        session.send(b"\x1b[1;2R" + b"02" + LEFT, "Open Insert and leave the caret inside the count")
        # HIEW's Insert count and Truncate question have no Help (FK-14, FK-26).
        draft = capture()
        if "Help" in draft[0][-1]:
            session.fail("the Insert count footer offered Help")
        session.send(ctrl_g + F1 + F2 + F9 + F10, "Ignore Help and covered editor commands", require_output=False)
        if capture() != draft:
            session.fail("a function key changed the Insert count or caret")
        session.send(ESC, "Cancel Insert without discarding the pending digit")
        session.send(F10, "Open the truncation question", expect_output=b"Truncate file")
        rows = capture()[0]
        session.send(ctrl_g + F1 + b"\r", "Keep the question on keys other than Y and N", require_output=False)
        if capture()[0] != rows or session.output.rfind(b"\x1b[?25h") > session.output.rfind(b"\x1b[?25l"):
            session.fail("a key other than Y or N changed the truncation question")
        session.send(ESC, "Cancel truncation")
        session.send(F9, "Save just the original high-digit edit", commit_path=path)
        session.expect_file(b"\xb1" + original[1:])
        session.send(F10, "Exit", expect_exit=True)
        session.finish()


def prompt_fields(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "prompt.bin"
    original = b"--ABCDZ---" + b"\0" * 55
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    completed = directory / "field.txt"
    page_down = b"\x1b[6~"
    insert = b"\x1b[2~"

    def paste(data: bytes) -> bytes:
        return b"\x1b[200~" + data + b"\x1b[201~"

    with PtySession(binary, path, "prompt editing, history and safe paste") as session:
        screen = TerminalScreen(WIDTH, HEIGHT)
        consumed = 0

        def capture() -> tuple[tuple[str, ...], tuple[int, int]]:
            nonlocal consumed
            screen.feed(session.output[consumed:])
            consumed = len(session.output)
            return screen.lines(), screen.cursor()

        session.send(F4 + F2, "Select Hex")
        session.send(F5 + b"8\r", "Remember an accepted Goto")
        session.send(F5 + b"1234", "First typing replaces the remembered value")
        session.send(LEFT * 2 + CTRL_T + b"A", "Insert in Goto without an Insert key")
        session.send(b"\x1b[1;5F", "Trim the Goto suffix")
        session.send(page_down, "Open Goto History", expect_output=b"History")
        session.send(ESC, "Cancel History and keep the draft")
        session.send(b"\x1bOP", "Open field Help", expect_output=b"[StringEdit]")
        session.send(ESC, "Return to the same draft")
        session.send(paste(b"\r\x1b[21~"), "Reject control bytes in the Goto field", expect_output=b"control")
        session.send(paste(b"1" * 4099), "Reject an oversized Goto paste", expect_output=b"exceeds")
        session.send(b"\x1bp", "Capture the unchanged draft and caret row")
        session.send(b"field.txt\r", "Export the Goto field", commit_path=completed)
        if not completed.read_bytes().startswith(b"12A"):
            session.fail("opening and canceling nested operations changed the Goto draft")
        session.send(ESC, "Cancel Goto")
        session.send(F5 + paste(b"0"), "Paste a valid address without submitting")
        session.send(b"\r", "Explicitly navigate to the start")

        session.send(F7 + b"\t", "Open the Text search field")
        session.send(paste(b"ABCDEF"), "Paste a valid search draft")
        session.send(LEFT * 2 + insert + b"Z", "Insert in the middle of the query")
        session.send(b"\x1bx", "Trim both query representations")
        session.send(paste(b"\r\x1b[21~"), "Reject commands in Search paste", expect_output=b"control")
        session.send(b"\t\r", "Run the exact byte query explicitly")
        matched = directory / "match.txt"
        session.send(b"\x1bp" + F2, "Capture the result with its title")
        session.send(b"match.txt\r", "Export the selected address", commit_path=matched)
        if b"00000002" not in matched.read_bytes().split(b"\n", 1)[0]:
            session.fail("the submitted draft did not find the expected match")
        session.send(F7 + page_down, "Open Search History", expect_output=b"History")
        session.send(b"\r", "Recall the query without running it")
        session.send(ESC, "Cancel Search")

        session.send(b"\x1b=", "Open Calculator")
        session.send(paste(b"1+2"), "Paste the expression as data", expect_output=b"1+2")
        session.send(b"\r", "Evaluate explicitly")
        if not any("Sig:3" in row for row in capture()[0]):
            session.fail("Calculator did not show the first evaluated result")
        session.send(PAGE_UP + b"3+4\r", "Evaluate a second result")
        session.send(PAGE_UP + b"9+2" + LEFT, "Leave an unsubmitted expression at an interior caret")
        calculator_draft = capture()
        session.send(CTRL_G, "Open Calculator Help without F1", expect_output=b"[Calculator]")
        session.send(paste(b"NOPE\r" + F9), "Keep pasted keys out of Calculator Help",
                     require_output=False)
        session.send(b"\r", "Return without evaluating the draft")
        if capture() != calculator_draft:
            session.fail("Legacy Calculator Help changed the draft, result, or caret")
        session.send(page_down, "Open Calculator History", expect_output=b"History")
        entries = capture()[0]
        if not any("3+4" in row for row in entries) or not any("1+2" in row for row in entries):
            session.fail("Calculator History lost an accepted expression")
        session.send(ESC, "Cancel Calculator History")
        if capture() != calculator_draft:
            session.fail("Canceling Calculator History changed the draft, result, or caret")
        session.send(paste(b"\r\x1b[21~"), "Reject commands in Calculator paste", expect_output=b"control")
        session.send(paste("é".encode()), "Reject non-ASCII Calculator paste")
        if not any("ASCII calculator input" in row for row in capture()[0]):
            session.fail("Calculator did not explain why it refused non-ASCII input")
        session.send(RIGHT + LEFT, "Clear the Calculator error and restore the same caret")
        if capture() != calculator_draft:
            session.fail("A rejected Calculator paste changed the draft, result, or caret")
        session.send(page_down + DOWN + b"\r", "Recall the older expression without evaluating it")
        rows, (row, column) = capture()
        if not rows[row][:column].endswith("1+2") or not any("Sig:7" in line for line in rows):
            session.fail("Calculator History did not recall the old expression independently of the result")
        session.send(b"\r", "Evaluate the recalled expression explicitly")
        if not any("Sig:3" in row for row in capture()[0]):
            session.fail("Calculator did not evaluate the recalled expression on Enter")
        session.send(ESC, "Return to Hex")
        session.send(F9 + F10, "Open the filename mask")
        session.send(CTRL_U + paste(b"*.bin"), "Paste a valid mask", expect_output=b"*.bin")
        session.send(b"\r", "Apply the pasted mask explicitly")
        session.send(F10 + CTRL_U + b"*.txt\r", "Apply a second mask")
        applied_mask = capture()[0]
        if not any(re.search(r"field\.txt\s+│", row) for row in applied_mask) or any(
            re.search(r"prompt\.bin\s+│", row) for row in applied_mask
        ):
            session.fail("The accepted filename mask did not filter the generated directory")
        session.send(CTRL_G, "Open Files Help without a function key", expect_output=b"[FileList]")
        session.send(DOWN * 8 + b" ", "Run the Filter action from Files Help", expect_output=b"Enter filter")
        session.send(CTRL_U + b"*.bak" + LEFT, "Leave an unsubmitted mask at an interior caret")
        mask_draft = capture()
        session.send(CTRL_G, "Open filename-mask Help with Ctrl+G", expect_output=b"[GetStringPattern]")
        session.send(paste(b"NOPE\r\x1b[21~"), "Keep pasted data and keys out of the covered draft",
                     require_output=False)
        session.send(ESC, "Dismiss filename-mask Help")
        if capture() != mask_draft:
            session.fail("Legacy filename-mask Help changed the draft, caret, or active filter")
        session.send(page_down, "Open filename-mask History", expect_output=b"History")
        history = capture()
        if "Help" in history[0][-1]:
            session.fail("Filename-mask History advertised a Help action it cannot run")
        session.send(CTRL_G + F1, "Keep both Help keys local to the active history", require_output=False)
        if capture() != history:
            session.fail("Help keys changed the active filename-mask History")
        session.send(ESC, "Cancel mask history")
        if capture() != mask_draft:
            session.fail("Canceling filename-mask History changed the draft or caret")
        session.send(paste(b"\r\x1b[21~"), "Reject commands in filename-mask paste", expect_output=b"control")
        session.send(paste(b"?" * 41), "Reject an oversized filename-mask paste")
        if not any("exceeds" in row for row in capture()[0]):
            session.fail("The filename-mask prompt did not report its paste limit")
        session.send(RIGHT + LEFT, "Clear the filename-mask error and restore the same caret")
        if capture() != mask_draft:
            session.fail("A rejected filename-mask paste changed the mask, caret, or file list")
        session.send(page_down + DOWN + b"\r", "Recall the older mask without applying it")
        rows, (row, column) = capture()
        if not rows[row][:column].endswith("*.bin") or not any("Enter filter" in line for line in rows):
            session.fail("Filename-mask History applied a mask while recalling it")
        session.send(ESC, "Cancel mask editing")
        if capture()[0] != applied_mask:
            session.fail("Canceling the recalled filename mask changed the file list")

        session.send(CTRL_G, "Open Files Help without a function key", expect_output=b"[FileList]")
        session.send(DOWN * 11 + b" ", "Open the Devices list from its Files Help row", expect_output=b" Devices ")
        # The list leaves cells of the title unchanged, so wait for the form's own text.
        session.send(F3, "Type a device path from the Devices list",
                     expect_output=b"Path  ")
        session.send(paste(b"draft-device") + LEFT, "Place the device path caret inside the draft")
        device_draft = capture()
        session.send(CTRL_G, "Open device path Help without a function key", expect_output=b"[Device path]")
        session.send(paste(b"NEVER\r" + F3), "Keep pasted data and keys out of device Help", require_output=False)
        session.send(ESC, "Return to the same device path and caret")
        if capture() != device_draft:
            session.fail("Device Help changed the path draft or caret")
        session.send(CTRL_U + F3, "Check the empty path with the physical F3 key")
        direct_device_error = capture()
        if not any("Enter an explicit native device path" in row for row in direct_device_error[0]):
            session.fail("The device form did not report that its path was empty")
        session.send(CTRL_G, "Open device Help again", expect_output=b"[Device path]")
        session.send(b" ", "Run the write-access check through Help")
        if capture() != direct_device_error:
            session.fail("Device Help did not return the same validation error as F3")
        session.send(ESC, "Return to the Devices list")
        if not any(" Devices " in row for row in capture()[0]):
            session.fail("Esc in Open Device did not return to the Devices list")
        session.send(ESC, "Close the Devices list")
        if capture()[0] != applied_mask:
            session.fail("Canceling device selection changed the file list or filter")
        session.send(ESC, "Cancel Files")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime)


def search_overwrite_and_help(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "search-overwrite.bin"
    original = b"ABCDEF--ABCDZF--ABCDZEF--ABS--ABSC"
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    cases = (
        ("Text", b"\tABCDEF", b"Z", "ABCDZF", "41 42 43 44 5A 46", 0x08),
        ("Hex", b"414243", b"5", "ABS", "41 42 53", 0x19),
    )
    for field, initial, replacement, ascii_query, hex_query, match in cases:
        with PtySession(binary, path, f"default {field} Search overwrite and nested Help",
                        editor_options=("--mode", "hex")) as session:
            screen = TerminalScreen(WIDTH, HEIGHT)
            session.send(F7 + initial + LEFT * 2, f"Move the {field} caret two cells left")
            before = len(session.output)
            session.send(replacement, "Replace the selected value without toggling Insert")
            screen.feed(session.output)
            query = [row for row in screen.lines() if "Text:" in row or "Hex:" in row]
            if not (len(query) == 2 and f"{ascii_query}░" in query[0] and f"{hex_query} ░" in query[1]):
                session.fail(f"Search did not overwrite and mirror the byte: {query!r}")
            cursor_moves = re.findall(rb"\x1b\[\d+;\d+H", session.output[before:])
            if not cursor_moves:
                session.fail("Search did not display a caret after overwriting")
            caret = cursor_moves[-1]

            before = len(session.output)
            session.send(CTRL_G, "Open Help above the edited Search field without F1", expect_output=b"[FindEdit]")
            session.send(bracketed_paste(b"wrong\r" + F9), "Keep pasted input inside Search Help",
                         require_output=False)
            session.send(ESC, "Cancel Help and return to the same draft", expect_output=caret)
            screen.feed(session.output[before:])
            restored = [row for row in screen.lines() if "Text:" in row or "Hex:" in row]
            if restored != query:
                session.fail("Help cancellation changed the Search draft")
            session.expect_file(original, mtime_ns=mtime)

            session.send(b"\r", "Run the overwritten query")
            session.wait_for_screen(
                f"{match:08X}",
                f"Search did not select the unique overwritten query at offset {match:X}",
            )
            session.send(ESC, "Exit the unmodified file", expect_exit=True)
            session.finish()
            session.expect_file(original, mtime_ns=mtime)


def screen_export(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    path = directory / "screen.bin"
    output = directory / "screen.txt"
    modal = directory / "dialog.txt"
    original = b"\x90"
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns

    def body(first: bytes, width: int, height: int) -> bytes:
        return first.ljust(width - 1) + b"\r\n" + (b" " * (width - 1) + b"\r\n") * (height - 3)

    # As in an SSH session, the clipboard of this machine stays alone.
    with PtySession(binary, path, "HIEW and UTF-8 screen export", record=record,
                    editor_environment={"SSH_TTY": "test"}) as session:
        session.send(F4 + F2, "Select Hex")
        session.send(b"\x1bp", "Capture the Hex frame with Alt+P")
        session.resize(100, 30)
        session.send(b"screen.txt\r", "Write the frame captured before resize", commit_path=output)
        captured = output.read_bytes()
        hex_row = b" 00000000:  90         -           -           -             " + original
        if captured != body(hex_row, WIDTH, HEIGHT):
            session.fail("Hex output differs from the padded HIEW body before resize")

        utf8 = directory / "full.txt"
        session.send(b"\x10", "Capture again with Ctrl+P")
        session.send(F1, "Open screen export Help", expect_output=b"[Save screen]")
        session.send(b" ", "Choose the full UTF-8 frame from Help", expect_output=b"(UTF-8)")
        session.send(b"full.txt\r", "Save the full frame", commit_path=utf8)
        rows = utf8.read_text(encoding="utf-8").split("\n")
        if (len(rows) != 31 or rows[-1] or any(len(row) != 100 for row in rows[:-1])
                or "screen.bin" not in rows[0] or "Help" not in rows[-2]
                or "90" not in rows[1] or "É" not in rows[1]):
            session.fail("explicit UTF-8 output does not contain the full resized frame")

        for choice, name, row in (
            (b"\x1bOP", "text.txt", original),
            (F3, "code.txt", b" 00000000: 90" + b" " * 29 + b"nop"),
        ):
            session.send(F4 + choice, f"Select the view for {name}")
            session.send(b"\x1bp", "Capture its body")
            destination = directory / name
            session.send(name.encode() + b"\r", "Save the reference-format viewport", commit_path=destination)
            if destination.read_bytes() != body(row, 100, 30):
                session.fail(f"{name} differs from the padded HIEW body")

        session.send(F4 + F2, "Return to Hex")
        session.send(b"\x10", "Capture and test invalid destinations")
        session.send(b"screen.bin\r", "Reject the open file as a destination", expect_output=b"distinct")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(ESC, "Close the rejected destination")
        session.send(b"\x10", "Capture again to test a missing output parent")
        session.send(b"missing/output.txt\r", "Report the missing parent", expect_output=b"directory")
        if (directory / "missing").exists():
            session.fail("failed export created the missing directory")
        session.send(ESC, "Return from the failed export")
        session.send(b"\x10", "Capture again for the clipboard of the terminal")
        before = len(session.output)
        session.send(b"*\r", "Copy the screen", expect_output=b"Screen sent to the terminal's clipboard")
        sent = re.search(rb"\x1b\]52;c;([^\x07]*)\x07", session.output[before:])
        rows = base64.b64decode(sent[1], validate=True).decode("utf-8").split("\n")
        if len(rows) != 29 or rows[-1] or rows[0] != hex_row.decode("cp437").ljust(99):
            session.fail(f"the terminal got the wrong screen: {rows[:2]}")
        if (directory / "*").exists():
            session.fail("the clipboard entry was used as a file name")

        session.send(b"\x10", "Capture again to test replacement")
        session.send(b"screen.txt\r", "Request replacement of the first snapshot")
        session.send(b"\r", "Enter cannot confirm replacement", require_output=False)
        session.send(ESC, "Cancel replacement and return to the path")
        session.send(ESC, "Close Save screen")
        if output.read_bytes() != captured:
            session.fail("canceling the replacement changed the existing snapshot")

        session.send(F4, "Open Select mode")
        session.send(b"\x10", "Capture the visible mode chooser")
        session.send(b"dialog.txt\r", "Write the mode chooser snapshot", commit_path=modal)
        captured_modal = modal.read_bytes()
        if (len(captured_modal) != (99 + 2) * 28 or b"Select mode" not in captured_modal
                or b"Save screen" in captured_modal):
            session.fail("saving the mode chooser did not capture its visible cells")

        session.send(b"\x10", "Capture the restored mode chooser")
        session.send(b"screen.txt\r", "Request replacement of the Hex snapshot")
        session.send(b"y", "Confirm replacement with Y", commit_path=output)
        if output.read_bytes() != captured_modal:
            session.fail("confirmed replacement differs from the captured mode chooser")
        session.send(ESC, "Close the restored mode chooser")

        session.send(F7 + b"\t", "Open the Text search field", expect_output=b"Forward")
        session.send(b"\x1b[200~PROBE\x1b[201~", "Draft a text search", expect_output=b"PROBE")
        session.send(F1, "Open Search Help", expect_output=b"[FindEdit]")
        session.send(END + UP, "Select the screen export fallback above the native case note",
                     expect_output=b"Save the current screen to a file")
        session.send(ESC, "Return to the search draft", expect_output=b"PROBE")
        session.send(b"\x10", "Capture Search with Ctrl+P", expect_output=b"'*' = save to clipboard")
        search_snapshot = directory / "search.txt"
        session.send(b"search.txt\r", "Write the visible Search overlay", commit_path=search_snapshot)
        search_bytes = search_snapshot.read_bytes()
        if (len(search_bytes) != (99 + 2) * 28 or b"PROBE" not in search_bytes
                or b"Hex: 50 52 4F 42 45 \xb0" not in search_bytes
                or b"Forward" not in search_bytes or b"Save screen" in search_bytes):
            session.fail("screen export did not preserve the Search overlay before opening the destination")
        session.send(ESC, "Close the restored Search prompt")
        session.send(ESC, "Exit Hex view", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime_ns)
        return sanitized_events(session.events, str(path.parent.resolve()))


def hex_paste(binary: Path, directory: Path) -> None:
    """Paste bytes in Hex edit through the terminal and save them (CLIP-01)."""
    path = directory / "hex-paste.bin"
    path.write_bytes(bytes(range(8)))
    with PtySession(binary, path, "Hex paste") as session:
        session.send(F3 + bracketed_paste(b"DE AD B"), "Refuse half a byte",
                     expect_output=b"B has an odd number of digits")
        session.send(bracketed_paste(b"DE AD, 0xB"), "Paste hex digits", expect_output=b"Pasted 3 bytes")
        session.send(b"\t" + bracketed_paste(b"Hi"), "Paste characters", expect_output=b"Pasted 2 bytes")
        session.send(b"\x1a", "Undo the second paste")
        # Keys inside a paste never run: the edit is still open and unsaved.
        session.send(bracketed_paste(b"\x1b[20~\x1b"), "Refuse pasted keys", expect_output=b"Paste rejected")
        session.expect_file(bytes(range(8)))
        session.send(F9, "Save", commit_path=path)
        session.expect_file(b"\xde\xad\x0b" + bytes(range(3, 8)))
        session.send(F10, "Quit", expect_exit=True)


def clipboard(binary: Path, directory: Path) -> None:
    """Copy a screen and text of an extension, and read a file argument.

    Stand-ins for the clipboard programs keep the clipboard of the person who
    runs this out of it.
    """
    directory.mkdir()
    stored = directory / "stored"
    programs = directory / "programs"
    programs.mkdir()
    for name, command in (
        ("pbcopy", 'cat > "$STORED"'), ("pbpaste", 'cat "$STORED"'),
        ("xclip", 'case "$1" in -in) cat > "$STORED";; -out) cat "$STORED";; esac'),
    ):
        program = programs / name
        program.write_text(f"#!/bin/sh\n{command}\n")
        program.chmod(0o755)
    environment = {
        "PATH": f"{programs}:/usr/bin:/bin", "STORED": str(stored), "DISPLAY": ":hiewbie",
        "WAYLAND_DISPLAY": "", "SSH_TTY": "", "SSH_CONNECTION": "",
        "XDG_CONFIG_HOME": str(directory / "config"),
    }
    path = directory / "clipboard.bin"
    original = bytes(range(0x70, 0x90)) * 2
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    examples = Path(__file__).resolve().parents[1] / "examples/plugins"
    for name in ("copy-as-c", "file-diff"):
        for suffix in (".hxe",):
            shutil.copyfile(examples / name / (name + suffix), directory / (name + suffix))
    with PtySession(binary, path, "Clipboard programs", editor_environment=environment) as session:
        def shows(marker: str) -> None:
            session.wait_until(lambda rows, _: any(marker in row for row in rows), f"{marker!r} did not appear")

        session.send(F4 + F2, "Select Hex")
        session.send(b"\x10*\r", "Copy the screen")
        shows("Screen copied to the clipboard")
        rows = stored.read_text(encoding="utf-8").split("\n")
        if len(rows) != HEIGHT - 1 or "70 71 72 73" not in rows[0] or "pqrstuvwxyz{|}~⌂" not in rows[0]:
            session.fail(f"the clipboard got the wrong screen: {rows[:2]}")
        session.send(F5 + b"0F\r*" + F5 + b"10\r*", "Mark bytes 0Fh and 10h")
        for key, name, text in (
            (b"\x1b[2;5~", "hex digits", "7F 80"), (b"\x1b[3;2~", "characters", "⌂Ç"),
        ):
            session.send(key, f"Copy the block as {name}")
            shows(f"Copied 2 bytes as {name}")
            if stored.read_text(encoding="utf-8") != text:
                session.fail(f"the clipboard got the wrong {name}: {stored.read_text()!r}")
        session.send(F11 + F2 + bracketed_paste(str(directory / "copy-as-c.hxe").encode()) + b"\r",
                     "Load the output example")
        shows("Block as a C array")
        session.send(b"\r", "Run the output example")
        shows("Output: 96 bytes of text")
        session.send(F2 + b"*\r", "Copy the output")
        shows("Copied 96 bytes of text")
        if not stored.read_text().endswith("data[2] = {\n    0x7f, 0x80,\n};\n"):
            session.fail(f"the clipboard got the wrong output: {stored.read_text()!r}")
        stored.write_bytes(original[:8] + b"!" + original[9:16])
        session.send(ESC + F2 + bracketed_paste(str(directory / "file-diff.hxe").encode()) + b"\r",
                     "Load the example with a file argument")
        shows("has values")
        session.send(ESC, "Finish one-time installation")
        session.send(extension_command_keys("file-diff.compare"),
                     "Open the comparison through the contributed command")
        shows("at most 64 MiB")
        session.send(b"*\r", "Compare with the clipboard")
        shows("1 difference;")
        session.send(ESC, "Return to the view")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()


def extension_requests(binary: Path, directory: Path) -> None:
    """Ask before a request, send it after consent, and leave a silent server with Escape."""
    directory.mkdir()
    path = directory / "request.bin"
    original = b"abc"
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    digest = hashlib.sha256(original).hexdigest().upper()
    answers = threading.Event()
    answers.set()
    requests: list[str] = []

    class Lookup(http.server.BaseHTTPRequestHandler):
        def do_GET(self) -> None:
            requests.append(self.path)
            answers.wait(60)
            body = b'{"FileName": "abc.txt", "FileSize": "3", "source": "test"}'
            with contextlib.suppress(OSError):
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

        def log_message(self, *_: object) -> None:
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Lookup)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    origin = f"http://127.0.0.1:{server.server_port}"
    example = Path(__file__).resolve().parents[1] / "examples/plugins/known-file"
    text = hxe_manifest(example / "known-file.hxe")
    manifest = directory / "known-file.hxe"
    manifest.write_bytes(pack_fixture(
        re.sub(r"(?m)^argument=.*$", f"argument=server:choice:Server:{origin}|https://other.example",
               text.replace("http=http://127.0.0.1:5000", f"http={origin}\nhttp=https://other.example")),
        hxe_module((example / "known-file.hxe").read_bytes()),
    ))
    environment = {
        "XDG_CONFIG_HOME": str(directory / "config"), "XDG_STATE_HOME": str(directory / "state"),
        # Nothing listens there. A server on this computer needs no proxy.
        "ALL_PROXY": "http://127.0.0.1:1",
    }
    question = "wants to send a request"
    try:
        for number in range(2):
            with PtySession(binary, path, f"Extension requests {number + 1}", editor_environment=environment) as session:
                def shows(marker: str) -> None:
                    session.wait_until(lambda rows, _: any(marker in row for row in rows), f"{marker!r} did not appear")

                session.send(F11 + F2 + bracketed_paste(str(manifest).encode()) + b"\r", "Load the example")
                shows("sends requests")
                session.send(ESC, "Finish one-time installation")

                def open_command() -> None:
                    # A canceled worker defers ordinary keys until its pending
                    # I/O has unwound. Seeing contextual Help proves that F1
                    # crossed that boundary before the filter is submitted.
                    session.send(F1, "Open contextual Help")
                    session.wait_until(
                        lambda rows, _: any("[Hex]" in row for row in rows),
                        "contextual Help did not appear",
                    )
                    session.send(b"/extension.known-file.lookup\r",
                                 "Open the lookup through the contributed command")
                    # The command index can close and redraw the catalog before
                    # the argument form is published. Do not let the next Enter
                    # merely open that form on a loaded runner.
                    shows(origin)

                if number:
                    # The decision was saved, so there is no question.
                    open_command()
                    session.send(b"\r", "Run the example again")
                    shows("The server knows this file")
                else:
                    open_command()
                    session.send(b"\r", "Run the example")
                    shows(question)
                    shows("(Y)es or (N)o ?")
                    session.send(b"\r", "Enter does not confirm", require_output=False)
                    if requests:
                        session.fail(f"the editor sent a request without a decision: {requests}")
                    session.send(ESC, "Refuse the request")
                    shows(f"requests to {origin} are refused")
                    session.send(ESC, "Return to the editor")
                    answers.clear()
                    open_command()
                    session.send(b"\r", "Run the example again")
                    shows(question)
                    session.send(b"y", "Send one request to a silent server")
                    session.wait_until(lambda _rows, _caret: len(requests) == 1, "the server got no request")
                    session.send(ESC, "Cancel the run")
                    shows("Extension canceled")
                    answers.set()
                    session.expect_current_frame(
                        b"Extension canceled; the document is unchanged",
                        "the canceled request did not return to the extension catalog",
                    )
                    session.send(ESC, "Return to the editor after cancellation",
                                 expect_output=b"PutBlk")
                    open_command()
                    session.send(b"\r", "Run the example a third time")
                    shows(question)
                    session.send(b"\x1b[15;3~", "Always allow this server")
                    shows("The server knows this file")
                    shows("abc.txt")
                session.send(ESC, "Return to the view")
                session.expect_file(original, mtime_ns=mtime_ns)
                session.send(ESC, "Exit from view", expect_exit=True)
                session.finish()
    finally:
        answers.set()
        server.shutdown()
        server.server_close()
    if requests != [f"/lookup/sha256/{digest}"] * 3:
        raise SmokeFailure(f"the server got other requests: {requests}")


def key_map(binary: Path, directory: Path) -> None:
    """Type Russian text with a key map, then turn the map off."""
    directory.mkdir()
    path = directory / "russian.txt"
    # The second line makes the editor read the file as UTF-8.
    path.write_text("........\nТекст\n", encoding="utf-8")
    map_file = directory / "russian-keys.hxe"
    example = Path(__file__).resolve().parents[1] / "examples/key-maps/russian-keys.hxe"
    shutil.copyfile(example, map_file)
    with PtySession(binary, path, "typing with a key map") as session:
        def shows(marker: str) -> None:
            session.wait_until(lambda rows, _: any(marker in row for row in rows),
                               f"The screen does not show {marker!r}")

        session.send(F11 + F2, "Open the manifest path from the catalog", expect_output=b"Path:")
        session.send(bracketed_paste(str(map_file).encode()) + b"\r", "Load the key map")
        shows("Type other characters in Text and Hex edit")
        session.send(b"\r", "Turn the key map on")
        shows("Russian keyboard: on for typed text")
        session.send(F4 + F1, "Select Text mode", expect_output=b"LnFeed")
        session.send(CTRL_E, "Begin a Text edit", expect_output=b"TEXT ENTRY")
        session.send(b"Ghbdtn", "Type a Russian word on Latin keys")
        session.send(F9, "Save the text", commit_path=path)
        session.expect_file("Привет..\nТекст\n".encode())
        session.send(F11 + DOWN + DOWN, "Select the key map again")
        shows("On: typed text uses this key map")
        session.send(b"\r", "Turn the key map off")
        shows("Russian keyboard: off")
        session.send(CTRL_E, "Begin another Text edit", expect_output=b"TEXT ENTRY")
        session.send(HOME + b"Gh", "Type Latin letters again")
        shows("Gh")
        session.send(ESC, "Discard the edit")
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()
        session.expect_file("Привет..\nТекст\n".encode())


def extension_commands(binary: Path, directory: Path) -> None:
    """Open commands of the editor from the rows of an extension."""
    directory.mkdir()
    path = directory / "commands.bin"
    original = bytes(range(64))
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    example = Path(__file__).resolve().parents[1] / "examples/plugins/command-menu/command-menu.hxe"
    environment = {
        "XDG_CONFIG_HOME": str(directory / "config"), "XDG_STATE_HOME": str(directory / "state"),
    }
    with PtySession(binary, path, "Extension commands", editor_environment=environment) as session:
        def shows(marker: str) -> None:
            session.wait_until(lambda rows, _: any(marker in row for row in rows), f"{marker!r} did not appear")

        def choose(row: int, hint: str) -> None:
            shows("Information about this file")
            session.send(DOWN * row, "Select a command")
            shows(f"Enter {hint}")
            session.send(b"\r", "Run the command after the menu closes")

        def menu() -> None:
            session.send(
                extension_command_keys("command-menu.open"),
                "Run the contributed command through the ordinary command index",
            )

        session.send(F11 + F2 + bracketed_paste(str(example).encode()) + b"\r", "Load the example")
        shows("Command menu")
        session.send(ESC, "Finish one-time installation")
        session.send(b"\x1bG", "Run the contributed command through Alt+Shift+G")
        choose(1, "shows information about the file")
        shows("File size     64 bytes")
        session.send(ESC, "Return to the editor")
        menu()
        choose(5, "marks the whole file as a block")
        session.wait_until(lambda rows, _: not any("Information about" in row for row in rows),
                           "The menu did not close")
        menu()
        choose(16, "opens the calculator")
        shows("Calculator")
        session.send(ESC, "Return to the editor")
        # A recording starts only without a block.
        session.send(b"*", "Remove the block")
        menu()
        choose(18, "starts or stops the recording of a macro")
        shows("Recording commands")
        session.send(DOWN, "Record a move of the cursor")
        menu()
        choose(18, "starts or stops the recording of a macro")
        shows("Recorded 1 commands")
        menu()
        choose(2, "lists the visited files")
        shows("commands.bin")
        session.send(ESC, "Return to the editor")
        session.expect_file(original, mtime_ns=mtime_ns)
        # HIEW asks about a changed macro slot before it leaves.
        session.send(ESC, "Exit from view")
        session.expect_current_frame(b'Save macro #0 "" changes', "leaving did not ask about the recording")
        session.send(b"n", "Leave without storing the recording", expect_exit=True)
        session.finish()


def extension_key_value(binary: Path, directory: Path) -> None:
    """Enter a value that a function key of an extension asks for."""
    directory.mkdir()
    path = directory / "symbols.a"
    original = b"!<arch>\n"
    # Two symbols of the member `b.o`, whose header is at 0x62.
    table = b"\0\0\0\x02\0\0\0\x62\0\0\0\x62first_one\0second\0\0"
    for name, data in (("/", table), ("b.o/", b"code")):
        original += f"{name:<48}{len(data):<10}`\n".encode() + data
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    example = (Path(__file__).resolve().parents[1]
               / "examples/plugins/library-symbols/library-symbols.hxe")
    environment = {
        "XDG_CONFIG_HOME": str(directory / "config"), "XDG_STATE_HOME": str(directory / "state"),
    }
    with PtySession(binary, path, "Extension key with a value", editor_options=("--mode", "hex"),
                    editor_environment=environment) as session:
        def shows(marker: str) -> None:
            session.wait_until(lambda rows, _: any(marker in row for row in rows), f"{marker!r} did not appear")

        session.send(F11 + F2 + bracketed_paste(str(example).encode()) + b"\r", "Load the example")
        shows("Symbols of a library")
        session.send(ESC, "Finish one-time installation")
        session.send(extension_command_keys("library-symbols.inspect"),
                     "Inspect the library through the contributed command")
        shows("Symbols of a library needs values")
        session.send(b"\r", "Run the example without a filter")
        shows("2 symbols")
        session.send(F5, "Press the key of the module")
        shows("Part of the name:")
        session.send(ESC, "Return to the rows")
        shows("2 symbols")
        session.send(F5, "Press the key again")
        shows("Part of the name:")
        session.send(b"SEC", "Enter a part of a name")
        shows("SEC")
        session.send(b"\r", "Pass the value to the module")
        shows("1 of 2 symbols")
        session.send(b"\r", "Go to the member")
        session.wait_until(lambda rows, _: not any("1 of 2 symbols" in row for row in rows)
                           and any("00000062" in row for row in rows), "The row did not go to the member")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()


def extension_row_effects(binary: Path, directory: Path) -> None:
    """Open a link and change the time of the file from the rows of an extension."""
    directory.mkdir()
    path = directory / "linked.exe"
    linked = 951_827_696
    original = bytearray(0x58)
    original[:2], original[0x3C], original[0x40:0x42] = b"MZ", 0x40, b"PE"
    original[0x48:0x4C] = linked.to_bytes(4, "little")
    path.write_bytes(original)
    programs = directory / "programs"
    programs.mkdir()
    opened = directory / "opened"
    browser = programs / "show-link"
    example = Path(__file__).resolve().parents[1] / "examples/plugins/pe-time/pe-time.hxe"
    # A browser of the test, and no desktop for another one.
    environment = {
        "XDG_CONFIG_HOME": str(directory / "config"), "XDG_STATE_HOME": str(directory / "state"),
        "PATH": f"{programs}:/usr/bin:/bin", "BROWSER": "show-link", "SSH_CONNECTION": "192.0.2.1 1 192.0.2.2 22",
    }
    with PtySession(binary, path, "Extension links and file time", editor_environment=environment) as session:
        def shows(marker: str) -> None:
            session.wait_until(lambda rows, _: any(marker in row for row in rows), f"{marker!r} did not appear")

        # The file ends before the optional header magic, so HIEW's alert
        # comes first (HDR-09); its key does nothing else.
        shows("Unknow header magic: 0000")
        session.send(ESC, "Close HIEW's open alert")
        session.send(F11 + F2 + bracketed_paste(str(example).encode()) + b"\r", "Load the example")
        shows("has links, sets the time")
        session.send(ESC, "Finish one-time installation")
        session.send(extension_command_keys("pe-time.inspect"),
                     "Inspect the PE link time through the contributed command")
        shows("Linked 2000-02-29 12:34:56 UTC")
        session.send(DOWN + DOWN, "Select the link")
        shows("Enter asks to open a link")
        session.send(b"\r", "Ask for the link")
        shows("https://learn.microsoft.com/windows/win32/debug/pe-form")
        session.send(b"y", "Open it without a browser")
        shows("BROWSER names show-link, which is no program here")
        browser.write_text(f"#!/bin/sh\nprintf '%s\\n' \"$#\" \"$@\" > '{opened}.part'\n"
                           f"mv '{opened}.part' '{opened}'\necho noise\necho noise >&2\nexec sleep 60\n",
                           encoding="utf-8")
        browser.chmod(0o755)
        session.send(b"y", "Open it again")
        shows("The browser has the link")
        assert opened.read_text(encoding="utf-8") == "1\nhttps://learn.microsoft.com/windows/win32/debug/pe-format\n"
        assert b"noise" not in session.output, "The browser wrote to the terminal"

        session.send(UP, "Select the file time")
        shows("Enter asks to set the time of the file")
        before = path.stat().st_mtime_ns
        session.send(b"\r", "Ask for the file time")
        shows("The editor cannot undo it")
        session.send(ESC, "Keep the old time")
        shows("Enter asks to set the time of the file")
        session.expect_file(bytes(original), mtime_ns=before)
        session.send(b"\r", "Ask again")
        shows("The editor cannot undo it")
        session.send(b"y", "Change it")
        shows("now 2000-02-29 12:34:56")
        session.expect_file(bytes(original), mtime_ns=linked * 10**9)

        # A save changes the time, and leaving the file restores the new one.
        session.send(ESC, "Close the contributed command results")
        session.save_hex_patch(b"21", "Change a byte and save", path)
        assert path.stat().st_mtime_ns != linked * 10**9, "The save kept the time"
        session.send(ESC, "Exit from view", expect_exit=True)
        session.finish()
        original[0] = 0x21
        session.expect_file(bytes(original), mtime_ns=linked * 10**9)


def extension_programs(binary: Path, directory: Path) -> None:
    """Ask before a program runs, end it with Escape, and ask again when it changes."""
    directory.mkdir()
    path = directory / "program.bin"
    original = b"two\none\n"
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    programs = directory / "programs"
    programs.mkdir()
    started = directory / "started"

    def install(script: str) -> None:
        program = programs / "file"
        program.write_text(f"#!/bin/sh\n{script}\n", encoding="utf-8")
        program.chmod(0o755)

    example = Path(__file__).resolve().parents[1] / "examples/plugins/file-type/file-type.hxe"
    environment = {
        "XDG_CONFIG_HOME": str(directory / "config"), "XDG_STATE_HOME": str(directory / "state"),
        "PATH": f"{programs}:{os.environ['PATH']}",
    }
    question = "wants to run a program"
    install(f"sleep 60 & echo $! $$ > '{started}.part'; mv '{started}.part' '{started}'; wait")
    for number in range(2):
        with PtySession(binary, path, f"Extension programs {number + 1}", editor_environment=environment) as session:
            def shows(marker: str) -> None:
                session.wait_until(lambda rows, _: any(marker in row for row in rows), f"{marker!r} did not appear")

            def run_once(script: str, marker: str) -> None:
                install(script)
                session.send(extension_command_keys("file-type.identify") + b"\r",
                             "Run the example through the contributed command")
                shows(question)
                session.send(b"y", "Run the program once")
                shows(marker)
                session.send(ESC, "Return to the editor")

            session.send(F11 + F2 + bracketed_paste(str(example).encode()) + b"\r", "Load the example")
            # The row has no room for both at the end.
            shows("a program is allowed" if number else "runs programs")
            session.send(ESC, "Finish one-time installation")
            if number:
                # The decision was saved for the program as it was.
                session.send(extension_command_keys("file-type.identify") + b"\r",
                             "Run the example again through the contributed command")
                shows("file says this about the file")
                session.send(ESC, "Return to the editor")
                install("echo another program")
                session.send(extension_command_keys("file-type.identify") + b"\r",
                             "Run the example with a changed program")
                shows(question)
                session.send(ESC, "Refuse the changed program")
                shows("file may not run")
            else:
                session.send(extension_command_keys("file-type.identify") + b"\r",
                             "Run the example through the contributed command")
                shows(question)
                shows("  file --brief {document}")
                shows("(Y)es or (N)o ?")
                session.send(b"\r", "Enter does not confirm", require_output=False)
                if started.exists():
                    session.fail("the editor started a program without a decision")
                session.send(b"y", "Run the program once")
                session.wait_until(lambda _rows, _caret: started.exists(), "the program did not start")
                session.send(ESC, "Cancel the run")
                shows("Extension canceled")
                for process in map(int, started.read_text(encoding="ascii").split()):
                    def ended() -> bool:
                        try:
                            os.kill(process, 0)
                        except ProcessLookupError:
                            return True
                        return False

                    session.wait_until(lambda _rows, _caret: ended(), f"the process {process} is still there")
                session.expect_current_frame(
                    b"Extension canceled; the document is unchanged",
                    "the canceled program did not return to the extension catalog",
                )
                session.send(ESC, "Return to the editor after cancellation",
                             expect_output=b"PutBlk")
                run_once("read answer </dev/tty; echo $answer", "file wants to use the terminal")
                run_once("echo; echo bad option >&2; exit 2", "file ended with 2: bad option")
                install('sort "$2"; echo complaint >&2')
                session.send(extension_command_keys("file-type.identify") + b"\r",
                             "Run the example with a program that answers")
                shows(question)
                session.send(b"\x1b[15;3~", "Always allow this program")
                rows, _ = session.wait_until(
                    lambda rows, _: any("file says this about the file" in row for row in rows), "there is no answer")
                words = [row.strip(" ▓║") for row in rows]
                # The program got the file and put its lines in order.
                if [word for word in words if word in ("one", "two")] != ["one", "two"]:
                    session.fail(f"the program did not get the file: {words}")
            session.send(ESC, "Return to the view")
            session.expect_file(original, mtime_ns=mtime_ns)
            session.send(ESC, "Exit from view", expect_exit=True)
            session.finish()


def screen_export_nested_caret(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "nested.bin"
    path.write_bytes(b"ABCD")
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "screen export over a Goto draft") as session:
        session.send(F5 + b"1", "Type a Goto value")
        session.send(b"\x10", "Capture Goto", expect_output=b"Save screen (HIEW)")
        session.send(b"draft.txt", "Type the destination draft")
        before = len(session.output)
        session.send(F1, "Open screen export Help", expect_output=b"[Save screen]")
        visibility = CURSOR_VISIBILITY.findall(session.output[before:])
        if not visibility or visibility[-1] != b"\x1b[?25l":
            session.fail("a lower dialog left its caret visible while screen Help had focus")
        session.send(ESC, "Return to the destination field", expect_output=b"draft.txt")
        session.send(ESC, "Return to the Goto draft")
        session.send(ESC + ESC, "Cancel Goto and exit", expect_exit=True)
        session.finish()
        session.expect_file(b"ABCD", mtime_ns=mtime)
    if (directory / "draft.txt").exists():
        raise AssertionError("canceling nested screen export created its destination")


def screen_export_edit_state(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    source = directory / "source.bin"
    snapshot = directory / "снимок.txt"
    read_only = directory / "readonly.txt"
    original = b"ABC"
    source.write_bytes(original)
    mtime = source.stat().st_mtime_ns
    read_only.write_bytes(b"keep this output")
    read_only.chmod(0o444)
    with PtySession(binary, source, "screen export during a pending Hex edit") as session:
        def paste(data: bytes) -> bytes:
            return b"\x1b[200~" + data + b"\x1b[201~"

        screen = TerminalScreen(WIDTH, HEIGHT)
        seen = 0

        def current_screen() -> TerminalScreen:
            nonlocal seen
            screen.feed(session.output[seen:])
            seen = len(session.output)
            return screen

        session.send(F4 + F2 + b"\x0b" + F3 + b"44A", "Mark all bytes, then stage one byte and the next nibble")
        session.send(b"\x1bp", "Capture the dirty frame and pending nibble with Alt+P")
        session.send(paste(b"ignored\r" + ESC + F9), "Reject pasted control characters")
        session.expect_current_frame(b"Paste contains control characters", "the path field accepted a pasted Enter")
        session.expect_file(original, mtime_ns=mtime)
        if (directory / "ignored").exists():
            session.fail("pasted Enter submitted the path")

        session.send(paste("снимок.txz".encode()), "Paste a Unicode path as field data")
        if snapshot.exists():
            session.fail("pasting a path wrote output")
        session.send(LEFT + b"t\r", "Correct the extension at the caret and write the snapshot",
                     commit_path=snapshot)
        saved = snapshot.read_bytes()
        if len(saved) != 23 * 81 or b"44 A2 43" not in saved.split(b"\r\n")[0]:
            session.fail("the frozen frame omitted the staged byte or pending high nibble")
        session.expect_file(original, mtime_ns=mtime)

        session.send(b"\x10", "Capture again through Ctrl+P")
        session.send(b"readonly.txt\r", "Refuse a read-only destination", expect_output=b"read-only")
        session.send(ESC, "Return to the pending edit after refusal")
        if read_only.read_bytes() != b"keep this output":
            session.fail("the refused export changed the read-only destination")
        session.expect_file(original, mtime_ns=mtime)

        session.send(b"\x10draft.txt" + b"\x1b[6~", "Look up the prior successful path", expect_output=b"History")
        session.send(ESC, "Cancel history without closing the export")
        draft = directory / "draft.txt"
        session.send(b"\r", "Save the preserved draft path", commit_path=draft)
        if draft.read_bytes() != saved:
            session.fail("history cancellation changed the captured frame")

        session.send(b"\x10\x1b[6~" + DOWN + b"\r", "Recall the earlier Unicode path",
                     expect_output="снимок.txt".encode())
        session.send(b"\r", "Ask before replacing the recalled snapshot")
        session.wait_for_screen("Replace the existing file", "the editor did not ask before the replacement")
        session.send(paste(b"Y"), "Pasting Y does not confirm replacement", require_output=False)
        session.send(ESC, "Cancel replacement without completing the nibble")
        session.send(ESC, "Close Save screen")
        if snapshot.read_bytes() != saved:
            session.fail("canceling replacement changed the snapshot")
        session.expect_file(original, mtime_ns=mtime)

        occupied = directory / "occupied.txt"
        retained = directory / "retained.txt"
        occupied.write_bytes(b"first output")
        editor_before = current_screen().lines()[:-2]
        caret_before = current_screen().cursor()
        session.send(b"\x10occupied.txt", "Draft the existing screen output path")
        if not current_screen().contains("occupied.txt"):
            session.fail("the screen export path was not displayed before confirmation")
        path_caret = current_screen().cursor()
        session.send(b"\r", "Review replacement of the existing screen output")
        session.wait_for_screen("Replace the existing file", "the editor did not ask before the replacement")
        occupied.rename(retained)
        occupied.write_bytes(b"replacement from another session")
        occupied_mtime = occupied.stat().st_mtime_ns
        retained_mtime = retained.stat().st_mtime_ns
        session.send(b"y", "Refuse publication after the destination changed",
                     expect_output=b"checking source identity")
        if (occupied.read_bytes() != b"replacement from another session"
                or retained.read_bytes() != b"first output"
                or occupied.stat().st_mtime_ns != occupied_mtime
                or retained.stat().st_mtime_ns != retained_mtime
                or list(directory.glob(".hiewbie-screen-*"))):
            session.fail("failed screen publication changed an output or retained a temporary stage")
        session.expect_file(original, mtime_ns=mtime)
        if current_screen().cursor() != path_caret or not current_screen().contains("occupied.txt"):
            session.fail("failed publication did not restore the destination draft and caret")
        session.send(b"\x1b[6~\r", "Recall the last successful destination without publishing")
        if not current_screen().contains("draft.txt"):
            session.fail("failed publication replaced the last successful path in history")
        session.send(ESC, "Leave the failed export with the pending nibble intact")
        if current_screen().lines()[:-2] != editor_before or current_screen().cursor() != caret_before:
            session.fail("failed publication changed the editor viewport or edit caret")

        catalog = directory / "catalog.txt"
        session.send(catalog_command_keys("view.export-screen"), "Capture the dirty frame through the command catalog")
        session.send(b"catalog.txt\r", "Write the catalog snapshot", commit_path=catalog)
        if catalog.read_bytes() != saved:
            session.fail("the command catalog changed the pending Hex frame")
        session.expect_file(original, mtime_ns=mtime)

        session.send(b"5", "Complete the pending byte with its low nibble")
        session.send(b"\x1a", "Undo exactly the completed byte")
        session.send(b"\x19", "Redo that byte before saving")
        session.send(F9, "Save the document explicitly", commit_path=source)
        session.expect_file(b"D\xa5C")
        for key, offset in ((b"[", 0), (b"]", 2)):
            session.send(key, "Jump to the preserved block endpoint")
            if f"{offset:08X}│" not in current_screen().lines()[0]:
                session.fail("failed export did not preserve the marked range")
        session.send(F10, "Exit", expect_exit=True)
        session.finish()

    alias = directory / "source-alias.bin"
    os.link(source, alias)
    aliased_mtime = source.stat().st_mtime_ns
    with PtySession(binary, source, "screen export refuses a source alias") as session:
        session.send(b"\x10source-alias.bin\r", "Refuse a hard link to the source", expect_output=b"distinct")
        session.send(ESC, "Return from the refused destination")
        session.send(F10, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(b"D\xa5C", mtime_ns=aliased_mtime)
        if not os.path.samefile(alias, source):
            session.fail("screen export replaced the source hard link")


def patch_review_export(binary: Path, directory: Path, *, record: bool) -> list[list]:
    """Review and export transactions without saving; independently replay JSONL."""
    directory.mkdir()
    path = directory / "patch.bin"
    one = directory / "one.hbp"
    structural = directory / "structural.hbp"
    original = b"ABCDE"
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    review = b"\x15"  # Ctrl+U; Ctrl+J aliases Enter in legacy terminals.
    with PtySession(binary, path, "patch review and independent reconstruction", record=record) as session:
        session.send(F4 + F2 + RIGHT * 2 + F3 + b"58A", "Stage X at byte two and leave a pending A nibble")
        session.send(review, "Ctrl+U reviews pending changes", expect_output=b"Was at")
        session.send(b"\x1bOP", "Open patch Help", expect_output=b"[Patches]")
        session.send(b" ", "Open patch export from Help", expect_output=b"precondition;")
        session.send(b"cancel.hbp", "Enter a disposable destination")
        session.send(ESC, "Cancel the export prompt")
        if (directory / "cancel.hbp").exists():
            session.fail("canceling patch export created a destination")
        session.send(F2 + bracketed_paste(b"ignored\r" + F9), "Reject pasted commands in patch export")
        session.expect_current_frame(b"Paste contains control characters", "patch export accepted a pasted Enter")
        session.send(bracketed_paste(b"one.hbx") + LEFT + b"p\r", "Correct the patch path and export one byte", commit_path=one)
        session.expect_file(original, mtime_ns=mtime_ns)
        reproduced = directory / "one.bin"
        reproduce_patch(path, one, reproduced)
        exported_bytes = one.read_bytes()
        records = [json.loads(line) for line in exported_bytes.splitlines()]
        data = b"".join(bytes.fromhex(row["hex"]) for row in records if row["type"] == "data")
        if reproduced.read_bytes() != b"ABXDE" or data != b"X":
            session.fail("one-byte patch did not reproduce exactly one changed byte")

        session.send(F2 + PAGE_DOWN, "Open the patch path history", expect_output=b"History")
        session.send(b"\r\r", "Recall the destination and ask before replacement")
        session.wait_for_screen("Replace the existing file", "the editor did not ask before the replacement")
        session.send(bracketed_paste(b"Y"), "Reject pasted replacement confirmation", require_output=False)
        session.send(ESC, "Cancel replacement and keep the exported patch")
        session.send(ESC, "Close the export prompt")
        if one.read_bytes() != exported_bytes:
            session.fail("canceling replacement changed the patch bytes")
        session.send(ESC, "Close review and return to the pending nibble")
        session.send(b"5", "Complete the preserved A5 byte")
        session.send(b"\x1a", "Undo the A5 edit, keeping the earlier X edit")
        session.send(LEFT * 2 + b"\x02595A" + RIGHT + b"\x1b[3~", "Insert YZ before D and delete the original E")
        session.send(review, "Review insertion, deletion and the original overwrite", expect_output=b"Was at")
        session.send(DOWN, "Inspect the next range")
        session.send(b"\r", "Go to the reviewed range")
        session.send(review, "Return to the same review and prior viewport", expect_output=b"Was at")
        session.resize(36, 10)
        session.resize(WIDTH, HEIGHT)
        session.send(F2 + b"structural.hbp\r", "Export the structural transaction", commit_path=structural)
        session.expect_file(original, mtime_ns=mtime_ns)
        reproduced = directory / "structural.bin"
        reproduce_patch(path, structural, reproduced)
        if reproduced.read_bytes() != b"ABXYZD":
            session.fail("structural patch does not reproduce the intended source-coordinate edits")
        session.send(ESC, "Close patch review")
        session.send(
            F9, "Save only after both independent exports", commit_path=path, expect_output=b"PutBlk",
        )
        session.expect_file(b"ABXYZD")
        session.send(ESC, "Exit the saved file", expect_exit=True)
        session.finish()
        return sanitized_events(session.events, str(directory.resolve()))


def signed_macho_fixture(machine: int) -> bytes:
    """Generated Mach-O64 member with a bounded embedded CodeDirectory."""
    data = bytearray(0x500)
    data[0:4] = bytes.fromhex("CF FA ED FE")
    for offset, value in [
        (4, machine),
        (12, 2),
        (16, 1),
        (20, 16),
        (32, 0x1D),
        (36, 16),
        (40, 0x400),
        (44, 0x80),
    ]:
        data[offset:offset + 4] = value.to_bytes(4, "little")
    for offset, value in [
        (0x400, 0xFADE0CC0),
        (0x404, 100),
        (0x408, 1),
        (0x410, 20),
        (0x414, 0xFADE0C02),
        (0x418, 80),
        (0x41C, 0x20100),
        (0x424, 48),
        (0x430, 1),
        (0x434, 0x380),
    ]:
        data[offset:offset + 4] = value.to_bytes(4, "big")
    data[0x438] = 32
    data[0x43B] = 12
    return bytes(data)


def signed_fat_macho_fixture() -> bytes:
    """Generated fat32 container with independently signed AArch64 and x86-64 members."""
    arm = signed_macho_fixture(0x0100000C)
    x64 = signed_macho_fixture(0x01000007)
    data = bytearray(0x2500)
    for offset, value in [
        (0, 0xCAFEBABE),
        (4, 2),
        (8, 0x0100000C),
        (16, 0x1000),
        (20, 0x500),
        (24, 12),
        (28, 0x01000007),
        (36, 0x2000),
        (40, 0x500),
        (44, 12),
    ]:
        data[offset:offset + 4] = value.to_bytes(4, "big")
    data[0x1000:0x1500] = arm
    data[0x2000:0x2500] = x64
    return bytes(data)


def universal_signature_review(binary: Path, directory: Path, *, record: bool) -> list[list]:
    """Review persisted signature ranges independently of selected universal member."""
    directory.mkdir()
    path = directory / "signed-fat.macho"
    original = signed_fat_macho_fixture()
    expected = bytearray(original)
    expected[0x1200] = 0xA1
    path.write_bytes(original)
    with PtySession(binary, path, "universal Mach-O signature review", record=record) as session:
        session.send(F4 + F2, "Open Hex mode")
        session.send(F5 + b"1200\r", "Go to covered bytes in the AArch64 member")
        session.send(F3 + b"A1", "Stage one covered-byte edit")
        session.send(b"\x15", "Review every affected universal member", expect_output=b"Member 0 AArch64")
        if b"covered code" not in session.output:
            session.fail("the patch review omitted the covered-code signature outcome")
        session.send(ESC, "Return to the unchanged edit transaction")
        session.send(F9, "Save the ordinary byte edit", commit_path=path)
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit the saved file", expect_exit=True)
        session.finish()
        events = sanitized_events(session.events, str(directory.resolve()))

    with PtySession(binary, path, "reopen universal Mach-O signature edit") as session:
        session.send(F4 + F2 + F5 + b"1200\r", "Reopen the exact saved covered byte", expect_output=b"A1")
        session.send(F10, "Exit the reopened file", expect_exit=True)
        session.finish()
        session.expect_file(bytes(expected))
    return events


def pending_edits_after_kill(binary: Path, directory: Path) -> None:
    """Kill before F9, review, skip, discard, and explicitly save a recovered edit."""
    directory.mkdir()
    original = b"ABCD"
    draft = b"XqBCD"
    source = directory / "draft.bin"
    source.write_bytes(original)
    stamp = source.stat().st_mtime_ns
    env = {"XDG_STATE_HOME": str(directory / "state"), "XDG_CONFIG_HOME": str(directory / "config")}
    records = directory / "state" / "hiewbie" / "pending"

    def visit(
        name: str, *options: str, startup_input: bytes = b"", additional_files: tuple[str, ...] = ()
    ) -> PtySession:
        return PtySession(
            binary, source, name, editor_environment=env,
            editor_options=("--mode", "hex", *options), startup_input=startup_input,
            additional_files=additional_files,
        )

    def wait_for_draft(session: PtySession, length: int) -> None:
        """Wait until the draft has the document that is on the screen.

        The editor draws a new byte first and keeps it for a crash right after.
        """
        deadline = min(session.deadline, time.monotonic() + ACTION_SECONDS)
        while time.monotonic() < deadline:
            manifests = [item.read_bytes()[32:] for item in records.glob("*.pending")]
            if len(manifests) == 1 and json.loads(manifests[0])["target_len"] == length:
                return
            session.read_available(0.01)
        session.fail(f"the draft of {length} bytes was not kept")

    def kill_before_save() -> None:
        with visit("kill before saving") as session:
            session.send(F3 + b"58" + b"\x02" + b"71", "Replace A by X, then insert q")
            session.wait_for_screen("58 71 42 43-44", "missing staged bytes before SIGKILL")
            session.expect_file(original, mtime_ns=stamp)
            wait_for_draft(session, len(draft))
            session.crash_editor()
        if len(list(records.glob("*.pending"))) != 1:
            raise SmokeFailure("expected exactly one pre-save recovery manifest")

    def empty() -> None:
        if records.exists() and any(records.iterdir()):
            raise SmokeFailure("unexpected pending edit files")

    with visit("ordinary typeahead", "--kbd-flush", "off", startup_input=F3 + b"58") as session:
        session.wait_for_screen("58 42 43 44", "typeahead was lost without a recovery prompt")
        session.send(ESC, "Discard the ordinary edit")
        session.send(F10, "Exit after discard", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=stamp)
    empty()

    kill_before_save()
    before = {item.name: item.read_bytes() for item in records.iterdir()}
    for early in (b"n", b"y" + F9):
        with visit("typeahead before recovery", "--kbd-flush", "off", startup_input=early) as session:
            if not session.keyboard_query_answered:
                session.fail("the terminal did not receive the startup query")
            session.wait_for_screen("An earlier edit of this file was not saved", "queued input answered the recovery question")
            session.expect_file(original, mtime_ns=stamp)
            session.send(ESC, "Keep the pending edit")
            session.send(F10, "Exit after a fresh Esc", expect_exit=True)
            session.finish()
            session.expect_file(original, mtime_ns=stamp)
        if {item.name: item.read_bytes() for item in records.iterdir()} != before:
            raise SmokeFailure("queued input changed the draft")
    with visit("skip the draft") as session:
        session.wait_for_screen("An earlier edit of this file was not saved", "missing recovery prompt")
        session.resize(22, 4)
        session.send(b"n", "No discard while the question is hidden", require_output=False)
        session.resize(WIDTH, HEIGHT)
        session.wait_for_screen("the earlier edit is erased", "missing review after resize")
        session.send(ESC, "Keep the draft for later")
        session.send(F3 + b"FE" + ESC, "Discard an unrelated edit in this visit")
        session.send(F10, "Exit after skipping", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=stamp)
    with visit("discard a recovered edit") as session:
        session.wait_for_screen("length 4 \u2192 5h", "missing draft length")
        session.send(b"y", "Open the saved draft as pending Hex bytes")
        session.wait_for_screen("58 71 42 43-44", "wrong restored bytes")
        session.expect_file(original, mtime_ns=stamp)
        session.send(ESC, "Discard recovered changes")
        session.send(F10, "Exit without saving", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=stamp)
    empty()

    kill_before_save()
    with visit("decline crash recovery") as session:
        session.wait_for_screen("the earlier edit is erased", "missing explicit discard")
        session.send(b"n", "Delete only the draft")
        session.send(F10, "Exit after discard", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=stamp)
    empty()

    profile = directory / "off.json"
    profile.write_bytes(b'{"version":1,"active":"classic","profiles":{},"spill":{"journal":false}}')
    with visit("journal disabled", "--config", profile.name) as session:
        session.send(F3 + b"59", "Replace while journaling is disabled")
        session.wait_for_screen("59 42 43 44", "failed staged overwrite with opt-out")
        session.crash_editor()
        session.expect_file(original, mtime_ns=stamp)
    empty()

    kill_before_save()
    with visit("save a recovered edit") as session:
        session.wait_for_screen("An earlier edit of this file was not saved", "missing prompt after second kill")
        session.send(b"Y", "Recover the exact changed layout")
        session.wait_for_screen("58 71 42 43-44", "recovered layout differs")
        session.expect_file(original, mtime_ns=stamp)
        session.send(F9, "Commit recovered changes", commit_path=source)
        session.expect_file(draft)
        session.send(F10, "Exit after save", expect_exit=True)
        session.finish()
    empty()
    with visit("reopen after saving") as session:
        session.wait_for_screen("58 71 42 43-44", "wrong committed data")
        session.send(F10, "No second offer", expect_exit=True)
        session.finish()
        session.expect_file(draft)

    # The committed file now ends in an unpaired byte. Replacing it must
    # keep the original size, even if a later append survives a crash.
    stamp = source.stat().st_mtime_ns
    words = ALT_F8 + END + UP + b"\r"
    with visit("append after a short word") as session:
        session.send(words + F3 + b"\t" + END + b"XY", "Overwrite D and append one aligned word")
        session.wait_for_screen("7158 4342 0058 0059", "missing aligned append before kill")
        session.expect_file(draft, mtime_ns=stamp)
        wait_for_draft(session, 8)
        session.crash_editor()
    # EDITMODE only offers byte tables. Choose Unicode in view, then come
    # back through History to recover the draft with this visit's table.
    other = directory / "other.bin"
    other.write_bytes(b"XX")
    with visit("recover an appended word", additional_files=(other.name,)) as session:
        session.wait_for_screen("An earlier edit of this file was not saved", "missing append recovery offer")
        session.send(ESC, "Keep the draft for the next visit")
        session.send(words, "Select Unicode OEM on the unchanged file")
        session.wait_for_screen("7158 4342 0044", "the source word changed before recovery")
        session.open_file(b"\x1b[24;5~", "Visit the second file", "other.bin")
        session.send(b"\x1b[23;5~", "Return to the first file through History")
        session.wait_for_screen("An earlier edit of this file was not saved", "missing return offer")
        session.send(b"Y", "Recover the overwritten byte and the new word")
        session.wait_for_screen("7158 4342 0058 0059", "recovered word bytes differ")
        session.send(b"\t" + END + BACKSPACE, "Retract only the appended word and alignment")
        frame = session.wait_for_screen("7158 4342 0058", "lost the existing partial word")
        if frame.cursor() != (1, 57) or frame.lines()[1][28:32] != "    ":
            session.fail("the recovered append did not retract as a whole cell")
        session.send(b"\x1a", "Undo one retraction")
        session.wait_for_screen("7158 4342 0058 0059", "undo did not restore the complete word")
        session.send(b"\x19", "Redo one retraction")
        session.expect_file(draft, mtime_ns=stamp)
        session.send(F9, "Commit only the changed final byte", commit_path=source)
        session.expect_file(b"XqBCX")
        session.send(F10, "Exit after the recovered word edit", expect_exit=True)
        session.finish()
        session.expect_file(b"XqBCX")
    if other.read_bytes() != b"XX":
        raise SmokeFailure("recovering the returned visit changed the other file")
    empty()


def wide_hex_rows(binary: Path, directory: Path) -> None:
    """A 32-byte row, profile overrides, and a pending byte through a resize."""
    from terminal_screen import TerminalScreen

    directory.mkdir()
    original = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ012345" * 24
    for name, options, stride in (
        ("default", (), 32),
        ("classic", ("--hiew-layout",), 16),
        ("saved", ("--config", "classic.json"), 16),
        ("override", ("--config", "classic.json", "--wide-layout"), 32),
        ("inspector-off", ("--config", "inspector-off.json"), 32),
    ):
        profile = directory / "classic.json"
        settings = b'{"version":1,"active":"user","profiles":{"user":{"layout":{"wide":false}}}}'
        profile.write_bytes(settings)
        (directory / "inspector-off.json").write_bytes(
            b'{"version":1,"active":"user","profiles":{"user":{"layout":{"inspector":false}}}}'
        )
        path = directory / f"{name}.bin"
        path.write_bytes(original)
        stamp = path.stat().st_mtime_ns
        args = ("--mode", "hex", "--offset", "0", *options)
        with PtySession(binary, path, f"wide Hex rows ({name})", editor_options=args) as session:
            def frame(width: int, step: int, *, check_glyphs: bool = True) -> TerminalScreen:
                screen = TerminalScreen(width, HEIGHT)
                screen.feed(session.output)
                lines = screen.lines()
                if f"{step:08X}:" not in lines[2] or (
                    check_glyphs and lines[1][14 + 3 * step:14 + 4 * step] != original[:step].decode()
                ):
                    session.fail(f"expected a complete {step}-byte Hex row at {width} columns")
                return screen

            session.resize(160, HEIGHT)
            frame(160, stride)
            session.send(DOWN + F3 + b"B", "Move one row and start a byte")
            if frame(160, stride).cursor() != (2, 14):
                session.fail("the low digit did not follow Down")
            session.resize(80, HEIGHT)
            if frame(80, 16).cursor() != (1 + stride // 16, 14):
                session.fail("resize moved the pending byte")
            session.resize(160, HEIGHT)
            if frame(160, stride).cursor() != (2, 14):
                session.fail("widening moved the pending byte")
            if name in ("default", "inspector-off"):
                for columns in (183, 184, 185, 183, 220):
                    session.resize(columns, HEIGHT)
                    reading = frame(columns, stride)
                    shown = name == "default" and columns >= 184
                    if reading.contains("At cursor  [pending]") != shown:
                        session.fail(f"wrong Inspector visibility at {columns} columns")
                    if shown:
                        lines = reading.lines()
                        rule = lines[1].index("│")
                        if any(line[rule] != "│" for line in lines[1:-1]):
                            session.fail("the Inspector rule did not reach the bottom of the view")
                    if reading.cursor() != (2, 14):
                        session.fail("the Inspector moved the low digit")
                session.send(F1 + b"v", "Toggle the Inspector without committing the byte")
                if frame(220, stride).contains("At cursor  [pending]") != (name == "inspector-off"):
                    session.fail("the Inspector toggle did not override the startup setting")
                session.resize(160, HEIGHT)
            session.send(F1 + END, "Inspect Hex layout settings")
            settings_view = session.wait_for_screen("Space to switch", "missing layout toggle", width=160)
            if not settings_view.contains(f"up to {stride}"):
                session.fail("wrong effective row limit in Hex Help")
            session.send(b" ", "Switch rows with the low digit pending")
            switched = 16 if stride == 32 else 32
            # At offset 16 the wide view now places the caret on the first row.
            if frame(160, switched, check_glyphs=False).cursor() != (1 + stride // switched, 14 + 3 * (stride % switched)):
                session.fail("layout toggle moved the pending byte")
            session.expect_file(original, mtime_ns=stamp)
            session.send(b"C", "Finish the original byte")
            session.send(F9, "Commit a single byte after resize", commit_path=path)
            expected = original[:stride] + b"\xbc" + original[stride + 1:]
            session.expect_file(expected)
            saved = path.stat().st_mtime_ns
            session.send(F4 + F1 + F8 + F1, "Open Text table Help after changing the Hex row limit")
            help_view = session.wait_for_screen("[XlatTable]", "missing table Help", width=160)
            lines = help_view.lines()
            top = next(i for i, line in enumerate(lines) if "[XlatTable]" in line)
            border = lines[top]
            # Table Help follows the startup layout. The Hex switch only changes Hex rows.
            left, right = (36, 123) if stride == 32 else (6, 153)
            if border[left] != "╔" or border[right] != "╗":
                session.fail("the Hex switch changed the width of table Help")
            expected_keys = ["F4", "F6", "F8", "F9"]
            if stride == 32:
                expected_keys += ["F2", "F7"]
            bottom = top + len(expected_keys) + 1
            if lines[bottom][left] != "╚" or any(
                not line[left + 1:right].lstrip().startswith(key)
                for key, line in zip(expected_keys, lines[top + 1:bottom])
            ):
                session.fail("the visible table Help commands do not match the startup layout")
            session.send(END + UP + b" ", "Open the encoding catalog from the Native Help row")
            session.wait_for_screen("Native encodings", "the Native Help row lost its binding", width=160)
            if name in ("default", "classic"):
                session.send(b"1251", "Filter the native catalog before opening Help")
                for command in (F1, CTRL_G):
                    session.send(command, "Open the encoding commands above the filtered catalog")
                    for cols in (335, 80, 160):
                        session.resize(cols, HEIGHT)
                        # The last command: the frame may arrive in parts.
                        popup = session.wait_for_screen("- Detect", "missing nested encoding Help", width=cols)
                        border = next(line for line in popup.lines() if "[Encoding]" in line)
                        width = min(cols, 100) - 12 if stride == 32 else cols - 12
                        x = (cols - width) // 2
                        if border[x] != "╔" or border[x + width - 1] != "╗":
                            session.fail("nested Help lost its startup layout during resize")
                        if not popup.contains("CodePg") or not popup.contains("Detect"):
                            session.fail("nested Help clipped an encoding command")
                    session.send(ESC, "Return to the filtered catalog")
                    catalog = session.wait_for_screen("Windows-1251", "lost the selected code page", width=160)
                    if not catalog.contains(": 1251") or catalog.contains("[Encoding]"):
                        session.fail("closing Help changed the filter or left its frame visible")
            session.send(ESC, "Cancel the encoding catalog")
            session.expect_file(expected, mtime_ns=saved)
            session.send(F10, "Exit the editor", expect_exit=True)
            session.finish()
            session.expect_file(expected)
        if profile.read_bytes() != settings:
            raise SmokeFailure("session layout changed the saved profile")
    hex_end_on_partial_rows(binary, directory)


def later_hex_keys(binary: Path, directory: Path) -> None:
    """Row width, row alignment and block shift with the 8.63 and later keys."""
    directory.mkdir()
    original = bytes(range(256)) * 4
    shift_f11, shift_down = b"\x1b[23;2~", b"\x1b[1;2B"
    for name, options, stride in (
        ("classic", (), 16),
        ("later", ("--later-keys", "on", "--hex-line-width", "12"), 12),
    ):
        path = directory / f"{name}.bin"
        path.write_bytes(original)
        stamp = path.stat().st_mtime_ns
        args = ("--mode", "hex", "--offset", "0", *options)
        with PtySession(binary, path, f"Hex rows with the {name} keys", editor_options=args) as session:
            def rows(first: int, step: int, label: str) -> None:
                session.wait_until(
                    lambda lines, _: f"{first:08X}:" in lines[1] and f"{first + step:08X}:" in lines[2],
                    f"{label}: expected {step}-byte rows from {first:X}",
                )

            def at(offset: int, label: str) -> None:
                session.wait_until(lambda lines, _: f"{offset:08X}" in lines[0], label)

            def command(identifier: str) -> None:
                session.send(catalog_command_keys(identifier), f"Run {identifier}")

            rows(0, stride, "start")
            if name == "later":
                session.send(shift_f11, "Switch to adaptive rows")
                rows(0, 16, "Shift+F11")
                session.send(shift_f11, "Return to fixed rows")
                rows(0, 12, "Shift+F11 again")
                session.resize(60, HEIGHT)
                session.wait_for_screen("00000008:", "12 bytes do not fit 60 columns", width=60)
                session.resize(WIDTH, HEIGHT)
                rows(0, 12, "the wide window again")
                command("navigate.offset-relative")
            else:
                session.send(shift_f11, "Open Jump")
            session.wait_for_screen("║  03020100  ║", "Jump did not open")
            session.send(ESC, "Close Jump")
            session.send(F5 + b"25\r", "Go to 25h")
            at(0x25, "Goto missed 25h")
            if name == "later":
                session.send(b"/", "Start a row at 25h")
            else:
                session.send(b"/", "HIEW 8.63 ignores the key", require_output=False)
                rows(0, stride, "the ignored key")
                command("view.align-hex-row")
            rows(0x25 % stride, stride, "the aligned row")
            session.send(F5 + b"200\r", "Leave the aligned rows")
            at(0x200, "Goto missed 200h")
            session.send(BACKSPACE, "Return to the aligned rows")
            at(0x25, "Backspace lost the byte")
            session.wait_until(
                lambda lines, _: any(f"{0x25:08X}:" in line for line in lines),
                "Backspace lost the aligned rows",
            )
            session.send(b"*" + RIGHT * 3 + b"*", "Mark four bytes")
            at(0x28, "the mark did not end at 28h")
            session.send(shift_down, "Press Shift+Down on the finished block")
            at(0x28 + stride, "Shift+Down missed the next row")
            session.send(b"[", "Go to the first byte of the block")
            at(0x25 + (stride if name == "later" else 0), "the block has the wrong start")
            if name == "classic":
                command("block.shift-forward")
                at(0x25 + stride, "the command did not move the block")
            session.expect_file(original, mtime_ns=stamp)
            session.send(F10, "Exit without changes", expect_exit=True)
            session.finish()
            session.expect_file(original, mtime_ns=stamp)


def hex_end_on_partial_rows(binary: Path, directory: Path) -> None:
    """The same 16 bytes fill a classic row and leave a wide row half full."""
    from terminal_screen import TerminalScreen

    original = b"A" * 16
    for name, width, options, keys, offset in (
        ("narrow", 80, (), F3 + END, 15),
        ("classic", 160, ("--hiew-layout",), F3 + END, 15),
        ("wide", 160, (), F3 + END, 16),
        ("view", 160, (), END + F3, 15),
    ):
        path = directory / f"end-{name}.bin"
        path.write_bytes(original)
        stamp = path.stat().st_mtime_ns
        args = ("--mode", "hex", "--offset", "0", *options)
        with PtySession(binary, path, f"End on a Hex row ({name})", editor_options=args) as session:
            if width != WIDTH:
                session.resize(width, HEIGHT)
            session.send(keys, "Select the row end before or after entering edit mode")
            screen = TerminalScreen(width, HEIGHT)
            screen.feed(session.output)
            if screen.cursor() != (1, 13 + 3 * offset):
                session.fail("End selected the wrong digit on the last row")
            session.send(b"58" + ESC, "Cancel the change at the row end")
            session.expect_file(original, mtime_ns=stamp)
            session.send(keys + b"58", "Repeat the edit at the row end")
            if offset == len(original):
                session.send(b"59" + BACKSPACE, "Remove only the last appended byte")
                session.send(b"\x1a\x19", "Undo and redo the removal")
            session.expect_file(original, mtime_ns=stamp)
            session.send(F9, "Commit the row end edit", commit_path=path)
            expected = original[:offset] + b"X"
            session.expect_file(expected)
            session.send(F10, "Exit after the save", expect_exit=True)
            session.finish()
            session.expect_file(expected)


def discard_resize(binary: Path, directory: Path) -> None:
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "discard and resize") as session:
        session.send(F3, "F3: begin editing")
        session.send(b"FE", "overwrite a byte without saving")
        session.resize(20, 4)
        session.resize(WIDTH, HEIGHT)
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(ESC, "Escape: discard and remain in view")
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(ESC, "Escape: exit after discard", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)


def display_base_workflow(binary: Path, directory: Path, *, record: bool) -> list[list]:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "com-layout.bin"
    data = b"\xEB\x04\x90\x90\x90\x90\xC3" + b"\x90" * 64
    path.write_bytes(data)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "presentation base and displayed Goto", read_only=True, record=record) as session:
        session.send(F4 + F2, "Select Hex")
        opening = len(session.output)
        session.send(b"\x1b[15;5~", "Ctrl+F5 opens Base", expect_output=b"+00000000")
        if b"[x]" not in session.output[opening:]:
            session.fail("Base did not show its close control")
        session.send(b"100\r", "Store a displacement of 0100h")
        session.send(b"\x1b[15;5~", "Reopen Base on the next preset", expect_output=b"+00000100")
        session.send(UP + b"\r", "Recall the stored displacement")
        session.send(b"\r", "Switch to Decode with the display base")
        session.send(b"1", "Follow the original near branch")
        session.send(BACKSPACE, "Return from the original branch target")
        session.send(F5 + b"106\r", "Goto displayed address 106h at physical offset 6")

        def capture() -> tuple[tuple[str, ...], tuple[int, int]]:
            screen = TerminalScreen(WIDTH, HEIGHT)
            screen.feed(session.output)
            return screen.lines(), screen.cursor()

        session.send(b"\x18", "Open Base with Ctrl+X fallback")
        rows, _ = capture()
        if "1Help" not in rows[-1]:
            session.fail("The Base preset footer did not label Help")
        session.send(b"*95" + LEFT, "Edit a preset with the caret inside the draft")
        draft = capture()
        if "1Help" not in draft[0][-1]:
            session.fail("The active Base preset footer did not label Help")
        session.send(CTRL_G, "Open the contextual Base Help through legacy input", expect_output=b"[Base]")
        session.send(bracketed_paste(b" \r" + F9), "Pasted keys cannot run This or save",
                     require_output=False)
        session.expect_current_frame(b"[Base]", "pasted keys closed or activated Base Help")
        session.send(ESC, "Dismiss Help and restore the active preset")
        if capture() != draft:
            session.fail("Base Help changed the preset or its interior caret")
        session.send(F1, "Open the same Base Help with F1", expect_output=b"[Base]")
        session.send(b" ", "Anchor the current address to zero using the first Help row")
        rows, _ = capture()
        if "-00000006:" not in rows[1]:
            session.fail("Base did not anchor the selected physical byte")
        session.send(b"\x18-10", "Edit a trial negative base")
        session.send(ESC, "Cancel the draft while keeping Base open")
        session.send(ESC, "Close Base")
        session.send(b"\x18" + b"0\r", "Reset the presentation base")
        session.send(ESC, "Exit the read-only view", expect_exit=True)
        session.finish()
        session.expect_file(data, mtime_ns=mtime_ns)
        return sanitized_events(session.events, str(path.parent.resolve()))


def encoded_text_strings(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    directory.mkdir()
    path = directory / "encoded-strings.bin"
    original = b"\xff" + "Word🙂\0Last".encode("utf-16-be")
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "Text profile in the strings browser", record=record) as session:
        session.send(F4 + F1, "Select Text")
        session.send(b"\x1b[19;5~", "Open the encoding profile picker")
        session.send(b"\x1b[4~" + F6 + b"\r", "Select odd-aligned UTF-16BE")
        session.send(b"\x17", "Collect strings using the current Text profile",
                     expect_output=b"0000000F       8  UTF-16BE/Odd  Last")
        session.send(DOWN + b"\r", "Follow the second string")
        redraw = len(session.output)
        session.resize(WIDTH + 1, HEIGHT)
        if b"0000000F" not in session.output[redraw:]:
            session.fail("selected string did not land on file offset 0F")
        session.send(BACKSPACE, "Return to the list")
        session.send(ESC, "Close the collection")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime_ns)
        return sanitized_events(session.events, str(path.parent.resolve()))


def binary_block_output_rows(binary: Path, directory: Path) -> None:
    directory.mkdir()
    header = b"HiewXlat\0".ljust(14, b"\0") + b"\x05\x40"
    name = b"PairedXLT".ljust(16, b"\0")
    output, input_map, case = (bytearray(range(256)) for _ in range(3))
    output[0x41] = output[0x42] = 0x51
    output[0xE9] = 0x91
    input_map[0x41], input_map[0x51] = 0x52, 0x41
    case[0x41] = 0x90
    (directory / "hiew.xlt").write_bytes(header + name + output + input_map + case)
    ini = directory / "tables.ini"
    ini.write_text("[HiewIni 5.03]\n", encoding="ascii")
    selected = bytes.fromhex("41 00 E9 00 93 03 42 00")
    for start in (0, 1):
        path = directory / f"source-{start}.bin"
        original = b"#" * start + selected + b"#"
        path.write_bytes(original)
        mtime = path.stat().st_mtime_ns
        with PtySession(binary, path, f"Binary output rows at offset {start}",
                        editor_options=("--mode", "hex", "--ini", ini.name)) as session:
            session.send(ALT_F8 + HOME + DOWN + b"\r", "Display through PairedXLT")
            session.wait_until(lambda lines, _: lines[1].count("Q") == 2,
                               "PairedXLT did not map A and B to Q in the byte row")
            session.send(F5 + str(start).encode() + b"\r*" + RIGHT * 7 + b"*",
                         "Select eight bytes including the last NUL")

            def check_range() -> None:
                session.wait_until(
                    lambda lines, _: f"{start + 7:08X}" in lines[0]
                    and "00000000" in lines[1] and lines[1].count("Q") == 2,
                    "Output changed the cursor, top row or display profile",
                )
                session.expect_file(original, mtime_ns=mtime)

            check_range()
            for row, steps, expected in (
                ("asis", HOME, selected),
                ("xlt", HOME + DOWN, bytes.fromhex("51 00 91 00 93 03 51 00")),
                ("oem", HOME + DOWN * 2, bytes.fromhex("41 82 E2 42")),
                ("utf8", HOME + DOWN * 3, selected),
            ):
                target = directory / f"{row}-{start}.bin"
                guarded = b"head" + b"." * len(expected) + b"tail"
                target.write_bytes(guarded)
                session.send(F2 + target.name.encode() + b"\r4\r",
                             "Choose the destination range", expect_output=b"PairedXLT")
                session.send(steps + b"\r", "Review the selected output", expect_output=b"Write into the existing file")
                if row == "utf8":
                    session.expect_current_frame(b"Table: Utf-8", "the selected binary output row")
                session.send(ESC, "Refuse the overwrite and return to the form")
                session.send(ESC, "Close the form")
                if target.read_bytes() != guarded:
                    session.fail("refusal changed the destination")
                check_range()
                session.send(F2 + target.name.encode() + b"\r4\r" + steps + b"\r",
                             "Repeat the export with the retained mark", expect_output=b"Write into the existing file")
                session.send(b"y", "Confirm the overwrite", commit_path=target)
                if target.read_bytes() != b"head" + expected + b"tail":
                    session.fail(f"unexpected {row} export at {start}")
                check_range()
            session.send(F10, "Exit after exporting", expect_exit=True)
            session.finish()


def oem_block_export(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "source.bin"
    output = directory / "oem.txt"
    original = b"\xff" + "AéΓB".encode("utf-16-le")
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    output.write_bytes(b"HEAD----TAIL")
    with PtySession(binary, path, "export a marked block as OEM") as session:
        session.send(F5 + b"1\r*" + RIGHT * 7 + b"*", "Mark the UTF-16LE bytes starting at offset one")
        session.send(F2 + b"oem.txt\r4\r", "Open the output table chooser", expect_output=b"Unicode OEM/Even")
        session.send(DOWN + b"\r", "Review the existing destination", expect_output=b"Write into the existing file")
        if output.read_bytes() != b"HEAD----TAIL":
            session.fail("reviewing an OEM export changed the destination")
        session.send(b"y", "Write the exact OEM bytes only after confirmation", commit_path=output)
        if output.read_bytes() != b"HEADA\x82\xe2BTAIL":
            session.fail("OEM export did not preserve the destination prefix and suffix")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(F10, "Exit", expect_exit=True)
        session.finish()


def encoded_block_export(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    directory.mkdir()
    path = directory / "encoded-block.bin"
    decoded = "Word🙂\0Last"
    original = b"\xff" + decoded.encode("utf-16-be")
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "export a marked Text range as UTF-8", record=record) as session:
        session.send(F5 + b"1\r*", "Mark the start of the aligned range")
        session.send(RIGHT * (len(original) - 2) + b"*", "Mark the final source byte")
        session.send(F4 + F1, "Switch to Text with the marked range")
        session.send(b"\x1b[19;5~" + b"\x1b[4~" + F6 + b"\r", "Select odd-aligned UTF-16BE")
        session.send(catalog_command_keys("block.export"), "Open Write block from Text", expect_output=b"BlkLen:")
        session.send(b"export.txt\r\r", "Choose the destination and zero offset", expect_output=b"Utf-8")
        output = directory / "export.txt"
        session.send(b"\x1b[4~\r", "Select Utf-8 and publish the export", commit_path=output)
        if output.read_bytes() != decoded.encode():
            session.fail("export did not contain exactly the UTF-8 bytes")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime_ns)
        return sanitized_events(session.events, str(path.parent.resolve()))


def malformed_text_block_export(binary: Path, directory: Path) -> None:
    directory.mkdir()
    for profile, original in (
        ("utf8", b"prefix\xf0\x9f\r\nNUL\0end\xc3"),
        ("utf16", b"\xff\xfeA\x00\x00\xd8\x00\x00Z\x00\xa5"),
    ):
        path = directory / f"{profile}.bin"
        path.write_bytes(original)
        mtime_ns = path.stat().st_mtime_ns
        with PtySession(binary, path, f"raw export of malformed {profile} Text", read_only=True,
                        editor_options=("--mode", "hex")) as session:
            session.send(b"*" + RIGHT * (len(original) - 1) + b"*", "Mark every source byte")
            session.send(F4 + F1, "Open the marked file in Text")
            if profile == "utf8":
                session.send(F8 + b"\x1b[4~\r", "Select Utf-8 with raw byte fallback")
            session.send(catalog_command_keys("block.export"), "Open Write block from Text", expect_output=b"BlkLen:")
            output = directory / f"{profile}.raw"
            session.send(output.name.encode() + b"\r\r", "Choose the raw export destination",
                         expect_output=b"As Is")
            session.send(b"\r", "Export the marked bytes As Is", commit_path=output)
            if output.read_bytes() != original:
                session.fail("raw Text export changed malformed bytes or NULs")
            session.send(F10, "Exit the read-only view", expect_exit=True)
            session.finish()
            session.expect_file(original, mtime_ns=mtime_ns)


def string_browser(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    path = directory / "strings.bin"
    replacement = directory / "z-other.bin"
    data = b"\x00alpha-entry\x00\xffbravo-name\x00needle-target\x00tail\n"
    other_data = b"\x00other-document\x00"
    path.write_bytes(data)
    replacement.write_bytes(other_data)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "collect, filter and follow byte strings", read_only=True, record=record) as session:
        def step(data: bytes, label: str, expect: bytes) -> None:
            before = len(session.output)
            session.send(data, label)
            if session.output.find(expect, before) < 0:
                session.fail(f"missing string-browser output {expect!r} after {label}")

        session.send(F4, "Select the Hex view")
        session.send(F2, "Confirm Hex")
        step(b"\x1b[17;3~", "Alt+F6 collects strings from the file", b"A01  File")
        for mask, label in [
            (b"A--", "Collect ASCII only"),
            (b"-0-", "Collect even UTF-16LE only"),
            (b"--1", "Collect odd UTF-16LE only"),
            (b"-01", "Collect both UTF-16LE alignments"),
            (b"A01", "Return to the combined collection"),
        ]:
            session.send(F6, label)
            session.expect_current_frame(mask + b"  File", label)
        step(F9, "Open the wildcard filter", b" Filter ")
        session.send(bracketed_paste(b"needle-*"), "Paste the wildcard draft")
        session.send(bracketed_paste(b"\r\x1b[21~"), "Reject pasted terminal commands in the filter",
                     expect_output=b"control")
        session.send(F1, "Open filter input Help", expect_output=b"[StringEdit]")
        session.send(ESC, "Restore the filter draft")
        session.send(b"\r", "Filter the collection to needle-target")
        session.send(F9 + PAGE_DOWN, "Open accepted filter history", expect_output=b"History")
        session.send(b"\r", "Recall the filter without restarting collection")
        session.send(ESC, "Return to the same filtered results")
        session.expect_file(data, mtime_ns=mtime_ns)
        step(F5, "Open Strings Goto", b" Goto ")
        session.send(bracketed_paste(b"0x0E"), "Paste a hexadecimal address in Strings Goto")
        session.send(b"\r", "Goto an arbitrary byte from Strings")
        session.expect_current_frame(b"0000000E", "the checked Strings Goto target")
        step(BACKSPACE, "Return to the filtered Strings list", b" Strings ")
        session.send(b"\r", "Enter goes to the filtered string's byte range")
        session.send(F5 + b"0\r", "Goto the file start from the string result")
        before = len(session.output)
        session.send(BACKSPACE, "Return to the string bytes first")
        if b" Strings " in session.output[before:]:
            session.fail("Backspace skipped the newer Goto origin")
        step(BACKSPACE, "Backspace restores the collection and original viewport", b" Strings ")
        session.send(ESC, "Close the strings list")
        step(b"\x17", "Ctrl+W opens the strings list through the fallback", b" Strings ")
        session.send(b"\r", "Leave the results available for Backspace")
        session.send(F9, "Open Files with a return to Strings still pending", expect_output=b">UP---DIR<")
        session.send(DOWN + b"\r", "Open the replacement file", expect_output=b"other-document")
        before = len(session.output)
        session.send(BACKSPACE, "Backspace cannot return to a different file's results", require_output=False)
        if b" Strings " in session.output[before:]:
            session.fail("the previous file's string collection survived replacement")
        step(b"\x17", "Collect strings from the replacement file", b" Strings ")
        session.send(ESC, "Close the replacement file's results")
        session.send(ESC, "Exit the read-only viewer", expect_exit=True)
        session.finish()
        session.expect_file(data, mtime_ns=mtime_ns)
        if replacement.read_bytes() != other_data:
            session.fail("string collection changed the replacement file")
        return sanitized_events(session.events, str(path.parent.resolve()))


def strings_store(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "input.bin"
    output = directory / "strings.txt"
    original = bytearray(96)
    original[:3] = b"ABC"
    original[8:16] = b"XYZ\x82POST"
    original[24:33] = b"RUN4\x82TAIL"
    original[48:54] = "THR".encode("utf-16le")
    original[65:71] = "ODD".encode("utf-16le")
    expected = (b" 00000000: ABC\x07\r\n" b" 0000000C: POST\x07\r\n"
                b" 00000018: RUN4\r\n" b" 0000001D: TAIL\x07\r\n"
                b" 00000030: THR\x07\r\n" b" 00000041: ODD\x07\r\n")
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "Strings Store writes independent checked output", read_only=True) as session:
        session.send(b"\x17", "Collect the mixed ASCII and UTF-16LE rows", expect_output=b"A01  File")
        session.send(CTRL_G, "Open Strings Help without F1", expect_output=b"[Strings]")
        session.send(DOWN * 6 + b" ", "Run Store from Help without F10", expect_output=b" Store ")
        session.send(b"canceled.txt" + LEFT * 2, "Enter an uncommitted output path")
        session.send(CTRL_G, "Open Store Help without F1", expect_output=b"[Strings Store]")
        session.send(bracketed_paste(b"unwanted.txt\r" + F10), "Keep pasted input inside Store Help",
                     require_output=False)
        session.send(ESC, "Return to the uncommitted Store draft", expect_output=b"canceled.txt")
        session.send(ESC, "Cancel the Store prompt")
        if any((directory / name).exists() for name in ("canceled.txt", "unwanted.txt")):
            session.fail("Store Help or Cancel wrote an uncommitted output")
        session.expect_current_frame(b"A01  File", "the retained list after canceled Store")

        session.send(F10 + b"strings.txt\r", "Store the mixed list", commit_path=output)
        if output.read_bytes() != expected:
            session.fail("Strings Store bytes differ from the H22 fixture")
        session.send(F2, "Hide offsets in the list")
        session.send(F10, "Reopen Store after publishing the mixed list")
        session.expect_current_frame(b"strings.txt", "the last published destination")
        session.send(b"hidden.txt\r", "Replace the default and store with offsets off",
                     commit_path=directory / "hidden.txt")
        if (directory / "hidden.txt").read_bytes() != expected:
            session.fail("The display toggle changed the Store output")

        session.send(F10 + b"strings.txt\r", "Review an existing destination")
        session.expect_current_frame(b"Replace the existing file", "the replacement confirmation")
        session.send(ESC, "Cancel replacement and return to the same path")
        session.expect_current_frame(b"strings.txt", "the path after rejecting replacement")
        if output.read_bytes() != expected:
            session.fail("Cancel replaced the existing output")
        session.send(CTRL_U + b"input.bin" + LEFT * 2, "Edit the source alias with an interior caret")

        def capture() -> tuple[tuple[str, ...], tuple[int, int]]:
            screen = TerminalScreen(WIDTH, HEIGHT)
            screen.feed(session.output)
            return screen.lines(), screen.cursor()

        _, before_caret = capture()
        session.send(b"\r", "Reject the open source as output")
        rows, after_caret = capture()
        if (not any(" Store " in row for row in rows) or not any("input.bin" in row for row in rows[1:])
                or not any("distinct" in row for row in rows) or after_caret != before_caret):
            session.fail("A failed Strings export lost the active path or its interior caret")
        session.expect_file(bytes(original), mtime_ns=mtime_ns)
        session.send(bracketed_paste(b"wrong.txt\r" + F10), "Reject controls pasted into the output path")
        rows, after_caret = capture()
        if after_caret != before_caret or not any("input.bin" in row for row in rows[1:]):
            session.fail("Rejected path paste changed the retained draft or caret")
        corrected = directory / "corrected.txt"
        session.send(CTRL_U + b"corrected.txt\r", "Publish a corrected path without reopening the prompt",
                     commit_path=corrected)
        if corrected.read_bytes() != expected:
            session.fail("Retrying Strings Store changed the collected bytes")
        output_mtime = corrected.stat().st_mtime_ns
        session.send(F10 + b"unsubmitted.txt" + LEFT, "Build another draft at an interior caret")
        before_history = capture()
        session.send(PAGE_DOWN, "Open the published Store path history", expect_output=b"History")
        rows, _ = capture()
        if not any("corrected.txt" in row for row in rows) or any("input.bin" in row for row in rows[1:]):
            session.fail("Store history did not distinguish completed outputs from refused paths")
        session.send(ESC, "Close Store history without taking a path")
        if capture() != before_history:
            session.fail("Canceling Store history changed the draft or its caret")
        session.send(PAGE_DOWN + b"\r", "Recall the last output without confirming replacement")
        rows, _ = capture()
        if (not any("corrected.txt" in row for row in rows) or any("Replace the existing file" in row for row in rows)
                or corrected.read_bytes() != expected or corrected.stat().st_mtime_ns != output_mtime):
            session.fail("Recalling the Store history submitted or changed the existing output")
        session.send(ESC, "Cancel the recalled path")
        session.send(ESC, "Close the collection")
        session.send(ESC, "Exit the read-only editor", expect_exit=True)
        session.finish()


def strings_mouse(binary: Path, directory: Path, *, record: bool = False) -> list[list]:
    directory.mkdir()
    path = directory / "strings-mouse.bin"
    original = b"\x00alpha-entry\x00bravo-name\x00needle-target\x00tail-end\x00"
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "Strings mouse selection, modal isolation, and exact navigation",
                    record=record) as session:
        session.send(b"\x17", "Collect strings", expect_output=b"needle-target")
        session.send(mouse_click(35, 6) * 2, "Double-click the second string to follow its bytes",
                     expect_output=b"PutBlk")
        session.send(BACKSPACE, "Return to the same Strings selection", expect_output=b" Strings ")
        session.send(b"\x1b[<65;36;7M", "Move to the next string with the wheel")
        session.send(b"\r", "Follow the wheel-selected string", expect_output=b"PutBlk")
        session.send(BACKSPACE, "Restore the list after wheel navigation", expect_output=b" Strings ")

        type_options = b"\x1b[17;2~"
        session.send(type_options, "Open the Strings Type chooser", expect_output=b" Type ")
        session.send(mouse_click(30, 13), "Stage CP866 with a single click")
        # The list shares cells with the Type window, so the renderer skips
        # the cells that did not change; read the screen.
        def header(text: str, failure: str) -> None:
            session.wait_until(lambda rows, _: any(text in row for row in rows), failure)

        session.send(mouse_click(65, 4), "Cancel the staged type using its close control")
        header("A01  File", "Canceling Type did not return to the Strings list")
        session.send(type_options, "Reopen Type", expect_output=b" Type ")
        session.send(mouse_click(30, 12) * 2, "Apply CP437 with two complete clicks")
        header("CP437  File", "Applying CP437 did not reach the Strings list")

        session.send(F9 + b"needle-*\r", "Apply a filter before testing nested modal input",
                     expect_output=b"needle-target")
        session.send(CTRL_G, "Open Strings Help without F1", expect_output=b"[Strings]")
        session.send(DOWN * 5 + b" ", "Run Filter through Help without F9", expect_output=b" Filter ")
        session.expect_current_frame(b"Help", "the active Strings Filter footer")
        session.send(CTRL_G, "Open Help above the filter without F1", expect_output=b"[StringEdit]")
        session.send(mouse_click(74, 6), "Close only the topmost Help", expect_output=b" Filter ")
        session.send(PAGE_DOWN, "Open accepted filter history", expect_output=b"History")
        session.send(mouse_click(74, 9), "Ignore the covered filter close control",
                     require_output=False)
        session.send(ESC, "Dismiss history while keeping the filter draft")
        session.send(mouse_click(74, 9), "Cancel the draft using its close control",
                     expect_output=b"needle-target")

        # H22-07 put the list in HIEW's frame; its close control is at x73-75.
        session.send(b"\x1b[<0;75;3M", "Press the list close control before resizing",
                     require_output=False)
        session.resize(40, 10)
        session.send(b"\x1b[<0;75;3m", "Ignore the release at stale pre-resize coordinates",
                     require_output=False)
        session.resize(WIDTH, HEIGHT)
        session.send(mouse_click(74, 2), "Close Strings using the resized frame",
                     expect_output=b"PutBlk")
        session.expect_file(original, mtime_ns=mtime_ns)

        session.send(b"\x17", "Collect the unfiltered strings again", expect_output=b"needle-target")
        session.send(mouse_click(35, 6), "Select bravo-name with one click")
        session.send(b"\x1b[<65;36;7M", "Wheel to needle-target")
        session.send(b"\r", "Follow the selected source span", expect_output=b"PutBlk")
        session.save_hex_patch(b"A5", "Save a marker at the mouse-selected string", path)
        expected = bytearray(original)
        expected[original.index(b"needle-target")] = 0xA5
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit and restore terminal modes", expect_exit=True)
        session.finish()
        return sanitized_events(session.events, str(path.parent.resolve()))


def read_only(binary: Path, directory: Path) -> None:
    path, mtime_ns = fixture(directory)
    with PtySession(binary, path, "read-only refusal", read_only=True) as session:
        session.send(F3, "F3: refused read-only edit")
        session.send(b"DE", "typed hex must not enter an edit", require_output=False)
        session.send(F9, "Open file picker in read-only view")
        session.send(ESC, "Return to the same read-only file")
        session.send(CTRL_E, "Ctrl+E: refused read-only edit fallback")
        session.expect_current_frame(b"FRO", "a refused edit changed the access token")
        session.expect_current_frame(b"open read-only", "the edit refusal did not identify read-only mode")
        session.send(b"AD", "typed hex remains inert", require_output=False)
        session.send(CTRL_S, "Ctrl+S: refused read-only save", require_output=False)
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)
        session.send(ESC, "one Escape exits read-only view", expect_exit=True)
        session.finish()
        session.expect_file(FIXTURE_BYTES, mtime_ns=mtime_ns)


def pe_fixture_bytes() -> bytes:
    """Generate PE32+ metadata and known branch bytes; no imported executable."""
    data = bytearray(0x400)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 0x3C, 0x80)
    data[0x80:0x84] = b"PE\0\0"
    struct.pack_into("<HH", data, 0x84, 0x8664, 1)
    struct.pack_into("<H", data, 0x94, 0xF0)
    optional = 0x98
    struct.pack_into("<H", data, optional, 0x20B)
    struct.pack_into("<I", data, optional + 16, 0x1000)
    struct.pack_into("<Q", data, optional + 24, 0x140000000)
    struct.pack_into("<II", data, optional + 32, 0x1000, 0x200)
    struct.pack_into("<II", data, optional + 56, 0x2000, 0x200)
    section = optional + 0xF0
    data[section:section + 5] = b".text"
    struct.pack_into("<IIII", data, section + 8, 0x20, 0x1000, 0x200, 0x200)
    struct.pack_into("<I", data, section + 36, 0x60000020)
    data[0x200:0x208] = bytes.fromhex("EB 04 90 90 90 90 C3 90")
    return bytes(data)


def pe_goto_alignment_fixture(*, pe32_plus: bool) -> bytes:
    """Two independent sections with backed bytes below SectionAlignment."""
    data = bytearray(0x1400)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 0x3C, 0x80)
    data[0x80:0x84] = b"PE\0\0"
    machine, optional_size = (0x8664, 0xF0) if pe32_plus else (0x14C, 0xE0)
    struct.pack_into("<HHIIIHH", data, 0x84, machine, 2, 0, 0, 0, optional_size, 2)
    optional = 0x98
    struct.pack_into("<H", data, optional, 0x20B if pe32_plus else 0x10B)
    struct.pack_into("<I", data, optional + 16, 0x1000)
    if pe32_plus:
        struct.pack_into("<Q", data, optional + 24, 0x140000000)
    else:
        struct.pack_into("<I", data, optional + 28, 0x400000)
    struct.pack_into("<II", data, optional + 32, 0x1000, 0x200)
    struct.pack_into("<II", data, optional + 56, 0x3000, 0x200)
    for index, (name, virtual_size, rva, start, flags, marker) in enumerate((
        (b".text", 0x800, 0x1000, 0x200, 0x60000020, b"A"),
        (b".data", 0x900, 0x2000, 0xA00, 0xC0000040, b"B"),
    )):
        section = optional + optional_size + index * 40
        data[section:section + len(name)] = name
        struct.pack_into("<IIII", data, section + 8, virtual_size, rva, 0x800, start)
        struct.pack_into("<I", data, section + 36, flags)
        data[start:start + 0x800] = marker * 0x800
    data[0x1200:] = b"Z" * 0x200
    return bytes(data)


def mixed_navigation_pe_bytes() -> bytes:
    image = bytearray(pe_fixture_bytes())
    struct.pack_into("<I", image, 0x190, 0x200)
    image[0x208:0x400] = b"\xcc" * (0x400 - 0x208)
    image[0x240:0x245] = b"\xe9" + struct.pack("<i", 0x206 - 0x245)
    image[0x3E0:0x3E5] = b"\xe9" + struct.pack("<i", 0x2A0 - 0x3E5)
    for offset in (0x288, 0x2A8, 0x2C8):
        image[offset:offset + 4] = bytes.fromhex("D1 E2 F3 C4")
    return bytes(image)


def pe_coff_metadata_fixture() -> bytes:
    image = bytearray(pe_fixture_bytes())
    # One synthetic COFF file symbol and two auxiliary records.
    struct.pack_into("<II", image, 0x8c, len(image), 3)
    image.extend(struct.pack("<8sIhHBB", b".file", 0, -2, 0, 103, 2))
    image.extend(b"src/generated/two_aux_records.c".ljust(36, b"\x00"))
    image.extend(struct.pack("<I", 4))
    return bytes(image)


def pe_header_commands(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "header.bin"
    original = pe_coff_metadata_fixture()
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "execute PE header commands from Help",
                    editor_options=("--mode=hex",)) as session:
        def capture() -> tuple[str, ...]:
            screen = TerminalScreen(WIDTH, HEIGHT)
            screen.feed(session.output)
            return screen.lines()

        session.send(F8, "Open PE summary", expect_output=b"Count of sections")
        session.send(F1, "Open PE summary Help", expect_output=b"Toggle UTC timestamp display")
        session.send(DOWN * 4 + b" ", "Open sections from Help", expect_output=b"VirtSize")
        session.wait_until(
            lambda lines, _: lines[6][8:71] == "╔═Number  Name   VirtSize   RVA    PhysSize  Offset    Flag═══╗"
            and lines[19][8:22] == "╚═ Offset out ",
            "the PE section header and outside indicator moved",
        )
        session.send(F1, "Open section Help", expect_output=b"[PE Object]")
        session.send(ESC, "Return from section Help", expect_output=b"VirtSize")
        session.send(ESC, "Return to the PE summary")
        session.send(b"n", "Open the COFF symbol list", expect_output=b".file")
        session.send(CTRL_G, "Open PE metadata Help without F1", expect_output=b"[PE metadata]")
        session.send(DOWN * 3 + b" ", "Open the section table through metadata Help",
                     expect_output=b"VirtSize")
        session.send(ESC, "Leave the section table")
        session.send(b"n", "Return to COFF symbols")
        session.send(b"a" + END, "Select the last COFF auxiliary record")
        auxiliary = capture()
        if not any("FO 424+12" in row for row in auxiliary) or "Help" not in auxiliary[-1]:
            session.fail("the COFF auxiliary panel did not show its record and local Help")
        session.send(F2, "Show the details of the auxiliary record")
        session.wait_until(lambda lines, _: any("║ Record   FO 424+12 " in line for line in lines),
                           "F2 did not show the auxiliary record")
        session.send(ESC, "Close the details")
        session.send(F3 + F8 + F9 + F10, "Ignore parent commands in the auxiliary panel",
                     require_output=False)
        if capture() != auxiliary:
            session.fail("a parent command changed the COFF auxiliary panel")
        session.send(CTRL_G, "Open COFF auxiliary Help without F1", expect_output=b"[COFF auxiliary records]")
        session.send(b"\r", "Return from Help without following the record")
        if capture() != auxiliary:
            session.fail("Help did not restore the selected COFF auxiliary record")
        session.send(b"\r", "Follow the selected auxiliary record's backing bytes")
        if "00000424│" not in capture()[0]:
            session.fail("Enter did not follow the exact auxiliary record offset")
        session.send(ESC, "Close the document", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime)

    # HDR-24: only the eight ImageBase bytes at optional header offset 24 change.
    changed = bytearray(original)
    struct.pack_into("<Q", changed, 0x98 + 24, 0x180000000)
    with PtySession(binary, path, "edit the PE32+ image base",
                    editor_options=("--mode=hex",)) as session:
        session.send(F8 + ALT_F5, "Open the image base value", expect_output=b"0000000140000000")
        session.send(b"180000000\r", "Enter the new image base")
        session.expect_file(original, mtime_ns=mtime)
        session.send(F9, "Stage the header field")
        session.wait_until(
            lambda lines, _: "Header ImageBase 140000000 -> 180000000 staged" in lines[-2],
            "Update did not report the old and new image base",
        )
        session.expect_file(original, mtime_ns=mtime)
        session.send(F9, "Save the header field", commit_path=path)
        session.expect_file(bytes(changed))
        session.send(ESC, "Close the document", expect_exit=True)
        session.finish()
    with PtySession(binary, path, "reopen the changed PE32+ image base",
                    editor_options=("--mode=hex",)) as session:
        session.send(F8, "Open PE summary")
        session.wait_until(
            lambda lines, _: any("Image base" in line and "00000001`80000000" in line for line in lines),
            "the reopened file does not show the saved image base",
        )
        session.send(ESC, "Close the summary")
        session.send(ESC, "Close the document", expect_exit=True)
        session.finish()
        session.expect_file(bytes(changed))


def pe_unwind_and_import_fixture() -> bytes:
    """PE32+ with two runtime functions, an ordinary and a delay-load import."""
    image = bytearray(pe_fixture_bytes())
    image.extend(bytes(0x400))
    optional = 0x98
    section = optional + 0xF0
    struct.pack_into("<IIII", image, section + 8, 0x600, 0x1000, 0x600, 0x200)
    struct.pack_into("<I", image, optional + 108, 16)

    def rva(at: int) -> int:
        return at + 0xE00

    for index, at, size in ((1, 0x300, 40), (3, 0x500, 24), (13, 0x340, 64)):
        struct.pack_into("<II", image, optional + 112 + index * 8, rva(at), size)
    struct.pack_into("<IIIII", image, 0x300, rva(0x380), 0, 0, rva(0x3E0), rva(0x3A0))
    struct.pack_into("<IIIIIIII", image, 0x340, 1, rva(0x3F0), rva(0x460), rva(0x440), rva(0x420), 0, 0, 0)
    for at in (0x380, 0x3A0):
        struct.pack_into("<QQ", image, at, rva(0x480), (1 << 63) | 17)
    struct.pack_into("<Q", image, 0x420, rva(0x4A0))
    struct.pack_into("<Q", image, 0x440, 0x140001000)
    for at, text in ((0x3E0, b"demo.dll"), (0x3F0, b"late.dll")):
        image[at:at + len(text)] = text
    for at, hint, text in ((0x480, 5, b"CreateWidget"), (0x4A0, 9, b"CloseWidget")):
        struct.pack_into("<H", image, at, hint)
        image[at + 2:at + 2 + len(text)] = text
    # Runtime functions: one with an exception handler, one without.
    struct.pack_into("<IIIIII", image, 0x500, 0x1000, 0x1007, rva(0x540),
                     0x1010, 0x1018, rva(0x560))
    image[0x540:0x544] = bytes((0x09, 4, 1, 0))
    struct.pack_into("<HHI", image, 0x544, 0x4204, 0, 0x1006)
    image[0x560:0x564] = bytes((0x01, 0, 0, 0))
    return bytes(image)


def pe_exception_and_raw_import_tables(binary: Path, directory: Path) -> None:
    """HDR-25 and HDR-26: both tables follow their records and return."""
    directory.mkdir()
    path = directory / "tables.exe"
    original = pe_unwind_and_import_fixture()
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns

    def shows(session: PtySession, rows: tuple[str, ...], problem: str) -> None:
        session.wait_until(
            lambda lines, _: all(any(row in line for line in lines) for row in rows),
            problem,
        )

    with PtySession(binary, path, "open the PE exception and raw import tables",
                    editor_options=("--mode=hex",)) as session:
        session.send(F8 + ALT_F4, "Open the exception table")
        shows(session, ("    0 00001000 00001007 00001340 00001006",
                        "    1 00001010 00001018 00001360 --------", "AMD64"),
              "the exception table does not show the stored fields")
        session.send(DOWN + F5, "Refuse the absent handler", require_output=False)
        shows(session, ("    1 00001010 00001018 00001360 --------",),
              "an absent handler closed the table")
        session.send(UP + F6, "Go to the unwind record")
        session.wait_until(lambda lines, _: "40001340" in lines[0],
                           "Unwind did not go to the unwind record")
        session.send(F8 + F7 + F6, "Open the raw import tables")
        shows(session, ("0000000000001180 00000000000011A0 DLL   demo.dll",
                        "0000000000001280 0000000000001280     5 CreateWidget",
                        "8000000000000011 8000000000000011   Ord #17",
                        "0000000000001220 0000000000001240 Delay late.dll",
                        "00000000000012A0 0000000140001000     9 CloseWidget"),
              "the raw import tables do not show the stored fields")
        session.send(ESC, "Return to the import list")
        shows(session, ("     5 CreateWidget ", "│demo.dll ║", "║late.dll ║", "6Raw "),
              "Escape did not return to the import list")
        # HDR-28: Info shows the stored fields, and any key closes it.
        session.send(F2, "Show the details of the import")
        shows(session, ("═ Import ═", "║ Name     CreateWidget", "║ DLL      demo.dll", "║ Details  hint 5;"),
              "F2 did not show the stored import")
        session.send(b"\r", "Close the details")
        shows(session, ("     5 CreateWidget ", "2Info "), "a key did not close the details")
        session.send(F7, "Open the ordinary DLL window")
        shows(session, ("╔══ Import DLLs ═══╗", "║     demo.dll     ║"),
              "F7 did not open the DLL window")
        session.send(b"\r", "Choose the DLL")
        shows(session, ("═demo.dll═", "     5 CreateWidget "), "the DLL did not filter the list")
        session.send(ESC + F7, "Reopen the import list")
        session.send(F6, "Open the raw import tables again")
        session.send(END + b"\r", "Go to the delay import address entry")
        session.wait_until(lambda lines, _: "40001240" in lines[0],
                           "Enter did not go to the import address table")
        session.send(ESC, "Close the document", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime)


def pe_directory_edit(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    path = directory / "directories.exe"
    original = bytearray(pe_fixture_bytes())
    original.extend(bytes(0x200))
    struct.pack_into("<I", original, 0x98 + 0xF0 + 8, 0x200)
    struct.pack_into("<I", original, 0x98 + 108, 16)
    struct.pack_into("<II", original, 0x98 + 112 + 2 * 8, 0x1040, 0x80)
    struct.pack_into("<II", original, 0x98 + 112 + 4 * 8, 0x580, 16)
    for node, identifier, child in [
        (0x240, 10, 0x80000020),
        (0x260, 7, 0x80000040),
        (0x280, 1033, 0x60),
    ]:
        struct.pack_into("<H", original, node + 14, 1)
        struct.pack_into("<II", original, node + 16, identifier, child)
    struct.pack_into("<IIII", original, 0x2A0, 0x1100, 4, 1200, 0)
    original[0x300:0x304] = b"DATA"
    original[0x570:0x577] = b"overlay"
    struct.pack_into("<IHH4s", original, 0x580, 12, 0x200, 2, b"CERT")
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "PE resource, certificate, and byte save", record=record) as session:
        session.send(F4 + F2, "Select Hex view")
        session.send(F8 + F10 + DOWN * 4, "Select PE Security via F10 Dir")
        session.send(b"r", "Follow the directory descriptor's own bytes")
        session.send(F8 + F10 + DOWN * 4 + b"\r", "Follow the unmapped file-only certificate table")
        session.send(F8 + b"\x1b[24~", "Open F12 Resour at the resource leaf")
        session.send(b"\r", "Follow the resource payload")
        session.send(F3 + b"5A", "Stage a byte change to the payload")
        session.expect_file(bytes(original), mtime_ns=mtime)
        session.send(F9, "Save the payload byte while preserving the certificate and overlay", commit_path=path)
        original[0x300] = 0x5A
        session.expect_file(bytes(original))
        session.send(ESC, "Exit Hex view", expect_exit=True)
        session.finish()
        return sanitized_events(session.events, str(path.parent.resolve()))


def pe_checksum_repair(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "checksum.exe"
    original = bytearray(pe_fixture_bytes())
    original.append(0xA9)
    field = 0x98 + 64
    struct.pack_into("<I", original, field, 0x12345678)
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns
    zeroed = original[:field] + b"\x00" * 4 + original[field + 4:]
    total = sum(int.from_bytes(zeroed[i:i + 2], "little") for i in range(0, len(zeroed), 2))
    folded = (total - 1) % 65535 + 1 if total else 0
    expected = original[:]
    struct.pack_into("<I", expected, field, (folded + len(original)) & 0xFFFFFFFF)
    with PtySession(binary, path, "PE checksum review, cancel, and exact save") as session:
        session.send(F8, "Open PE header", expect_output=b"Count of sections")
        session.send(b"c", "Preview PE checksum", expect_output=b"0xD8")
        screen = TerminalScreen(WIDTH, HEIGHT)
        screen.feed(session.output)
        ready = screen.lines()
        footer = ready[-1]
        if "Help" not in footer or any(label in footer for label in ("Edit", "Search", "Quit")):
            session.fail("the checksum review exposed document commands")
        before = len(session.output)
        session.send(F9, "Ignore Save before the review is staged", require_output=False)
        session.send(CTRL_G, "Open checksum review Help from a legacy terminal",
                     expect_output=b"[PE checksum review]")
        session.send(b"\r", "Close Help without staging")
        screen.feed(session.output[before:])
        if screen.lines() != ready:
            session.fail("Help or the inactive Save key changed the checksum review")
        session.expect_file(bytes(original), mtime_ns=mtime)
        session.send(ESC, "Cancel the preview")
        session.expect_file(bytes(original), mtime_ns=mtime)
        session.send(b"c", "Reopen PE checksum from the header", expect_output=b"0xD8")
        session.send(b"\r", "Stage the reviewed checksum", expect_output=b"PE checksum staged")
        session.expect_file(bytes(original), mtime_ns=mtime)
        session.send(F9, "Save the reviewed edit", commit_path=path)
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit after saving", expect_exit=True)
        session.finish()


def cancel_sparse_pe_checksum(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "sparse.exe"
    prefix = pe_fixture_bytes()
    tail_offset = (1 << 32) + 2
    with path.open("wb") as file:
        file.write(prefix)
        file.seek(tail_offset)
        file.write(b"END")
    original = path.stat()
    if original.st_blocks * 512 >= original.st_size:
        print("SKIP: checksum cancellation requires a sparse filesystem")
        return

    with PtySession(binary, path, "cancel checksum on a sparse PE beyond 4 GiB") as session:
        session.send(F8, "Open PE header", expect_output=b"Count of sections")
        # Progress updates may arrive more often than the harness's quiet
        # period, so wait for the progress frame without settling the job.
        before = len(session.output)
        if os.write(session.master, b"c") != 1:
            session.fail("incomplete checksum command write to the PTY")
        deadline = min(session.deadline, time.monotonic() + ACTION_SECONDS)
        while session.output.find(b"Calculating the PE checksum", before) < 0:
            if time.monotonic() >= deadline:
                session.fail("did not see native checksum progress")
            session.read_available(0.025)
        started = time.monotonic()
        session.send(ESC, "Cancel the active checksum and restore the PE header")
        elapsed = time.monotonic() - started
        if elapsed > NATIVE_CANCEL_SECONDS:
            session.fail(f"checksum cancellation took {elapsed:.3f}s on the native sparse fixture")
        session.send(ESC, "Close the restored PE header")
        session.send(F10, "Exit without entering an edit", expect_exit=True)
        session.finish()
        current = path.stat()
        with path.open("rb") as file:
            header = file.read(len(prefix))
            file.seek(tail_offset)
            tail = file.read()
        if (
            not os.path.samestat(original, current)
            or current.st_size != original.st_size
            or current.st_mtime_ns != original.st_mtime_ns
            or (header, tail) != (prefix, b"END")
        ):
            session.fail("canceled checksum changed the file")
    print(f"PASS: Escape cancels a native PE checksum beyond 4 GiB in {elapsed:.3f}s")


def instruction_patch(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    path = directory / "assembly.exe"
    original = bytearray(pe_fixture_bytes())
    original[0x200:0x210] = bytes.fromhex("B8 01 02 03 04 CC CC CC CC CC CC CC CC CC CC CC")
    path.write_bytes(original)
    mtime_ns = path.stat().st_mtime_ns
    macro = directory / "assembly.json"

    def open_code(session: PtySession) -> None:
        session.send(F8, "Inspect the executable")
        session.send(F5, "Go to its file-backed entry")
        session.send(F4, "Open the view selector")
        session.send(DOWN, "Select Decode")
        session.send(b"\r", "Enter Decode")

    with PtySession(binary, path, "review x86 instruction patches", record=record) as session:
        def step(data: bytes, label: str, *checks: bytes) -> None:
            before = len(session.output)
            session.send(data, label, expect_output=checks[-1] if checks else None)
            for check in checks:
                if session.output.find(check, before) < 0:
                    session.fail(f"missing assembler output {check!r} after {label}")

        open_code(session)
        session.send(F1 + b".", "Start recording at the mapped instruction", expect_output=b"Recording commands")
        session.send(F3, "Enter Decode edit mode")
        step(F2, "Open the HIEW-style assembler with the current instruction", b"CommandSelect: Off")
        step(b"\x15badopcode\r", "Reject an invalid instruction in a nested alert", b"Illegal instruction")
        step(ESC, "Dismiss the error and restore typed source", b"badopcode")
        step(b"\x15nop", "Enter a shorter replacement")
        step(F1, "Open assembler Help", b"[Assembler]")
        step(b"\x1b[F" + UP + b" ", "Enable encoding selection through Help")
        step(b"\r", "Show the candidate encodings before accepting one", b"Select command", b"6690")
        session.send(DOWN * 2, "Select the three-byte NOP")
        session.expect_file(bytes(original), mtime_ns=mtime_ns)
        session.send(b"\r", "Apply the selected three-byte NOP and reseed")
        session.send(ESC, "Close the assembly prompt")
        session.send(b"\x1a", "Undo the entire selected encoding")
        session.send(b"\x19", "Redo the same encoding")
        session.expect_file(bytes(original), mtime_ns=mtime_ns)
        session.send(F1 + b".", "Stop recording", expect_output=b"Recorded")
        session.send(F1 + b"-" + F9 + b"assembly.json\r", "Store the recorded edit", commit_path=macro)
        session.send(ESC, "Close the macro list")
        session.send(F9, "Save the reviewed patch", commit_path=path)
        expected = bytearray(original)
        expected[0x200:0x203] = bytes.fromhex("0F 1F 00")
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit Decode view", expect_exit=True)
        session.finish()
        events = sanitized_events(session.events, str(path.parent.resolve()))

    script = json.loads(macro.read_text())
    ids = [step["id"] for step in script["commands"]]
    if ids != ["edit.begin", "edit.replay-assembly", "edit.undo", "edit.redo"]:
        raise SmokeFailure(f"unexpected assembly recording commands: {ids!r}")
    script["inspect"] = {"offset": 0x200, "length": 6}
    macro.write_text(json.dumps(script))
    copy = directory / "independent.exe"
    copy.write_bytes(original)
    result = subprocess.run(
        [binary, "--replay-commands", macro, copy],
        capture_output=True, check=True, timeout=10,
    )
    if json.loads(result.stdout)["bytes"] != list(expected[0x200:0x206]) or copy.read_bytes() != original:
        raise SmokeFailure("headless replay differs from the recorded assembly or changed the source")

    with PtySession(binary, path, "reopen x86 instruction patch") as session:
        open_code(session)
        session.send(F3, "Begin a clean transaction on the reopened file")
        session.send(F2, "Seed assembly from the saved NOP", expect_output=b"nop")
        session.expect_file(bytes(expected))
        session.send(ESC, "Close assembly without changes")
        session.send(ESC, "Discard the clean edit transaction")
        session.send(ESC, "Exit the reopened file", expect_exit=True)
        session.finish()
    return events


def longer_instruction(binary: Path, directory: Path) -> None:
    """A longer instruction asks before it overwrites the byte after it."""
    directory.mkdir()
    path = directory / "longer.exe"
    original = bytearray(pe_fixture_bytes())
    original[0x200:0x210] = bytes.fromhex("B8 01 02 03 04 CC CC CC CC CC CC CC CC CC CC CC")
    path.write_bytes(original)
    question = "Overwrite the next byte ?"
    with PtySession(binary, path, "write a longer x86 instruction") as session:
        session.send(F8 + F5 + F4 + DOWN + b"\r", "Open the entry in Decode")
        session.send(F3 + F2, "Open the assembler")
        session.wait_for_screen("CommandSelect: Off", "the assembler did not open")
        session.send(b"\x15lea eax,[rax+12345678]\r", "Enter six bytes over five")
        session.wait_for_screen(question, "the longer instruction was written without a question")
        session.send(b"n", "Return to the source")
        session.wait_until(
            lambda lines, _: not any(question in line for line in lines)
            and any("lea eax,[rax+12345678]" in line for line in lines),
            "the refused question did not return to the source",
        )
        session.send(b"\r", "Enter the same instruction")
        session.wait_for_screen(question, "the question was not repeated")
        session.send(b"y", "Overwrite the next byte")
        session.wait_for_screen("8D8078563412", "the longer instruction is not in its row")
        session.expect_file(bytes(original))
        session.send(ESC, "Close the assembler")
        session.send(F9, "Save the longer instruction", commit_path=path)
        expected = bytearray(original)
        expected[0x200:0x206] = bytes.fromhex("8D 80 78 56 34 12")
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit Decode view", expect_exit=True)
        session.finish()


def aarch64_instruction_patch(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "arm64.exe"
    original = bytearray(pe_fixture_bytes())
    struct.pack_into("<H", original, 0x84, 0xAA64)
    original[0x200:0x210] = bytes.fromhex("1F 20 03 D5 C0 03 5F D6 1F 20 03 D5 1F 20 03 D5")
    path.write_bytes(original)
    with PtySession(binary, path, "assemble mapped AArch64 branch") as session:
        session.send(F8, "Inspect the ARM64 image")
        session.send(F5, "Go to its file-backed entry")
        session.send(F4, "Open the view selector")
        session.send(DOWN, "Select Decode")
        session.send(b"\r", "Enter Decode")
        session.send(F3, "Begin ARM64 edit")
        session.send(b"\r", "Open the assembly prompt with Enter")
        session.send(
            b"\x15cset x4, vs\x10",
            "Review the conditional-select alias",
            expect_output=b"After   E4 77 9F 9A",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the conditional-select preview")
        session.send(
            b"\x15stlxp wzr, x0, x1, [sp]\x10",
            "Review a store-release exclusive pair",
            expect_output=b"After   E0 87 3F C8",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the exclusive-pair preview")
        session.send(
            b"\x15ldpsw x3, x5, [sp], #-4\x10",
            "Review a sign-extending load pair with post-index addressing",
            expect_output=b"After   E3 97 FF 68",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the sign-extending pair preview")
        session.send(
            b"\x15smaddl x1, w2, w3, x4\x10",
            "Review a signed long multiply-add",
            expect_output=b"After   41 10 23 9B",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the long multiply-add preview")
        session.send(
            b"\x15fmadd h19, h0, h31, h11\x10",
            "Review a half-precision fused multiply-add",
            expect_output=b"After   13 2C DF 1F",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the floating-point preview")
        session.send(
            b"\x15fcvtzu x11, h19, #64t\x10",
            "Review a half-precision conversion to 64-bit fixed-point",
            expect_output=b"After   6B 02 D9 9E",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the fixed-point conversion preview")
        session.send(
            b"\x15msr daifset, #15t\x10",
            "Review a PSTATE immediate write",
            expect_output=b"After   DF 4F 03 D5",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the PSTATE preview")
        session.send(
            b"\x15caspalt x28, x29, x30, xzr, [sp]\x10",
            "Review an unprivileged compare-and-swap pair",
            expect_output=b"After   FE FF DC 49",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the compare-and-swap preview")
        session.send(
            b"\x15ins v31.d[1], x30\x10",
            "Review a general register inserted into the upper SIMD lane",
            expect_output=b"After   DF 1F 18 4E",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the SIMD insertion preview")
        session.send(
            b"\x15saddlv d0, v17.4s\x10",
            "Review a signed widening sum across SIMD lanes",
            expect_output=b"After   20 3A B0 4E",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the SIMD reduction preview")
        session.send(
            b"\x15sqrshrn2 v0.4s, v17.2d, #32t\x10",
            "Review a saturating narrowing shift into the upper half",
            expect_output=b"After   20 9E 20 4F",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the SIMD narrowing preview")
        session.send(
            b"\x15ld3 {v30.b-v0.b}[15], [sp], #3\x10",
            "Review a three-element SIMD lane load with post-indexing",
            expect_output=b"After   FE 3F DF 4D",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the SIMD structure preview")
        session.send(
            b"\x15faddp h0, v17.2h\x10",
            "Review a half-precision SIMD pairwise reduction",
            expect_output=b"After   20 DA 30 5E",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the SIMD floating-point preview")
        session.send(
            b"\x15fcvtn2 v0.8h, v17.4s\x10",
            "Review a precision conversion into the upper half of the vector",
            expect_output=b"After   20 6A 21 4E",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the SIMD precision-conversion preview")
        session.send(
            b"\x15movi v0.2s, #0x80, msl #16\x10",
            "Review a SIMD constant with a shifting-ones modifier",
            expect_output=b"After   00 D4 04 0F",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the SIMD constant preview")
        session.send(
            b"\x15sqdmlal2 v3.4s, v29.8h, v9.h[7]\x10",
            "Review an indexed SIMD multiply-accumulate",
            expect_output=b"After   A3 3B 79 4F",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the indexed SIMD preview")
        session.send(
            b"\x15aesdimc {z28.b-z31.b}, {z28.b-z31.b}, z16.q[2]\x10",
            "Review a grouped SVE AES instruction",
            expect_output=b"After   1C EE 37 45",
        )
        session.expect_file(bytes(original))
        session.send(ESC, "Cancel the grouped SVE AES preview")
        session.send(
            b"\x15b .14000100C\x10",
            "Review the branch to the checked virtual address",
            expect_output=b"After   03 00 00 14",
        )
        session.expect_file(bytes(original))
        session.send(b"\r", "Apply the one-word patch")
        session.send(ESC, "Close assembly")
        session.send(F9, "Save the ARM64 instruction", commit_path=path)
        expected = bytearray(original)
        expected[0x200:0x204] = bytes.fromhex("03 00 00 14")
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit Decode view", expect_exit=True)
        session.finish()


def pe_section_goto(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    path = directory / "pe-goto.exe"
    generated = bytearray(pe_fixture_bytes())
    # Extend the mapped .text tail beyond its stored bytes and keep a known
    # opcode at the section-relative destination.
    struct.pack_into("<I", generated, 0x190, 0x300)
    generated[0x200:0x208] = b"\x90" * 8
    generated[0x220:0x227] = bytes.fromhex("EB 04 90 90 90 90 C3")
    data = bytes(generated)
    path.write_bytes(data)
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "checked PE section-relative goto", read_only=True, record=record) as session:
        session.send(F4 + F2, "Select Hex")
        session.send(F5 + b"..20\r", "A header byte supplies no current PE section")
        if b"outside a backed PE section" not in session.output:
            session.fail("Goto did not report the missing current section")
        session.send(ESC, "Close the message and keep the entry")
        session.send(ESC, "Cancel the rejected jump without moving")
        session.send(F5 + b"201\r", "Select an existing .text byte by file offset")
        session.send(F5 + b"..20\r", "Use a current-section offset to reach file offset 220")
        before = len(session.output)
        session.send(F4 + F3 + b"/", "Resync Decode at the known target branch")
        if b"jmps" not in session.output[before:]:
            session.fail("Decode did not reach the fixture's only short branch")
        session.send(F5 + b"..200\r", "Reject the section's first zero-fill address")
        if b"zero-fill memory" not in session.output:
            session.fail("Goto did not report the unbacked destination")
        session.send(ESC, "Close the message and keep the entry")
        session.send(ESC, "Close the rejected Goto")
        session.send(F5 + b".140001020\r", "The full mapped address reaches the same file byte")
        session.send(ESC, "Exit the read-only view", expect_exit=True)
        session.finish()
        session.expect_file(data, mtime_ns=mtime_ns)
        return sanitized_events(session.events, str(path.parent.resolve()))


def pe_alignment_goto(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    for pe32_plus in (False, True):
        kind = "PE32+" if pe32_plus else "PE32"
        path = directory / ("pe64.exe" if pe32_plus else "pe32.exe")
        data = pe_goto_alignment_fixture(pe32_plus=pe32_plus)
        path.write_bytes(data)
        mtime = path.stat().st_mtime_ns
        with PtySession(binary, path, f"{kind} dotted and section-relative Goto",
                        read_only=True, editor_options=("--mode=hex",)) as session:
            screen = TerminalScreen(WIDTH, HEIGHT)
            consumed = 0

            def expect_offset(offset: int) -> tuple[str, ...]:
                # The form and the new position are separate frames.
                nonlocal consumed
                deadline = min(session.deadline, time.monotonic() + ACTION_SECONDS)
                while True:
                    screen.feed(session.output[consumed:])
                    consumed = len(session.output)
                    title, *rows = screen.lines()
                    if f"{offset:08X}│" in title:
                        return tuple(rows[:-1])
                    if time.monotonic() >= deadline:
                        session.fail(f"expected selected file offset {offset:X} in {title!r}")
                    session.read_available(0.025)

            session.send(b"\x1b[1;3P", "Display physical file offsets")
            for origin, target, result in (
                (b"210", b".20", 0x20),
                (b"210", b"..400", 0x600),
                (b"A10", b"..400", 0xE00),
                (b"A10", b".1000", 0x200),
                (b"A10", b".2040", 0xA40),
            ):
                session.send(F5 + origin + b"\r", "Select a known file position")
                expect_offset(int(origin, 16))
                session.send(F5 + target + b"\r", "Apply the dotted coordinate")
                expect_offset(result)

            for origin, target, diagnostic in (
                (b"210", b".400", b"no file-backed mapping"),
                (b"A10", b".400", b"no file-backed mapping"),
                (b"210", b"..800", b"outside the current PE section"),
                (b"A10", b"..800", b"zero-fill memory"),
                (b"1200", b"..400", b"outside a backed PE section"),
            ):
                session.send(F5 + origin + b"\r", "Select a section or overlay byte")
                offset = int(origin, 16)
                viewport = expect_offset(offset)
                session.send(F5 + target + b"\r", "Reject the unbacked coordinate", expect_output=diagnostic)
                expect_offset(offset)
                session.send(ESC, "Close the message and keep the entry")
                session.send(ESC, "Leave the field")
                if expect_offset(offset) != viewport:
                    session.fail("rejected Goto changed the visible byte rows")
            session.send(F10, "Exit without changing the PE fixture", expect_exit=True)
            session.finish()
            session.expect_file(data, mtime_ns=mtime)


def analyze_edit_save(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    path = directory / "analysis.exe"
    original = pe_fixture_bytes()
    path.write_bytes(original)
    fixed_ns = 1_700_000_000_123_456_789
    os.utime(path, ns=(fixed_ns, fixed_ns))
    mtime_ns = path.stat().st_mtime_ns
    with PtySession(binary, path, "PE code, branches, and virtual goto", record=record) as session:
        session.send(F8, "F8: inspect the PE32+ summary")
        session.send(F6, "Header F6: inspect the section table")
        session.send(ESC, "Escape: return to the PE summary")
        session.send(F4, "Header F4: follow the PE signature")
        session.send(F8, "Reopen the PE32+ summary")
        session.send(F5, "Header F5: goto entry at file 200 / VA 140001000")
        session.send(F4, "F4: choose mode at the entry")
        session.send(DOWN, "select Code in the mode menu")
        session.send(b"\r", "Enter: confirm Code with inferred x86-64")
        session.send(b"1", "Branch 1: follow jmp to file 206")
        session.send(b"\x7f", "Backspace: return to file 200")
        session.send(F3, "F3: verify return location with a byte transaction")
        session.send(b"EB", "Same opcode at file 200 must leave every byte unchanged")
        session.send(F9, "F9: complete clean byte transaction")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(F5, "F5: open virtual-address goto")
        session.send(b".140001000\r", "Map VA 140001000 to file 200")
        session.send(b"1", "Branch 1: follow again to file 206")
        session.send(F3, "F3: begin Code-mode byte editing")
        session.send(b"CC", "Temporarily replace the branch destination byte")
        session.send(BACKSPACE, "Code edit Backspace restores the byte, not branch history")
        session.send(F9, "F9: complete restored clean Code transaction")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(F3, "F3: begin the final Code-mode byte transaction")
        session.send(b"CC", "Replace exactly the branch destination byte")
        session.expect_file(original, mtime_ns=mtime_ns)
        session.send(F9, "F9: save byte edit from Code mode", commit_path=path)
        expected = bytearray(original)
        expected[0x206] = 0xCC
        session.expect_file(bytes(expected))
        session.send(ESC, "Escape: exit Code view", expect_exit=True)
        session.finish()
        session.expect_file(bytes(expected))
        return sanitized_events(session.events, str(path.parent.resolve()))


def symbol_fixture_bytes() -> bytes:
    """Add ordinary imports and exports to the independently generated PE."""
    data = bytearray(pe_fixture_bytes())
    data.extend(bytes(0x800 - len(data)))
    struct.pack_into("<I", data, 0x190, 0x600)
    struct.pack_into("<I", data, 0x198, 0x600)
    struct.pack_into("<I", data, 0x104, 16)
    struct.pack_into("<IIII", data, 0x108, 0x1200, 0x100, 0x1100, 40)
    struct.pack_into("<I", data, 0x300, 0x1140)
    struct.pack_into("<II", data, 0x30C, 0x1180, 0x1160)
    struct.pack_into("<Q", data, 0x340, 0x11A0)
    struct.pack_into("<Q", data, 0x360, 0x11A0)
    data[0x380:0x389] = b"demo.dll\0"
    data[0x3A2:0x3AB] = b"external\0"
    struct.pack_into("<IIIIIII", data, 0x40C, 0x1280, 1, 2, 1, 0x1240, 0x1250, 0x1258)
    struct.pack_into("<II", data, 0x440, 0x1000, 0x1290)
    struct.pack_into("<I", data, 0x450, 0x1260)
    data[0x460:0x46D] = b"entry_symbol\0"
    data[0x480:0x487] = b"sample\0"
    data[0x490:0x49E] = b"other.forward\0"
    return bytes(data)


def symbol_mask_prompts(binary: Path, directory: Path) -> None:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "masks.exe"
    original = symbol_fixture_bytes()
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns

    with PtySession(binary, path, "PE import and export mask Help and paste") as session:
        screen = TerminalScreen(WIDTH, HEIGHT)
        consumed = 0

        def capture() -> tuple[tuple[str, ...], tuple[int, int]]:
            nonlocal consumed
            screen.feed(session.output[consumed:])
            consumed = len(session.output)
            return screen.lines(), screen.cursor()

        def paste(data: bytes) -> bytes:
            return b"\x1b[200~" + data + b"\x1b[201~"

        session.send(F8 + F7, "Open the PE import list")
        title = "Enter filter"
        for exports, filter_key, row in [(False, F9, 7), (False, F10, 8), (True, F9, 5)]:
            if exports:
                session.send(ESC, "Return to the PE header")
                session.send(F9, "Open the PE export list")
            session.send(F1, "Open Help for the current symbol list")
            session.send(DOWN * row + b" ", "Open the mask through Help")
            if not any(title in line for line in capture()[0]):
                session.fail("Help did not open the expected mask field")
            session.send(paste(b"?*"), "Paste an ASCII mask", expect_output=b"?*")
            session.send(b"\r", "Apply the mask to the list")
            applied, _ = capture()
            session.send(filter_key, "Open the same mask through its function key")
            if not any(title in line for line in capture()[0]):
                session.fail("the function key did not open the expected mask field")
            session.send(paste(b"draft*") + LEFT, "Leave the caret inside a new mask draft")
            draft = capture()
            session.send(F1, "Open field Help", expect_output=b"[Symbol mask]")
            session.send(paste(b"\r\x1b[21~"), "Paste while Help owns input", require_output=False)
            session.send(ESC, "Restore the mask draft")
            session.send(PAGE_DOWN, "Open accepted mask history", expect_output=b"History")
            session.send(paste(b"BAD"), "Paste while History owns input", require_output=False)
            session.send(ESC, "Dismiss History without recalling a mask")
            if capture() != draft:
                session.fail("nested panels changed the mask draft or caret")
            session.send(paste(b"\r\x1b[21~"), "Reject commands in mask paste", expect_output=b"control")
            session.send(RIGHT + LEFT, "Clear the error and restore the previous caret")
            session.wait_until(lambda *frame: frame == draft,
                               "rejected paste changed the mask draft or caret")
            session.send(ESC, "Cancel the mask draft")
            if capture()[0] != applied:
                session.fail("canceling the draft changed the filtered symbol list")
        session.send(ESC * 3, "Leave the export list, header, and editor", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime)


def decode_import_names(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "import-names.exe"
    data = bytearray(symbol_fixture_bytes())
    data[0x200:0x202] = b"\xff\x15"
    struct.pack_into("<I", data, 0x202, 0x360 - 0x206)
    data[0x206:0x208] = b"\xff\x25"
    struct.pack_into("<I", data, 0x208, 0x368 - 0x20C)
    data[0x20C] = 0xC3
    for table in (0x340, 0x360):
        struct.pack_into("<Q", data, table + 8, (1 << 63) | 17)
    path.write_bytes(data)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "mapped Decode import operands", read_only=True,
                    editor_options=("--mode", "code", "--entry")) as session:
        def capture(name: str) -> bytes:
            session.send(b"\x1bp", "Capture the Decode viewport")
            target = directory / name
            session.send(name.encode() + b"\r", "Save the captured rows", commit_path=target)
            return target.read_bytes()

        named = capture("named.txt")
        if b"external" not in named or b"demo.17" not in named:
            session.fail("Decode did not render the checked named and ordinal imports")
        session.send(b"\x1b[23;3~", "Switch to numeric operands")
        numeric = capture("numeric.txt")
        if b"40001160" not in numeric or b"external" in numeric or b"demo.17" in numeric:
            session.fail("Alt+F11 did not restore just the numeric import operands")
        session.send(b"\x1b[23;3~", "Restore import names")
        if capture("restored.txt") != named:
            session.fail("Restoring import names changed the Decode viewport")
        session.send(F10, "Exit without changing the file", expect_exit=True)
        session.finish()
        session.expect_file(bytes(data), mtime_ns=mtime)


def symbols_edit_save(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    path = directory / "symbols.exe"
    original = symbol_fixture_bytes()
    path.write_bytes(original)
    with PtySession(binary, path, "symbol targets and metadata records", record=record) as session:
        session.send(F8, "F8: open headers")
        session.send(F7, "Header F7: load ordinary imports")
        session.send(b"j", "J: follow the import pointer slot at file 360")
        session.send(F3, "F3: edit the pointer slot bytes")
        session.send(b"A1", "Change only the first IAT slot byte")
        session.expect_file(original)
        session.send(F9, "F9: save the pointer slot change", commit_path=path)
        expected = bytearray(original)
        expected[0x360] = 0xA1
        session.expect_file(bytes(expected))
        session.send(F8 + F9, "Headers then F9: refresh exports after save")
        session.send(b"\r", "Enter: follow named export at file 200")
        session.send(F3 + b"CC", "Patch the export's code byte")
        session.send(F9, "F9: save the exact export target byte", commit_path=path)
        expected[0x200] = 0xCC
        session.expect_file(bytes(expected))
        session.send(F8 + F9 + DOWN, "Select the forwarded export")
        session.send(b"\r", "Enter: inspect the stored forwarder string at file 490")
        session.send(F8 + F9 + DOWN, "Reopen the forwarded export")
        session.send(b"r", "R: follow its export address-table record at file 444")
        session.send(F3 + b"91", "Change only the forwarded export record's first byte")
        session.send(F9, "F9: save ordinary metadata bytes without rebuilding", commit_path=path)
        expected[0x444] = 0x91
        session.expect_file(bytes(expected))
        session.send(F8 + b"n", "N: inspect every parsed symbol after record edit")
        session.send(ESC, "Escape: return from the symbol table to the PE summary")
        session.send(ESC, "Escape: close the PE summary")
        session.send(ESC, "Escape: exit the editor", expect_exit=True)
        session.finish()
        session.expect_file(bytes(expected))
        return sanitized_events(session.events, str(path.parent.resolve()))


def te_fixture_bytes() -> bytes:
    """Original PI field layout; raw pointers retain their stripped PE bias."""
    bias = 0xF8
    data = bytearray(0x2100 - bias)
    struct.pack_into("<2sHBBHIIQIIII", data, 0, b"VZ", 0x14C, 2, 10,
                     0x120, 0x1010, 0x1000, 0x400000, 0x2000, 12, 0, 0)
    for at, name, rva, flags in [(40, b".text", 0x1000, 0x60000020),
                                 (80, b".data", 0x2000, 0xC0000040)]:
        data[at:at + len(name)] = name
        struct.pack_into("<IIII", data, at + 8, 0x100, rva, 0x100, rva)
        struct.pack_into("<I", data, at + 36, flags)
    data[0xF18:0xF1A] = bytes.fromhex("90 C3")
    struct.pack_into("<I", data, 0xF28, 0x401010)
    struct.pack_into("<IIHH", data, 0x1F08, 0x1000, 12, 0x3020, 0xF030)
    return bytes(data)


def fat_structure_fixture_bytes() -> bytes:
    """Two thin members with original, optional unknown command records."""
    data = bytearray(0x300)
    struct.pack_into(">II", data, 0, 0xCAFEBABE, 2)
    for index, offset in enumerate([0x100, 0x200]):
        struct.pack_into(">IIIII", data, 8 + index * 20, 7, 3, offset, 0x100, 8)
        struct.pack_into("<7I", data, offset, 0xFEEDFACE, 7, 3, 1, 2, 16, 0)
        struct.pack_into("<4I", data, offset + 28, 0x70000000, 8, 0x70000001, 8)
    return bytes(data)


def structures_edit_save(binary: Path, directory: Path, *, record: bool) -> list[list]:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "firmware.te"
    original = te_fixture_bytes()
    path.write_bytes(original)
    expected = bytearray(original)
    with PtySession(binary, path, "TE structure source and target bytes", record=record) as session:
        session.send(F8 + F1, "Open contextual TE header Help", expect_output=b"[Executable metadata]")
        session.send(ESC, "Return to the TE header")
        session.send(CTRL_G, "Open the same Help with Ctrl+G", expect_output=b"[Executable metadata]")
        # Help lists the heading, a blank row and the one coverage note, then
        # the Keys rule and HIEW's TE keys, Entry first.
        session.send(HOME + DOWN * 4 + b" ", "Run Entry from Help through the stripped-header bias")
        session.save_hex_patch(b"CC", "Patch and save exactly entry byte F18", path)
        expected[0xF18] = 0xCC
        session.expect_file(bytes(expected))
        session.send(F8 + b"t\r", "T structures / Enter: follow first section target F08")
        session.save_hex_patch(b"A5", "Patch and save exactly section byte F08", path)
        expected[0xF08] = 0xA5
        session.expect_file(bytes(expected))
        session.send(F8 + b"tr", "T structures / R: follow exact section record 28")
        session.save_hex_patch(b"54", "Rename first section byte without changing TE translation fields", path)
        expected[40] = 0x54
        session.expect_file(bytes(expected))
        session.send(F8 + b"t", "Open TE structure records", expect_output=b"Num Status")
        session.send(F2, "Show the place of the first record", expect_output=b"FO 28+28")
        session.send(ESC, "Return to the records")
        session.send(END, "Select the final, unsupported relocation", expect_output=b"unsupported")
        screen = TerminalScreen(WIDTH, HEIGHT)
        screen.feed(session.output)
        selected = screen.lines()
        before_help = len(session.output)
        session.send(CTRL_G, "Open Help from the selected relocation", expect_output=b"[Executable metadata]")
        session.send(ESC, "Close only Help and keep the selected relocation")
        screen.feed(session.output[before_help:])
        if screen.lines() != selected:
            session.fail("closing Help changed the structure page or the selected relocation")
        session.send(b"\r", "Enter leaves the unknown relocation selected", require_output=False)
        session.expect_file(bytes(expected))
        session.send(b"r", "R still follows raw relocation record 1F12")
        session.save_hex_patch(b"31", "Save one metadata byte without applying relocations", path)
        expected[0x1F12] = 0x31
        session.expect_file(bytes(expected))
        session.send(F8 + b"t", "Reopen refreshed structures after the save")
        session.send(ESC, "Return from structures to the TE header")
        session.send(ESC, "Close the TE header")
        session.send(ESC, "Exit TE view", expect_exit=True)
        session.finish()
        session.expect_file(bytes(expected))
        recording = sanitized_events(session.events, str(path.parent.resolve()))
    path = directory / "members.macho"
    original = fat_structure_fixture_bytes()
    path.write_bytes(original)
    with PtySession(binary, path, "fat Mach-O exact record navigation") as session:
        session.send(F8 + b"s" + DOWN + b"\r", "Select second universal member explicitly")
        session.send(b"t\r", "Unknown command target is unavailable; raw record remains accessible")
        session.send(b"r", "Follow member-relative command as global file offset21C")
        session.save_hex_patch(b"01", "Save one raw load-command byte in the second member", path)
        expected = bytearray(original)
        expected[0x21C] = 1
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit Mach-O view", expect_exit=True)
        session.finish()
        session.expect_file(bytes(expected))
    return recording


def elf_structure_fixture_bytes() -> bytes:
    """Independent ELF64 fixture with distinct patch, symbol and source bytes."""
    data = bytearray(0x800)
    data[:7] = b"\x7fELF\x02\x01\x01"
    struct.pack_into("<HHIQQQIHHHHHH", data, 16,
                     2, 62, 1, 0x400200, 0x40, 0x500, 0, 64, 56, 1, 64, 7, 6)
    struct.pack_into("<IIQQQQQQ", data, 0x40,
                     1, 7, 0, 0x400000, 0x400000, len(data), 0x1000, 0x1000)
    data[0x200:0x240] = b"\x90" * 0x40
    data[0x200] = 0xc3
    data[0x280:0x2c0] = b"\x5a" * 0x40
    for at, offset, kind in [(0x300, 0x400208, 1), (0x318, 0x400210, 255)]:
        struct.pack_into("<QQq", data, at, offset, (1 << 32) | kind, -4)
    struct.pack_into("<IBBHQQ", data, 0x398, 1, 0x11, 0, 2, 0x400288, 4)
    data[0x400:0x408] = b"\0target\0"
    names = b"\0.text\0.data\0.rela.text\0.symtab\0.strtab\0.shstrtab\0"
    data[0x430:0x430 + len(names)] = names
    # name, type, flags, VA, file offset, size, link, info, alignment, stride
    sections = [
        (0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
        (1, 1, 6, 0x400200, 0x200, 0x40, 0, 0, 16, 0),
        (7, 1, 3, 0x400280, 0x280, 0x40, 0, 0, 8, 0),
        (13, 4, 0, 0, 0x300, 48, 4, 1, 8, 24),
        (24, 2, 0, 0, 0x380, 48, 5, 1, 8, 24),
        (32, 3, 0, 0, 0x400, 8, 0, 0, 1, 0),
        (40, 3, 0, 0, 0x430, len(names), 0, 0, 1, 0),
    ]
    for index, section in enumerate(sections):
        struct.pack_into("<IIQQQQIIQQ", data, 0x500 + 64 * index, *section)
    return bytes(data)


def long_symbol_table_fixture_bytes(symbol_count: int) -> bytes:
    """ELF64LE object whose symbol table takes long enough to show a window."""
    names = b"\0.shstrtab\0.strtab\0.symtab\0"
    strings = b"\0sample\0"
    table = bytes(24) + struct.pack("<IBBHQQ", 1, 0x11, 0, 0xFFF1, 8, 4) * (symbol_count - 1)
    data = bytearray(64) + names + strings
    data += bytes(-len(data) % 8)
    table_at = len(data)
    data += table
    sections_at = len(data)
    for name, kind, at, size, link, info, align, stride in (
        (b"", 0, 0, 0, 0, 0, 0, 0),
        (b".shstrtab", 3, 64, len(names), 0, 0, 1, 0),
        (b".strtab", 3, 64 + len(names), len(strings), 0, 0, 1, 0),
        (b".symtab", 2, table_at, len(table), 2, 1, 8, 24),
    ):
        data += struct.pack(
            "<IIQQQQIIQQ", names.index(name), kind, 0, 0, at, size, link, info, align, stride
        )
    data[:16] = b"\x7fELF\x02\x01\x01" + bytes(9)
    struct.pack_into(
        "<HHIQQQIHHHHHH", data, 16, 1, 62, 1, 0, 0, sections_at, 0, 64, 0, 0, 64, 4, 1
    )
    return bytes(data)


def long_section_table_fixture_bytes(section_count: int) -> bytes:
    """ELF64LE object whose section names take long enough to show a window."""
    names = b"\0.shstrtab\0.data" + b"x" * 200 + b"\0"
    data = bytearray(64) + names
    data += bytes(-len(data) % 8)
    sections_at = len(data)
    # The count does not fit in the ELF header, so the first section has it.
    data += struct.pack("<IIQQQQIIQQ", 0, 0, 0, 0, 0, section_count, 0, 0, 0, 0)
    data += struct.pack("<IIQQQQIIQQ", 1, 3, 0, 0, 64, len(names), 0, 0, 1, 0)
    data += struct.pack("<IIQQQQIIQQ", 11, 1, 0, 0, 64, 1, 0, 0, 1, 0) * (section_count - 2)
    data[:16] = b"\x7fELF\x02\x01\x01" + bytes(9)
    struct.pack_into(
        "<HHIQQQIHHHHHH", data, 16, 1, 62, 1, 0, 0, sections_at, 0, 64, 0, 0, 64, 0, 1
    )
    return bytes(data)


def compressed_elf_metadata_fixture_bytes() -> bytes:
    """Independent ELF64LE object with compressed linked metadata tables."""
    data = bytearray(0x1B1800)
    data[:7] = b"\x7fELF\x02\x01\x01"
    struct.pack_into(
        "<HHIQQQIHHHHHH",
        data,
        16,
        1,
        62,
        1,
        0,
        0,
        0x1B1000,
        0,
        64,
        0,
        0,
        64,
        6,
        2,
    )

    names = b"\0.debug_info\0.shstrtab\0.strtab\0.symtab\0.rel.debug_info\0"
    section_names = (b".debug_info", b".shstrtab", b".strtab", b".symtab", b".rel.debug_info")
    name_offsets = {name: names.index(name) for name in section_names}

    def compressed_blob(at: int, decoded: bytes) -> int:
        payload = zlib.compress(decoded, level=1)
        header = struct.pack("<IIQQ", 1, 0, len(decoded), 1)
        data[at : at + len(header) + len(payload)] = header + payload
        return len(header) + len(payload)

    contents = b"ELF DATA\x11\x22\x33\x44 Section-offset bytes from a decoded view"
    contents_size = compressed_blob(0x180, contents)
    names_size = compressed_blob(0x240, names)
    symbol_count = 16_384
    strings = bytearray(b"\0sample\0")
    while len(strings) < 1_650_000:
        strings.extend(hashlib.sha256(struct.pack("<I", len(strings))).digest())
    strings = strings[:1_649_999]
    strings.append(0)
    strings_size = compressed_blob(0x1000, bytes(strings))
    # Every non-null row is independently valid and points to the same short
    # string, so the expected name does not depend on the number of rows.
    symbols = bytearray(24 * symbol_count)
    for index in range(1, symbol_count):
        struct.pack_into(
            "<IBBHQQ",
            symbols,
            24 * index,
            1,
            0x11,
            0,
            1,
            8,
            4,
        )
    symbols_size = compressed_blob(0x1A5000, bytes(symbols))
    relocation = struct.pack("<QQ", 8, (1 << 32) | 10)
    relocation_size = compressed_blob(0x1B0000, relocation)

    # name, type, flags, offset, stored size, link, info, alignment, stride
    sections = [
        (b"", 0, 0, 0, 0, 0, 0, 0, 0),
        (b".debug_info", 1, 0x802, 0x180, contents_size, 0, 0, 1, 0),
        (b".shstrtab", 3, 0x800, 0x240, names_size, 0, 0, 1, 0),
        (b".strtab", 3, 0x800, 0x1000, strings_size, 0, 0, 1, 0),
        (b".symtab", 2, 0x800, 0x1A5000, symbols_size, 3, 1, 1, 24),
        (b".rel.debug_info", 9, 0x800, 0x1B0000, relocation_size, 4, 1, 1, 16),
    ]
    for index, (name, kind, flags, at, size, link, info, align, stride) in enumerate(sections):
        struct.pack_into(
            "<IIQQQQIIQQ",
            data,
            0x1B1000 + index * 64,
            name_offsets.get(name, 0),
            kind,
            flags,
            0,
            at,
            size,
            link,
            info,
            align,
            stride,
        )
    return bytes(data)


def cancellable_elf_metadata(binary: Path, directory: Path, *, record: bool) -> list[list]:
    """Cancel and repeat long inspections, then browse a headless-inspected file."""
    directory.mkdir()
    path = directory / "compressed-metadata.elf"
    original = compressed_elf_metadata_fixture_bytes()
    path.write_bytes(original)
    mtime = path.stat().st_mtime_ns

    structures = subprocess.run(
        [str(binary), "--structures", str(path)],
        capture_output=True,
        check=True,
        timeout=ACTION_SECONDS,
    )
    symbols = subprocess.run(
        [str(binary), "--symbols", str(path)],
        capture_output=True,
        check=True,
        timeout=ACTION_SECONDS,
    )
    if len(structures.stdout) + len(symbols.stdout) > MAX_OUTPUT_BYTES:
        raise SmokeFailure("compressed ELF headless inspection exceeded the output budget")
    expected_structures = (
        b'name=".debug_info"',
        b"Relocation[5:0]",
        b"decoded target in section[1] L+8+4",
    )
    if any(expected not in structures.stdout for expected in expected_structures):
        raise SmokeFailure(
            "compressed ELF structures lack independent decoded rows and targets:\n"
            + structures.stdout.decode("utf-8", "replace")
        )
    expected_symbols = (
        b"sample",
        b"decoded symbol entry in section[4]",
        b"decoded target in section[1] L+8+4",
    )
    if any(expected not in symbols.stdout for expected in expected_symbols):
        raise SmokeFailure(
            "compressed ELF symbols lack names, indices, or logical provenance:\n"
            + symbols.stdout.decode("utf-8", "replace")
        )

    # An inspection shows its window after 150 ms, and Escape cancels it there.
    # The first one starts when the file opens and reads the headers.
    sections = directory / "large-section-table.elf"
    content = long_section_table_fixture_bytes(131_000)
    sections.write_bytes(content)
    sections_mtime = sections.stat().st_mtime_ns
    with PtySession(
        binary, sections, "cancel a long first inspection", read_only=True, record=record
    ) as session:
        session.wait_for_screen("Inspecting executable metadata", "the first inspection showed no window")
        session.send(ESC, "Cancel the first inspection", expect_output=b"Executable inspection canceled")
        session.send(F8, "Inspect the file again", expect_output=b"File class",
                     action_seconds=COMMIT_SECONDS)
        session.send(ESC, "Close the ELF header")
        session.send(F10, "Exit the unchanged file", expect_exit=True)
        session.finish()
        session.expect_file(content, mtime_ns=sections_mtime)
        events = sanitized_events(session.events, str(directory.resolve()))

    # A symbol inspection starts with a key. Escape cancels it also when it
    # arrives before the window.
    large = directory / "large-symbol-table.elf"
    large.write_bytes(long_symbol_table_fixture_bytes(400_000))
    for early in (True, False):
        with PtySession(binary, large, "cancel a long symbol inspection", read_only=True) as session:
            session.send(F8, "Open the ELF header", expect_output=b"File class")
            canceled = True
            if early:
                session.send(b"n" + ESC, "Cancel before the window", expect_output=b"pending")
            else:
                canceled = session.shows_window(
                    b"n", "Inspect the symbol tables", "Inspecting symbol metadata", "sample")
                if canceled:
                    session.send(ESC, "Cancel in the window", expect_output=b"pending")
            # The whole table takes over a second in a debug build, and slower
            # hosted runners need more than an ordinary action has.
            if canceled:
                session.send(b"n", "Inspect the symbol tables again", expect_output=b"sample",
                             action_seconds=COMMIT_SECONDS)
            session.send(ESC, "Close Symbols")
            session.send(ESC, "Close the ELF header")
            session.send(F10, "Exit the unchanged file", expect_exit=True)
            session.finish()

    # Shift+F12 and a name in F5 read the same tables with the same window.
    # Escape leaves the view after Shift+F12, and the field after F5.
    shift_f12 = b"\x1b[24;2~"
    for keys, retry, opened, closing in (
        (shift_f12, shift_f12, "Name at offset", 1),
        (F5 + b"absent\r", b"\r", "The file has no such name", 2),
    ):
        with PtySession(binary, large, "cancel the names of a long symbol table") as session:
            session.send(F4 + F2, "Select Hex")
            if session.shows_window(
                    keys, "Ask for a name of the file", "Inspecting symbol metadata", opened):
                session.send(ESC, "Cancel in the window", expect_output=b"retained")
                session.send(retry, "Ask again", require_output=False)
                session.wait_for_screen(
                    opened, "the names were not read", action_seconds=COMMIT_SECONDS
                )
            for _ in range(closing):
                session.send(ESC, "Close what opened")
            session.send(F10, "Exit the unchanged file", expect_exit=True)
            session.finish()

    with PtySession(
        binary,
        path,
        "browse compressed ELF metadata",
        read_only=True,
        kitty_keyboard=True,
    ) as session:
        session.send(
            F8,
            "Open the ELF header",
            expect_output=b"File class",
            action_seconds=5.0,
        )
        session.send(
            b"n",
            "Open Symbols and find the expected decoded name",
            expect_output=b"sample",
            action_seconds=5.0,
        )
        session.send(ESC, "Close the recovered Symbols page")
        session.send(F8 + b"t" + b"\x1b[F" + UP, "Select the relocation above its symbol record")
        session.send(F2, "Show the logical target of the relocation", expect_output=b"L +8+4")
        session.send(ESC, "Return to the relocation")
        records = session.wait_for_screen("'D' = logical bytes", "the records did not return").lines()
        session.send(b"d", "Open the decoded relocation target", expect_output=b"ELF logical section")
        # The decoded bytes can be drawn after the pane title and a quiet window.
        screen = session.wait_for_screen(
            "45 4C 46 20 44 41 54 41", "the selected relocation did not open the generated logical bytes"
        )
        pane = screen.lines()
        footer = pane[-1]
        if "Help" not in footer or any(label in footer for label in ("Edit", "Search", "Quit")):
            session.fail("the logical section exposed document commands")
        before = len(session.output)
        session.send(b"\x1b[1;5F", "Keep modified End local to the logical section",
                     require_output=False)
        session.send(CTRL_G, "Open the logical section's legacy Help", expect_output=b"[ELF logical section]")
        session.send(ESC, "Return to the same logical viewport")
        screen.feed(session.output[before:])
        if screen.lines() != pane:
            session.fail("modified navigation or Help moved the logical viewport")
        session.send(ESC, "Return to the original relocation row")
        returned = session.wait_for_screen("'D' = logical bytes", "return did not restore the records")
        if returned.lines() != records:
            session.fail("return did not restore the selected relocation")
        session.send(ESC, "Return from structures to the ELF header")
        session.send(ESC, "Close the ELF header")
        session.send(F10, "Exit the unchanged compressed ELF", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=mtime)
    return events


def executable_navigation_return(binary: Path, directory: Path) -> None:
    directory.mkdir()

    def expect_offset(session: PtySession, name: str, offset: int) -> None:
        frame = directory / name
        session.send(b"\x1bp", "Capture the editor frame")
        session.send(F2, "Include the title in the screen capture")
        session.send(name.encode() + b"\r", "Write the captured frame", commit_path=frame)
        title = frame.read_bytes().split(b"\n", 1)[0]
        if f"{offset:08X}".encode() not in title:
            session.fail(f"expected file offset {offset:X} in {title!r}")

    elf = directory / "navigation.elf"
    elf_source = elf_structure_fixture_bytes()
    elf.write_bytes(elf_source)
    mtime = elf.stat().st_mtime_ns
    with PtySession(binary, elf, "ELF entry and symbol return", read_only=True) as session:
        # Linked ELF and Mach-O titles show mapped addresses, as in HIEW.
        session.send(F4 + F2 + b"\x1b[1;3P", "Display physical file offsets")
        session.send(F5 + b"170\r", "Select an ELF file offset in Hex")
        session.send(F8 + F5, "Goto the mapped ELF entry point")
        expect_offset(session, "elf-entry.txt", 0x200)
        session.send(F8 + b"n", "Open ELF symbols", expect_output=b"target")
        session.send(b"\r", "Follow the file-backed symbol")
        expect_offset(session, "elf-symbol.txt", 0x288)
        session.send(BACKSPACE, "Return from the symbol to the entry point")
        expect_offset(session, "elf-return-entry.txt", 0x200)
        session.send(BACKSPACE, "Return from the entry point to the earlier file offset")
        expect_offset(session, "elf-return-origin.txt", 0x170)
        # HIEW 8.63 header keys: F6 SecTbl, whose F6 GoLink and F7 GoInfo follow
        # sh_link and sh_info, and F4 PrgTbl.
        session.send(F8 + F6, "Open the ELF section table", expect_output=b"GoLink")
        session.send(DOWN * 3 + F6, "Follow .rela.text's sh_link to .symtab")
        session.send(F7, "Follow .symtab's sh_info to .text")
        session.send(b"\r", "Open .text")
        expect_offset(session, "elf-section-info.txt", 0x200)
        session.send(F8 + F4, "Open the ELF program table", expect_output=b"Flg")
        session.send(b"\r", "Follow PT_LOAD to its stored offset")
        expect_offset(session, "elf-program.txt", 0)
        session.send(F8 + F8, "Open the stored ELF symbol table", expect_output=b"Bind Type Index")
        session.send(DOWN + b"\r", "Follow the stored target symbol")
        expect_offset(session, "elf-symbol-table.txt", 0x288)
        session.send(F10, "Exit the ELF view", expect_exit=True)
        session.finish()
        session.expect_file(elf_source, mtime_ns=mtime)

    commands = directory / "commands.macho"
    commands_source = fat_structure_fixture_bytes()
    commands.write_bytes(commands_source)
    mtime = commands.stat().st_mtime_ns
    with PtySession(binary, commands, "Mach-O header keys", read_only=True) as session:
        session.send(F4 + F2 + b"\x1b[1;3P", "Display physical file offsets")
        # HIEW 8.63's LdCmd lists the command names; these two types have none.
        session.send(F8 + F10, "Open the first member's load commands", expect_output=b"70000001")
        session.send(DOWN + b"\r", "Follow the second load command")
        expect_offset(session, "macho-load-command.txt", 0x124)
        session.send(F8 + F4, "Go to the member's Mach-O header via F4 GoHdr")
        expect_offset(session, "macho-header.txt", 0x100)
        session.send(F10, "Exit the Mach-O view", expect_exit=True)
        session.finish()
        session.expect_file(commands_source, mtime_ns=mtime)

    macho = directory / "navigation.macho"
    macho_source = bytearray(fat_structure_fixture_bytes())
    for offset in (0x180, 0x1B0, 0x260, 0x290):
        macho_source[offset:offset + 4] = bytes.fromhex("D1 E2 F3 C4")
    macho_source = bytes(macho_source)
    macho.write_bytes(macho_source)
    mtime = macho.stat().st_mtime_ns
    other = directory / "other.bin"
    other_source = b"another document"
    other.write_bytes(other_source)
    other_mtime = other.stat().st_mtime_ns
    with PtySession(binary, macho, "Mach-O member changes and file visit restore", read_only=True,
                    additional_files=(other.name,)) as session:
        session.send(F4 + F2 + b"\x1b[1;3P", "Display physical file offsets")
        session.send(F5 + b"80\r", "Save an origin before changing the universal member")
        session.send(F7 + b"D1E2F3C4\r", "Search the physical file before changing members", expect_output=b"DatRef")
        expect_offset(session, "macho-search-first.txt", 0x180)
        session.send(F8 + b"s" + DOWN + b"\r", "Select the second Mach-O member")
        session.send(ESC, "Close the selected member's header")
        expect_offset(session, "macho-member.txt", 0x200)
        session.send(BACKSPACE, "Do not return to a position from the previous member", require_output=False)
        expect_offset(session, "macho-cleared.txt", 0x200)
        session.send(F8 + b"tr", "Follow the second member's first load-command record")
        expect_offset(session, "macho-record.txt", 0x21c)
        session.send(BACKSPACE, "Return to the beginning of the current member")
        expect_offset(session, "macho-return.txt", 0x200)
        session.send(SHIFT_F7, "Resume the physical byte query from its last hit after switching members", expect_output=b"DatRef")
        expect_offset(session, "macho-search-resume.txt", 0x1B0)
        session.send(SHIFT_F7, "Find the next physical hit inside the selected member", expect_output=b"DatRef")
        expect_offset(session, "macho-search-selected.txt", 0x260)
        session.send(b"+", "Store Hex slot one in the second member")
        session.open_file(b"\x1b[24;5~", "Open the other file", "other.bin")
        # At 80 columns the title cuts a name longer than 15 cells to 14 and a mark, as HIEW 8.63 does.
        session.open_file(b"\t", "Restore the Mach-O visit from History", "navigation.mac\u25ba")
        expect_offset(session, "macho-visit-restored.txt", 0x260)
        session.send(F8, "Inspect the restored member", expect_output=b"I386_ALL")
        session.send(ESC, "Close the restored member's header")
        session.send(SHIFT_F7, "Resume physical search in the restored visit", expect_output=b"DatRef")
        expect_offset(session, "macho-search-visit.txt", 0x290)
        session.send(b"\x1b1", "Restore Hex slot one without interrupting the byte query")
        expect_offset(session, "macho-slot-visit.txt", 0x260)
        session.send(F10, "Exit the Mach-O view", expect_exit=True)
        session.finish()
        session.expect_file(macho_source, mtime_ns=mtime)
        if other.read_bytes() != other_source or other.stat().st_mtime_ns != other_mtime:
            session.fail("restoring the Mach-O visit modified the other document")


def elf_structures_edit_save(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    path = directory / "relocations.elf"
    expected = bytearray(elf_structure_fixture_bytes())
    path.write_bytes(expected)
    # CLI supplies row positions only. The expected byte offsets below come
    # independently from this fixture, not from the parser's destination values.
    listing = subprocess.run([str(binary), "--structures", str(path)],
                             capture_output=True, check=True, timeout=ACTION_SECONDS)
    if len(listing.stdout) > MAX_OUTPUT_BYTES:
        raise SmokeFailure("ELF structure listing exceeded the output budget")
    rows = {name: int(index) for index, name in re.findall(
        rb"^  \[(\d+)\] [^\n]* \| (Relocation\[3:[01]\](?:\.Symbol)?)$",
        listing.stdout, re.MULTILINE)}
    required = (b"Relocation[3:0]", b"Relocation[3:0].Symbol", b"Relocation[3:1]")
    if any(name not in rows for name in required):
        raise SmokeFailure("ELF structure listing lacks the expected relocation records")
    with PtySession(binary, path, "ELF affected bytes, symbol and raw record", record=record) as session:
        def select(name: bytes, label: str) -> None:
            session.send(F8 + b"t" + DOWN * rows[name], label)

        session.send(F4 + F2, "Select Hex")
        select(b"Relocation[3:0]", "Select RELA: affected bytes differ from metadata and symbol")
        session.send(b"\r", "Follow checked affected bytes at file offset 0x208")
        session.save_hex_patch(b"CC", "Save 0xCC only at affected byte 0x208", path)
        expected[0x208] = 0xcc
        session.expect_file(bytes(expected))
        select(b"Relocation[3:0].Symbol", "Select the raw symbol dependency")
        session.send(b"\r", "Follow symbol record 0x398; definition is at 0x288")
        session.save_hex_patch(b"02", "Save 0x02 only at symbol name index byte 0x398", path)
        expected[0x398] = 2
        session.expect_file(bytes(expected))
        session.send(F5 + b"208\r", "Return to known physical offset 0x208")
        select(b"Relocation[3:1]", "Select unknown relocation type 255")
        session.send(b"\r", "Enter leaves the unknown ELF relocation selected", require_output=False)
        session.send(ESC, "Return to the ELF header without moving the cursor")
        session.send(ESC, "Close the ELF header")
        session.save_hex_patch(b"A5", "Save 0xA5 only at byte 0x208 to prove the cursor stayed", path)
        expected[0x208] = 0xa5
        session.expect_file(bytes(expected))
        select(b"Relocation[3:1]", "Reopen the unknown relocation after edits")
        session.send(b"r", "Follow its exact source record 0x318")
        session.save_hex_patch(b"18", "Save 0x18 only at raw relocation offset byte 0x318", path)
        expected[0x318] = 0x18
        session.expect_file(bytes(expected))
        session.send(F8 + b"t", "Reinspect ELF structures after the saves")
        session.send(ESC, "Return from structures to the ELF header")
        session.send(ESC, "Close the ELF header")
        session.send(ESC, "Exit ELF view", expect_exit=True)
        session.finish()
        session.expect_file(bytes(expected))
        return sanitized_events(session.events, str(path.parent.resolve()))


def dos_navigation(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    path = directory / "dos.exe"
    expected = bytearray(0x150)
    expected[:2] = b"MZ"
    for offset, word in [(2, 0x140), (4, 1), (6, 1), (8, 4), (20, 4), (22, 3),
                         (24, 0x1C), (0x1C, 0x0C), (0x1E, 3), (0x7C, 0x9ABC)]:
        expected[offset:offset + 2] = word.to_bytes(2, "little")
    expected[0x74:0x76] = b"\xEB\x04"
    expected[0x7A] = 0xC3
    expected[0x140:0x147] = b"OVERLAY"
    path.write_bytes(expected)
    with PtySession(binary, path, "DOS load, entry, relocation, and overlay", record=record) as session:
        session.send(F4 + F2, "Select Hex")
        session.send(F8 + F2, "Follow DOS overlay via GoOvr")
        session.send(F8 + F4, "Follow DOS load module via Image")
        session.send(F8 + F5, "Follow initial CS:IP via Entry")
        session.send(F4 + F3, "Decode the entry using automatic x86-16")
        session.send(b"1", "Follow the near branch in the initial code segment")
        session.send(BACKSPACE, "Return from the branch")
        session.send(F4 + F2, "Select Hex for byte editing")
        session.send(F8 + b"t\r", "Follow the relocation's stored word")
        session.save_hex_patch(b"EF", "Save one byte of the stored word without applying relocation", path)
        expected[0x7C] = 0xEF
        session.expect_file(bytes(expected))
        session.send(F5 + b"0003:0004\r", "Go to the load-relative segment:offset")
        session.send(ESC, "Exit DOS view", expect_exit=True)
        session.finish()
        session.expect_file(bytes(expected))
        return sanitized_events(session.events, str(path.parent.resolve()))


def nes_fixture() -> bytearray:
    """Independent 32K/8K test cartridge with known vectors and asset locations."""
    original = bytearray(16 + 2 * 16384 + 8192)
    original[:4] = b"NES\x1a"
    original[4:8] = bytes([2, 1, 1, 8])
    prg = 16
    original[prg:prg + 32768] = b"\xEA" * 32768
    # JSR $C110 and the undocumented LAX $12.
    original[prg + 0x4100:prg + 0x4105] = bytes([0x20, 0x10, 0xC1, 0xA7, 0x12])
    original[prg + 0x4110] = 0x60
    original[0x4410:0x4418] = b"HB263NES"
    original[0x4510:0x4516] = b"HELLO\x00"
    original[0x4610:0x4616] = bytes([3, 65, 2, 66, 1, 67])
    original[0x4C30:0x4C36] = bytes([0, 0xC5, 0, 0xC8, 0, 0xCC])
    original[prg + 32768 - 6:prg + 32768] = bytes([0, 0xC2, 0, 0xC1, 0, 0xC3])
    chr_start = prg + 32768
    for row in range(8):
        original[chr_start + row] = 0xF0
        original[chr_start + 8 + row] = 0x0F
    return original


def nes_switch_carts() -> tuple[bytes, bytes]:
    """Two deterministic switchable cartridges shared with the NES recording."""
    ux = bytearray(16 + 3 * 16384)
    ux[:7] = b"NES\x1a\x03\x00\x20"
    ux[-6:] = bytes([0, 0x80, 0, 0xC0, 0, 0x60])
    ux[0x4010:0x4013] = bytes([0xA9, 0x42, 0x60])
    cn = nes_fixture() + bytearray([0xFF] * 8192)
    cn[5:7] = bytes([2, 0x30])
    return bytes(ux), bytes(cn)


def claiming_plugins(binary: Path, directory: Path) -> None:
    """A file loads the installed plugins that claim it before its first screen."""
    extensions = directory / "config" / "hiewbie" / "extensions"
    extensions.mkdir(parents=True)
    plugins = Path(__file__).resolve().parents[1] / "plugins"
    for name in ("alpha", "nes-cartridge", "riscv"):
        (extensions / f"{name}.hxe").write_bytes((plugins / name / f"{name}.hxe").read_bytes())
    (extensions / "damaged.hxe").write_bytes(b"not a package")
    environment = {"XDG_CONFIG_HOME": str(directory / "config")}
    cartridge = directory / "homebrew.nes"
    cartridge.write_bytes(nes_fixture())
    ordinary = directory / "ordinary.bin"
    ordinary.write_bytes(b"\x00" + bytes(nes_fixture()[1:]))
    for options, first in (
        (("--mode", "hex", "--offset", "0x4110"), (b" NES ", b".0000C100")),
        (("--mode", "decode", "--entry"), (b" 2A03 ", b".0000C100", b"JSR")),
    ):
        with PtySession(binary, cartridge, f"a cartridge in {options[1]} mode", editor_options=options,
                        editor_environment=environment) as session:
            # A slow host can pause inside the first frame, so wait for it.
            session.wait_for_markers(
                0, list(first), lambda missing: f"the first screen has no {missing!r}"
            )
            session.send(ESC, "Exit", expect_exit=True)
            session.finish(check_shell=True)
            session.expect_file(bytes(nes_fixture()))
    with PtySession(binary, ordinary, "a file that no plugin claims", editor_options=("--mode", "hex"),
                    editor_environment=environment) as session:
        if b" NES " in session.output or b"damaged" in session.output:
            session.fail("an unclaimed file shows an extension")
        session.send(F11, "Load the rest of the directory", expect_output=b"Extensions")
        session.wait_for_screen("Alpha", "the list did not load the other plugins")
        session.wait_for_screen("1 hidden", "the list does not count the damaged package")
        session.send(ESC, "Close the list")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish(check_shell=True)


def python_plugins(binary: Path, directory: Path) -> None:
    """Python scripts read a marked block, make a document, and propose other bytes."""
    extensions = directory / "config" / "hiewbie" / "extensions"
    extensions.mkdir(parents=True)
    plugins = Path(__file__).resolve().parents[1] / "plugins"
    for name in ("python", "python-edit"):
        (extensions / f"{name}.hxe").write_bytes((plugins / name / f"{name}.hxe").read_bytes())
    programs = directory / "bin"
    programs.mkdir()
    # A link to the interpreter of a virtual environment would lose its library.
    python = programs / "python3"
    python.write_text(f"#!/bin/sh\nexec '{sys.executable}' \"$@\"\n")
    python.chmod(0o755)
    environment = {
        "XDG_CONFIG_HOME": str(directory / "config"), "PATH": f"{programs}{os.pathsep}{os.environ['PATH']}",
    }
    packed = zlib.compress(b"Hiewbie " * 50)
    path = directory / "input.bin"
    # The first byte of the stream is wrong until the user corrects it.
    source = b"HEAD" + b"\0" + packed[1:] + b"TAIL"
    path.write_bytes(source)
    endless = directory / "endless.py"
    endless.write_text("import time\nwhile True:\n    time.sleep(1)\n")
    failing = directory / "failing.py"
    failing.write_text("import hiew\nhiew.FileWrite(0, b'****')\nraise ValueError('no good')\n")

    def ask(session: PtySession, command: str, script: Path, answers: str = "") -> None:
        session.send(extension_command_keys(command), "Choose the script runner")
        session.wait_for_screen("Script (.py)", "the script was not asked for")
        # Typing replaces the value of the last run.
        session.send(bracketed_paste(str(script).encode()) + b"\t" + answers.encode() + b"\r", "Name the script")
        session.wait_for_screen("wants to run a program", "python3 ran without a question")
        session.wait_for_screen("python3 -I -", "the question does not show the command")

    def run(session: PtySession, command: str, script: Path, answers: str = "") -> None:
        ask(session, command, script, answers)
        session.send(b"y", "Run it once")

    with PtySession(binary, path, "Python scripts", editor_options=("--mode", "hex"),
                    editor_environment=environment) as session:
        session.send(RIGHT * 4 + b"*" + RIGHT * (len(packed) - 1) + b"*", "Mark the packed bytes")
        run(session, "python.run", plugins / "python/scripts/inflate.py")
        session.wait_for_screen("line 13: error: Error -3", "the wrong byte is no error of the script")
        session.send(ESC, "Close the result")
        session.send(LEFT * (len(packed) - 1) + F3 + f"{packed[0]:02x}".encode(),
                     "Correct the byte in the edit")
        session.send(extension_command_keys("python.run"), "Look for the command during the edit")
        session.wait_for_screen("Finish or cancel the current operation first", "a script can run during an edit")
        session.send(ESC, "Close the command index")
        session.send(ESC, "Close Help, where the index was opened")
        source = b"HEAD" + packed + b"TAIL"
        session.send(F9, "Save the correction", commit_path=path)
        session.expect_file(source)

        ask(session, "python.run", plugins / "python/scripts/inflate.py")
        session.send(b"n", "Do not run it")
        session.wait_for_screen("python3 may not run", "the refusal has no reason")
        session.send(ESC, "Close the result")
        run(session, "python.run", endless)
        session.wait_for_screen("Python runs the script", "the run does not say what it waits for")
        session.send(ESC, "Cancel the script")
        session.wait_for_screen("Extension canceled; the document is unchanged", "Escape did not end the script")
        session.send(ESC, "Close the catalog")

        run(session, "python.run", plugins / "python/scripts/inflate.py")
        session.wait_for_screen("Open inflated.bin, 400 bytes", "the script made no document")
        session.wait_for_screen(f"{len(packed)} packed bytes hold 400", "the text of the script is missing")
        session.send(b"\r", "Open the document")
        session.wait_for_screen("48 69 65 77-62 69 65 20", "the document has other bytes")
        session.wait_for_screen("Logical RO", "the document does not say that it is derived")
        session.send(b"\x7f", "Return to the file")
        session.wait_for_screen("Open inflated.bin", "Backspace did not return to the result")
        session.send(ESC, "Close the result")
        session.expect_file(source)

        run(session, "python.run", plugins / "python/scripts/copy-as.py", "Python")
        session.wait_for_screen("data = bytes.fromhex(", "the block is not source text")
        session.wait_for_screen(packed[:12].hex(" "), "the source text has other bytes")
        session.send(ESC, "Close the result")

        run(session, "python-edit.run", failing)
        session.wait_for_screen("line 3: ValueError: no good", "the failed script has no reason")
        session.send(ESC, "Close the result")
        run(session, "python-edit.run", plugins / "python-edit/scripts/xor.py", "20")
        changed = bytes(byte ^ 0x20 for byte in packed)
        session.wait_for_screen("The script proposes", "the change was not proposed")
        session.send(b"y", "Apply it")
        session.wait_for_screen(changed[:4].hex(" ").upper(), "the change is not in the edit")
        session.expect_file(source)
        session.send(b"\x1a", "Undo the whole change")
        session.wait_for_screen(packed[:4].hex(" ").upper(), "one Undo did not take back the change")
        session.send(ESC, "Leave the edit")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish(check_shell=True)
    print("PASS: Python scripts read a block, make a document, and change bytes after a question")


class McpClient:
    """A Model Context Protocol client, written from the specification, over the streams of `hiewbie --mcp`."""

    def __init__(self, binary: Path, environment: dict[str, str]) -> None:
        self.process = subprocess.Popen(
            [binary, "--mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env={**os.environ, **environment},
        )
        self.next = 1

    def send(self, method: str, parameters: dict, number: int | None) -> None:
        message = {"jsonrpc": "2.0", "method": method, "params": {**parameters, "_meta": {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": {"name": "PTY client", "version": "1"},
            "io.modelcontextprotocol/clientCapabilities": {},
        }}}
        if number is not None:
            message["id"] = number
        self.process.stdin.write(json.dumps(message).encode() + b"\n")
        self.process.stdin.flush()

    def start(self, method: str, parameters: dict) -> int:
        number, self.next = self.next, self.next + 1
        self.send(method, parameters, number)
        return number

    def finish(self, number: int) -> dict:
        if not select.select([self.process.stdout], [], [], ACTION_SECONDS)[0]:
            raise SmokeFailure("the MCP server did not answer")
        answer = json.loads(self.process.stdout.readline())
        if answer["id"] != number or "result" not in answer:
            raise SmokeFailure(f"the MCP server gave another answer: {answer}")
        return answer["result"]

    def tool(self, name: str, **arguments: object) -> dict:
        result = self.finish(self.start("tools/call", {"name": name, "arguments": arguments}))
        return {**result["structuredContent"], "failed": result["isError"]}

    def close(self) -> None:
        self.process.stdin.close()
        if self.process.wait(ACTION_SECONDS) != 0 or self.process.stdout.read():
            raise SmokeFailure("the MCP server did not end with its client")


def live_session(binary: Path, directory: Path) -> None:
    """A program works in the running editor through `hiewbie --mcp`."""
    directory.mkdir(parents=True)
    path = directory / "input.bin"
    source = bytes(range(256)) * 4
    path.write_bytes(source)
    environment = {"XDG_STATE_HOME": str(directory / "state")}
    client = McpClient(binary, environment)
    try:
        found = client.finish(client.start("server/discover", {}))
        if found["supportedVersions"] != ["2026-07-28"]:
            raise SmokeFailure(f"another protocol: {found}")
        # The client can start before the editor shares its session.
        if client.tool("session_state")["error"]["code"] != "no_session":
            raise SmokeFailure("the server found a session that nobody shares")
        with PtySession(binary, path, "share a session", editor_options=("--mode", "hex"),
                        editor_environment=environment) as session:
            session.send(F1 + b"/", "Open the command index", expect_output=b"Commands")
            session.send(b"session.share\r", "Open the window")
            session.wait_for_screen("State    off", "the session is shared at once")
            session.send(F2, "Share it")
            session.wait_for_screen("waiting for a program", "the session is not shared")
            session.send(ESC, "Close the window")
            state = client.tool("session_state")
            if state["failed"] or state["length"] != len(source) or state["cursor"]["offset"] != "0x0":
                session.fail(f"the state is another one: {state}")
            session.wait_for_screen("MCP connected", "the title does not show the connection")
            client.tool("go_to", offset="0x123", view="hex")
            session.wait_for_screen("The program went to 00000123", "the move is not on the screen")
            hit = client.tool("find", hex="F0 F1 ?? F3", limit=1)
            if hit["hits"] != [{"offset": "0xF0", "length": 4}] or hit["next"] != "0x1F0":
                session.fail(f"the search found other places: {hit}")
            change = dict(offset="0x10", old="1011", new="9090", reason="Skip the check", revision=state["revision"])
            number = client.start("tools/call", {"name": "propose_edit", "arguments": change})
            session.wait_for_screen("PTY client changes 2 bytes at 00000010", "the editor did not ask")
            session.send(b"n", "Refuse the change")
            if client.finish(number)["structuredContent"]["error"]["code"] != "denied":
                session.fail("the program does not know that the change was refused")
            number = client.start("tools/call", {"name": "propose_edit", "arguments": change})
            session.wait_for_screen("10 11 → 90 90", "the editor did not ask again")
            session.send(b"y", "Accept the change")
            if client.finish(number)["isError"]:
                session.fail("the accepted change failed")
            read = client.tool("read_bytes", offset="0xF", length=4)
            if read["hex"] != "0F909012":
                session.fail(f"the program does not see the pending change: {read}")
            session.expect_file(source)
            session.send(F9, "Save it", commit_path=path)
            session.expect_file(source[:0x10] + b"\x90\x90" + source[0x12:])
            session.send(ESC, "Exit", expect_exit=True)
            session.finish(check_shell=True)
        if client.tool("session_state")["error"]["code"] not in ("no_session", "disconnected"):
            raise SmokeFailure("the session outlived its editor")
        if list((directory / "state/hiewbie/sessions").iterdir()):
            raise SmokeFailure("the editor left the file about its session")
        client.close()
    finally:
        client.process.kill()
    print("PASS: a program reads, moves, searches and proposes a change in a running editor")


def rebuilt_hem_modules(binary: Path, directory: Path) -> None:
    """Run HEM modules that the C compiler of this system built from source with F11."""
    compiler = shutil.which("cc")
    if compiler is None:
        print("SKIP: rebuilt HEM modules need a C compiler")
        return
    root = Path(__file__).resolve().parents[1]
    modules = directory / "Hem"
    modules.mkdir(parents=True)
    library = modules / "xor-mask.so"
    subprocess.run(
        [compiler, "-std=c11", "-shared", "-fPIC", "-I", root / "crates/hiewbie-native-plugin/include",
         root / "examples/hem-modules/xor-mask.c", "-o", library],
        check=True, timeout=60,
    )
    # A library without the export of a module is not listed.
    other = directory / "other.c"
    other.write_text("int other(void) { return 1; }\n")
    subprocess.run([compiler, "-shared", "-fPIC", other, "-o", modules / "other.so"], check=True, timeout=60)
    config = directory / "config" / "hiewbie"
    config.mkdir(parents=True)
    (config / "settings.json").write_text(json.dumps({
        "version": 1, "active": "modules",
        "profiles": {"modules": {"hem_directory": str(modules)}},
    }))
    environment = {"XDG_CONFIG_HOME": str(directory / "config"), "HIEWBIE_HEM_HOST": str(directory / "no-helper")}
    source = bytes(range(64))
    path = directory / "input.bin"
    path.write_bytes(source)
    expected = bytearray(source)
    for index in range(4, 9):
        expected[index] ^= (0xA5, 0x5A)[(index - 4) % 2]

    def start(session: PtySession) -> None:
        session.send(RIGHT * 4 + b"*" + RIGHT * 4 + b"*", "Mark five bytes")
        session.send(F11, "Open the modules", expect_output=b"Extensions")
        listed = session.wait_for_screen("xor-mask.so", "the rebuilt module is not in the list")
        if listed.contains("other.so"):
            session.fail("the list has a library that is no module")
        session.send(DOWN * 2 + b"\r", "Run the module")

    with PtySession(binary, path, "run a rebuilt HEM module", editor_options=("--mode", "hex"),
                    editor_environment=environment) as session:
        start(session)
        question = session.wait_for_screen("It was built for this system", "the module ran without a question")
        if not question.contains(hashlib.sha256(library.read_bytes()).hexdigest()):
            session.fail("the question does not identify the module")
        session.send(ESC, "Refuse it")
        session.expect_file(source)
        session.send(ESC, "Close the list")
        session.send(F11 + DOWN * 2 + b"\r", "Ask again")
        session.wait_for_screen("It was built for this system", "the second run did not ask")
        session.send(F5, "Allow this run")
        session.wait_for_screen("XOR mask", "the module did not ask for the mask")
        session.send(b"A55A\r", "Give the mask")
        session.wait_for_screen("Proposed edit: -5 +5 bytes in 1 range", "the changes are not shown")
        session.send(F5, "Apply the changes")
        session.wait_for_screen("A1 5F A3 5D-AD", "the changes are not in the edit")
        session.expect_file(source)
        session.send(F9, "Save them", commit_path=path)
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit", expect_exit=True)
        session.finish(check_shell=True)


def z80_program(binary: Path, directory: Path) -> None:
    """Choose the decoder and base of a CP/M program, follow its code and return."""
    # JP 0105h over data, CALL 1234h outside the file and a load of the data, then
    # only for the Z80: DJNZ to itself, a load through IX and a cut instruction.
    program = bytes([
        0xC3, 5, 1, 0, 0, 0xCD, 0x34, 0x12, 0x3A, 3, 1, 0x10, 0xFE, 0xDD, 0x7E, 0xFB,
        0xDD, 0xCB, 5,
    ])
    extensions = directory / "config" / "hiewbie" / "extensions"
    extensions.mkdir(parents=True)
    path = directory / "demo.com"
    path.write_bytes(program)
    environment = {"XDG_CONFIG_HOME": str(directory / "config")}
    with PtySession(binary, path, "a CP/M program without the Z80 plugin",
                    editor_environment=environment) as session:
        session.send(b"\x01", "Open the decoder window")
        screen = session.wait_for_screen("AArch64", "The decoder window did not open")
        if any("z80" in row for row in screen.lines()):
            session.fail("the decoder window offers the Z80 without its plugin")
        session.send(ESC, "Close the decoder window")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish(check_shell=True)

    package = Path(__file__).resolve().parents[1] / "plugins" / "z80" / "z80.hxe"
    (extensions / "z80.hxe").write_bytes(package.read_bytes())
    with PtySession(binary, path, "Z80 and 8080 code of a CP/M program",
                    editor_environment=environment) as session:
        session.send(b"\x01", "Open the decoder window")
        session.wait_for_screen("z80.8080", "The decoder window has no 8080")
        session.wait_for_screen("z80.z80", "The decoder window has no Z80")
        session.send(b"7", "Select the Z80")
        session.send(F4 + b"100\r", "Set the address of the first byte")
        session.send(b"\r", "Open Code")
        session.wait_for_screen("JP          0105h --↓1", "The jump has no key")
        session.wait_for_screen(".00000105: CD3412", "The rows have no Z80 addresses")
        session.wait_for_screen("LD          A,(IX-05h)", "The prefixed load did not decode")
        screen = session.wait_for_screen("#TRUNC", "The cut instruction is not marked")
        rows = [row.rstrip() for row in screen.lines()]
        # The file has no byte at 1234h, so the call has no key.
        if not any(row.endswith("CALL        1234h") for row in rows):
            session.fail("the call outside the file has a key")
        session.send(b"1", "Follow the jump")
        session.wait_for_screen("↑.00000105: CD3412", "The jump did not land at 0105h")
        session.send(b"\x7f", "Return to the jump")
        session.wait_for_screen("↑.00000100: C30501", "Backspace did not return")
        session.send(b"\x01" + b"8\r", "Select the 8080")
        session.wait_for_screen("JMP         0105h --↓1", "The 8080 has no Intel names")
        session.wait_for_screen("LDA         0103h", "The 8080 load did not decode")
        session.send(b"1", "Follow the jump of the 8080")
        session.wait_for_screen("↑.00000105: CD3412", "The 8080 jump did not land at 0105h")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish(check_shell=True)
        session.expect_file(program)


def mcs51_program(binary: Path, directory: Path) -> None:
    """Choose the decoder, base and processor of an 8051 image, follow its code and return."""
    # At 2000h: LJMP 2008h, LCALL 0030h outside the file, a jump to itself, two
    # set bits, of which the second is in Timer 2 of the 8052, RET and a cut MOV.
    program = bytes.fromhex("022008120030" "80fe" "d290" "d2c8" "22" "9012")
    extensions = directory / "config" / "hiewbie" / "extensions"
    extensions.mkdir(parents=True)
    path = directory / "firmware.bin"
    path.write_bytes(program)
    environment = {"XDG_CONFIG_HOME": str(directory / "config")}
    with PtySession(binary, path, "an 8051 image without the MCS-51 plugin",
                    editor_environment=environment) as session:
        session.send(b"\x01", "Open the decoder window")
        screen = session.wait_for_screen("AArch64", "The decoder window did not open")
        if any("mcs51" in row for row in screen.lines()):
            session.fail("the decoder window offers the 8051 without its plugin")
        session.send(ESC, "Close the decoder window")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish(check_shell=True)

    package = Path(__file__).resolve().parents[1] / "plugins" / "mcs51" / "mcs51.hxe"
    (extensions / "mcs51.hxe").write_bytes(package.read_bytes())
    with PtySession(binary, path, "8051 code of a firmware image",
                    editor_environment=environment) as session:
        session.send(b"\x01", "Open the decoder window")
        session.wait_for_screen("mcs51.8051", "The decoder window has no 8051")
        session.send(b"7", "Select the 8051")
        session.send(F4 + b"2000\r", "Set the address of the first byte")
        session.send(b"\r", "Open Code")
        session.wait_for_screen("LJMP        2008h --↓1", "The jump has no key")
        session.wait_for_screen(".00002008: D290", "The rows have no 8051 addresses")
        session.wait_for_screen("SETB        P1.0", "The bit has no name")
        session.wait_for_screen("SETB        0C8h.0", "The 8051 has a Timer 2 bit name")
        screen = session.wait_for_screen("#TRUNC", "The cut instruction is not marked")
        rows = [row.rstrip() for row in screen.lines()]
        # The file has no byte at 0030h, so the call has no key.
        if not any(row.endswith("LCALL       0030h") for row in rows):
            session.fail("the call outside the file has a key")
        session.send(b"1", "Follow the jump")
        session.wait_for_screen("↑.00002008: D290", "The jump did not land at 2008h")
        session.send(b"\x7f", "Return to the jump")
        session.wait_for_screen("↑.00002000: 022008", "Backspace did not return")
        # The window opens on Auto. The processor goes from "off" over the 8051
        # to the 8052.
        session.send(b"\x01" + b"7cc\r", "Select the 8052")
        session.wait_for_screen("SETB        CPRL2", "The 8052 has no Timer 2 bit name")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish(check_shell=True)
        session.expect_file(program)


def avr_firmware() -> bytes:
    """An ATmega328P image of 148 bytes that avr-gcc's binutils built.

    The 26 `jmp` vectors lead to main at 68h, TIMER0_OVF at 92h and a handler
    at 8Ch. The source is in tests/fixtures/avr_images.rs.
    """
    vectors = [0x46] * 26
    vectors[0], vectors[16] = 0x34, 0x49
    return b"".join(bytes([0x0C, 0x94, word, 0]) for word in vectors) + bytes.fromhex(
        "11241FBECFEFD8E0DEBFCDBF0AE20CD00E944800259A809100018093"
        "000109F09A81EECF0C94000008951895"
    )


def avr_flash(binary: Path, directory: Path) -> None:
    """Follow an AVR image, then review, undo, save and reopen one instruction."""
    directory.mkdir()
    extensions = directory / "config" / "hiewbie" / "extensions"
    extensions.mkdir(parents=True)
    package = Path(__file__).resolve().parents[1] / "plugins" / "avr" / "avr.hxe"
    (extensions / "avr.hxe").write_bytes(package.read_bytes())
    environment = {"XDG_CONFIG_HOME": str(directory / "config")}

    # The signature of the plugin claims an image that starts with a jmp.
    firmware = directory / "firmware.bin"
    firmware.write_bytes(avr_firmware())
    with PtySession(binary, firmware, "AVR vectors of a claimed image",
                    editor_environment=environment, editor_options=()) as session:
        # The file opens in Text, as every file does, and Enter shows Hex.
        session.send(b"\r", "Show Hex")
        session.wait_for_screen("0C 94 34 00", "Enter did not show Hex")
        session.send(F8, "Open the AVR vector table")
        session.wait_for_screen("TIMER0_COMPA  001C  0038  jmp 0x8c", "The vector table did not open")
        session.send(b"\r", "Open the code of the reset vector")
        session.wait_for_screen("jmp        .000000068 ; word 0x34 --↓1", "The reset vector has no key")
        session.send(b"1", "Follow the reset vector")
        session.wait_for_screen("↑.00000068: 1124", "The jump did not land at main")
        session.send(BACKSPACE, "Return to the reset vector")
        session.wait_for_screen("↑.00000000: 0C943400", "Backspace did not return")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish(check_shell=True)
        session.expect_file(avr_firmware())

    # `rjmp 0x4`, `nop`, `ldi r16,0x2a` and `ret`: no signature, so AVR is chosen.
    original = bytes.fromhex("01C000000AE20895")
    expected = bytes.fromhex("01C000000BE20895")
    path = directory / "example.bin"
    path.write_bytes(original)
    with PtySession(binary, path, "AVR jump, reviewed assembly, undo and save",
                    editor_environment=environment) as session:
        session.send(b"\x01", "Open the decoder window")
        session.wait_for_screen("avr.avr", "The decoder window has no AVR")
        session.send(b"7", "Select AVR")
        session.send(b"\r", "Open Code")
        session.wait_for_screen("000000004 ; word 0x2 --↓1", "The jump to word 2 has no key")
        session.send(b"1", "Follow the jump")
        session.wait_for_screen("↑ 00000004: 0AE2", "The jump did not land at byte 4")
        session.send(BACKSPACE, "Return to the jump")
        session.wait_for_screen("↑ 00000000: 01C0", "Backspace did not return")
        session.send(F5 + b"4\r", "Go to the ldi")
        session.send(F3 + F2, "Open the assembler")
        session.wait_for_screen("ldi r16,0x2a", "The field does not have the text of the row")
        session.send(CTRL_U + b"jmp 0x0\r", "Type a longer instruction")
        session.wait_for_screen("Overwrite the next 2 bytes ?", "No question before the overwrite")
        session.send(b"n", "Keep the next instruction")
        session.send(CTRL_U + b"ldi r16,2b", "Type the new instruction")
        session.send(b"\x10", "Preview the bytes")
        session.wait_for_screen("Before  0A E2", "The preview has no old bytes")
        session.wait_for_screen("After   0B E2", "The preview has no new bytes")
        session.expect_file(original)
        # The assembler of the next instruction opens, and Esc closes it.
        session.send(b"\r", "Apply the reviewed bytes")
        session.wait_for_screen("ret░", "The next instruction did not open")
        session.send(ESC, "Close the assembler")
        session.send(b"\x1a", "Undo the instruction")
        session.wait_for_screen("ldi         r16,0x2a", "Undo did not restore the instruction")
        session.send(b"\x19", "Redo the instruction")
        session.wait_for_screen("ldi         r16,0x2b", "Redo did not restore the edit")
        session.expect_file(original)
        session.send(F9, "Save the instruction", commit_path=path)
        session.expect_file(expected)
        session.send(ESC, "Exit", expect_exit=True)
        session.finish(check_shell=True)

    with PtySession(binary, path, "AVR reopen of the saved bytes", editor_environment=environment,
                    read_only=True) as session:
        session.send(b"\x01" + b"7\r", "Select AVR and open Code")
        session.wait_for_screen("ldi         r16,0x2b", "The saved instruction did not decode")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(expected)


def nes_cartridge(binary: Path, directory: Path) -> None:
    """Exercise the NES header, bank contexts, native Code, assets and byte publication."""
    directory.mkdir()
    # The plugin is all the NES support there is, and the editor loads it from
    # the extension directory.
    root = Path(__file__).resolve().parents[1]
    extensions = directory / "config" / "hiewbie" / "extensions"
    extensions.mkdir(parents=True)
    (extensions / "nes-cartridge.hxe").write_bytes(
        (root / "plugins" / "nes-cartridge" / "nes-cartridge.hxe").read_bytes())
    environment = {"XDG_CONFIG_HOME": str(directory / "config")}
    path = directory / "homebrew.nes"
    original = nes_fixture()
    prg = 16
    chr_start = prg + 32768
    path.write_bytes(original)
    with PtySession(binary, path, "NES cartridge tile review and save",
                    editor_environment=environment) as session:
        session.send(F8, "Open NES cartridge")
        session.wait_for_screen("NES 2.0 cartridge", "Native NES metadata did not open")
        session.wait_for_screen("0000800C   $C100", "Missing RESET mapping")
        session.send(F2, "Inspect cartridge flags")
        session.wait_for_screen("Flags 6", "Cartridge flags did not open")
        session.send(DOWN, "Dismiss the flags and return to the header")
        session.wait_for_screen("2Flags", "Flags did not return to the header")
        session.send(F3, "Inspect header fields")
        session.wait_for_screen("0000000F: Default expansion device", "Missing NES 2.0 fields")
        session.send(b"m" + F3 + UP + b"\r", "Preview a mirroring flag change")
        session.wait_for_screen("Review Mirroring FO 6: 01 -> 00", "Wrong flag or source byte")
        session.send(ESC + ESC, "Cancel and return to the cartridge header")
        session.wait_for_screen("2Flags", "Escape lost the cartridge header")
        session.expect_file(bytes(original))
        session.send(F5, "Go to RESET without changing Hex mode")
        session.wait_for_screen(".0000C100:  20 10 C1", "RESET did not open as Hex bytes")
        session.send(b"\r", "Decode the current byte in the main Code view")
        session.wait_for_screen("JSR         $C110", "NES reset disassembly did not decode JSR")
        session.send(b"1", "Follow the direct CPU branch")
        session.wait_for_screen("RTS", "NES branch destination did not decode")
        session.send(b"0", "Return to the reset disassembly")
        session.wait_for_screen("JSR         $C110", "NES Code return failed")
        session.send(b"\x01" + b"c\r", "Select the profile with the undocumented opcodes")
        session.wait_for_screen("LAX         $12 ; LDA+TAX", "The undocumented opcode did not decode")
        session.wait_for_screen("JSR         $C110", "The profile changed an official row")
        session.send(F8 + F7, "Open CHR tiles")
        session.wait_for_screen("NES CHR tiles", "NES CHR tile panel did not open")
        session.send(b"3", "Preview pixel 0,0 as color index 3")
        session.wait_for_screen("Review pixel", "NES pixel review did not appear")
        session.send(ESC, "Cancel pixel edit")
        session.expect_file(bytes(original))
        # An Enter typed before the review was on the screen does not answer it.
        session.send(b"3\r", "Preview the pixel edit with an early Enter")
        session.wait_for_screen("Review pixel", "NES pixel review did not stay open")
        session.send(b"\r", "Stage reviewed pixel edit")
        session.wait_for_screen("NES edit staged", "NES pixel edit did not stage")
        session.expect_file(bytes(original))
        expected = bytearray(original)
        expected[chr_start + 8] = 0x8F
        session.send(F9, "Save the tile edit", commit_path=path)
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit cartridge view", expect_exit=True)
        session.finish()
        session.expect_file(bytes(expected))
    with PtySession(binary, path, "NES cartridge read-only refusal",
                    editor_environment=environment, read_only=True) as session:
        # Every extension edit is refused before its review.
        session.send(F8 + F7 + b"1", "Reject a changed pixel in read-only mode")
        session.wait_for_screen("the document is open read-only", "Read-only pixel rejection was not visible")
        session.expect_file(bytes(expected))
        session.send(ESC, "Dismiss the read-only error")
        session.wait_for_screen("NES CHR tiles", "Read-only refusal lost the tile window")
        session.send(ESC, "Return to the header")
        session.wait_for_screen("2Flags", "Read-only refusal lost the header")
        session.send(ESC + ESC, "Exit read-only cartridge view", expect_exit=True)
        session.finish()
        session.expect_file(bytes(expected))

    profile = root / "tests" / "fixtures" / "nes-assets.json"
    (directory / "assets.json").write_bytes(profile.read_bytes())
    with PtySession(binary, path, "NES pointer to asset to exact byte save",
                    editor_environment=environment) as session:
        session.send(F8 + F9 + b"l", "Load a local asset profile")
        session.wait_for_screen("JSON file name", "Missing path field")
        session.send(bracketed_paste(b"assets.json") + b"\r", "Check ROM and profile marker")
        session.wait_for_screen("Asset 1/5", "Profile did not load")
        session.send(DOWN * 4 + b"\r", "Inspect a declared run-length resource")
        session.wait_for_screen("6 decoded bytes", "Missing transformed view")
        session.send(F9, "Store decoded data in a new file")
        session.wait_for_screen("Store decoded bytes", "Missing decoded output prompt")
        decoded = directory / "runs.bin"
        session.send(b"runs.bin\r", "Export decoded runs", commit_path=decoded)
        session.wait_for_screen("Exported 6 decoded bytes", "Missing decoded output feedback")
        if decoded.read_bytes() != b"AAABBC":
            session.fail("Wrong decoded bytes")
        session.send(F9 + b"homebrew.nes\r", "Reject exporting to the open file")
        session.wait_for_screen("this path is the open document", "Unsafe export to current ROM")
        session.expect_file(bytes(expected))
        session.send(ESC + ESC + ESC, "Dismiss the error, cancel Store and return to the list")
        session.wait_for_screen("Asset 5/5", "Did not return to the selected resource")
        session.send(UP * 2 + b"\r", "Inspect declared pointers")
        session.wait_for_screen("00004C30   $C500", "Pointer source and target were not shown")
        session.send(b"\r", "Follow the checked pointer in Hex")
        session.wait_for_screen("HELLO", "Pointer did not reach the text asset")
        session.send(F8 + F9 + DOWN * 3, "Select the same message in Assets")
        session.wait_for_screen("Asset 4/5", "Profile did not persist for this ROM")
        session.send(F9 + b"message.bin\r", "Store the source bytes", commit_path=directory / "message.bin")
        session.wait_for_screen("Exported 6 raw bytes", "Missing source export feedback")
        if (directory / "message.bin").read_bytes() != b"HELLO\x00":
            session.fail("Wrong source bytes")
        session.send(b"\r" + RIGHT + F3, "Select the second byte for editing")
        session.wait_for_screen("00004511", "Incorrect byte selected for editing")
        session.send(b"41\r", "Preview E to A")
        session.wait_for_screen("00004511: 45 -> 41", "Incorrect asset review")
        session.send(b"\r", "Stage one resource byte")
        session.wait_for_screen("NES edit staged", "Asset edit did not stage")
        session.expect_file(bytes(expected))
        expected[0x4511] = 0x41
        session.send(F9, "Publish the asset byte", commit_path=path)
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit after asset save", expect_exit=True)
        session.finish()

    ux, cn = nes_switch_carts()
    path.write_bytes(ux)
    with PtySession(binary, path, "NES explicit UxROM switching",
                    editor_environment=environment) as session:
        session.send(F8 + F6, "Inspect UxROM")
        session.wait_for_screen("unresolved", "A lower PRG bank was guessed")
        session.send(b"pp", "Select physical PRG bank 1")
        session.wait_for_screen("PRG    1    selected", "Missing UxROM bank selection")
        session.send(b"1", "Follow NMI under bank 1")
        session.wait_for_screen("A9 42 60", "NMI did not land on the selected bank in Hex")
        session.send(b"\r", "Decode NMI in the selected window")
        session.wait_for_screen("LDA         #$42", "NMI used the wrong bank")
        session.send(ESC, "Exit UxROM", expect_exit=True)
        session.finish()
        session.expect_file(bytes(ux))

    path.write_bytes(cn)
    with PtySession(binary, path, "NES explicit CNROM switching",
                    editor_environment=environment) as session:
        session.send(F8 + F7, "Open unresolved CNROM pattern table")
        session.wait_for_screen("Select a CNROM CHR bank", "A CHR bank was guessed")
        session.send(b"cc", "Select physical CHR bank 1")
        session.wait_for_screen("FO 0000A010", "Missing CNROM source")
        session.send(DOWN + b"h", "Open the high plane for row one")
        session.wait_for_screen("0000A019", "Wrong bitplane source offset")
        session.send(ESC, "Exit CNROM", expect_exit=True)
        session.finish()
        session.expect_file(bytes(cn))


def dos_far_navigation(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "far-dos.exe"
    data = bytearray(0x140)
    data[:2] = b"MZ"
    for offset, word in [(2, len(data)), (4, 1), (6, 1), (8, 4), (20, 4), (22, 3),
                         (24, 0x1C), (0x1C, 7), (0x1E, 3)]:
        data[offset:offset + 2] = word.to_bytes(2, "little")
    data[0x74:0x79] = b"\xEA\x04\x00\x01\x00"
    data[0x54:0x56] = b"\xEB\x02"
    data[0x58] = 0xC3
    path.write_bytes(data)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "relocated DOS far branch") as session:
        session.send(F8 + F5, "Select DOS entry")
        session.send(F4 + F3, "Decode the far jump and show its label", expect_output="--↑".encode())
        session.send(b"1", "Follow the relocated segment", expect_output=b"retn")
        session.send(b"1", "Follow the near branch within the new segment")
        session.send(BACKSPACE, "Return to the near branch")
        session.send(BACKSPACE, "Restore the viewport at the far jump")
        session.send(ESC, "Exit without editing", expect_exit=True)
        session.finish()
        session.expect_file(bytes(data), mtime_ns=mtime)


def dos_far_slot_navigation(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "far-slot.exe"
    data = bytearray(0x140)
    data[:2] = b"MZ"
    for offset, word in [(2, len(data)), (4, 1), (6, 1), (8, 4), (20, 4), (22, 3),
                         (24, 0x1C), (0x1C, 0x22), (0x1E, 3), (0x90, 4), (0x92, 1)]:
        data[offset:offset + 2] = word.to_bytes(2, "little")
    data[0x74:0x79] = bytes.fromhex("2E FF 2E 20 00")  # LLVM MC: ljmpw *%cs:0x20
    data[0x54:0x56] = bytes.fromhex("EB 02")
    data[0x58] = 0xC3
    path.write_bytes(data)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "DOS CS-relative far pointer",
                    editor_options=("--mode", "decode", "--entry")) as session:
        session.send(catalog_command_keys("navigate.open-branch-slot"), "Open the pointer slot command",
                     expect_output=b"(required)")
        def expect_first_row(name: str, *markers: bytes) -> None:
            capture = directory / name
            session.send(b"\x1bp", "Capture the current viewport")
            session.send(name.encode() + b"\r", "Save the captured rows", commit_path=capture)
            first = capture.read_bytes().split(b"\n", 1)[0]
            if any(marker not in first for marker in markers):
                session.fail(f"unexpected first row in {name}: {first!r}")

        session.send(CTRL_U + bracketed_paste(b'{"index":1}') + b"\r",
                     "Open the pointer at file offset 90h in Hex")
        expect_first_row("slot.txt", b"00000090", b"04 00 01 00")
        session.send(BACKSPACE, "Return to the far jump in Decode")
        expect_first_row("from-slot.txt", b"2EFF2E2000")
        session.send(b"1", "Follow the relocated pointer to Code")
        expect_first_row("target.txt", b"EB02")
        session.send(BACKSPACE, "Restore the viewport at the far jump")
        expect_first_row("from-target.txt", b"2EFF2E2000")
        session.send(ESC, "Exit without editing", expect_exit=True)
        session.finish()
        session.expect_file(bytes(data), mtime_ns=mtime)


def thumb_it_decode(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "thumb.bin"
    # LLVM MC: ittee ne; addne; movne.w; lsreq; beq; nop.
    data = bytes(0x400) + bytes.fromhex("19 BF 40 1C 4F F0 80 01 5B 08 FF E7 00 BF")
    path.write_bytes(data)
    mtime = path.stat().st_mtime_ns
    # Start inside the block. A centered Goto to 408h would show the rows
    # above it, and four rows without an IT prove the state of the rows
    # that follow (UX register ARM-11), so no row would be unknown.
    with PtySession(binary, path, "Thumb IT state",
                    editor_options=("--mode", "code", "--arch", "thumb", "--raw",
                                    "--offset=408")) as session:
        session.wait_for_screen("IT? lsrs", "the first row inside the block was not marked IT?")
        # The centered Goto keeps the IT rows on screen, so the terminal
        # redraws only the cells that change; check the exported rows instead.
        session.send(F5 + b"400\r", "Decode the observed IT block")
        snapshot = directory / "thumb-screen.txt"
        session.send(b"\x1bp", "Capture the settled instruction rows")
        session.send(b"thumb-screen.txt\r", "Save the captured rows", commit_path=snapshot)
        frame = snapshot.read_bytes()
        for token in (b"00000400: 19BF", b"ittee", b"addne", b"movne.w", b"lsreq", b"beq"):
            if token not in frame:
                session.fail(f"Thumb Decode did not render {token!r}")
        session.send(ESC, "Exit without editing", expect_exit=True)
        session.finish()
        session.expect_file(data, mtime_ns=mtime)


def arm_thumb_mode_exchange(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "arm-be32.bin"
    # LLVM MC and LLD: ARM BLX to the Thumb IT block in the same viewport.
    data = bytes.fromhex("E6BF0F31 FA000001 EAFFFFFF E320F000 BF19 1C40 F04F0180 085B E7FF BF00")
    path.write_bytes(data)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "ARM BE32 exchange inside the current viewport",
                    editor_options=("--mode", "code", "--arch", "arm", "--endian", "big",
                                    "--raw", "--base", "0x10000")) as session:
        session.send(b"1", "Follow BLX to the Thumb boundary", expect_output=b"ittee")
        snapshot = directory / "exchange.txt"
        session.send(b"\x1bp", "Capture the destination viewport")
        session.send(b"exchange.txt\r", "Save the captured rows", commit_path=snapshot)
        frame = snapshot.read_bytes()
        for token in (b"BF19", b"F04F0180", b"addne", b"movne.w", b"lsreq", b"beq"):
            if token not in frame:
                session.fail(f"Thumb destination did not render {token!r}")
        session.send(BACKSPACE, "Restore the originating ARM viewport", expect_output=b"blx")
        session.send(ESC, "Exit without editing", expect_exit=True)
        session.finish()
        session.expect_file(data, mtime_ns=mtime)


def x87_cpu_profile(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "cpu.bin"
    data = bytes.fromhex("DFC3 D930 EB00 C3 DAC1 DF")
    path.write_bytes(data)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "Decode CPU profiles",
                    editor_options=("--mode", "code", "--arch", "x86-16")) as session:
        session.send(b"\x01", "Open the decoder choices")
        session.send(b"c1\r", "Enable Intel x87 with x86-16")
        session.wait_for_screen("ffreep st(3) ; Intel free + pop", "Missing reserved x87 note")
        session.send(b"1", "Follow the next jump")
        target = session.wait_for_screen("00000006", "The target byte was lost")
        if "00000006" not in target.lines()[0]:
            session.fail("The jump did not move the cursor to byte 6")
        session.send(b"0", "Return to the annotated instruction")
        session.send(b"\x01c1\r", "Select Alder Lake with x86-16")
        session.wait_for_screen(" ; real/v86 FDP risk", "Missing conditional store note")
        session.wait_for_screen("db 0xdf, 0xc3 ; reserved x87", "Unverified meaning leaked")
        session.send(b"\x01cc1\r", "Select AMD 800F12 with x86-16")
        session.wait_for_screen("db 0xdf, 0xc3 ; AMD reserved x87", "Missing AMD reserved note")
        session.wait_for_screen(" ; FCOMI/FCMOV risk", "Missing conditional FCMOV note")
        session.send(ESC, "Exit without editing", expect_exit=True)
        session.finish()
        session.expect_file(data, mtime_ns=mtime)


def arm_core_profile(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "a64.bin"
    # NOP, PACIASP, BTI C and TSB CSYNC.
    data = bytes.fromhex("1F2003D5 3F2303D5 5F2403D5 5F2203D5")
    path.write_bytes(data)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "Arm core CPU profiles",
                    editor_options=("--mode", "code", "--arch", "aarch64")) as session:
        session.send(b"\x01", "Open the decoder choices")
        session.send(b"c6\r", "Select Cortex-A53 r0p4 with AArch64")
        session.wait_for_screen("paciasp ; NOP without PAuth", "Missing PAuth hint note")
        session.wait_for_screen("bti c ; NOP without BTI", "Missing BTI hint note")
        session.wait_for_screen("CPU A53 r0p4", "Missing core caption")
        session.send(b"\x01c6\r", "Select Cortex-A710 r2p0 with AArch64")
        screen = "\n".join(
            session.wait_for_screen("tsb csync ; TSB trace risk", "Missing TSB erratum note").lines()
        )
        if "NOP without PAuth" in screen or "CPU A710 r2p0" not in screen:
            session.fail("The Cortex-A710 rows kept the Cortex-A53 notes")
        session.send(ESC, "Exit without editing", expect_exit=True)
        session.finish()
        session.expect_file(data, mtime_ns=mtime)


def arm_revision_profile(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "thumb-revision.bin"
    # LLVM MC: ARMv6 REV, ARMv6T2 MOVW, ARMv6 BX.
    data = bytes.fromhex("08BA 41F23420 7047")
    path.write_bytes(data)
    mtime = path.stat().st_mtime_ns
    with PtySession(binary, path, "ARM revision selection",
                    editor_options=("--mode", "code", "--arch", "thumb")) as session:
        session.resize(120, 27)
        # The stops are any, v4T, v5T, v5TE, v5TEJ, v6, v6K, v6T2, v7 and v8.
        for label, presses, title, tokens in [
            ("v6", 5, b"THM v6 ", (b"08BA", b"41F2", b"Thumb BL prefix without its suffix", b"3420", b"movs", b"bx lr")),
            ("v6t2", 2, b"THM v6T2", (b"08BA", b"41F23420", b"mov", b"bx lr")),
            ("v7", 1, b"THM v7", (b"08BA", b"41F23420", b"mov", b"bx lr")),
        ]:
            session.send(b"\x01", "Open the Decode profile dialog")
            session.send(b"a" * presses + b"5\r", "Cycle the version and apply the Thumb architecture")
            capture = directory / f"{label}.txt"
            session.send(b"\x1bp", "Capture the selected Decode profile")
            session.send(F2, "Include the document title in the export")
            session.send(f"{label}.txt\r".encode(), "Save the captured rows", commit_path=capture)
            screen = capture.read_bytes()
            if title not in screen.splitlines()[0] or any(token not in b" ".join(screen.split()) for token in tokens):
                session.fail(f"the {label} profile did not render the expected viewport")
        session.send(ESC, "Exit without editing", expect_exit=True)
        session.finish()
        session.expect_file(data, mtime_ns=mtime)


def arm_assembly(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "thumb-assembly.bin"
    # LLVM MC: IT NE; MOVNE R0, #1; BL #0; B $.
    original = bytes.fromhex("18BF 0120 00F000F8 FEE7")
    path.write_bytes(original)
    with PtySession(binary, path, "ARM and Thumb assembler",
                    editor_options=("--mode", "code", "--arch", "thumb", "--raw")) as session:
        session.resize(120, 27)
        session.send(DOWN, "Select the row of the IT block")
        session.send(F3, "Begin Decode editing", expect_output=b"EDITMODE")
        session.send(b"\t", "Open the assembler", expect_output=b"movne")
        session.send(b"\x15movs r0, 2\r", "Type a source without the condition",
                     expect_output=b"The condition differs from the IT block")
        session.expect_file(original)
        session.send(ESC, "Dismiss the error")
        session.send(b"\x15movne r0, 2\r", "Stage MOVNE")
        session.send(b"\x15movs r0, 3", "Type a short instruction for the four bytes of BL")
        session.send(b"\x10", "Open the preview", expect_output=b"Patch preview")
        session.send(b"p\r", "Fill the rest with a Thumb NOP and apply")
        session.send(ESC, "Leave the assembler")
        session.expect_file(original)
        expected = bytes.fromhex("18BF 0220 0320 00BF FEE7")
        session.send(F9, "Save the assembled instructions", commit_path=path)
        session.expect_file(expected)
        session.send(F10, "Exit from view", expect_exit=True)
        session.finish()


def ne_navigation(binary: Path, directory: Path, *, record: bool) -> list[list]:
    from terminal_screen import TerminalScreen

    directory.mkdir()
    path = directory / "segmented.exe"
    expected = bytearray(0x240)
    expected[:2] = b"MZ"
    expected[0x80:0x82] = b"NE"
    for offset, word in [(2, 0x80), (4, 1), (8, 4), (0x3C, 0x80),
                         (0x94, 4), (0x96, 1), (0x9C, 2), (0xA2, 0x40),
                         (0xB2, 4), (0xC0, 0x20), (0xC2, 0x20), (0xC6, 0x20),
                         (0xCC, 1), (0xCE, 0x40)]:
        expected[offset:offset + 2] = word.to_bytes(2, "little")
    expected[0x204:0x206] = bytes([0xEB, 4])
    expected[0x20A] = 0xC3
    path.write_bytes(expected)
    with PtySession(binary, path, "NE header, segments, and entry", record=record) as session:
        session.send(F4 + F2, "Select Hex")
        session.send(F8 + F4, "Follow the NE header bytes")
        session.send(F8 + CTRL_G, "Open NE header Help without F1", expect_output=b"[NE header]")
        session.send(DOWN * 9 + b" ", "Follow raw segment table bytes without Ctrl+F2")
        screen = TerminalScreen(WIDTH, HEIGHT)
        screen.feed(session.output)
        if "000000C0" not in screen.lines()[0]:
            session.fail("NE Help did not select the segment table offset")
        session.send(BACKSPACE, "Return from SegRaw to GoHdr")
        session.wait_until(lambda lines, _: "00000080" in lines[0],
                           "SegRaw lost the NE header position")
        session.send(BACKSPACE, "Return from GoHdr to the start")
        session.wait_until(lambda lines, _: "00000000" in lines[0],
                           "GoHdr lost the original file position")
        session.send(F8 + F6, "Open the segment table")
        session.send(DOWN + b"r", "Follow the exact record for the allocation-only segment")
        session.send(F8 + F5, "Follow the initial CS:IP")
        session.send(F4 + F3, "Decode the NE entry in x86-16")
        session.send(b"1", "Follow the near branch inside segment 1")
        session.send(BACKSPACE, "Return to the entry")
        session.send(F4 + F2, "Select Hex to edit the target byte")
        session.send(F5 + b".A\r", "Resolve the short dotted address within segment 1")
        session.save_hex_patch(b"90", "Save one byte at logical address 0001:000A", path)
        expected[0x20A] = 0x90
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit NE view", expect_exit=True)
        session.finish()
        session.expect_file(bytes(expected))
        return sanitized_events(session.events, str(path.parent.resolve()))


def ne_ordinal_names(binary: Path, directory: Path) -> None:
    directory.mkdir()
    path = directory / "ordinal.exe"
    table = directory / "hiew7.ord"
    image = bytearray(0x230)
    image[:2] = b"MZ"
    image[0x80:0x82] = b"NE"
    image[0xb6] = 2
    for at, word in [
        (2, 0x30), (4, 2), (8, 4), (0x3c, 0x80),
        (0x94, 4), (0x96, 1), (0x9c, 1), (0x9e, 1), (0xa2, 0x40),
        (0xa8, 0x48), (0xaa, 0x4a), (0xb2, 4),
        (0xc0, 0x20), (0xc2, 0x20), (0xc4, 0x100), (0xc6, 0x20),
    ]:
        image[at:at + 2] = word.to_bytes(2, "little")
    image[0xca:0xce] = b"\x03GDI"
    image[0x204:0x209] = b"\x9a\xff\xff\0\0"
    image[0x220:0x22a] = bytes([1, 0, 3, 1, 5, 0, 1, 0, 7, 0])
    path.write_bytes(image)
    mtime = path.stat().st_mtime_ns
    options = ("--mode", "decode", "--entry")
    alt_f5 = b"\x1b[15;3~"
    with PtySession(binary, path, "NE external ordinal display", editor_options=options) as session:
        if b"GDI.7" not in session.output:
            session.fail("the mapped far call did not show its unresolved module and ordinal")
        table.write_bytes(b"[Invalid]\n")
        session.send(alt_f5, "Report an invalid table", expect_output=b"invalid hiew7.ord")
        table.write_bytes(b"[HiewOrd 5.30]\r\n[gdi]\r\n7 ProbeOrdinalOne\r\n")
        session.send(alt_f5, "Load the corrected table", expect_output=b"ProbeOrdinalOne")
        session.send(alt_f5, "Hide the names", expect_output=b"GDI.7")
        table.unlink()
        session.send(alt_f5, "Show the loaded names again", expect_output=b"ProbeOrdinalOne")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(bytes(image), mtime_ns=mtime)

    table.write_bytes(b"[HiewOrd 5.30]\n[GDI]\n7 AutoloadedOrdinal\n")
    (directory / "hiew8.ini").write_bytes(b"[HiewIni 5.03]\nAutoloadOrdinals = On\n")
    with PtySession(binary, path, "NE ordinal autoload", editor_options=options) as session:
        if b"AutoloadedOrdinal" not in session.output:
            session.fail("the enabled ordinal table did not load at the first mapped Decode view")
        session.send(alt_f5, "Hide the automatically loaded names", expect_output=b"GDI.7")
        session.send(ESC, "Exit", expect_exit=True)
        session.finish()
        session.expect_file(bytes(image), mtime_ns=mtime)


def netware_navigation(binary: Path, directory: Path, *, record: bool) -> list[list]:
    directory.mkdir()
    path = directory / "fixture.lan"
    expected = bytearray(0x140)
    expected[:24] = b"NetWare Loadable Module\x1a"
    expected[28:40] = b"\x0bFIXTURE.LAN"
    for offset, word in [(24, 4), (42, 0x100), (46, 0x20), (50, 0x130),
                         (54, 0x10), (58, 0x30), (110, 4), (114, 0x10), (122, 1)]:
        expected[offset:offset + 4] = word.to_bytes(4, "little")
    expected[140:145] = b" LONG"
    expected[0x104:0x106] = b"\xeb\x04"
    expected[0x10a] = 0xc3
    expected[0x110] = 0xc3
    expected[0x130] = 0x42
    path.write_bytes(expected)
    with PtySession(binary, path, "NetWare LAN entry, exit, and data", record=record) as session:
        session.send(F4 + F2, "Select Hex")
        session.send(F8 + F6, "Follow the NetWare exit procedure")
        session.send(BACKSPACE, "Return from Exit to the start")
        session.wait_until(lambda lines, _: "00000000" in lines[0],
                           "Exit lost the original NetWare position")
        session.send(F8 + F5, "Follow the NetWare entry point")
        session.send(F4 + F3, "Decode the entry in x86-32")
        session.send(b"1", "Follow the code-relative near branch")
        session.send(BACKSPACE, "Return to the NetWare entry")
        session.send(F4 + F2, "Select Hex")
        session.send(F8 + CTRL_G, "Open NetWare header Help without F1", expect_output=b"[NetWare header]")
        session.send(DOWN * 8 + b" ", "Follow initialized data without using Ctrl+F10")
        session.save_hex_patch(b"7F", "Save one initialized data byte", path)
        expected[0x130] = 0x7f
        session.expect_file(bytes(expected))
        session.send(ESC, "Exit NetWare view", expect_exit=True)
        session.finish()
        session.expect_file(bytes(expected))
        return sanitized_events(session.events, str(path.parent.resolve()))


def legacy_header_edits(binary: Path, directory: Path, fixtures: Path) -> None:
    from terminal_screen import TerminalScreen

    # F3 opens HIEW's header list (#957); the rows are those of HIEW 8.63.
    cases = (
        ("root.exe", "IP", 10, 0x14, 2, 4, 8),
        ("overlay.exe", "IP", 10, 0x154, 2, 0, 4),
        ("module.nlm", "Start", 18, 0x6E, 4, 4, 8),
        ("module.lan", "Start", 18, 0x6E, 4, 4, 8),
        ("module.dsk", "Start", 18, 0x6E, 4, 4, 8),
    )

    def hex_body(lines: tuple[str, ...]) -> tuple[str, ...]:
        # Edit mode switches mapped NetWare rows to physical address labels.
        # The status row above the function bar carries the staging message.
        return tuple(re.sub(r"^.[ .][0-9A-F]{8}:", "", line) for line in lines[1:-2])

    def list_row(offset: int, label: str, size: int, value: int) -> str:
        return f"{offset:08X}: {label:<37}{value:0{size * 2}X}/{value}"

    for width, height in ((80, 25), (100, 35)):
        for name, label, row, offset, size, before, after in cases:
            path = directory / f"{width}x{height}" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            original = (fixtures / name).read_bytes()
            old_bytes = before.to_bytes(size, "little")
            new_bytes = after.to_bytes(size, "little")
            if original[offset:offset + size] != old_bytes:
                raise SmokeFailure(f"fixture {name} has unexpected bytes at {offset:X}")
            changed = original[:offset] + new_bytes + original[offset + size:]
            path.write_bytes(original)
            mtime = path.stat().st_mtime_ns
            with PtySession(binary, path, f"header edit {name} at {width}x{height}") as session:
                screen = TerminalScreen(width, height)
                pending = 0
                if (width, height) != (WIDTH, HEIGHT):
                    pending = len(session.output)
                    session.resize(width, height)

                def frame() -> tuple[str, ...]:
                    nonlocal pending
                    screen.feed(session.output[pending:])
                    pending = len(session.output)
                    return screen.lines()

                session.send(RIGHT * 2, "Select a nonzero byte in Hex")
                original_frame = frame()
                if "00000002│" not in original_frame[0]:
                    session.fail("the generated Hex document did not select byte 2")
                session.send(F8, "Open the legacy executable summary")
                if name == "overlay.exe":
                    session.send(b"\x1b[24~", "Select the second DOS header")
                session.send(F3, "Open the header list")
                session.send(DOWN * row, "Select the independently known field")
                initial_fields = frame()
                if list_row(offset, label, size, before) not in "\n".join(initial_fields):
                    session.fail("the selected field has an unexpected initial value")

                digits = f"{after:X}".encode()
                session.send(digits, "Open the value editor with a digit")
                if label not in "\n".join(frame()):
                    session.fail("the selected field has no value editor")
                session.send(ESC, "Cancel the value")
                if frame() != initial_fields:
                    session.fail("canceling the value changed the list")
                session.send(digits + b"\r", "Enter the new value in the list")
                if list_row(offset, label, size, after) not in "\n".join(frame()):
                    session.fail("the list does not show the entered value")
                session.expect_file(original, mtime_ns=mtime)
                session.send(F9, "Stage the list as one edit")
                edited_frame = frame()
                if "EDITMODE" not in edited_frame[0] or "00000002│" not in edited_frame[0]:
                    session.fail("Update did not start a pending transaction on the selected byte")
                if "header staged | F9 saves | Esc discards" not in edited_frame[-2]:
                    session.fail("Update did not report the staged header")
                if name.startswith("module.") and (
                    not any(re.match(r"^.\.00000000:", line) for line in original_frame[1:-1])
                    or not any(re.match(r"^. 00000100:", line) for line in edited_frame[1:-1])
                ):
                    session.fail("the NetWare view did not switch from mapped to physical addresses in edit")
                session.expect_file(original, mtime_ns=mtime)
                session.send(b"\x1a", "Undo the one staged edit")
                undone_frame = frame()
                if hex_body(undone_frame) != hex_body(original_frame):
                    session.fail("undo did not restore the original Hex viewport bytes")
                session.send(b"\x19", "Redo the one staged edit")
                if frame()[1:-2] != edited_frame[1:-2]:
                    session.fail("redo did not restore the edited Hex viewport")
                session.expect_file(original, mtime_ns=mtime)
                session.send(F9, "Persist the single staged field", commit_path=path)
                session.expect_file(changed)
                clean_frame = frame()
                if "EDITMODE" in clean_frame[0] or "00000002│" not in clean_frame[0]:
                    session.fail("saving left a pending transaction or changed the selected byte")
                if hex_body(clean_frame) != hex_body(edited_frame):
                    session.fail("saving moved or changed the edited viewport bytes")
                session.send(F10, "Exit the saved document", expect_exit=True)
                session.finish()
                session.expect_file(changed)
            print(f"PASS: {name} at {width}x{height} list cancel, undo/redo, and exact saved field")


def legacy_header_help(binary: Path, directory: Path, fixtures: Path) -> None:
    from terminal_screen import TerminalScreen

    for width, height in ((80, 25), (100, 35)):
        for name in ("chained.exe", "mixed.exe", "standard.exe", "sample.le", "sample.lx", "sample.nlm"):
            path = directory / f"{width}x{height}" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            original = (fixtures / name).read_bytes()
            path.write_bytes(original)
            mtime = path.stat().st_mtime_ns
            with PtySession(binary, path, f"header Help {name} at {width}x{height}") as session:
                screen = TerminalScreen(width, height)
                pending = 0
                if (width, height) != (WIDTH, HEIGHT):
                    pending = len(session.output)
                    session.resize(width, height)

                def frame() -> tuple[str, ...]:
                    nonlocal pending
                    screen.feed(session.output[pending:])
                    pending = len(session.output)
                    return screen.lines()

                session.send(F8, "Open the executable summary")
                summary = frame()
                if name == "chained.exe":
                    session.send(ESC, "Return to Hex")
                    for row, address in ((0, 0x34), (3, 0x30), (4, 0x38)):
                        session.send(F8 + F10 + CTRL_G, "Open NE self-loader Help")
                        if "[NE self-loader]" not in "\n".join(frame()):
                            session.fail("Ctrl+G did not open self-loader Help")
                        session.send(HOME + DOWN * row + b" ", "Run a checked callback from Help")
                        result = frame()
                        mapped = f"0001{address:04X}"
                        if f"NE.{mapped}│" not in result[0] or "[NE self-loader]" in "\n".join(result):
                            session.fail(f"Help did not reach callback {mapped}: {result[0]}")
                elif name == "mixed.exe":
                    session.send(F10, "Open the mixed self-loader panel")
                    panel = frame()
                    session.send(CTRL_G, "Open NE self-loader Help")
                    help_frame = frame()
                    if "No checked reload procedure" not in "\n".join(help_frame):
                        session.fail("Help did not explain why Reload is unavailable")
                    session.send(HOME + b" ", "Attempt to run unavailable Reload", require_output=False)
                    if frame() != help_frame:
                        session.fail("Unavailable Reload changed the active Help")
                    session.send(ESC, "Return to the self-loader panel")
                    if frame() != panel:
                        session.fail("Escape did not restore the self-loader panel")
                    session.send(ESC, "Return to the summary")
                else:
                    for command, title in ((F2, "[Header flags]"), (F7, "[Module list]")):
                        session.send(command, "Open a nested header panel")
                        panel = frame()
                        session.send(F1, "Open local Help with F1")
                        help_frame = frame()
                        if title not in "\n".join(help_frame):
                            session.fail(f"expected Help title {title}")
                        session.send(ESC, "Return to the nested panel")
                        if frame() != panel:
                            session.fail("F1 Help changed the underlying panel")
                        session.send(CTRL_G, "Open the same local Help without F1")
                        if frame() != help_frame:
                            session.fail("Ctrl+G opened different Help")
                        session.send(ESC, "Close local Help")
                        if frame() != panel:
                            session.fail("Ctrl+G Help changed the underlying panel")
                        session.send(ESC, "Return to the executable summary")
                        if frame() != summary:
                            session.fail("the nested panel changed the executable summary")
                if name != "chained.exe":
                    if frame() != summary:
                        session.fail("leaving the nested panel changed the summary")
                    session.send(ESC, "Close the executable summary")
                session.send(ESC, "Exit the document", expect_exit=True)
                session.finish()
                session.expect_file(original, mtime_ns=mtime)
            print(f"PASS: contextual header Help for {name} at {width}x{height}")


FIXTURE_PLACEHOLDER = "<fixture>"


def redact_directory(text: str, directory: str, *, previous: str = "", following: str = "") -> str:
    """Replace each occurrence of directory with the fixture placeholder.

    Between two equal horizontal border characters the placeholder is padded
    with that character to the path's length. previous and following are the
    output characters just outside text.
    """
    parts: list[str] = []
    start = 0
    while (found := text.find(directory, start)) >= 0:
        end = found + len(directory)
        before = text[found - 1] if found else previous
        after = text[end] if end < len(text) else following
        spare = len(directory) - len(FIXTURE_PLACEHOLDER)
        placeholder = FIXTURE_PLACEHOLDER
        if spare > 0 and before in ("\u2550", "\u2500") and before == after:
            placeholder = before * (spare // 2) + placeholder + before * (spare - spare // 2)
        parts.append(text[start:found])
        parts.append(placeholder)
        start = end
    parts.append(text[start:])
    return "".join(parts)


def sanitized_events(events: list[list], directory: str) -> list[list]:
    """Redact the generated directory even when a read splits the path.

    Keep a possible partial or complete match between output events, so the
    characters on both sides of a path are known. Markers remain in order, and
    terminal input, commands, file bytes, and escape codes are unaffected. The
    recording substitutes ``<fixture>`` for this temporary path. A path
    centered in a frame border keeps the border's width, so the cells that
    follow it on the row stay in place.
    """
    sanitized: list[list] = []
    pending = ""
    previous = ""
    for timestamp, kind, text in events:
        if kind != "o":
            sanitized.append([timestamp, kind, text])
            continue
        pending += text
        keep = 0
        for length in range(1, min(len(pending), len(directory)) + 1):
            if pending.endswith(directory[:length]):
                keep = length
        ready = pending[:-keep] if keep else pending
        pending = pending[-keep:] if keep else ""
        if ready:
            redacted = redact_directory(ready, directory, previous=previous, following=pending[:1])
            sanitized.append([timestamp, "o", redacted])
            previous = ready[-1]
    if pending:
        sanitized.append([events[-1][0], "o", redact_directory(pending, directory, previous=previous)])
    return sanitized


def write_recording(
    path: Path,
    events: list[list],
    *,
    title: str = "hiewbie native editor: F3/F9, paste rejection, Ctrl fallbacks",
    filename: str = FIXTURE_NAME,
) -> None:
    """Write v2 output/marker events without host paths or environment secrets.

    Format: https://docs.asciinema.org/manual/asciicast/v2/
    The header uses a fixed command. Callers use generated display paths or
    sanitize other paths before writing.
    """
    header = {
        "version": 2,
        "width": WIDTH,
        "height": HEIGHT,
        "title": title,
        "command": f"hiewbie -- {filename}",
        "env": {"TERM": "xterm-256color"},
        "idle_time_limit": 1.0,
    }
    if events:
        header["duration"] = events[-1][0]
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(
        mode="w", encoding="utf-8", dir=path.parent, prefix=".pty-recording-", delete=False
    ) as output:
        temporary = Path(output.name)
        try:
            for value in [header, *events]:
                output.write(json.dumps(value, ensure_ascii=False, separators=(",", ":")))
                output.write("\n")
            output.flush()
        except BaseException:
            temporary.unlink(missing_ok=True)
            raise
    try:
        os.replace(temporary, path)
    finally:
        temporary.unlink(missing_ok=True)


def requirement_probes() -> Iterator[tuple[Callable[..., object], dict[str, bool]]]:
    """Share the exact PTY selection with the offline report checker."""
    for scenario in (
        arm_thumb_mode_exchange,
        crypt_transform,
        cursor_modes,
        discard_resize,
        inherited_cursor,
        inherited_private_modes,
        kitty_modifier_help,
        macro_recording,
        malformed_text_raw_edit,
        modifier_help,
        named_command_index,
        names_association,
        names_transfer,
        native_replacement,
        pe_header_commands,
        recovery_copy,
        revision_bound_annotations,
        search_chunk_boundaries,
        settings_profiles,
        terminal_application_keys,
        terminal_key_report,
        unicode_text_lines,
        unix_legacy_escape,
    ):
        yield scenario, {}

    for scenario in (
        analyze_edit_save,
        block_transfer,
        display_base_workflow,
        dos_navigation,
        edit_save,
        elf_structures_edit_save,
        instruction_patch,
        navigation_return,
        string_browser,
        structural_edit,
    ):
        yield scenario, {"record": False}


def requirement_replay(binary: Path, directory: Path) -> None:
    """Run the PTY probes cited by the per-requirement report without recording."""
    for scenario, options in requirement_probes():
        scenario(binary, directory / scenario.__name__, **options)
        print(f"PASS: pty_smoke::{scenario.__name__}", flush=True)


def native_text_hex_qualification(binary: Path, directory: Path) -> None:
    """Replay the native Text, Hex, navigation, file, and search cases from #213."""
    scenarios = (
        backward_text_at_tab,
        hex_pending_digit_at_row_boundary,
        unicode_text_lines,
        utf16_text_lines,
        malformed_text_raw_edit,
        malformed_text_block_export,
        native_encoding_catalog,
        mixed_mapped_navigation,
        executable_navigation_return,
        percentbar_mouse,
        empty_percentbar,
        file_picker,
        file_picker_continuation,
        file_picker_changed_entry,
        saved_edit_undo,
        alert_sound,
        archive_members,
        archive_password,
        file_lifecycle,
        stored_file_paths,
        history_alternate_and_file_information,
        file_history,
        search_chunk_boundaries,
        encoded_text_search,
        text_search_from_last_page,
        reverse_and_other_search,
    )
    for scenario in scenarios:
        scenario(binary, directory / scenario.__name__)
        print(f"PASS: {scenario.__name__}", flush=True)


def shard(value: str) -> tuple[int, int]:
    index, total = (int(part) for part in value.split("/"))
    if not 0 <= index < total:
        raise ValueError(value)
    return index, total


def keep_shard(namespace: dict, index: int, total: int) -> None:
    """Run only one of `total` parts of the scenarios that `main` starts.

    A scenario is a function with `binary` as its first parameter. `main`
    starts them in a fixed order, so the parts together run all of them. One
    that another scenario calls belongs to its caller.
    """
    report = sys.stdout
    # The PASS lines of `main` describe the scenarios of all parts.
    sys.stdout = open(os.devnull, "w", encoding="utf-8")
    started = count()
    inside = False

    def part(scenario: Callable) -> Callable:
        @functools.wraps(scenario)
        def run(*arguments, **options):
            nonlocal inside
            if inside:
                return scenario(*arguments, **options)
            if next(started) % total != index:
                return []
            inside, began = True, time.monotonic()
            try:
                result = scenario(*arguments, **options)
            finally:
                inside = False
            seconds = time.monotonic() - began
            print(f"PASS: {scenario.__name__} in {seconds:.1f} s", file=report, flush=True)
            return result

        return run

    for name, value in list(namespace.items()):
        if inspect.isfunction(value) and next(iter(inspect.signature(value).parameters), "") == "binary":
            namespace[name] = part(value)


def run_shards(binary: Path, total: int) -> int:
    """Run all scenarios in `total` processes of this script."""
    command = [sys.executable, "-u", str(Path(__file__).resolve()), "--binary", str(binary), "--shard"]
    shards: list[subprocess.Popen] = []
    try:
        for index in range(total):
            shards.append(subprocess.Popen([*command, f"{index}/{total}"]))
        codes = [process.wait() for process in shards]
    finally:
        for process in shards:
            if process.poll() is None:
                process.terminate()
    for index, code in enumerate(codes):
        if code != 0:
            print(f"PTY shard {index}/{total} failed with exit code {code}", file=sys.stderr)
    return int(any(codes))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--jobs", type=int, default=1, help="run the default scenarios in this many processes")
    parser.add_argument("--shard", type=shard, metavar="INDEX/COUNT", help="run one part of the default scenarios")
    parser.add_argument("--legacy-header-help-fixtures", type=Path, help="only replay NE, LE/LX, and NetWare Help with fixtures from legacy_header_help.rs")
    parser.add_argument("--legacy-header-edit-fixtures", type=Path, help="only replay structured DOS and NetWare edits with fixtures from legacy_header_edits.rs")
    parser.add_argument("--only-requirements", action="store_true", help="replay the PTY probes in the requirement report")
    parser.add_argument("--only-replacement", action="store_true", help="run the native replacement scenario only")
    parser.add_argument("--only-multi-file-search", action="store_true", help="run the file-set search scenario only")
    parser.add_argument("--only-name-transfer", action="store_true", help="run only the native HIEW Names transfer scenario")
    parser.add_argument("--only-annotations", action="store_true", help="run revision-bound annotation scenarios only")
    parser.add_argument("--only-nes-cartridge", action="store_true", help="run only NES bank, Code, tile, asset and publication scenarios")
    parser.add_argument("--only-avr", action="store_true", help="run only the AVR jump, assembly, undo and save scenario")
    parser.add_argument("--binary", type=Path, required=True, help="built native hiewbie executable")
    parser.add_argument(
        "--high-offset-transfers", action="store_true",
        help="only run successful sparse block transfers above 4 GiB using a release binary",
    )
    parser.add_argument(
        "--only-elf-metadata-cancel",
        action="store_true",
        help="only cancel and repeat long ELF inspections and browse compressed ELF metadata",
    )
    parser.add_argument(
        "--only-universal-signature",
        action="store_true",
        help="only run universal Mach-O all-member signature review and exact save/reopen",
    )
    parser.add_argument("--only-native-encodings", action="store_true",
                        help="only run encoding selection, checked edits, and decoder indexing")
    parser.add_argument(
        "--only-native-text-hex", action="store_true",
        help="run the Text, Hex, navigation, Files, and Search acceptance cases from #213",
    )
    parser.add_argument("--record-native-encodings", type=Path, help="record native catalog filtering, preview, UTF-32 selection and reversible editing")
    parser.add_argument("--record", type=Path, help="write a successful asciicast v2 recording")
    parser.add_argument("--record-pe-goto", type=Path, help="record PE section-local and absolute goto")
    parser.add_argument("--record-structural", type=Path, help="record insert, truncate, block deletion, discard, and save")
    parser.add_argument("--record-integers", type=Path, help="record bit and typed integer editing with exact saves")
    parser.add_argument("--record-analysis", type=Path, help="record PE headers, Code, branch/return, virtual goto, and byte save")
    parser.add_argument("--record-symbols", type=Path, help="record import/export target and metadata navigation with exact byte saves")
    parser.add_argument("--record-ne", type=Path, help="record NE header, segments, entry, and an exact byte save")
    parser.add_argument("--record-netware", type=Path, help="record NetWare entry, exit, near branch, and a data-byte save")
    parser.add_argument("--record-dos", type=Path, help="record DOS entry, relocation, and overlay navigation")
    parser.add_argument("--record-structures", type=Path, help="record TE entry, structure target/record navigation and exact byte saves")
    parser.add_argument("--record-elf", type=Path, help="record ELF relocation, symbol and raw-record navigation with exact saves")
    parser.add_argument(
        "--record-elf-metadata-cancel",
        type=Path,
        help="record the cancellation and the repeat of a long first ELF inspection",
    )
    parser.add_argument("--record-pe-directories", type=Path, help="record PE resource and certificate navigation and exact save")
    parser.add_argument("--record-search", type=Path, help="record the two-field search, the repeat after a canceled direction, and exact byte save")
    parser.add_argument("--record-block-fill", type=Path, help="record marked block fill, nested assembly, and save")
    parser.add_argument("--record-block-transfer", type=Path, help="record overlapping copy, cancellation, undo, redo, and save")
    parser.add_argument("--record-block", type=Path, help="record reverse selection, scoped search, and raw block export")
    parser.add_argument("--record-decode", type=Path, help="record automatic x86 and branch navigation")
    parser.add_argument("--record-jump-table", type=Path, help="record custom Decode branch labels and return")
    parser.add_argument("--record-navigation-return", type=Path, help="record Backspace after Goto and Search")
    parser.add_argument("--record-bookmarks", type=Path, help="record per-mode screen bookmark selection and restoration")
    parser.add_argument("--record-history", type=Path, help="record file arguments and history restoration")
    parser.add_argument("--record-files", type=Path, help="record startup Files, filtering, selection, F9 cancellation, and save")
    parser.add_argument("--record-screen", type=Path, help="record screen export before resize, cancel, and replacement")
    parser.add_argument("--record-patches", type=Path, help="record patch review, cancel, export, independent replay, and separate save")
    parser.add_argument(
        "--record-universal-signature",
        type=Path,
        help="record all-member universal Mach-O signature review and exact save/reopen",
    )
    parser.add_argument("--record-cursor", type=Path, help="record native editing and search focus, Help, and mode selection")
    parser.add_argument("--record-calculator", type=Path, help="record calculator focus, evaluation, errors, and return to Hex editing")
    parser.add_argument("--record-assembly", type=Path, help="record the assembler, encoding choice, undo, and save")
    parser.add_argument("--record-display-base", type=Path, help="record Base and displayed Goto")
    parser.add_argument("--record-strings", type=Path, help="record string collection, filtering, and byte navigation")
    parser.add_argument("--record-strings-mouse", type=Path, help="record Strings mouse navigation and modal cancellation")
    options = parser.parse_args()
    if os.name != "posix":
        parser.error("Unix PTYs are required; Windows ConPTY needs a separate harness")
    binary = options.binary.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        parser.error(f"binary is missing or not executable: {binary}")
    if options.jobs != 1 or options.shard is not None:
        others = {name for name, value in vars(options).items() if value} - {"binary", "jobs", "shard"}
        if others or options.jobs < 1 or (options.jobs > 1 and options.shard is not None):
            parser.error("--jobs and --shard split the default scenarios and take no other selection")
        if options.shard is None:
            return run_shards(binary, options.jobs)
        keep_shard(globals(), *options.shard)
    try:
        # These Unix targets provide /tmp. Keeping the generated path short also
        # keeps the Unicode basename visible in the initial 80-column frame.
        with tempfile.TemporaryDirectory(prefix="hiewbie-pty-", dir="/tmp") as temporary:
            root = Path(temporary)
            # Keep installed extensions out of the F11 catalog used by key-map tests.
            os.environ["XDG_CONFIG_HOME"] = str(root / "config")
            # Even a killed editor must leave its draft inside the fixture tree.
            os.environ["XDG_STATE_HOME"] = str(root / "state")
            if options.legacy_header_help_fixtures is not None:
                legacy_header_help(binary, root / "legacy-header-help", options.legacy_header_help_fixtures)
                return 0
            if options.legacy_header_edit_fixtures is not None:
                legacy_header_edits(binary, root / "legacy-header-edits", options.legacy_header_edit_fixtures)
                return 0
            if options.only_replacement:
                native_replacement(binary, root / "replacement")
                print("PASS: Ctrl-F3 and file-set replacement, exclusions, cancel, exact bytes, backups and read-only")
                return 0
            if options.only_multi_file_search:
                multi_file_search(binary, root / "multi-file-search")
                print("PASS: file-set review, exact hit visit, stale error, edit preservation, and cancellation")
                return 0
            if options.only_name_transfer:
                names_transfer(binary, root / "name-transfer")
                names_association(binary, root / "name-association")
                print("PASS: Names path prompts, F10 and F11 binary Names, F12 import report, exact NAMET and COFF export, sidecar reopen, the Names file or linker map beside the document, and the stored Names file path")
                return 0
            if options.only_annotations:
                revision_bound_annotations(binary, root / "annotations")
                print("PASS: revision-bound annotations, bookmarks, stale reconciliation, and raw fallback")
                return 0
            if options.only_nes_cartridge:
                nes_cartridge(binary, root / "nes-cartridge")
                print("PASS: NES banks, Code branches, tiles, pointer targets, exact saves and read-only refusal")
                return 0
            if options.only_avr:
                avr_flash(binary, root / "avr")
                print("PASS: AVR vectors, jumps, reviewed assembly, undo, redo and exact save")
                return 0
            if options.high_offset_transfers:
                save_high_offset_block_transfers(binary, root / "block-transfer-high-offset")
                import resource
                peak = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
                peak_bytes = peak if sys.platform == "darwin" else peak * 1024
                print(f"Peak resident memory across the editor and its PTY supervisor: {peak_bytes} bytes")
                return 0
            if options.only_requirements:
                requirement_replay(binary, root)
                return 0
            if options.only_native_text_hex:
                native_text_hex_qualification(binary, root)
                return 0
            if options.only_native_encodings:
                native_events = native_encoding_catalog(binary, root / "native-encodings", record=options.record_native_encodings is not None)
                print("PASS: native catalog filtering, preview/cancel, UTF-32 source offsets and unchanged bytes/mtime")
                statistical_text_detection(binary, root / "statistical-text-detection")
                print("PASS: native Auto and marked binary range detection preserve the source bytes and mtime")
                iso_text_patch(binary, root / "iso-text-patch")
                distant_iso_patch_cancel(binary, root / "distant-iso-patch")
                print("PASS: native ISO-2022-JP replacement, insertion, deletion and high-offset cancellation")
                progressive_text_index(binary, root / "progressive-text-index")
                print("PASS: native Text Goto indexed in the background, canceled to Hex, and resumed with unchanged bytes/mtime")
                stateful_text_search(binary, root / "stateful-text-search")
                print("PASS: native ISO-2022-JP Text search repeated across designations at exact source offsets")
                if options.record_native_encodings is not None:
                    write_recording(options.record_native_encodings, native_events, title="hiewbie native encodings: preview, UTF-32 and discard", filename="native-encodings.bin")
                return 0
            if options.only_universal_signature:
                universal_signature_events = universal_signature_review(
                    binary,
                    root / "universal-signature",
                    record=options.record_universal_signature is not None,
                )
                print("PASS: universal Mach-O all-member signature review and exact save/reopen")
                if options.record_universal_signature is not None:
                    write_recording(
                        options.record_universal_signature,
                        universal_signature_events,
                        title="hiewbie universal Mach-O signature review: all affected members",
                        filename="signed-fat.macho",
                    )
                    print(f"Universal signature recording: {options.record_universal_signature}")
                return 0
            if options.only_elf_metadata_cancel:
                elf_metadata_events = cancellable_elf_metadata(
                    binary,
                    root / "elf-metadata-cancel",
                    record=options.record_elf_metadata_cancel is not None,
                )
                print("PASS: first ELF inspection and symbol inspection canceled and repeated, and compressed ELF as in headless inspection")
                if options.record_elf_metadata_cancel is not None:
                    write_recording(
                        options.record_elf_metadata_cancel,
                        elf_metadata_events,
                        title="hiewbie ELF: cancel the first inspection in its window and repeat it",
                        filename="large-section-table.elf",
                    )
                    print(f"ELF metadata cancellation recording: {options.record_elf_metadata_cancel}")
                return 0
            events = edit_save(binary, root / "save", record=options.record is not None)
            print("PASS: F4 mode menu, F3/Backspace restore, F9 save, Ctrl fallbacks, paste rejection")
            quit_with_saved_timestamp(binary, root / "quit-timestamp")
            print("PASS: Esc restores opening mtime and F10 keeps save mtime")
            modifier_help(binary, root / "modifier-help")
            named_command_index(binary, root / "named-command-index")
            macro_recording(binary, root / "macro-recording")
            macro_over_the_file(binary, root / "macro-over-the-file")
            patch_round_trip(binary, root / "patch-round-trip")
            compare_files(binary, root / "compare-files")
            patch_groups(binary, root / "patch-groups")
            print("PASS: macro recording, startup precedence and error exit, and exact headless and terminal replay")
            print("PASS: native command catalog validates arguments and saves exact editor bytes")
            print("PASS: legacy PTY modifier layers, command activation, and license information")
            kitty_modifier_help(binary, root / "kitty-modifiers")
            kitty_modal_modifiers(binary, root / "kitty-modal-modifiers")
            print("PASS: Ctrl and Shift in five dialogs, release, focus, Help, one save and next shell command")
            kitty_files_history_layers(binary, root / "kitty-files-history-layers")
            print("PASS: held Ctrl, Alt and Shift show HIEW's Files and History layers and run their commands")
            print("PASS: Kitty PTY modifier edges, license, focus reset, and protocol restoration")
            overwrite_nibbles(binary, root / "overwrite-nibbles")
            xor_edit_patterns(binary, root / "xor-edit-patterns")
            print("PASS: Hex and Decode stage and save exact XOR bytes and retain the accepted pattern")
            page_during_edit(binary, root / "edit-pages")
            hex_eof_append_and_reedit(binary, root / "hex-eof-append")
            hex_backspace_pending_digit(binary, root / "backspace-nibble")
            hex_pending_digit_at_row_boundary(binary, root / "hex-row-nibble")
            hex_translation_tables(binary, root / "hex-translation-tables")
            utf8_edit_across_hex_rows(binary, root / "hex-utf8-rows")
            print("PASS: Hex Alt+F8, UTF-8 cells, XLT cancellation and exact translated save")
            print("PASS: pending Hex digit across a row, Help, source restore, and a refused save")
            search_single_digit(binary, root / "search-digit")
            print("PASS: individual nibble saves, EOF append and re-edit, Backspace restore, and a single Hex Search digit")
            tab_assembly(binary, root / "tab-assembly")
            print("PASS: Decode Tab loads, replaces, and saves an instruction")
            decode_cancel_origin(binary, root / "decode-cancel-origin")
            decode_header_nop(binary, root / "decode-header-nop")
            print("PASS: Decode NOP retains the cursor and format until discard or save")
            if sys.platform == "darwin":
                macos_command_arrows(binary, root / "macos-command-arrows")
                print("PASS: macOS Cmd+Up/Down navigation on a legacy VT")
            terminal_key_report(binary, root / "key-report")
            terminal_application_keys(binary, root / "application-keys")
            print("PASS: key report on Kitty and silent legacy VT, privacy, and terminal restoration")
            legacy_function_key_layers(binary, root / "function-key-layers")
            print("PASS: legacy VT decodes all 48 plain, Shift, Alt and Ctrl function keys")
            unix_legacy_escape(binary, root / "legacy-escape")
            print("PASS: legacy Escape, consecutive cancellations, and an immediate function key")
            kitty_modified_dialog_escape(binary, root / "kitty-dialog-escape")
            print("PASS: enhanced Escape chords preserve editor dialogs, drafts, and caret")
            unix_job_control(binary, root / "job-control")
            print("PASS: Unix suspension, resized resume with pending Hex edit, and signal exit")
            configured_mtime_on_close(binary, root / "timestamp-setting")
            print("PASS: RestoreMtime On and Off preserve exact bytes and choose the Escape timestamp policy")
            structural_events = structural_edit(binary, root / "structural", record=options.record_structural is not None)
            print("PASS: explicit insert mode, truncation confirmation, block deletion/discard, and exact EOF append")
            structural_confirmation_matrix(binary, root / "structural-matrix")
            structural_restore(binary, root / "structural-restore")
            print("PASS: F3/Backspace distinguish a pending insertion from a saved source byte")
            cancel_staged_save(binary, root / "save-cancel")
            recover_interrupted_save(binary, root / "interrupted-save")
            recovery_copy(binary, root / "save-copy")
            linked_save_copy(binary, root / "save-links")
            integer_cursor_replay(binary, root / "integer-cursors")
            decode_digit_boundaries(binary, root / "decode-digits")
            held_page_key(binary, root / "held-page-key")
            integer_events = integer_edit(binary, root / "integers", record=options.record_integers is not None)
            print("PASS: bit and typed integer edits, nested Help, rejection, undo/redo, and exact saves")
            multi_file_search(binary, root / "multi-file-search")
            native_replacement(binary, root / "replacement")
            names_transfer(binary, root / "name-transfer")
            names_association(binary, root / "name-association")
            search_events = search_repeat(binary, root / "search", record=options.record_search is not None)
            print("PASS: backward Shift+F7 resumes from the last match after movement and Goto")
            search_masks(binary, root / "search-masks")
            print("PASS: Hex wildcard entry and repeat find the expected byte for an explicit save")
            search_chunk_boundaries(binary, root / "search-chunk-boundaries")
            print("PASS: masked Hex and even/odd Unicode searches retain matches across reads")
            text_search_placement(binary, root / "text-search-placement")
            print("PASS: Text search keeps visible context and centers offscreen results")
            text_search_from_last_page(binary, root / "text-search-last-page")
            print("PASS: Text search keeps its exact continuation across Goto, scrolling, draft cancellation, and boundary resets")
            search_assembly_workflow(binary, root / "search-assembly")
            print("PASS: Search assembler appends to Hex and finds the assembled instruction range")
            instruction_mask_search(binary, root / "instruction-masks")
            print("PASS: Decode instruction masks, variable-width repeat, and canceled prefill preserve the file")
            semantic_instruction_search(binary, root / "semantic-search")
            print("PASS: relative instruction sequence, repeat, cancellation, and history in a native PTY")
            decode_opcode_column(binary, root / "decode-opcode-column")
            print("PASS: Decode opcode columns cycle and editing restores the full byte row")
            decode_import_names(binary, root / "decode-import-names")
            symbol_mask_prompts(binary, root / "symbol-mask-prompts")
            print("PASS: PE symbol mask Help, accepted history, and bounded paste preserve drafts and source bytes")
            print("PASS: Alt+F11 toggles checked PE import labels and preserves the Decode viewport")
            held_shift_search(binary, root / "held-shift-search")
            print("PASS: Shift flags and standalone Shift edges each repeat the exact search")
            encoded_text_search(binary, root / "encoded-search")
            print("PASS: UTF-16 source encoding, odd alignment, field conversion, and retained repeat")
            reverse_and_other_search(binary, root / "search-direction-other")
            search_miss_boundary(binary, root / "search-miss-boundary")
            print("PASS: Alt+F7 reverses pattern repeat and Ctrl+F7 preserves its continuation")
            print("PASS: a search miss shows its boundary and dismisses without moving the viewport")
            different_byte_endpoints(binary, root / "other-endpoints")
            print("PASS: Other centers the final byte forward and retains the cursor backward")
            other_zero_miss(binary, root / "other-zero-miss")
            print("PASS: Other shows logical EOF for a zero-byte miss and keeps the editor open")
            block_transfer_events = block_transfer(binary, root / "block-transfer", record=options.record_block_transfer is not None)
            print("PASS: block overwrite copy, reverse insertion move, cancellation, undo/redo, and exact saves")
            decode_block_transfers(binary, root / "decode-block-transfer")
            print("PASS: Decode copy and move, nested Help, cancellation and no-op at two sizes")
            cancel_large_block_edits(binary, root / "block-edit-cancel")
            block_import(binary, root / "block-import")
            block_xor(binary, root / "block-xor")
            previous_block_and_print(binary, root / "previous-block-and-print")
            print("PASS: block import review, insert and overwrite, undo/redo, cancellation, and exact saves")
            block_events = block_workflow(binary, root / "block", record=options.record_block is not None)
            print("PASS: reverse block, range-limited search, cancel, exact export and append")
            mouse_block_marking(binary, root / "mouse-block-marking")
            print("PASS: mouse block marking, reversed range, and click reset after resize")
            extensions(binary, root / "extensions")
            print("PASS: F11/Ctrl+N extension discovery, local manifest, undo/redo, and exact save")
            key_map(binary, root / "key-map")
            print("PASS: a key map types Russian text until it is turned off")
            wasm_analysis(binary, root / "wasm-analysis")
            print("PASS: Wasm analysis extension, findings, jump, worker cancellation, extension directory rescan, and edit consent")
            fill_events = block_fill(binary, root / "block-fill", record=options.record_block_fill is not None)
            print("PASS: marked block fill, nested assembly, cancel, and exact save")
            crypt_transform(binary, root / "crypt")
            crypt_goerr(binary, root / "crypt-goerr")
            print("PASS: Crypt settings, preview, cancellation, transactional save, reopen, and read-only export")
            screen_events = screen_export(binary, root / "screen", record=options.record_screen is not None)
            print("PASS: exact HIEW body and full UTF-8 export, modal capture, cancellation, and confirmed replacement")
            screen_export_nested_caret(binary, root / "screen-nested-caret")
            clipboard(binary, root / "clipboard")
            hex_paste(binary, root)
            extension_requests(binary, root / "extension-requests")
            print("PASS: an extension sends a request only after consent, and Escape leaves a silent server")
            extension_programs(binary, root / "extension-programs")
            print("PASS: an extension runs a program only after consent, and Escape ends the program")
            extension_commands(binary, root / "extension-commands")
            extension_key_value(binary, root / "extension-key-value")
            extension_row_effects(binary, root / "extension-row-effects")
            print("PASS: rows of an extension open commands of the editor after the view closes")
            print("PASS: screen export Help hides the lower caret and restores the destination")
            screen_export_edit_state(binary, root / "screen-edit-state")
            print("PASS: screen export preserves a pending Hex edit and refuses read-only, aliased, or replaced destinations")
            prompt_fields(binary, root / "prompt-fields")
            numeric_prompt_help(binary, root / "numeric-prompt-help")
            print("PASS: native numeric prompts retain drafts and pending edits through legacy Help")
            print("PASS: Goto, Search, Calculator and mask fields protect histories and pasted data")
            search_overwrite_and_help(binary, root / "search-overwrite")
            print("PASS: Search overwrites the active query byte and restores its draft and caret after Help")
            patch_events = patch_review_export(binary, root / "patches", record=options.record_patches is not None)
            print("PASS: patch review, pending nibble, cancellation, independent byte/structural replay, and separate save")
            universal_signature_events = universal_signature_review(
                binary,
                root / "universal-signature",
                record=options.record_universal_signature is not None,
            )
            print("PASS: universal Mach-O all-member signature review and exact save/reopen")
            unicode_text_lines(binary, root / "unicode-text")
            backward_text_at_tab(binary, root / "backward-text-at-tab")
            print("PASS: backward Text offsets, tabbed rows, and PercentBar at both viewport sizes")
            utf16_text_lines(binary, root / "utf16-text")
            print("PASS: UTF-16LE/BE Text, BOM, surrogate pair, row movement, and unchanged files")
            encoded_text_edit(binary, root / "encoded-text-edit")
            print("PASS: native Text replaces and inserts characters with exact save and discard")
            malformed_text_raw_edit(binary, root / "malformed-text-raw-edit")
            print("PASS: native Text repairs malformed UTF-8 and UTF-16 through raw digit input")
            native_events = native_encoding_catalog(binary, root / "native-encodings", record=options.record_native_encodings is not None)
            print("PASS: native encoding catalog preview, UTF-32 selection and unchanged source bytes/mtime")
            statistical_text_detection(binary, root / "statistical-text-detection")
            print("PASS: native Auto and marked binary range detection preserve the source bytes and mtime")
            iso_text_patch(binary, root / "iso-text-patch")
            distant_iso_patch_cancel(binary, root / "distant-iso-patch")
            print("PASS: native ISO-2022-JP replacement, insertion, deletion and high-offset cancellation")
            text_translation_table(binary, root / "text-translation-table")
            text_repeat_after_xlt(binary, root / "text-xlt-repeat")
            print("PASS: XLT display, search and repeat, exact translated export, and unchanged source file")
            text_code_page(binary, root / "text-code-page")
            print("PASS: Text CodePg staging, invalid input, exact UTF-16 offset, and unchanged file")
            tall_text_viewport(binary, root / "tall-text-viewport")
            print("PASS: UTF-8 Text with CR/LF, CR, and LF preserves bytes and timestamps")
            native_mouse(binary, root / "mouse")
            print("PASS: mouse navigation, low-digit edit, modal isolation, capture cleanup, and Mouse = Off")
            percentbar_mouse(binary, root / "percentbar")
            empty_percentbar(binary, root / "percentbar-empty")
            print("PASS: PercentBar jump, exact return, resized geometry, and empty Hex/Text frames")
            cursor_events = native_cursor(binary, root / "cursor", record=options.record_cursor is not None)
            inherited_cursor(binary, root / "inherited-cursor")
            cursor_modes(binary, root / "cursor-modes")
            print("PASS: native edit/search carets, their shapes and inherited or default cursor restoration")
            inherited_private_modes(binary, root / "inherited-private-modes")
            print("PASS: Unix suspend, resume and exit preserve inherited VT modes")
            hex_eof_cursor(binary, root / "hex-eof")
            print("PASS: Hex EOF caret, bounds, source restore, edit return, and exact save")
            calculator_events = calculator(binary, root / "calculator", record=options.record_calculator is not None)
            print("PASS: calculator wrapping/checked/endian evaluation, Help, diagnostics, and pending Hex input")
            assembly_events = instruction_patch(binary, root / "assembly", record=options.record_assembly is not None)
            aarch64_instruction_patch(binary, root / "arm-assembly")
            longer_instruction(binary, root / "longer-instruction")
            print("PASS: x86 instruction selection, cancel, undo/redo, save/reopen, a longer instruction after a "
                  "question, and mapped AArch64 patch review")
            display_base_events = display_base_workflow(binary, root / "display-base", record=options.record_display_base is not None)
            print("PASS: Ctrl+F5 Base, anchored reset, displayed Goto, and unchanged file bytes and mtime")
            strings_events = string_browser(binary, root / "strings", record=options.record_strings is not None)
            print("PASS: Alt+F6 string collection, filter, exact navigation, return, and readonly source")
            strings_store(binary, root / "strings-store")
            print("PASS: F10 Strings Store exact bytes, display toggle, cancellation, and source protection")
            strings_mouse_events = strings_mouse(binary, root / "strings-mouse", record=options.record_strings_mouse is not None)
            print("PASS: Strings mouse selection, Type, nested Help/history, resize, and exact byte navigation")
            encoded_text_strings(binary, root / "encoded-strings")
            print("PASS: Strings inherits Text encoding and absolute alignment with exact source navigation")
            encoded_block_export(binary, root / "encoded-block-export")
            print("PASS: explicit UTF-8 block export from Text preserves the exact source bytes")
            binary_block_output_rows(binary, root / "binary-block-output")
            oem_block_export(binary, root / "oem-block-export")
            print("PASS: OEM block export from an odd offset preserves the source and unrelated output bytes")
            malformed_text_block_export(binary, root / "malformed-text-block-export")
            print("PASS: raw Text export preserves malformed UTF-8 and UTF-16, NULs, and source timestamps")
            cancel_sparse_scans(binary, root / "scan-cancel")
            discard_resize(binary, root / "discard")
            pending_edits_after_kill(binary, root / "pending-edits")
            wide_hex_rows(binary, root / "wide-hex")
            later_hex_keys(binary, root / "later-hex")
            print("PASS: narrow and wide resize, Hex row settings, byte save and discard at 80x25")
            read_only(binary, root / "readonly")
            print("PASS: read-only edit/save refusal preserves bytes and mtime")
            file_list_mouse(binary, root / "file-list-mouse")
            print("PASS: startup Files, History, and arguments accept real PTY click sequences")
            modal_mouse(binary, root / "modal-mouse")
            print("PASS: pointer mode selection, title cancellation, and Search caret restoration")
            if options.record_files is None:
                file_events = file_picker(binary, root / "files", record=False)
            else:
                with file_recording_workspace(Path("/tmp")) as demo:
                    file_events = file_picker(binary, demo / "files", record=True)
            print("PASS: startup and F9 file picker, directory and mask, cancel, exact save to selected file")
            startup_modes(binary, root / "startup-modes")
            print("PASS: default Text, explicit startup positions, Hex viewport, and argument activation")
            settings_profiles(binary, root / "settings-profiles")
            later_ini_profiles(binary, root / "later-ini")
            print("PASS: profile precedence, aliases, palette outcomes, saved state, and typeahead")
            file_picker_continuation(binary, root / "files-continuation")
            print("PASS: Files continues a mask beyond 16,384 entries and retains the selected batch")
            file_picker_changed_entry(binary, root / "files-changed-entry")
            print("PASS: Files retains the active document after a missing path and opens a replacement on retry")
            saved_edit_undo(binary, root / "saved-edit-undo")
            alert_sound(binary, root / "alert-sound")
            archive_members(binary, root / "archive-members")
            archive_password(binary, root / "archive-password")
            print("PASS: archive members open from Files, nested and encrypted, and an edit is saved as a new file")
            unicode_file_visits(binary, root / "unicode-visits")
            print("PASS: supplementary characters in startup, Files and History retain distinct offsets")
            if options.record_history is None:
                history_events = file_history(binary, root / "history", record=False)
            else:
                with file_recording_workspace(Path("/tmp")) as demo:
                    history_events = file_history(binary, demo / "history", record=True)
            print("PASS: command-line selection, history cycling, exact offset and mode restoration")
            bounded_file_visits(binary, root / "bounded-visits")
            print("PASS: file switches and nested encoding dialogs under a 32-descriptor limit")
            file_lifecycle(binary, root / "file-lifecycle")
            print("PASS: file reread, replacement reload, dirty guard, and retaining the last visit")
            stored_file_paths(binary, root / "stored-file-paths")
            print("PASS: native Files root chooser, stored directories, cancellation, and process-local slots")
            history_alternate_and_file_information(binary, root / "history-alternate-info")
            print("PASS: file information, alternate History paths, and recovery after a failed open")
            file_panel_commands(binary, root / "file-panel-commands")
            start_options_in_files(binary, root / "start-options-in-files")
            print("PASS: ordinary keys run Files and History Help commands")
            if options.record_bookmarks is None:
                bookmark_events = screen_bookmarks(binary, root / "bookmarks", record=False)
            else:
                with file_recording_workspace(Path("/tmp")) as demo:
                    bookmark_events = screen_bookmarks(binary, demo / "bookmarks", record=True)
            print("PASS: per-view screen bookmarks, exact Hex offset, unchanged bytes and timestamp")
            revision_bound_annotations(binary, root / "annotations")
            print("PASS: revision-bound annotations, bookmarks, stale reconciliation, and raw fallback")
            return_events = navigation_return(
                binary, root / "return", record=options.record_navigation_return is not None
            )
            print("PASS: Backspace cycles Goto origins and Search hits across modes without writes")
            reference_navigation_return(binary, root / "reference-return")
            print("PASS: Decode reference keys and catalog, hit cycling, and Hex viewport return preserve bytes and mtime")
            executable_navigation_return(binary, root / "executable-return")
            print("PASS: ELF symbol and entry returns and Mach-O member resets preserve source bytes and mtime")
            if options.record_decode is None:
                decode_events = decode_x86(binary, root / "decode", record=False)
            else:
                with file_recording_workspace(Path("/tmp")) as demo:
                    decode_events = decode_x86(binary, demo / "decode", record=True)
            print("PASS: automatic x86 Decode, lettered branches, return, and bitness")
            decode_eof_context(binary, root / "decode-eof-context")
            print("PASS: Decode final page, centered Goto and Other, and exact viewport return")
            jump_table_events = jump_table_navigation(binary, root / "jump-table", record=options.record_jump_table is not None)
            invalid_jump_table_navigation(binary, root / "invalid-jump-table")
            mixed_mapped_navigation(binary, root / "mixed-mapped-navigation")
            print("PASS: default, custom, and invalid JumpTable configuration, follow, return, and file switching")
            pe_goto_events = pe_section_goto(binary, root / "pe-goto", record=options.record_pe_goto is not None)
            pe_alignment_goto(binary, root / "pe-alignment-goto")
            print("PASS: checked PE section-local goto, raw and mapped destinations, zero-fill and header rejection")
            analysis_events = analyze_edit_save(binary, root / "analysis", record=options.record_analysis is not None)
            print("PASS: PE headers/entry, Code, branch/return, virtual goto, exact byte save")
            pe_header_commands(binary, root / "pe-header-commands")
            pe_exception_and_raw_import_tables(binary, root / "pe-exception-raw-import")
            print("PASS: PE header, metadata, and COFF auxiliary Help preserve selection and checked navigation")
            symbol_events = symbols_edit_save(binary, root / "symbols", record=options.record_symbols is not None)
            print("PASS: import slot, export target, unresolved forwarder, metadata record, exact byte saves")
            pe_events = pe_directory_edit(binary, root / "pe-directories", record=options.record_pe_directories is not None)
            print("PASS: PE resource and certificate navigation, exact payload edit, and untouched overlay")
            pe_checksum_repair(binary, root / "pe-checksum")
            print("PASS: PE checksum preview, cancellation, exact staged save, and terminal restoration")
            cancel_sparse_pe_checksum(binary, root / "pe-checksum-cancel")
            dos_events = dos_navigation(binary, root / "dos", record=options.record_dos is not None)
            print("PASS: DOS load/overlay navigation, x86-16 entry/branch, and exact relocation word save")
            claiming_plugins(binary, root / "claiming-plugins")
            print("PASS: an installed plugin shows its map and code on the first screen of a cartridge")
            rebuilt_hem_modules(binary, root / "rebuilt-hem-modules")
            live_session(binary, root / "live-session")
            python_plugins(binary, root / "python-plugins")
            z80_program(binary, root / "z80-program")
            print("PASS: Z80 and 8080 rows of a raw program at its base, the jump, return and a target outside the file")
            mcs51_program(binary, root / "mcs51-program")
            print("PASS: 8051 and 8052 rows of a raw image at its base, the jump, return and a target outside the file")
            nes_cartridge(binary, root / "nes-cartridge")
            print("PASS: NES header, bank selection, Code branches, CHR, pointer and exact asset saves")
            avr_flash(binary, root / "avr")
            print("PASS: AVR vectors, jumps, reviewed assembly, undo, redo and exact save")
            dos_far_navigation(binary, root / "dos-far")
            print("PASS: DOS relocation-backed far jump, near jump in the new segment, and return")
            dos_far_slot_navigation(binary, root / "dos-far-slot")
            print("PASS: DOS far pointer slot, final destination, and exact viewport return")
            thumb_it_decode(binary, root / "thumb-it")
            print("PASS: Thumb IT conditions, mixed instruction widths, and unknown-context reporting")
            arm_thumb_mode_exchange(binary, root / "arm-thumb-exchange")
            print("PASS: ARM to Thumb exchange anchors the destination viewport and restores the origin")
            x87_cpu_profile(binary, root / "x87-cpu")
            print("PASS: x87 CPU notes, reserved fallback, navigation and unchanged bytes")
            arm_core_profile(binary, root / "arm-core-cpu")
            print("PASS: Arm core CPU notes follow the selected core and keep the bytes")
            arm_revision_profile(binary, root / "arm-revision")
            print("PASS: Decode selects ARMv6 or ARMv6T2 and displays its active revision")
            arm_assembly(binary, root / "arm-text-assembly")
            print("PASS: Thumb assembly follows the IT block, pads with a 16-bit NOP, and saves exact bytes")
            ne_events = ne_navigation(binary, root / "ne", record=options.record_ne is not None)
            print("PASS: NE header/segment records, x86-16 entry/branch, dotted address, and exact byte save")
            ne_ordinal_names(binary, root / "ne-ordinals")
            print("PASS: NE external ordinal labels, recovery from a malformed table, and autoload")
            netware_events = netware_navigation(binary, root / "netware", record=options.record_netware is not None)
            print("PASS: NetWare LAN entry/exit, x86-32 branch, Ctrl-F10 data, and exact byte save")
            structure_events = structures_edit_save(binary, root / "structures", record=options.record_structures is not None)
            print("PASS: TE entry/targets/records and fat Mach-O member records with exact byte saves")
            elf_events = elf_structures_edit_save(binary, root / "elf", record=options.record_elf is not None)
            print("PASS: ELF affected bytes, symbol record, unsupported target and exact metadata saves")
            elf_metadata_events = cancellable_elf_metadata(
                binary,
                root / "elf-metadata-cancel",
                record=options.record_elf_metadata_cancel is not None,
            )
            print("PASS: first ELF inspection and symbol inspection canceled and repeated, and compressed ELF as in headless inspection")
        if options.record is not None:
            write_recording(options.record, events)
            print(f"Recording: {options.record}")
        if options.record_pe_goto is not None:
            write_recording(
                options.record_pe_goto,
                pe_goto_events,
                title="hiewbie Goto: file, PE section-local, and absolute addresses",
                filename="pe-goto.exe",
            )
            print(f"PE Goto recording: {options.record_pe_goto}")
        if options.record_analysis is not None:
            write_recording(
                options.record_analysis,
                analysis_events,
                title="hiewbie executable analysis: PE headers, branch/return, byte patch",
                filename="analysis.exe",
            )
            print(f"Analysis recording: {options.record_analysis}")
        if options.record_symbols is not None:
            write_recording(
                options.record_symbols,
                symbol_events,
                title="hiewbie symbols: imports, exports, metadata records, exact byte saves",
                filename="symbols.exe",
            )
            print(f"Symbol recording: {options.record_symbols}")
        if options.record_pe_directories is not None:
            write_recording(
                options.record_pe_directories,
                pe_events,
                title="hiewbie PE directories: file-only certificate and resource payload",
                filename="directories.exe",
            )
            print(f"PE directories recording: {options.record_pe_directories}")
        if options.record_dos is not None:
            write_recording(
                options.record_dos,
                dos_events,
                title="hiewbie DOS MZ entry, relocation, and overlay",
                filename="dos.exe",
            )
            print(f"DOS recording: {options.record_dos}")
        if options.record_ne is not None:
            write_recording(
                options.record_ne,
                ne_events,
                title="hiewbie NE header, segments, entry, and exact byte save",
                filename="segmented.exe",
            )
            print(f"NE recording: {options.record_ne}")
        if options.record_netware is not None:
            write_recording(
                options.record_netware,
                netware_events,
                title="hiewbie NetWare LAN entry, exit, near branch, and data",
                filename="fixture.lan",
            )
            print(f"NetWare recording: {options.record_netware}")
        if options.record_structures is not None:
            write_recording(options.record_structures, structure_events,
                            title="hiewbie format records: TE targets, metadata and exact byte saves",
                            filename="firmware.te")
            print(f"Structure recording: {options.record_structures}")
        if options.record_elf is not None:
            write_recording(options.record_elf, elf_events,
                            title="hiewbie ELF: relocation, symbol and raw record with exact byte saves",
                            filename="relocations.elf")
            print(f"ELF recording: {options.record_elf}")
        if options.record_elf_metadata_cancel is not None:
            write_recording(
                options.record_elf_metadata_cancel,
                elf_metadata_events,
                title="hiewbie ELF: cancel the first inspection in its window and repeat it",
                filename="large-section-table.elf",
            )
            print(f"ELF metadata cancellation recording: {options.record_elf_metadata_cancel}")
        if options.record_search is not None:
            write_recording(
                options.record_search,
                search_events,
                title="hiewbie search: repeat after a canceled direction",
                filename=FIXTURE_NAME,
            )
            print(f"Search recording: {options.record_search}")
        if options.record_structural is not None:
            write_recording(
                options.record_structural,
                structural_events,
                title="hiewbie structural edits: insert, truncate, block delete, and EOF append",
                filename="structural.bin",
            )
            print(f"Structural recording: {options.record_structural}")
        if options.record_integers is not None:
            write_recording(
                options.record_integers,
                integer_events,
                title="hiewbie integer edits: bit toggles, typed values and exact saves",
                filename="integers.bin",
            )
            print(f"Integer editing recording: {options.record_integers}")
        if options.record_block_transfer is not None:
            write_recording(
                options.record_block_transfer,
                block_transfer_events,
                title="hiewbie block copy: overlap, cancel, undo, redo, save",
                filename="copy.bin",
            )
        if options.record_block is not None:
            write_recording(
                options.record_block,
                block_events,
                title="hiewbie blocks: reverse selection, scoped search, export and append",
                filename=FIXTURE_NAME,
            )
            print(f"Block recording: {options.record_block}")
        if options.record_block_fill is not None:
            write_recording(
                options.record_block_fill,
                fill_events,
                title="hiewbie block fill: repeating Hex pattern, nested assembly, and save",
                filename=FIXTURE_NAME,
            )
            print(f"Block fill recording: {options.record_block_fill}")
        if options.record_jump_table is not None:
            write_recording(
                options.record_jump_table,
                jump_table_events,
                title="hiewbie: configured Decode labels and return from HIEW INI",
                filename="branches.bin",
            )
            print(f"JumpTable recording: {options.record_jump_table}")
        if options.record_navigation_return is not None:
            write_recording(
                options.record_navigation_return,
                return_events,
                title="hiewbie navigation: Backspace restores Goto and Search viewports",
                filename="return.bin",
            )
            print(f"Navigation return recording: {options.record_navigation_return}")
        if options.record_decode is not None:
            write_recording(
                options.record_decode,
                decode_events,
                title="hiewbie x86 Decode: automatic raw profile, branch labels, and return",
            )
            print(f"Decode recording: {options.record_decode}")
        if options.record_bookmarks is not None:
            write_recording(
                options.record_bookmarks,
                bookmark_events,
                title="hiewbie screen bookmarks: store and restore independent view slots",
            )
            print(f"Bookmarks recording: {options.record_bookmarks}")
        if options.record_history is not None:
            write_recording(
                options.record_history,
                history_events,
                title="hiewbie file history: arguments, Tab, and restored Hex position",
            )
            print(f"History recording: {options.record_history}")
        if options.record_files is not None:
            write_recording(
                options.record_files,
                file_events,
                title="hiewbie Files: startup, directory navigation, filtering, and a byte save",
            )
            print(f"Files recording: {options.record_files}")
        if options.record_screen is not None:
            write_recording(
                options.record_screen,
                screen_events,
                title="hiewbie screen export: frozen frame, mode chooser, cancel, and replacement",
                filename="screen.bin",
            )
            print(f"Screen recording: {options.record_screen}")
        if options.record_patches is not None:
            write_recording(
                options.record_patches, patch_events,
                title="hiewbie patch review: byte and structural export, independent replay, separate save",
                filename="patch.bin",
            )
            print(f"Patch recording: {options.record_patches}")
        if options.record_native_encodings is not None:
            write_recording(options.record_native_encodings, native_events, title="hiewbie native encodings: preview, UTF-32 and discard", filename="native-encodings.bin")
        if options.record_universal_signature is not None:
            write_recording(
                options.record_universal_signature,
                universal_signature_events,
                title="hiewbie universal Mach-O signature review: all affected members",
                filename="signed-fat.macho",
            )
            print(f"Universal signature recording: {options.record_universal_signature}")
        if options.record_cursor is not None:
            write_recording(
                options.record_cursor,
                cursor_events,
                title="hiewbie native cursor: editing, Search, Help, and mode selection",
            )
            print(f"Cursor recording: {options.record_cursor}")
        if options.record_calculator is not None:
            write_recording(
                options.record_calculator,
                calculator_events,
                title="hiewbie Calculator: wrapping, checked and endian reads, Help, and Hex editing",
                filename=FIXTURE_NAME,
            )
            print(f"Calculator recording: {options.record_calculator}")
        if options.record_assembly is not None:
            write_recording(
                options.record_assembly,
                assembly_events,
                title="hiewbie Decode: instruction choice, undo, and save",
                filename="assembly.exe",
            )
            print(f"Assembly recording: {options.record_assembly}")
        if options.record_display_base is not None:
            write_recording(
                options.record_display_base,
                display_base_events,
                title="hiewbie Base: presentation, anchor, and displayed Goto",
                filename="com-layout.bin",
            )
            print(f"Display base recording: {options.record_display_base}")
        if options.record_strings is not None:
            write_recording(
                options.record_strings,
                strings_events,
                title="hiewbie strings: collection, filter, goto, and return",
                filename="strings.bin",
            )
            print(f"Strings recording: {options.record_strings}")
        if options.record_strings_mouse is not None:
            write_recording(
                options.record_strings_mouse,
                strings_mouse_events,
                title="hiewbie Strings mouse: selection, type, nested dialogs, resize, and exact save",
                filename="strings-mouse.bin",
            )
            print(f"Strings mouse recording: {options.record_strings_mouse}")
        print("PASS: exact termios and alternate-screen/paste/cursor restoration in all sessions")
        return 0
    except (SmokeFailure, OSError, subprocess.SubprocessError) as error:
        print(f"PTY smoke failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    if len(sys.argv) >= 6 and sys.argv[1] == "--pty-supervisor":
        raise SystemExit(supervise_editor(
            int(sys.argv[2]), int(sys.argv[3]), float(sys.argv[4]), sys.argv[5:]
        ))
    raise SystemExit(main())
