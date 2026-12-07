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

from pty_smoke import ESC, F3, F7, F9, F10, HEIGHT, SHIFT_F7, WIDTH, PtySession
from terminal_screen import TerminalScreen


TRANSPORTS = ("tmux", "ssh", "ssh-to-tmux")


def visible_lines(session: PtySession, pane: Path | None) -> list[str]:
    if pane is not None:
        return subprocess.check_output(
            ["tmux", "-S", str(pane), "capture-pane", "-p"], text=True, timeout=3,
        ).splitlines()
    screen = TerminalScreen(WIDTH, HEIGHT)
    screen.feed(session.output)
    return list(screen.lines())


def run_case(root: Path, editor: Path, transport: str, prefix: list[str]) -> None:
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
        f"{shlex.quote(str(editor))} --kbd-flush off --state ./state.json --mode hex -- {shlex.quote(fixture.name)}\n"
        "stty -g > after\n"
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
            session.send(F3 + b"A5", "Edit exactly the repeated hit")
            session.expect_file(original, mtime_ns=modified)
            session.send(F9, "Save through the same terminal transport", commit_path=fixture)
            session.send(F10, "Exit", expect_exit=True)
            session.finish(check_shell=True)
            session.expect_file(b"ABC|abc|\xa5BC")
        if (root / "before").read_bytes() != (root / "after").read_bytes():
            raise RuntimeError(f"{transport} did not restore the inner PTY")
    finally:
        if pane is not None and pane.exists():
            subprocess.run(["tmux", "-S", str(pane), "kill-server"], check=False, timeout=3,
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def run(editor: Path) -> None:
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
                for name in TRANSPORTS:
                    run_case(root / name, editor, name, prefix)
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
    run(binary)
    os_release = platform.freedesktop_os_release()
    print(json.dumps({
        "result": "passed", "source_commit": options.commit, "binary_sha256": binary_sha256,
        "system": platform.system(), "system_release": os_release.get("VERSION_ID"),
        "distribution": os_release.get("ID"), "machine": platform.machine(),
        "libc": os.confstr("CS_GNU_LIBC_VERSION"), "dimensions": [WIDTH, HEIGHT],
        "tmux": subprocess.check_output(["tmux", "-V"], text=True, timeout=3).strip(),
        "ssh": subprocess.check_output(["ssh", "-V"], stderr=subprocess.STDOUT, text=True, timeout=3).strip(),
        "transports": TRANSPORTS,
        "checks": ["unicode-path", "f7", "shift-f7", "alt-p", "bare-escape", "exact-saved-bytes",
                   "inner-and-outer-terminal-discipline", "outer-shell-restored"],
    }))


if __name__ == "__main__":
    main()
