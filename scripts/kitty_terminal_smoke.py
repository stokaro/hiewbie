#!/usr/bin/env python3
"""Exercise native hiewbie through a private Kitty application window."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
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
exec sleep 30
"""


def wait_for(predicate, description: str) -> None:
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(0.06)
    raise RuntimeError(f"Timed out waiting for {description}")


def replay(binary: Path) -> list[list[int]]:
    # Keep the Unix socket path below the system limit, including on macOS.
    with tempfile.TemporaryDirectory(prefix="hiewbie-kitty-", dir="/tmp") as directory:
        root = Path(directory)
        fixture = root / "пример.bin"
        fixture.write_bytes(ORIGINAL)
        address = f"unix:{root / 'socket'}"
        environment = dict(os.environ, KITTY_CONFIG_DIRECTORY=directory, XDG_CACHE_HOME=directory)
        process = subprocess.Popen([
            "kitty", "--config", "NONE", "--start-as", "minimized", "--listen-on", address,
            "-o", "allow_remote_control=socket-only", "-o", "remember_window_size=no",
            "-o", "initial_window_width=80c", "-o", "initial_window_height=25c",
            "--directory", directory, "/bin/sh", "-c", EDITOR_SESSION, "hiewbie-kitty",
            str(binary), fixture.name,
        ], env=environment, stdout=subprocess.DEVNULL)
        try:
            wait_for((root / "socket").is_socket, "the private Kitty control socket")
            return exercise(root, fixture, address)
        finally:
            if process.poll() is None:
                process.terminate()
            try:
                process.wait(timeout=4)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


def exercise(root: Path, fixture: Path, address: str) -> list[list[int]]:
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
    key("f3", "a", "5")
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
    print(json.dumps({
        "result": "passed", "source_commit": options.commit,
        "binary_sha256": binary_sha256,
        "terminal": "Kitty", "terminal_version": version,
        "system": platform.system(), "system_release": platform.mac_ver()[0] or platform.release(),
        "machine": platform.machine(), "dimensions": dimensions,
        "input": "Kitty send-key",
        "checks": ["unicode-path", "option-alt", "bare-escape", "shift-f7", "ctrl-n-fallback",
                   "resize-during-dialog", "exact-saved-bytes", "terminal-discipline", "primary-screen"],
    }))


if __name__ == "__main__":
    main()
