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
import unicodedata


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
print("HIEWBIE KITTY SMOKE PRIMARY", flush=True)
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

subprocess.run(["/bin/sh", "-c", "printf 'HIEWBIE KITTY SHELL READY\\n'"], check=True)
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


def replay(binary: Path, *, suspend: bool = False) -> tuple[list[list[int]], dict]:
    # Keep the Unix socket path below the system limit, including on macOS.
    with tempfile.TemporaryDirectory(prefix="hiewbie-kitty-", dir="/tmp") as directory:
        root = Path(directory)
        fixture = root / FILENAME
        fixture.write_bytes(ORIGINAL)
        address = f"unix:{root / 'socket'}"
        environment = dict(os.environ, KITTY_CONFIG_DIRECTORY=directory, XDG_CACHE_HOME=directory)
        process = subprocess.Popen([
            "kitty", "--config", "NONE", "--start-as", "minimized", "--listen-on", address,
            "-o", "allow_remote_control=socket-only", "-o", "remember_window_size=no",
            "-o", "macos_quit_when_last_window_closed=yes",
            "-o", "initial_window_width=80c", "-o", "initial_window_height=25c",
            "--directory", directory, sys.executable, "-c", TERMINAL_SESSION,
            str(binary), fixture.name, "suspend" if suspend else "default",
        ], env=environment, stdout=subprocess.DEVNULL)
        try:
            wait_for((root / "socket").is_socket, "the private Kitty control socket")
            dimensions = exercise(root, fixture, address, suspend=suspend)
            modes = verify_inherited_modes(root, suspend=suspend)
            (root / "release").touch()
            if process.wait(timeout=4) != 0:
                raise RuntimeError("The isolated Kitty session did not exit cleanly")
            return dimensions, modes
        finally:
            if process.poll() is None:
                process.terminate()
            try:
                process.wait(timeout=4)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


def verify_inherited_modes(root: Path, *, suspend: bool) -> dict:
    stages = ("before", "suspended", "after") if suspend else ("before", "after", "after-key-report")
    observations = {
        stage: json.loads((root / f"modes-{stage}").read_text())
        for stage in stages
    }
    initial = observations["before"]
    if not any(value is not None for value in initial.values()):
        raise RuntimeError("Kitty did not report any inherited terminal state")
    expected = ({"cursor_visible": False, "cursor_style": 5, "bracketed_paste": True} if suspend else
                {"cursor_visible": True, "alternate_screen": False, "bracketed_paste": False})
    for setting, desired in expected.items():
        if initial[setting] is not None and initial[setting] != desired:
            raise RuntimeError(f"Kitty did not apply the inherited {setting} setting")
    for stage in stages[1:]:
        if initial != observations[stage]:
            raise RuntimeError(f"Kitty changed inherited terminal state: {observations}")
    return observations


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

    def body_cells() -> list[str]:
        # Compare character cells and their colors without the status and key bar.
        return control("get-text", "--match", match, "--ansi").splitlines()[:-2]

    def caret() -> tuple[str, str]:
        positions = re.findall(r"\x1b\[(\d+);(\d+)H", control("get-text", "--match", match, "--add-cursor"))
        if not positions:
            raise RuntimeError("Kitty did not report a cursor position")
        return positions[-1]

    def key(*keys: str) -> None:
        for value in keys:
            control("send-key", "--match", match, value)

    def resize(width: int, height: int) -> None:
        control("resize-os-window", "--match", match, "--width", str(width), "--height", str(height))
        try:
            wait_for(lambda: dimensions() == [width, height], f"a {width} by {height} Kitty viewport")
        except RuntimeError as error:
            raise RuntimeError(f"Kitty reported {dimensions()} after requesting {width}x{height}") from error

    def paste(text: str) -> None:
        control("send-text", "--match", match, "--bracketed-paste", "auto", text)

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
    key("alt+p")
    wait_for(lambda: "Save screen" in screen(), "Option/Alt+P opening screen export")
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
    if platform.system() == "Darwin":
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
    key("alt+p")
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
    key("alt+p")
    wait_for(lambda: "Save screen" in screen(), "the second screen-export prompt")
    paste(destination.name)
    wait_for(lambda: destination.name in screen(), "the second export draft")
    key("left")
    draft_caret = caret()
    key("enter")
    wait_for(lambda: "Y replaces" in screen(), "the overwrite confirmation")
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
                raise RuntimeError(
                    f"Kitty terminal discipline on suspend: before={(root / 'before').read_text()}; "
                    f"stopped={stopped.read_text()}"
                )
            wait_for(lambda: "HIEWBIE KITTY SMOKE PRIMARY" in screen(), "the primary screen on suspend")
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
    wait_for(lambda: "HIEWBIE KITTY SMOKE PRIMARY" in screen(), "the restored primary screen")
    sizes = [[80, 25], [96, 30], [23, 8], [120, 35], [96, 30]]
    if suspend:
        wait_for(lambda: "HIEWBIE KITTY SHELL READY" in screen(), "a working shell after exit")
        return [*sizes, [100, 34]]

    (root / "key-report-request").touch()
    wait_for(lambda: "Kitty (CSI-u)" in screen(), "the diagnostic negotiating Kitty keyboard input")
    key("left_shift", "shift+f7", "alt+p", "f11", "insert", "alt+é")
    wait_for(lambda: "text key (content omitted)" in screen(), "redaction of an Option character")
    key("z")
    paste("hiewbie-private-diagnostic-text")
    wait_for(lambda: "bracketed paste (content omitted)" in screen(), "the diagnostic recording redacted paste")
    key("escape", "escape")
    after_key_report = root / "after-key-report"
    wait_for(after_key_report.exists, "the restored terminal after the diagnostic")
    wait_for(lambda: "HIEWBIE KITTY SHELL READY" in screen(), "a working shell after the diagnostic")
    if (root / "before").read_bytes() != after_key_report.read_bytes():
        raise RuntimeError("The diagnostic changed the inherited terminal discipline")
    report = control("get-text", "--match", match, "--extent", "all")
    checks = [r"protocol Kitty \(CSI-u\)", r"code=Modifier\(LeftShift\)[^\n]+kind=Release",
              r"code=F\(7\)[^\n]+SHIFT", r"code=Char\('p'\)[^\n]+ALT", r"code=F\(11\)",
              r"code=Insert", r"text key \(content omitted\)", r"bracketed paste \(content omitted\)"]
    for check in checks:
        if not re.search(check, report):
            raise RuntimeError(f"Kitty key report missed {check}")
    if any(secret in report for secret in ("hiewbie-private-diagnostic-text", "Char('z')", "Char('é')")):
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
    dimensions, default_modes = replay(binary)
    suspended_dimensions, inherited_modes = replay(binary, suspend=True)
    print(json.dumps({
        "schema_version": 1, "result": "passed", "source_commit": options.commit,
        "binary_sha256": binary_sha256,
        "terminal": "Kitty", "terminal_version": version,
        "system": platform.system(), "system_release": platform.mac_ver()[0] or platform.release(),
        "machine": platform.machine(), "dimensions": dimensions,
        "nondefault_discipline_suspend_dimensions": suspended_dimensions,
        "default_terminal_modes": default_modes,
        "inherited_terminal_modes": inherited_modes,
        "input": "Kitty send-key",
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
