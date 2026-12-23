#!/usr/bin/env python3
"""Record the native NES workflow with the README screencast renderer."""

import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from PIL import Image

from pty_smoke import (
    DOWN, END, ESC, F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, HOME, PAGE_DOWN, RIGHT, UP,
    PtySession, bracketed_paste, nes_fixture, nes_switch_carts,
)
from record_demo import (
    FADE_LEVELS, FADE_STEP_MS, KEY_HOLD_MS, artwork, demo_fonts, key_overlay, scene_recorder,
)


ASSETS_CHAPTER = "Load the homebrew asset profile"
PROFILE = Path(__file__).resolve().parents[1] / "plugins/nes-cartridge/profiles/void-lancer.json"


def install_plugin(directory: Path) -> dict[str, str]:
    """Install the NES plugin, and return the environment that finds it."""
    installed = directory / "config/hiewbie/extensions"
    installed.mkdir(parents=True)
    package = PROFILE.parents[1] / "nes-cartridge.hxe"
    shutil.copyfile(package, installed / package.name)
    return {
        "XDG_CONFIG_HOME": str(directory / "config"),
        "XDG_STATE_HOME": str(directory / "state"),
        "XDG_CACHE_HOME": str(directory / "cache"),
    }


def capture(directory: Path, binary: Path, rom: Path):
    """Film the original and the generated examples in isolated PTYs."""
    environment = install_plugin(directory)
    main = list(homebrew(directory, binary, rom, environment))
    cut = next(i for i, scene in enumerate(main) if scene.title == ASSETS_CHAPTER)
    yield from main[:cut]
    yield from switch_banks(directory, binary, environment)
    yield from decoded_asset(directory, binary, environment)
    yield from main[cut:]


def switch_banks(directory, binary, environment):
    for board, data in zip(("UxROM", "CNROM"), nes_switch_carts()):
        path = directory / (board.lower() + ".nes")
        path.write_bytes(data)
        with PtySession(
            binary.resolve(), path, board, record=True, read_only=True, session_seconds=60,
            editor_environment=environment,
            editor_options=("--ini", str(directory / "hiew8.ini"), "--mode", "hex"),
        ) as session:
            _, press = scene_recorder(session, directory, "Select a switchable bank",
                                          f"Generated example  /  {board}", settle=True)
            if board == "UxROM":
                yield from press(F8 + F6, "F8, F6  ·  The lower CPU window has no bank yet",
                                 ("F8, F6", "Inspect UxROM"), 2500, visible="unresolved")
                yield from press(b"p", "P  ·  Map PRG bank 0 at $8000",
                                 ("P", "Select PRG bank 0"), 1700, visible="PRG    0    selected")
                yield from press(b"p", "P  ·  Bank 1 now backs the same CPU address",
                                 ("P", "Switch to bank 1"), 2300, visible="PRG    1    selected")
                yield from press(b"1", "1  ·  Follow NMI to the selected PRG bank",
                                 ("1", "Go to NMI in Hex"), 1600, visible="A9 42 60")
                yield from press(b"\r", "Enter  ·  Decode the selected bank at $8000",
                                 ("Enter", "Switch to Code"), 2200, visible="LDA         #$42")
            else:
                yield from press(F8 + F7, "F8, F7  ·  Choose a CHR bank for the PPU",
                                 ("F8, F7", "Inspect CNROM"), 2000, visible="Select a CNROM CHR bank")
                for bank, offset in enumerate(("8010", "A010")):
                    yield from press(b"c", f"C  ·  CHR bank {bank} starts at file offset {offset}",
                                     ("C", f"Select CHR bank {bank}"), 1900, visible=f"FO 0000{offset}")
                yield from press(DOWN, "Down  ·  Select the second pixel row",
                                 ("↓", "Next row"), 1300, visible="Pixel (0,1)")
                yield from press(b"h", "H  ·  Inspect the high plane at file offset A019",
                                 ("H", "Open the high plane"), 2200, visible="0000A019")
            session.send(ESC, "Close generated example", expect_exit=True)
            session.finish()
            session.expect_file(data)


def decoded_asset(directory, binary, environment):
    path = directory / "runs.nes"
    original = bytes(nes_fixture())
    path.write_bytes(original)
    layout = Path(__file__).resolve().parents[1] / "tests/fixtures/nes-assets.json"
    shutil.copyfile(layout, directory / "assets.json")
    with PtySession(
        binary.resolve(), path, "NES run-length decoding", record=True, read_only=True,
        session_seconds=60, editor_options=("--ini", str(directory / "hiew8.ini"), "--mode", "hex"),
        editor_environment=environment,
    ) as session:
        _, press = scene_recorder(session, directory, "Export a compressed resource",
                                  "Generated example  /  RLE pairs", settle=True)
        yield from press(F8 + F9 + F10, "F8, F9, F10  ·  Choose a layout for the test ROM",
                         ("F8, F9, F10", "Load a profile"), 1300, visible="JSON file name")
        yield from press(bracketed_paste(b"assets.json") + b"\r", "Paste, Enter  ·  Verify the generated fixture",
                         ("Paste, Enter", "Load assets.json"), 1600, visible="Asset 1/5")
        yield from press(END + b"\r", "End, Enter  ·  Decode three runs into six bytes",
                         ("End, Enter", "Inspect RLE pairs"), 2400, visible="41 41 41 42 42 43")
        yield from press(F9, "F9  ·  Store decoded data in a new file",
                         ("F9", "Export decoded data"), 1400, visible="Store decoded bytes")
        decoded = directory / "runs.bin"
        yield from press(b"runs.bin\r", "runs.bin, Enter  ·  Save AAABBC outside the ROM",
                         ("runs.bin, Enter", "Save"), 2200, commit_path=decoded, visible="Exported 6 decoded bytes")
        if decoded.read_bytes() != b"AAABBC":
            session.fail("the RLE output was incorrect")
        session.send(ESC * 3, "Leave the resource, list and header")
        session.send(ESC, "Close the fixture", expect_exit=True)
        session.finish()
        session.expect_file(original)


def homebrew(directory: Path, binary: Path, rom: Path, environment: dict[str, str]):
    original = rom.read_bytes()
    if original[:4] != b"NES\x1a":
        raise ValueError("An iNES cartridge is required")
    folder = directory / "cartridges"
    folder.mkdir()
    copy = folder / "void-lancer.nes"
    shutil.copyfile(rom, copy)
    os.chmod(copy, 0o644)
    # Fixed source revision date, independent of the local download time.
    os.utime(copy, (1796947229, 1796947229))
    ini = directory / "hiew8.ini"
    ini.write_text("[HiewIni 5.03]\n", encoding="utf-8")
    with PtySession(
        binary.resolve(), copy, "NES homebrew", record=True, start_in_picker=True,
        read_only=False, editor_options=("--ini", str(ini)),
        editor_environment=environment, session_seconds=360,
    ) as session:
        def chapter(title, detail):
            return scene_recorder(session, directory, title, detail, public_folder=folder.name, settle=True)

        def at(scene, cpu, first):
            # A matching operand elsewhere in the viewport is not a successful jump.
            status, top = ["".join(cell.data for cell in row) for row in scene.cells[:2]]
            origin = f".{first:08X}:" if first else " 00000000:"
            if f".{cpu:08X}" not in status or origin not in top or "2A03" not in status:
                session.fail(f"unexpected Code cursor or viewport at CPU {cpu:04X}")

        frame, press = chapter("Open a homebrew cartridge", "VOID LANCER  /  NROM")
        yield frame("Files  ·  Open a working copy of VOID LANCER", 1400, visible=copy.name)
        yield from press(DOWN, "Down  ·  Select Void Lancer in Files",
                         ("↓", "Select the ROM"), 1300, visible=copy.name)
        yield from press(b"\r", "Enter  ·  Open the cartridge in Text",
                         ("Enter", "Open the file"), 1600, visible="Unwrap")
        shutil.copyfile(PROFILE, folder / PROFILE.name)
        yield from press(F4, "F4  ·  Choose the editor mode",
                         ("F4", "Select mode"), 2000, visible="Select mode")
        yield from press(F2, "F2  ·  Read the NES signature in Hex",
                         ("F2", "Switch to Hex"), 2300, visible="4E 45 53 1A")

        frame, press = chapter("Read the cartridge header", "VOID LANCER  /  iNES")
        yield from press(F8, "F8  ·  Check PRG, CHR, timing and vectors",
                         ("F8", "Inspect the header"), 3800, visible="iNES cartridge")
        yield from press(F2, "F2  ·  Inspect the cartridge flags",
                         ("F2", "Show flags"), 1800, visible="Flags 6")
        yield from press(ESC + F10, "Esc, F10  ·  Trace the vector words to the file",
                         ("Esc, F10", "Browse the directory"), 2000, visible="NES structures")
        yield from press(ESC + F3, "Esc, F3  ·  Read header bytes, bits and field values",
                         ("Esc, F3", "Inspect fields"), 2400, visible="00000006: Mirroring")
        yield from press(b"m" + F3, "M, F3  ·  Inspect the two mirroring options",
                         ("M, F3", "Choose mirroring"), 1900, visible="Horizontal")
        yield from press(UP + b"\r", "Up, Enter  ·  Review one flag at file offset 6",
                         ("↑, Enter", "Check the change"), 2300, visible="Review Mirroring FO 6: 01 -> 00")
        yield from press(ESC + ESC, "Esc twice  ·  Leave vertical mirroring intact",
                         ("Esc ×2", "Cancel and return"), 1400, visible="2Flags")
        session.expect_file(original)

        frame, press = chapter("Map the cartridge to the CPU and PPU", "VOID LANCER  /  NROM")
        yield from press(F6, "F6  ·  Inspect fixed PRG windows and vector targets",
                         ("F6", "Browse banks"), 2600, visible="CPU $8000-BFFF")
        yield from press(DOWN, "Down  ·  Find PRG bank 1 at CPU address $C000",
                         ("↓", "Select bank 1"), 1800, visible="00004010")
        yield from press(RIGHT, "Right  ·  Find CHR bank 0 at PPU address $0000",
                         ("→", "Inspect CHR"), 2400, visible="CHR bank  Offset")
        yield from press(ESC, "Esc  ·  Return to the cartridge header",
                         ("Esc", "Close the bank list"), 1000, visible="2Flags")
        reset = yield from press(F5, "F5  ·  Go to RESET at $8000 and stay in Hex",
                                 ("F5", "Go to the entry point"), 2100, visible=".00008000:  78 D8 A2 40")
        if "2A03" in "".join(cell.data for cell in reset.cells[0]):
            session.fail("Entry changed the view before Enter")
        opened = yield from press(b"\r", "Enter  ·  Decode the same bytes in the editor",
                                  ("Enter", "Switch to Code"), 2100, visible="LDX         #$40")
        at(opened, 0x8000, 0)
        aligned = yield from press(HOME, "Home  ·  Bring RESET to the first line",
                                   ("Home", "Start at $8000"), 2700, visible="BMI         $801F")
        at(aligned, 0x8000, 0x8000)

        frame, press = chapter("Follow a branch and return", "NES  /  Ricoh 2A03  /  Code")
        caption = "Down  ·  Step through RESET to BMI at $801A"
        yield frame(caption, hint=("↓ ×12", "Step by instruction"))
        for address in (0x8001, 0x8002, 0x8004, 0x8007, 0x8009, 0x800A, 0x800B,
                        0x800E, 0x8011, 0x8014, 0x8017, 0x801A):
            session.send(DOWN, f"Step to {address:04X}")
            stepped = frame(caption, 240 if address != 0x801A else 2400)
            at(stepped, address, 0x8000)
            yield stepped
        jumped = yield from press(b"1", "1  ·  Follow BMI to the next BIT $2002 at $801F",
                                  ("1", "Follow the branch"), 3000, visible="BMI         $8027")
        at(jumped, 0x801F, 0x801F)
        returned = yield from press(b"0", "0  ·  Restore the cursor and the original viewport",
                                    ("0", "Return to $801A"), 2700, visible="BMI         $801F")
        at(returned, 0x801A, 0x8000)

        yield from press(F5 + b".8045", "F5, .8045  ·  Address the CPU window with a dot",
                         ("F5, .8045", "Type the CPU address"), 1900, visible=".8045")
        call = yield from press(b"\r", "Enter  ·  Locate the call to $8B46",
                                ("Enter", "Go to $8045"), 2300, visible="JSR         $8B46")
        at(call, 0x8045, 0x8045)
        subroutine = yield from press(b"1", "1  ·  Read the subroutine at $8B46",
                                      ("1", "Follow JSR"), 2800, visible="LDA         #$F8")
        at(subroutine, 0x8B46, 0x8B46)
        returned = yield from press(b"0", "0  ·  Return to the call site",
                                    ("0", "Back to the caller"), 1900, visible="JSR         $8B46")
        at(returned, 0x8045, 0x8045)

        frame, press = chapter("Trace a CHR pixel to its bytes", "NES  /  CHR-ROM  /  2 bpp")
        yield from press(F8 + F7, "F8, F7  ·  Open the pattern table from the header",
                         ("F8, F7", "Browse CHR tiles"), visible="NES CHR tiles")
        caption = "]  ·  Browse six tiles, 16 bytes at a time"
        yield frame(caption, hint=("] ×6", "Next tile"))
        for tile in range(1, 7):
            session.send(b"]", f"Tile {tile}")
            yield frame(caption, 380 if tile != 6 else 2400, visible=f"Tile {tile:03}")
        caption = "Arrows  ·  Locate both bitplanes for pixel (3,3)"
        yield frame(caption, hint=("→ ×3  ↓ ×3", "Select a pixel"))
        for key, x, y in [(RIGHT, 1, 0), (RIGHT, 2, 0), (RIGHT, 3, 0),
                          (DOWN, 3, 1), (DOWN, 3, 2), (DOWN, 3, 3)]:
            session.send(key, f"Pixel {x},{y}")
            session.wait_for_screen(f"Pixel ({x},{y})", "Pixel cursor did not move")
            yield frame(caption, 240 if y != 3 else 2800, visible=f"L {0x8070 + y:08X}")
        yield from press(b"0", "0  ·  Review both bitplane bytes",
                         ("0", "Set color index 0"), 3200, visible="Review pixel (3,3): 3 -> 0")

        frame, press = chapter("Review and save a pixel edit", "VOID LANCER  /  Working copy")
        after = "00 18 24 4A-5A 24 18 00-00 00 18 2C"
        before = "00 18 24 5A-5A 24 18 00-00 00 18 3C"
        yield from press(b"\r", "Enter  ·  Stage both bytes in Hex at 8073 and 807B",
                         ("Enter", "Stage one edit"), 2800, visible=after)
        yield from press(b"\x1a", "Ctrl+Z  ·  Restore 5A and 3C together",
                         ("Ctrl+Z", "Undo"), 2200, visible=before)
        yield from press(b"\x19", "Ctrl+Y  ·  Reapply 4A and 2C together",
                         ("Ctrl+Y", "Redo"), 2200, visible=after)
        session.expect_file(original)
        yield from press(F9, "F9  ·  Save two bytes in the working copy",
                         ("F9", "Save"), 2300, commit_path=copy, visible="9Files")
        expected = bytearray(original)
        expected[0x8073] &= ~0x10
        expected[0x807B] &= ~0x10
        session.expect_file(bytes(expected))

        frame, press = chapter("Export the selected tile", "VOID LANCER  /  CHR-ROM")
        yield from press(F8 + F7, "F8, F7  ·  Inspect the saved tile under the cursor",
                         ("F8, F7", "Reopen tile 6"), 2400, visible="Tile 006")
        yield from press(F2, "F2  ·  Mark the 16 bytes that make up this tile",
                         ("F2", "Mark the tile"), 2000, visible="00008070")
        output = folder / "tile.bin"
        yield from press(F2, "F2  ·  Open Write Block with the marked range",
                         ("F2", "Write block"), 1700, visible="00008070-0000807F")
        yield from press(output.name.encode() + b"\r\r", "tile.bin, Enter twice  ·  Accept offset zero",
                         ("tile.bin, Enter ×2", "Choose format"), 1700, visible="As Is")
        yield from press(b"\r", "Enter  ·  Export both bitplanes as stored",
                         ("Enter", "Export 16 bytes"), 2200, commit_path=output, visible="Exported 16 block bytes")
        if output.read_bytes() != expected[0x8070:0x8080]:
            session.fail("the exported tile does not match the edited CHR bytes")
        yield from press(b"*", "*  ·  Clear the block selection",
                         ("*", "Clear the block"), 1300, visible="Block cleared")

        frame, press = chapter(ASSETS_CHAPTER, "VOID LANCER  /  Resources")
        yield from press(F8 + F9, "F8, F9  ·  Open Assets for Void Lancer",
                         ("F8, F9", "Browse resources"), 2200, visible="No asset profile selected")
        yield from press(F10 + bracketed_paste(PROFILE.name.encode()), "F10, Paste  ·  Choose a layout for this release",
                         ("F10, Paste", PROFILE.name), 2000, visible=PROFILE.name)
        yield from press(b"\r", "Enter  ·  Verify the ROM and load 13 resources",
                         ("Enter", "Load resources"), 3000, visible="Asset 1/13")
        yield from press(DOWN + b"\r", "Down, Enter  ·  Read the 32 stored palette indices",
                         ("↓, Enter", "Title colors"), 2400, visible="32 palette indices")
        yield from press(ESC + DOWN + b"\r", "Esc, Down, Enter  ·  Find START at file offset 229B",
                         ("Esc, ↓, Enter", "Menu text"), 2300, visible="000  START")
        yield from press(F3, "F3  ·  Inspect the first byte of START",
                         ("F3", "Edit the selected byte"), 1700, visible="0000229B: 53")
        yield from press(b"73\r", "73, Enter  ·  Compare S and s at the same offset",
                         ("73, Enter", "Review the byte"), 2500, visible="Review asset FO 0000229B: 53 -> 73")
        yield from press(ESC + ESC, "Esc twice  ·  Keep the original menu text",
                         ("Esc ×2", "Cancel and return"), 1500, visible="Asset 3/13")

        frame, press = chapter("Follow a pointer back into the ROM", "VOID LANCER  /  Vectors")
        yield from press(DOWN, "Down  ·  Locate the interrupt vector table",
                         ("↓", "Interrupt vectors"), 2200, visible="Asset 4/13")
        yield from press(b"\r", "Enter  ·  Read the first pointer at file offset 800A",
                         ("Enter", "Select the NMI pointer"), 2700, visible="0000800A   $8096")
        yield from press(b"\r", "Enter  ·  Follow $8096 to PRG bank 0 in Hex",
                         ("Enter", "Follow the pointer"), 2600, visible=".00008096")

        frame, press = chapter("Explore the title screen", "VOID LANCER  /  Nametable")
        yield from press(F8 + F9, "F8, F9  ·  Reopen Assets with the same profile",
                         ("F8, F9", "Return to Assets"), 1900, visible="Asset 1/13")
        yield from press(b"\r", "Enter  ·  Inspect tile IDs in the title map",
                         ("Enter", "Open the nametable"), 2400, visible="Cell (0,0)")
        yield from press(PAGE_DOWN + DOWN, "Page Down, Down  ·  Find the title lettering",
                         ("PgDn, ↓", "Move to row 9"), 1700, visible="Cell (0,9)")
        caption = "Right  ·  Select tile $44 in column 10"
        yield frame(caption, hint=("→ ×10", "Move to the letter D"))
        for x in range(1, 11):
            session.send(RIGHT, f"Cell {x},9")
            yield frame(caption, 160 if x < 10 else 2300, visible=f"Cell ({x},9)")
        yield from press(b" ", "Space  ·  Combine tile IDs, attributes and palette",
                         ("Space", "Preview in color"), 3500, visible="Pattern FO 00008450")
        yield from press(F7, "F7  ·  Inspect the letter D and its palette",
                         ("F7", "Open tile $44"), 3100, visible="Tile 068")
        yield from press(ESC, "Esc  ·  Return to the same map cell",
                         ("Esc", "Back to the map"), 2100, visible="Cell (10,9)")
        yield from press(b"a", "A  ·  Read the attribute byte at file offset 2422",
                         ("A", "Open the attribute"), 2500, visible=".0000A412")

        _, press = chapter("Find the cartridge index", "VOID LANCER  /  NES extension")
        yield from press(F1, "F1  ·  Open Help in the Hex editor",
                         ("F1", "Open Help"), 1400, visible="[Hex]")
        yield from press(b"/nes cartridge index", "/  ·  Filter commands by the installed extension",
                         ("/nes cartridge index", "Find the index"), 2400, visible="extension.nes-cartridge.inspect")
        yield from press(b"\r", "Enter  ·  Inspect the current mapping and vectors",
                         ("Enter", "Run the NES extension"), 2800, visible="Mapper 0  NROM")
        yield from press(END, "End  ·  Locate map, attribute and palette ranges",
                         ("End", "Browse indexed assets"), 2800, visible="Asset Victory colors")
        yield from press(ESC, "Esc  ·  Return to the attribute byte in Hex",
                         ("Esc", "Close the index"), 1500, visible=".0000A412")

        frame, press = chapter("Browse stage graphics", "VOID LANCER  /  Stage 1")
        yield from press(F8 + F9, "F8, F9  ·  Return to the resource list",
                         ("F8, F9", "Browse resources"), 1600, visible="Asset 1/13")
        yield from press(DOWN * 4, "Down four times  ·  Select Stage 1 at offset 2450",
                         ("↓ ×4", "Select Stage 1"), 1700, visible="Asset 5/13")
        yield from press(b"\r", "Enter  ·  Open the stage nametable",
                         ("Enter", "Inspect the map"), 1700, visible="Cell (0,0)")
        yield from press(DOWN * 4 + RIGHT * 4, "Arrows  ·  Locate the first cluster of tiles",
                         ("↓ ×4  → ×4", "Select cell (4,4)"), 1800, visible="Cell (4,4)")
        yield from press(b" ", "Space  ·  Preview Stage 1 with its own palette",
                         ("Space", "Show the graphics"), 3200, visible="Stage 1 colors   (preview RGB)")
        yield from press(PAGE_DOWN, "Page Down  ·  Scroll the color preview",
                         ("PgDn", "Move down eight rows"), 1700, visible="Cell (4,12)")
        yield from press(RIGHT * 5 + DOWN * 5, "Arrows  ·  Explore the graphics around cell (9,17)",
                         ("→ ×5  ↓ ×5", "Pan the map"), 4000, visible="Cell (9,17)")
        session.send(ESC, "Return to the list")
        session.send(ESC + ESC, "Close Assets and the header")
        session.send(ESC, "Exit viewer", expect_exit=True)
        session.finish()
        session.expect_file(bytes(expected))
        if rom.read_bytes() != original:
            session.fail("the source ROM changed")


def reading_time(scene):
    # Keep the README key cue and the longer inspection pauses. Move through
    # routine confirmations and uninterrupted arrow-key sequences faster.
    if scene.clean_ms < 600:
        return max(120, scene.clean_ms * 3 // 4)
    if scene.clean_ms <= 2000:
        return max(920, scene.clean_ms - 320)
    return max(2000, scene.clean_ms - 240)


def duration(scene):
    if scene.key_hint:
        return round(KEY_HOLD_MS / 40) + len(FADE_LEVELS) * round(FADE_STEP_MS / 40)
    return round(reading_time(scene) / 40)


def chapter_metadata(scenes, path):
    chapters = []
    elapsed = 0
    for scene in scenes:
        if not chapters or chapters[-1][1] != scene.title:
            chapters.append((elapsed, scene.title))
        elapsed += duration(scene)
    metadata = [";FFMETADATA1"]
    for i, (start, name) in enumerate(chapters):
        end = chapters[i + 1][0] if i + 1 < len(chapters) else elapsed
        metadata += ["[CHAPTER]", "TIMEBASE=1/25", f"START={start}", f"END={end}", f"title={name}"]
        print(f"{start // 1500:02}:{start // 25 % 60:02}  {name}", flush=True)
    path.write_text("\n".join(metadata) + "\n", encoding="utf-8")


def encode(scenes, output: Path, metadata: Path) -> None:
    fonts = demo_fonts()
    titles = list(dict.fromkeys(frame.title for frame in scenes))
    output.parent.mkdir(parents=True, exist_ok=True)
    size = artwork(scenes[0], fonts, 0, len(titles)).size
    # Double each source pixel before 4:2:0 sampling to preserve cell edges.
    chapter_metadata(scenes, metadata)
    command = [
        "ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo",
        "-pix_fmt", "rgb24", "-s", f"{size[0]}x{size[1]}", "-r", "25", "-i", "-",
        "-f", "ffmetadata", "-i", str(metadata), "-map", "0:v", "-map_chapters", "1",
        "-vf", "scale=2*iw:2*ih:flags=neighbor:out_color_matrix=bt709,"
               "setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709",
        "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "23",
        "-preset", "slow", "-g", "350",
        "-x264-params", "colorprim=bt709:transfer=bt709:colormatrix=bt709",
        "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709",
        "-movflags", "+faststart", str(output),
    ]
    with subprocess.Popen(command, stdin=subprocess.PIPE) as encoder:
        def hold(image, milliseconds):
            data = image.tobytes()
            for _ in range(round(milliseconds / 40)):
                encoder.stdin.write(data)

        for scene in scenes:
            rows = ["".join(cell.data for cell in row) for row in scene.cells]
            if any(path in row for row in rows for path in ("/Users/", "/var/", "/tmp/", "<fixture>", "/cartridges")):
                raise ValueError("Private path survived terminal capture")
            if fonts[-1].getlength(scene.caption) > 790 - 23 * len(titles):
                raise ValueError(f"Caption overlaps chapter progress: {scene.caption}")
            clean = artwork(scene, fonts, titles.index(scene.title), len(titles))
            if scene.key_hint:
                cue = key_overlay(clean, scene.key_hint, fonts)
                hold(cue, KEY_HOLD_MS)
                for opacity in FADE_LEVELS:
                    hold(Image.blend(clean, cue, opacity), FADE_STEP_MS)
            else:
                hold(clean, reading_time(scene))
        encoder.stdin.close()
        if encoder.wait() != 0:
            raise RuntimeError("MP4 encoding failed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--rom", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="hiewbie-nes-demo-") as work:
        scenes = list(capture(Path(work).resolve(), args.binary, args.rom))
        encode(scenes, args.output, Path(work) / "chapters.txt")


if __name__ == "__main__":
    main()
