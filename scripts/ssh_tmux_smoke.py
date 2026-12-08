#!/usr/bin/env python3
"""Run the generated terminal fixture through tmux, loopback SSH, and both."""

import argparse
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

from pty_smoke import ESC, F1, F3, F7, F9, F10, HEIGHT, SHIFT_F7, WIDTH, PtySession
from terminal_screen import TerminalScreen


TRANSPORTS = ("tmux", "ssh", "ssh-to-tmux")
PRIMARY_MARKER = "HIEWBIE TRANSPORT PRIMARY"
EDITOR_EXIT_MARKER = "HIEWBIE EDITOR RESTORED"
REPORT_EXIT_MARKER = "HIEWBIE DIAGNOSTIC RESTORED"
PRIVATE_PASTE = b"transport-paste-must-stay-private"


def visible_lines(session: PtySession, pane: Path | None) -> list[str]:
    if pane is not None:
        return subprocess.check_output(
            ["tmux", "-S", str(pane), "capture-pane", "-p"], text=True, timeout=3,
        ).splitlines()
    screen = TerminalScreen(WIDTH, HEIGHT)
    screen.feed(session.output)
    return list(screen.lines())


def wait_for_visible(session: PtySession, pane: Path | None, marker: str) -> list[str]:
    deadline = min(session.deadline, time.monotonic() + 5.0)
    while time.monotonic() < deadline:
        rows = visible_lines(session, pane)
        if any(marker in row for row in rows):
            return rows
        if session.poll_editor() is not None:
            session.fail(f"Transport closed before displaying {marker!r}")
        session.read_available(0.1)
    session.fail(f"Transport did not display {marker!r}")


def check_diagnostic(session: PtySession, pane: Path | None, transport: str) -> None:
    session.send(b"diagnostic\r", "Start the key report in the restored inner shell")
    wait_for_visible(session, pane, "Press a test key.")
    if not any("legacy VT" in row for row in visible_lines(session, pane)):
        session.fail("The interactive key report did not display legacy VT")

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


def run_case(root: Path, editor: Path, transport: str, prefix: list[str]) -> dict:
    root.mkdir()
    fixture = root / "пример.bin"
    original = b"ABC|abc|ABC"
    fixture.write_bytes(original)
    modified = fixture.stat().st_mtime_ns
    inner = root / "inner.sh"
    inner.write_text(
        "#!/bin/sh\nset -eu\n"
        f"cd {shlex.quote(str(root))}\n"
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
    pane = None
    command = [str(inner)]
    if transport in ("tmux", "ssh-to-tmux"):
        pane = root / "tmux.sock"
        config = root / "tmux.conf"
        config.write_text("set -g status off\n")
        command = ["tmux", "-S", str(pane), "-f", str(config), "new-session", str(inner)]
    if transport in ("ssh", "ssh-to-tmux"):
        command = [*prefix, shlex.join(command)]
    outer = root / "run.sh"
    outer.write_text(f"#!/bin/sh\nexec {shlex.join(command)}\n")
    outer.chmod(0o700)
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
            session.send(F1 + b"\t", "Open the legacy Shift layer through Help")
            if not any("Shift function keys" in line for line in visible_lines(session, pane)):
                session.fail("The legacy Help route did not display the Shift layer")
            session.send(b"\r", "Open Decoder without a Shift+F1 key")
            if not any("Decoder and raw addressing" in line for line in visible_lines(session, pane)):
                session.fail("The Help fallback did not run Shift+F1")
            session.send(ESC, "Close the decoder without changing the source")
            session.send(F7, "Open byte search")
            if not any("Hex:" in line for line in visible_lines(session, pane)):
                session.fail("F7 did not display the Hex search field")
            session.send(b"414243\r", "Find the first match")
            session.send(SHIFT_F7, "Repeat search at offset eight")
            if not any("00000008" in line and "hiewbie" in line for line in visible_lines(session, pane)):
                session.fail("Repeat search did not land on the second exact occurrence")
            session.send(b"\x1bp", "Open screen export with Alt+P")
            if not any("Save screen" in line for line in visible_lines(session, pane)):
                session.fail("Alt+P did not open screen export")
            session.send(ESC, "Use bare Escape to return")
            if any("Save screen" in line for line in visible_lines(session, pane)):
                session.fail("Bare Escape did not dismiss screen export")
            session.send(F3, "Begin editing the repeated hit")
            # The default tmux prefix is Ctrl+B. Sending it twice delivers one Ctrl+B to the pane.
            insert_fallback = b"\x02\x02" if pane is not None else b"\x02"
            for state in ("INSERT", "EDITMODE"):
                session.send(insert_fallback, f"Use the no-Insert fallback to enter {state}")
                if state not in visible_lines(session, pane)[0]:
                    session.fail(f"Ctrl+B did not select {state}")
            session.send(b"A5", "Edit exactly the repeated hit")
            session.expect_file(original, mtime_ns=modified)
            session.send(F9, "Save through the same terminal transport", commit_path=fixture)
            session.send(F10, "Return to the inner shell after editing")
            restored = wait_for_visible(session, pane, EDITOR_EXIT_MARKER)
            if pane is not None and not any(PRIMARY_MARKER in line for line in restored):
                session.fail("The editor did not restore the primary tmux screen")
            if pane is None and session.output.rfind(b"\x1b[?1049l") <= session.output.rfind(b"\x1b[?1049h"):
                session.fail("The editor did not leave the alternate screen over SSH")
            check_diagnostic(session, pane, transport)
            session.send(b"finish\r", "Read a shell command after the diagnostic", expect_exit=True)
            session.finish(check_shell=True)
            session.expect_file(b"ABC|abc|\xa5BC")
        for stage in ("after-editor", "after-report"):
            if (root / "before").read_bytes() != (root / stage).read_bytes():
                raise RuntimeError(f"{transport} did not restore the inner PTY {stage}")
        return {"transport": transport, "protocol": "legacy VT",
                "ssh": transport != "tmux", "tmux": pane is not None,
                "saved_byte_offset": 8, "saved_byte_hex": "A5"}
    finally:
        if pane is not None and pane.exists():
            subprocess.run(["tmux", "-S", str(pane), "kill-server"], check=False, timeout=3,
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def run(editor: Path) -> list[dict]:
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
                               stdin=self.request, stdout=self.request, check=False, timeout=50)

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
                return [run_case(root / name, editor, name, prefix) for name in TRANSPORTS]
            finally:
                server.shutdown()
                listener.join()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--commit", required=True, help="exact source commit used to build the executable")
    options = parser.parse_args()
    if not re.fullmatch(r"[0-9a-f]{40}", options.commit):
        parser.error("--commit requires a full Git commit SHA")
    binary = options.binary.resolve(strict=True)
    with binary.open("rb") as executable:
        binary_sha256 = hashlib.file_digest(executable, "sha256").hexdigest()
    cases = run(binary)
    os_release = platform.freedesktop_os_release()
    print(json.dumps({
        "schema_version": 1, "result": "passed", "source_commit": options.commit,
        "binary_sha256": binary_sha256,
        "system": platform.system(), "system_release": os_release.get("VERSION_ID"),
        "distribution": os_release.get("ID"), "machine": platform.machine(),
        "libc": os.confstr("CS_GNU_LIBC_VERSION"), "dimensions": [WIDTH, HEIGHT],
        "tmux": subprocess.check_output(["tmux", "-V"], text=True, timeout=3).strip(),
        "ssh": subprocess.check_output(["ssh", "-V"], stderr=subprocess.STDOUT, text=True, timeout=3).strip(),
        "transports": TRANSPORTS, "cases": cases,
        "checks": ["unicode-path", "f7", "shift-f7", "alt-p", "bare-escape", "exact-saved-bytes",
                   "legacy-help-fallback", "ctrl-b-insert-fallback", "key-report-transport-and-redaction",
                   "inner-and-outer-terminal-discipline", "primary-screen", "inner-and-outer-shell-restored"],
    }))


if __name__ == "__main__":
    main()
