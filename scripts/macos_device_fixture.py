#!/usr/bin/env python3
"""Verify raw device selection and persistence with a generated macOS disk image."""

import argparse
from pathlib import Path
import plistlib
import re
import subprocess
import tempfile

from pty_smoke import DOWN, ESC, F2, F3, F4, F9, F10, HEIGHT, WIDTH, PtySession
from terminal_screen import TerminalScreen


ALT_F3 = b"\x1b[1;3R"


def listed_index(disk):
    """The row of `disk` in the Devices list: /dev/diskN and diskNsM with
    digit runs compared by value."""
    names = sorted(
        (name for name in Path("/dev").iterdir() if re.fullmatch(r"disk[0-9]+(s[0-9]+)?", name.name)),
        key=lambda path: [int(part) if part.isdigit() else part
                          for part in re.split(r"([0-9]+)", path.name)],
    )
    return [path.name for path in names].index(Path(disk).name)


def open_from_list(editor, regular, disk):
    """Enter in the Devices list opens the selected disk read-only."""
    options = ("--kbd-flush", "off", "--state", str(regular.with_suffix(".state")))
    with PtySession(editor, regular, "macOS Devices list", editor_options=options) as session:
        session.send(F9, "Open Files")
        session.send(ALT_F3, "Open the Devices list", expect_output=b" Devices ")
        session.send(DOWN * listed_index(disk) + b"\r", "Open the disk from the list",
                     expect_output=b"Device RO")
        screen = TerminalScreen(WIDTH, HEIGHT)
        screen.feed(session.output)
        if Path(disk).name not in screen.lines()[0]:
            session.fail("the Devices list opened another device")
        session.send(F10, "Close the listed disk", expect_exit=True)
        session.finish()


def dump(editor, node, offset):
    return subprocess.run(
        [str(editor), "--device", "--dump", "--offset", f"0x{offset:X}", "--", node],
        capture_output=True, text=True, timeout=15, check=False,
    )


def check_bytes(editor, node, data, offset):
    result = dump(editor, node, offset)
    result.check_returncode()
    fields = result.stdout.splitlines()[0].split("|", 1)[0].split()
    if int(fields[0], 16) != offset or bytes.fromhex(" ".join(fields[1:])) != data[offset:offset + 16]:
        raise RuntimeError("The generated disk did not return the exact expected bytes")


def check_module(editor, node, size):
    """An extension reads the device as it reads a file."""
    module = Path(__file__).resolve().parents[1] / "examples/plugins/entropy-map/entropy-map.hxe"
    report = subprocess.run(
        [str(editor), "--run-extension", str(module), "--device", "--", node],
        capture_output=True, text=True, timeout=60, check=True,
    ).stdout
    # Each part has every byte value equally often.
    for line in (f"Input: document FO 0000000000000000+{size:X}",
                 "Message: 128 of 128 parts have more than 7.50 bits per byte"):
        if line not in report.splitlines():
            raise RuntimeError(f"The module did not report {line!r} for the device:\n{report[:400]}")


def edit_device(editor, regular, image, original, disk):
    raw = disk.replace("/dev/disk", "/dev/rdisk", 1)
    options = ("--kbd-flush", "off", "--state", str(regular.with_suffix(".state")))
    with PtySession(editor, regular, "macOS native device picker", editor_options=options) as session:
        session.send(F9, "Open Files")
        session.send(ALT_F3, "Open the Devices list", expect_output=b" Devices ")
        session.send(F3, "Type a device path", expect_output=b"Path  ")
        session.send(raw.encode(), "Enter the generated raw disk path")
        session.send(F3, "Request exclusive write access")
        session.wait_for_screen("write enabled", "the device was not checked for writing")
        session.expect_current_frame(b"Sector  logical 512", "missing macOS sector geometry")
        session.send(b"\r", "Adopt the checked device", expect_output=b"Device RW")
        for node in (disk, raw):
            if dump(editor, node, 0).returncode == 0:
                session.fail("another reader opened the medium while the writer held it")
        session.send(F4 + F2, "Select Hex")
        session.send(F3 + b"A5", "Stage one Hex byte", expect_output=b"EDITMODE")
        session.send(F9, "Review the in-place write", expect_output=b"Write sectors in place")
        if image.read_bytes() != original:
            session.fail("the fixture changed before write confirmation")
        session.send(ESC, "Cancel before writing", expect_output=b"Pending edits retained")
        if image.read_bytes() != original:
            session.fail("the canceled edit changed the backing image")
        session.send(F9, "Review the retained edit", expect_output=b"Write sectors in place")
        session.send(b"y", "Write, flush, and return to view mode", expect_output=b"Quit")
        session.send(F10, "Exit the editor", expect_exit=True)
        session.finish()
    expected = b"\xa5" + original[1:]
    check_bytes(editor, disk, expected, 0)
    check_bytes(editor, raw, expected, 0)
    return expected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--editor", type=Path, required=True)
    editor = parser.parse_args().editor.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="hiewbie-macos-disk-") as directory:
        image = Path(directory, "fixture.raw")
        regular = Path(directory, "regular.bin")
        original = bytes(range(256)) * 8192
        image.write_bytes(original)
        regular.write_bytes(b"ordinary file")
        result = subprocess.check_output(
            ["hdiutil", "attach", "-nomount", "-readwrite", "-plist",
             "-imagekey", "diskimage-class=CRawDiskImage", str(image)],
            timeout=30,
        )
        devices = [
            entry["dev-entry"] for entry in plistlib.loads(result)["system-entities"]
            if re.fullmatch(r"/dev/disk[0-9]+", entry.get("dev-entry", ""))
        ]
        try:
            if len(devices) != 1:
                raise RuntimeError("expected exactly one generated whole disk")
            disk = devices[0]
            for node in (disk, disk.replace("/dev/disk", "/dev/rdisk", 1)):
                check_bytes(editor, node, original, 0x1F8)
                check_module(editor, node, len(original))
            expected = edit_device(editor, regular, image, original, disk)
            open_from_list(editor, regular, disk)
        finally:
            for disk in devices:
                subprocess.run(["diskutil", "eject", disk], check=True, timeout=30)
        if image.read_bytes() != expected or regular.read_bytes() != b"ordinary file":
            raise RuntimeError("the device write did not preserve the unedited bytes and regular file")
    print("PASS: macOS block and raw reads, native exclusive selection, canceled write, exact patch, and reopen")
    print("PASS: an extension read the block and the raw device")
    print("PASS: the Devices list opened the generated disk read-only")


if __name__ == "__main__":
    main()
