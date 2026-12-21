#!/usr/bin/env python3
"""Replay HIEW 8.63 Decode mask observations in a packaged CLI and Unix PTY."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


FIXTURES = Path(__file__).resolve().parents[1] / "tests" / "fixtures" / "h19-forward-masks.json"


def check_terminal(binary: Path, path: Path, row: dict, width: int, height: int,
                   environment: dict[str, str]) -> None:
    # Keep the CLI replay usable on hosts without Unix PTYs.
    from pty_smoke import ESC, F7, F10, SHIFT_F7, PtySession

    mask = row["mask"]
    options = ("--mode", "decode", "--offset", "0", "--arch", "x86-16",
               "--raw", "--kbd-flush", "off")
    original, stamp = path.read_bytes(), path.stat().st_mtime_ns
    with PtySession(binary, path, f"H19 {mask!r} at {width}x{height}",
                    editor_options=options, editor_environment=environment) as session:
        if width != 80:
            session.resize(width, height)

        def screen(marker: str):
            return session.wait_for_screen(marker, f"missing {marker!r}", width=width, height=height)

        def selected(offset: int) -> None:
            title = f"{offset:08X}│"
            frame = screen(title)
            alerts = ("CodeSize", "Target not found", "Illegal instruction", "CommandSelect")
            if title not in frame.lines()[0] or any(frame.contains(text) for text in alerts):
                session.fail(f"expected Decode at {offset:X}h")

        session.send(F7 + F7, "Open F7 Asm", expect_output=b"CodeSize")
        session.send(mask.encode("ascii"), "Enter mask")
        if not screen(mask).contains("CodeSize"):
            session.fail("the mask did not appear in Asm")
        for index, hit in enumerate(row["hits"]):
            session.send(SHIFT_F7 if index else b"\r", "Find the next hit")
            selected(hit)
        if row["end"] == "miss":
            session.send(SHIFT_F7 if row["hits"] else b"\r", "Exhaust the search")
            screen("Target not found")
            session.send(ESC, "Dismiss the alert")
        elif row["end"] == "last-row":
            session.send(SHIFT_F7, "Repeat at EOF", require_output=False)
            selected(row["hits"][-1])
            session.send(F7 + F7, "Reopen the completed mask", expect_output=b"CodeSize")
            screen(mask)
            session.send(ESC + ESC, "Cancel the draft")
        session.send(F10, "Exit Decode", expect_exit=True)
        session.finish()
        session.expect_file(original, mtime_ns=stamp)


def replay(binary: Path, with_pty: bool) -> None:
    fixtures = json.loads(FIXTURES.read_bytes())
    searches = hits = misses = quiet = 0
    with tempfile.TemporaryDirectory() as work:
        path = Path(work) / "raw.bin"
        environment = {name: work for name in ("HOME", "XDG_CONFIG_HOME", "XDG_STATE_HOME",
                                                "XDG_CACHE_HOME", "APPDATA", "LOCALAPPDATA")}
        for fixture in fixtures:
            source = bytes(fixture["bytes"])
            path.write_bytes(source)
            opened = path.stat()
            for row in fixture["searches"]:
                mask, expected, end = row["mask"], row["hits"], row["end"]
                if end not in ("sample", "miss", "last-row"):
                    raise ValueError(f"Unknown stopping condition for {mask!r}")
                # Ask for one more result only when the reference went that far.
                limit = len(expected) + (end != "sample")
                output = subprocess.run(
                    [binary, "--raw", "--arch", "x86-16", "--search-instructions", mask,
                     "--search-limit", str(limit), path],
                    env={**os.environ, **environment}, timeout=30, check=True,
                    capture_output=True, text=True,
                )
                actual = []
                spans = []
                if output.stdout != "No match\n":
                    for line in output.stdout.splitlines():
                        pair = re.fullmatch(r"Match FO ([0-9A-Fa-f]{16})\+([1-9][0-9]*)", line)
                        if not pair:
                            raise ValueError(f"{mask!r} produced an unexpected line {line!r}")
                        offset, length = int(pair[1], 16), int(pair[2])
                        actual.append(offset)
                        spans.append(offset + length)
                if (not output.stdout or actual != expected or any(n > len(source) for n in spans)
                        or (end == "last-row" and (not spans or spans[-1] != len(source)))):
                    raise ValueError(f"{source.hex(' ')} {mask!r} expected {expected}, got {actual}")
                current = path.stat()
                if (current.st_mtime_ns != opened.st_mtime_ns or current.st_size != len(source)
                        or path.read_bytes() != source):
                    raise ValueError(f"{mask!r} changed the file or its modification time")
                if with_pty:
                    for width, height in ((80, 25), (100, 35)):
                        check_terminal(binary, path, row, width, height, environment)
                searches += 1
                hits += len(actual)
                misses += end == "miss"
                quiet += end == "last-row"
    if (len(fixtures), searches, hits, misses, quiet) != (23, 113, 141, 48, 3):
        raise ValueError("Incomplete H19 reference sample")
    if with_pty:
        print(f"PASS: H19 Unix PTY at 80x25 and 100x35, {searches} searches each")
    print(f"PASS: H19 forward masks on {len(fixtures)} inputs, {searches} searches, "
          f"{hits} hits, {misses} misses and {quiet} last-row checks")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--pty", action="store_true", help="also drive F7 Asm and Shift+F7 on Unix")
    args = parser.parse_args()
    replay(args.binary.resolve(strict=True), args.pty)
