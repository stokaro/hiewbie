"""Run the first part of the iTerm2 replay behind a proxy that records the input."""
import os, sys, time
from pathlib import Path
sys.path.insert(0, "scripts")
import kitty_terminal_smoke as scenario
import macos_terminal_smoke as smoke
OUT = Path(sys.argv[1]).resolve(); OUT.mkdir(parents=True, exist_ok=True); BINARY = Path(sys.argv[2]).resolve()
PROXY = r'''
import fcntl, os, pty, select, signal, sys, termios, time, tty
log = open(sys.argv[1], "w", buffering=1); start = time.time()
def note(kind, data): log.write(f"{time.time() - start:7.3f} {kind} {data!r}\n")
pid, master = pty.fork()
if pid == 0: os.execv(sys.argv[2], sys.argv[2:])
def size(*_):
    value = fcntl.ioctl(0, termios.TIOCGWINSZ, b"\0" * 8)
    fcntl.ioctl(master, termios.TIOCSWINSZ, value); note("size", value)
size(); signal.signal(signal.SIGWINCH, size)
old = termios.tcgetattr(0); tty.setraw(0)
try:
    while True:
        ready = select.select([0, master], [], [])[0]
        if 0 in ready: data = os.read(0, 4096); note("in %.3f" % time.time(), data); os.write(master, data)
        if master in ready:
            data = os.read(master, 65536)
            if not data: break
            note("out", (len(data), data[:80])); os.write(1, data)
except OSError as error: note("end", str(error))
termios.tcsetattr(0, termios.TCSANOW, old); code = os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]); note("end", code); sys.exit(code)
'''
(OUT / "proxy.py").write_text(PROXY)
expected = scenario.first_frame(BINARY)
scenario.first_frame = lambda binary: expected
class Logged(smoke.ITerm2):
    def key(self, *keys):
        print(f"   {time.time():.3f} press {keys}", flush=True); super().key(*keys)
class Pause(Logged):
    def key(self, *keys):
        if keys != ("enter",): time.sleep(2)
        super().key(*keys)
class NoPrompt(Logged):
    loses_first_press = False
class Twice(Logged):
    def key(self, *keys):
        if keys == ("enter",): return super().key(*keys)
        for _ in range(4):
            super().key(*keys); time.sleep(1.5)
            shown = self.screen().strip().splitlines()
            print("   after a key:", shown[:1], flush=True)
            if shown[:1] == ["BEFORE"]: return
plain_wait = scenario.wait_for
windows = []
class Kept(Logged):
    def __init__(self, *arguments):
        windows.append(self); super().__init__(*arguments)
    def resize(self, width, height):
        print(f"   {time.time():.3f} resize {width}x{height}", flush=True); super().resize(width, height)
def wait_for(predicate, description):
    try:
        plain_wait(predicate, description)
    except RuntimeError:
        for pause in (0, 1, 4):
            time.sleep(pause)
            print(f"   {time.time():.3f} {description}: {predicate()}", flush=True)
            print("      " + "\n      ".join(line.rstrip() for line in windows[-1].screen().splitlines() if line.strip())[:3000], flush=True)
        raise
    print(f"   {time.time():.3f} done: {description}", flush=True)
scenario.wait_for = wait_for
for number in range(3):
    log = OUT / f"log-{number}.txt"; wrapper = OUT / f"hiewbie-{number}"
    wrapper.write_text(f"#!/bin/sh\nexec python3 '{OUT}/proxy.py' '{log}' '{BINARY}' \"$@\"\n"); wrapper.chmod(0o755)
    os.environ["HIEWBIE_SCREENSHOTS"] = str(OUT)
    Kept.loses_first_press = True
    print(f"== {number}", flush=True)
    try:
        scenario.replay(wrapper, Kept); print("   passed", flush=True)
    except Exception as error:
        print("   failed:", str(error)[:300], flush=True)
    if log.exists():
        print("\n".join(line[:150] for line in log.read_text().splitlines()[:400] if " out " not in line), flush=True)
