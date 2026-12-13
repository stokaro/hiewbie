"""Native PTY demonstrations for the small analysis and editing examples.

Each scenario drives the real editor through the recorder's ``demo`` context.
Fixtures are generated locally; captions never stand in for terminal output.
The recorded keys follow the extension cases in ``pty_smoke.py``.
"""

import base64
import struct

from pty_smoke import (
    DOWN,
    ESC,
    F1,
    F2,
    F3,
    F5,
    F9,
    F10,
    F11,
    RIGHT,
    bracketed_paste,
)


HEX = ("--mode", "hex")


def _int3_bytes():
    """Two harmless padding runs, at 10h and 38h, surrounded by NOP bytes."""
    data = bytearray(b"\x90" * 0x40)
    data[0x10:0x14] = b"\xcc" * 4
    data[0x38:0x40] = b"\xcc" * 8
    return bytes(data)


def base64_decoder(demo):
    """Show a service provider being used by its separately loaded consumer."""
    original = bytes(16) + base64.b64encode(b"Hello, world!") + bytes(12)
    path = demo.write("encoded.bin", original)
    demo.open(path, caption="Base64 decoder: provide a service to another extension", editor_options=HEX)
    demo.load("base64-decoder")
    demo.show("The decoder serves other extensions; it has no analysis of its own",
              visible="Serves other extensions")
    demo.load("base64-text", catalog_open=True)
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.base64-text.inspect",
                 "Command index: inspect text through the loaded decoder service",
                 visible="Hello, world!")
    demo.show("The consumer received decoded text from the base64 version 1 service",
              visible="1 base64 texts")
    demo.press(b"\r", "Enter: jump to the encoded bytes at 10h", visible="00000010")
    demo.finish(expected_bytes=original, escapes=1)


def base64_text(demo):
    """Find three readable strings, mark their source bytes, and follow one."""
    data = bytearray(256)
    for offset, text in (
        (0x10, b"Hello, world!"),
        (0x50, b"Native plugin example"),
        (0x90, b"Local bytes stay here"),
    ):
        encoded = base64.b64encode(text)
        data[offset:offset + len(encoded)] = encoded
    original = bytes(data)
    path = demo.write("three-texts.bin", original)
    demo.open(path, caption="Base64 text: find readable strings inside raw bytes", editor_options=HEX)
    demo.load("base64-decoder")
    demo.load("base64-text", catalog_open=True)
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.base64-text.inspect",
                 "Command index: decode candidates through the base64 service",
                 visible="3 base64 texts")
    demo.press(F3, "F3: mark all three encoded ranges in the document",
               visible="Marked 3 findings")
    demo.press(DOWN, "Down: select Native plugin example", visible="Native plugin example")
    demo.press(b"\r", "Enter: follow the second string to 50h", visible="00000050")
    demo.finish(expected_bytes=original, escapes=1)


def block_sum(demo):
    """Compute two known checksums through the ordinary command index."""
    original = b"123456789"
    path = demo.write("checksum.txt", original)
    demo.open(path, caption="Checksum of the block: compare CRC-32 and CRC-16", editor_options=HEX)
    demo.mark(0, 8)
    demo.load("block-sum")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.block-sum.checksum",
                 "Command index: run Checksum block on the marked bytes", visible="< CRC-32 >")
    demo.press(b"\r", "Enter: CRC-32 of 123456789 is CBF43926", visible="CRC-32: CBF43926")
    demo.press(ESC, "Esc: close the command result and return to the editor")
    demo.command("extension.block-sum.checksum",
                 "Command index: reopen the checksum choices", visible="< CRC-32 >")
    demo.press(RIGHT, "Right: choose CRC-16", visible="< CRC-16 >")
    demo.press(b"\r", "Enter: CRC-16 of the same block is BB3D", visible="CRC-16: BB3D")
    demo.finish(expected_bytes=original, escapes=2)


def byte_map(demo):
    """Keep a resident map open while moving between it and the editor."""
    # The native 80-by-25 resident view has 69 columns and 21 rows. This
    # fixture gives each character 256 bytes, or 64 bytes after one zoom.
    quarter = 69 * 21 * 64
    text = (b"Generated local text.\n" * ((quarter // 22) + 2))[:quarter]
    dense = (bytes(range(256)) * ((quarter + 255) // 256))[:quarter]
    original = bytes(quarter) + b"\xff" * quarter + text + dense
    path = demo.write("four-regions.bin", original)
    demo.open(path, caption="Byte map: zeros, FF bytes, printable text, and dense data", editor_options=HEX)
    demo.load("byte-map")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.byte-map.open",
                 "Command index: open the resident File map", visible="256 bytes in a character")
    demo.press(DOWN * 11 + RIGHT * 10, "Arrows: select a character in the text region",
               visible="00030100")
    demo.press(b"+", "+: zoom around the selected region", visible="64 bytes in a character")
    demo.press(b"0", "0: restore the map of the whole file", visible="256 bytes in a character")
    demo.press(b"\r", "Enter: jump to the bytes while the map remains open",
               visible="00030100")
    demo.goto(0)
    demo.press(b"\t", "Tab: return focus to the resident map after editor navigation",
               visible="00000000")
    demo.press(ESC, "Esc: return focus to the editor without closing the map",
               visible="00000000")
    demo.press(
        ESC,
        "Esc: close the resident map and its in-flight redraw",
        # The editor is already visible, so closing the hidden resident has no
        # cell-level change for a diff renderer to emit. The following exit
        # proves that this Escape closed the resident instead of being lost to
        # its canceled redraw.
        require_output=False,
    )
    demo.press(
        F1,
        "F1: wait for cancellation to finish and prove the editor owns input",
        visible="Switch to Code",
    )
    demo.press(ESC, "Esc: close Help after the resident has gone", visible="00000000")
    demo.finish(expected_bytes=original, escapes=1, exit_key=F10)


def command_menu(demo):
    """Open an integrated plugin command, then run two editor commands."""
    data = bytearray(128)
    for offset, text in ((0x10, b"First generated message"), (0x40, b"Second generated message")):
        data[offset:offset + len(text)] = text
    original = bytes(data)
    path = demo.write("commands.bin", original)
    demo.open(path, caption="Command menu: contribute a command to the editor", editor_options=HEX)
    demo.load("command-menu")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.press(
        b"\x1bG",
        "Alt+Shift+G: open the plugin command through its suggested binding",
        visible="Information about this file",
    )
    demo.press(DOWN * 16, "Down: select the Calculator command",
               visible="Enter opens the calculator")
    demo.press(b"\r", "Enter: open the editor's calculator", visible="Calculator")
    demo.press(b"1+2*3\r", "1+2*3, Enter: evaluate an expression", visible="Sig:7")
    demo.press(ESC, "Esc: return to the document")
    demo.command(
        "extension.command-menu.open",
        "Command index: reopen the same contributed command by its stable ID",
        visible="Information about this file",
    )
    demo.press(DOWN * 17, "Down: select the Strings command",
               visible="Enter opens the list of strings")
    demo.press(b"\r", "Enter: collect the two generated messages", visible="2 strings")
    demo.press(DOWN + b"\r", "Down, Enter: follow the second string to 40h", visible="00000040")
    demo.finish(expected_bytes=original, escapes=1)


def copy_as_c(demo):
    """Export a four-byte selection and verify the actual generated C file."""
    original = bytes.fromhex("DE AD BE EF")
    path = demo.write("sample.bin", original)
    target = demo.directory / "block.h"
    expected = (
        b"/* Generated by hiewbie copy-as-c. */\n"
        b"static const unsigned char data[4] = {\n"
        b"    0xde, 0xad, 0xbe, 0xef,\n"
        b"};\n"
    )
    demo.open(path, caption="C array: export a selected block as source text", editor_options=HEX)
    demo.mark(0, 3)
    demo.load("copy-as-c")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.copy-as-c.copy-as-c",
                 "Command index: turn DE AD BE EF into a C byte array",
               visible=f"F2 saves {len(expected)} bytes of text")
    demo.press(F2, "F2: choose where to save the generated text",
               visible=f"Enter creates a file with {len(expected)} bytes of text")
    demo.press(bracketed_paste(str(target).encode()) + b"\r",
               "block.h, Enter: create a separate C source file",
               visible=f"Saved {len(expected)} bytes to")
    if target.read_bytes() != expected:
        demo.session.fail("copy-as-c did not write the expected four-byte C array")
    demo.finish(expected_bytes=original, escapes=2)


def dwords_in_range(demo):
    """Narrow and then widen a numeric query over two generated addresses."""
    original = bytes(8) + struct.pack("<I", 0x401000) + bytes(4) + struct.pack("<I", 0x402000)
    path = demo.write("addresses.bin", original)
    demo.open(path, caption="Dwords in a range: enter bounds and inspect matching values", editor_options=HEX)
    demo.load("dwords-in-range")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.dwords-in-range.find",
                 "Command index: open the lowest and highest value fields",
                 visible="Dwords in a range needs values")
    demo.press(b"401000\t401FFF\r", "401000, Tab, 401FFF, Enter: find values in the first range",
               visible="1 dwords in the range")
    demo.show("The little-endian value 00401000 is at file offset 08h",
              visible="dword 00401000")
    demo.press(ESC, "Esc: close the command results and return to the editor")
    demo.command("extension.dwords-in-range.find",
                 "Command index: reopen the form with its remembered values", visible="401FFF")
    demo.press(b"401000\t402FFF\r", "401000, Tab, 402FFF, Enter: include the second value",
               visible="2 dwords in the range")
    demo.press(DOWN + b"\r", "Down, Enter: follow 00402000 to file offset 10h", visible="00000010")
    demo.finish(expected_bytes=original, escapes=1)


def entropy_map(demo):
    """Keep entropy resident while the user changes the open document."""
    text = (b"Generated text for an entropy example.\n" * 32)[:1024]
    original = bytes(1024) + text + b"\xff" * 1024 + bytes(range(256)) * 4
    path = demo.write("entropy-regions.bin", original)
    demo.open(path, caption="Entropy map: compare sixteen generated 256-byte parts", editor_options=HEX)
    demo.load("entropy-map")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.entropy-map.open",
                 "Command index: open the resident entropy map",
               visible="4 of 16 parts have more than 7.50 bits per byte")
    demo.press(DOWN * 4, "Down: inspect the moderate entropy of the text region",
               visible="00000400")
    demo.press(DOWN * 8, "Down: select the dense region with 8.00 bits per byte",
               visible="8.00")
    demo.press(b"\r", "Enter: follow the selected region to C00h while the map stays open",
               visible="00000C00")
    demo.goto(0)
    demo.press(F3 + b"7F", "F3, 7F: edit the first byte while the entropy map is resident",
               visible="EDITMODE")
    expected = b"\x7f" + original[1:]
    demo.press(F9, "F9: save the changed byte and publish a new document revision",
               commit_path=path)
    demo.press(b"\t", "Tab: see the resident map recalculate the first part",
               visible="0.04")
    demo.press(ESC, "Esc: return focus to the editor without closing the map")
    demo.press(ESC, "Esc: close the resident entropy map", require_output=False)
    demo.finish(expected_bytes=expected, escapes=1)


def hex_to_bytes(demo):
    """Review a shrinking edit, apply it, then explicitly save the document."""
    original = b"4D 5A 90 00 tail"
    expected = b"MZ\x90\x00 tail"
    path = demo.write("hex.txt", original)
    demo.open(path, caption="Hex text to bytes: review and save a size-changing proposal", editor_options=HEX)
    demo.mark(0, 0x0A)
    demo.load("hex-to-bytes")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.hex-to-bytes.decode",
                 "Command index: decode the marked hexadecimal text",
                 visible="-11 +4 bytes in 1 range, 00000000-0000000A")
    demo.show("Review: the file becomes seven bytes shorter; the trailing text moves",
              visible="The file gets 7 bytes shorter; what follows moves")
    demo.session.expect_file(original)
    demo.press(b"\r", "Enter: apply once and stage the replacement", visible="Staged -11 +4 bytes")
    demo.session.expect_file(original)
    demo.press(F9, "F9: save the staged bytes, keeping the trailing text intact", commit_path=path)
    demo.finish(expected_bytes=expected, escapes=1)


def int3_runs(demo):
    """Find two padding runs and carry their marks into Hex view."""
    original = _int3_bytes()
    path = demo.write("padding.bin", original)
    demo.open(path, caption="Int3 padding runs: find, mark, and navigate", editor_options=HEX)
    demo.load("int3-runs")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.int3-runs.find",
                 "Command index: find the four-byte and eight-byte CC runs",
                 visible="2 int3 runs of 4 or more bytes")
    demo.press(F3, "F3: mark both findings in Hex and Code views", visible="Marked 2 findings")
    demo.press(DOWN, "Down: select the eight-byte padding run", visible="00000038")
    demo.press(b"\r", "Enter: follow the finding to 38h and inspect the marked bytes",
               visible="00000038")
    demo.finish(expected_bytes=original, escapes=1)


def int3_to_nop(demo):
    """Discard one proposal, rerun it, apply once, and save exactly 12 bytes."""
    original = _int3_bytes()
    expected = b"\x90" * len(original)
    path = demo.write("padding.bin", original)
    demo.open(path, caption="Int3 padding to NOP: review, discard, apply, and save", editor_options=HEX)
    demo.mark(8, 0x3F)
    demo.load("int3-to-nop")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.int3-to-nop.replace",
                 "Command index: replace the marked Int3 padding runs",
                 visible="12 bytes in 2 ranges, 00000010-0000003F")
    demo.press(ESC, "Esc: discard the proposal and keep the original bytes",
               visible="Changes discarded; the document is unchanged")
    demo.session.expect_file(original)
    demo.press(ESC, "Esc: close the findings and return to the editor")
    demo.command("extension.int3-to-nop.replace",
                 "Command index: run the same transform again",
                 visible="Enter applies once | F5 Allow | F8 Deny | Esc discards")
    demo.press(b"\r", "Enter: apply once; the twelve changed bytes remain staged",
               visible="Staged 12 changed bytes")
    demo.session.expect_file(original)
    demo.press(F9, "F9: save the two replacements to the generated fixture", commit_path=path)
    demo.finish(expected_bytes=expected, escapes=1)


def same_bytes(demo):
    """Track cursor and revision changes in a resident list until it closes."""
    data = bytearray(0x80)
    for offset, value in ((0x00, b"ABCD"), (0x18, b"WXYZ"), (0x24, b"ABCD"), (0x40, b"WXYZ")):
        data[offset:offset + 4] = value
    original = bytes(data)
    path = demo.write("repeated.bin", original)
    demo.open(path, caption="Same bytes nearby: update matching-byte marks as the cursor moves", editor_options=HEX)
    demo.load("same-bytes")
    demo.press(ESC, "Esc: finish one-time installation and return to the editor")
    demo.command("extension.same-bytes.open",
                 "Command index: open the resident list of matching bytes",
                 visible="1 copy of the 4 bytes")
    demo.press(b"\r", "Enter: navigate to the matching ABCD bytes at 24h",
               visible="00000024")
    demo.goto(0x18)
    demo.press(b"\t", "Tab: see the list update to the matching WXYZ bytes at 40h",
               visible="00000040")
    demo.press(b"\r", "Enter: navigate to the WXYZ copy while the list remains resident",
               visible="00000040")
    demo.press(F3 + b"58", "F3, 58: change WXYZ to XXYZ in the ordinary Hex editor",
               visible="EDITMODE")
    expected = bytearray(original)
    expected[0x40] = 0x58
    demo.press(F9, "F9: save the changed byte and update the resident analysis",
               commit_path=path)
    demo.goto(0x18)
    demo.press(b"\t", "Tab: the saved revision has no other WXYZ copy",
               visible="0 copies of the 4 bytes")
    demo.press(ESC, "Esc: return focus to the editor without closing the list")
    demo.press(ESC, "Esc: close the resident list and release its subscription",
               require_output=False)
    demo.finish(expected_bytes=bytes(expected), escapes=1)


SCENARIOS = {
    "base64-decoder": base64_decoder,
    "base64-text": base64_text,
    "block-sum": block_sum,
    "byte-map": byte_map,
    "command-menu": command_menu,
    "copy-as-c": copy_as_c,
    "dwords-in-range": dwords_in_range,
    "entropy-map": entropy_map,
    "hex-to-bytes": hex_to_bytes,
    "int3-runs": int3_runs,
    "int3-to-nop": int3_to_nop,
    "same-bytes": same_bytes,
}
