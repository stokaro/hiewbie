#!/usr/bin/env python3
"""Record the README GIF from actual native editor output. See docs/screencast.md."""

import argparse
from collections.abc import Iterator
from pathlib import Path
import re
import shutil
import tempfile
from typing import NamedTuple

from PIL import Image, ImageDraw, ImageFont
import pyte
from pyte.screens import Char

from pty_smoke import (
    BACKSPACE, ESC, F2, F3, F5, F6, F7, F8, F9, HEIGHT, RIGHT, WIDTH,
    PtySession, sanitized_events,
)


# pyte resolves indexed xterm colors to RGB. Preserve the editor's color
# distinctions while toning down the blue field and saturated operands.
TERMINAL_PALETTE = {
    "000000": "0e1526", "0000ee": "202e58", "00ffff": "a9e3f6",
    "00cdcd": "78cfd2", "e5e5e5": "dfe8f7", "00cd00": "73c887",
    "00ff00": "8ce4a4", "cdcd00": "f1d286", "ff00ff": "f2a9eb",
    "7f7f7f": "57647d", "cd0000": "f48191",
}

MACHO = "macOS  /  ARM64  /  Mach-O"
ELF = "FreeBSD  /  x86-64  /  ELF"
PATCH = "macOS  /  ARM64  /  disposable copy"

KEY_HOLD_MS = 1050
FADE_STEP_MS = 80
FADE_LEVELS = (0.82, 0.64, 0.46, 0.28, 0.12)


class Scene(NamedTuple):
    title: str
    detail: str
    caption: str
    clean_ms: int
    cells: list[list[Char]]
    cursor: tuple[int, int] | None
    key_hint: tuple[str, str] | None


def color(value, default):
    return "#" + (default if value == "default" else TERMINAL_PALETTE.get(value, value))


def capture(directory, binary, freebsd) -> Iterator[Scene]:
    """Yield settled screens and timed captions while driving the real editor."""
    mac = directory / "hiewbie-macos"
    elf = directory / "hiewbie-freebsd"
    edit = directory / "hiewbie-patch"
    for source, target in [(binary, mac), (freebsd, elf), (binary, edit)]:
        shutil.copyfile(source, target)
    ini = directory / "demo.ini"
    ini.write_text("[HiewIni 5.03]\n", encoding="utf-8")
    strings = directory / "messages.bin"
    strings.write_bytes(b"\0config: theme=dark\0log: editor ready\0log: file opened\0status: read-only\0")

    def viewer(path, *options, read_only=True):
        return PtySession(
            binary, path, path.name, record=True, read_only=read_only,
            editor_options=("--ini", str(ini), *options),
        )

    def frames(session, title, detail):
        screen = pyte.Screen(WIDTH, HEIGHT)
        stream = pyte.Stream(screen)
        seen = 0

        def frame(caption, milliseconds=2300, *, hint=None, visible=None):
            nonlocal seen
            for _, kind, data in sanitized_events(session.events[seen:], str(directory)):
                if kind == "o":
                    stream.feed(data)
            seen = len(session.events)
            rows = screen.display
            if visible and not any(visible in row for row in rows):
                session.fail(f"missing visible text {visible!r} in {rows!r}")
            cells = [[screen.buffer[y][x] for x in range(WIDTH)] for y in range(HEIGHT)]
            cursor = None if screen.cursor.hidden else (screen.cursor.x, screen.cursor.y)
            return Scene(title, detail, caption, milliseconds, cells, cursor, hint)

        return frame

    def close(session):
        session.send(ESC, "Exit viewer", expect_exit=True)
        session.finish()

    with viewer(mac, "--mode", "decode", "--entry") as session:
        show = frames(session, "Disassemble hiewbie on macOS", MACHO)
        yield show("Open the ARM64 executable at its entry point", 2900, visible="stp")
        session.send(F8, "Inspect Mach-O header")
        yield show("F8  ·  Inspect the Mach-O header", 2700, hint=("F8", "Open headers"), visible="Mach")
        session.send(F5, "Jump to executable entry")
        yield show("F5  ·  Jump back to the entry point", hint=("F5", "Go to entry"), visible="stp")
        close(session)

    with viewer(elf, "--mode", "decode", "--entry") as session:
        show = frames(session, "Follow x86-64 code in the FreeBSD build", ELF)
        entry_frame = show("Open the FreeBSD executable at its ELF entry point", 2700)
        yield entry_frame
        rows = ["".join(cell.data for cell in row) for row in entry_frame.cells]
        call = re.search(r"\bcall +\.([0-9A-F]+) --[↑↓]([1-9A-Z])", "\n".join(rows))
        if not call:
            session.fail("the ELF entry screen has no labeled direct call")
        address, key = call.groups()
        session.send(key.encode("ascii"), "Follow the labeled direct call")
        target_frame = show(f"{key}  ·  Follow the direct call", hint=(key, "Follow call"), visible=f".{address}")
        if target_frame.cells[0] == entry_frame.cells[0]:
            session.fail("the ELF call did not change the selected address")
        yield target_frame
        session.send(BACKSPACE, "Return to entry")
        returned = show("Backspace  ·  Return to the entry point", hint=("Backspace", "Go back"), visible="call")
        if returned.cells[0] != entry_frame.cells[0]:
            session.fail("Backspace did not restore the ELF entry address")
        yield returned
        close(session)

    with viewer(mac, "--mode", "hex") as session:
        show = frames(session, "Inspect the Mach-O layout", MACHO)
        session.send(F8, "Open the executable headers")
        yield show("F8  ·  Open the executable index", hint=("F8", "Open headers"), visible="Executable headers")
        session.send(F6, "List mapped regions")
        yield show("F6  ·  List the file-backed and virtual ranges", 3200,
                   hint=("F6", "List regions"), visible="__TEXT")
        session.send(ESC, "Return to the viewer")
        yield show("Esc  ·  Close the region list", hint=("Esc", "Close regions"), visible="CF FA ED FE")
        session.send(F8 + b"t", "Open Mach-O structures")
        yield show("F8, T  ·  Browse Mach-O load commands and records", 3200,
                   hint=("F8, T", "Browse structures"), visible="LC_SEGMENT_64")
        session.send(ESC, "Close the structures table")
        close(session)

    with viewer(mac, "--mode", "text") as session:
        show = frames(session, "Switch views and find bytes", MACHO)
        yield show("Text view  ·  Inspect character data", 2200, visible="__TEXT")
        session.send(b"\r", "Switch from Text to Hex")
        yield show("Enter  ·  Switch from Text to Hex", hint=("Enter", "Switch to Hex"), visible="CF FA ED FE")
        session.send(F7 + b"5F5F54455854", "Search for Mach-O __TEXT")
        yield show("F7  ·  Find the byte sequence for __TEXT", 2900,
                   hint=("F7", "Byte search"), visible="5F 5F 54 45 58 54")
        session.send(b"\r", "Run byte search")
        yield show("Enter  ·  Go to the match", hint=("Enter", "Go to match"), visible="__TEXT")
        close(session)

    with viewer(strings, "--mode", "hex") as session:
        show = frames(session, "Filter and follow strings", "RAW BYTES  /  messages.bin")
        session.send(b"\x1b[17;3~", "Collect printable strings", expect_output=b" Strings ")
        yield show("Alt+F6  ·  Collect printable strings with file offsets",
                   hint=("Alt+F6", "Collect strings"), visible="config: theme=dark")
        session.send(F9 + b"log:*", "Enter a wildcard filter")
        yield show("F9  ·  Enter the wildcard filter log:*", hint=("F9", "Open filter"), visible="log:*")
        session.send(b"\r", "Apply the wildcard filter")
        filtered = show("Enter  ·  Keep only matching strings", hint=("Enter", "Apply filter"), visible="log: editor ready")
        if any("config: theme=dark" in "".join(cell.data for cell in row) for row in filtered.cells):
            session.fail("the strings list still shows an excluded result")
        yield filtered
        session.send(b"\r", "Follow the first string")
        yield show("Enter  ·  Jump from the selected string to its bytes",
                   hint=("Enter", "Follow string"), visible="00000014")
        close(session)

    with viewer(mac, "--mode", "hex") as session:
        show = frames(session, "Export a marked byte range", MACHO)
        session.send(b"*", "Start a block at offset zero")
        yield show("*  ·  Start a block at the first header byte", hint=("*", "Start block"))
        session.send(RIGHT * 15 + b"*", "Complete the sixteen-byte range")
        yield show("Right ×15, *  ·  Mark the first 16 bytes", hint=("Right ×15, *", "Mark 16 bytes"))
        output = directory / "header.bin"
        session.send(F2 + output.name.encode(), "Choose the output file")
        yield show("F2  ·  Open Write Block and name the output", hint=("F2", "Write block"), visible=output.name)
        session.send(b"\r\r", "Accept the filename and file offset")
        yield show("Enter twice  ·  Accept the name and offset zero", hint=("Enter ×2", "Choose format"), visible="As Is")
        session.send(b"\r", "Write the marked bytes as-is", commit_path=output)
        if output.read_bytes() != mac.read_bytes()[:16]:
            session.fail("export did not contain exactly the first 16 bytes")
        yield show("Enter  ·  Export the 16 raw bytes", hint=("Enter", "Export bytes"))
        close(session)

    with viewer(edit, "--mode", "decode", "--entry", read_only=False) as session:
        show = frames(session, "Assemble and review a patch", PATCH)
        yield show("Open a temporary copy at the ARM64 entry point", 2300, visible="stp")
        session.send(F3, "Start editing")
        yield show("F3  ·  Start an edit on the temporary copy", hint=("F3", "Start editing"), visible="EDITMODE")
        session.send(F2, "Open assembler")
        yield show("F2  ·  Open the assembler at the current instruction",
                   hint=("F2", "Open assembler"), visible="CommandSelect")
        session.send(b"\x15nop\x10", "Preview NOP", expect_output=b"1F 20 03 D5")
        yield show("F3, F2, Ctrl+P  ·  Preview the encoded NOP", 3300,
                   hint=("Ctrl+P", "Preview patch"), visible="1F 20 03 D5")
        session.send(b"\r", "Stage NOP")
        yield show("Enter  ·  Apply the preview to the pending edit", hint=("Enter", "Stage patch"))
        session.send(ESC, "Close assembler")
        session.send(b"\x15", "Review pending patches", expect_output=b"Pending patches")
        yield show("Ctrl+U  ·  Review original and replacement bytes", 3300,
                   hint=("Ctrl+U", "Review changes"), visible="Pending patches")
        session.send(ESC, "Close review")
        session.expect_file(binary.read_bytes())
        session.send(F9, "Save the temporary copy", commit_path=edit)
        yield show("F9  ·  Save the copy and see the new instruction", 3300,
                   hint=("F9", "Save changes"), visible="nop")
        original = binary.read_bytes()
        patched = edit.read_bytes()
        if len(patched) != len(original) or patched == original:
            session.fail("save did not publish an in-place instruction patch")
        changed = [i for i, (before, after) in enumerate(zip(original, patched)) if before != after]
        entry = changed[0] & ~3
        if changed[-1] >= entry + 4 or patched[entry:entry + 4] != bytes.fromhex("1F2003D5"):
            session.fail("saved patch differs from the previewed four-byte NOP")
        close(session)


def artwork(frame, fonts, chapter, total):
    title, detail, caption, _, cells, cursor, _ = frame
    mono, bold, heading, body = fonts
    cell_w, cell_h = 10, 19
    x, y = 44, 142
    right, bottom = x + WIDTH * cell_w, y + HEIGHT * cell_h
    image = Image.new("RGB", (right + x, bottom + 76), "#101521")
    draw = ImageDraw.Draw(image)

    draw.text((44, 29), "HIEWBIE", font=bold, fill="#7ce7d7")
    draw.text((right, 29), detail, font=mono, fill="#b9c9ed", anchor="ra")
    draw.text((44, 63), title, font=heading, fill="#f3f6ff")
    draw.rounded_rectangle((36, 110, right + 8, bottom + 8), 11, "#182136", "#3b4b6c")
    for center, fill in zip((54, 68, 82), ("#e77c89", "#e8ba74", "#78d6b7")):
        draw.ellipse((center - 3, 122, center + 3, 128), fill=fill)
    draw.text((right, 118), "TERMINAL", font=mono, fill="#9babca", anchor="ra")

    for row, line in enumerate(cells):
        for col, cell in enumerate(line):
            left, top = x + col * cell_w, y + row * cell_h
            fg, bg = (cell.bg, cell.fg) if cell.reverse else (cell.fg, cell.bg)
            draw.rectangle((left, top, left + cell_w - 1, top + cell_h - 1), fill=color(bg, "0e1526"))
            if cell.data.strip():
                draw.text(
                    (left, top - 1), cell.data, font=bold if cell.bold else mono,
                    fill=color(fg, "dce6fa"),
                )
            if cursor == (col, row):
                draw.line((left, top + cell_h - 2, left + cell_w - 1, top + cell_h - 2), fill="#ffffff")

    draw.text((44, bottom + 28), caption, font=body, fill="#e2eaff")
    for index in range(total):
        start = right - (total - index) * 23 + 5
        draw.rounded_rectangle(
            (start, bottom + 37, start + 17, bottom + 41),
            radius=2, fill="#7ce7d7" if index == chapter else "#3b4b6c",
        )
    return image


def key_overlay(image, hint, fonts):
    """Draw a keycap and action directly above the terminal's function bar."""
    key, action = hint
    _, bold, _, body = fonts
    overlay = image.copy()
    draw = ImageDraw.Draw(overlay)
    key_width = round(draw.textlength(key, font=bold)) + 24
    width = key_width + round(draw.textlength(action, font=body)) + 48
    left = (image.width - width) // 2
    top = 142 + HEIGHT * 19 - 91
    draw.rounded_rectangle((left + 3, top + 5, left + width + 3, top + 56), 10, "#0b1329")
    draw.rounded_rectangle((left, top, left + width, top + 51), 10, "#101929", "#7ce7d7", width=2)
    draw.rounded_rectangle((left + 11, top + 10, left + 11 + key_width, top + 41), 6, "#7ce7d7")
    draw.text((left + 23, top + 26), key, font=bold, fill="#101929", anchor="lm")
    draw.text((left + key_width + 25, top + 26), action, font=body, fill="#f3f6ff", anchor="lm")
    return overlay


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--macos", type=Path, required=True, help="native ARM64 hiewbie runner and input")
    parser.add_argument("--freebsd", type=Path, required=True, help="FreeBSD x86-64 hiewbie input")
    parser.add_argument("--output", type=Path, default=Path("docs/assets/hiewbie-demo.gif"))
    args = parser.parse_args()
    fonts = (
        ImageFont.truetype("/System/Library/Fonts/Menlo.ttc", 16),
        ImageFont.truetype("/System/Library/Fonts/Menlo.ttc", 16, index=1),
        ImageFont.truetype("/System/Library/Fonts/Supplemental/Arial Bold.ttf", 33),
        ImageFont.truetype("/System/Library/Fonts/Supplemental/Arial.ttf", 20),
    )
    with tempfile.TemporaryDirectory(prefix="hiewbie-demo-") as work:
        frames = list(capture(Path(work).resolve(), args.macos.resolve(), args.freebsd.resolve()))
    titles = list(dict.fromkeys(frame.title for frame in frames))
    scenes = []
    for frame in frames:
        clean = artwork(frame, fonts, titles.index(frame.title), len(titles))
        overlay = key_overlay(clean, frame.key_hint, fonts) if frame.key_hint else None
        scenes.append((frame, clean, overlay))

    # Sample clean screens and overlaid screens once. GIF delta frames keep
    # the small overlay fades from duplicating the full terminal image.
    candidates = [image for _, clean, overlay in scenes for image in (clean, overlay) if image is not None]
    width, height = candidates[0].size
    strip = Image.new("RGB", (width, height * len(candidates)))
    for index, image in enumerate(candidates):
        strip.paste(image, (0, index * height))
    palette = strip.quantize(colors=256)
    indexed = []
    delays = []

    def append(image, delay):
        indexed.append(image.quantize(palette=palette, dither=Image.Dither.NONE))
        delays.append(delay)

    for frame, clean, overlay in scenes:
        if overlay:
            append(overlay, KEY_HOLD_MS)
            for opacity in FADE_LEVELS:
                append(Image.blend(clean, overlay, opacity), FADE_STEP_MS)
        append(clean, frame.clean_ms)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    indexed[0].save(
        args.output, save_all=True, append_images=indexed[1:],
        duration=delays, loop=0,
    )


if __name__ == "__main__":
    main()
