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

A damaged PE, ELF, NE, or Mach-O file shows HIEW 8.63's alerts on opening, one
at a time and in HIEW's order, in a dialog over the first view. Any key closes
one alert and does nothing else; Close and a click outside the dialog do the
same. After the last alert the status row gives the parser's message about the
file. Reload shows the alerts again.

The application menu provides **File, Edit, View, Navigate, Analyze, and Tools**
without requiring a search. The toolbar exposes Text, Hex, Code, Search, Go to,
Headers, Edit, and Download copy. **Edit actions** opens the Edit menu.
**Commands** remains available as an optional searchable palette, including
during editing and on narrow screens. Routine operations use named actions;
they do not require command IDs or JSON arguments. Unavailable actions explain
their current requirements. Menus, shortcuts, and pointer actions use the same
commands and transaction rules. Stage an edit before preparing a patched copy;
the resulting download link is a separate, explicit browser download action.
The sidebar lists local sessions and shows source size, view, decoder, cursor,
and pending changes. **Source size** is the original selected file's size, not
the potentially different length of an edited copy. On narrow screens the
sidebar is hidden; Commands retains access to file sessions.

**Terminal colors** offers Modern, the default, Classic blue/cyan, and Forest
green/lime. The browser remembers the choice, and switching preserves bytes,
cursor, mode, and transactions. **Function keys** shows or hides only the
bottom F1–F12 button bar. The application menus, context menu, mouse, and
supported shortcuts work together regardless of that preference. All twelve
slots are visible when the bar is shown; unavailable commands remain disabled.
Changing its visibility preserves local sessions, cursor, view, and pending
edits. Only interface preferences are
saved under the versioned `hiewbie.web.preferences` local-storage key; file bytes and
file names are never persisted by the shell. Help, Documentation and fullscreen
remain visible in the top bar. **Documentation** opens
[docs.hiewbie.com](https://docs.hiewbie.com/) in a new tab, and Help links the topic
of the current window. A window with a topic also has this link beside its title, for
screens without a keyboard. The address contains the name of the topic and nothing
about the file. Dialogs retain keyboard focus until closed, and reduced-motion
preferences disable decorative animation. The terminal keeps monospaced cells
and remeasures the viewport after local fonts load.

On wide desktops the workspace grows up to **2400 CSS pixels**, then stays
centered. The rendered view is bounded at **240 character columns**. Hex uses
up to **32 bytes per row** when the address, byte values, and character column
all fit; narrower views step down through 16, 8, 4, 2, or 1. This also accounts
for long file offsets and mapped addresses. Text and Code can use the wider
viewport without increasing work or line length indefinitely. Resizing changes
presentation only and preserves the current byte, completed block, and edits.

In Hex and Decode choose **View → Show Inspector** or find **Inspector**
in Commands. **Hide Inspector** switches it off. This per-file control
starts off and works during editing. It shows current bytes, integers and
PE entry field details in Hex or a direct branch preview in Decode.
It needs 12 visible rows and 42 spare cells after the ordinary line.
For a 32-byte Hex row with eight address digits that means 184 columns,
or 192 with sixteen digits. It yields to a resident extension. See
[Inspector](../docs/commands.md#inspector) for limits and navigation.

The footer links to the build's actual source revision from the packaged
`build-info.json`. Development builds are not represented as a tagged release.
You can open files and load HXE extensions while the editor checks this
metadata. F11 enables original HEM only after the package confirms support
and the browser provides cross-origin isolation. The request contains no
selected-file information. The shell, editor worker, fonts, and WebAssembly
are served from the same origin. There are no analytics, accounts, remote
font requests, or file uploads.
An extension that you load can ask to send a request to a server that its manifest
names. The page shows the address and sends nothing until you allow it.

### Menus, pointer actions, and keyboard shortcuts

Use the application menu or toolbar for named actions. Open a menu with a click,
or Tab to the menu bar and use Left/Right, Enter, or Arrow Down. Within a menu,
Up/Down, Home/End, and typing an action's first letters move focus; Enter or Space
activates the focused available action. Escape closes the menu and restores
focus. Tab closes it and continues ordinary focus navigation. Disabled actions
remain focusable so their requirements can be read.

Click a Hex digit to move to its byte. Spaces and hyphens between bytes target
the nearest digit. Double-click a Hex digit or ASCII cell to enter editing
there. F3 and **Begin editing** open the same edit mode at the cursor. Type
immediately and press F9 to save the edited bytes in this browser session.
The left scrollbar arrows move one row, and clicking or dragging the
track jumps to the corresponding part of the file.

Drag to mark a block in Hex. Both columns show the range as you drag.
Pull above or below the viewport to continue marking through the file.
Use **Mark this byte as a block** in the context menu for a single-byte block.
Hold Shift while dragging to select screen text for Cmd+C or Ctrl+C.

Right-click a rendered byte, address, or instruction to open its context menu.
Opening or dismissing it does not move the cursor, alter a block, or discard
edits. **Go to this byte** explicitly selects the clicked position. Actions on
a byte or instruction validate that target before selecting it; operations on
the current block or transaction retain that scope. ContextMenu or Shift+F10
opens the menu at the current cursor. Native text fields, links, and other
ordinary controls retain the browser's own context menu.
Right-clicking a separator between Hex bytes opens the menu for the nearest
digit. The editor background and rows beyond the file have no byte menu.

Touch input also has a 550 ms hold gesture; moving the finger or cancellation
abandons the gesture, and release after an opened menu does not select a byte
or accidentally activate a menu item. This implementation is desktop-oriented.
The menu validation covers desktop Chromium; mobile and touch-device behavior
have not been qualified.

**Commands**, or Cmd+K, opens the optional searchable palette. Type to filter
actions, use the category buttons to browse by task, and select a named action.
Arrow Up/Down moves through available results; Enter runs the focused result
or the first named match from the search field when that match is available.
It never skips an unavailable exact match to run a different action, and a
description-only match requires explicit selection. Escape closes the palette.
Buttons also support ordinary Tab navigation and Enter or Space activation.
Editor shortcuts remain available after using workbench controls.
Escape first closes the active menu or dialog, or cancels a running operation.
In an idle editor it matches the native editor: one press leaves edit mode and
discards that transaction, whether or not it contains pending byte changes.
The ordered worker barrier makes a rapid F3, byte entry, Escape sequence discard
the acknowledged byte instead of racing it into a later transaction. The
shortcut works with the function-key bar hidden or shown.

Dialogs keep their title and action buttons visible within the browser window.
Long content scrolls inside the dialog; its action buttons stay in place.
When an action button has focus, any unmodified arrow key moves cyclically
between the dialog's enabled action buttons; Tab and Shift+Tab remain available.
Clicking the dimmed background closes the top dialog without activating the
workspace underneath. If a form contains unapplied input, choose **Keep editing**
or **Discard draft** first. Discarding that form draft preserves the file's pending
byte edits. List navigation, command filtering, and already applied view options
do not ask for confirmation. Closing nested Help restores the covered form's
input, text selection, focus, and content scroll position.

Classic Hiew-style function keys, Alt chords, and supported Ctrl bindings are
active whether the bottom button bar is visible or hidden. Ctrl+K opens the
Calculator. Ordinary browser tab/window, refresh, history, and source-view
chords stay with the browser. Unsupported modified function keys do not invoke
their unmodified commands. The optional blue/cyan colors and function-key bar
are presentation choices, not separate input modes.

On macOS, Option is Alt. For known shortcuts, the adapter can use the physical
key when Option changes its character, such as Option+P producing `π` or
Option+= producing `≠`. Shift plus a numbered Decode branch label similarly
uses the original digit when the generated character is punctuation. Text
fields, IME composition, and AltGraph input keep their normal text behavior.

The editor also supports these explicit Command aliases:

| Shortcut | Editor action | Visible alternative |
| --- | --- | --- |
| Cmd+K | Open the action palette | Commands |
| Ctrl+K | Open the calculator | Tools → Calculator |
| Cmd+O | Open a local file | Open local file |
| Cmd+F | Search the current file | Search |
| Cmd+S | Download the current modified browser-session bytes | Download copy |
| Cmd+Z | Undo a file edit | Commands → Undo |
| Cmd+Shift+Z | Redo a file edit | Commands → Redo |
| Cmd+Up / Cmd+Down | Go to the first / last byte | Go to |

Ctrl+Home and Ctrl+End provide the same first/last-byte navigation.
Either command restarts Shift+F7 at the edge of the file or marked block
in the saved direction. F5 leaves repeat at the previous hit. In Text
after Ctrl+End, a new forward search starts at the first visible row.
A new backward search starts at the end of the file.
After a Text hit the title shows its byte offset. Up, Down, Page Up and
Page Down move the displayed page from its top row. Shift+F7 still
continues from the saved match.

Command editing inside a text field stays owned by that field. Other
Command chords retain the browser or operating system's behavior.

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
shortcuts; the application menus expose the corresponding supported
actions by name. F9 opens Files, and F4 selects Text, Hex, or Decode.
The browser retains at most 16 local-file sessions, each with its own worker,
cursor, mode, viewport, search state, and pending edit transaction. Use
**File → Switch file** for the session list and Ctrl+F11/Ctrl+F12 for the previous or next file.
Switching, reloading, or closing a dirty session requires an explicit keep,
discard, or download-first choice. Download-first continues only after the
download link is activated. Reload reopens the same selected `File` object;
it returns ordinary files to Text at offset zero and the explicit sample to Hex
at offset zero. Page refresh clears all browser sessions, so select the files again.

Text mode keeps its Auto, CP437, CP866, UTF-8 and UTF-16 quick choices and adds
the shared native catalog, including UTF-32, exact single-byte maps and CJK
variants. F8 filters names, aliases, families and code-page numbers. It also
configures CR/LF handling, tab expansion, wrapping and horizontal movement
when unwrapped. Auto checks UTF-32 BOMs before UTF-16, then uses conservative
Unicode evidence and a CP437 fallback. Generic UTF-16/32 use a BOM or default
to big endian; explicit endian selections remain authoritative. Malformed
input retains its exact source-byte span. User XLT tables remain native-only.
Changing a view profile preserves bytes and edit history.

In Text, choose **Edit → Begin editing** or press Ctrl+E. Type a character
or choose **Edit → Write character** (F2). The editor uses the effective source
encoding for the whole transaction. Overwrite replaces one complete character.
Insert switches to insertion, including at the end of the file. The editor
reports an invalid boundary or unrepresentable character before staging the
edit. Switch to Hex for raw bytes. Undo and redo operate on one character edit
at a time. F9 saves to the browser session. **File → Save a modified copy**
downloads the current bytes. Esc discards a pending transaction after any
open dialog has closed.

For ISO-2022-JP, choose **Edit → Edit ISO-2022-JP text** or press Ctrl+E.
Enter a physical offset and length in hexadecimal. Use a zero length to
insert, or an empty replacement to delete a nonempty range. **Preview**
shows the exact source range, replacement bytes, decoder state changes,
and file-length change. **Apply** stages the reviewed bytes as one undoable
edit. Escape cancels the form or preview.

F5 jumps to a file offset or an address supported by the portable core. F7
starts a text, hex, or slash-separated instruction search. Instruction search
uses the active x86, ARM, Thumb or AArch64 Decode profile and can advance by
decoded command or by every byte. Use Shift+F7 or **Repeat previous search** in the
Search dialog to resume a completed query; without one, Shift+F7 opens
Search, as in HIEW. Esc during a scan preserves the previous completed
query, position and repeat point. Text queries use the selected Text
encoding; Hex queries accept spaced bytes and nibble wildcards. File and marked
block scopes, forward/backward direction and searches that cross worker
pages use the same core matcher.

Hex highlights the first byte in the digits and character columns. Text
highlights all matching glyphs. Forward repeat starts after the entire
match. Backward repeat starts one byte before its first byte and can find
overlapping hits. For example, searching for `41 41` in `AAAA` finds
offsets 0 and 2 going forward, then 1 and 0 after reversing direction.

In the Search form, F2 toggles **Backward** and F4 toggles **Marked
block only**. The arrow shows the direction, and `F` or `B` beside it
shows File or Block. Esc keeps these choices for repeat and discards
unsubmitted pattern text. Changing to Block limits repeat to a completed
mark. A new search with Block selected needs a mark. To discard all
changes, click outside the form and choose **Discard draft**.
Alt+F7 reverses the search from the file view. Each open file keeps its
own search state.

For character input, F3 toggles case matching when available. CP437
and CP866 ignore case for letters with a matching pair in the selected
page. UTF-8 and UTF-16 ignore ASCII case by default. Some multibyte
profiles, including Shift-JIS, require exact input. In UTF-16 Text,
F6 selects the next entry of **UTF-16 offsets**: even, odd, or even and odd.
The first byte of a hit must have
the chosen parity from the start of the file. Esc leaves the last
confirmed case and alignment intact. Raw Hex always matches exact
bytes except for masks.

When you start a character search from Hex or Decode, the editor uses
UTF-8. F6 or the list **Text encoding** selects UTF-16LE or UTF-16BE, which
it then finds at even and odd offsets. Returning to Text restores that view's encoding. F7 leaves the
character field empty if a previous query used an encoding that the view does not offer.
Shift+F7 can still repeat that query with its original settings.

In the Search form, **F11 Count** shows the number of matches in the status line and
leaves the cursor and the last hit as they are. **Navigate → Count the matches** does it
for the previous query.

In the Search form, **F5 GoLast** jumps to the last valid pattern hit
and restores its highlight. It discards changes to the draft, including
direction and area. Ctrl+F7 can find a different byte without replacing
this hit. F5 outside Search still opens Goto.

**Navigate -> Find in selected files** opens an explicit review of ready local
file sessions and the query before scanning. Each file keeps its own worker,
encoding, generation, offsets, and pending edits. Results are ordered by the
reviewed file list and then by the selected search direction. Complete,
partial, canceled, and failed files remain distinct. Opening a result
revalidates its exact bytes and generation; **Return to file-set origin** in
Commands restores the session that was active before navigation.

**Edit -> Replace in selected files** scans the same reviewed set, then displays
every exact range and original byte sequence with an exclusion checkbox. Apply
creates one undoable transaction per included file and rejects stale or
overlapping plans before changing that file. Each successful file receives its
own `.patched` download. The browser never overwrites the selected `File`;
discarding the session removes the pending replacement. Closing during a scan
requests cancellation, while closing after application leaves the per-file
transactions available for Undo, Redo, download, or discard.

**Navigate → Find different byte**, or Ctrl+F7 in view mode, scans the file
in the current search direction for a byte that differs from the cursor byte.
Use Backspace to return after a match. The previous pattern and its repeat
position remain available. Ctrl+F7 opens Crypt settings in edit mode.
In the [Crypt draft](../docs/crypt.md#browser-workflow), use **F11 Trace**
to step the registers, and **+** or **−** to set the next instruction.
The source field keeps its text input. The stepping buttons also work
when the browser reserves a key.

**Analyze → Find strings**, or Alt+F6, opens bounded Strings collection without copying the complete file into
WebAssembly memory. Choose the inherited native Text profile or another
encoding from the shared catalog;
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
A digit or a character typed after the last byte appends a byte. In insert mode the
first digit inserts a byte, and the second digit completes it.
In Decode, the digits edit the bytes of a row in the same way. Arrow Up/Down
goes to the next instruction, and the rows stay in place, so the result remains
visible. After the last byte the cursor is on an empty row. Enter, F2, or Tab opens the assembler. Enter in its field stages one
undoable overwrite and opens the field for the next instruction. A longer
instruction first asks **Overwrite the next 4 bytes?**. Y and N answer.
**Preview** shows the before-and-after bytes with a choice of the encoding and
the **Span (bytes)**. A shorter encoding preserves the remainder unless you
select **Pad with NOPs** there.
Insert switches Hex editing between overwrite and insertion. F2 **PutBlk**
opens structural controls for repeated-byte insertion, checked deletion,
confirmed truncation, and fixed-block deletion. Shift+F5/Shift+F6 copy or move
a completed block with explicit Insert or Overwrite placement. Validation runs
in bounded worker steps; Apply publishes one undoable edit, and Esc cancels
without changing bytes or history.

F9 saves the exact logical bytes into the current in-memory browser session and
returns to view without starting a download. The selected input `File` remains
unchanged, so the shell keeps a visible **Modified · download before closing**
reminder until the original is reloaded or the session is closed. **Download
copy** or Cmd/Ctrl+S prepares the current browser-session bytes as a separate
file. Unchanged ranges remain Blob slices; the worker streams only current
replacement bytes through WebAssembly, so insertion, deletion, truncation, and
block transfers can change the output length without copying the complete
source through WebAssembly. Later edits build on the saved in-memory bytes.
**Edit → Discard changes** discards only the open edit transaction; Escape
performs the same immediate discard-and-leave action as the native editor. A
download remains owned by its file session if the user switches sessions while
preparation is pending.

**Edit → Review pending changes**, or Alt+J, opens **Pending patches**. It lists exact original and current
ranges, lengths, previews, and recognized signature impact. **Go to range**
navigates without losing the review; Alt+J reopens it. **Export .hbp** streams the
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
Alt+F3/F4 open dword and qword value fields. **Edit → Edit a numeric value**,
Help, and the command catalog provide a numeric chooser. The dialog shows the captured file range,
width, and byte order. Changing the order reloads the value from the pending
document. Apply stages one undoable overwrite. Escape restores the prior input
position and any incomplete Hex digit. Ctrl+S from the editor prepares the
patched download.

Choose **Tools → Calculator**. Alt+= and Ctrl+K provide
classic shortcuts. It supports wrapping or checked signed
64-bit arithmetic, typed byte/word/dword/qword reads at the cursor, and explicit
little- or big-endian reads. Calculator, Goto, Search, assembler, Help, and the
Commands catalog preserve the covered field, selection, options, and focus when
one panel is opened over another; Escape closes one layer.

F8 **Header** opens bounded executable inspection for PE, ELF, thin Mach-O, and
universal Mach-O. It lists header fields and paged structure records separately,
can follow either a record or its checked file-backed target, and returns to the
same row. The CPU selector chooses the backend default, an x86 profile (Intel
x87 compatibility notes, Intel signature 90672, the AMD x87 opcode map, AMD
signature 800F12 or strict reserved encodings) or an Arm core revision
(Cortex-A9, Cortex-A53 or Cortex-A710).
CPU notes appear after the instruction and stay out of assembly input.
The profile controls select x86 width, ARM/Thumb revision, AArch64,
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

Inspection initially focuses its summary, and a logical view initially focuses
its byte listing, so their contextual shortcuts work immediately. Tab moves
into the panel controls. While an input or select has focus, its native editing
and type-ahead keys remain available; return focus to the content or use the
explicit buttons for panel actions.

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

The qualified browser baseline is Google Chrome 120.0.6099.109 or newer on
Linux x64. Every candidate runs in that pinned minimum and the current runner
Chrome; the retained report records the exact versions. Chromium derivatives,
Firefox, Safari, mobile, and other host environments are not release-qualified.
The browser uses the core's bounded edit transactions for fixed-length
overwrites and supported structural operations, including insertion, deletion,
truncation, and block copy/move. Export prepares a separate copy and keeps the
selected `File` unchanged. Arbitrary filesystem paths, devices, and user XLT
tables require native integrations. The opt-in archive built with
`--legacy-hem` can load a selected original `.hem` DLL into
a separate portable browser worker. The worker receives only a bounded copy
of the open document, and proposed changes require review before becoming
one undoable edit. This browser route has been exercised with PeEntryPointHere
1.05 and XorBlock 1.00; other validated modules can be attempted as best effort
under the same limits, with no parity claim. Desktop services, file-time
changes, and broader browser versions remain unqualified. An archive built
without `--legacy-hem` does not include this worker. F11 also disables original
HEM loading when the server does not provide cross-origin isolation. Its
explanation and **Browser and native capabilities** show the same reason.
Portable `.hxe` extensions remain available in either case and after a failed
HEM load.

## Names and annotations

**Navigate → Names and annotations** opens the annotation list. In Hex and
Decode, **F12 Names** opens it too. Add names, comments, or color marks at
the selected byte or range. Choose **Go to** to follow a resolved entry.
Use **Navigate → Bookmarks** to see the eight slots for the current view.
Text, Hex and Decode each have their own slots. **Delete selected** visits
and removes the selected bookmark. Selecting an empty slot for deletion
leaves the current position and all bookmarks unchanged. **Clear all views**
empties all three sets. Use **Include view bookmarks in sidecar** to include them in the downloaded
metadata.

**Export sidecar** creates a separate JSON download. On reopening the same
source, **Import and replace** loads the sidecar after checking the exact
source bytes. Both actions work locally, without uploading the file.
See the [sidecar format and native interchange](../docs/annotations.md#browser-sidecar-transfer).

## Block fill, import, and export

Mark a block in Hex or Decode to use **Alt+F2 Fill** or **F2 PutBlk**.
Fill checks the range and stages a repeated pattern as one undoable edit.
**Random bytes** in the same window fills the block with random bytes.
PutBlk prepares a download of the selected raw bytes. Formatted block printing and user XLT output use the native editor, and so does XOR in Read block and Write block.

**Edit → Import block** or **Ctrl+F2 GetBlk** opens a local file range review.
Choose Insert or Overwrite and confirm the exact byte count. Import stages
through origin-private browser storage in a secure context, including local
HTTP on localhost. A session can retain up to 256 MiB across 64 import
snapshots. Insufficient quota or a failed read leaves the current edit intact.
Esc cancels staging before it publishes. Use **F9 Update** to save an import
or fill to the browser session. **Download copy** exports the current bytes
to a separate file.

## Hosted deployment

The public development editor is not deployed by a merge. Run the **WASM
deployment** workflow manually from `main` after the browser gates pass. A
same-repository pull request receives a Cloudflare Preview only after a
maintainer adds `wasm-deploy` and the resulting unprivileged browser gate passes;
later pushes repeat that gate and update the Preview while the label remains.
Forks and unlabeled pull requests never receive deployment credentials.

The Cloudflare Git connection remains the source provider, while its automatic
branch triggers stay disabled. GitHub stores the account-scoped
`CLOUDFLARE_API_TOKEN`, `CLOUDFLARE_ACCOUNT_ID`, and the separate Preview and
production trigger IDs. A trusted default-branch `workflow_run` validates the
label and exact browser-tested PR head, then calls the Workers Builds API with
that branch and commit; it never executes or transfers pull-request content in
the credentialed job. See the [build and deployment
contract](../docs/build-and-release.md#hosted-development-editor).

The Hem button opens the portable extension catalog. Mark a block in Hex or
Decode by pressing `*` at both endpoints. The bundled entries can jump to its
first byte or stage the bitwise complement of up to 64 KiB. **Load extension
(.hxe)** loads one local extension into the current document session. A
transformation shares the worker's edit transaction and patched-copy export.
[Extension format and limits](../docs/commands.md#portable-extensions)

Each `.hxe` file contains its WebAssembly bytes and embedded metadata. The
picker accepts the file independently of its MIME type; renaming an extension
does not change its identity. The worker validates the complete binary and
computes its SHA-256, which binds saved decisions to the code and metadata.
The module is limited to 1 MiB, with up to 4 KiB of embedded metadata and the
Wasm section framing added to that limit.
Registering a plugin in the catalog does not execute its guest code;
its ABI is checked when the plugin is run.
Plugin extensions run in the same Wasmi runtime as the native editor, one fuel
slice at a time, so Escape cancels them. Data-only operations and key maps do
not start a plugin instance. Text descriptors and bare `.wasm` files are not
installable extensions. Choosing a finding jumps to it with a return position, and
**F3 Mark in views** underlines the findings in Hex and Code until the
document changes. **F4 Keep in Names** adds them to the annotations.
For a report without findings, **F3 Clear marks** and **F4 Remove from Names**
appear only for earlier marks or entries belonging to that extension.
The shortcuts activate the corresponding buttons. Help, Esc, Save, and Copy
remain available when applicable. The analysis reads at most 64 KiB.
A module whose manifest declares
`capability=edit` may propose bytes: the panel shows what changes, **Apply**
stages them as one undoable edit, and Esc discards them. **Allow** and
**Deny** decide until the page reloads; **Always** and **Never** save the
decision in local storage, and **Forget** in the Extensions panel removes
it.
[Analysis extensions](../docs/commands.md#analysis-extensions),
[edit extensions](../docs/commands.md#edit-extensions)

To replay a portable hiewbie macro, open the local target and choose **F1 →
Play macro**. The worker reads the JSON file locally and validates each step
against the shared schema and the browser's supported commands. Use Esc to
stop playback. Completed edits stay pending until you discard them or save them
into the browser session with F9. Use **Download copy** before closing the page.
