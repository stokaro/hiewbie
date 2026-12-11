"""Run the editor in iTerm2 behind a proxy that records its input."""
import subprocess, sys, time
from pathlib import Path
OUT = Path(sys.argv[1]).resolve(); OUT.mkdir(parents=True, exist_ok=True); BINARY = Path(sys.argv[2]).resolve()
(OUT / "frame.bin").write_bytes(bytes(range(256)) * 2)
PROXY = r'''
import fcntl, os, pty, select, sys, termios, time, tty
log = open(sys.argv[1], "w", buffering=1); start = time.time()
def note(kind, data): log.write(f"{time.time() - start:7.3f} {kind} {data!r}\n")
pid, master = pty.fork()
if pid == 0: os.execv(sys.argv[2], sys.argv[2:])
fcntl.ioctl(master, termios.TIOCSWINSZ, fcntl.ioctl(0, termios.TIOCGWINSZ, b"\0" * 8))
old = termios.tcgetattr(0); tty.setraw(0)
try:
    while True:
        ready = select.select([0, master], [], [])[0]
        if 0 in ready: data = os.read(0, 4096); note("in ", data); os.write(master, data)
        if master in ready:
            data = os.read(master, 65536)
            if not data: break
            note("out", data[:60]); os.write(1, data)
except OSError as error: note("end", str(error))
termios.tcsetattr(0, termios.TCSANOW, old); note("end", os.waitpid(pid, 0)[1])
'''
(OUT / "proxy.py").write_text(PROXY)
def script(*lines):
    r = subprocess.run(["osascript", *(a for line in lines for a in ("-e", line))], capture_output=True, text=True, timeout=40)
    return r.stdout.strip() or r.stderr.strip()
def events(*lines): return script('tell application "System Events"', *lines, "end tell")
for number, (proxy, pause) in enumerate(((True, 0), (True, 3), (False, 0), (False, 3), (True, 0))):
    log = OUT / f"proxy-{number}.txt"; run = OUT / f"run-{number}.sh"; done = OUT / f"done-{number}"
    command = f"python3 '{OUT}/proxy.py' '{log}' '{BINARY}'" if proxy else f"'{BINARY}'"
    run.write_text(f"#!/bin/sh\ncd '{OUT}'\n{command} --state ./state-{number}.json --mode hex frame.bin\ntouch '{done}'\nsleep 5\n"); run.chmod(0o755)
    window = script('tell application id "com.googlecode.iterm2"', "activate",
                    f'set opened to (create window with default profile command "{run}")', "select opened", "id of opened", "end tell")
    for _ in range(100):
        shown = script('tell application id "com.googlecode.iterm2"', f"contents of current session of window id {window}", "end tell")
        if "00000110" in shown: break
        time.sleep(0.1)
    time.sleep(pause)
    result = []
    for attempt in range(6):
        focus = events('tell (first application process whose frontmost is true)', 'name & " / " & (value of attribute "AXRole" of (value of attribute "AXFocusedUIElement"))', "end tell")
        events("key code 53"); time.sleep(0.7)
        result.append(f"{focus}: {'closed' if done.exists() else 'open'}")
        if done.exists(): break
    print(f"{number} proxy={proxy} pause={pause}: {result}", flush=True)
    subprocess.run(["screencapture", "-x", str(OUT / f"screen-{number}.png")])
    if log.exists(): print(log.read_text()[-2500:], flush=True)
    subprocess.run(["pkill", "-x", "hiewbie"]); time.sleep(1)
