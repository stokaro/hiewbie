#!/usr/bin/env python3
"""Exercise native hiewbie through a private Kitty application window."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import signal
import subprocess
import sys
import tempfile
import time


ORIGINAL = b"ABC|abc|ABC"
PATCHED = b"ABC|abc|\xa5BC"
EDITOR_SESSION = """
printf 'HIEWBIE KITTY SMOKE PRIMARY\n'
stty -g > before || exit 1
"$1" --kbd-flush off --state ./state.json --mode hex "$2"
result=$?
stty -g > after || exit 1
printf '%s\n' "$result" > status
attempt=0
while [ ! -e release ] && [ "$attempt" -lt 100 ]; do
    sleep 0.1
    attempt=$((attempt + 1))
done
"""
SUSPEND_SESSION = r"""
import os
from pathlib import Path
import signal
import subprocess
import sys
import termios
import time

stdin = sys.stdin.fileno()
settings = termios.tcgetattr(stdin)
settings[3] &= ~termios.ECHO
settings[6][termios.VERASE] = b"\x08"
termios.tcsetattr(stdin, termios.TCSANOW, settings)
Path("before").write_text(repr(termios.tcgetattr(stdin)))
print("HIEWBIE KITTY SMOKE PRIMARY", flush=True)

# Put the editor in its own foreground job. This supervisor observes the
# terminal discipline directly without a shell restoring it after SIGTSTP.
ready, start = os.pipe()
pid = os.fork()
if pid == 0:
    os.close(start)
    os.setpgid(0, 0)
    if os.read(ready, 1) != b"1":
        os._exit(1)
    os.close(ready)
    os.execv(sys.argv[1], [sys.argv[1], "--kbd-flush", "off", "--state",
                          "./state.json", "--mode", "hex", sys.argv[2]])
os.close(ready)
signal.signal(signal.SIGTTOU, signal.SIG_IGN)
os.setpgid(pid, pid)
os.tcsetpgrp(stdin, pid)
Path("editor-pid").write_text(str(pid))
os.write(start, b"1")
os.close(start)

while True:
    _, status = os.waitpid(pid, os.WUNTRACED)
    if not os.WIFSTOPPED(status):
        break
    Path("suspended").write_text(repr(termios.tcgetattr(stdin)))
Path("after").write_text(repr(termios.tcgetattr(stdin)))
os.tcsetpgrp(stdin, os.getpgrp())
subprocess.run(["/bin/sh", "-c", "printf 'HIEWBIE KITTY SHELL READY\\n'"], check=True)
Path("status").write_text(str(os.waitstatus_to_exitcode(status)))
deadline = time.monotonic() + 10
while not Path("release").exists() and time.monotonic() < deadline:
    time.sleep(0.1)
"""


def wait_for(predicate, description: str) -> None:
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(0.06)
    raise RuntimeError(f"Timed out waiting for {description}")


def replay(binary: Path, *, suspend: bool = False) -> list[list[int]]:
    # Keep the Unix socket path below the system limit, including on macOS.
    with tempfile.TemporaryDirectory(prefix="hiewbie-kitty-", dir="/tmp") as directory:
        root = Path(directory)
        fixture = root / "пример.bin"
        fixture.write_bytes(ORIGINAL)
        address = f"unix:{root / 'socket'}"
        environment = dict(os.environ, KITTY_CONFIG_DIRECTORY=directory, XDG_CACHE_HOME=directory)
        launch = ([sys.executable, "-c", SUSPEND_SESSION] if suspend
                  else ["/bin/sh", "-c", EDITOR_SESSION, "hiewbie-kitty"])
        process = subprocess.Popen([
            "kitty", "--config", "NONE", "--start-as", "minimized", "--listen-on", address,
            "-o", "allow_remote_control=socket-only", "-o", "remember_window_size=no",
            "-o", "macos_quit_when_last_window_closed=yes",
            "-o", "initial_window_width=80c", "-o", "initial_window_height=25c",
            "--directory", directory, *launch,
            str(binary), fixture.name,
        ], env=environment, stdout=subprocess.DEVNULL)
        try:
            wait_for((root / "socket").is_socket, "the private Kitty control socket")
            dimensions = exercise(root, fixture, address, suspend=suspend)
            (root / "release").touch()
            if process.wait(timeout=4) != 0:
                raise RuntimeError("The isolated Kitty session did not exit cleanly")
            return dimensions
        finally:
            if process.poll() is None:
                process.terminate()
            try:
                process.wait(timeout=4)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


def exercise(root: Path, fixture: Path, address: str, *, suspend: bool) -> list[list[int]]:
    def control(*arguments: str) -> str:
        return subprocess.check_output(
            ["kitten", "@", "--to", address, *arguments], text=True, timeout=3,
        )

    def window() -> dict:
        os_window, = json.loads(control("ls"))
        tab, = os_window["tabs"]
        window, = tab["windows"]
        return window

    def dimensions() -> list[int]:
        state = window()
        return [state["columns"], state["lines"]]

    wait_for(lambda: json.loads(control("ls")), "the Kitty window")
    match = f"id:{window()['id']}"

    def screen() -> str:
        return control("get-text", "--match", match)

    def key(*keys: str) -> None:
        for value in keys:
            control("send-key", "--match", match, value)

    wait_for(lambda: "41 42 43" in screen(), "the Hex fixture")
    wait_for(lambda: dimensions() == [80, 25], "an 80 by 25 viewport")
    key("f7")
    wait_for(lambda: "Hex:" in screen(), "F7 opening Search")
    control("resize-os-window", "--match", match, "--width", "96", "--height", "30")
    wait_for(lambda: dimensions() == [96, 30], "a resized 96 by 30 viewport")
    wait_for(lambda: "Hex:" in screen(), "the search dialog surviving resize")
    key("escape")
    wait_for(lambda: "Hex:" not in screen(), "bare Escape closing Search")
    key("alt+p")
    wait_for(lambda: "Save screen" in screen(), "Option/Alt+P opening screen export")
    key("escape")
    wait_for(lambda: "Save screen" not in screen(), "Escape closing screen export")
    key("ctrl+n")
    wait_for(lambda: "Extensions" in screen(), "Ctrl+N opening the extension list")
    key("escape")
    wait_for(lambda: "Extensions" not in screen(), "Escape closing the extension list")

    key("f7")
    wait_for(lambda: "Hex:" in screen(), "the Hex pattern entry")
    key("4", "1", "4", "2", "4", "3", "enter")
    wait_for(lambda: "Hex:" not in screen(), "the first hexadecimal search hit")
    key("shift+f7")
    wait_for(lambda: "00000008" in screen().partition("\n")[0], "Shift+F7 repeating at offset eight")
    key("f3", "a")
    wait_for(lambda: "A1 42 43" in screen(), "the pending high nibble")
    if suspend:
        key("alt+p")
        wait_for(lambda: "Save screen" in screen(), "screen export over the pending nibble")
        key("d", "r", "a", "f", "t")
        wait_for(lambda: "draft" in screen(), "the screen export draft")
        editor = int((root / "editor-pid").read_text())
        os.kill(editor, signal.SIGTSTP)
        try:
            stopped = root / "suspended"
            wait_for(lambda: stopped.exists() and stopped.stat().st_size, "the stopped editor job")
            if stopped.read_bytes() != (root / "before").read_bytes():
                raise RuntimeError("The editor did not restore inherited terminal discipline on suspend")
            wait_for(lambda: "HIEWBIE KITTY SMOKE PRIMARY" in screen(), "the primary screen on suspend")
            control("resize-os-window", "--match", match, "--width", "100", "--height", "34")
            wait_for(lambda: dimensions() == [100, 34], "a resize while the editor is stopped")
        finally:
            os.kill(editor, signal.SIGCONT)
        wait_for(lambda: "Save screen" in screen() and "draft" in screen(), "the resumed dialog and draft")
        key("escape")
        wait_for(lambda: "Save screen" not in screen() and "A1 42 43" in screen(), "the resumed pending nibble")
        if (root / "draft").exists():
            raise RuntimeError("Canceling the resumed dialog published its draft")
    key("5")
    wait_for(lambda: "A5 42 43" in screen(), "the staged nibble edit")
    if fixture.read_bytes() != ORIGINAL:
        raise RuntimeError("The staged edit changed the backing bytes before F9")
    key("f9")
    wait_for(lambda: fixture.read_bytes() == PATCHED, "the exact saved bytes")
    wait_for(lambda: "EDITMODE" not in screen(), "the completed edit")
    key("f10")
    status = root / "status"
    wait_for(lambda: status.exists() and status.stat().st_size, "normal editor exit")
    if status.read_text().strip() != "0":
        raise RuntimeError("The editor quit with an unsuccessful status")
    if (root / "before").read_bytes() != (root / "after").read_bytes():
        raise RuntimeError("The editor changed the inherited terminal discipline")
    wait_for(lambda: "HIEWBIE KITTY SMOKE PRIMARY" in screen(), "the restored primary screen")
    if suspend:
        wait_for(lambda: "HIEWBIE KITTY SHELL READY" in screen(), "a working shell after exit")
        return [[80, 25], [96, 30], [100, 34]]
    return [[80, 25], [96, 30]]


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
    version = subprocess.check_output(["kitty", "--version"], text=True, timeout=3).split()[1]
    dimensions = replay(binary)
    suspended_dimensions = replay(binary, suspend=True)
    print(json.dumps({
        "result": "passed", "source_commit": options.commit,
        "binary_sha256": binary_sha256,
        "terminal": "Kitty", "terminal_version": version,
        "system": platform.system(), "system_release": platform.mac_ver()[0] or platform.release(),
        "machine": platform.machine(), "dimensions": dimensions,
        "nondefault_discipline_suspend_dimensions": suspended_dimensions,
        "input": "Kitty send-key",
        "checks": ["unicode-path", "option-alt", "bare-escape", "shift-f7", "ctrl-n-fallback",
                   "resize-during-dialog", "exact-saved-bytes", "terminal-discipline", "primary-screen",
                   "nondefault-discipline", "suspend-resume", "resized-resume-dialog-and-pending-digit",
                   "working-shell-after-exit"],
    }))


if __name__ == "__main__":
    main()
