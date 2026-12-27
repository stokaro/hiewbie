#!/usr/bin/env python3
"""Run the generated terminal fixture through tmux, loopback SSH, and both."""

import argparse
from collections.abc import Callable
import getpass
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shlex
import socketserver
import subprocess
import tempfile
import threading
import time

import terminal_p0
from pty_smoke import COMMIT_SECONDS, DOWN, ESC, F1, F3, F5, F7, F9, F10, HEIGHT, SHIFT_F7, WIDTH, PtySession
from terminal_screen import TerminalScreen


TRANSPORTS = ("tmux", "ssh", "ssh-to-tmux")
PRIMARY_MARKER = "HIEWBIE TRANSPORT PRIMARY"
EDITOR_EXIT_MARKER = "HIEWBIE EDITOR RESTORED"
REPORT_EXIT_MARKER = "HIEWBIE DIAGNOSTIC RESTORED"
PRIVATE_PASTE = b"transport-paste-must-stay-private"
EXTENDED_SIZES = ((23, 8), (120, 35), (WIDTH, HEIGHT))


def visible_lines(session: PtySession, pane: Path | None, *,
                  size: tuple[int, int] = (WIDTH, HEIGHT), output_start: int = 0) -> list[str]:
    if pane is not None:
        return subprocess.check_output(
            ["tmux", "-S", str(pane), "capture-pane", "-p"], text=True, timeout=3,
        ).splitlines()
    screen = TerminalScreen(*size)
    screen.feed(session.output[output_start:])
    return list(screen.lines())


def wait_for_rows(session: PtySession, pane: Path | None, accepts: Callable[[list[str]], bool],
                  problem: str, *, size: tuple[int, int] = (WIDTH, HEIGHT),
                  output_start: int = 0) -> list[str]:
    """Wait for the frame. tmux can write to its client before the editor draws."""
    deadline = min(session.deadline, time.monotonic() + 5.0)
    while True:
        rows = visible_lines(session, pane, size=size, output_start=output_start)
        if accepts(rows):
            return rows
        if session.poll_editor() is not None:
            session.fail(f"{problem}; the transport closed")
        if time.monotonic() >= deadline:
            screen = "\n".join(rows)
            session.fail(f"{problem}. The screen is:\n{screen}\n")
        session.read_available(0.1)


def wait_for_visible(session: PtySession, pane: Path | None, marker: str, *,
                     absent: str | None = None) -> list[str]:
    condition = f"{marker!r} without {absent!r}" if absent is not None else repr(marker)
    return wait_for_rows(
        session, pane,
        lambda rows: any(marker in row for row in rows)
        and (absent is None or all(absent not in row for row in rows)),
        f"Transport did not display {condition}",
    )


def check_diagnostic(session: PtySession, pane: Path | None, transport: str) -> None:
    session.send(b"diagnostic\r", "Start the key report in the restored inner shell")
    wait_for_visible(session, pane, "Press a test key.")
    wait_for_visible(session, pane, "legacy VT")

    session.send(SHIFT_F7 + b"\x1bpz", "Send Shift+F7, Alt+P, and an ordinary text key")
    session.send(b"\x1b[200~" + PRIVATE_PASTE + b"\x1b[201~", "Send bracketed paste")
    session.send(ESC, "Record a standalone Escape")
    session.send(ESC, "Print the diagnostic into the restored inner shell")
    rows = wait_for_visible(session, pane, REPORT_EXIT_MARKER)
    ssh = "true" if transport in ("ssh", "ssh-to-tmux") else "false"
    tmux = "true" if pane is not None else "false"
    expected = (
        f"SSH {ssh}; tmux {tmux}",
        "protocol legacy VT",
        "code=F(7) modifiers=KeyModifiers(SHIFT)",
        "code=Char('p') modifiers=KeyModifiers(ALT)",
        "code=Esc",
        "text key (content omitted)",
        "bracketed paste (content omitted)",
    )
    for text in expected:
        if not any(text in row for row in rows):
            session.fail(f"Key report did not display {text!r}")
    if PRIVATE_PASTE in session.output or any("Char('z')" in row for row in rows):
        session.fail("Key report exposed ordinary or pasted text")
    if any("VT bytes" in row for row in rows if "content omitted" in row):
        session.fail("Key report attached raw bytes to a redacted entry")


def resize_frame(session: PtySession, pane: Path | None, size: tuple[int, int],
                 accepts: Callable[[list[str]], bool] = lambda rows: True,
                 problem: str = "") -> list[str]:
    output_start = len(session.output)
    session.resize(*size)
    if pane is not None:
        reported = subprocess.check_output(
            ["tmux", "-S", str(pane), "display-message", "-p", "#{pane_width} #{pane_height}"],
            text=True, timeout=3,
        ).strip()
        if reported != f"{size[0]} {size[1]}":
            session.fail(f"tmux pane reported {reported!r} after resizing to {size}")
    return wait_for_rows(
        session, pane,
        # Until the editor draws, tmux shows a part of the old frame.
        lambda rows: len(rows) == size[1] and re.match(r" ?1(\D|$)", rows[-1]) is not None and accepts(rows),
        problem or f"The resized editor did not draw its command bar on row {size[1]}",
        size=size, output_start=output_start,
    )


def check_search_resize(session: PtySession, pane: Path | None) -> None:
    session.send(b"414243", "Type a search pattern without submitting it")
    def draft(rows: list[str]) -> str | None:
        return next((row.strip() for row in rows if "Hex:" in row and "41 42 43" in row), None)

    before = draft(wait_for_rows(session, pane, lambda rows: draft(rows) is not None,
                                 "Search did not show the unsent byte pattern"))
    narrow, wide, original = EXTENDED_SIZES
    resize_frame(session, pane, narrow)
    resize_frame(session, pane, wide, lambda rows: draft(rows) is not None,
                 "The wide Search dialog lost the draft after leaving the narrow screen")
    resize_frame(session, pane, original, lambda rows: draft(rows) == before,
                 "Search field cells changed after returning to the original dimensions")
    session.send(b"\r", "Submit the preserved search pattern")


def check_pending_resize(session: PtySession, pane: Path | None, fixture: Path) -> None:
    session.send(b"A", "Leave the high digit pending")
    wait_for_visible(session, pane, "A1 42 43")
    session.send(b"\x1bp", "Open screen export over the pending nibble")
    session.send(fixture.name.encode(), "Name the source as the screen export destination")
    resize_frame(session, pane, (120, 35),
                 lambda rows: any("Save screen" in row for row in rows)
                 and any("例" in row and "bin" in row for row in rows[1:]),
                 "Resize lost the screen export path over the pending nibble")
    session.send(b"\r", "Refuse to export onto the open source")
    resize_frame(session, pane, (WIDTH, HEIGHT),
                 lambda rows: any("save refused" in row for row in rows),
                 "Screen export did not explain its source-alias refusal after resize")
    session.send(ESC, "Dismiss the failed export and restore the pending digit", require_output=False)
    restored = wait_for_visible(session, pane, "A1 42 43", absent="Save screen")
    if "00000008" not in restored[0]:
        session.fail("Export or resize disturbed the selected offset")
    session.send(b"5", "Complete the preserved low digit")


def save_through_transport(session: PtySession, pane: Path | None, expected: bytes) -> None:
    """Wait for both the file replacement and the editor's return to View."""
    action = "Save through the same terminal transport"
    if pane is None:
        session.send(F9, action, commit_path=session.fixture)
        session.expect_file(expected)
        return

    # tmux can coalesce the progress frames and replace the terminal backend's
    # style resets. Inspect the inner pane while draining the outer PTY.
    before = session.fixture.stat()
    edited = expected[8:].hex(" ").upper()
    notices = ("Finishing", "Published", "Verifying saved file")
    deadline = min(session.deadline, time.monotonic() + COMMIT_SECONDS)
    session.send(F9, action, action_seconds=COMMIT_SECONDS)
    while time.monotonic() < deadline:
        rows = visible_lines(session, pane)
        if (rows and "FUO" in rows[0] and "EDITMODE" not in rows[0] and "Quit" in rows[-1]
                and any(edited in row for row in rows[1:-1])
                and not any(marker in row for row in rows for marker in notices)
                and not os.path.samestat(before, session.fixture.stat())):
            session.expect_file(expected)
            return
        if session.poll_editor() is not None:
            session.fail("Transport closed before the saved view returned")
        session.read_available(0.1)
    session.fail("Timed out waiting for the replaced file and saved view in tmux")


def wrap(root, command, transport, prefix):
    pane = None
    if transport in ("tmux", "ssh-to-tmux"):
        pane = root / "tmux.sock"
        config = root / "tmux.conf"
        config.write_text("set -g status off\n")
        command = ["tmux", "-S", str(pane), "-f", str(config), "new-session", shlex.join(command)]
    if transport in ("ssh", "ssh-to-tmux"):
        command = [*prefix, shlex.join(command)]
    outer = root / "run.sh"
    outer.write_text(f"#!/bin/sh\nexec {shlex.join(command)}\n")
    outer.chmod(0o700)
    return outer, pane


def close_pane(pane):
    if pane is not None and pane.exists():
        subprocess.run(["tmux", "-S", str(pane), "kill-server"], check=False, timeout=3,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


class TransportWindow:
    """Deliver legacy VT input to the outer PTY and read the actual inner pane."""

    KEYS = {"f1": F1, "f3": F3, "f5": F5, "f7": F7, "shift+f7": SHIFT_F7,
            "f9": F9, "f10": F10, "escape": ESC, "enter": b"\r"}

    def __init__(self, root, command, transport, prefix):
        wrapper, self.pane = wrap(root, command, transport, prefix)
        self.session = PtySession(wrapper, root / "run.sh", transport, start_in_picker=True,
                                  wait_for_startup=False, session_seconds=150)
        self.session.__enter__()
        self.surface = TerminalScreen(WIDTH, HEIGHT)
        self.position = 0

    def key(self, *keys):
        data = b"".join(self.KEYS[k] if k in self.KEYS else k.encode("ascii") for k in keys)
        self.session.send(data, "P0 input", wait_for_quiet=False, action_seconds=10)

    def screen(self):
        self.session.read_available(0.03)
        if self.session.poll_editor() is not None:
            raise RuntimeError("Transport closed before the P0 checks completed")
        if self.pane is not None:
            if not self.pane.exists():
                return ""
            return "\n".join(visible_lines(self.session, self.pane))
        self.surface.feed(self.session.output[self.position:])
        self.position = len(self.session.output)
        return "\n".join(self.surface.lines())

    def finish(self):
        self.session.finish(check_shell=True)

    def close(self):
        try:
            self.session.close()
        finally:
            close_pane(self.pane)


def run_case(root: Path, editor: Path, transport: str, prefix: list[str], *, extended: bool = False) -> dict:
    root.mkdir()
    fixture = root / ("пример-例e\u0301.bin" if extended else "пример.bin")
    original = b"ABC|abc|ABC"
    fixture.write_bytes(original)
    modified = fixture.stat().st_mtime_ns
    inner = root / "inner.sh"
    inherited = "stty -echo erase '^H'\n" if extended else ""
    inner.write_text(
        "#!/bin/sh\nset -eu\n"
        f"cd {shlex.quote(str(root))}\n"
        f"{inherited}"
        "stty -g > before\n"
        f"printf '%s\\n' {shlex.quote(PRIMARY_MARKER)}\n"
        f"{shlex.quote(str(editor))} --kbd-flush off --state ./state.json --mode hex -- {shlex.quote(fixture.name)}\n"
        "stty -g > after-editor\n"
        f"printf '%s\\n' {shlex.quote(EDITOR_EXIT_MARKER)}\n"
        "read -r request\n"
        "[ \"$request\" = diagnostic ]\n"
        f"{shlex.quote(str(editor))} --key-report\n"
        "stty -g > after-report\n"
        f"printf '%s\\n' {shlex.quote(REPORT_EXIT_MARKER)}\n"
        "read -r request\n"
        "[ \"$request\" = finish ]\n"
    )
    inner.chmod(0o700)
    outer, pane = wrap(root, [str(inner)], transport, prefix)
    try:
        with PtySession(outer, fixture, transport, start_in_picker=True,
                        wait_for_startup=False, session_seconds=45.0) as session:
            screen = TerminalScreen(WIDTH, HEIGHT)
            deadline = time.monotonic() + 8.0
            while time.monotonic() < deadline:
                previous = len(session.output)
                session.read_available(0.1)
                screen.feed(session.output[previous:])
                if any("41 42 43" in line for line in screen.lines()):
                    break
                if session.poll_editor() is not None:
                    session.fail("Transport closed before Hex was rendered")
            else:
                session.fail("Transport did not render the generated Hex bytes")
            if extended:
                wait_for_visible(session, pane, "пример-例")
            session.send(F1 + b"\t", "Open the legacy Shift layer through Help")
            wait_for_visible(session, pane, "Shift function keys")
            # Hex leaves Shift+F1 blank, as HIEW 8.63 does, so the first
            # row is DelBlk.
            session.send(DOWN + b"\r", "Open Insert without a Shift+F3 key")
            wait_for_rows(session, pane,
                          lambda rows: any("Insert 1" in row and "byte(s)" in row for row in rows),
                          "The Help fallback did not run Shift+F3")
            session.send(ESC, "Close Insert without changing the source")
            session.send(F7, "Open byte search")
            wait_for_visible(session, pane, "Hex:")
            if extended:
                check_search_resize(session, pane)
            else:
                session.send(b"414243\r", "Find the first match")
            session.send(SHIFT_F7, "Repeat search at offset eight")
            wait_for_rows(session, pane,
                          lambda rows: any("00000008" in row and "hiewbie" in row for row in rows),
                          "Repeat search did not land on the second exact occurrence")
            session.send(b"\x1bp", "Open screen export with Alt+P")
            wait_for_visible(session, pane, "Save screen")
            session.send(ESC, "Use bare Escape to return")
            wait_for_visible(session, pane, "00000008", absent="Save screen")
            session.send(F3, "Begin editing the repeated hit")
            # The default tmux prefix is Ctrl+B. Sending it twice delivers one Ctrl+B to the pane.
            insert_fallback = b"\x02\x02" if pane is not None else b"\x02"
            for state in ("INSERT", "EDITMODE"):
                session.send(insert_fallback, f"Use the no-Insert fallback to enter {state}")
                if state not in visible_lines(session, pane)[0]:
                    session.fail(f"Ctrl+B did not select {state}")
            if extended:
                check_pending_resize(session, pane, fixture)
            else:
                session.send(b"A5", "Edit exactly the repeated hit")
            session.expect_file(original, mtime_ns=modified)
            saved = b"ABC|abc|\xa5BC"
            save_through_transport(session, pane, saved)
            session.send(F10, "Return to the inner shell after editing")
            restored = wait_for_visible(session, pane, EDITOR_EXIT_MARKER)
            if pane is not None and not any(PRIMARY_MARKER in line for line in restored):
                session.fail("The editor did not restore the primary tmux screen")
            if pane is None and session.output.rfind(b"\x1b[?1049l") <= session.output.rfind(b"\x1b[?1049h"):
                session.fail("The editor did not leave the alternate screen over SSH")
            check_diagnostic(session, pane, transport)
            session.send(b"finish\r", "Read a shell command after the diagnostic", expect_exit=True)
            session.finish(check_shell=True)
            session.expect_file(saved)
        for stage in ("after-editor", "after-report"):
            if (root / "before").read_bytes() != (root / stage).read_bytes():
                raise RuntimeError(f"{transport} did not restore the inner PTY {stage}")
        shared = terminal_p0.replay(editor, lambda path, args: TransportWindow(path, args, transport, prefix),
                                    parent=root.parent)
        return {"transport": transport, "protocol": "legacy VT", "shared_p0": shared,
                "ssh": transport != "tmux", "tmux": pane is not None,
                "saved_byte_offset": 8, "saved_byte_hex": "A5"}
    finally:
        close_pane(pane)


def run(editor: Path, *, extended: bool = False) -> list[dict]:
    with tempfile.TemporaryDirectory(prefix="hwt-", dir=Path.home()) as temporary:
        root = Path(temporary)
        for name in ("host-key", "client-key"):
            subprocess.run(["ssh-keygen", "-q", "-N", "", "-t", "ed25519", "-f", str(root / name)],
                           check=True, timeout=5)
        host = "127.0.0.1"
        known_hosts = root / "known_hosts"
        config = root / "sshd.conf"
        user = getpass.getuser()
        config.write_text(
            f"HostKey {root / 'host-key'}\n"
            f"AuthorizedKeysFile {root / 'client-key.pub'}\nAllowUsers {user}\n"
            "PermitRootLogin prohibit-password\nUsePAM yes\nPasswordAuthentication no\n"
            "KbdInteractiveAuthentication no\nDisableForwarding yes\nPermitTTY yes\n"
            "LogLevel ERROR\n"
        )

        class SshConnection(socketserver.BaseRequestHandler):
            def handle(self) -> None:
                subprocess.run(["/usr/sbin/sshd", "-i", "-e", "-f", str(config)],
                               stdin=self.request, stdout=self.request, check=False, timeout=165)

        with socketserver.ThreadingTCPServer((host, 0), SshConnection) as server:
            port = server.server_address[1]
            known_hosts.write_text(f"[{host}]:{port} " + (root / "host-key.pub").read_text())
            prefix = [
                "ssh", "-F", "/dev/null", "-tt", "-p", str(port), "-l", user,
                "-i", str(root / "client-key"), "-o", "IdentitiesOnly=yes", "-o", "BatchMode=yes",
                "-o", f"UserKnownHostsFile={known_hosts}", "-o", "StrictHostKeyChecking=yes",
                "-o", "GlobalKnownHostsFile=/dev/null", "-o", "ConnectTimeout=3", host,
            ]
            listener = threading.Thread(target=server.serve_forever)
            listener.start()
            try:
                return [run_case(root / name, editor, name, prefix, extended=extended)
                        for name in TRANSPORTS]
            finally:
                server.shutdown()
                listener.join()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--commit", required=True, help="exact source commit used to build the executable")
    parser.add_argument("--extended", action="store_true", help="exercise resize and nondefault inherited tty modes")
    options = parser.parse_args()
    if not re.fullmatch(r"[0-9a-f]{40}", options.commit):
        parser.error("--commit requires a full Git commit SHA")
    binary = options.binary.resolve(strict=True)
    with binary.open("rb") as executable:
        binary_sha256 = hashlib.file_digest(executable, "sha256").hexdigest()
    cases = run(binary, extended=options.extended)
    extension = {
        "resize_sequence": EXTENDED_SIZES,
        "edit_resize_sequence": ((120, 35), (WIDTH, HEIGHT)),
        "inherited_discipline": {"echo": False, "erase": "Ctrl+H"},
    } if options.extended else {}
    extra_checks = ["wide-and-combining-path", "search-draft-across-resize",
                    "pending-byte-across-resize-and-export-refusal"] if options.extended else []
    os_release = platform.freedesktop_os_release()
    print(json.dumps({
        "schema_version": 1, "result": "passed", "source_commit": options.commit,
        "binary_sha256": binary_sha256,
        "system": platform.system(), "system_release": os_release.get("VERSION_ID"),
        "distribution": os_release.get("ID"), "machine": platform.machine(),
        "libc": os.confstr("CS_GNU_LIBC_VERSION"), "dimensions": [WIDTH, HEIGHT],
        "tmux": subprocess.check_output(["tmux", "-V"], text=True, timeout=3).strip(),
        "ssh": subprocess.check_output(["ssh", "-V"], stderr=subprocess.STDOUT, text=True, timeout=3).strip(),
        "transports": TRANSPORTS, "cases": cases, **extension,
        "checks": ["shared-p0", "unicode-path", "f7", "shift-f7", "alt-p", "bare-escape", "exact-saved-bytes",
                   "legacy-help-fallback", "ctrl-b-insert-fallback", "key-report-transport-and-redaction",
                   "inner-and-outer-terminal-discipline", "primary-screen", "inner-and-outer-shell-restored"] + extra_checks,
    }))


if __name__ == "__main__":
    main()
