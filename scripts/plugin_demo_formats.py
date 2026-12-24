"""Native plugin demonstrations using generated files and the real editor.

The common recorder supplies the ``demo`` object. Every visible frame comes
from its PTY session; these scenarios only send keys and verify resulting
screens/files. Fixtures follow the existing cases in ``pty_smoke.py``. The
known-file case uses the manifest's loopback server and a labeled generated
reply. No inspected file or request is sent to a public service.
"""

from __future__ import annotations

from collections.abc import Callable
import hashlib
import http.server
import io
import json
from pathlib import Path
import shutil
import struct
import threading
from typing import Any
import zipfile
import zlib

from pty_smoke import (
    BACKSPACE,
    DOWN,
    END,
    ESC,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F8,
    F9,
    F11,
    LEFT,
    RIGHT,
    UP,
    bracketed_paste,
    pe_fixture_bytes,
    pe_goto_alignment_fixture,
)

ENTER = b"\r"
SHIFT_F12 = b"\x1b[24;2~"
CTRL_F10 = b"\x1b[21;5~"
ALT_F1 = b"\x1b[1;3P"
CTRL_A = b"\x01"
SHIFT_F8 = b"\x1b[19;2~"
HEX_OPTIONS = ("--mode", "hex")


def _file_argument(demo: Any, path: Path, label: str, result: str) -> None:
    """Show the actual supplied filename before submitting its form."""
    demo.press(bracketed_paste(path.name.encode()), f"Choose {path.name}: {label}",
               visible=path.name)
    demo.press(ENTER, "Enter: run with the selected file", visible=result)


def banked_cartridge() -> bytes:
    """The BNK1 cartridge of the banked-map README, 12,304 bytes."""
    nop = b"\xea"
    fixed = bytes.fromhex("a901200080" "4c05f0" "40")  # LDA #1; JSR 8000; JMP F005; RTI
    fixed += nop * (0xffa - len(fixed)) + bytes.fromhex("08f000f008f0")
    bank0 = bytes.fromhex("a20060")  # LDX #0; RTS
    bank1 = bytes.fromhex("a001ea60")  # LDY #1; NOP; RTS
    return (b"BNK1\x02" + bytes(11) + fixed + bank0 + nop * (0x1000 - len(bank0))
            + bank1 + nop * (0x1000 - len(bank1)))


def banked_map(demo: Any) -> None:
    """Goto, branch and bank switching through the map of the plugin."""
    original = banked_cartridge()
    path = demo.write("demo.bnk", original)
    # The map has no decoder of its own; the 2A03 is in the NES plugin.
    install(demo, "examples/plugins/banked-map/banked-map.hxe",
            "plugins/nes-cartridge/nes-cartridge.hxe")
    demo.open(path, caption="Banked map: a generated toy cartridge with two switchable banks",
              editor_options=HEX_OPTIONS)
    demo.press(F11, "F11: the installed plugins are in the list",
               visible="Banked cartridge map")
    demo.press(DOWN * 2, "Down: select Banked cartridge map", visible="maps addresses")
    demo.press(ENTER, "Enter: the plugin lists the ranges, banks and vectors",
               visible="Switchable bank 1")
    demo.press(ESC, "Esc: return to the list", visible="maps addresses")
    demo.press(ESC, "Esc: return to the editor")
    demo.press(F5 + bracketed_paste(b".F000") + ENTER,
               "F5, .F000: the plugin maps CPU address F000 to the fixed bank",
               visible="0000F000")
    demo.press(CTRL_A + b"7" + ENTER, "Ctrl+A, 7, Enter: decode with the 2A03 of the installed NES plugin",
               visible="JSR         $8000")
    demo.press(b"1", "1: follow JSR 8000 into the selected bank 0", visible="LDX         #$00")
    demo.press(SHIFT_F8, "Shift+F8: the slot, its banks and the vectors of the map",
               visible="Switchable")
    demo.press(DOWN + ENTER, "Down, Enter: show bank 1 at 8000", visible="LDY         #$01")
    demo.press(BACKSPACE, "Backspace: return to bank 0 at the same address",
               visible="LDX         #$00")
    demo.press(SHIFT_F8 + DOWN + DOWN + DOWN + ENTER,
               "Shift+F8, RESET: go to the entry vector", visible="JSR         $8000")
    demo.press(F5 + bracketed_paste(b".E000") + ENTER,
               "F5, .E000: the mirror shows the same bytes at E000", visible="0000E000")
    demo.finish(expected_bytes=original, escapes=1)


def hdf1_file() -> bytes:
    """The HDF1 file of the header-fields README, 64 bytes."""
    header = b"HDF1\x01\x05\x80\x00DEMO" + bytes(12) + bytes([3, 0, 0, 0, 32, 0])
    return header + struct.pack("<H", sum(header) & 0xFFFF) + bytes(range(32))


def install(demo: Any, *packages: str) -> None:
    """Put the packages into the extension directory of the session. The
    editor finds them there without a path."""
    for package in packages:
        source = Path(__file__).parents[1] / package
        demo.write(f"config/hiewbie/extensions/{source.name}", source.read_bytes())
        digest = hashlib.sha256(source.read_bytes()).hexdigest()
        demo.modules[source.stem] = {"artifact_sha256": digest}


def header_fields(demo: Any) -> None:
    """The F8 screens of the plugin, a child page, and a reviewed field edit."""
    original = hdf1_file()
    expected = bytearray(original)
    expected[6:8] = b"\x12\x34"
    expected[30:32] = struct.pack("<H", sum(expected[:30]) & 0xFFFF)
    path = demo.write("demo.hdf", original)
    install(demo, "examples/plugins/header-fields/header-fields.hxe")
    demo.open(path, caption="Header fields: a generated 64-byte HDF1 file",
              editor_options=HEX_OPTIONS)
    demo.press(F11, "F11: the installed plugin is in the list", visible="HDF1 header")
    demo.press(DOWN * 2, "Down: select HDF1 header", visible="shows F8 pages")
    demo.press(ENTER, "Enter: the plugin lists the fields of the file",
               visible="Load address    8000")
    demo.press(ESC, "Esc: return to the list", visible="shows F8 pages")
    demo.press(ESC, "Esc: return to the editor")
    demo.press(F8, "F8: the plugin shows the header page of the file",
               visible="Load address    8000")
    demo.press(DOWN * 8, "Down: the Flag bits row opens a child page",
               visible="Flag bits \u25ba")
    demo.press(ENTER, "Enter: the page of the flag bits", visible="Payload checksum")
    demo.press(ESC, "Esc: return to the header page", visible="Load address    8000")
    demo.press(UP * 5 + F3, "F3 on Load address: the prompt has the value now",
               visible="Value: 8000")
    demo.press(b"1234", "1234: the new load address", visible="Value: 1234")
    demo.press(ENTER, "Enter: the plugin proposes the field and its checksum",
               visible="the checksum follows it")
    demo.session.expect_file(original)
    demo.press(ENTER, "Enter: stage the change as one undo step",
               visible="Load address    1234")
    demo.session.expect_file(original)
    demo.press(ESC, "Esc: close the header")
    demo.press(F9, "F9: save the edited generated file", commit_path=path)
    demo.session.expect_file(bytes(expected))
    demo.finish(expected_bytes=bytes(expected), escapes=1)


def pxt1_file() -> bytes:
    """The PXT1 file of the tile-pixels README: three 1-bit and four 2-bit tiles."""
    return bytes.fromhex(
        "50585431030400003c42a581a599423c0066ffff7e3c1800183c7eff18181800"
        "33333333333333330f0f0f0f0f0f0f0f3c42b1a18183463c003c7e7e7e7c3800"
        "ff1010ffff0101ffefefef00fefefe0055aa55aa55aa55aa55aa55aa55aa55aa"
    )


def tile_pixels(demo: Any) -> None:
    """The pixels view of the plugin, and reviewed pixel edits."""
    original = pxt1_file()
    expected = bytearray(original)
    expected[0x08] = 0x1C
    expected[0x20] = 0x13
    expected[0x28] = 0x2F
    path = demo.write("demo.pxt", original)
    demo.open(path, caption="PXT1 tiles: a generated 96-byte PXT1 file",
              editor_options=HEX_OPTIONS)
    demo.load("tile-pixels")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.tile-pixels.tiles",
                 "Command index: the plugin draws the tiles, two pixels a character",
                 visible="Cell 0,0 = 0  FO 00000008")
    demo.press(RIGHT * 2, "Right: select pixel 2,0 of the first 1-bit tile",
               visible="Cell 2,0 = 3  FO 00000008")
    demo.press(b"0", "0: the plugin proposes the byte of the pixel",
               visible="PXT1 tiles proposes changes")
    demo.session.expect_file(original)
    demo.press(ESC, "Esc: discard the proposal; the tile returns",
               visible="Cell 2,0 = 3  FO 00000008")
    demo.press(b"0", "0: propose the pixel again", visible="00000008: 3C → 1C")
    demo.press(ENTER, "Enter: stage the byte as one undo step",
               visible="Staged 1 changed byte")
    demo.session.expect_file(original)
    demo.press(DOWN * 10, "Down: a pixel of the first 2-bit tile",
               visible="Cell 2,10 = 1  FO 00000020")
    demo.press(b"2", "2: one bit in each plane, two ranges",
               visible="2 bytes in 2 ranges, 00000020-00000028")
    demo.press(ENTER, "Enter: stage both bytes", visible="Staged 2 changed bytes")
    demo.press(ESC, "Esc: give the keys to the editor", visible="EDITMODE")
    demo.press(F9, "F9: save the edited generated file", commit_path=path)
    demo.session.expect_file(bytes(expected))
    demo.press(ESC, "Esc: close the pixels view", require_output=False)
    demo.finish(expected_bytes=bytes(expected), escapes=1)


def chip8_decoder(demo: Any) -> None:
    """Choose the decoder of the plugin and follow a target in Code."""
    # CLS; LD I, #20C; LD V0, #0C; LD V1, #08; DRW V0, V1, #5; JP #20A;
    # then the five bytes of the font digit 0.
    original = bytes.fromhex("00e0a20c600c6108d015120af0909090f0")
    path = demo.write("demo.ch8", original)
    demo.open(path, caption="CHIP-8 decoder: a generated 17-byte CHIP-8 program",
              editor_options=HEX_OPTIONS)
    demo.load("chip8-decoder")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.press(CTRL_A, "Ctrl+A: the plugin adds chip8-decoder.chip8 to the architectures",
               visible="chip8-decoder.chip8")
    demo.press(b"8", "8: select the CHIP-8 decoder of the plugin")
    demo.press(b"v", "V: CHIP-8 programs start at 200h, so set the raw base", visible="base")
    demo.press(bracketed_paste(b"200") + ENTER, "200, Enter: use 200h as the raw base")
    demo.press(ENTER, "Enter: show Code with the CHIP-8 decoder", visible="LD          I, #20C")
    demo.press(b"1", "1: the LD I target opens the sprite bytes in Hex", visible="0000000C")
    demo.press(BACKSPACE, "Backspace: return to Code", visible="LD          I, #20C")
    demo.press(CTRL_A + b"8", "Ctrl+A, 8: select the CHIP-8 decoder again",
               visible="CPU                    off")
    demo.press(b"c", "C: choose the COSMAC VIP profile", visible="CPU      COSMAC VIP CHIP-8")
    demo.press(b"c", "C: choose the SUPER-CHIP 1.1 profile", visible="CPU         SUPER-CHIP 1.1")
    demo.press(ESC, "Esc: return to Code with the new profile", visible="JP          #20A")
    demo.finish(expected_bytes=original, escapes=1)


def file_diff(demo: Any) -> None:
    original = bytes(range(128))
    other = bytearray(original)
    other[0x10:0x14] = b"DIFF"
    other[0x40:0x43] = b"NEW"
    path = demo.write("original.bin", original)
    comparison = demo.write("other-build.bin", bytes(other))
    demo.open(path, caption="Compare two generated files at the same offsets",
              editor_options=HEX_OPTIONS)
    demo.load("file-diff")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.file-diff.compare",
                 "Command index: choose the second file to compare", visible="Other file")
    _file_argument(demo, comparison, "two changed ranges", "2 differences")
    demo.press(F3, "F3: mark both changed ranges in the byte views",
               visible="Marked 2 findings")
    demo.press(DOWN + ENTER, "Enter: jump to the second difference at offset 40h",
               visible="00000040")
    demo.finish(expected_bytes=original, escapes=1)


def file_type(demo: Any) -> None:
    if shutil.which("file", path="/usr/bin:/bin") != "/usr/bin/file":
        raise RuntimeError("The file-type demonstration needs the real /usr/bin/file")
    original = b"Hello from the native Hiewbie plugin demonstration.\n"
    path = demo.write("hello.txt", original)
    demo.open(path, caption="Identify a generated text file with the real /usr/bin/file",
              editor_options=HEX_OPTIONS, env={"PATH": "/usr/bin:/bin"})
    demo.load("file-type")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.file-type.identify",
                 "Command index: choose the installed identification program", visible="< file >")
    demo.press(ENTER, "Review the command before any program starts",
               visible="wants to run a program")
    demo.press(ENTER, "Enter: allow file --brief on a temporary document copy",
               visible="ASCII text")
    demo.press(F1, "F1: read the plugin's program and PATH requirements",
               visible="Detect It Easy")
    demo.press(ESC, "Esc: return to the real program's result", visible="ASCII text")
    demo.finish(expected_bytes=original, escapes=2)


def known_file(demo: Any) -> None:
    """Exercise the normal consent path against a generated loopback reply."""
    original = b"abc"
    path = demo.write("local-demo.txt", original)
    wanted = "/lookup/sha256/" + hashlib.sha256(original).hexdigest().upper()
    requests: list[str] = []
    response = json.dumps({
        "FileName": "local-demo.txt",
        "FileSize": str(len(original)),
        "source": "generated loopback demo",
    }).encode("ascii")

    class Lookup(http.server.BaseHTTPRequestHandler):
        def do_GET(self) -> None:
            requests.append(self.path)
            body = response if self.path == wanted else b"{}"
            self.send_response(200 if self.path == wanted else 404)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_: object) -> None:
            pass

    # This is the actual local origin already allowed by the checked-in
    # manifest; do not modify that manifest or emulate a public lookup result.
    try:
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 5000), Lookup)
    except OSError as error:
        raise RuntimeError("The known-file demo needs unused loopback port 5000") from error
    server.daemon_threads = True
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        demo.open(path, caption="SHA-256 lookup: local demonstration server, generated reply",
                  editor_options=HEX_OPTIONS,
                  env={"NO_PROXY": "127.0.0.1,localhost", "no_proxy": "127.0.0.1,localhost"})
        demo.load("known-file")
        demo.press(ESC, "Esc: finish one-time installation and return to the editor")
        demo.command("extension.known-file.lookup",
                     "Command index: choose the hashlookup server", visible="Server")
        demo.press(RIGHT, "Right: select the local demo server at 127.0.0.1:5000",
                   visible="http://127.0.0.1:5000")
        demo.press(ENTER, "Review the hash-only request before sending it",
                   visible="wants to send a request")
        if requests:
            raise AssertionError("A lookup was sent before approval")
        demo.press(ENTER, "Enter: send one request to the local demonstration server",
                   visible="generated loopback demo")
        if requests != [wanted]:
            raise AssertionError(f"Unexpected loopback requests: {requests!r}")
        demo.press(F5, "F5 Again: ask for a fresh lookup", visible="wants to send a request")
        demo.press(ENTER, "Enter: approve the second local request",
                   visible="The server knows this file")
        if requests != [wanted, wanted]:
            raise AssertionError(f"The refresh did not send the expected hash: {requests!r}")
        demo.finish(expected_bytes=original, escapes=2)
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=2)


def library_symbols(demo: Any) -> None:
    # Generated GNU ar index: both symbols name b.o, whose member header is 62h.
    # Same tiny table as extension_key_value in pty_smoke.py; no external object.
    original = b"!<arch>\n"
    table = b"\0\0\0\x02\0\0\0\x62\0\0\0\x62first_one\0second\0\0"
    for name, data in (("/", table), ("b.o/", b"code")):
        original += f"{name:<48}{len(data):<10}`\n".encode("ascii") + data
    path = demo.write("symbols.a", original)
    demo.open(path, caption="Browse a generated static-library symbol table",
              editor_options=HEX_OPTIONS)
    demo.load("library-symbols")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.library-symbols.inspect",
                 "Command index: leave the initial name filter empty", visible="Part of the name")
    demo.press(ENTER, "Enter: list both symbols and their defining member", visible="2 symbols")
    demo.press(F5, "F5: filter the existing result view", visible="Enter passes it on")
    demo.press(b"SEC", "Type SEC: filtering ignores letter case", visible="SEC")
    demo.press(ENTER, "Enter: keep only the symbol named second", visible="1 of 2 symbols")
    demo.press(ENTER, "Enter: jump to the defining member header at 62h", visible="00000062")
    demo.finish(expected_bytes=original, escapes=1)


def mz_header(demo: Any) -> None:
    original = bytearray(pe_fixture_bytes())
    struct.pack_into("<H", original, 0x08, 4)
    path = demo.write("headers.exe", bytes(original))
    demo.open(path, caption="Inspect generated DOS, PE and COFF header fields",
              editor_options=HEX_OPTIONS)
    demo.press(ALT_F1, "Alt+F1: display physical file offsets")
    demo.load("mz-header")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.mz-header.inspect",
                 "Command index: inspect the MZ header at file offset zero", visible="e_magic")
    demo.press(b" ", "Space on DOS header: fold its fields", visible="+ DOS header")
    demo.press(F5, "F5: fold both header sections", visible="+ PE file header")
    demo.press(F6, "F6: unfold both sections", visible="e_magic")
    demo.press(b"\t", "Tab: inspect the two signature findings", visible="PE signature")
    demo.press(F3, "F3: mark MZ and PE signatures in the editor", visible="Marked 2 findings")
    demo.press(DOWN + ENTER, "Enter: jump to the PE signature at offset 80h", visible="00000080")
    demo.finish(expected_bytes=bytes(original), escapes=1)


def names_to_header(demo: Any) -> None:
    original = bytes(range(64))
    path = demo.write("addresses.bin", original)
    output = demo.directory / "names.h"
    demo.open(path, caption="Export a user name as a C preprocessor definition",
              editor_options=HEX_OPTIONS)
    demo.goto(8)
    demo.press(SHIFT_F12, "Shift+F12: name the byte at offset 8h", visible="Name")
    demo.press(b"lookup table" + ENTER, "Enter: add the name lookup table", visible="lookup table")
    demo.press(CTRL_F10, "Ctrl+F10: ask for the state file name", visible="Save state file name")
    demo.press(ENTER, "Enter: save the state and the name in the annotation sidecar",
               visible="Annotation sidecar saved")
    demo.load("names-to-header")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.names-to-header.export",
                 "Command index: turn the current Names into a C header",
                 visible="1 name as a C header")
    demo.press(F2, "F2: choose a separate header output file", visible="Enter creates a file")
    demo.press(bracketed_paste(output.name.encode()), "Type names.h as the output filename",
               visible="names.h")
    demo.press(ENTER, "Enter: save the derived header without editing the input", visible="Saved ")
    saved = output.read_text(encoding="ascii")
    if "#define lookup_table 0x8 /* file offset */\n" not in saved:
        raise AssertionError(f"Unexpected exported header: {saved!r}")
    demo.finish(expected_bytes=original, escapes=2)


def nm_names(demo: Any) -> None:
    original = pe_goto_alignment_fixture(pe32_plus=True)
    path = demo.write("named-program.exe", original)
    symbols = demo.write("symbols.txt", "0000000140001010 T run_once\n"
                         "0000000140002004 D lookup\n                 U exit\n")
    demo.open(path, caption="Import a generated nm-style symbol list into Names",
              editor_options=HEX_OPTIONS)
    demo.press(ALT_F1, "Alt+F1: display physical file offsets")
    demo.load("nm-names")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.nm-names.import",
                 "Command index: choose the nm symbol list", visible="Output of nm")
    _file_argument(demo, symbols, "virtual addresses for this generated PE", "run_once")
    demo.press(F4, "F4: keep both mapped symbols as Names", visible="Added 2 names")
    demo.press(DOWN + ENTER, "Enter: jump to lookup at file offset A04h", visible="[nm-names] lookup")
    demo.press(CTRL_F10, "Ctrl+F10: ask for the state file name", visible="Save state file name")
    demo.press(ENTER, "Enter: save the state and the imported names in the sidecar",
               visible="Annotation sidecar saved")
    if not path.with_name(path.name + ".hiewbie-meta.json").exists():
        raise AssertionError("The native editor did not write the annotation sidecar")
    demo.finish(expected_bytes=original, escapes=1)


def pattern_list(demo: Any) -> None:
    original = bytearray(b"\x90" * 128)
    original[0x20:0x23] = bytes.fromhex("55 8B EC")
    original[0x40:0x44] = bytes.fromhex("DE AD 42 EF")
    path = demo.write("patterns.bin", bytes(original))
    patterns = demo.write("patterns.txt", "# Two generated byte sequences\n"
                          "frame x86: 55 8B EC\nmarked constant: DE AD ?? EF\n")
    demo.open(path, caption="Match a generated pattern list, including a ?? wildcard",
              editor_options=HEX_OPTIONS)
    demo.load("pattern-list")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.pattern-list.find",
                 "Command index: choose the text file containing named patterns",
                 visible="Pattern file")
    _file_argument(demo, patterns, "two patterns, one with a wildcard", "2 matches of 2 patterns")
    demo.press(F3, "F3: mark both matches in the byte views", visible="Marked 2 findings")
    demo.press(DOWN + ENTER, "Enter: jump to the wildcard match at offset 40h", visible="00000040")
    demo.finish(expected_bytes=bytes(original), escapes=1)


def _corrected_pe(original: bytes) -> bytes:
    """Independently calculate the PE field used to verify the demo's save."""
    corrected = bytearray(original)
    field = struct.unpack_from("<I", corrected, 0x3C)[0] + 4 + 20 + 64
    corrected[field:field + 4] = bytes(4)
    padded = bytes(corrected) + (b"\0" if len(corrected) % 2 else b"")
    total = sum(value[0] for value in struct.iter_unpack("<H", padded))
    while total > 0xFFFF:
        total = (total & 0xFFFF) + (total >> 16)
    struct.pack_into("<I", corrected, field, (total + len(corrected)) & 0xFFFFFFFF)
    return bytes(corrected)


def pe_checksum(demo: Any) -> None:
    original = bytearray(pe_fixture_bytes())
    struct.pack_into("<I", original, 0xD8, 1)
    expected = _corrected_pe(bytes(original))
    path = demo.write("checksum.exe", bytes(original))
    demo.open(path, caption="Review, apply and save a PE checksum correction",
              editor_options=HEX_OPTIONS)
    demo.load("pe-checksum")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.pe-checksum.inspect",
                 "Command index: inspect or correct the PE CheckSum field",
                 visible="< Show >")
    demo.press(RIGHT, "Right: choose Correct instead of Show", visible="< Correct >")
    demo.press(ENTER, "Review the exact four-byte proposal before applying it",
               visible="PE checksum proposes changes")
    demo.session.expect_file(bytes(original))
    demo.press(ENTER, "Enter: apply the correction once as a pending edit", visible="Staged ")
    demo.session.expect_file(bytes(original))
    demo.press(F9, "F9: save the corrected generated file", commit_path=path)
    demo.session.expect_file(expected)
    demo.command("extension.pe-checksum.inspect",
                 "Command index: run the checksum command again after saving",
                 visible="< Correct >")
    demo.press(LEFT, "Left: choose Show for verification", visible="< Show >")
    demo.press(ENTER, "Enter: verify that the stored checksum is now correct",
               visible="The checksum is correct")
    demo.finish(expected_bytes=expected, escapes=2)


def pe_time(demo: Any) -> None:
    linked = 951_827_696  # 2000-02-29 12:34:56 UTC.
    original = bytearray(pe_fixture_bytes())
    struct.pack_into("<I", original, 0x88, linked)
    path = demo.write("linked.exe", bytes(original))
    demo.open(path, caption="Read a generated PE link time and review its optional actions",
              editor_options=HEX_OPTIONS)
    demo.load("pe-time")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.pe-time.inspect",
                 "Command index: read the COFF TimeDateStamp as UTC",
                 visible="Linked 2000-02-29 12:34:56 UTC")
    demo.press(DOWN + DOWN + ENTER, "Review the documentation URL without opening it",
               visible="https://learn.microsoft.com/windows/win32/debug/pe-form")
    demo.press(ESC, "Esc: cancel the link request; no external page is opened",
               visible="Enter asks to open a link")
    demo.press(UP + ENTER, "Review the modification-time change for this generated file",
               visible="The editor cannot undo it")
    demo.press(ENTER, "Enter: give the fixture its displayed link time",
               visible="now 2000-02-29 12:34:56")
    demo.session.expect_file(bytes(original), mtime_ns=linked * 1_000_000_000)
    demo.finish(expected_bytes=bytes(original), escapes=2)


def _png_fixture() -> bytes:
    """Generate a 1x1 PNG, with one deliberately incorrect IDAT CRC."""
    def chunk(kind: bytes, data: bytes, *, bad_crc: bool = False) -> bytes:
        crc = zlib.crc32(kind + data) ^ int(bad_crc)
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", 1, 1, 8, 6, 0, 0, 0)
    pixel = zlib.compress(b"\0\x50\xA0\xF0\xFF")
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(
        b"IDAT", pixel, bad_crc=True
    ) + chunk(b"IEND", b"")


def opcode_table(demo: Any) -> None:
    """Describe an instruction set in a text file and read Code with it."""
    # A header of four bytes, then LDI, LDI, ADD, DEC, JNZ, HALT and a word
    # that the table does not have.
    original = b"TOY1" + bytes.fromhex("1000110a200121013102ffff5000")
    path = demo.write("demo.toy", original)
    table = demo.write("toy16.txt", """\
# Toy 16: one 16-bit word for each instruction, high byte first.
name Toy 16
record 2 big
# mask value text
F000 1000 ldi r{8:4}, {x0:8}
FF00 2000 add r{4:4}, r{0:4}
FFF0 2100 dec r{0:4}
F000 3000 jnz r{8:4}, {@0:8}
FFFF FFFF halt
""")
    demo.open(path, caption="Opcode table: a program for a toy 16-bit machine behind a header",
              editor_options=HEX_OPTIONS)
    demo.load("opcode-table")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.press(F5 + b"4" + ENTER, "F5: go to 4, behind the header; this is record 0")
    demo.press(CTRL_A + b"7", "Ctrl+A, 7: the decoder of the plugin needs a file",
               visible="needs a file")
    demo.press(ENTER, "Enter: the editor asks for the opcode table", visible="Opcode table")
    _file_argument(demo, table, "a text file with one line for each instruction",
                   "add         r0, r1")
    demo.press(b"1", "1: the jump of JNZ goes to record 2", visible="00000008│")
    demo.press(BACKSPACE, "Backspace: return to record 0", visible="00000004│")
    demo.command("extension.opcode-table.usage",
                 "Command index: which lines of the table describe records?",
                 visible="Opcode table:")
    _file_argument(demo, table, "the same table", "have no line in the table")
    demo.press(ENTER, "Enter: go to the first record that no line describes",
               visible="00000010")
    demo.finish(expected_bytes=original, escapes=1)


def png_chunks(demo: Any) -> None:
    original = _png_fixture()
    path = demo.write("one-wrong-crc.png", original)
    demo.open(path, caption="Inspect a generated PNG with one deliberately wrong CRC",
              editor_options=HEX_OPTIONS)
    demo.load("png-chunks")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.png-chunks.inspect",
                 "Command index: inspect the PNG signature, chunks, and CRCs",
                 visible="3 chunks; 1 wrong CRC")
    demo.press(F3, "F3: color lengths, types and checked CRC fields",
               visible="Marked 9 findings")
    demo.press(DOWN + ENTER, "Enter on IDAT: inspect its bytes and colored CRC",
               visible="00000021")
    demo.finish(expected_bytes=original, escapes=1)


def section_entropy(demo: Any) -> None:
    original = bytearray(pe_goto_alignment_fixture(pe32_plus=True))
    original[0xA00:0x1200] = bytes(range(256)) * 8
    path = demo.write("sections.exe", bytes(original))
    demo.open(path, caption="Compare constant and uniformly distributed bytes in two generated PE sections",
              editor_options=HEX_OPTIONS)
    demo.press(ALT_F1, "Alt+F1: display physical file offsets")
    demo.load("section-entropy")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.section-entropy.analyze",
                 "Command index: calculate each section's entropy",
                 visible="1 of 2 sections have more than 7.50 bits per byte")
    demo.press(F3, "F3: mark the high-entropy section; this is a heuristic",
               visible="Marked 1 finding")
    demo.press(DOWN + ENTER, "Enter: inspect the generated data at file offset A00h",
               visible="00000A00")
    demo.finish(expected_bytes=bytes(original), escapes=1)


def zip_entries(demo: Any) -> None:
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        for index in range(400):
            info = zipfile.ZipInfo(f"entry-{index:03}.txt", (1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(info, (f"Generated demonstration entry {index:03}.\n").encode("ascii"))
    original = buffer.getvalue()
    with zipfile.ZipFile(io.BytesIO(original)) as archive:
        last_offset = archive.getinfo("entry-399.txt").header_offset
    path = demo.write("archive.zip", original)
    demo.open(path, caption="Browse the directory of a generated ZIP containing 400 entries",
              editor_options=HEX_OPTIONS)
    demo.load("zip-entries")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.zip-entries.browse",
                 "Command index: list names, sizes, and compression methods", visible="entry-000.txt")
    demo.press(b"n", "n: read the next page of directory entries", visible="-400 of 400 entries")
    demo.press(b"p", "p: return to the first page", visible="entry-000.txt")
    demo.press(b"n" + END, "n, End: select the archive's last entry", visible="entry-399.txt")
    demo.press(ENTER, "Enter: jump to its local ZIP header, without extracting it",
               visible=f"{last_offset:08X}")
    demo.finish(expected_bytes=original, escapes=1)


SCENARIOS: dict[str, Callable[[Any], None]] = {
    "banked-map": banked_map,
    "chip8-decoder": chip8_decoder,
    "header-fields": header_fields,
    "tile-pixels": tile_pixels,
    "file-diff": file_diff,
    "file-type": file_type,
    "known-file": known_file,
    "library-symbols": library_symbols,
    "mz-header": mz_header,
    "names-to-header": names_to_header,
    "nm-names": nm_names,
    "opcode-table": opcode_table,
    "pattern-list": pattern_list,
    "pe-checksum": pe_checksum,
    "pe-time": pe_time,
    "png-chunks": png_chunks,
    "section-entropy": section_entropy,
    "zip-entries": zip_entries,
}
