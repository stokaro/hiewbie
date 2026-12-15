#!/usr/bin/env python3
"""Record an NES homebrew walkthrough from the native editor at 80 by 25 cells.

See docs/nes-cartridges.md for the public ROM revision and reproduction steps.
The PTY and fixed-palette renderer are shared with the repository's other demos.
"""

import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile

from pty_smoke import DOWN, ESC, F8, PtySession, sanitized_events, write_recording
from render_plugin_demo import render_cast


def record(binary: Path, rom: Path, output: Path) -> None:
    original = rom.read_bytes()
    if original[:4] != b"NES\x1a":
        raise ValueError("The input is not an iNES or NES 2.0 cartridge")
    with tempfile.TemporaryDirectory(prefix="hiewbie-nes-demo-") as temporary:
        directory = Path(temporary)
        copy = directory / "void-lancer.nes"
        shutil.copyfile(rom, copy)
        ini = directory / "hiew8.ini"
        ini.write_text("[HiewIni 5.03]\n", encoding="utf-8")
        environment = {
            "XDG_CONFIG_HOME": str(directory / "config"),
            "XDG_STATE_HOME": str(directory / "state"),
            "XDG_CACHE_HOME": str(directory / "cache"),
        }
        with PtySession(
            binary.resolve(), copy, "NES native Code walkthrough", record=True,
            read_only=True, editor_options=("--mode", "hex", "--ini", str(ini)),
            editor_environment=environment, session_seconds=120,
        ) as session:
            session.send(F8 + b"cd", "F8, C, D  ·  Open reset code in the main editor")
            session.wait_for_screen("LDX #$40", "Reset code did not decode")
            session.send(DOWN * 4, "Down  ·  Move the ordinary Code cursor by instructions")
            session.wait_for_screen("STX $4017", "Code navigation did not advance")
            session.send(b"1", "1  ·  Follow the first qualified branch label")
            session.wait_for_screen("$801F", "Direct branch did not reach its CPU target")
            session.send(b"0", "0  ·  Return through the Code branch history")
            session.wait_for_screen("LDX #$40", "Branch return did not restore reset code")
            session.event("m", "[end]")
            session.send(ESC, "Exit Code view", expect_exit=True)
            session.finish()
            session.expect_file(original)
            events = sanitized_events(session.events, str(directory))

        cast = directory / "native.cast"
        gif = directory / "native.gif"
        write_recording(cast, events, title="Hiewbie native: NES disassembly", filename=copy.name)
        render_cast(cast, gif, title="NES cartridge · Code navigation", hold_ms=2500)
        output.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run([
            "ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-i", str(gif),
            "-fps_mode", "vfr", "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-c:v", "libx264", "-pix_fmt", "yuv420p",
            "-movflags", "+faststart", str(output),
        ], check=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--rom", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    record(args.binary, args.rom, args.output)


if __name__ == "__main__":
    main()
