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
        data = os.read(0, 4096)
        log.write(f"{time.monotonic() - start:7.3f} in  {data!r}\n")
        count = globals().get("count", 0) + 1
        os.write(1, b"\x1b[HCOUNT=%d " % count)
'''

CASES = {
    "no resize": [b"\x1b[>15u", "home", "b", "escape", "escape"],
    "one resize": [b"\x1b[>15u", "home", "b", (96, 30), "escape", "escape"],
    "three resizes": [b"\x1b[>15u", "home", "b", (23, 8), (120, 35), (96, 30), "escape", "escape"],
    "letter after a resize": [b"\x1b[>15u", "home", "b", (96, 30), "k", "k", "escape", "escape"],
    "pause after a resize": [b"\x1b[>15u", "home", "b", (96, 30), 4.0, "escape", "escape"],
    "pause without a resize": [b"\x1b[>15u", "home", "b", 4.0, "escape", "escape"],
    "many letters": [b"\x1b[>15u", "home", "4", "1", "4", "2", "4", "3", "escape", "escape"],
    "legacy resize": [b"", "home", "b", (96, 30), "escape", "escape"],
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
                elif isinstance(step, float):
                    time.sleep(step)
                elif isinstance(step, tuple):
                    with (root / "log").open("a") as log:
                        log.write(f"        resize {step}\n")
                    window.resize(*step)
                else:
                    with (root / "log").open("a") as log:
                        log.write(f"        press {step}\n")
                    window.key(step)
                    time.sleep(0.7)
                    with (root / "log").open("a") as log:
                        log.write(f"        shown {window.screen().strip()[:12]!r}\n")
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
