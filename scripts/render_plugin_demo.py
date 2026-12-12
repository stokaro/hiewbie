#!/usr/bin/env python3
"""Render marked, real native terminal output from an asciicast v2 recording.

Only ``o`` events enter the terminal emulator. An ``m`` event describes the
action about to happen; the screen immediately before the next marker is its
settled result. The first marker may follow startup output. Record an explicit
``[end]`` marker before closing dialogs or exiting: later output is retained in
the source cast but never appears in the GIF.

Captions and the title are outside the 80-by-25 terminal. Character data is
never replaced or supplemented. Every selected screen has a fixed reading
time in the GIF; metadata preserves the independent source timestamps.

Requires Pillow and pyte, for example Pillow==13.0.0 and pyte==0.8.2.
"""

import argparse
from dataclasses import dataclass
import hashlib
import json
import math
from pathlib import Path
import re

from PIL import Image, ImageDraw, ImageFont
import pyte
from pyte.screens import Char


WIDTH, HEIGHT = 80, 25
CELL_WIDTH, CELL_HEIGHT = 10, 20
MARGIN, TERMINAL_TOP = 44, 120
TERMINAL_BOX = (
    MARGIN, TERMINAL_TOP,
    MARGIN + WIDTH * CELL_WIDTH, TERMINAL_TOP + HEIGHT * CELL_HEIGHT,
)
HOLD_MS = 2200

# Keep the editor's color distinctions with the same muted theme as the
# native README screencast. pyte can return named ANSI colors or hex RGB.
ANSI_COLORS = {
    "black": "000000", "red": "cd0000", "green": "00cd00",
    "brown": "cdcd00", "blue": "0000ee", "magenta": "cd00cd",
    "cyan": "00cdcd", "white": "e5e5e5",
    "brightblack": "7f7f7f", "brightred": "ff0000",
    "brightgreen": "00ff00", "brightbrown": "ffff00",
    "brightblue": "5c5cff", "brightmagenta": "ff00ff",
    "brightcyan": "00ffff", "brightwhite": "ffffff",
}
TERMINAL_PALETTE = {
    "000000": "0e1526", "0000ee": "202e58", "00ffff": "a9e3f6",
    "00cdcd": "78cfd2", "e5e5e5": "dfe8f7", "00cd00": "73c887",
    "00ff00": "8ce4a4", "cdcd00": "f1d286", "ff00ff": "f2a9eb",
    "cd00cd": "ca8ec4", "7f7f7f": "57647d", "cd0000": "f48191",
}


@dataclass(frozen=True)
class Snapshot:
    caption: str
    marker_time_ms: int
    capture_time_ms: int
    last_output_time_ms: int
    cells: tuple[tuple[Char, ...], ...]
    cursor: tuple[int, int] | None

    @property
    def lines(self) -> tuple[str, ...]:
        return tuple("".join(cell.data for cell in row) for row in self.cells)


@dataclass(frozen=True)
class Recording:
    title: str
    source_sha256: str
    capture_duration_ms: int
    selected_until_ms: int
    snapshots: tuple[Snapshot, ...]


def read_cast(cast_path: Path) -> Recording:
    """Replay output in file order, selecting only explicitly marked scenes."""
    raw = Path(cast_path).read_bytes()
    lines = raw.decode("utf-8").splitlines()
    if not lines:
        raise ValueError("The recording is empty")
    header = json.loads(lines[0])
    if (header.get("version"), header.get("width"), header.get("height")) != (2, WIDTH, HEIGHT):
        raise ValueError("Expected an asciicast v2 recording with an 80-by-25 terminal")

    screen = pyte.Screen(WIDTH, HEIGHT)
    stream = pyte.Stream(screen)
    snapshots = []
    caption = None
    marker_time = last_output = previous_time = 0.0
    ended = False
    selected_until = 0

    for line_number, line in enumerate(lines[1:], 2):
        if not line.strip():
            continue
        event = json.loads(line)
        if (not isinstance(event, list) or len(event) != 3
                or not isinstance(event[0], (int, float)) or isinstance(event[0], bool)
                or not math.isfinite(event[0]) or event[0] < previous_time
                or not isinstance(event[1], str) or not isinstance(event[2], str)):
            raise ValueError(f"Invalid or out-of-order cast event on line {line_number}")
        timestamp, kind, data = event
        previous_time = timestamp
        if ended:
            continue
        if kind == "o":
            stream.feed(data)
            last_output = timestamp
        elif kind == "r":
            if data != f"{WIDTH}x{HEIGHT}":
                raise ValueError("The plugin demo renderer requires a fixed 80-by-25 terminal")
        elif kind == "m":
            if caption is not None and any(row.strip() for row in screen.display):
                cells = tuple(
                    tuple(screen.buffer[y][x] for x in range(WIDTH))
                    for y in range(HEIGHT)
                )
                cursor = None if screen.cursor.hidden else (screen.cursor.x, screen.cursor.y)
                snapshots.append(Snapshot(
                    caption, round(marker_time * 1000), round(timestamp * 1000),
                    round(last_output * 1000), cells, cursor,
                ))
            if data.strip().lower() in ("[end]", "[teardown]"):
                ended = True
                selected_until = round(timestamp * 1000)
            else:
                if not data.strip():
                    raise ValueError(f"An action marker is empty on line {line_number}")
                caption, marker_time = data, timestamp

    if not ended:
        raise ValueError("Add an [end] marker before teardown; the renderer will not guess an exit frame")
    if not snapshots:
        raise ValueError("The recording has no nonblank, captioned terminal screens")
    return Recording(
        str(header.get("title") or Path(cast_path).stem),
        hashlib.sha256(raw).hexdigest(), round(previous_time * 1000),
        selected_until, tuple(snapshots),
    )


def _fonts() -> tuple[ImageFont.FreeTypeFont, ...]:
    """Use commonly available platform fonts, never a proportional terminal."""
    dejavu = Path("/usr/share/fonts/truetype/dejavu")
    menlo = Path("/System/Library/Fonts/Menlo.ttc")
    if (dejavu / "DejaVuSansMono.ttf").exists():
        return (
            ImageFont.truetype(str(dejavu / "DejaVuSansMono.ttf"), 16),
            ImageFont.truetype(str(dejavu / "DejaVuSansMono-Bold.ttf"), 16),
            ImageFont.truetype(str(dejavu / "DejaVuSansMono-Oblique.ttf"), 16),
            ImageFont.truetype(str(dejavu / "DejaVuSansMono-BoldOblique.ttf"), 16),
            ImageFont.truetype(str(dejavu / "DejaVuSans-Bold.ttf"), 27),
            ImageFont.truetype(str(dejavu / "DejaVuSans.ttf"), 18),
            ImageFont.truetype(str(dejavu / "DejaVuSans.ttf"), 13),
        )
    if menlo.exists():
        supplemental = Path("/System/Library/Fonts/Supplemental")
        return (
            ImageFont.truetype(str(menlo), 16),
            ImageFont.truetype(str(menlo), 16, index=1),
            ImageFont.truetype(str(menlo), 16, index=2),
            ImageFont.truetype(str(menlo), 16, index=3),
            ImageFont.truetype(str(supplemental / "Arial Bold.ttf"), 27),
            ImageFont.truetype(str(supplemental / "Arial.ttf"), 18),
            ImageFont.truetype(str(supplemental / "Arial.ttf"), 13),
        )
    raise RuntimeError("Install DejaVu Sans/Mono, or render on macOS with Menlo and Arial")


def _color(value: str, default: str) -> str:
    if value == "default":
        return "#" + default
    value = ANSI_COLORS.get(value, value)
    if not re.fullmatch(r"[0-9a-fA-F]{6}", value):
        raise ValueError(f"Unsupported terminal color {value!r}")
    return "#" + TERMINAL_PALETTE.get(value.lower(), value)


def _wrapped(text: str, font: ImageFont.FreeTypeFont, width: int) -> list[str]:
    """Wrap external labels without dropping words or clipping long paths."""
    lines = []
    for paragraph in text.splitlines() or [""]:
        current = ""
        for character in paragraph:
            if current and font.getlength(current + character) > width:
                space = current.rfind(" ")
                if space > 0:
                    lines.append(current[:space])
                    current = current[space + 1:] + character
                else:
                    lines.append(current)
                    current = character
            else:
                current += character
        lines.append(current)
    return lines


def _artwork(snapshot: Snapshot, *, title: str, index: int, total: int,
             fonts: tuple[ImageFont.FreeTypeFont, ...], caption_rows: int) -> Image.Image:
    mono, bold, italic, bold_italic, heading, body, small = fonts
    left, top, right, bottom = TERMINAL_BOX
    width = right + MARGIN
    image = Image.new("RGB", (width, bottom + 88 + caption_rows * 25), "#101521")
    draw = ImageDraw.Draw(image)
    draw.text((MARGIN, 22), "HIEWBIE", font=bold, fill="#7ce7d7")
    draw.text((right, 23), "Captured native terminal · 80 × 25", font=small,
              fill="#b9c9ed", anchor="ra")
    for row, line in enumerate(_wrapped(title, heading, right - left)):
        draw.text((MARGIN, 51 + row * 32), line, font=heading, fill="#f3f6ff")
    draw.rounded_rectangle((left - 8, top - 8, right + 8, bottom + 8), 8,
                           fill="#182136", outline="#3b4b6c")

    # Paint backgrounds first so the next cell cannot erase a wide glyph.
    for row, cells in enumerate(snapshot.cells):
        for column, cell in enumerate(cells):
            x, y = left + column * CELL_WIDTH, top + row * CELL_HEIGHT
            bg = cell.fg if cell.reverse else cell.bg
            draw.rectangle((x, y, x + CELL_WIDTH - 1, y + CELL_HEIGHT - 1),
                           fill=_color(bg, "dce6fa" if cell.reverse else "0e1526"))
    baseline = mono.getmetrics()[0]
    for row, cells in enumerate(snapshot.cells):
        for column, cell in enumerate(cells):
            x, y = left + column * CELL_WIDTH, top + row * CELL_HEIGHT
            fg = cell.bg if cell.reverse else cell.fg
            foreground = _color(fg, "0e1526" if cell.reverse else "dce6fa")
            font = (bold_italic if cell.bold else italic) if cell.italics else (bold if cell.bold else mono)
            if cell.data and cell.data != " ":
                draw.text((x, y + baseline), cell.data, font=font, fill=foreground, anchor="ls")
            if cell.underscore:
                draw.line((x, y + CELL_HEIGHT - 3, x + CELL_WIDTH - 1, y + CELL_HEIGHT - 3),
                          fill=foreground)
            if cell.strikethrough:
                draw.line((x, y + CELL_HEIGHT // 2, x + CELL_WIDTH - 1, y + CELL_HEIGHT // 2),
                          fill=foreground)
    if snapshot.cursor is not None:
        column, row = snapshot.cursor
        if 0 <= column < WIDTH and 0 <= row < HEIGHT:
            x, y = left + column * CELL_WIDTH, top + row * CELL_HEIGHT
            draw.line((x, y + CELL_HEIGHT - 2, x + CELL_WIDTH - 1, y + CELL_HEIGHT - 2),
                      fill="#ffffff", width=2)

    for row, line in enumerate(_wrapped(snapshot.caption, body, right - left)):
        draw.text((MARGIN, bottom + 28 + row * 25), line, font=body, fill="#e2eaff")
    draw.text((MARGIN, image.height - 30), "Captured terminal cells · reading time adjusted", font=small,
              fill="#9babca")
    draw.text((right, image.height - 30), f"{index + 1} / {total}", font=small,
              fill="#7ce7d7", anchor="ra")
    return image


def render_cast(cast_path: Path, output_gif: Path, *, title: str | None = None,
                hold_ms: int = HOLD_MS, poster_path: Path | None = None,
                contact_sheet_path: Path | None = None) -> dict:
    """Save a GIF and optional review images, returning JSON-safe provenance."""
    if isinstance(hold_ms, bool) or not isinstance(hold_ms, int) or hold_ms < 10 or hold_ms % 10:
        raise ValueError("hold_ms must be a positive multiple of 10 (GIF time resolution)")
    recording = read_cast(Path(cast_path))
    fonts = _fonts()
    title = recording.title if title is None else title
    if len(_wrapped(title, fonts[4], WIDTH * CELL_WIDTH)) > 2:
        raise ValueError("Choose a title that fits on at most two lines above the terminal")
    caption_rows = max(len(_wrapped(frame.caption, fonts[5], WIDTH * CELL_WIDTH))
                       for frame in recording.snapshots)
    images = [
        _artwork(frame, title=title, index=index, total=len(recording.snapshots),
                 fonts=fonts, caption_rows=caption_rows)
        for index, frame in enumerate(recording.snapshots)
    ]
    width, height = images[0].size
    # Every GIF frame uses one palette sampled from the complete demonstration.
    # Nearest-neighbor sampling retains the rendered colors without introducing
    # blended colors that never appeared in the terminal.
    sample_width, sample_height = width // 2, height // 2
    strip = Image.new("RGB", (sample_width, sample_height * len(images)))
    for index, image in enumerate(images):
        strip.paste(image.resize((sample_width, sample_height), Image.Resampling.NEAREST),
                    (0, sample_height * index))
    palette = strip.quantize(colors=256, dither=Image.Dither.NONE)
    indexed = [image.quantize(palette=palette, dither=Image.Dither.NONE) for image in images]
    output_gif = Path(output_gif)
    output_gif.parent.mkdir(parents=True, exist_ok=True)
    indexed[0].save(output_gif, save_all=True, append_images=indexed[1:],
                    duration=[hold_ms] * len(images), loop=0, disposal=1, optimize=False)

    if poster_path is not None:
        poster_path = Path(poster_path)
        poster_path.parent.mkdir(parents=True, exist_ok=True)
        images[-1].save(poster_path)
    if contact_sheet_path is not None:
        contact_sheet_path = Path(contact_sheet_path)
        contact_sheet_path.parent.mkdir(parents=True, exist_ok=True)
        columns = min(3, len(images))
        thumb_width = 400
        thumb_height = round(height * thumb_width / width)
        sheet = Image.new("RGB", (columns * thumb_width,
                                  math.ceil(len(images) / columns) * thumb_height), "#101521")
        for index, image in enumerate(images):
            thumb = image.resize((thumb_width, thumb_height), Image.Resampling.LANCZOS)
            sheet.paste(thumb, (index % columns * thumb_width, index // columns * thumb_height))
        sheet.save(contact_sheet_path)

    return {
        "frames": len(images), "width": width, "height": height,
        "duration_ms": len(images) * hold_ms, "hold_ms": hold_ms,
        "capture_duration_ms": recording.capture_duration_ms,
        "selected_until_ms": recording.selected_until_ms,
        "source_cast": str(cast_path), "source_sha256": recording.source_sha256,
        "timing": "Each selected screen uses a fixed GIF reading time; source timestamps are independent.",
        "steps": [
            {"caption": frame.caption, "marker_time_ms": frame.marker_time_ms,
             "capture_time_ms": frame.capture_time_ms,
             "last_output_time_ms": frame.last_output_time_ms}
            for frame in recording.snapshots
        ],
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cast", type=Path, help="asciicast v2 with action markers and a final [end]")
    parser.add_argument("output", type=Path, help="output GIF")
    parser.add_argument("--title")
    parser.add_argument("--hold-ms", type=int, default=HOLD_MS)
    parser.add_argument("--poster", type=Path)
    parser.add_argument("--contact-sheet", type=Path)
    args = parser.parse_args()
    metadata = render_cast(args.cast, args.output, title=args.title, hold_ms=args.hold_ms,
                           poster_path=args.poster, contact_sheet_path=args.contact_sheet)
    print(json.dumps(metadata, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
