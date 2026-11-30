# hiewbie in a browser

Serve the extracted directory over HTTP from a static file server. For a local
session, run `python3 -m http.server --bind 127.0.0.1 8000` in this directory
and open `http://127.0.0.1:8000/` in Chromium. The archive carries the editor,
worker, styles, and WebAssembly module. Opening a file uses the browser's file
picker. The editor reads its bytes into bounded pages on the same machine.

Use F9 or the **Files** button to open a binary. F4 selects Text, Hex, or Decode.
F5 jumps to a file offset or an address supported by the portable core. F7
starts a text or hex search. In Hex or Decode use F3 to enter editing.
Hex accepts two digits per byte or ASCII after Tab. Decode accepts an
instruction through Enter or F2. F9 prepares a patched download. The browser
writes the copy through its download flow. The selected input and the edit
transaction stay available, and Esc discards the edit.
Alt+P or Help's **Save screen** offers a separate `.screen.txt` download of
the visible viewport in padded CP437 rows with CRLF. It leaves the selected
file and edit transaction intact.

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
