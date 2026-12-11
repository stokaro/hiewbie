"""Record what iTerm2 sends for the first keys after a change of the keyboard mode."""
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent / "scripts"))
import macos_terminal_smoke as smoke  # noqa: E402

RECORDER = r'''
import os, pathlib, select, sys, time, tty
tty.setraw(0)
root = pathlib.Path(".")
log = open("log", "a", buffering=1)
start = time.monotonic()
done = set()
(root / "ready").touch()
while not (root / "release").exists():
    for path in sorted(root.glob("send-*")):
        if path.name not in done:
            done.add(path.name)
            data = path.read_bytes()
            os.write(1, data)
            log.write(f"{time.monotonic() - start:7.3f} {path.name} out {data!r}\n")
    if select.select([0], [], [], 0.05)[0]:
        log.write(f"{time.monotonic() - start:7.3f} in  {os.read(0, 4096)!r}\n")
'''

CASES = {
    "legacy": [b"", "escape", "escape"],
    "flags 15": [b"\x1b[>15u", "escape", "escape"],
    "flags 1": [b"\x1b[>1u", "escape", "escape"],
    "flags 3": [b"\x1b[>3u", "escape", "escape"],
    "flags 5": [b"\x1b[>5u", "escape", "escape"],
    "flags 9": [b"\x1b[>9u", "escape", "escape"],
    "15 then shift": [b"\x1b[>15u", "left_shift", "escape", "escape"],
    "15 then letter": [b"\x1b[>15u", "b", "k", "escape"],
    "15 then f2": [b"\x1b[>15u", "f2", "f2", "escape"],
    "15 twice": [b"\x1b[>15u", b"\x1b[=15;1u", "escape", "escape"],
    "15 and query": [b"\x1b[>15u\x1b[?u", "escape", "escape"],
    "legacy key first": [b"", "b", b"\x1b[>15u", "escape", "escape"],
    "pop and push": [b"\x1b[>15u", "escape", "escape", b"\x1b[<1u", "b", b"\x1b[>15u", "escape", "escape"],
    "alternate first": [b"\x1b[?1049h\x1b[>15u", "escape", "escape"],
    "alternate last": [b"\x1b[>15u\x1b[?1049h", "escape", "escape"],
}


def run(name, steps):
    with tempfile.TemporaryDirectory(prefix="hiewbie-keys-", dir="/tmp") as directory:
        root = Path(directory)
        (root / "recorder.py").write_text(RECORDER)
        smoke.ITerm2.loses_first_press = False
        window = smoke.ITerm2(root, [sys.executable, "recorder.py"])
        try:
            deadline = time.monotonic() + 10
            while not (root / "ready").exists() and time.monotonic() < deadline:
                time.sleep(0.1)
            time.sleep(0.5)
            for index, step in enumerate(steps):
                if isinstance(step, bytes):
                    if step:
                        temporary = root / "pending"
                        temporary.write_bytes(step)
                        temporary.rename(root / f"send-{index:02}")
                else:
                    with (root / "log").open("a") as log:
                        log.write(f"        press {step}\n")
                    window.key(step)
                time.sleep(0.7)
        finally:
            text = (root / "log").read_text() if (root / "log").exists() else "no log"
            window.close()
    print(f"CASE {name}\n{text}", flush=True)


for name, steps in CASES.items():
    try:
        run(name, steps)
    except Exception as error:  # noqa: BLE001
        print(f"CASE {name} failed: {error}", flush=True)
