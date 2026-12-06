# hiewbie in a browser

Serve the extracted directory over HTTP from a static file server. For a local
session, run `python3 -m http.server --bind 127.0.0.1 8000` in this directory
and open `http://127.0.0.1:8000/` in Chromium. The archive carries the editor,
worker, styles, and WebAssembly module. Opening a file uses the browser's file
picker. The editor reads its bytes into bounded pages on the same machine.

Use F9 or the **Files** button to open a binary. F4 selects Text, Hex, or Decode.
F5 jumps to a file offset or an address supported by the portable core. F7
starts a text, hex, or slash-separated instruction search. Instruction search
uses the active x86 or AArch64 Decode profile and can advance by decoded command
or by every byte. Use Shift+F7, Ctrl+R, or **Repeat previous search** in the
Search dialog to resume a completed query. Esc cancels an active search and
preserves the previous query and position. In Hex or Decode use F3 to enter editing.
Hex accepts two digits per byte or ASCII after Tab. In Decode, Enter or F2
opens the assembler. Review the selected encoding and its before-and-after
bytes, then choose **Apply** to stage one undoable overwrite. To apply a
longer encoding, increase **Span (bytes)** explicitly. A shorter encoding
preserves the remainder unless you select **Pad with NOPs**.
F9 prepares a patched download. The browser
writes the copy through its download flow. The selected input and the edit
transaction stay available, and Esc discards the edit.
Alt+P or Help's **Save screen** offers a separate `.screen.txt` download of
the visible viewport in padded CP437 rows with CRLF. It leaves the selected
file and edit transaction intact.

Open **F1 Help → Commands** to list the shared command IDs and argument
types. Supply named arguments as a JSON object. Use decimal or hexadecimal
strings for large integers. Browser-supported editor operations use the
same validation and dispatch as the native editor. The browser picker,
assembler, and download commands open their existing local controls.
The catalog gives a reason for unavailable operations.

In Hex edit, F4/F5/F6 open the byte, word, and dword bit editors.
Alt+F3/F4 open dword and qword value fields. Ctrl+T, Help, and the command
catalog provide a numeric chooser. The dialog shows the captured file range,
width, and byte order. Changing the order reloads the value from the pending
document. Apply stages one undoable overwrite. Escape restores the prior input
position and any incomplete Hex digit. Ctrl+S from the editor prepares the
patched download.

At a reference target in Hex or Decode, choose `analysis.reference-list` to
view matching source offsets, bytes, and reference kinds. Use the page buttons
to browse and **Go to source** to follow a selected row. Backspace restores the
results from the source view.

An integration with the dedicated worker can use its `ready` message's
`catalog` and submit an editor command as
`{ kind: "command", command: { action: "named", id, arguments } }` after
opening a file. Browser dialogs and downloads use their dedicated controls.

The browser baseline is Chromium. The terminal geometry, key alternatives,
text encodings, and remaining dialogs are still under parity work. The browser
uses the core's bounded fixed-length overwrite transaction. Structural edits
and large spooled edits remain open. Arbitrary filesystem paths, devices, and
native HEM DLLs require native integrations.

The Hem button opens the portable extension catalog. Mark a block in Hex or
Decode by pressing `*` at both endpoints. The bundled entries can jump to its
first byte or stage the bitwise complement of up to 64 KiB. The manifest
picker loads local descriptors into the current document session. A
transformation shares the worker's edit transaction and patched-copy export.
[Manifest format and limits](../docs/commands.md#portable-extensions)

To replay a portable hiewbie macro, open the local target and choose **F1 →
Play macro**. The worker reads the JSON file locally and validates each step
against the shared schema and the browser's supported commands. Use Esc to
stop playback. Completed edits stay pending until you discard them or prepare
a separate patched download with F9.
