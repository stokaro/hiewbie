#!/usr/bin/env python3
"""Exercise native hiewbie through a window of Terminal.app or iTerm2.

The applications get real key events from macOS, so the window must stay in
front. The process that runs this needs the Accessibility permission and the
permission to control the application. It replaces the clipboard.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import plistlib
import re
import shlex
import subprocess
import sys
import time

import kitty_terminal_smoke as scenario
import terminal_p0

# The delay lets the application deliver one key before the next one.
KEY_DELAY = 0.05
WINDOW_ATTEMPTS = 3
# An application answers so while it cannot handle an event.
BUSY = "(-10000)"
READ_ATTEMPTS = 5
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
    active_window: str
    reports_modes: bool
    protocol: str
    export_key: str
    report_keys: tuple[str, ...]
    report_checks: tuple[str, ...]
    command_arrows = False
    shortest_run = 0
    cursor_styles: tuple[int, ...] = (5,)
    private_text: tuple[str, ...] = ()

    def __init__(self, root: Path, command: list[str]) -> None:
        self.root = root
        starter = root / "start.sh"
        # Not with clear(1). It also clears the scrollback, and iTerm2 then asks
        # whether it may, and takes the first key as the answer.
        starter.write_text(f"#!/bin/sh\ncd {shlex.quote(str(root))}\n"
                           "while [ ! -e go ]; do sleep 0.1; done\nprintf '\\033[H\\033[2J'\n"
                           f"exec {shlex.join(command)}\n")
        starter.chmod(0o755)
        # A desktop without a user does not always give a new window the focus,
        # and iTerm2 can stop to answer. The command starts after this, so
        # another attempt hides nothing that the editor does.
        for attempt in range(1, WINDOW_ATTEMPTS + 1):
            try:
                self.prepare(starter)
                break
            except (RuntimeError, subprocess.TimeoutExpired) as error:
                self.picture(f"-window-{attempt}")
                if attempt == WINDOW_ATTEMPTS or "HIEWBIE_DISPOSABLE_DESKTOP" not in os.environ:
                    raise
                print(f"No usable window in attempt {attempt}, {self.name} starts again: {error}",
                      file=sys.stderr, flush=True)
                subprocess.run(["pkill", "-KILL", "-x", self.process], check=False)
                time.sleep(2)
        (root / "go").touch()

    def prepare(self, starter: Path) -> None:
        self.window = self.open(starter)
        self.opened = time.monotonic()
        self.resize(80, 25)
        scenario.wait_for(lambda: self.dimensions() == [80, 25], f"an 80 by 25 {self.name} window")
        scenario.wait_for(self.takes_keys, f"the keyboard focus in {self.name}", 15)

    def tell(self, *lines: str) -> str:
        return osascript(f'tell application id "{self.application}"', *lines, "end tell")

    def ask(self, value: str) -> str:
        """Read a value. This changes nothing, so a busy application gets the question again."""
        for _ in range(READ_ATTEMPTS - 1):
            try:
                return self.tell(value)
            except RuntimeError as error:
                if BUSY not in str(error):
                    raise
            time.sleep(0.5)
        return self.tell(value)

    def open(self, starter: Path) -> str:
        raise NotImplementedError

    def takes_keys(self) -> bool:
        """Bring the window to the front, and check that its text area has the focus.

        macOS can leave another application in front after an activation, and an
        application in front can still have no window with the focus.
        """
        role = osascript(
            'tell application "System Events"', f'tell application process "{self.process}"',
            "if not frontmost then", "set frontmost to true", 'return ""', "end if",
            "try", 'return value of attribute "AXRole" of (value of attribute "AXFocusedUIElement")', "end try",
            "end tell", "end tell", 'return ""')
        return role == "AXTextArea"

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
        # Only a guard before the first event can report "unfocused". Never
        # replay a batch after a script error or a possibly delivered key.
        script = (
            f'tell application id "{self.application}"',
            f'if (id of {self.active_window}) is not (id of {self.window}) then return "unfocused"',
            "end tell",
            'tell application "System Events"',
            f'if (name of first application process whose frontmost is true) is not "{self.process}" then return "unfocused"',
            *lines, "end tell", 'return ""',
        )
        if osascript(*script) == "unfocused":
            if os.environ.get("HIEWBIE_DISPOSABLE_DESKTOP") == "1":
                scenario.wait_for(self.takes_keys, f"keyboard focus in {self.name}", 5)
                if osascript(*script) != "unfocused":
                    return
            raise RuntimeError(f"{self.name} is not in front")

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

    def close(self) -> None:
        failed = sys.exc_info()[0] is not None
        if failed:
            self.picture()
        # Both applications ask about a window that still runs a program, and a
        # question that nobody answers blocks the next window.
        time.sleep(max(0, self.opened + self.shortest_run - time.monotonic()))
        (self.root / "release").touch()
        try:
            scenario.wait_for(lambda: not self.runs(), f"the end of the program in {self.name}",
                              2 if failed else 15)
        except RuntimeError:
            if not failed:
                raise
        self.close_window()

    def picture(self, suffix: str = "") -> None:
        if directory := os.environ.get("HIEWBIE_SCREENSHOTS"):
            subprocess.run(["screencapture", "-x", f"{directory}/{self.process}{suffix}.png"], check=False)

    def runs(self) -> bool:
        """Whether the window still runs its program."""
        raise NotImplementedError


class TerminalApp(ScriptedWindow):
    name = "Terminal.app"
    application = "com.apple.Terminal"
    process = "Terminal"
    active_window = "front window"
    reports_modes = False
    protocol = "legacy VT"
    # Option+P types a character here.
    export_key = "ctrl+p"
    # macOS can take F11 for itself, and the key after it, so F11 is the last one.
    report_keys = ("shift+f7", "shift+f5", "shift+f12", "shift+f3", "alt+f3", "insert", "alt+p", "f11")
    report_checks = (
        r"code=F\(7\)[^\n]+SHIFT[^\n]+1B 5B 32 38 7E", r"code=F\(5\)[^\n]+SHIFT", r"code=F\(12\)[^\n]+SHIFT",
    )
    private_text = ("π",)

    def open(self, starter: Path) -> str:
        window = self.tell("activate", f'do script "exec {starter}"', "id of front window")
        return f"window id {window}"

    def screen(self) -> str:
        return self.ask(f"contents of selected tab of {self.window}")

    def history(self) -> str:
        return self.ask(f"history of selected tab of {self.window}")

    def dimensions(self) -> list[int]:
        size = self.ask(f"{{number of columns, number of rows}} of selected tab of {self.window}")
        return [int(part) for part in size.split(", ")]

    def resize(self, width: int, height: int) -> None:
        self.tell(f"set number of columns of selected tab of {self.window} to {width}",
                  f"set number of rows of selected tab of {self.window} to {height}")

    def runs(self) -> bool:
        return self.ask(f"busy of selected tab of {self.window}") == "true"

    def close_window(self) -> None:
        self.tell(f"close {self.window} saving no")


class ITerm2(ScriptedWindow):
    name = "iTerm2"
    application = "com.googlecode.iterm2"
    process = "iTerm2"
    active_window = "current window"
    # It asks about a command that ends within three seconds.
    shortest_run = 4
    rows = 25
    reports_modes = True
    # It takes the shape of the cursor and can keep the blinking of its profile.
    cursor_styles = (5, 6)
    protocol = "Kitty (CSI-u)"
    export_key = "alt+p"
    report_keys = ("shift+f7", "shift+f5", "shift+f12", "alt+p", "alt+f3", "ctrl+f7", "insert", "f11")
    report_checks = (
        # One or two empty codes after the first, depending on the version.
        r"code=F\(7\)[^\n]+SHIFT[^\n]+1B 5B 31 38 (?:3A 30 ){1,2}3B 32 7E", r"code=F\(5\)[^\n]+SHIFT",
        r"code=F\(12\)[^\n]+SHIFT", r"code=Char\('p'\)[^\n]+ALT", r"code=F\(3\)[^\n]+ALT",
        r"code=F\(7\)[^\n]+CONTROL",
    )

    def open(self, starter: Path) -> str:
        window = self.tell("activate", f'set opened to (create window with default profile command "{starter}")',
                           "select opened", "id of opened")
        return f"window id {window}"

    def session(self) -> str:
        return f"current session of {self.window}"

    def history(self) -> str:
        return self.ask(f"contents of {self.session()}")

    def screen(self) -> str:
        # The text also has the lines that a smaller window pushed out of view,
        # and a line break after a row that the application did not fill.
        return "\n".join(self.history().removesuffix("\n").split("\n")[-self.rows:])

    def dimensions(self) -> list[int]:
        size = self.ask(f"{{columns, rows}} of {self.session()}")
        return [int(part) for part in size.split(", ")]

    def resize(self, width: int, height: int) -> None:
        self.tell(f"set columns of {self.session()} to {width}", f"set rows of {self.session()} to {height}")
        self.rows = height

    def runs(self) -> bool:
        # The window closes with the session that ended.
        return self.ask(f"exists {self.window}") == "true"

    def close_window(self) -> None:
        if self.runs():
            self.tell(f"close {self.window}")


APPLICATIONS = {"terminal": TerminalApp, "iterm2": ITerm2}


def version(application: type[ScriptedWindow]) -> str:
    found = osascript(f'POSIX path of (path to application id "{application.application}")')
    with open(Path(found) / "Contents/Info.plist", "rb") as file:
        return plistlib.load(file)["CFBundleShortVersionString"]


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
    frame = scenario.compare_frames(binary, application)
    dimensions, default_modes, received_keys = scenario.replay(binary, application)
    suspended_dimensions, inherited_modes, _ = scenario.replay(binary, application, suspend=True)
    shared = terminal_p0.replay(binary, application)
    options.report.parent.mkdir(parents=True, exist_ok=True)
    options.report.write_text(json.dumps({
        "schema_version": 1, "result": "passed", "source_commit": options.commit,
        "binary_sha256": binary_sha256,
        "terminal": application.name, "terminal_version": version(application),
        "shared_p0": shared,
        "system": platform.system(), "system_release": platform.mac_ver()[0],
        "machine": platform.machine(),
        "input": "System Events",
        "protocol": application.protocol,
        "first_frame": frame,
        "dimensions": dimensions,
        "nondefault_discipline_suspend_dimensions": suspended_dimensions,
        "reports_terminal_modes": application.reports_modes,
        "default_terminal_modes": default_modes,
        "inherited_terminal_modes": inherited_modes,
        "screen_export_key": application.export_key,
        "sent_keys": application.report_keys,
        "received_keys": received_keys,
    }, ensure_ascii=False, indent=2) + "\n")
    print(f"PASS: {application.name} {version(application)} on {platform.machine()}")


if __name__ == "__main__":
    main()
