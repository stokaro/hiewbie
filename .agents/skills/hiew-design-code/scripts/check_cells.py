#!/usr/bin/env python3
"""Check a private Win32 console frame on stdin. Never write the screen or its text."""

import argparse
import base64
import json
import struct
import sys

# Visible border width, height (None grows with rows), and Win32 color.
FAMILIES = {
    "mode": (25, 5, 0x30),
    "search": (71, 5, 0x70),
    "block": (66, 7, 0x70),
    "alert": (44, 3, 0x4E),
    "summary": (70, 16, 0x70),
    "summary-short": (70, 15, 0x70),
    "summary-tall": (70, 17, 0x70),
    "flags": (61, 5, 0x70),
    "objects": (63, 14, 0x30),
    "fields": (72, None, 0x50),
    "resources": (72, None, 0x30),
    "store": (66, 3, 0x70),
    "shift": (19, 3, 0x70),
    "directory": (34, 18, 0x30),
}
LIMIT = 16 * 1024 * 1024


def read_frame(report, index):
    if not isinstance(report, dict) or index < 0:
        raise ValueError
    frames = report.get("frames", [report])
    if not isinstance(frames, list) or not isinstance(frames[index], dict):
        raise ValueError
    frame = frames[index]
    width, height = frame["columns"], frame["rows"]
    if (width, height) not in ((80, 25), (100, 35)):
        raise ValueError
    # The probe appends one UTF-16 unit per cell and LF between rows.
    # Split by geometry so embedded controls and surrogate pairs cannot
    # shift the dialog or turn a cell into a row separator.
    screen = frame["screen"]
    if not isinstance(screen, str) or len(screen) > (width + 2) * height:
        raise ValueError
    units = screen.encode("utf-16-le", errors="surrogatepass")
    expected = width * height + height - 1
    if len(units) != expected * 2:
        raise ValueError
    cells = "".join(map(chr, struct.unpack(f"<{expected}H", units)))
    if cells[width::width + 1] != "\n" * (height - 1):
        raise ValueError
    rows = [cells[i:i + width] for i in range(0, expected, width + 1)]
    colors = base64.b64decode(frame["attributes_base64"], validate=True)
    if len(colors) != width * height * 2:
        raise ValueError
    return rows, colors[::2]


def check(rows, colors, family, selected=None):
    columns, lines = len(rows[0]), len(rows)
    width, height, color = FAMILIES[family]
    height = height or lines - 6
    left = (columns - width) // 2
    top = (lines - height + 1) // 2
    right, bottom = left + width - 1, top + height - 1
    errors = []

    def cell(x, y, glyph, attr):
        if glyph is not None and rows[y][x] != glyph:
            errors.append(("glyph", x, y))
        if colors[y * columns + x] != attr:
            errors.append(("color", x, y))

    for x, y, glyph in ((left, top, "╔"), (right, top, "╗"),
                        (left, bottom, "╚"), (right, bottom, "╝")):
        cell(x, y, glyph, color)
    for y in range(top + 1, bottom):
        for x in (left, right):
            cell(x, y, "║", color)
    for y in range(top - 1, bottom + 2):
        for x in (left - 2, left - 1, right + 1, right + 2):
            if y != top - 1 or x < right:
                cell(x, y, " ", color)
    for x in range(left, right + 1):
        if x < right:
            cell(x, top - 1, " ", color)
        cell(x, bottom + 1, " ", color)
        if left < x < right:
            cell(x, top, None, color)
            cell(x, bottom, None, color)
    if family.startswith("summary") or family == "flags":
        for y in range(top + 1, bottom):
            for x in range(left + 1, right):
                cell(x, y, None, color)
    for offset, glyph in enumerate("[x]"):
        cell(right + offset, top - 1, glyph, (color & 0xF0) | 8)
    if selected is not None:
        if family not in ("objects", "mode", "resources", "fields", "directory"):
            raise ValueError
        if not 0 <= selected < height - 2:
            raise ValueError
        y = top + 1 + selected
        for x in range(left + 2, right - 1):
            cell(x, y, None, 0x0F)
        for other in range(top + 1, bottom):
            if other != y and colors[other * columns + left + 2] == 0x0F:
                errors.append(("extra selection", left + 2, other))
        for x in (left + 1, right - 1):
            cell(x, y, None, color)
    return (left, top, width, height), errors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--frame", type=int, default=0, help="zero-based frame number")
    parser.add_argument("--family", choices=FAMILIES, required=True)
    parser.add_argument("--selected", type=int, help="zero-based visible list row")
    args = parser.parse_args()
    try:
        data = sys.stdin.buffer.read(LIMIT + 1)
        if len(data) > LIMIT:
            raise ValueError
        rows, colors = read_frame(json.loads(data), args.frame)
        rect, errors = check(rows, colors, args.family, args.selected)
    except (ValueError, KeyError, IndexError, TypeError, RecursionError, AttributeError):
        print("Invalid frame, selection or dimensions. Use 80x25 or 100x35.", file=sys.stderr)
        return 2
    print(f"{args.family} at {rect} with {len(errors)} mismatches")
    for kind, x, y in errors[:8]:
        print(f"{kind} at ({x},{y})")
    return int(bool(errors))


if __name__ == "__main__":
    sys.exit(main())
