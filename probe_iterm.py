"""Which plain keys iTerm2 sends for each set of Kitty flags, and in which order."""
import os, subprocess, sys, time
from pathlib import Path
OUT = Path(sys.argv[1]).resolve(); OUT.mkdir(parents=True, exist_ok=True)
RAW = r'''
import os, sys, termios, tty, time, select
fd = sys.stdin.fileno(); old = termios.tcgetattr(fd); tty.setraw(fd)
out = open(sys.argv[1], "w", buffering=1); flags = int(sys.argv[2])
if flags: os.write(1, b"\x1b[>%du" % flags)
out.write("ready\n"); end = time.time() + 60
while time.time() < end and not os.path.exists(sys.argv[1] + ".stop"):
    if select.select([fd], [], [], 0.1)[0]:
        data = os.read(fd, 256); out.write(repr(data) + "\n"); os.write(1, repr(data).encode() + b"\r\n")
os.write(1, b"\x1b[<u"); termios.tcsetattr(fd, termios.TCSANOW, old)
'''
(OUT / "raw.py").write_text(RAW)
def script(*lines):
    r = subprocess.run(["osascript", *(a for line in lines for a in ("-e", line))], capture_output=True, text=True, timeout=40)
    if r.returncode: print("osascript failed:", r.stderr.strip(), flush=True)
    return r.stdout.strip()
KEYS = {"Esc": 53, "F1": 122, "F3": 99, "F5": 96, "F7": 98, "F10": 109, "Up": 126, "Insert": 114, "Enter": 36, "P": 35}
ORDERS = (("Esc", "F5", "Up", "Esc", "F5", "F1", "F3", "F7", "F10", "P", "Esc", "F5", "Insert", "Enter", "Esc"),
          ("Up", "Esc", "F5", "F1"))
for flags in (0, 1, 2, 3, 4, 5, 7, 8, 9, 11, 12, 13, 15):
    for number, order in enumerate(ORDERS):
        if number and flags not in (0, 15): continue
        log = OUT / f"flags-{flags}-{number}.txt"; run = OUT / "run.sh"
        run.write_text(f"#!/bin/sh\nexec python3 '{OUT}/raw.py' '{log}' {flags}\n"); run.chmod(0o755)
        window = script('tell application id "com.googlecode.iterm2"', "activate",
                        f'set opened to (create window with default profile command "{run}")', "select opened", "id of opened", "end tell")
        for _ in range(100):
            if log.exists() and "ready" in log.read_text(): break
            time.sleep(0.1)
        time.sleep(1.5)
        line = []; seen = len(log.read_text())
        for name in order:
            script('tell application "System Events"', f"key code {KEYS[name]}", "end tell"); time.sleep(0.25)
            text = log.read_text(); line.append(f"{name}={' '.join(text[seen:].split()) or '-'}"); seen = len(text)
        print(f"flags {flags} order {number}: " + " | ".join(line), flush=True)
        if flags == 15: subprocess.run(["screencapture", "-x", str(OUT / f"screen-{number}.png")])
        Path(str(log) + ".stop").touch(); time.sleep(0.6)
