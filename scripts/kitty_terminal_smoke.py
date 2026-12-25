#!/usr/bin/env python3
"""Exercise native hiewbie through a private Kitty application window."""

import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
import unicodedata

import terminal_p0
from terminal_screen import TerminalScreen


FRAME = bytes(range(256)) * 2
EDITOR_ARGUMENTS = ["--state", "./state.json", "--mode", "hex", "frame.bin"]
ORIGINAL = b"ABC|abc|ABC"
PATCHED = b"ABC|abc|\xa5BC"
FILENAME = "例e\u0301.bin"
TERMINAL_SESSION = r"""
import json
import os
from pathlib import Path
import re
import select
import signal
import subprocess
import sys
import termios
import time
import tty

MODE_NAMES = {
    25: "cursor_visible",
    1049: "alternate_screen",
    2004: "bracketed_paste",
    1004: "focus_reporting",
    1002: "mouse_reporting",
    1006: "sgr_mouse_coordinates",
}

def report_terminal(name):
    settings = termios.tcgetattr(stdin)
    tty.setraw(stdin, when=termios.TCSANOW)
    try:
        queries = b"".join(f"\x1b[?{mode}$p".encode() for mode in MODE_NAMES)
        os.write(sys.stdout.fileno(), queries + b"\x1bP$q q\x1b\\")
        observed = bytearray()
        deadline = time.monotonic() + 0.6
        while time.monotonic() < deadline:
            ready, _, _ = select.select([stdin], [], [], max(0, deadline - time.monotonic()))
            if not ready:
                break
            observed.extend(os.read(stdin, 256))
    finally:
        termios.tcsetattr(stdin, termios.TCSANOW, settings)
    modes = {label: None for label in MODE_NAMES.values()}
    for mode, value in re.findall(rb"\x1b\[\?(\d+);([1-4])\$y", observed):
        label = MODE_NAMES.get(int(mode))
        if label:
            modes[label] = value in (b"1", b"3")
    cursor = re.search(rb"\x1bP1\$r(\d) q\x1b\\", observed)
    modes["cursor_style"] = int(cursor[1]) if cursor else None
    Path(name).write_text(json.dumps(modes))

stdin = sys.stdin.fileno()
suspend = sys.argv[3] == "suspend"
# Short enough for the narrowest window. A terminal can keep only the end of a
# wrapped line on the screen when the window grows again.
# A smaller window pushes rows of the editor into the scrollback of iTerm2, which
# can then join the first row of the primary screen to them. Check the second.
print("FIRST ROW\nSMOKE PRIMARY SCREEN", flush=True)
if suspend:
    settings = termios.tcgetattr(stdin)
    settings[3] &= ~termios.ECHO
    settings[6][termios.VERASE] = b"\x08"
    termios.tcsetattr(stdin, termios.TCSANOW, settings)
    os.write(sys.stdout.fileno(), b"\x1b[?25l\x1b[5 q\x1b[?2004h")
report_terminal("modes-before")
Path("before").write_text(repr(termios.tcgetattr(stdin)))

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
    suspended_discipline = repr(termios.tcgetattr(stdin))
    os.tcsetpgrp(stdin, os.getpgrp())
    try:
        report_terminal("modes-suspended")
    finally:
        os.tcsetpgrp(stdin, pid)
    Path("suspended").write_text(suspended_discipline)
Path("after").write_text(repr(termios.tcgetattr(stdin)))
os.tcsetpgrp(stdin, os.getpgrp())
report_terminal("modes-after")
Path("status").write_text(str(os.waitstatus_to_exitcode(status)))

if not suspend:
    deadline = time.monotonic() + 10
    while not Path("key-report-request").exists():
        if time.monotonic() >= deadline:
            raise SystemExit("The key-report request did not arrive")
        time.sleep(0.1)
    subprocess.run([sys.argv[1], "--key-report"], check=True)
    Path("after-key-report").write_text(repr(termios.tcgetattr(stdin)))
    report_terminal("modes-after-key-report")

subprocess.run(["/bin/sh", "-c", "printf 'HIEWBIE TERMINAL SHELL READY\\n'"], check=True)
deadline = time.monotonic() + 10
while not Path("release").exists() and time.monotonic() < deadline:
    time.sleep(0.1)
"""


def wait_for(predicate, description: str, seconds: float = 8) -> None:
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(0.06)
    raise RuntimeError(f"Timed out waiting for {description}")


class KittyWindow:
    """A private Kitty window that a control socket reads and drives."""

    name = "Kitty"
    protocol = "Kitty (CSI-u)"
    # Option+P reaches the editor as Alt+P.
    export_key = "alt+p"
    command_arrows = platform.system() == "Darwin"
    reports_modes = True
    cursor_styles = (5,)
    # The keys of the diagnostic, and what its report must say about them.
    report_keys = ("left_shift", "shift+f7", "alt+p", "f11", "insert", "alt+é")
    report_checks = (
        r"code=Modifier\(LeftShift\)[^\n]+kind=Release", r"code=F\(7\)[^\n]+SHIFT",
        r"code=Char\('p'\)[^\n]+ALT", r"code=F\(11\)", r"code=Insert",
    )
    private_text = ("Char('é')",)

    def __init__(self, root: Path, command: list[str]) -> None:
        self.root = root
        self.address = f"unix:{root / 'socket'}"
        environment = dict(os.environ, KITTY_CONFIG_DIRECTORY=str(root), XDG_CACHE_HOME=str(root))
        self.process = subprocess.Popen([
            "kitty", "--config", "NONE", "--start-as", "minimized", "--listen-on", self.address,
            "-o", "allow_remote_control=socket-only", "-o", "remember_window_size=no",
            "-o", "macos_quit_when_last_window_closed=yes",
            "-o", "initial_window_width=80c", "-o", "initial_window_height=25c",
            "--directory", str(root), *command,
        ], env=environment, stdout=subprocess.DEVNULL)
        try:
            wait_for((root / "socket").is_socket, "the private Kitty control socket", 30)
            wait_for(lambda: json.loads(self._control("ls")), "the Kitty window")
            self.match = f"id:{self._window()['id']}"
        except BaseException:
            self.close()
            raise

    def _control(self, *arguments: str) -> str:
        return subprocess.check_output(
            ["kitten", "@", "--to", self.address, *arguments], text=True, timeout=3,
        )

    def _window(self) -> dict:
        os_window, = json.loads(self._control("ls"))
        tab, = os_window["tabs"]
        window, = tab["windows"]
        return window

    def dimensions(self) -> list[int]:
        state = self._window()
        return [state["columns"], state["lines"]]

    def screen(self) -> str:
        return self._control("get-text", "--match", self.match)

    def history(self) -> str:
        return self._control("get-text", "--match", self.match, "--extent", "all")

    def body_cells(self) -> list[str]:
        # Compare character cells and their colors without the status and key bar.
        return self._control("get-text", "--match", self.match, "--ansi").splitlines()[:-2]

    def caret(self) -> tuple[str, str]:
        text = self._control("get-text", "--match", self.match, "--add-cursor")
        positions = re.findall(r"\x1b\[(\d+);(\d+)H", text)
        if not positions:
            raise RuntimeError("Kitty did not report a cursor position")
        return positions[-1]

    def key(self, *keys: str) -> None:
        for value in keys:
            self._control("send-key", "--match", self.match, value)

    def resize(self, width: int, height: int) -> None:
        self._control("resize-os-window", "--match", self.match,
                      "--width", str(width), "--height", str(height))

    def paste(self, text: str) -> None:
        self._control("send-text", "--match", self.match, "--bracketed-paste", "auto", text)

    def finish(self) -> None:
        """Wait for the end of a session that passed."""
        if self.process.wait(timeout=4) != 0:
            raise RuntimeError("The isolated Kitty session did not exit cleanly")

    def close(self) -> None:
        if self.process.poll() is None:
            self.process.terminate()
        try:
            self.process.wait(timeout=4)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()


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


def compare_frames(binary: Path, open_window=KittyWindow) -> list[str]:
    """Compare the first frame in the window with a bare PTY, and check the primary screen.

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
            while (shown := [line.rstrip() for line in window.screen().strip("\n").rstrip().splitlines()]) != lines:
                if time.monotonic() >= deadline:
                    raise RuntimeError(f"{window.name} shows {shown} as {description}; expected {lines}")
                time.sleep(0.3)

        expected = first_frame(binary)
        try:
            expect(expected, "the first frame")
            window.key("escape")
            expect(["BEFORE", "AFTER 0"], "the primary screen")
            return expected
        finally:
            window.close()


def replay(binary: Path, open_window=KittyWindow, *, suspend: bool = False) -> tuple[list[list[int]], dict, dict]:
    """Return the sizes, the terminal modes, and the keys of the diagnostic, which a suspended session has not."""
    # Keep the Unix socket path below the system limit, including on macOS.
    with tempfile.TemporaryDirectory(prefix="hiewbie-terminal-", dir="/tmp") as directory:
        root = Path(directory)
        fixture = root / FILENAME
        fixture.write_bytes(ORIGINAL)
        window = open_window(root, [
            sys.executable, "-c", TERMINAL_SESSION,
            str(binary), fixture.name, "suspend" if suspend else "default",
        ])
        try:
            dimensions = exercise(root, fixture, window, suspend=suspend)
            modes = verify_inherited_modes(root, window, suspend=suspend)
            keys = {} if suspend else received_keys(window.history())
            (root / "release").touch()
            window.finish()
            return dimensions, modes, keys
        finally:
            window.close()


def received_keys(report: str) -> dict[str, list[str]]:
    """Name every key that the diagnostic decoded, with its edges. Text keys are not in the report."""
    keys: dict[str, list[str]] = {}
    for code, modifiers, kind in re.findall(
            r"key code=(.+?) modifiers=KeyModifiers\(([^)]*)\) kind=(\w+)", report):
        name = code if modifiers == "0x0" else f"{modifiers} {code}"
        if kind not in (edges := keys.setdefault(name, [])):
            edges.append(kind)
    return keys


def wait_for_primary(window, description: str) -> None:
    try:
        wait_for(lambda: "SMOKE PRIMARY SCREEN" in window.screen(), description)
    except RuntimeError as error:
        raise RuntimeError(f"{error}. {window.name} shows {window.screen()!r} after {window.history()!r}") from error


def verify_inherited_modes(root: Path, window, *, suspend: bool) -> dict:
    stages = ("before", "suspended", "after") if suspend else ("before", "after", "after-key-report")
    observations = {
        stage: json.loads((root / f"modes-{stage}").read_text())
        for stage in stages
    }
    initial = observations["before"]
    if window.reports_modes != any(value is not None for value in initial.values()):
        raise RuntimeError(f"{window.name} reported this inherited terminal state: {initial}")
    expected = ({"cursor_visible": (False,), "cursor_style": window.cursor_styles, "bracketed_paste": (True,)}
                if suspend else
                {"cursor_visible": (True,), "alternate_screen": (False,), "bracketed_paste": (False,)})
    for setting, desired in expected.items():
        if initial[setting] is not None and initial[setting] not in desired:
            raise RuntimeError(f"{window.name} did not apply the inherited {setting} setting: {observations}")
    for stage in stages[1:]:
        if initial != observations[stage]:
            raise RuntimeError(f"{window.name} changed inherited terminal state: {observations}")
    return observations


def exercise(root: Path, fixture: Path, window, *, suspend: bool) -> list[list[int]]:
    screen, body_cells, caret = window.screen, window.body_cells, window.caret
    dimensions, key, paste = window.dimensions, window.key, window.paste

    def resize(width: int, height: int) -> None:
        window.resize(width, height)
        try:
            wait_for(lambda: dimensions() == [width, height], f"a {width} by {height} viewport")
        except RuntimeError as error:
            raise RuntimeError(f"{window.name} reported {dimensions()} after requesting {width}x{height}") from error

    wait_for(lambda: "41 42 43" in screen() and unicodedata.normalize("NFC", FILENAME)
             in unicodedata.normalize("NFC", screen()), "the Hex fixture and its wide, combining filename")
    wait_for(lambda: dimensions() == [80, 25], "an 80 by 25 viewport")
    resize(96, 30)
    key("f7")
    wait_for(lambda: "Hex:" in screen(), "F7 opening Search")
    key("4", "1", "4", "2", "4", "3")
    wait_for(lambda: any("Hex:" in line and "41 42 43" in line for line in screen().splitlines()),
             "the unsubmitted byte pattern")
    saved_pattern = next(line for line in screen().splitlines() if "Hex:" in line).strip()
    resize(23, 8)
    resize(120, 35)
    wait_for(lambda: any("Hex:" in line and "41 42 43" in line for line in screen().splitlines()),
             "the search dialog and exact draft surviving both resizes")
    resize(96, 30)
    wait_for(lambda: any(line.strip() == saved_pattern for line in screen().splitlines()),
             "the same search field cells at the original size")
    key("escape")
    wait_for(lambda: "Hex:" not in screen(), "bare Escape closing Search")
    key(window.export_key)
    wait_for(lambda: "Save screen" in screen(), f"{window.export_key} opening screen export")
    paste(fixture.name)
    wait_for(lambda: unicodedata.normalize("NFC", fixture.name) in
             unicodedata.normalize("NFC", screen().partition("\n")[2]), "the pasted output path")
    key("enter")
    wait_for(lambda: "save refused: choose an output file distinct" in screen()
             and "Save screen" in screen(), "a refused export to the open source")
    key("escape")
    wait_for(lambda: "Save screen" not in screen(), "Escape closing screen export after refusal")
    if fixture.read_bytes() != ORIGINAL:
        raise RuntimeError("The refused screen export changed the source")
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
    if window.command_arrows:
        key("super+up")
        wait_for(lambda: "00000000" in screen().partition("\n")[0], "Cmd+Up moving to the first byte")
        key("super+down")
        wait_for(lambda: "0000000A" in screen().partition("\n")[0], "Cmd+Down moving to the last byte")
        key("f5", "8", "enter")
        wait_for(lambda: "00000008" in screen().partition("\n")[0], "return to the repeated hit")
    marked_range = "Block: 00000000-0000000A"
    key("ctrl+k", "f2")
    wait_for(lambda: "Write block" in screen() and marked_range in screen(),
             "the exact marked range before editing")
    key("escape")
    wait_for(lambda: "Write block" not in screen(), "Escape from Write block")
    key("f3", "ctrl+b")
    wait_for(lambda: "INSERT" in screen().partition("\n")[0], "Ctrl+B entering Hex insert mode")
    key("ctrl+b")
    wait_for(lambda: "EDITMODE" in screen().partition("\n")[0], "Ctrl+B returning to Hex overwrite mode")
    key("a")
    wait_for(lambda: "A1 42 43" in screen(), "the pending high nibble")

    source_stamp = fixture.stat().st_mtime_ns
    body = body_cells()
    edit_caret = caret()
    captured = root / "captured.txt"
    key(window.export_key)
    wait_for(lambda: "Save screen" in screen(), "screen export over the pending nibble")
    paste(captured.name)
    key("enter")
    wait_for(lambda: captured.is_file() and "Save screen" not in screen(), "the successful screen export")
    captured_bytes = captured.read_bytes()
    captured_stamp = captured.stat().st_mtime_ns
    if b"A1 42 43" not in captured_bytes:
        raise RuntimeError("The export omitted the pending high nibble")

    destination = root / "changed.txt"
    retained = root / "retained.txt"
    destination.write_bytes(b"first output")
    key(window.export_key)
    wait_for(lambda: "Save screen" in screen(), "the second screen-export prompt")
    paste(destination.name)
    wait_for(lambda: destination.name in screen(), "the second export draft")
    key("left")
    draft_caret = caret()
    key("enter")
    wait_for(lambda: "Replace the existing file" in screen(), "the overwrite confirmation")
    destination.rename(retained)
    destination.write_bytes(b"replacement from another session")
    dest_stamp = destination.stat().st_mtime_ns
    retained_stamp = retained.stat().st_mtime_ns
    key("y")
    wait_for(lambda: "checking source identity" in screen(), "refusal after a destination identity change")
    if (destination.read_bytes() != b"replacement from another session" or
            retained.read_bytes() != b"first output" or
            destination.stat().st_mtime_ns != dest_stamp or retained.stat().st_mtime_ns != retained_stamp or
            list(root.glob(".hiewbie-screen-*"))):
        raise RuntimeError("Failed screen publication changed a destination or left a staged file")
    if destination.name not in screen() or caret() != draft_caret:
        raise RuntimeError("Failed screen publication did not restore the draft and caret")
    key("page_down")
    wait_for(lambda: "History" in screen() and captured.name in screen(), "the last successful export in History")
    key("enter")
    wait_for(lambda: "History" not in screen() and captured.name in screen(), "recalling the successful path")
    if captured.read_bytes() != captured_bytes or captured.stat().st_mtime_ns != captured_stamp:
        raise RuntimeError("Recalling the prior export changed its output")
    key("escape")
    wait_for(lambda: "Save screen" not in screen(), "Escape from the failed export")
    if body_cells() != body or caret() != edit_caret:
        raise RuntimeError("Failed screen publication changed the viewport, selection, or edit caret")
    if fixture.read_bytes() != ORIGINAL or fixture.stat().st_mtime_ns != source_stamp:
        raise RuntimeError("Failed screen publication changed the source fixture")

    if suspend:
        key(window.export_key)
        wait_for(lambda: "Save screen" in screen(), "screen export over the pending nibble")
        key("d", "r", "a", "f", "t")
        wait_for(lambda: "draft" in screen(), "the screen export draft")
        editor = int((root / "editor-pid").read_text())
        os.kill(editor, signal.SIGTSTP)
        try:
            stopped = root / "suspended"
            wait_for(lambda: stopped.exists() and stopped.stat().st_size, "the stopped editor job")
            if stopped.read_bytes() != (root / "before").read_bytes():
                raise RuntimeError(
                    f"{window.name} terminal discipline on suspend: before={(root / 'before').read_text()}; "
                    f"stopped={stopped.read_text()}"
                )
            wait_for_primary(window, "the primary screen on suspend")
            resize(100, 34)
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
    key("f2")
    wait_for(lambda: "Write block" in screen() and marked_range in screen(),
             "the same marked range after failed publication and save")
    key("escape", "f10")
    status = root / "status"
    wait_for(lambda: status.exists() and status.stat().st_size, "normal editor exit")
    if status.read_text().strip() != "0":
        raise RuntimeError("The editor quit with an unsuccessful status")
    if (root / "before").read_bytes() != (root / "after").read_bytes():
        raise RuntimeError("The editor changed the inherited terminal discipline")
    wait_for_primary(window, "the restored primary screen")
    sizes = [[80, 25], [96, 30], [23, 8], [120, 35], [96, 30]]
    if suspend:
        wait_for(lambda: "HIEWBIE TERMINAL SHELL READY" in screen(), "a working shell after exit")
        return [*sizes, [100, 34]]

    (root / "key-report-request").touch()
    wait_for(lambda: window.protocol in screen(), f"the diagnostic negotiating {window.protocol}")
    key(*window.report_keys)
    if window.private_text:
        wait_for(lambda: "text key (content omitted)" in screen(), "redaction of an Option character")
    key("z")
    wait_for(lambda: "text key (content omitted)" in screen(), "redaction of an ordinary character")
    paste("hiewbie-private-diagnostic-text")
    wait_for(lambda: "bracketed paste (content omitted)" in screen(), "the diagnostic recording redacted paste")
    key("escape", "escape")
    after_key_report = root / "after-key-report"
    wait_for(after_key_report.exists, "the restored terminal after the diagnostic")
    wait_for(lambda: "HIEWBIE TERMINAL SHELL READY" in screen(), "a working shell after the diagnostic")
    if (root / "before").read_bytes() != after_key_report.read_bytes():
        raise RuntimeError("The diagnostic changed the inherited terminal discipline")
    report = window.history()
    checks = [f"protocol {re.escape(window.protocol)}", *window.report_checks,
              r"text key \(content omitted\)", r"bracketed paste \(content omitted\)"]
    for check in checks:
        if not re.search(check, report):
            raise RuntimeError(f"The {window.name} key report missed {check}: {report}")
    if any(secret in report for secret in ("hiewbie-private-diagnostic-text", "Char('z')", *window.private_text)):
        raise RuntimeError("The diagnostic exposed ordinary text or pasted content")
    if any("VT bytes" in line for line in report.splitlines() if "content omitted" in line):
        raise RuntimeError("The diagnostic attached bytes to a redacted entry")
    return sizes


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
    frame = compare_frames(binary)
    dimensions, default_modes, keys = replay(binary)
    suspended_dimensions, inherited_modes, _ = replay(binary, suspend=True)
    shared = terminal_p0.replay(binary, KittyWindow)
    print(json.dumps({
        "schema_version": 1, "result": "passed", "source_commit": options.commit,
        "binary_sha256": binary_sha256,
        "terminal": "Kitty", "terminal_version": version,
        "shared_p0": shared,
        "system": platform.system(), "system_release": platform.mac_ver()[0] or platform.release(),
        "machine": platform.machine(), "first_frame": frame, "dimensions": dimensions,
        "nondefault_discipline_suspend_dimensions": suspended_dimensions,
        "default_terminal_modes": default_modes,
        "inherited_terminal_modes": inherited_modes,
        "input": "Kitty send-key",
        "sent_keys": KittyWindow.report_keys,
        "received_keys": keys,
        "checks": ["wide-and-combining-path", "option-alt", "bare-escape", "shift-f7", "ctrl-n-fallback",
                   "ctrl-b-insert-fallback", "tiny-and-wide-resize-during-dialog", "recoverable-export-refusal",
                   "screen-overwrite-identity-conflict", "screen-draft-and-history-after-publication-failure",
                   "screen-selection-and-edit-caret-after-publication-failure",
                   "exact-saved-bytes", "terminal-discipline", "primary-screen", "key-report-privacy-and-cleanup",
                   "key-report-shift-release-f7-f11-insert", "key-report-option-alt",
                   "key-report-option-text-redaction",
                   "nondefault-discipline", "queried-mode-restoration", "suspend-resume",
                   "resized-resume-dialog-and-pending-digit",
                   "working-shell-after-exit"] + (["cmd-up-down"] if platform.system() == "Darwin" else []),
    }))


if __name__ == "__main__":
    main()
