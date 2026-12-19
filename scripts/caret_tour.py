#!/usr/bin/env python3
"""Drive hiewbie through the caret states in the terminal that runs this script.

Build a release binary, then run the script directly in the desktop terminal
under test (Terminal.app, iTerm2, GNOME Terminal, Konsole, ...):
    cargo build --package hiewbie --release --locked
    python3 scripts/caret_tour.py --binary target/release/hiewbie --label "Terminal.app"

The script starts hiewbie on a pseudo-terminal and copies its output to this
terminal unchanged, so this terminal draws hiewbie's caret itself. It sends
the keys for each state and then waits. While it waits, the window title
names the state and what HIEW 8.63 shows there. Take a screenshot of the
window, watch the caret for a few seconds to see whether it blinks, and press
Space for the next state. Keys pressed while it waits never reach hiewbie;
q stops early. The input file is generated in a temporary directory and
removed afterwards. See docs/evidence/terminal-acceptance.md for what to
record.
"""

from __future__ import annotations

import argparse
import fcntl
import os
import pty
import select
import signal
import struct
import sys
import tempfile
import termios
import time
import tty
from pathlib import Path

WIDTH, HEIGHT = 80, 25
ESC = b"\x1b"
F1 = b"\x1bOP"
F3 = b"\x1bOR"
F5 = b"\x1b[15~"
F7 = b"\x1b[18~"
F10 = b"\x1b[21~"
ENTER = b"\r"

# (state, keys that lead to it, what the Windows console shows in HIEW 8.63).
# Each key is written separately: Esc followed at once by another key would
# arrive as Alt plus that key.
STATES = [
    ("Hex view", (), "no caret"),
    ("Hex edit (F3)", (F3,), "caret at column 13, row 1"),
    ("Help over Hex edit (F1)", (F1,), "no caret"),
    ("Hex edit after Help (Esc)", (ESC,), "caret back at column 13, row 1"),
    ("Decode edit (Esc, Enter, F3)", (ESC, ENTER, F3), "caret at column 12, row 1"),
    ("Help over Decode edit (F1)", (F1,), "no caret"),
    ("Decode edit after Help (Esc)", (ESC,), "caret back at column 12, row 1"),
    ("Search (Esc, F7)", (ESC, F7), "caret at column 13, row 13"),
    ("Help over Search (F1)", (F1,), "no caret"),
    ("Search after Help (Esc)", (ESC,), "caret back at column 13, row 13"),
    ("Goto (Esc, F5)", (ESC, F5), "caret at column 1, row 1"),
    ("Help over Goto (F1)", (F1,), "ignores F1 in Goto"),
    ("Goto after Help (Esc)", (ESC,), "caret back at column 1, row 1"),
]
KEY_GAP = 0.3  # seconds between keys, longer than any Esc-prefix timeout
SETTLE = 1.0  # seconds of quiet output before a state counts as drawn
RESIZE_WAIT = 3.0  # seconds to wait for the window to take the 80x25 size


def title(text: str) -> None:
    os.write(sys.stdout.fileno(), b"\x1b]0;" + text.encode() + b"\x07")


def relay(master: int, until: float) -> bool:
    """Copy hiewbie output until `until` or SETTLE seconds of quiet; False on exit."""
    quiet_since = time.monotonic()
    while True:
        now = time.monotonic()
        if now >= until and now - quiet_since >= SETTLE:
            return True
        ready, _, _ = select.select([master], [], [], 0.05)
        if master in ready:
            try:
                data = os.read(master, 65536)
            except OSError:
                return False
            if not data:
                return False
            os.write(sys.stdout.fileno(), data)
            quiet_since = time.monotonic()


def wait_for_owner(master: int) -> bool:
    """Keep relaying while waiting for Space (next) or q (stop)."""
    while True:
        ready, _, _ = select.select([master, sys.stdin.fileno()], [], [], 0.1)
        if master in ready:
            try:
                data = os.read(master, 65536)
            except OSError:
                return False
            if not data:
                return False
            os.write(sys.stdout.fileno(), data)
        if sys.stdin.fileno() in ready:
            key = os.read(sys.stdin.fileno(), 64)
            if key in (b" ", b"\r", b"\n"):
                return True
            if key in (b"q", b"Q"):
                return False


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--label", default=os.environ.get("TERM_PROGRAM", "terminal"))
    args = parser.parse_args()
    if not sys.stdin.isatty() or not sys.stdout.isatty():
        print("Run this script directly in the terminal under test.", file=sys.stderr)
        return 2
    binary = args.binary.resolve()
    if not os.access(binary, os.X_OK):
        print(f"Not an executable: {binary}", file=sys.stderr)
        return 2

    # Ask the window for 80x25, then check.
    os.write(sys.stdout.fileno(), b"\x1b[8;%d;%dt" % (HEIGHT, WIDTH))
    # Terminal.app animates the resize and reports the new size only after it.
    deadline = time.monotonic() + RESIZE_WAIT
    size = os.get_terminal_size()
    while (size.columns, size.lines) != (WIDTH, HEIGHT) and time.monotonic() < deadline:
        time.sleep(0.1)
        size = os.get_terminal_size()
    if (size.columns, size.lines) != (WIDTH, HEIGHT):
        print(f"The window is {size.columns}x{size.lines}. Resize it to {WIDTH}x{HEIGHT} "
              "and run the script again.")
        return 2
    print(f"{args.label}: {len(STATES)} states. Before you start, note the profile's "
          "cursor shape and whether it blinks.")
    print("At each state the window title names it. Take a screenshot of the window, "
          "watch the caret for a few seconds to see whether it blinks, then press Space. "
          "q stops. Press Space to begin.")
    saved = termios.tcgetattr(sys.stdin.fileno())
    tty.setraw(sys.stdin.fileno())
    try:
        if os.read(sys.stdin.fileno(), 64) in (b"q", b"Q"):
            return 1
        with tempfile.TemporaryDirectory(prefix="caret-tour-") as root:
            sample = Path(root) / "caret.bin"
            # The same generated 4,096-byte x86 file as the earlier caret records.
            sample.write_bytes(bytes(range(256)) * 16)
            pid, master = pty.fork()
            if pid == 0:
                os.execv(str(binary), [str(binary), "--mode=hex", str(sample)])
            fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", HEIGHT, WIDTH, 0, 0))
            stopped = False
            for index, (state, keys, reference) in enumerate(STATES, 1):
                for key in keys:
                    os.write(master, key)
                    if not relay(master, time.monotonic() + KEY_GAP):
                        stopped = True
                        break
                if stopped or not relay(master, time.monotonic() + 0.5):
                    stopped = True
                    break
                title(f"{index}/{len(STATES)} {state} (HIEW: {reference}). "
                      "Screenshot, then Space")
                if not wait_for_owner(master):
                    stopped = True
                    break
            # Close any dialog and leave through F10, then show the shell cursor.
            for key in (ESC, ESC, F10):
                try:
                    os.write(master, key)
                except OSError:
                    break
                relay(master, time.monotonic() + KEY_GAP)
            try:
                os.waitpid(pid, 0)
            except ChildProcessError:
                pass
            except KeyboardInterrupt:
                os.kill(pid, signal.SIGTERM)
    finally:
        termios.tcsetattr(sys.stdin.fileno(), termios.TCSADRAIN, saved)
    title("After exit: the terminal's own cursor")
    print("\r\nhiewbie exited. Take a last screenshot of the prompt cursor below, then "
          "send the screenshots and the profile's cursor settings."
          + (" (stopped early)" if stopped else ""))
    return 0


if __name__ == "__main__":
    sys.exit(main())
