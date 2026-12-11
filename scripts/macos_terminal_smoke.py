#!/usr/bin/env python3
"""Exercise native hiewbie through a window of Terminal.app, iTerm2 or Kitty.

Terminal.app and iTerm2 get real key events from macOS, so the window must stay
in front. The process that runs this needs the Accessibility permission and the
permission to control both applications. It replaces the clipboard.
"""

import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import plistlib
import pty
import re
import select
import shlex
import struct
import subprocess
import sys
import tempfile
import termios
import time
import unicodedata

import kitty_terminal_smoke as scenario
from terminal_screen import TerminalScreen

# The delay lets the application deliver one key before the next one.
KEY_DELAY = 0.05
FRAME = bytes(range(256)) * 2
EDITOR_ARGUMENTS = ["--state", "./state.json", "--mode", "hex", "frame.bin"]
KEY_CODES = {
    "f1": 122, "f2": 120, "f3": 99, "f4": 118, "f5": 96, "f6": 97, "f7": 98, "f8": 100,
    "f9": 101, "f10": 109, "f11": 103, "f12": 111, "left": 123, "right": 124, "down": 125,
    "up": 126, "home": 115, "end": 119, "page_up": 116, "page_down": 121, "insert": 114,
    "delete": 117, "enter": 36, "tab": 48, "escape": 53, "b": 11, "k": 40, "n": 45, "p": 35,
}
MODIFIERS = {"ctrl": "control", "alt": "option", "shift": "shift", "super": "command"}


def osascript(*lines: str) -> str:
    arguments = [part for line in lines for part in ("-e", line)]
    result = subprocess.run(["osascript", *arguments], capture_output=True, text=True, timeout=20)
    if result.returncode:
        raise RuntimeError(f"AppleScript failed: {result.stderr.strip()}")
    return result.stdout.removesuffix("\n")


class ScriptedWindow:
    """A window that AppleScript reads and System Events types into."""

    name: str
    application: str
    process: str
    reports_modes: bool
    protocol: str
    export_key: str
    report_keys: tuple[str, ...]
    report_checks: tuple[str, ...]
    command_arrows = False
    private_text: tuple[str, ...] = ()

    def __init__(self, root: Path, command: list[str]) -> None:
        self.root = root
        starter = root / "start.sh"
        starter.write_text(f"#!/bin/sh\ncd {shlex.quote(str(root))}\nclear\nexec {shlex.join(command)}\n")
        starter.chmod(0o755)
        self.window = self.open(starter)
        try:
            self.resize(80, 25)
            scenario.wait_for(lambda: self.dimensions() == [80, 25], f"an 80 by 25 {self.name} window")
        except BaseException:
            self.close()
            raise

    def tell(self, *lines: str) -> str:
        return osascript(f'tell application id "{self.application}"', *lines, "end tell")

    def open(self, starter: Path) -> str:
        raise NotImplementedError

    def key(self, *keys: str) -> None:
        lines = []
        for value in keys:
            *modifiers, name = value.split("+")
            if value == "left_shift":
                lines += ["key down shift", "delay 0.1", "key up shift"]
            else:
                held = ", ".join(f"{MODIFIERS[modifier]} down" for modifier in modifiers)
                using = f" using {{{held}}}" if held else ""
                press = f"key code {KEY_CODES[name]}" if name in KEY_CODES else f'keystroke "{name}"'
                lines.append(press + using)
            lines.append(f"delay {KEY_DELAY}")
        # A key must never go to another application.
        front = f'if name of first application process whose frontmost is true is not "{self.process}" then'
        osascript('tell application "System Events"', front,
                  f'error "{self.name} is not in front"', "end if", *lines, "end tell")

    def paste(self, text: str) -> None:
        subprocess.run(["pbcopy"], input=text.encode(), check=True, env={**os.environ, "LC_CTYPE": "UTF-8"})
        self.key("super+v")

    def body_cells(self) -> list[str]:
        # AppleScript gives the text without the colors.
        return self.screen().splitlines()[:-1]

    def caret(self) -> None:
        # AppleScript does not give the position of the cursor.
        return None

    def finish(self) -> None:
        pass


class TerminalApp(ScriptedWindow):
    name = "Terminal.app"
    application = "com.apple.Terminal"
    process = "Terminal"
    reports_modes = False
    protocol = "legacy VT"
    # Option+P types a character here.
    export_key = "ctrl+p"
    report_keys = ("shift+f7", "shift+f5", "shift+f12", "f11", "insert", "alt+p")
    report_checks = (
        r"code=F\(7\)[^\n]+SHIFT[^\n]+1B 5B 32 38 7E", r"code=F\(5\)[^\n]+SHIFT", r"code=F\(12\)[^\n]+SHIFT",
    )
    private_text = ("π",)

    def open(self, starter: Path) -> str:
        window = self.tell("activate", f'do script "exec {starter}"', "id of front window")
        return f"window id {window}"

    def screen(self) -> str:
        return self.tell(f"contents of selected tab of {self.window}")

    def history(self) -> str:
        return self.tell(f"history of selected tab of {self.window}")

    def dimensions(self) -> list[int]:
        size = self.tell(f"{{number of columns, number of rows}} of selected tab of {self.window}")
        return [int(part) for part in size.split(", ")]

    def resize(self, width: int, height: int) -> None:
        self.tell(f"set number of columns of selected tab of {self.window} to {width}",
                  f"set number of rows of selected tab of {self.window} to {height}")

    def close(self) -> None:
        self.tell(f"close {self.window} saving no")


class ITerm2(ScriptedWindow):
    name = "iTerm2"
    application = "com.googlecode.iterm2"
    process = "iTerm2"
    reports_modes = True
    protocol = "Kitty (CSI-u)"
    export_key = "alt+p"
    report_keys = ("shift+f7", "shift+f5", "shift+f12", "f11", "insert", "alt+p", "alt+f3", "ctrl+f7")
    report_checks = (
        r"code=F\(7\)[^\n]+SHIFT[^\n]+1B 5B 31 38 3A 30 3B 32 7E", r"code=F\(5\)[^\n]+SHIFT",
        r"code=F\(12\)[^\n]+SHIFT", r"code=Char\('p'\)[^\n]+ALT", r"code=F\(3\)[^\n]+ALT",
        r"code=F\(7\)[^\n]+CONTROL",
    )

    def open(self, starter: Path) -> str:
        window = self.tell("activate", f'set opened to (create window with default profile command "{starter}")',
                           "id of opened")
        return f"window id {window}"

    def session(self) -> str:
        return f"current session of {self.window}"

    def screen(self) -> str:
        return self.tell(f"contents of {self.session()}")

    history = screen

    def dimensions(self) -> list[int]:
        size = self.tell(f"{{columns, rows}} of {self.session()}")
        return [int(part) for part in size.split(", ")]

    def resize(self, width: int, height: int) -> None:
        self.tell(f"set columns of {self.session()} to {width}", f"set rows of {self.session()} to {height}")

    def close(self) -> None:
        # The window closes with the session that ended.
        if self.tell(f"exists {self.window}") == "true":
            self.tell(f"close {self.window}")


APPLICATIONS = {"terminal": TerminalApp, "iterm2": ITerm2, "kitty": scenario.KittyWindow}


def version(application: str) -> str:
    if application == "kitty":
        return subprocess.check_output(["kitty", "--version"], text=True, timeout=5).split()[1]
    found = osascript(f'POSIX path of (path to application id "{APPLICATIONS[application].application}")')
    with open(Path(found) / "Contents/Info.plist", "rb") as file:
        return plistlib.load(file)["CFBundleShortVersionString"]


def first_frame(binary: Path) -> list[str]:
    """The first screen of the Hex view as hiewbie draws it in a bare 80 x 25 PTY."""
    with tempfile.TemporaryDirectory(prefix="hiewbie-frame-", dir="/tmp") as directory:
        (Path(directory) / "frame.bin").write_bytes(FRAME)
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 25, 80, 0, 0))
        editor = subprocess.Popen([binary, *EDITOR_ARGUMENTS], cwd=directory, stdin=slave, stdout=slave,
                                  env={**os.environ, "TERM": "xterm-256color"})
        os.close(slave)
        screen = TerminalScreen(80, 25)
        answered = False
        deadline = time.monotonic() + 15
        try:
            while time.monotonic() < deadline:
                if select.select([master], [], [], 0.5)[0]:
                    output = os.read(master, 65536)
                    screen.feed(output)
                    if b"\x1b[c" in output and not answered:
                        os.write(master, b"\x1b[?1;2c")
                        answered = True
                elif any("00000160" in line for line in screen.lines()):
                    return [line.rstrip() for line in screen.lines()]
            raise RuntimeError("The editor did not draw its first frame in a PTY")
        finally:
            editor.kill()
            editor.wait()
            os.close(master)


def compare_frames(binary: Path, open_window, expected: list[str]) -> None:
    """Check the cells of the editor, and the primary screen before and after it.

    Nothing else writes to the window, so a query that the application prints
    instead of reading it shows up here.
    """
    with tempfile.TemporaryDirectory(prefix="hiewbie-terminal-", dir="/tmp") as directory:
        root = Path(directory)
        (root / "frame.bin").write_bytes(FRAME)
        shell = 'echo BEFORE; "$@"; echo "AFTER $?"; while [ ! -e release ]; do sleep 0.1; done'
        window = open_window(root, ["/bin/sh", "-c", shell, "sh", str(binary), *EDITOR_ARGUMENTS])

        def expect(lines: list[str], description: str) -> None:
            deadline = time.monotonic() + 15
            while (shown := [line.rstrip() for line in window.screen().rstrip().splitlines()]) != lines:
                if time.monotonic() >= deadline:
                    raise RuntimeError(f"{window.name} shows {shown} as {description}; expected {lines}")
                time.sleep(0.3)

        try:
            expect(expected, "the first frame")
            window.key("escape")
            expect(["BEFORE", "AFTER 0"], "the primary screen")
            (root / "release").touch()
        finally:
            window.close()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--commit", required=True, help="exact source commit used to build the executable")
    parser.add_argument("--application", choices=APPLICATIONS, required=True)
    parser.add_argument("--report", type=Path, required=True)
    options = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("this replay needs macOS")
    if not re.fullmatch(r"[0-9a-f]{40}", options.commit):
        parser.error("--commit requires a full Git commit SHA")
    binary = options.binary.resolve(strict=True)
    with binary.open("rb") as executable:
        binary_sha256 = hashlib.file_digest(executable, "sha256").hexdigest()
    application = APPLICATIONS[options.application]
    frame = first_frame(binary)
    compare_frames(binary, application, frame)
    dimensions, default_modes = scenario.replay(binary, application)
    suspended_dimensions, inherited_modes = scenario.replay(binary, application, suspend=True)
    options.report.parent.mkdir(parents=True, exist_ok=True)
    options.report.write_text(json.dumps({
        "schema_version": 1, "result": "passed", "source_commit": options.commit,
        "binary_sha256": binary_sha256,
        "terminal": application.name, "terminal_version": version(options.application),
        "system": platform.system(), "system_release": platform.mac_ver()[0],
        "machine": platform.machine(),
        "input": "Kitty send-key" if options.application == "kitty" else "System Events",
        "protocol": application.protocol,
        "first_frame": frame,
        "dimensions": dimensions,
        "nondefault_discipline_suspend_dimensions": suspended_dimensions,
        "reports_terminal_modes": application.reports_modes,
        "default_terminal_modes": default_modes,
        "inherited_terminal_modes": inherited_modes,
        "screen_export_key": application.export_key,
        "reported_keys": application.report_keys,
    }, ensure_ascii=False, indent=2) + "\n")
    print(f"PASS: {application.name} {version(options.application)} on {platform.machine()}")


if __name__ == "__main__":
    main()
