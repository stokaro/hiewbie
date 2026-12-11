"""Record the bytes that a macOS terminal application sends for real key events."""
import json, os, subprocess, sys, time
from pathlib import Path

APP, OUT = sys.argv[1], Path(sys.argv[2]).resolve()
OUT.mkdir(parents=True, exist_ok=True)
RAW = r'''
import os, sys, termios, tty, time, select
fd = sys.stdin.fileno(); old = termios.tcgetattr(fd); tty.setraw(fd)
out = open(sys.argv[1], "w", buffering=1)
def answer(query):
    os.write(1, query); data = b""; end = time.time() + 0.5
    while time.time() < end:
        if select.select([fd], [], [], 0.1)[0]: data += os.read(fd, 256)
    return data
out.write("env " + repr({k: os.environ.get(k) for k in ("TERM", "TERM_PROGRAM", "TERM_PROGRAM_VERSION", "LC_TERMINAL", "COLORTERM", "LANG")}) + "\n")
for name, query in (("kitty", b"\x1b[?u"), ("da1", b"\x1b[c"), ("xtversion", b"\x1b[>q"), ("cursor", b"\x1bP$q q\x1b\\"),
                    *((f"mode{m}", b"\x1b[?%d$p" % m) for m in (25, 1049, 2004, 1004, 1002, 1006))):
    out.write(f"query {name} {answer(query)!r}\n")
if len(sys.argv) > 2 and sys.argv[2] == "kitty":
    os.write(1, b"\x1b[>15u"); out.write(f"query pushed {answer(bytes([27]) + b'[?u')!r}\n")
out.write("ready\n")
end = time.time() + 150
while time.time() < end:
    if select.select([fd], [], [], 0.2)[0]:
        data = os.read(fd, 256)
        out.write(repr(data) + "\n"); os.write(1, repr(data).encode() + b"\r\n")
        if data.endswith(b"q"): break
os.write(1, b"\x1b[<u")
termios.tcsetattr(fd, termios.TCSANOW, old)
'''
(OUT / "raw.py").write_text(RAW)

def script(*lines, check=True):
    args = [a for line in lines for a in ("-e", line)]
    r = subprocess.run(["osascript", *args], capture_output=True, text=True, timeout=40)
    if r.returncode and check: print("osascript failed:", lines, r.stderr.strip(), flush=True)
    return r.stdout.strip()

def events(command): return script('tell application "System Events"', command, "end tell")

F = dict(zip(range(1, 13), (122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111)))
KEYS = {f"F{n}": code for n, code in F.items()}
KEYS |= {"Up": 126, "Down": 125, "Left": 123, "Right": 124, "Home": 115, "End": 119, "PageUp": 116, "PageDown": 121,
         "Insert": 114, "Delete": 117, "Backspace": 51, "Enter": 36, "Tab": 48, "P": 35, "R": 15, "B": 11, "N": 45, "T": 17, "S": 1, "K": 40, "G": 5}

def run(kitty):
    log = OUT / ("keys-kitty.txt" if kitty else "keys.txt")
    shell = OUT / "run.sh"
    shell.write_text(f"#!/bin/sh\nexec python3 '{OUT}/raw.py' '{log}' {'kitty' if kitty else ''}\n"); shell.chmod(0o755)
    if APP == "Terminal":
        script('tell application "Terminal"', "activate", f'do script "exec {shell}"', "end tell")
    else:
        script('tell application id "com.googlecode.iterm2"', "activate",
               f'create window with default profile command "{shell}"', "end tell")
    for _ in range(100):
        if log.exists() and "ready" in log.read_text(): break
        time.sleep(0.2)
    else:
        print("no session"); subprocess.run(["screencapture", "-x", str(OUT / "failed.png")]); return
    time.sleep(1)
    result = {}
    seen = len(log.read_text())
    for modifier in ("", "shift", "control", "option", "command"):
        for name, code in KEYS.items():
            # Control with F1 to F8 moves the focus to the menu bar or the Dock.
            if modifier == "control" and name.startswith("F"): continue
            if modifier == "command" and name not in ("Up", "Down", "Left", "Right", "Home", "End"): continue
            if modifier == "" and name in "PRBNTSKG": continue
            if (modifier, name) in (("control", "Up"), ("control", "Down"), ("control", "Left"), ("control", "Right")): pass
            using = f" using {{{modifier} down}}" if modifier else ""
            events(f"key code {code}{using}")
            time.sleep(0.12)
            text = log.read_text(); new = text[seen:].splitlines(); seen = len(text)
            result[f"{modifier}+{name}" if modifier else name] = new
            front = None
    print(json.dumps({"app": APP, "kitty": kitty, "keys": result}, indent=0), flush=True)
    print(log.read_text().split("ready")[0], flush=True)
    print("front:", events("get name of first application process whose frontmost is true"))
    subprocess.run(["screencapture", "-x", str(OUT / f"screen-{kitty}.png")])
    events('keystroke "q"'); time.sleep(1)

run(False)
run(True)
