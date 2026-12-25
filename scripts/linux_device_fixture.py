#!/usr/bin/env python3
"""Run the Linux device adapter test on a generated loop device in a disposable guest."""

import argparse
import os
from pathlib import Path
import re
import subprocess
import tempfile

from pty_smoke import DOWN, ESC, F2, F3, F4, F9, F10, HEIGHT, WIDTH, PtySession
from terminal_screen import TerminalScreen


SCENARIO = "device::linux::tests::disposable_linux_loop_reopen_preserves_unedited_bytes"
ALT_F3 = b"\x1b[1;3R"


def listed_index(selection: str) -> int:
    """The row of `selection` in the Devices list: the sysfs block entries
    that report sectors, with digit runs compared by value."""
    names = []
    for entry in os.listdir("/sys/class/block"):
        if not re.fullmatch(r"[A-Za-z0-9!_.:-]+", entry) or entry.startswith("."):
            continue
        try:
            with open(f"/sys/class/block/{entry}/size", encoding="ascii") as size:
                if int(size.read(32).strip()) == 0:
                    continue
        except (OSError, ValueError):
            pass
        names.append(entry.replace("!", "/"))
    names.sort(key=lambda name: [int(part) if part.isdigit() else part
                                 for part in re.split(r"(\d+)", name)])
    return names.index(os.path.basename(selection))


def check_terminal(binary: Path, image: Path, selection: str):
    regular = image.with_name("regular.bin")
    regular.write_bytes(b"ordinary file")
    original = image.read_bytes()
    options = ("--kbd-flush", "off", "--state", str(image.with_name("editor-state.json")))
    with PtySession(binary, regular, "Linux device picker", editor_options=options) as session:
        session.send(F9, "Open Files")
        session.send(ALT_F3, "Open the Devices list", expect_output=b" Devices ")
        session.send(F3, "Type a device path", expect_output=b"Path  ")
        session.send(os.fsencode(selection), "Enter the generated loop path")
        session.send(F3, "Check exclusive write access")
        session.wait_for_screen("Logical device, write enabled", "the device was not checked for writing")
        session.expect_current_frame(b"Sector  logical 512", "missing loop sector geometry")
        session.send(b"\r", "Adopt the checked device", expect_output=b"Device RW")
        session.send(F4 + F2, "Select Hex")
        session.send(F3 + b"A5", "Stage one Hex byte", expect_output=b"EDITMODE")
        session.send(F9, "Review the in-place write", expect_output=b"Write sectors in place")
        if image.read_bytes() != original:
            session.fail("the fixture changed before confirming the device write")
        session.send(ESC, "Cancel before writing", expect_output=b"Pending edits retained")
        if image.read_bytes() != original:
            session.fail("the canceled device write changed the fixture")
        session.send(F9, "Review the retained edit", expect_output=b"Write sectors in place")
        session.send(b"y", "Write, flush, and return to view mode", expect_output=b"Quit")
        session.send(F10, "Exit the editor", expect_exit=True)
        session.finish()
    if image.read_bytes() != b"\xa5" + original[1:] or regular.read_bytes() != b"ordinary file":
        raise RuntimeError("device save did not preserve the unedited bytes and regular file")

    read_options = (*options, "--mode", "hex", "--device", "--", selection)
    with PtySession(binary, regular, "Reopen Linux device", start_in_picker=True,
                    editor_options=read_options) as session:
        screen = TerminalScreen(WIDTH, HEIGHT)
        screen.feed(session.output)
        header, first_row, *_ = screen.lines()
        if "Device RO" not in header:
            session.fail("read-only device indicator is missing")
        if "00000000:  A5 11 11 11" not in first_row:
            session.fail("the reopened device did not display the patch")
        session.send(F10, "Close the read-only device", expect_exit=True)
        session.finish()

    with PtySession(binary, regular, "Linux Devices list", editor_options=options) as session:
        session.send(F9, "Open Files")
        session.send(ALT_F3, "Open the Devices list", expect_output=b" Devices ")
        session.send(DOWN * listed_index(selection) + b"\r", "Open the loop device from the list",
                     expect_output=b"Device RO")
        screen = TerminalScreen(WIDTH, HEIGHT)
        screen.feed(session.output)
        if os.path.basename(selection) not in screen.lines()[0]:
            session.fail("the Devices list opened another device")
        session.send(F10, "Close the listed device", expect_exit=True)
        session.finish()
    print("PASS: the Devices list opened the loop device read-only")
    print("PASS: native Files picker selected, edited, confirmed, and reopened a disposable loop device")


def check_module(editor: Path, selection: str, size: int):
    """An extension reads the device as it reads a file."""
    module = Path(__file__).resolve().parents[1] / "examples/plugins/entropy-map/entropy-map.hxe"
    report = subprocess.run(
        [str(editor), "--run-extension", str(module), "--device", "--", selection],
        capture_output=True, text=True, timeout=60, check=True,
    ).stdout
    for line in (f"Input: document FO 0000000000000000+{size:X}",
                 "Message: 0 of 128 parts have more than 7.50 bits per byte"):
        if line not in report.splitlines():
            raise RuntimeError(f"The module did not report {line!r} for the device:\n{report[:400]}")
    print("PASS: an extension read the loop device")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--test-binary", type=Path, required=True)
    parser.add_argument("--editor", type=Path, required=True)
    args = parser.parse_args()
    test_binary = args.test_binary.resolve(strict=True)
    editor = args.editor.resolve(strict=True)
    test_args = [str(test_binary), "--ignored", "--exact", SCENARIO]
    tests = subprocess.check_output([*test_args, "--list"], text=True).splitlines()
    if f"{SCENARIO}: test" not in tests:
        parser.error("the device fixture scenario is missing from this test binary")

    # Keep compilation outside the privileged invocation. Every attachment
    # made here is an unmounted, private file created for this invocation.
    with tempfile.TemporaryDirectory(prefix="hiewbie-device-") as directory:
        image = Path(directory, "fixture.img")
        image.write_bytes(b"\x11" * (2 * 1024 * 1024))
        selection = subprocess.check_output(
            ["losetup", "--find", "--show", "--nooverlap", "--", str(image)],
            text=True,
        ).strip()
        try:
            env = os.environ.copy()
            env["HIEWBIE_LOOP_FIXTURE"] = str(image)
            env["HIEWBIE_LOOP_SELECTION"] = selection
            subprocess.run(test_args, check=True, env=env)
            check_terminal(editor, image, selection)
            check_module(editor, selection, image.stat().st_size)
        finally:
            subprocess.run(["losetup", "--detach", selection], check=True)


if __name__ == "__main__":
    main()
