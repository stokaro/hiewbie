# hiewbie in a browser

Serve the extracted directory over HTTP from a static file server. For a local
session, run `python3 -m http.server --bind 127.0.0.1 8000` in this directory
and open `http://127.0.0.1:8000/` in Chromium. The archive carries the editor,
worker, styles, and WebAssembly module. Opening a file uses the browser's file
picker. The editor reads its bytes into bounded pages on the same machine.

## Browser workbench

The welcome screen offers **Open local file**, file drag and drop, and an
explicit **Explore a sample** action. Startup does not open a file automatically.
The sample is a deterministic 512-byte x86-64 ELF generated on the device; it is
data for inspection and is never executed. It opens in Hex at offset zero.
Ordinary selected files retain the editor's default Text view at offset zero.

The toolbar exposes Text, Hex, Code, Search, Go to, Headers, Edit, and Download
copy. **Commands** remains visible in the top bar, including during editing
and on narrow screens. Its searchable action palette groups named actions by
File, Edit, Navigate, Analyze, and Tools. Choose an action directly; routine
operations do not require command IDs or JSON arguments. Unavailable actions
explain their current requirements. These controls use the same commands and transaction
rules as the function keys. Stage an edit before preparing a patched copy;
the resulting download link is a separate, explicit browser download action.
The sidebar lists local sessions and shows source size, view, decoder, cursor,
and pending changes. **Source size** is the original selected file's size, not
the potentially different length of an edited copy. On narrow screens the
sidebar is hidden; Commands retains access to file sessions.

**Classic colors** switches the terminal to the blue/cyan palette without
changing bytes, cursor, mode, or transactions. **Browser mode** is the default;
the optional **Terminal mode** restores the classic function-key bar and its
keyboard hints. Switching workspace modes preserves local sessions, cursor,
view, and pending edits. Only the palette and workspace-mode preferences are
saved under the versioned `hiewbie.web.preferences` local-storage key; file bytes and
file names are never persisted by the shell. Help and fullscreen remain visible
in the top bar. Dialogs retain keyboard focus until closed, and reduced-motion
preferences disable decorative animation. The terminal keeps monospaced cells
and remeasures the viewport after local fonts load.

The footer links to the build's actual source revision from the packaged
`build-info.json`. Development builds are not represented as a tagged release.
This same-origin metadata request contains no selected-file information. The
shell, editor worker, fonts, and WebAssembly are served from the same origin;
there are no analytics, accounts, remote font requests, or file uploads.

### Browser actions and keyboard shortcuts

Use the visible toolbar for common actions and **Commands** for the complete
browser action menu. In Browser mode, Ctrl+K or Cmd+K opens it. Type to filter
actions, use the category buttons to browse by task, and select a named action.
Arrow Up/Down moves through available results; Enter runs the focused result
or the first named match from the search field when that match is available.
It never skips an unavailable exact match to run a different action, and a
description-only match requires explicit selection. Escape closes the palette.
Buttons also support ordinary Tab navigation and Enter or Space activation.
Editor shortcuts remain available after using workbench controls.
In Browser mode, Escape closes dialogs or cancels an active operation; it does
not discard the file's pending edits. Use **Edit actions → Discard changes**
when you intend to return to the original bytes.

Terminal mode is an optional presentation for the classic Hiew-style keymap.
Its F-key bar uses the same editor actions; it does not create a separate file
session or transaction. Classic F-key, Alt, and terminal-specific Ctrl bindings
belong to this mode. Browser mode keeps normal tab/window, refresh, history,
and source-view shortcuts with the browser. Unsupported modified F-keys do not
invoke their unmodified commands. The action palette remains available in
either mode.

On macOS, Option is Alt. For known shortcuts, the adapter can use the physical
key when Option changes its character, such as Option+P producing `π` or
Option+= producing `≠`. Shift plus a numbered Decode branch label similarly
uses the original digit when the generated character is punctuation. Text
fields, IME composition, and AltGraph input keep their normal text behavior.

The editor also supports these explicit Command aliases:

| Shortcut | Editor action | Visible alternative |
| --- | --- | --- |
| Cmd+K / Ctrl+K in Browser mode | Open the action palette | Commands |
| Cmd+O | Open a local file | Open local file |
| Cmd+F | Search the current file | Search |
| Cmd+S | Prepare a separate patched copy while editing | Download copy |
| Cmd+Z | Undo a file edit | Commands → Undo |
| Cmd+Shift+Z | Redo a file edit | Commands → Redo |
| Cmd+Up / Cmd+Down | Go to the first / last byte | Go to |

Ctrl+Home and Ctrl+End provide the same first/last-byte navigation. Command
editing inside a text field stays owned by that field. Other Command chords
retain the browser or operating system's behavior; Command is not a blanket
replacement for Ctrl.

A browser page can only handle key events that reach it. macOS system commands,
browser tab/window shortcuts, and hardware media keys can be intercepted before
the editor receives them. Use the named actions in **Commands**, toolbar, or **Help**
for the equivalent available action. On Apple keyboards whose top row controls
media or system features, Fn/Globe with the key requests the standard F-key.
No keyboard lock or operating-system setting change is required. See the
[browser key-event semantics](https://developer.mozilla.org/en-US/docs/Web/API/KeyboardEvent/key),
[physical key codes](https://developer.mozilla.org/en-US/docs/Web/API/KeyboardEvent/code),
and [macOS keyboard conventions](https://support.apple.com/en-us/102650).

### Bundled fonts

The workbench uses the same local font subsets as the hiewbie.com and ptah.run
sites. Instrument Sans supplies the interface font; IBM Plex Mono supplies the
regular Latin and arrow/box-drawing monospace subsets. These fonts are covered
by the SIL Open Font License 1.1, independently of hiewbie's MIT source license:

- [Instrument Sans](https://github.com/Instrument/instrument-sans): copyright
  2022 The Instrument Sans Project Authors. License:
  [`assets/OFL-Instrument-Sans.txt`](assets/OFL-Instrument-Sans.txt).
- [IBM Plex](https://github.com/IBM/plex): copyright 2017 IBM Corp., with Reserved
  Font Name "Plex". License: [`assets/OFL-IBM-Plex.txt`](assets/OFL-IBM-Plex.txt).

## Editor controls

Use **Open local file** to open a binary and the **Text**, **Hex**, and **Code**
buttons to choose a view. The following reference also names classic terminal
shortcuts; the browser action palette exposes the corresponding supported
actions by name. F9 opens Files, and F4 selects Text, Hex, or Decode.
The browser retains at most 16 local-file sessions, each with its own worker,
cursor, mode, viewport, search state, and pending edit transaction. Use Ctrl+H
for the session list and Ctrl+F11/Ctrl+F12 for the previous or next file.
Switching, reloading, or closing a dirty session requires an explicit keep,
discard, or download-first choice. Download-first continues only after the
download link is activated. Reload reopens the same selected `File` object;
page refresh clears all browser sessions, so select the files again.

Text mode offers Auto, CP437, CP866, UTF-8, UTF-16LE, and UTF-16BE profiles,
configurable CR/LF handling, tab expansion, wrapping, and horizontal movement
when unwrapped. Auto recognizes UTF byte-order marks and otherwise selects a
bounded UTF-8 or CP437 interpretation. Malformed input remains visible with its
exact source-byte span. User XLT tables and host code-page discovery remain
native-only; the browser profiles above are fixed and explicit.

F5 jumps to a file offset or an address supported by the portable core. F7
starts a text, hex, or slash-separated instruction search. Instruction search
uses the active x86 or AArch64 Decode profile and can advance by decoded command
or by every byte. Use Shift+F7, Ctrl+R, or **Repeat previous search** in the
Search dialog to resume a completed query. Esc cancels an active search and
preserves the previous query and position. Text queries use the selected Text
encoding; Hex queries accept spaced bytes and nibble wildcards. File and marked
block scopes, forward/backward direction, exact hit highlighting, and searches
that cross worker pages use the same core matcher.

Ctrl+W opens bounded Strings collection without copying the complete file into
WebAssembly memory. Choose ASCII, CP437, CP866, UTF-8, UTF-16LE, or UTF-16BE;
File, a completed selection, or the selected executable image; Printable or
Alphanumeric characters; a minimum length; and an optional `*`/`?` filter.
Results retain exact 64-bit byte spans and page at 512 rows. **Open byte span**
and **Find references** are separate actions. Backspace restores the same
result, page, filter, and source viewport after either navigation path. Esc
cancels a scan and stale results cannot navigate after the document or selected
image changes.

In Hex or Decode use F3 to enter editing. Hex edits either the high or low
nibble immediately; Arrow Left/Right selects a nibble and Tab switches to the
ASCII column. Backspace restores an incomplete current byte or the previous
completed byte. The viewport rows remain mounted while changed cells update.
In Decode, Enter, F2, or Tab
opens the assembler. Review the selected encoding and its before-and-after
bytes, then choose **Apply** to stage one undoable overwrite. To apply a
longer encoding, increase **Span (bytes)** explicitly. A shorter encoding
preserves the remainder unless you select **Pad with NOPs**.
Insert switches Hex editing between overwrite and insertion. F2 **PutBlk**
opens structural controls for repeated-byte insertion, checked deletion,
confirmed truncation, and fixed-block deletion. Shift+F5/Shift+F6 copy or move
a completed block with explicit Insert or Overwrite placement. Validation runs
in bounded worker steps; Apply publishes one undoable edit, and Esc cancels
without changing bytes or history.

F9 prepares a patched download. Unchanged ranges remain slices of the selected
`File`; the worker streams only current replacement bytes, so insertion,
deletion, truncation, and block transfers can change the output length without
copying the complete source through WebAssembly. The selected input and edit
transaction stay available, and Esc discards the edit. A download remains owned
by its file session if the user switches sessions while preparation is pending.

Ctrl+U or Alt+J opens **Pending patches**. It lists exact original and current
ranges, lengths, previews, and recognized signature impact. **Go to range**
navigates without losing the review; Ctrl+U returns. **Export .hbp** streams the
version 1 JSONL format in bounded steps. Cancellation, stale review tickets, and
source mismatches publish no download. `scripts/patch_verify.py` independently
verifies and applies the result to a new file.
Alt+P or Help's **Save screen** offers a separate `.screen.txt` download of
the visible viewport in padded CP437 rows with CRLF. It leaves the selected
file and edit transaction intact.

Choose **Advanced commands** from the action palette or Help to list the shared
command IDs and argument types. Supply named arguments as a JSON object. Use decimal or hexadecimal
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

Choose **Calculator** from Commands. Alt+= and Terminal mode's Ctrl+K provide
classic shortcuts. It supports wrapping or checked signed
64-bit arithmetic, typed byte/word/dword/qword reads at the cursor, and explicit
little- or big-endian reads. Calculator, Goto, Search, assembler, Help, and the
Commands catalog preserve the covered field, selection, options, and focus when
one panel is opened over another; Escape closes one layer.

F8 **Header** opens bounded executable inspection for PE, ELF, thin Mach-O, and
universal Mach-O. It lists header fields and paged structure records separately,
can follow either a record or its checked file-backed target, and returns to the
same row. The profile controls select x86 width, ARM/Thumb revision, AArch64,
instruction byte order, or a universal member without coupling host and target
architectures. A generation/profile/member token rejects navigation from a
stale inspection after an edit or analysis change.

For PE32 and PE32+, **PE CheckSum** opens a ticketed, cancellable 64 KiB-step
review of the stored and proposed field bytes. Applying the proposal stages one
undoable four-byte overwrite; cancellation and stale reviews do not mutate the
document. **PE resource strings** pages the shared RT_STRING inventory by ID
and language. Each row keeps its length-word record distinct from its optional
UTF-16 value target, so empty or malformed slots retain raw navigation without
inventing a decoded target.

For compressed ELF sections and iterated NE, iterated LE, or packed and mixed
LX records, **D** opens a ticketed read-only logical view. **Shift+D** selects a
distinct logical source when the record provides one. The view pages exact
decoded bytes in 256-byte chunks and keeps the selected section- or
page-relative coordinate separate from physical file offsets. **R** follows a
stored or packed payload while **Shift+R** follows its metadata record. A
multi-page LE/LX range lists stored, packed, and zero-filled provenance; a
zero-filled part deliberately has no raw target. Supported ELF inputs cover
32- and 64-bit, both byte orders, standard zlib and zstd headers, and GNU
`ZLIB` sections.

Logical decoding advances in bounded worker steps and never stages an edit.
Escape cancels it. Truncated or corrupt data, unsupported page kinds, an output
above the decode budget, a stale analysis token, or an intervening edit retain
raw inspection without fabricating a logical or physical target.

The Header panel also opens the offset table and display-base controls. The
offset table reads byte, word, dword, and qword values in both byte orders and
can follow absolute, relative, or decoded destinations. Help → **Bookmarks**
stores eight view-local screen positions. These controls retain full 64-bit file
offsets, including positions and universal members above 4 GiB.

At a reference target in Hex or Decode, choose `analysis.reference-list` to
view matching source offsets, bytes, and reference kinds. Use the page buttons
to browse and **Go to source** to follow a selected row. Backspace restores the
results from the source view. With no completed block selected, Shift+F6 opens
an explicit File/Image, Region, or Selection query with command-aligned or
bytewise stride and optional raw pointer candidates. A completed block gives
Shift+F6 its **Move block** action; **F1 Help → Reference query** keeps the
explicit query available in that context. In Decode, Ctrl+B separates the
checked branch destination from an
indirect pointer slot; Shift plus a numbered label opens the slot directly.

An integration with the dedicated worker can use its `ready` message's
`catalog` and submit an editor command as
`{ kind: "command", command: { action: "named", id, arguments } }` after
opening a file. Browser dialogs and downloads use their dedicated controls.

The browser baseline is Chromium. Browser-version qualification and remaining
dialogs are tracked separately from this editor workflow. The browser uses the
core's bounded edit transactions for fixed-length overwrites and supported
structural operations, including insertion, deletion, truncation, and block
copy/move. Export prepares a separate copy and keeps the selected `File`
unchanged. Arbitrary filesystem paths, devices, user XLT tables, and native HEM
DLLs require native integrations.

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
