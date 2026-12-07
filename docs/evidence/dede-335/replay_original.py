"""Replay a populated original DeDe MAP through the native Names dialog."""

import argparse
import re
import shutil
import struct
import sys
import time
from pathlib import Path


EXPECTED_COUNTS = {
    "handlers": 14,
    "methods": 73,
    "controls": 58,
    "records": 145,
    "addresses": 144,
}
SEGMENT = re.compile(r"^ 0001:([0-9A-F]{8}) ([0-9A-F]{8})H  CODE +CODE$")
ROW = re.compile(r"^ 0001:([0-9A-F]{8})       (.+)$")
ENTRY = re.compile(r"^Program entry point at 0001:([0-9A-F]{8})$")


def checked_slice(data: bytes, offset: int, size: int) -> bytes:
    end = offset + size
    if offset < 0 or size < 0 or end > len(data):
        raise ValueError("The PE fixture contains a truncated field")
    return data[offset:end]


def integer(data: bytes, offset: int, size: int) -> int:
    return int.from_bytes(checked_slice(data, offset, size), "little")


def pe_layout(data: bytes) -> dict[str, int | str]:
    if checked_slice(data, 0, 2) != b"MZ":
        raise ValueError("The fixture is not an MZ executable")
    pe = integer(data, 0x3C, 4)
    if checked_slice(data, pe, 4) != b"PE\0\0":
        raise ValueError("The fixture has no PE signature")
    sections = integer(data, pe + 6, 2)
    optional_size = integer(data, pe + 20, 2)
    optional = pe + 24
    if sections == 0 or integer(data, optional, 2) != 0x10B:
        raise ValueError("The fixture is not PE32 with a section table")
    table = optional + optional_size
    first = checked_slice(data, table, 40)
    name = first[:8].rstrip(b"\0").decode("ascii")
    layout: dict[str, int | str] = {
        "name": name,
        "virtual_size": integer(first, 8, 4),
        "rva": integer(first, 12, 4),
        "raw_size": integer(first, 16, 4),
        "raw_offset": integer(first, 20, 4),
        "characteristics": integer(first, 36, 4),
        "entry_rva": integer(data, optional + 16, 4),
        "image_base": integer(data, optional + 28, 4),
    }
    if not layout["characteristics"] & 0x20:
        raise ValueError("The first PE section does not contain code")
    return layout


def map_records(data: bytes, image: bytes) -> tuple[bytes, dict[str, int]]:
    if b"\n" in data.replace(b"\r\n", b""):
        raise ValueError("The original DeDe MAP does not use exact CRLF lines")
    text = data.decode("ascii")
    segment = None
    entry = None
    records: list[tuple[int, bool, str]] = []
    counts = {key: 0 for key in EXPECTED_COUNTS}
    for line in text.splitlines():
        if match := SEGMENT.fullmatch(line):
            if segment is not None:
                raise ValueError("The DeDe MAP has multiple CODE segments")
            segment = tuple(int(value, 16) for value in match.groups())
        elif match := ENTRY.fullmatch(line):
            if entry is not None:
                raise ValueError("The DeDe MAP has multiple entry rows")
            entry = int(match.group(1), 16)
        elif match := ROW.fullmatch(line):
            offset = int(match.group(1), 16)
            marker = match.group(2)
            if marker.startswith("<-") and len(marker) > 2:
                records.append((offset, False, marker[2:]))
                counts["handlers"] += 1
            elif marker.startswith("->") and len(marker) > 2:
                records.append((offset, True, marker))
                counts["methods"] += 1
            elif marker.startswith("*") and len(marker) > 1:
                records.append((offset, True, marker))
                counts["controls"] += 1
            else:
                raise ValueError(f"Unsupported DeDe record marker: {marker!r}")
    if segment is None or entry is None:
        raise ValueError("The DeDe MAP is missing its CODE layout or entry point")

    layout = pe_layout(image)
    start, size = segment
    image_base = int(layout["image_base"])
    rva = int(layout["rva"])
    if (start, size, entry) != (
        image_base + rva,
        int(layout["virtual_size"]),
        image_base + int(layout["entry_rva"]),
    ):
        raise ValueError("The DeDe layout does not match the independent PE fields")

    raw_size = int(layout["raw_size"])
    raw_offset = int(layout["raw_offset"])
    kinds = set()
    for offset, comment, value in records:
        if offset >= size or offset >= raw_size or raw_offset + offset >= len(image):
            raise ValueError(f"DeDe record {value!r} does not have a backed PE byte")
        key = (offset, comment)
        if key in kinds:
            raise ValueError("The original MAP needs an unresolved same-kind alias choice")
        kinds.add(key)

    records.sort()
    counts["records"] = len(records)
    counts["addresses"] = len({offset for offset, _, _ in records})
    if counts != EXPECTED_COUNTS:
        raise ValueError(f"Unexpected original DeDe record inventory: {counts}")
    namet = b"".join(
        f".{start + offset:08X} {'*' if comment else ' '}{value}\r\n".encode("ascii")
        for offset, comment, value in records
    )
    return namet, counts


def expect(session, text: str, terminal_screen) -> None:
    until = time.monotonic() + 8
    while time.monotonic() < until:
        screen = terminal_screen(80, 25)
        screen.feed(session.output)
        if any(text in line for line in screen.lines()):
            return
        session.read_available(0.025)
    session.fail(f"Expected {text!r}")


def main() -> None:
    options = argparse.ArgumentParser(description=__doc__)
    options.add_argument("--project", type=Path, required=True)
    options.add_argument("--binary", type=Path, required=True)
    options.add_argument("--fixture", type=Path, required=True)
    options.add_argument("--map", dest="source_map", type=Path, required=True)
    options.add_argument("--output", type=Path, required=True)
    args = options.parse_args()
    sys.path.insert(0, str(args.project.resolve() / "scripts"))
    from pty_smoke import ESC, F2, PtySession
    from terminal_screen import TerminalScreen

    target = args.output.resolve()
    target.mkdir()
    executable = target / "AntLoupe.exe"
    source = target / "original.dede.map"
    shutil.copyfile(args.fixture, executable)
    shutil.copyfile(args.source_map, source)
    pe_bytes, pe_mtime = executable.read_bytes(), executable.stat().st_mtime_ns
    source_bytes, source_mtime = source.read_bytes(), source.stat().st_mtime_ns
    expected, counts = map_records(source_bytes, pe_bytes)
    checked = target / "checked.namet"
    exported = target / "checked.dede.map"
    f12, shift_f12 = b"\x1b[24~", b"\x1b[24;2~"
    with PtySession(
        args.binary.resolve(), executable, "Original DeDe MAP replay", read_only=True
    ) as session:
        session.send(f12, "Open Names")
        session.send(f12 + source.name.encode() + b"\r", "Review the original DeDe MAP")
        expect(session, f"{counts['records']} records", TerminalScreen)
        session.send(F2, "Import the reviewed names and references")
        session.send(
            shift_f12 + checked.name.encode() + b"\r",
            "Export NAMET for exact verification",
            commit_path=checked,
        )
        if checked.read_bytes() != expected:
            session.fail("The imported original DeDe records changed in NAMET")
        session.send(
            shift_f12 + exported.name.encode() + b"\r",
            "Export DeDe MAP for exact verification",
            commit_path=exported,
        )
        if exported.read_bytes() != source_bytes:
            session.fail("The original DeDe MAP did not round trip byte for byte")
        session.send(ESC, "Close Names")
        session.send(ESC, "Review pending metadata")
        session.send(b"d", "Discard isolated test metadata", expect_exit=True)
        session.finish()
        session.expect_file(pe_bytes, mtime_ns=pe_mtime)
    if source.read_bytes() != source_bytes or source.stat().st_mtime_ns != source_mtime:
        raise ValueError("The original DeDe MAP input changed")
    print(
        "PASS: imported and re-exported "
        f"{counts['records']} original DeDe records at {counts['addresses']} addresses"
    )


if __name__ == "__main__":
    main()
