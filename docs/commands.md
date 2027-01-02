# Implemented commands

This inventory describes the native byte editor and initial executable analysis. The complete HIEW contract
remains in [compatibility.md](compatibility.md); missing commands are not removed
from it. The public core exports `COMMANDS` and `Command::id()` from
[`command.rs`](../crates/hiewbie-core/src/command.rs).

| Stable core ID | Arguments | Behavior |
| --- | --- | --- |
| `file.browse` | None | Request the native file browser while viewing |
| `file.history` | None | Show visited files and saved positions |
| `file.next-recent` | None | Cycle to the next visited file |
| `file.arguments` | None | Show files supplied on the command line |
| `file.previous-argument` / `file.next-argument` | None | Move backward or forward through the argument list |
| `file.information` | None | Show the name, size and time of the file, its type, and the facts about a program |
| `macro.record` | None | Start to record commands, or stop; native only |
| `macro.open` | None | Open the nine macro slots; the browser asks for a macro file to play |
| `edit.begin` | None | Enter edit mode unless readonly |
| `edit.discard` | None | Discard the active overlay/history and leave edit mode |
| `edit.write-byte` | `u8` | Write at the cursor using the explicit Hex insert/overwrite state and advance |
| `edit.append-hex-byte` | `u8` byte | Append at the blank Hex overwrite position and select the new byte |
| `edit.write-hex-word` | Boolean `odd`, `u16` value | Write one aligned little-endian character in Hex overwrite and advance |
| `edit.xor-pattern` | Array of 1–20 bytes and optional pending high digit | XOR the same number of bytes at the cursor as one overwrite and advance |
| `edit.toggle-insert` | None | Switch between overwrite and insert in Hex edit |
| `edit.insert-fill` | `u64` length, `u8` byte | Insert repeated bytes at the Hex or Code cursor |
| `edit.delete-bytes` | `u64` length | Delete that many bytes starting at the edit cursor |
| `edit.truncate` | None | Set logical length to the edit cursor |
| `edit.open-assembly` | None | Request an assembler dialog at a supported file-backed Code edit address |
| `edit.nop-instruction` | None | Replace the selected instruction with aligned NOPs in Code edit with no block |
| `edit.open-integer` | Byte/Word/Dword bits or Dword/Qword value | Read the exact field using the native Hex editor default of little endian |
| `edit.write-integer` | File offset, width, byte order, and value bits | Write the checked field as one command without moving the cursor |
| `edit.put-integer` | Width, byte order, and value bits | Overwrite the integer at the cursor as one command and move behind it |
| `edit.restore-byte` | None | Restore the source byte in place or retract a final byte typed at Hex EOF |
| `edit.restore-hex-word` | Booleans `odd` and `previous` | Restore the current or previous Hex character as one edit |
| `edit.restore-previous-byte` | None | Restore the preceding source byte and move there; no-op at offset zero |
| `edit.undo` | None | Undo one pending command |
| `edit.redo` | None | Reapply one undone command |
| `block.toggle` | None | Start a mark, fix the tracked range, or clear the fixed block |
| `block.clear` | None | Cancel or remove the block mark |
| `block.delete` | None | Delete the fixed Hex or Code block in one transaction |
| `block.select-all` | None | Fix a block over a nonempty file |
| `block.resize` | None | Move the nearer endpoint of a fixed block to the cursor |
| `block.shift` | Signed `i64` delta | Move the mark of a fixed block. The bytes stay, and a shift across a file end is refused |
| `block.goto-boundary` | First or last | Navigate to an inclusive block endpoint |
| `block.copy-bytes` | None | Put the bytes of the completed block on the clipboard as hex digits |
| `block.copy-text` | None | Put the characters of the completed block on the clipboard |
| `block.copy` | Insert or overwrite placement | Stage a snapshot of the completed block at the cursor |
| `block.move` | Insert or overwrite placement | Stage relocation of the completed block as one undoable command |
| `block.export` | None | Request export of the completed block using a platform effect |
| `block.import` | None | Open the file-range import form at the current Hex or Decode position |
| `block.print` | None | Print the completed Hex or Decode block as a text file |
| `block.fill` | 1–20 pattern bytes | Start a bounded check of the completed block, then stage one repeating-pattern edit |
| `block.fill-random` | `u64` seed | Stage the random bytes of the seed over the completed block as one edit |
| `navigate.move` | Signed `i64` delta | Clamp byte movement to the existing file range |
| `navigate.goto` | `FileOffset` | Move to a raw offset, clamped to the existing range |
| `navigate.rows` | Signed `i64` rows, row width in bytes | Move by rows and keep the column. The movement stops at the last row that has the column |
| `navigate.row-start` | Row width, phase | Select the first byte of the row. A row starts at the phase plus a multiple of the width |
| `navigate.row-end` | Row width, phase, end of file | Select the last byte of the row. In an edit of a short last row, `eof` selects the position after the file |
| `navigate.screen` | Key, signed `i32` rows, optional row width, bytes from the start of the instruction | A movement key together with what it did in its window. A macro slot presses the key again; any other playback moves by the rows |
| `navigate.text-rows` | Signed `i64` rows, at most 4096 | Move by rows of the Text view, with the width and the encoding of the frontend |
| `navigate.copy-address` | None | Ask the frontend to copy the current displayed address |
| `navigate.hex-eof` | None | Select the empty position immediately after the last byte in Hex |
| `navigate.text-eof` | None | Select the empty row after the last byte in Text view |
| `navigate.dotted` | Unsigned numeric value | Resolve a mapped VA or PE RVA, or a file offset in a file without addresses |
| `navigate.pe-section-offset` | Unsigned numeric value | Resolve an explicit offset within the current PE section |
| `view.toggle-file-offsets` | None | Toggle virtual addresses and file offsets in Hex or Decode view |
| `navigate.virtual` | `VirtualAddress` | Map an absolute VA to a file-backed byte; reject missing, ambiguous, or zero-fill mappings |
| `navigate.file-target` | `FileOffset` | Visit the checked offset and retain the previous view position |
| `search.count` | None | Count the matches of the last pattern in its area without moving |
| `navigate.last-search-hit` | None | Go to the last byte search match in the current document generation |
| `navigate.interrupted-search` | None | Go to where Esc stopped the last pattern search of the current bytes |
| `navigate.entry` | None | Follow the selected executable's entry point, or the entry vector of an extension's address map |
| `navigate.region` | Zero-based region index | Follow a PE/TE section or ELF/Mach-O load region to its first backed byte |
| `navigate.symbol` | Global zero-based parsed entry index | Follow a definition's backed byte or a PE import pointer slot; reject unresolved targets |
| `navigate.symbol-record` | Global zero-based parsed entry index | Follow the exact interpreted source record, including unresolved entries |
| `navigate.structure-target` | `StructureRef` with generation, slice and record index | Follow a complete checked target span; reject missing/empty targets and stale selections before movement |
| `navigate.structure-decode` | `StructureRef` with generation, slice and record index | Follow a checked structure target and switch to Decode as one navigation step |
| `navigate.structure-hex` | `StructureRef` with generation, slice and record index | Follow a checked structure target and switch to Hex as one navigation step |
| `navigate.structure-record` | `StructureRef` with generation, slice and record index | Follow the exact metadata record bytes independently of interpretation status |
| `analysis.select-slice` | Zero-based slice index | Select a fat Mach-O image and refresh its interpretation |
| `analysis.set-architecture` | Optional `DecodeMode` | Select x86-16/32/64, ARM, Thumb or AArch64, or `<plugin>.<decoder>` for the decoder of a loaded extension ([ADR 0015](adr/0015-extension-contribution-points.md)); `None` restores inferred architecture. An extension's name is refused while its plugin is not loaded |
| `analysis.set-cpu-profile` | Optional `profile` | Select `intel-x87`, `intel-90672`, `amd-x87`, an AMD signature such as `amd-800f12`, or `x86-strict` for x86 Decode, or an Arm core revision such as `cortex-a9-r2p0` for ARM and Thumb or `cortex-a53-r0p4` and `cortex-a710-r2p1` for AArch64. For an extension's decoder, use `<plugin>.<decoder>.<profile>` from its `cpu=` lines. Use `null` to restore the backend default. |
| `analysis.set-address-map` | `auto`, `none` or `<plugin>.<space>` | Choose the address map of a loaded extension ([ADR 0015](adr/0015-extension-contribution-points.md)). `auto`, the default, applies a map only to a file that no built-in format claims and that matches the plugin's `format=` signature; `<plugin>.<space>` applies it to any file; `none` turns maps off |
| `analysis.set-format-view` | `auto`, `none` or `<plugin>` | Choose the F8 screens of a loaded extension ([ADR 0015](adr/0015-extension-contribution-points.md)). `auto`, the default, opens a plugin's screens only for a file that no built-in format claims and that matches the plugin's `format=` signature; a plugin id opens its screens for any file; `none` keeps F8 on the editor's own views. A plugin id that is not loaded makes F8 say so |
| `analysis.set-pixel-view` | `auto`, `none` or `<plugin>.<view>` | Choose when the pixel view of a loaded extension opens ([ADR 0015](adr/0015-extension-contribution-points.md)). `auto`, the default, opens a plugin's pixel view only for a file that no built-in format claims and that matches the plugin's `format=` signature; `<plugin>.<view>` opens it for any file; `none` keeps pixel views closed. A view whose plugin failed stays closed for the document |
| `analysis.select-bank` | `slot`, `bank` | Show a bank in a switchable slot of the extension's address map; refused when no map applies or the slot has no such bank |
| `analysis.open-address-map` | None | List the slots, banks and vectors of the extension's address map (Shift+F8 in Hex and Code while a map applies) |
| `analysis.set-endian` | Optional `Endian` | Override or restore inferred instruction endianness |
| `view.open-display-base` | None | Request the Base prompt in Hex or Code view |
| `view.set-display-base` | `DisplayBaseRequest` | Set a signed display offset or anchor the current address at a target |
| `analysis.set-raw-base` | `VirtualAddress` | Set the address of file byte zero and enable raw interpretation |
| `analysis.set-raw` | `bool` | Enable raw interpretation, or restore parsed mapping and clear the raw base |
| `analysis.find-references` | None | Start a reference scan for the current address |
| `analysis.reference-list` | Optional `scope` and `raw_pointers` | Open a page of typed references to the current address |
| `analysis.reference-page` | `backward: bool` | Request the previous or next available page |
| `navigate.reference-hit` | Zero-based `index` | Follow the source of a hit on the current page |
| `analysis.close-reference-list` | None | Close the results and cancel the scan |
| `analysis.next-reference` | None | Continue a reference query on the current document and profile |
| `analysis.toggle-reference-alignment` | None | Switch between instruction starts and every byte |
| `analysis.narrow-opcode-column` / `analysis.widen-opcode-column` | None | Change the native Decode view's opcode column by one displayed byte |
| `analysis.show-row` | None | Show the complete text of the current Decode row |
| `file.compare` | None | Compare the document with another file; Alt+D |
| `view.highlight-code` | None | Ask for a text and highlight it in every row of Decode; Alt+L |
| `analysis.toggle-import-names` | None | Show or hide names, comments and resolved ARM operands in native Decode |
| `analysis.toggle-ne-ordinals` | None | Load or show external NE ordinal names in native Decode view |
| `navigate.follow-branch` | One-based position in the JumpTable destination sequence | Decode again and follow that visible destination with its checked address and mode. A row that names only data, or a call whose destination the file does not tell, opens the data or the cell in Hex |
| `navigate.open-branch-slot` | One-based position in the JumpTable destination sequence | Open the complete file-backed pointer slot in Hex and retain the origin for return |
| `navigate.return-branch` | None | Restore a branch's origin or cycle through visited reference hits |
| `navigate.return` | None | Return from the latest eligible navigation in view mode |
| `navigate.code` | Signed `i32` row delta | Walk decoded rows forward, or retrace recent boundaries backward |
| `analysis.resynchronize` | None | Start decoding at the selected byte and clear cached movement boundaries |
| `view.set-mode` | `Hex`, `Text`, or `Code` | Select a view without changing bytes |
| `view.cycle-mode` | None | Cycle Text → Hex → Code → Text |
| `view.export-screen` | None | Request a text snapshot of the visible frame from the frontend |
| `navigate.show-addresses` | None | Show the file offset, the address, the RVA and the section of the byte at the cursor; Alt+A |
| `patch.review` | None | Review original/current ranges of pending changes without altering the transaction |
| `patch.export` | None | Request a reproducible patch export through a platform effect, independently of source saving |
| `tools.calculator` | None | Open the read-only 64-bit Calculator with wrapping/checked arithmetic and explicit `:le`/`:be` reads |
| `tools.strings` | None | Open the string collection interface in view mode |
| `navigate.string` | Index on the current checked page | Go to the precise file byte at the start of that string |
| `analysis.string-references` | Index on the current checked page | Start the reference scan for the selected file-backed string address |
| `file.save` | None | Return a native-save effect; require edit mode and write capability |
| `file.save-copy` | None | Request a new file with the current logical bytes from view or edit mode |

The native frontend owns help and input dialogs, key translation, current input
column, an incomplete hex digit, and display of search progress. Search requests,
continuation, cancellation, and hit navigation use the shared `Editor` API. Goto
uses `Editor::goto_display_expression`: hexadecimal default, optional `0x`, decimal suffix
`t`, and relative `+`/`-` apply to file positions. `50%` goes to that share of
the file, and `+10%` or `-10%` moves by a share of it from the cursor. The
percentage is a decimal whole number up to 100, the result is rounded down, and
`100%` is the last byte. `rva 1020` or
`rva:1020` is always an RVA of a PE or TE file. In PE, a single dot selects
a full VA or a checked RVA within the image. On a PE32 image based at 400000h
with a section at file offset 200h and RVA 1000h, `220`, `.1020`, and
`.401020` reach the same byte. `.20` reaches the headers. The explicit
section-relative form `..20` reaches file offset 220h from the current
section. It requires a uniquely backed source and destination below the
declared section alignment. The single-dot form can address backed raw
section padding. Use file positions for overlay bytes. Zero-fill memory
has no file target. The separate `navigate.virtual` command
uses load mappings. Explicit raw addressing uses absolute dotted values.

Alt+A shows all numbers of the byte at the cursor in one window: the file offset, the
address, the RVA of a PE or TE file, and the section with the place in it. A number that
does not exist has the reason in its place ([ADR-01](ux-deviations.md#adr-01)).

In Hex or Decode view, Alt+F1 (Global) toggles virtual addresses and file
offsets. The setting is shared with the Text title. Backspace through
the general position history uses the current setting. Explicit
numbered bookmarks and the Decode reference cycle recall their saved
address presentation. Dotted Goto keeps the same address semantics in
either display state.

<a id="operands-beside-file-offsets"></a>
Decode has file offsets after Alt+F1, with a Base and in Edit. An operand that
addresses data then shows the file offset of that data, and a branch shows the
file offset of its destination. When the file does not store the data, for
example in the zero-filled end of a section, the operand keeps its virtual
address with a leading dot: ``mov rax,[.1`40002300]``. A branch to such a place
has the dot too, ``jmp .00000001`40002300``. This is the same in all architectures
and in the rows of a plugin: beside file offsets a plain number is a file offset, and a
dot marks an address. An immediate number stays as it is, also when it has the value of
an address.

The rule covers raw code with an address of its own. There an address in front
of the file or behind its last byte has the dot. In a file with an [address
map](adr/0015-extension-contribution-points.md), such as a cartridge, the map tells the file
offset. In an LE or LX program the loader replaces some addresses, and the row
shows the place that the loader writes. Two kinds of rows keep their addresses
without a mark. An operand of 16-bit x86 code counts from a segment that the
row does not tell. A plugin whose architecture has addresses of less than 32
bits, such as `z80` or `mos6502`, has its own notation.
The [design entry](ux-deviations.md#dec-17) compares this with HIEW 8.63.

The shared `parse_virtual_address` parses full-width absolute values for
callers that already know the domain. It rejects relative expressions.
See the [PE Goto recording](evidence/native-pe-goto.cast).

In view mode, `$` copies the displayed address in Text and Hex and the current
instruction address in Code. The native editor uses the desktop clipboard when
available and shows the address when copying fails; the browser selects the
address in a dialog when clipboard access fails. Mapped addresses retain a
leading dot and 64-bit addresses use the split eight-digit form.
In assembly input, `$` is the current instruction address for that assembly
operation; it never reads the Calculator result or invokes address copy.
`$1` to `$8` are the [addresses of the bookmarks](#bookmarks-in-the-assembler).
These are later-version additions tracked in the
[post-8.63 inventory](post-8.63-inventory.md).

In Goto and Base, `$` enters the [last Calculator result](#calculator).

In Hex and Code view, Shift+F9 (OffTbl) lists complete little-endian pointers
at the cursor stride. Enter follows the selected value in the current view. A
value counts in the addresses that the view shows: those of the image, or of a
raw file with a base. An address of `pic.p16` counts words, and one of `pic.p18`
bytes, as in their programs. Where the view shows file offsets, the value is a
file offset.
Backspace goes to the source byte of the selected row. Escape keeps the
position from before the table opened.

In a PE image, and in any file with names, a row also says what the value
points to ([HDR-31](ux-deviations.md#hdr-31)). The last column gives the kind:

| Kind | Meaning |
| --- | --- |
| `name` | A name of the user or of an extension at the target |
| `export` | The export at the target |
| `import` | The row itself is the pointer slot of this import |
| `slot` | The target is the pointer slot of this import |
| `string` | A string of the PE string table, as `#ID "text"` |
| `text` | At least four printable characters and a zero at the target, as `"text"`, or `L"text"` for UTF-16LE |

`→` marks a text that is cut. `text` is a guess from the bytes; the other kinds
come from the file's tables or the document's names.

Shift+F10 (GoCurs) lists word and dword values, plus qword where available,
with separate Hex and Code destinations. On PE, an absolute destination
uses a checked VA or image-relative RVA in virtual display and a file
offset in file-offset display. Other files count as in OffTbl. In Hex view, Shift+F11 (Jump) adds
the selected unsigned byte, little- or big-endian word, or little- or
big-endian dword to the source file offset. Escape cancels a chooser.
The offset chooser shows Help on F1. Ctrl+G opens the same controls on
legacy terminals. Closing Help restores the same selected row. A click
selects a visible row. Double-click follows the selection in GoCurs and
Jump. In OffTbl, Enter follows the selected value and Backspace opens its
source offset. The close control cancels like Escape. Backspace after a
successful jump uses the general navigation history.

The [README key table](../README.md#current-controls) lists physical bindings.
The [native document inventory](reference/native-document-functions.md) records
the current slots, actions, and availability across Text, Hex, and Code.
The [command routes](reference/command-routes.md) connect keys to the native
ID catalog and the browser's Tools → Advanced commands. A browser action that
requires view mode or a completed selection explains the restriction before
Run. Local downloads require changes in the session.

In a [dialog](reference/native-dialog-functions.md), use Ctrl+G, select a row,
and press Space. The Mode and LineFeed choosers accept arrows and Enter,
including selection of the next item. Release Ctrl in Display Base or Shift or Ctrl
in Names before using Ctrl+G for This, Export, Colors, Bkmark, Recon or Attach. In device write recovery,
Ctrl+S retries the pending operation. The editor keeps these controls local.
Run [`hiewbie --key-report`](adr/0002-terminal-input.md#terminal-key-report)
to check negotiated input, including a rejected VT shortcut. The report
omits the unknown sequence and the contents of bracketed paste.

F9 browses in view and saves in edit mode.
F4 opens a chooser for Text, Hex, and Code, and Enter cycles all three views
while viewing.

In an attached Windows console that delivers standalone modifier events,
holding Shift, Ctrl, or Alt shows its function-key layer in the editor.
As in HIEW 8.63, a slot stays blank where its command never applies, such as
OpSize outside Decode or ReRead in edit, and a gray label marks a command that
needs something first, such as a block. Search and Goto show an empty bar while
a modifier is held, and so do the table chooser, its byte chart and the integer
editors. In Search, HIEW 8.63 draws slot 1 of the Ctrl layer, also with Shift
held, in the available color without a label; hiewbie does the same, and the
key does nothing. Releasing the key restores the regular bar. As in HIEW, holding Ctrl
and Alt together shows hiewbie's license panel (8,9 62×10 at 80×25) over any
state, including edit, a marked block, Search, Goto, Help, Files, History and
other windows, and blanks the footer. While both keys are held, keys go to the panel: F2 does
nothing, I hides the panel until the next key, and the state below does not
change. Releasing either key hides the panel. Shift held with them changes nothing.
In Text the panel comes with the [column ruler](#existing-text-workflow). The kitty keyboard protocol
reports the same transitions on Unix. A terminal that reports no key releases
cannot show a panel only while keys are held, so F1 → I opens the same panel
there and the next key closes it. F2 or I in that panel shows file information:
the current native path, file size, attributes, UTC modification time, access
state, and byte position, and then the type and the facts that
[`--identify`](#file-types-on-the-command-line) prints. They describe the bytes with the pending
edits. If the file was removed or replaced, the panel
reports the metadata error and keeps the editor on the same document. The movement keys scroll a long
list, and another key returns to Help. When the type takes longer, a window says so, and Esc there leaves only
the first rows.

F1 or Ctrl+/ opens the editor's Help. Legacy terminals may send the same
control byte for Ctrl+/, Ctrl+_, and Ctrl+7, and there that byte opens Help.
The Windows console and the kitty keyboard protocol report Ctrl+7 apart, and
there it plays macro slot 7. In Help, Tab opens the contextual
function-key index on the Shift layer. Left opens the plain keys. Right cycles through
Ctrl and Alt. Up and Down select a binding, and Enter runs it. Unavailable
bindings give their reason. The plain index, bar, and physical F-keys share
the same Text, Hex, and Decode view and edit bindings. The index also lists
Hem on terminals too narrow to display its slot. Press I from Help or the
index to see the installed hiewbie version and MIT license. Escape returns
to the previous screen. The index also works on terminals that omit
individual modifier transitions.

`D` in Help lists the differences from HIEW 8.63 that a user of HIEW notices, each with its reason
and the ID in the [register](ux-deviations.md), from which the list comes. Type words to search it.
Esc returns to Help.

If a terminal reports a held Shift separately, the editor also accepts bare
F1–F12 and their extended F13–F24 forms as that Shift layer's shortcuts.

Shift or Alt held with an arrow, Home, End, Page Up or Page Down changes nothing,
in the views and in fields and lists, and Ctrl+Shift works as Ctrl there. The
exceptions are Shift+Page Up and Shift+Page Down in Patches and the windows of
extensions.

Terminal.app on macOS sends Shift+F5 to Shift+F12 but nothing for Shift+F1 to
Shift+F4, and no Alt with a function key. Use F1 and Tab for these, or the alternative
chords, such as Ctrl+P for the screen export. iTerm2 and Kitty send all of them. macOS
can keep F11 for itself; Ctrl+N does the same.

On macOS, Cmd+Up and Cmd+Down use Ctrl+Home and Ctrl+End document navigation.
They go to the first or last file byte in Hex and Decode. In Text, Cmd+Down
shows the last full page. The terminal must pass the chords to hiewbie.
If it uses them to scroll terminal history, configure those shortcuts to send
Ctrl+Home and Ctrl+End to the app.

Terminal.app with its default profile does exactly that. It also reports no
modifier pressed on its own, so the bar does not switch layers while Shift,
Ctrl or Option is held; the chords themselves still work. Terminal.app does
not receive Ctrl+F5, which macOS uses to move focus to the toolbar, and its
default profile sends Option+F8 as Shift+F5. Run these commands from F1 Help,
or use a terminal with the Kitty keyboard protocol, such as iTerm2 or Kitty.

Above 80 columns, the function-key bar distributes its visible slots across
the terminal width. The 80-column layout retains the eight-column slots.
Click a labeled slot in the regular editor bar to run its key binding.

In Search, Area switches between File and Block. Starting a Block search
requires a completed mark. GoLast requires a match against the current
document bytes. In both editors, F5 GoLast restores the match and ignores
unsubmitted changes to the query, direction and area. A Ctrl+F7 Other
result leaves the last pattern hit available. Opening query history hides
the Search keys until that history closes. In Block Export, enter the
output filename directly. The Files slot is dim because that dialog cannot
open a destination picker.

In Hex and Decode byte overwrite, F3 restores the current source byte and advances.
Backspace restores the previous byte and preserves the active digit. At offset
zero it preserves the selection and any previewed high digit. At other offsets
it keeps a typed high digit, restores the previous source byte and moves to
its low digit in one undoable command. In Insert, Backspace cancels a previewed
first digit.
Restores participate in undo/redo history and use the transaction's source,
rebased after each save. After a structural edit, they follow the
original source offset of a surviving byte. An inserted byte gains a source
origin after save.

The [Windows reference observation](reference/hiew-8.63.md#insert-and-restore-a-byte-in-hex)
records immediate insertion in HIEW 8.63. Hiewbie reports a missing saved
source value on pending inserted bytes and retains the insertion for undo
or discard. F3 and Backspace can restore the newly saved value after F9.

### Undo of saved edits

With the setting [`save_edit_undo`](settings.md#saveeditundo) or
`--save-edit-undo on`, F3 reaches the values from before F9, also after a restart
([SAV-02](ux-deviations.md#sav-02)). It is off by default. In an edit F3 takes
the byte at the cursor one step back:

| The byte at the cursor | F3 |
| --- | --- |
| Changed and not saved | Gives it the value that the file has |
| Saved with another value | Gives it the value from before the last save that changed it, as a pending change |
| Never changed by a save | Leaves it |

For example, a byte was `74`, then `75` after one F9 and `EB` after another. F3 puts `75`
into the edit, the file keeps `EB` until F9, and Esc drops the change as usual. A save
of another place does not count as a change of this byte. A second F3 before F9 goes back to
`EB` and not to `74`. When `75` is saved, that is an edit too, and the next F3 leads to `EB`.

The command `edit.restore-first-value` puts the first value, `74`, into the edit. It has
no key: press F1 and `/`, and type `first value`. In the Unicode column F3 takes both
bytes of the character. Backspace still stops at the value in the file. Insertions and
deletions move the kept values with their neighbors. An inserted byte has no older
value.

The kept values count only while the file has the length and, at these places,
the bytes of the last save. After another program changed one of them, F3 stops at
the file, and the next F9 starts again. For each file hiewbie keeps up to 16 MiB of
previous values and 16 MiB of first values, each in up to 65,536 separate places. A larger
save goes through, and a red window says that the old bytes are gone. The records of all
files take up to 256 MiB, and the oldest ones are deleted first. The command
`file.forget-saved-edits` deletes the record of the open file after a question. A file that
is open for reading, a member of an archive, a device and the browser editor do not keep
older values.

### File types on the command line

`hiewbie --identify FILE...` says what each file is. An executable also gets a
list of facts:

```console
$ hiewbie --identify sample.exe notes.txt
sample.exe: PE32 executable for MS Windows 6.01 (console), Intel i386 Mono/.Net assembly, 2 sections
  Format           PE32
  Kind             program
  Machine          x86
  Bits             32
  Byte order       little-endian
  System           Windows console 6.1
  Entry            0x401000
  Image base       0x400000
  Sections         2
  New header       0x80
  Time stamp       2023-11-14 22:13:20 UTC
  Debug            PDB C:\\build\\sample.pdb
  Build ID         04030201-0605-0807-090A-0B0C0D0E0F10, age 3
  Imports          2
  Libraries        KERNEL32.dll
  .NET             runtime v4.0.30319, IL only, strong name
  Company          Beispiel & Söhne
  Product          Sample
  Description      Sample program
  File version     1.2.3.4 (release)
  Product version  5.6.7.8
  Original name    sample.exe
notes.txt: ASCII text, with CRLF line terminators
```

`--brief` leaves the facts out, so that every file has exactly one line.

The wording of the first line comes from the rules of the `file` program, version
5.48, which are part of hiewbie.
[ADR 0018](adr/0018-file-type-rules.md) lists the differences.

The facts come from the format readers of hiewbie, and a fact that a file does
not have is left out:

| Format | Facts besides format, kind, machine, bits, byte order, system and entry |
| --- | --- |
| DOS MZ | Stack, load module, header size in bytes, number of relocations, offset of a newer header |
| NE | Stack, number of segments, offset of the new header, libraries |
| LE, LX | Number of objects, offset of the new header, libraries |
| PE | Code entry, image base, number of sections, offset of the new header, time stamp, PDB path and DWARF, build ID, certificate table, number of imported functions, libraries, .NET header, version strings |
| TE | Code entry, image base, number of sections, PDB path, build ID |
| COFF object | Number of sections, time stamp, CodeView or DWARF |
| ELF | Code entry, numbers of sections and segments, linking, interpreter, DWARF, symbol table, build ID, Go build ID, libraries |
| Mach-O | Numbers of sections and segments, interpreter, DWARF, build ID (UUID), code signature, libraries. A universal file also gets a list of its slices, and the facts describe the first one |
| NetWare | Module name, description, version, libraries |

- `Code entry` is there when the entry point names a [function descriptor](#function-descriptors)
  that leads to code. It is the address in the descriptor.
- `Overlay` is the longest range at the end that no table of the image claims.
- Hexadecimal numbers start with `0x`; sizes and counts are decimal.
- A linker can store a hash where a PE file has its time stamp. The debug
  directory says so, and the hash is then shown instead of a date.
- Signatures are found but not verified.
- The first version resource counts, and in it the first language with a text.
- `Note` lines report damage. Of an executable that cannot be loaded, the facts
  that its header still holds are listed.

`--identify` must be the first option. Only `--json`, `--brief` and `--` may
follow it, and the rest are files. Files are opened for reading. A directory is reported as
`directory`; devices, pipes and other special files are refused. A file that
cannot be opened gets a line with the reason, the other files are still
described, and the exit status is 1.

The rules read at most 64 MiB of a file and stop at a work limit. The line then
ends with `(partial: ...)` and the reason.

The Files window shows the same for the selected file with Alt+F5, and the editor for the open file
in [file information](#implemented-commands). In the browser, choose **File** and then **File information**.

With `--json` the output is one object with `schema_version` 1 and `files`, an
array in the order of the arguments. Every entry has `path` and either `error` or
`type`. `size` is the length in bytes and is absent for a directory. `partial`
gives the reason when the answer is not complete.

For an executable, `executable` is an object with the same facts, such as
`"image_base": "0x400000"`. Counts are numbers, addresses are strings, a range is
an object with `offset` and `size`, and `slices`, `libraries` and `debug` are
arrays of strings. `notes` is an array with the reported damage. Both are absent
with `--brief`.

### Command catalog and replay

Use `hiewbie --commands --json` to inspect schema version 1. Entries give the
stable ID, a readable name, other words for the task, named argument types and
choices, and whether the editor or a frontend completes the operation. Some have
an example with its steps.

In the native editor, open F1 Help and press `/` to search the same commands. Type
what you want to do, such as `export block`, `entry point` or `xref`, or any part
of an ID. A row shows the name, the function key of the current view and the ID.
The best answer is first: an exact ID or name, then another word for the task, then a
name with the words, then words with the same meaning, then the descriptions. Save, write,
export and dump mean the same, and so do selection, block and range, so `save selection`,
`dump block` and `write range` find `export block`. Between equal answers a command
that works now comes first. One that does not work now is gray, and the lower border
of the list gives the reason. The rows under the list show the ID and the description of
the selected command. F2 `Steps` shows an example of the selected command
with its commands, keys and arguments, and what must be true before the first step.
It runs nothing, and Esc returns to the list ([H01-07](ux-deviations.md#h01-07)).

Use Up or Down to choose an entry, and press Enter. For commands with arguments, a prompt over the
list shows the schema and accepts a JSON object. F1 opens Help for the selected field.
Page Down recalls a previously accepted filter or the JSON for the selected
command. Enter recalls a value from history. A separate Enter opens the
argument form or runs the command. Escape closes the topmost panel and returns
to the previous draft and caret when applicable. Both fields accept single-line
paste, and the arguments are validated before dispatch. Commands that
resize or save a file use the usual native confirmation or save path. Running
`view.export-screen` from the catalog captures the document after the catalog
closes. Alt-P still captures the currently displayed frame, including a dialog.

Use `view.choose-mode`, `navigate.open-goto`, or `search.open` to open the
same native dialogs as F4, F5, and F7. Use `search.repeat` to repeat the
current pattern, `search.reverse-direction` to change direction, and
`search.different-byte` to find the next byte that differs from the cursor
byte. The `text.` entries cover wrapping, line delimiters, display tables,
encoding, and tab expansion. The catalog shows the same mode, edit-state,
read-only, and decoder restrictions as the corresponding function keys.
`edit.open-integer` and `edit.write-integer` require an active, writable Hex
edit session. Opening or canceling a numeric field leaves a pending Hex digit
in place. A rejected or unchanged integer write also preserves that digit.
A successful write that changes bytes clears it and adds one undo step.
The catalog also offers `analysis.find-references`, `analysis.next-reference`,
`edit.open-assembly`, and `edit.nop-instruction`. Restrictions depend on the
current view, edit transaction, decoder, and address. Continuing a reference
scan requires a current scan in Code view.

F1 Help shows the current labels and explains why a function key is unavailable
in the current view or selection. Select an available function row and press
Space to run it. Enter and Escape dismiss Help. Press Tab in Help to browse
plain or modifier function keys by layer and run them with Enter. The index
also links to the searchable catalog and restores the active key layer when
you return. Commands specific to an open dialog use that dialog's controls.
As in HIEW 8.63, Help in Search and Decode edit holds 15 rows, Hex edit 18 and
Files 27, as far as the screen allows; further rows scroll inside the frame.

Pass a JSON scenario to `hiewbie --replay-commands scenario.json input.bin`.
This example overwrites one logical byte and returns the first four bytes.

```json
{
  "schema_version": 1,
  "commands": [
    {"id": "view.set-mode", "arguments": {"mode": "hex"}},
    {"id": "edit.begin"},
    {"id": "navigate.goto", "arguments": {"offset": "0x1"}},
    {"id": "edit.write-byte", "arguments": {"byte": 254}}
  ],
  "inspect": {"offset": 0, "length": 4}
}
```

Replay reports the cursor, logical length, generation, edit state, and
optional bytes from the in-memory transaction. It leaves the source file
untouched. Any frontend command, including `file.save`, fails validation.
Use `"read_only": true` to exercise the editor's read-only checks. Supply
large integer command arguments as decimal strings or with a `0x` prefix
when the caller has limited integer precision. Optional arguments accept
JSON null or omission. The top-level inspection offset is a JSON integer.

One replay allows up to 512 KiB of input JSON, 256 commands, 4096 inspected
bytes, and 256 combined background steps. It reports an error if a limit
is exceeded. The browser Commands panel accepts named requests for its supported editor
operations and uses local controls for picker and download effects.

### One operation on several files

`hiewbie --batch FILE...` runs one operation on each file. It first plans all files
and prints what would change. `--output-dir DIR` or `--in-place` also writes the result:

```console
$ hiewbie --batch --find '74 ?? 48' --replace 'EB ?? 90' a.dll b.dll c.dll
a.dll: 2 changes
  00000401  74 -> EB
  00000403  48 -> 90
b.dll: no match
c.dll: no match
3 files: 1 to change, 2 without a match. Nothing was written. Use --output-dir DIR or --in-place to write
```

`--batch` must be the first option. Quote the patterns, because a shell gives `?` a meaning of
its own. A file can be a mask such as `*.dll`, and `--subfolders` before it also looks in
subfolders ([rules](#file-history-and-arguments)).

| Option | Effect |
| --- | --- |
| `--find HEX --replace HEX` | Replace every match. Both are a [list of bytes](#paste-bytes). `?` in the pattern matches any digit. `??` in the replacement keeps the byte, and both then need the same length. Otherwise the lengths can differ, and `""` deletes the match. Matches do not overlap |
| `--matches N` | Refuse a file that does not have exactly N matches |
| `--script SCRIPT` | Run the commands of a [replay](#command-catalog-and-replay) instead. A jump past the end of a file is an error here. A recording keeps its checks, so it only runs on files with the length and the bytes of the recorded one |
| `--output-dir DIR` | Write each changed file under its own name into DIR, which must exist. Files without a change are not copied. An existing file is never replaced |
| `--in-place` | Save each changed file like F9. Symbolic links, read-only files and files in use are refused |
| `--keep-going` | Write the other files when one of them fails |
| `--json` | Print the report below |

Nothing is written until every file is planned. If one of them fails, none is written, unless
`--keep-going` is given. A file without a match is not a failure. Before the write the file is opened
again. If it has changed since the plan, it is refused. Each file is replaced
as a whole or not at all, but the files are independent of each other: a failure or Ctrl+C in the
middle leaves the ones before it written. The report says which. There is no Undo afterward, so prefer
`--output-dir` when there is no other copy.

While a file takes time, one line on the terminal names it, `Writing 3 of 12: c.dll 40%`. It goes to the
error output, and only when that is a terminal. Ctrl+C stops at the next safe place. The report then
names the files that were written, the one that was canceled and the ones that did not start.

The same file under two names, also through a hard link or a symbolic link, is planned once, and
the second name fails. Two files with the same name cannot go into one output directory.

The limits for one file are 65,536 matches and 1 MiB of changed bytes. A replacement of another length also splits the
file into at most 4,096 pieces, which is about 2,000 matches. A file over a limit fails in the plan.

The exit status is 0 when every file was planned, written or had nothing to change, and 1 otherwise. With
`--json` the output is one object with `schema_version` 1, `writes` and `files`, an array in the
order of the arguments. It is also complete when the exit status is 1. Each entry has:

| Field | Meaning |
| --- | --- |
| `path` | The argument. A name that is not valid Unicode has replacement characters; use the place in the array |
| `status` | `planned`, `written`, `unchanged`, `unmatched`, `failed`, `canceled` or `not-started` |
| `error` | The reason of a failure. With `written`, the file has its new content, but a later step failed |
| `matches` | Number of matches of `--find` |
| `input`, `output` | `size` and `sha256` of the content before and after |
| `output_path` | The file that `--output-dir` writes |
| `change_count` | Number of changed ranges. Bytes that keep their value split a match |
| `changes` | `offset`, `removed`, `inserted` and the first 16 bytes of each side in `before` and `after`. At most 256 for one file and 65,536 in total |

The editor can also [search and replace in several files](#search), with a choice of single matches.

### Compare two files

Alt+D shows the open file and another one, one above the other. The upper half is the document
with its pending edits. The window asks for the other file and proposes the next one of the command
line, so `hiewbie old.bin new.bin` and then Alt+D, Enter compares them. Neither file changes.

Bytes with another value are red in both halves. Bytes that only one file has are marked. The title of each half has
the offset of its cursor.

| Key | Effect |
| --- | --- |
| Arrows, Page Up, Page Down, Home, End | Move in both files together |
| Tab | Puts the cursor into the other file |
| F7 `NextDf`, F6 `PrevDf` | Go to the next and the previous difference, and say how long it is. Esc stops a long search |
| F3 `Unlink`, `Link` | Moves only the file with the cursor, or both together again |
| F4 `Anchor` | Says that the bytes at both cursors belong together |
| F8 `Forget` | Forgets all anchors |
| F10 `Align` | Finds inserted and removed bytes and sets an anchor behind each place. Esc stops it |
| F5 `Goto` | Goes to an offset of the file with the cursor |
| F9 `Reread` | Reads both files again, for example after a build. The place and the anchors stay |
| F2 `Export` | Writes all differences to a new JSON file |
| Enter | Goes to this place in the editor. Alt+D comes back to the same comparison |
| Esc | Returns to the editor |

Without an anchor, the bytes at equal offsets are compared, and the title of the lower half says `by offset`. When one file
has more bytes in the middle, everything behind them differs, and a few inserted bytes can show as thousands. Then press F3, move each file to the same place behind the gap, and press F4. From
there on both go together, and the extra bytes stand alone in front of it. Several anchors are possible. An anchor that
crosses older ones replaces them, because a byte has only one partner.

F9 reads the upper file only without pending edits. Anchors that lie behind the new end of a file go away, and the
message counts them. The browser editor does not have the comparison.

F10 looks for blocks of the lower file in the upper one, lets each match grow as far as the bytes are equal, and keeps the
longest chain of matches that goes forward in both files. Then it counts:

```text
2 new anchors: 32 bytes inserted, 40 removed, 3 changed, 1 place not clear
```

Your own anchors stay, and the new ones fit between them. A block that the lower file has twice, such as a run of zeros or a
table of equal records, is no proof of a place and gets no anchor. Of two blocks that changed their places the longer
one keeps its partner, and the other one counts as removed and inserted. A place is not clear when both files have other bytes
of another length there. The smallest block is 16 bytes. It grows with a file of more than 8 MiB, so that the memory stays
below 64 MiB. In a large file, equal bytes that are shorter than two blocks between two changes count as changed.

`hiewbie --compare LEFT RIGHT` prints the differences without the editor. `--align` does the work of F10. `--anchor L:R` sets an anchor and can be used
several times:

```console
$ hiewbie --compare old.bin new.bin --anchor 200:240
old.bin -> new.bin
  00000010  00000010  changed         2  74 05 -> EB 05
  00000200  00000200  right-only     64  90 90 90 90 90 90 90 90 ...
2 differences: 2 bytes changed, 0 only left, 64 only right
```

With `--json`, and with F2 in the editor, the report is one object with `schema_version` 1:

| Field | Meaning |
| --- | --- |
| `left`, `right` | `path`, `length` and `sha256` of each file. The left one includes pending edits in the editor |
| `anchors` | Pairs of offsets, left and right |
| `complete` | False when there are more than 65,536 differences or 16 MiB of bytes on one side. The list then ends early |
| `differences` | In the order of the files. Each has `kind`, `left_offset`, `right_offset`, `length` and the bytes of both sides as hex digits in `left` and `right` |

`kind` is `changed`, `left-only` or `right-only`. An offset of a side without bytes is the place where they would stand.
The left file and a complete report give the right file. The report is no [patch](patch-format.md), because an alignment
by hand does not say how a change was meant.

### Semantic macros

Start or stop recording with Ctrl+Period. In terminals that intercept the chord,
use F1 then `.`. As in HIEW 8.63, the title shows `R` on red before the
search direction arrow while recording, and the slot digit on green while a
slot plays. Titles narrower than
63 columns show `RECORD` in the state field while recording. As in HIEW, a
recording can start and stop in a view and in an edit. A byte edit records the
completed byte, and the address prompt records the resolved navigation command.
Canceling a draft adds no command. A half-typed byte is written, with its old
low digit, before a recording starts or stops.

A movement key is recorded as a movement: rows, pages, the start or the end of
a row, or instructions. Playback repeats it from its own cursor. Goto, the ends
of the file and a click with the mouse are recorded with their offset. Other
keys record no offset: the integer editor writes at the cursor, and the way
from Text back to Hex or Decode is recorded as the change of the view.

What Page Up, Page Down, and in Decode also Up, Down, Home and End do depends on
the window. The recording holds the key and the number of rows that it moved. A
slot presses the key again in its window, so Page Down turns a page from
every row of the screen. `--macro`, `--replay-commands` and the browser start
where the recording did and move by the recorded rows. In Text, a row is a row
of the window that plays the recording; headless replay takes a window of 80
columns with the default settings.

A playback stops at the first command that fails, such as a movement in Text
whose next row cannot be read. No later command runs.

Completed block fills and transfers record their accepted arguments. Finish the
recording before saving the binary or switching files.

Accepting an assembler preview records the selected opcode bytes, reviewed span,
and explicit NOP padding choice as one `edit.replay-assembly` command. Playback
requires Code edit at the same file offset, virtual address, and little-endian
decode mode. It checks a SHA-256 digest of the entire reviewed span, including
bytes that a shorter encoding preserves. A mismatch leaves the failed step
unapplied. Apply decoding overrides before replay or record the commands that
select them. The resulting overwrite has one undo step.

Ctrl+Minus, or F1 then `-`, opens HIEW 8.63's list of nine macro slots, 0 to
8. Each row shows `*` when the slot has changes that are not stored, the slot
number, `L` for Loop and `S` for FailSr, the number of commands, the delay in
milliseconds and the name. A new recording replaces the commands of slot 0
and keeps its name and columns. Slot 0 starts with HIEW's 400 ms delay and
FailSr on; the other slots start with neither. When slot 0 has changes that
are not stored, Ctrl+Period asks before it records over them.

Up and Down select a slot; Home and Page Up select slot 0, End and Page Down
slot 8. Enter plays the selected slot and closes the list; an empty slot shows
`Macro N: not loaded`. In the editor, Ctrl+0 to Ctrl+8 play a slot; for an
empty one they show the same message, which the next key closes. As in HIEW
8.63, a slot plays at the cursor in the current mode and context, also in an
edit: the
recorded starting mode, offset and file sample are not applied or checked
([MAC-05](ux-deviations.md#mac-05)). While an inserted byte has only its first
digit, a slot does not play and the digit stays. Ctrl+7 plays slot 7 in the Windows console and with the kitty
keyboard protocol. Legacy terminals send Ctrl+7 and Ctrl+/ as the same control
byte, so there Ctrl+7 opens Help and Enter in the list plays slot 7. Ctrl+2,
Ctrl+3 and Ctrl+8 also arrive only from terminals that report modified digits. Ctrl+Period in the list starts or stops recording and keeps
the list open.

The footer follows HIEW. F2 From 0 copies slot 0 and its columns into the
selected slot. F4 Delay sets the pause between two commands; the first digit
replaces the current value. F5 Rename names the slot. F8 Unload empties the
slot; for a slot with changes it first asks whether to store them, and Y opens
Store. F9 Store writes the slot to a new file and F10 Load reads a file into
the slot; in both prompts F9 opens the file browser. After Store or Load the
Name column shows the file name. F11 and F12 trade the slot with its neighbor;
slot 0 never moves. With Alt held, or Alt and Shift, F1 switches Loop and F2
switches FailSr. As in HIEW, they work on a slot with a recording and on slot 0
also while it is empty, like F4 Delay; an empty slot 0 has nothing to store, so
leaving does not ask. F1 opens Help in HIEW's 13-row frame, and Up and
Down scroll the further rows.
F3 Apply plays the slot over the marked block, or from the cursor to the end of the file,
without its delay ([MAC-12](ux-deviations.md#mac-12)). For example, record a change of one row, Down
and Home, and F3 changes all rows below. The run ends at the end of the range, when the
macro does not move forward, and after 65,536 changes. A pass that fails, that Esc stops, or that would write
behind the range is taken back as a whole. The message line has the number of passes and
changes. One Ctrl+Z takes back the whole run, Ctrl+U lists the changes, and F9 saves them
together. In Hex the run shows a frame every 16 ms, and in Text and Decode after each command,
because their rows depend on the screen.
Loop plays the slot again from the current position until Esc or an error.
FailSr stops playback when a search in the recording finds nothing; without
it playback goes on with the next command. Reference scans are the only
searches a recording can hold today, because a byte search interrupts the
recording. Leaving hiewbie with slots that have changes asks
`Save macro #N "NAME" changes` about each one; Y opens Store, N leaves the
slot, and Esc keeps the session.

I shows the commands of the selected slot with their arguments; HIEW has no
such view. Use the arrow keys to select a step, U or D to move it, and X or
Delete to remove it. At least one step must remain. These operations change
the slot in memory and mark it. A name may use up to 128 UTF-8 bytes.
F1 or Ctrl+G opens Help in the list, the step list and the prompts. List and
step Help show which commands are available and why a command is disabled.
Move to a command with the arrow keys and press Space to run it. Enter or Esc
closes Help and keeps the slot, draft and selected step intact.

Store refuses to replace an existing file and leaves the source JSON intact.
Loading validates the schema, optional name and command arguments before it
replaces the slot. Stored files use the same schema as `--replay-commands`,
with an optional `playback` object for the delay, Loop and FailSr columns.
Files written before the slot list have no `playback` object; they load with
no delay, no Loop and no FailSr, which plays them as before. Headless replay
and the browser ignore the object and play the commands once without a delay.

A recording carries the starting mode, file offset, file length, and a SHA-256
sample of the first 64 bytes and up to 64 bytes around the starting offset.
It also carries an allowlisted setup sequence for an explicit universal image,
raw or DOS COM interpretation, raw base, architecture, CPU profile and ARM revision
overrides, instruction endian, display base, and file-offset presentation.
Playback resolves the complete sequence and checks the target before applying
any setup command. A marked block and the insert mode of a view belong to the
starting state too. A recording cannot start from a transient symbol-selected
decoder or DOS branch segment; return from that context first.

Some starts cannot be set up again: an edit, a block with only its first end
marked, and a decoder that needs a file from the user. The recording says so in
`slot_only`, and only a slot plays it. `--macro`, `--replay-commands` and the
browser refuse it and give the reason. The file that a decoder needs has no
command: when you give one while recording, no macro is stored. A slot refuses
to select such a decoder, or to start in it, until it has its file. A slot
checks neither the file nor its length.

Changes outside the sampled ranges may still match. Prior bookmarks,
navigation/search history, and open panels remain session state. A portable workflow must create any such
state before consuming it.

Portable recordings have no placeholders or implicit parameters: they store
the exact validated semantic arguments accepted by the editor. Adding reusable
parameters requires a future schema version. Macro invocation is not a semantic
command, so a recording cannot call itself or another recording.

Playback accepts 256 commands and caps script files at 512 KiB. Commands that
require a frontend effect, including writing the inspected file, fail script
validation. Escape cancels pending work. If playback fails or is canceled,
completed steps stay pending under the normal undo and discard rules. Use F9
explicitly to save pending edits. The headless driver never writes the binary.

Launch the native editor with `hiewbie --macro recording.json input.bin`.
The editor reads only the supplied script, plays it once without a delay and
then keeps it in slot 0. It opens the file, applies the
command-line interpretation and starting address, and loads the selected
configuration before playback. When present, the recording's initial mode and
offset take precedence over the startup mode and position. To reuse a
recording elsewhere, `--replay-offset OFFSET` (a file offset, hex or decimal
with suffix `t`) and `--replay-mode text|hex|decode` replace the recorded
offset and mode. They apply to `--macro` and to
`hiewbie --replay-commands SCRIPT FILE [--replay-offset OFFSET] [--replay-mode MODE]`.
The recorded file length and samples are still checked, and the recorded
interpretation setup still applies. The recording itself is the same for
every start. Both options are hiewbie additions
([MAC-05](ux-deviations.md#mac-05)). On a playback error
the terminal is restored and the process exits with an error without saving
any staged edits. Escape cancels playback and lets you inspect or discard the
completed steps in the editor.

In the browser, open the target in view mode and choose F1 → Play macro. Pick
the same JSON file and press Play. The browser checks every step against its
local capabilities before playback and keeps the source unchanged. F9 prepares
a separate patched download. Escape stops after the completed steps.

Portable recordings use hiewbie JSON. Loading a file with the observed
[legacy HIEW macro signature](reference/hiew-8.63.md#h24-macro-files)
reports a format error before playback. The measured legacy samples establish
only a signature, a few header fields, and two key records, which is not enough
to claim a safe legacy decoder.

Searches, checksum repair, and file import are intentionally not serialized
because their current accepted state contains a compiled query or an external
snapshot rather than a portable command argument. Attempting one marks the
active recording invalid with an operation-specific error. File save,
export, picker, and download actions remain explicit frontend effects and are
never serialized. Long block fills and transfers are semantic commands and use
the shared 256-step background budget during replay.

### Modification time on exit

A successful replacement save from Hex or Code returns to view and leaves
the file's new modification time visible to other tools. View Esc restores
the opening modification time of the current file visit. View F10 keeps
the current modification time. A clean or discarded edit visit does not
write timestamps. Set `RestoreMtime = Off` in `hiew8.ini` or the file
selected by `--ini` to keep the new modification time on Escape as well.
`RestoreMtime` defaults to `On`. Switching files ends the current visit
and keeps its saved modification time. Access time follows the filesystem. If revision
checks or write permissions prevent restoration, the editor reports the
failure and F10 can still quit. See the [F10 terminal recording](evidence/native-save-timestamp.cast).

The native title uses `FRO` for a fresh file view and `FRI` when insertion
is selected. The first edit uses `FWO`. Discard keeps that visit's `FWO`
while clearing edit mode and restoring the original bytes. In Hex and Decode,
Esc also restores the byte and viewport from the start of the edit, even
if you only moved the cursor. A verified save
sets `FUO`. Reopening starts a new visit at `FRO`. These tokens describe the
editor state and insertion preference. An explicit read-only session keeps
`FRO` when it refuses an edit. A file that allows in-memory editing but
prevents replacement has a separate save restriction and can use Save Copy As.
[Windows access-token replay](evidence/hiew-8.63-windows-access-tokens.json)

### Recovering unsaved edits

An edit that never reached the file is offered again, with its changes
([H05-04](ux-deviations.md#h05-04)). There are two kinds:

- A process that stopped before a save leaves a private draft. The question
  comes when the file is opened.
- A save that was interrupted or refused leaves its files beside the
  document. The file opens for reading, and the message line says
  `An earlier edit was not saved. F3 shows it`. The question comes with F3 or
  another command that changes bytes. After an F9 that could not finish, it
  comes at once and starts with the reason.

The window lists the changed rows in Hex: `was` is the file before the edit,
`now` is the file after it. The arrows, PgUp, PgDn, Home, End and the mouse
wheel scroll a longer list. No answer writes the edit to the file.

![A red window lists four changed places of program.exe, each with the old and the new bytes, and asks Yes, No or Cancel](assets/unfinished-edit.png)

| Key | Result |
| --- | --- |
| Y | Open the same changes in Hex edit. Ctrl+Z undoes all of them and Ctrl+Y brings them back. F9 saves. Esc discards. |
| N | Erase the earlier edit. After F3, a new edit of the unchanged file starts. |
| C, Esc | Do not edit. The earlier edit is kept. After a draft, this visit has no crash recovery. |
| F1 | Show the folder and the names of the files, and how to see them. |

![Help of the window: the folder, two file names, and how to see them in a terminal and in Finder](assets/unfinished-edit-help.png)

The answers count only while the complete question is visible. Keys queued
before it appeared cannot answer it. The question needs 54 columns and
usually 13 rows; a smaller screen asks for a larger one.

- If the save stopped while it wrote into the file, Y and N first put the old
  bytes back.
- If another program changed the file after the edit, there is no Y. N erases
  the edit. `hiewbie --recover-copy OUTPUT FILE` can write the edited file to
  a new name when the save had staged a complete copy.
- If the save reached the file and only its record is left, F3 removes the
  record and starts the edit.
- If the record cannot be read, N renames it to `.hiewbie-unreadable-*.json`.
  It can hold the only copy of the old bytes, so it is not deleted.
- An edit of more than 1 MiB is not opened here. The window shows the
  `--recover-copy` command.

With `--read-only` there is no question. The [journal setting](settings.md#pending-edits-on-disk)
controls whether the native editor keeps drafts. A damaged, busy or
mismatched draft is left alone, and a message says why.

The draft restores bytes and the boundaries of complete characters typed
at Hex EOF. The display table comes from the current visit. To resume with
Unicode OEM, press Esc at the offer, choose the table in view and return
to the file through History. Press Y at the new offer. Backspace in the
character column after the final appended word removes that word and
its alignment zero together.

### Size-changing edits

In Hex edit, Insert or Ctrl+B toggles the visible `INSERT` state. Insertion
stays byte-based even in the Unicode OEM character column. Typing inserts a
byte, Delete removes the byte at the cursor, and Ctrl+End reaches the
insertion position at EOF. In Hex and Decode overwrite, Right from the last
digit reaches EOF. A hexadecimal byte typed there appends one byte. The first digit
supplies a zero low digit, and editing that low digit is a separate undoable
change. In Hex, Tab keeps an appended byte and switches input columns at its
address. F9 preserves EOF in Hex and uses saved bytes as the next edit source.
In Hex and Code, Shift+F3 opens HIEW's one-line Insert prompt for a
hexadecimal count. It offers 1, and the first character replaces it. An
optional two-digit fill byte may follow the count; it defaults to `00`.
Shift+F2 asks `Delete block` for a fixed block, and F10 in edit mode asks
`Truncate file` at the cursor, both in HIEW's Yes or No window. Y stages one
undoable edit, N or Esc closes the question, and other keys keep it. None of
these windows has Help, as in HIEW. Esc cancels the prompt or discards staged
edits when back in edit mode. F9 saves all pending changes.

### XOR at the cursor

In native Hex or Decode edit, F8 opens **XOR string** the first time. The
window matches HIEW 8.63: a 70×5 frame with the caption centered, a 20-cell
ASCII field and a 60-cell Hex field. Enter an ASCII or Hex pattern of up to
20 bytes, using Tab to switch fields. F7 opens the assembler and appends the
assembled instruction to the draft. F1 is blank as in HIEW; Ctrl+G opens Help.
Enter in the pattern prompt remembers the pattern without changing the file.
Ctrl+F8 reopens an accepted pattern. Accepting an empty field clears it, and
Escape retains the previous pattern. In Edit Help, select Xor or XorSet and
press Space to run the same action.

Each later F8 XORs the bytes beginning at the cursor once and advances by the
pattern length. A marked block keeps its range. A pattern that would cross EOF
leaves the edit and cursor unchanged. Each application is one undoable
overwrite. F9 saves the edit and Escape discards it. The accepted pattern
remains available to other edits and files in the same terminal session.

### Recovery copy

When a file has multiple links, a symbolic-link entry, or read-only
permissions, the terminal shows the save restriction on open and when editing
starts. Alt+S opens Save Copy As from view or edit mode. Type a new path and press
Enter. The copy includes pending byte and length changes and leaves the source
transaction open. Escape cancels the prompt or the save before publication
starts. Open the resulting file
to work from its saved bytes. This is an additive hiewbie command.

F9 writes a new file beside the original and exchanges the two. In a file of
32 MiB or more it writes only the changed bytes into the file, as long as the
edit keeps the length and changes at most 4 MiB
([#1308](https://github.com/stokaro/hiewbie/issues/1308)). So the time of a save
does not depend on the size of the file. An edit that inserts or deletes bytes and a
file with a set-user-ID or set-group-ID bit still get a new file. So does a program that
is running on Linux or FreeBSD.

A file with several hard links is written in place at any size, so the change is under all
its names, and F3 says so in the message line. F9 refuses an edit of such a file that
changes the length or more than 4 MiB. A file of another user is written in place too. A save
keeps the rights, ACL, attributes, flags and the creation time of the file. The
[table](adr/0001-document-storage.md#in-place-saves-of-large-files) lists the exceptions.

F9 refuses some files, and the edits stay pending. Alt+S writes a copy of them. These
are Linux files with file capabilities or an IMA or EVM attribute, compressed files on
macOS, and on Windows a file that another program does not let anybody write, such as a
running program. The message line says `File in use` when such a file is opened and
edited. As soon as the other program ends, the line says `The file is free again. F9 saves
the edit.`, and F9 saves in the same session. When the program has changed its file, F9
refuses it as after any other change, and the edits stay pending.

On FreeBSD an ordinary account may be unable to see system extended
attributes. On Windows an account without audit access cannot check per-file
audit entries or their protection flag. When these checks are unavailable,
**F9 asks before replacing the file**, even on an ordinary file. The editor
cannot tell whether hidden entries exist. Choose Alt+S and a new name to
keep the original and its metadata. N or Esc keeps your edits pending. Y replaces
the original and may lose the hidden entries. A later save asks again.
See [H05-02](ux-deviations.md#h05-02) for the scope of this safeguard.

When atomic exchange is unavailable, the editor temporarily sets the
original aside and refuses to overwrite a competing file. The path can
briefly be missing. If F9 stops while the path is missing, opening the path
shows a Recovery window that names `.hiewbie-reserve-*/original`. Y moves
the original back and opens it; Esc, N or Ctrl+C leaves it and exits. See
[H05-01](ux-deviations.md#h05-01) and the
[recovery steps](adr/0001-document-storage.md#initial-policy-and-limits).

A path conflict can be recovered when the open source object still matches its
original fingerprint. The command refuses an existing output and an unverifiable
original. See the [storage ADR](adr/0001-document-storage.md#recovery-copy) for the
source checks and commit behavior.

While F9 shows "Recording" or "Syncing recovery checkpoint", Escape
cancels the save and keeps the edits. Alt+S can then write a copy. If the
process stops before publishing the checkpoint, reopen the unchanged file
to review the last [pending draft](#recovering-unsaved-edits), if available.
Changes beyond that draft are lost. Leftover
`.hiewbie-save-*` and `.hiewbie-checkpoint-*` files are not recovery records
and can be deleted when no save is running.

After an interrupted F9 save, F3 [offers the edit again](#recovering-unsaved-edits).
On the command line, `hiewbie --recovery FILE` verifies the recovery
record and reports what reached the source path. During staging, an early edit
checkpoint can reconstruct the intended output when its unchanged source
ranges are still available from the verified original revision. Once complete
staging is recorded, the copy is independent of the original source. Use
`hiewbie --recover-copy OUTPUT FILE` to publish an exact copy to a new path.
Use `hiewbie --clear-recovery FILE` to explicitly discard the verified record
and any still-staged data. The record stays usable when a restart gives the
disk another device number. See [interrupted replacement](adr/0001-document-storage.md#interrupted-replacement).

A save into a large file writes only the changed bytes. For such a save
`--recovery` lists the changed ranges, at most 64 of them, and says for each one
whether it has the original bytes, the new bytes, a part of both, or bytes of
another program. It compares only these ranges. The complete file counts as the
original only when its metadata did not change either. A range that another
program changed excludes a recovery copy, so the report offers only
`--clear-recovery` then.

If the save stopped while it wrote these bytes,
`--recovery` reports it and asks `Put the original bytes back into FILE? (Y/N)`.
Without a terminal, use `hiewbie --restore-original FILE`. That command also takes back
a save that had written all its bytes, as long as the record is there. The record has the old
and the new bytes, so `--recover-copy` can also write the finished version to a
new file. `--clear-recovery` refuses until the file has the original or all of
the new bytes.

If the save stopped after setting the original aside and before linking the
edit, `--recovery` reports that the path is empty and where the original is.
On a terminal it asks `Move it back to FILE? (Y/N)`. Without one, use
`hiewbie --restore-original FILE`. Opening the path from the command line,
from Files or from History (a row or the F4 path) shows the same offer in a
Recovery window ([H05-03](ux-deviations.md#h05-03)). Y moves the original back
and opens it. Esc, N or Ctrl+C leaves the files as they are. From the command
line the session then ends with a message that names the reservation. From
Files and History the list stays open with that message, and the current
document stays as it was. Files can list the path only while its listing
predates the interrupted save. The argument list, Tab, Ctrl+F11, Ctrl+F12 and
Alt+F10 report the same message without the window. A reservation that
recovery refuses gives the ordinary open error everywhere, as for any missing
file. Restore never replaces a file that has taken the path, and Clear refuses
while the path is empty. If the save stopped after the link, Clear also
removes the staging name and the reservation that the completed save would
have removed.

### Pending patch review and export

Ctrl+U or Alt+J opens the pending-patch list from view or edit mode. It displays
original/current offsets and lengths, before/after byte previews and the file
size delta. Arrows and paging select a range. Enter visits it; Ctrl+U returns
to the same list and prior viewport, including incomplete Hex input.

F3 takes the selected change back and leaves the others in the edit. Space marks a
change with `*`, and F3 then takes all marked ones back. This is one step of Undo, and Ctrl+Z
and Ctrl+Y work in the list too. For an insertion or a deletion the list says how far F3 moves the bytes
behind it. Bytes that were moved are two changes, one at the old place and one at the new
one, so mark both.

F4 asks for a patch file and puts its changes into the edit, after a comparison of the
original bytes ([rules](patch-format.md#apply-a-patch)). `hiewbie --apply-patch PATCH FILE [OUTPUT]`
does it without the editor. The editor needs a file without pending changes for it.

F5 opens the [patch groups](patch-format.md#patch-groups): pending changes with a name that
can be switched on and off, also in a later session.

F2 or E opens the output prompt. Enter exports, an existing destination requires
Y, and Esc cancels the prompt or in-progress operation. Source and target SHA-256
checks bind the versioned JSONL stream to precise bytes. The export never saves
the source; F9 from the editor is still required for that. See the
[patch format](patch-format.md) for offsets after structural changes, bounded
work, stale-state rejection, source/output policy, and the independent Python
reproduction command. This is an additive hiewbie workflow.

### PE checksum repair

Alt+K opens CheckSum from the editor. In the PE header overview, C opens the
same command. Help lists both access paths. The bundled HIEW PE Header Help
identifies general header editing and contains no dedicated checksum repair
binding. This is an additive hiewbie command.

Progress reports logical bytes scanned. Esc cancels the scan or closes the
preview. The preview shows the complete coverage, the exact four-byte file
range, the old and proposed values, and both byte sequences. F1 or Ctrl+G
opens Help from the completed review. Esc or Enter closes Help and returns
to the same preview. Enter in the preview stages one reversible overwrite
in a writable session. After the review closes, F9 saves the transaction
and Undo restores the previous field. A read-only session can preview.
An unchanged checksum preserves undo history.

`hiewbie --pe-checksum image.exe` prints the same preview without applying it.
The scan uses little-endian 16-bit words over the entire current logical
file, including overlays and certificate bytes. It treats the stored checksum
field as zero, pads an odd final byte with zero, folds carries into 16 bits,
and adds the file length to produce a 32-bit result. For files of 4 GiB or
larger, hiewbie scans all bytes and adds the low 32 bits of the length.
The Windows ImageHlp API takes a 32-bit input length. The extended hiewbie
rule for larger inputs establishes reproducibility within hiewbie.
[ImageHlp contract](https://learn.microsoft.com/en-us/windows/win32/api/imagehlp/nf-imagehlp-checksummappedfile),
[linker reference](https://github.com/llvm/llvm-project/blob/main/lld/COFF/Writer.cpp).

The calculator reads at most 64 KiB per step. A changed or replaced
logical document invalidates both pending work and completed reviews.
The checked field is reread before staging. Native file reads also
validate the opened source identity.

| Operation | Availability |
| --- | --- |
| PE32 and PE32+ checksum | Explicit preview and one four-byte staged overwrite |
| PE Authenticode and Mach-O code signing | Metadata and pending-edit impact advisory |
| Resource rebuild, relocation application, signature creation and validation | Unavailable |

Authenticode excludes the PE CheckSum field from its image hash. Ctrl+U
evaluates the pending ranges against the persisted signature declaration.
For Mach-O, checked contiguous CodeDirectory coverage and embedded signature
bytes inform that review. For a universal image, hiewbie reparses the persisted
container directory and reports every affected member independently of the
currently selected Decode member. Each outcome identifies the member,
architecture, global file span, and whether the edit reaches checked code,
the `LC_CODE_SIGNATURE` command, the embedded signature blob, only bytes
outside checked ranges, an unsigned member, or unavailable coverage. Changes
to the universal directory or member layout are reported separately because
they can change member mapping. Shift+PgUp/PgDn pages long outcome lists;
Shift+Home/End jumps to the first or last page. A modified or unavailable
directory remains unverified. Ordinary byte edits and F9 save use the existing
storage path. The review does not validate or create a cryptographic signature.

### Navigation return

Backspace in Text, Hex, or Code cycles through up to 256 saved positions.
Successful Goto, branch, and executable-metadata jumps remember their origins.
Byte Search and its repeat remember the hit, so the first Backspace after a
search can stay on that hit. Other remembers the origin of its one-off scan.
Alt+Backspace goes forward again, to the place that the last return left, and Backspace
then takes the same way back. A new jump ends the way forward, and arrow keys and paging do not. A terminal
that sends Alt+Backspace as Backspace has the command in the command index: F1, `/`, `forward`.
A return restores the cursor, view, decoder, executable interpretation, and
viewport. It keeps the current Base and Global display choices. A document
opened at an explicit offset, its entry point, or its end begins with empty
return history. Duplicate positions are coalesced. Ordinary movement and
failed or canceled jumps leave the cycle intact. Byte changes, saving or
replacing the document, and selecting a container member invalidate earlier
positions. Explicit changes to the architecture, CPU profile, ARM revision, instruction byte
order, raw mode, or raw base retire recorded branch, operand, and F6
reference positions. Goto and byte search retain their own return positions.
Numbered bookmarks and byte search continuation stay independent.

A successful F6 search from Hex also records the original Hex viewport.
After switching back to Hex, Backspace can restore that viewport. While in
Code, Backspace preserves the observed reference-hit cycle. The JumpTable
return key (default `0`) uses the Code branch and reference-hit history
directly. Reference hits expire when the byte revision changes. Opening a
string result keeps its Backspace return to the results list. Backspace
reverses newer Goto, byte-search, and branch jumps before reopening that
list. Reference continuation from the list keeps its local return target.

### Bits and fixed-width values

F1 in the integer editor chooser lists its navigation and direct number
choices. Closing Help returns to the same selection and pending Hex digit.

Use F4/F5/F6 in Hex or Decode edit to open the 8/16/32-bit editor, as in
HIEW 8.63. Alt+F3 and Alt+F4 open 32/64-bit value entry in Hex edit. Ctrl+T
reaches all five editors on terminals that intercept the function keys. As in
HIEW 8.63, each editor is an untitled one-line window. A bit editor shows the
bits in groups of eight, then `▌` and the value in hex. A value field holds 11
or 22 characters. The native bindings read and write little-endian values. The
shared integer command also accepts
explicit big-endian order for other clients.

In a bit editor, the highest-numbered bit is at the left. Move with Left/Right
or Home/End. F2 inverts the current bit. F3 restores its value at panel entry.
Both advance one bit and stop on the last bit. Backspace restores the previous
bit and moves there. Typing 0 or 1 sets the bit and advances within the field.
The value editor starts with the current bit pattern in hex. Typing replaces
the prefill and then overwrites individual digits. Accept bare hex, a `0x` prefix, or decimal
with the `t` suffix. A minus sign selects the signed range and writes the
two's-complement bit pattern. The [Windows observation](reference/hiew-8.63.md#bit-and-fixed-width-integer-entry)
covers high bits, bare hexadecimal, and a negative decimal value.

In a bit editor, F9, Enter, or Ctrl+S stages the complete field as one
undoable command. A value field has no function keys, as in HIEW; Enter or
Ctrl+S stages it. Press F9 from Hex edit to save the pending transaction. Esc
closes the field without applying it. F1 in a bit editor opens contextual Help
and closing it restores the active field and caret. Space on a selected Not,
Undo, or Update row runs its dialog action. An invalid value is reported on
the line above the function bar. In overwrite, the panel includes any typed
high digit. Acceptance
moves past the field in the same digit column, even for an unchanged value.
An unchanged field leaves a separate Insert draft in place. Failed reads,
invalid values and cancel preserve an incomplete Hex nibble. Explicit
`edit.write-integer` commands keep the cursor at its original position.
See the [field and caret replay](evidence/integer-edit-boundaries.md).

The browser editor uses the same fixed-width parsing and write commands. In Hex
edit the function bar opens the three bit fields. Alt+F3/F4 open the two value
fields, and Ctrl+T, Help, or Commands opens the chooser. The field shows its
exact inclusive file range and supports either byte order. Changing the order
reloads the logical value. Apply stages the draft. Esc restores the previous
editor state without applying the draft. The browser download remains a separate action.

### Decode assembler

In Decode, press F3 to enter edit mode, then Tab, F2, or Enter. The input is seeded
from the current instruction, in the text of its row. Two kinds of numbers
differ from the row, so that the assembler reads the value of the instruction:
an x86 constant that the processor extends with its sign is negative, as in
`and rsp,-010`, and the decimal shift counts of ARM code end with `t`, as in
`lsl #12t`.

To replace the instruction, start typing. The first printable character
replaces the whole line. Press [Del](ux-deviations.md#h20-08) first to
clear it. To change just part of the instruction, press Left, Right, Home
or End first. Del then removes one character at the caret. For example,
press End to append text, or Home and Del to remove the first character.
These shortcuts apply again when the next instruction appears.

Enter on the unchanged text always keeps the stored bytes
([H20-06](ux-deviations.md#h20-06), [H20-07](ux-deviations.md#h20-07)). F4
toggles CommandSelect. With CommandSelect off, Enter accepts the default encoding. With CommandSelect on,
Enter opens a list when multiple encodings are available. Move through the
list to inspect each candidate and press Enter to accept it. After acceptance
the editor advances by the bytes written and seeds the next instruction when
one is available. Esc closes the active panel. Returning from the assembly
input selects the selected byte's high digit.

An encoding longer than the current instruction overwrites the bytes after it, and
no byte moves. hiewbie first asks `Overwrite the next 4
bytes ?`. Y writes the instruction. N and Esc return to the input. HIEW 8.63
overwrites without a question. The profile field
[`confirm_longer_instruction`](settings.md#native-configuration-version-1) turns the question off
([H20-03](ux-deviations.md#h20-03)). An instruction that is longer than the rest of the
file adds the missing bytes, as in HIEW 8.63, and the row above the footer says
`The file grows by 2 bytes`. The question counts only bytes of the file, and one Undo
takes the instruction and the added bytes back. A device and a selected span take no
added bytes ([H20-04](ux-deviations.md#h20-04)).

<a id="numbers-in-the-assembler"></a>
A number in the input means what the same number means in the rows. Edit shows
file offsets, so a plain number in the place of an address is a file offset:
`jmp 230` jumps to the byte at 230h, and `mov rax,[240]` reads the data at
240h. The filled-in text has the numbers of the row. A leading dot makes the number
a virtual address, as in `jmp .140001030` and
``mov rax,[.1`40002300]``. A name and `$` are virtual addresses too. This
applies to the destination of a branch, to the address of a literal in ARM code
and to a memory operand without registers. Other numbers are constants: an
immediate, a displacement beside a register, and an operand with the segment
FS or GS.

<a id="bookmarks-in-the-assembler"></a>
`$1` to `$8` are the virtual addresses of the [screen bookmarks](#screen-bookmarks)
of the current view, the ones that the title shows. `call $1` calls the place of
the first bookmark, and `mov ecx,$2-$1` gives the distance between two. An empty
slot, a place without an address, a bookmark in another member of a universal
file, and a saved bookmark after an insertion that is not saved yet are refused
with the number of the bookmark. A symbol with such a name needs `@`, as in
`call @$1`. The assemblers of plugins do not know the bookmarks.

In DOS MZ x86-16 Decode, use the file offset shown in edit mode for a near
branch, or put a dot before a load-relative address. Inside the active
code segment the destination must stay in that segment. Elsewhere in the
stored program you can still assemble instructions. A near jump there
uses the full distance in bytes. For example, `jmp 1007A` at file offset
`10074h` encodes as `E9 03 00`. The editor checks that the distance fits
without wrapping. With a 64-byte header the same destination is `.1003A`
relative to the load module. Use `jmp .1003A` in either Edit or
`--assemble`. In the default DOS MZ view, `--assemble` also reads a plain
jump destination as a load-relative address. A far immediate such as
`callf 030D:0000` stores its segment and offset.

The marked bytes in Decode and Hex show where DOS will apply relocations.
Press Shift+F8 in Decode view to inspect a record before editing. You can
replace a relocated call or jump with another instruction. For example,
replacing `9A 04 00 01 00` with `nop` gives `90 04 00 01 00` with the
default padding setting. The relocation still applies to the last two
bytes. DOS will adjust that word even if you overwrite it with code.
Assembly keeps the table and load-module length intact and requires
complete relocation words.

An offset that has no address in the image is refused in a memory operand and in ARM
code, and the bytes do not change: `File offset 401030h has no address. Type .401030
for an address.` In x86 code, the destination of a branch with such a number counts from
the instruction, as in HIEW 8.63. In 16-bit x86 code, and in raw x86 code
without an address of its own, a memory operand is a plain number in the rows
and also in the input. When the loader of an LE or LX program replaces the
address of an operand, the input has the stored number with a dot, so
that it gives the same bytes. In 64-bit code the encoding relative
to RIP comes first, and the one with the whole address follows it in the list
of encodings. HIEW reads a plain number of a 32-bit memory operand as an address
([H20-05](ux-deviations.md#h20-05)).

A loaded extension with `contributes=assembler@1`, such as the
[AVR plugin](../plugins/avr/README.md), assembles for its own decoder in the same
field. Its manual has the syntax. The field has the text of the row without its
comment, and a red window shows the reason when the plugin refuses the text. The
editor has the decoder of the plugin read each encoding back before it offers it.
A plain destination of a jump, call or branch means the same as for the built-in
assemblers above, a file offset in Edit. Over a relocation of an object file
every destination is refused, a marked address too, because the plugin does not
know the relocation.
Instruction search does not use the assembler of an extension
([assembler point](adr/0015-extension-contribution-points.md#assembler)).

The assembler, Alt+F2 and the instruction search also work in the code sections
of an ELF or COFF object file, where file offsets are the addresses. The
alignment of ARM and AArch64 instructions counts from the start of the section.
A linker adds the address of a symbol to the bytes of a relocated branch, so a
branch over such bytes gets the distance that leads to the typed address after
linking. When no distance does, the assembler refuses the branch with a reason,
for example `The linker sets the target of this branch: print`. That is so for a
call of another file and for a table that holds the whole distance, as in ELF
files for x86-64. An unchanged target stays possible, as when `call` becomes
`jmp`. The relocation stays in the file. An instruction other than a branch over
the same bytes is written as it is, and the linker changes it later.

In x86 input, `mov eax,"sign"` writes `B8 6E 67 69 73`. Use single quotes
to keep the earlier hiewbie byte order `B8 73 69 67 6E`. SAL and SHL also
have distinct encodings. In 16-bit mode the assembler accepts VEX input
while the listing retains legacy instruction boundaries. Check the
[mode table](evidence/x86-8.63-family-matrix.md) and preview the exact span.

**Moving from HIEW 8.63 on Windows x64.** In the [32-bit F4 comparison](evidence/x86-8.63-family-matrix.md#selection),
hiewbie puts the default short ADD and SAL first. Use Down once to keep a
five-byte `add eax,1` or three-byte `sal eax,1`. In 16-bit VEX input,
`vaddps xmm1,xmm2,[eax]` needs five bytes in hiewbie. The extra 67h
preserves the requested address width. Review the [prefix example](evidence/x86-8.63-family-matrix.md#vex)
before replacing a four-byte span.

In the Decode overwrite grid, Up and Down select the start of the adjacent
decoded row and retain the high or low digit. At the top or bottom of the
screen the native editor scrolls by one row. The edit stays open, including
any changes outside the visible rows. Left and Right still move by digit.
Crossing a row boundary keeps the whole instruction visible. In native
edit, [Page Down and Page Up](ux-deviations.md#dec-41) use the current
instruction lengths and keep the active digit. Page Down selects the first
instruction of the next page, or the final instruction on the last page.
Page Up selects the last instruction of the preceding page, or the first
instruction when already on the first page. Home and End leave the edit
position in place. F3 restores
the selected source byte and advances one byte, keeping the active digit.

Ctrl+P opens an explicit before-and-after preview from the input or the
selected candidate. It shows the ISA, actual address, and file-backed byte span.
W expands the span to the selected encoding length, and + and - adjust it
in units of one x86 byte, one Thumb halfword, or one ARM or A64 word. P
toggles NOP padding. Left and Right
scroll the byte comparison when needed. Enter applies the reviewed bytes in
one undoable overwrite. The preview already names the overwritten bytes, so
Enter asks nothing more. By default a shorter encoding preserves the
remaining bytes. F9 saves after closing the input. Ctrl+Z/Y undo and redo the
complete overwrite. Alt+F2 in Code edit fills the current instruction with NOPs
when there is no block and keeps the selected byte. If a staged overwrite
makes the executable header unrecognizable, Code keeps the opened decoder
while offsets remain stable. Save and discard inspect the resulting bytes
again. F2 in view opens block export.

The [x86 grammar](x86-text-assembly.md), [ARM and Thumb grammar](arm-text-assembly.md)
and [AArch64 grammar](aarch64-text-assembly.md) list the supported ISA and
instruction forms. The terminal and browser share
`Editor::preview_assembly_patch` and `Editor::apply_assembly_patch`. In the
[browser editor](../web/README.md), Tab, Enter, and F2 open the same seeded
input in Decode edit mode. Enter writes the default encoding, asks before it
overwrites the next bytes, and opens the next instruction. **Preview** shows
the encodings, the span and the padding. Digits edit the bytes of a row, as in
the terminal. The question and the preview are hiewbie controls.
See the [terminal recording](evidence/native-assembly.cast).

Use `hiewbie --assemble "adrp x0, 140004234" --entry image.elf` to print
the candidate bytes without entering edit mode. The normal `--offset`,
`--entry`, raw base, architecture, endianness, and slice options select the
same checked address and profile as the editor. Output contains one candidate
per line, in the same order as the assembler dialog. The command leaves the
file untouched.

The [consolidated acceptance trace](evidence/code-assembly-search-acceptance.md)
maps the native, headless, browser, Unix PTY, and Windows ConPTY assembly and
patch scenarios to their exact regression owners and remaining boundaries.

### Text Goto

F5 in Text opens the requested row with preceding context. A request on a line
ending uses the following row. The displayed file position is the first row of
the resulting page, which also becomes the position when switching to Hex or
Decode. Backspace restores the previous Text position and horizontal scroll.

When a distant Text position needs an earlier decoder checkpoint, the native
and browser editors show indexing progress. Escape opens Hex at the requested
byte. Returning to Text can resume using the completed checkpoints.

Entering Text from Hex or Decode, or opening with a numeric `/Ot=` offset,
starts at the physical line when its beginning is within the backward scan
limit. The limit is the visible Text width in bytes with wrapping on and 512
bytes with wrapping off. Switching directly to Hex or Decode restores the exact
entry byte and the saved viewport for that byte, when available. Moving or
scrolling in Text, changing Wrap, using Goto, or finding a Search hit clears
that return position.

### Display base

Press Ctrl+F5 in Hex or Decode to open the eight Base presets. Ctrl+X is
the terminal fallback. Use Up and Down to choose a preset and Enter to apply
it. Type a signed hexadecimal displacement or use the decimal suffix `t` to
replace the selected preset. Enter applies the replacement and advances the
next selection. Escape discards the draft and keeps the list open. Escape
again closes the list and keeps the active displacement. The `[x]` control
follows the same two steps. Click or scroll to select a preset, and double-click
to apply it. Finish or cancel an open draft before using the pointer to select
another preset.

For example, `100` shows file offset zero at display address 0100h. Use
`*95` to show the current position at address 95h. F5 This, Ctrl+F5, and
Ctrl+X inside Base anchor the current position at zero and store the resolved
displacement. A saved anchor can be recalled at another cursor position.
The preset list and its active input show F1 Help. Hold Ctrl in either state
to show F5 This for that layer. F1 or legacy Ctrl+G opens the same Help, and
Space on its first row runs This. Closing Help with Escape restores the
selected preset, its draft and caret, and any validation message.
Enter `0` to clear the active displacement.

With a nonzero Base, the title uses a signed address and Hex and Decode row
labels show the displaced physical file offsets. The Text title uses the same
coordinate for its file position. Decode applies the displacement to displayed
direct branch targets and data operands with known file offsets. Labels beyond
the 64-bit display range show `!?` instead of wrapping.

On interpreted images, applying any Base preset selects file-offset display.
Alt+F1 switches to virtual addresses and temporarily hides the displacement.
Switching back to file offsets uses the same saved Base. Applying zero clears
the displacement and shows ordinary file offsets.

F5 Goto applies a saved Base to unsigned input even when virtual addresses hide
it. With Base `100`, Goto `106` selects file offset `6`. Dotted and segmented
Goto keep their mapping rules, and `+` or `-` still moves relative to the
cursor. A percentage is a share of the file with any Base: `50%` of a file of
10007 bytes selects file offset 138Bh, which Base `1000` shows as 238Bh
([H01-04](ux-deviations.md#h01-04)). Bookmarks, branch following, the decoder,
and explicit raw-file commands retain their underlying addresses. The
displacement lasts for the open document, including view changes and saves.
Each newly opened document starts with zero and an empty set of presets.

<a id="goto-name"></a>
Goto also accepts a name: one that the user gave, one from an extension, an
export, another symbol or an import, in this order. Every name of an address
works, also one that Decode does not show. A name whose byte was deleted, or
that is stale for another reason, leads nowhere, and a name of the file with
the same text comes in its place. During an edit a name leads to the byte that
it was given to, also after bytes were inserted before it. The name must be complete, and upper and lower case differ.
Input that can be an address is an address. Put a name such as `Add` in double
quotes to keep it a name: `"Add"`. A `$` enters the
[last Calculator result](#calculator) only while the entry has nothing but
characters of an address. In `_OBJC_CLASS_$_Foo` it is a part of the name, and a
name that starts like an address needs the quotes: `"$LN3"`. A name can have up to
4,096 bytes in any script, typed or pasted. The first name in a large file takes
longer, because hiewbie reads the symbol tables then. The window `Inspecting symbol
metadata` shows it, and Esc stops the read and leaves the field open. In Decode the
named instruction becomes the first row.

An entry that leads nowhere opens HIEW's red window: `Jump out of file` for an
offset, and `Offset is out of file` with the reason for an address. Any key closes
it. The field stays open with the entry, so that you can correct it, and Esc then
leaves Goto ([H01-06](ux-deviations.md#h01-06)). A pair such as `1:2` is an address
only in a DOS or NE file, and `10.20` is never one. Both answer `This is not an
address`. In a file without addresses a dotted number is a file offset. An empty field
goes to the start of the file, and `+` or `-` alone keeps the position.

<a id="file-text"></a>
Names and other strings from the opened file show all their bytes. Printable
UTF-8 stays as it is, a backslash is doubled, and each byte of anything else is
written as `\x80`. Invisible characters, such as a zero-width space, are not
printable. Strings and names of PE resources are UTF-16, so such a character
shows its two bytes in the order of the file. Goto and the filters take a name in this form. The
[design entry](ux-deviations.md#dec-17) compares this with HIEW 8.63.

For a headerless COM file, select x86-16 through Ctrl+A and enter
`100` in Base to display file offset zero at 0100h. The registered HIEW
test treated the `.com` extension as ordinary raw input and kept its
current architecture when applying Base.
[Windows observations](evidence/hiew-8.63-windows-com.json)

Use the hiewbie extension `--dos-com` or the named command
`analysis.set-dos-com` with `{"enabled":true}` for a checked program mapping.
In this interpretation Decode defaults to x86-16 and Entry opens
0000:0100. F8 opens the COM window in the frame of the MZ window
([COM-01](ux-deviations.md#com-01)). It shows the program size, the bytes
mapped up to the end of the segment and those past it, the first and last
address and CS:IP relative to the program segment prefix, and the entry file
offset. F5 Entry goes to file offset 0. Goto `0000:0104` or `.104` selects file byte 4 when present.
The PSP, other segments and addresses beyond the stored program are
unavailable. Plain physical Goto remains available for the entire file.
Use `{"enabled":false}` with the same command to restore format detection.
The file extension alone leaves the file under the normal detection rules.

[Terminal recording](evidence/native-display-base.cast)

### String collection

Press Alt+F6 or Ctrl+W while viewing a file. The native default is `A01`,
which collects ASCII and UTF-16LE at both absolute byte alignments. Text
continues to inherit its configured profile and any recognized Unicode
encoding when automatic detection selects one. Collection scans the whole
file or a completed marked block, with a default minimum of four. The HIEW
types count a complete NUL in the scan scope toward that minimum.
The list gives the file offset, encoded byte length, encoding, and preview.
F2 toggles the offsets and F4 rereads the collection. F6 cycles the HIEW
types `A01`, `A--`, `-0-`, `--1`, and `-01`. Shift+F6 opens the Type
chooser with ASCII, CP437, CP866, UTF-8, UTF-16LE, UTF-16BE, and any inherited
Text profile. For an explicit encoding, F6 also opens this chooser.
A Text profile selected through F8 → F2 can be inherited, including UTF-32,
legacy single-byte, CJK, and ISO-2022-JP codecs. The browser picker exposes
the same HIEW masks and explicit encodings. Native collection and explicit UTF-8 export
reconstruct the selected range's source state. An incomplete initial
character is excluded from Strings and rejected by export.
In that dialog, S selects file, completed block, or
the selected executable image and P switches between printable and
alphanumeric characters. Enter applies the settings and Esc restores the list.
The shared core also accepts an explicit half-open file range.

F9 sets a case-sensitive wildcard filter using `*` and `?` against the first
1,000 decoded characters, and + and - adjust the minimum length. The scan reads
at most 64 KiB per step. The list retains at most 512 hits and a preview of
160 characters for each hit. Long runs retain their full byte span. Page Down
at the end of a full page collects the next page and Page Up from its first
row rereads a preceding page. Up to 32 prior checkpoints are retained. F4 starts
again at the original scope if an older page has been dropped.

F10 Store prompts for a destination and writes all matching rows from the
captured collection, regardless of the visible page or the F2 offset display.
The HIEW types write OEM 437 with physical offsets, CRLF line endings, and
a `07h` marker after a NUL-terminated run when it fits in the 1,024-byte row
payload. Unlike HIEW 8.63, Store never inserts an extra marker at a
64 KiB boundary inside a string or before its first byte. Explicit
encodings write their collected text in UTF-8. Existing
outputs require Y in the question. N or Esc returns to the path, and Esc there
restores the list.
The first path is empty. After a successful Store, F10 suggests the last
published destination. Start typing to replace the suggestion, or move the
caret to edit it. A failed or canceled write keeps the previous default.

Enter follows the file bytes from Text or Hex. In Decode, Enter starts the
reference scan within the current image or raw file, using the selected
string's checked address. The scan inherits the existing raw and mapped
reference rules. G always goes to the data bytes and R explicitly searches
references. F5 opens Goto for an arbitrary checked address. It uses the same
raw, mapped, and Base rules as document Goto, and `$` enters the last
Calculator result there too. A failed address
keeps the prompt and list open. The field starts empty so a raw string offset
cannot be mistaken for a mapped or Base-adjusted address; Enter on the list
already follows the selected string. Esc closes only the prompt. After a successful
goto, Backspace returns to the list with its previous selection and
restores the viewport. Escape cancels an active collection without moving.
Changing the Text encoding retires the previous collection. Backspace reports
that a saved return to those results is stale. Use Alt+F6 to collect under the
new encoding.

**Moving from HIEW 8.63 on Windows x64.** After following a filtered hit,
Backspace returns to the selected list row so you can continue reading
the results. Store keeps a string intact across a 64 KiB boundary.
When comparing exports, allow for the extra 07h in 8.63 at that boundary.
See the [paired list and export examples](evidence/strings-boundaries.md).

The native Strings list also accepts mouse input. Click a rendered result to
select it, use the wheel to move the highlight, or double-click the same cell
to run Enter's existing navigation or reference search. The Type chooser uses
the same gestures: a single click stages an encoding and a double-click applies
it. Its close control cancels the draft. The list and Filter close controls use
Escape's cancellation path. Nested Help owns its pointer input, and filter
history blocks clicks on the covered Filter dialog. Resize, reread, and changes
of pane discard unfinished clicks. These are hiewbie interactions; original
Strings mouse behavior has not been measured. The [mouse replay](evidence/native-strings-mouse.cast)
checks native input, modal cancellation, and exact source-byte navigation.

Explicit UTF-16LE and UTF-16BE entries pair code units from the first byte of
the scope. An inherited UTF-16 profile uses its even or odd absolute file
alignment and its display code page when set. An inherited XLT uses its
display map and console glyphs. Filters match the projected text. Malformed
or incomplete sequences and control characters delimit runs.
The printable policy also excludes bidirectional and invisible format
characters that could affect terminal layout. Alphanumeric mode accepts
letters and digits. The complete span and display length remain independent
for combining and wide characters. The default key behavior is documented
by HIEW. The encoding and scope options extend it. Original list geometry,
Store, and the broader reference index remain open. See the
[terminal recording](evidence/native-strings.cast).

### Mouse navigation

In the native editor, a left click selects a displayed byte in Text or Hex.
In Decode, clicking an opcode byte selects that byte. Clicking the instruction
text selects its start. The wheel moves through rows using the current view's
navigation, or moves a page when it is over the scroll bar. In Hex and Text
view, the track uses a whole-byte step based on file size and terminal height.
Hex centers the target byte. Text places its surrounding lines as Goto does.
The arrows move between pages, and the outer markers go to the start or end.
Decode retains byte-precise jumps between the first and last byte on its
shaded track. Backspace or a middle click restores the previous view and
position.
While editing, clicks in the Hex or ASCII column choose the entry column.
Selecting the low Hex digit of an existing byte allows changing just
that digit in overwrite mode. Clicks in unused cells and clicks behind an open
dialog leave the document and editor focus unchanged.
Exact Text clicks are a Hiewbie-specific addition: the measured HIEW 8.63 Text
click was inert. Opcode-byte and instruction-start clicks match the measured
Decode behavior.

In the F4 mode chooser, click a row or use the wheel to move the highlight.
Two complete clicks on the same cell select the mode, just like Enter. In
contextual Help, clicking a row or using the wheel moves the highlight. Click
the title's `[x]` to cancel the chooser or dismiss Help. Dismissing Help over
an input restores the active field and caret. The close controls on Insert,
Resize, bit, and typed-value forms dispatch the same Escape cancellation and
preserve the underlying edit transaction.

Mouse capture is enabled by default. Set `Mouse = Off` in `hiew8.ini` or the
file selected with `--ini` to keep the terminal's own mouse selection as its
default. Some terminal emulators offer a selection override while applications
capture mouse input. Consult the emulator's selection binding.
Unix sessions request xterm button-event tracking (1002) with SGR coordinates
(1006), so terminals can report held-button motion as well as clicks. Both
modes are released or restored through the terminal guard.

In Hex and Decode view, two complete left clicks on the same visible byte or
instruction invoke `*`. HIEW 8.63 recognized the Decode gesture only over an
opcode cell; accepting instruction text as its instruction start is a
Hiewbie-specific extension. Double-click to start tracking at the current byte,
double-click at the other end to fix the inclusive block, then double-click to
clear it. The cursor still follows single clicks while tracking. A single
left-button drag between two rendered targets is the additive direct gesture
for fixing the same inclusive range. Leaving the viewport or resizing before
release cancels the gesture. Ctrl+left-drag shifts the Hex or Text viewport:
Hiewbie maps horizontal motion to the existing column shift and vertical motion
to the existing bounded row navigation without first retargeting the cursor.
The measured HIEW runtime shifted one rendered row for a vertical motion and
selected the press target before that shift; its single measured horizontal
motion did not shift the viewport. Ctrl-drag is unavailable during editing.

Function-bar commands run only after button release over the same rendered
slot. Dragging, a key press, a modal overlay, or a resize retires the press, so
an old coordinate cannot save, discard, or quit. All pointer actions continue
to resolve through the keyboard command path.

The generated-fixture [HIEW 8.63 mouse observation](evidence/hiew-8.63-windows-mouse.json)
records the reference events, exact offsets, additive Hiewbie interactions, and
the synthetic-input limit of the `Mouse = Off` capture.

The browser editor carries a checked file offset and input column on each
rendered byte cell. A click selects that exact byte, a drag fixes an inclusive
Hex or Decode block, the wheel uses bounded row navigation, and a wheel-button
click dispatches navigation return. In Hex edit, the high, low, and ASCII cells
select their corresponding input position. Separators, padding, stale frames,
and the covered viewport under a dialog do nothing. These browser gestures use
the same semantic commands and remain supplementary to the keyboard.

### File browser

Start without a filename or press F9 in a file view. The browser starts in
the working directory. Use arrows, Page Up, Page Down, Home, and End to
select a row. Enter on a directory lists it. Enter on a different file opens it in
Text at offset zero unless Ctrl+F9 keeps the state. Enter on `..` returns to its parent and highlights the
previous directory. Esc returns to the current document and retains the
browser's directory, selection, sort, and mask for the next F9.
The border caption centers the directory name. A name too long for the
window shows its end, with one border cell left on each side.

Windows Files shows the actual read-only, archive, system, and hidden flags in
the four-cell Attr column. Unix Files shows file type and permission bits,
including special mode bits, in a Mode column. A symbolic link to a listed
file or directory displays its own mode and follows the target on Enter.

The wide Files layout prefixes directories with `/` on Unix or `\` on
Windows. When the list contains a subdirectory, a plain file leaves one
space before its name. The other prefixes follow the
[Midnight Commander type column](https://source.midnight-commander.org/man/mc.html).
They are `*` for executable files, `@` for symbolic links, `~` for links to
directories, `!` for broken links, `=` for sockets, `|` for pipes, `-` for
character devices, and `+` for block devices. Unix checks the execute bits.
Windows marks EXE, COM, BAT and CMD files. Broken links and special files
can be seen in Files. Enter opens regular files and directories.
The Files time columns round odd seconds upward and display two-second DOS
units. Windows uses the host's local time zone at the rounded instant. Other
hosts use UTC. The file information panel reports its modification time in
UTC with whole-second precision.

F2 toggles hidden entries. F3 through F7 select name, extension,
modification time, size, or filesystem listing order. In sorted views
directories precede files. Name and extension sort by uppercase keys, time
starts newest first, and size starts smallest first. The final dot introduces
the extension even when it begins the name. F8 reverses the active sort, and
selecting another sort keeps its direction. F7 keeps filesystem order.
F8 in filesystem order changes the direction of the next sorted view.
Equal keys are ordered by name. Alt+F4 reloads from the beginning.
Files keeps four columns on each side of its frame. If a file or directory
name is too long, `►` replaces the separator before the size column.
Selection, masks and Enter still use the full name.

F10 edits a single filename mask while keeping directories available.
`?` matches one character and `*` matches any number of characters.
`{ABC}` matches one member of a set, `{A-C}` matches one member of a
range, and `{!ABC}` matches one character outside the set. A leading
`!` excludes files matching the rest of the mask. A malformed set
matches no filename before that leading exclusion is applied.
`*` matches zero or more characters, `?` matches one Unicode scalar, and
ASCII letters match without regard to case. The match covers the full name.
A dot is literal, so `*.*` matches only names containing a dot. Commas,
semicolons, and spaces are literal. Opening a match uses its original native
path. Files, History, the argument list, and editor titles show undecodable
native bytes or UTF-16 units with visible hexadecimal escapes. On Unix they
also escape literal backslashes to keep those labels distinct.
F1 and Ctrl+G open the same contextual Help in Files, History, Search, and
Strings, including their active filename mask, alternate path, search
assembler, filter, and Store fields. The same shortcut works in Calculator,
CodePg, integer editing, assembly, block prompts, Save Copy As, and screen
export when their context offers Help. Use the arrows and Space to run a listed
action. For example, Files Help offers Filter and ReRead when F10 or Alt+F4
is intercepted, and Strings Help offers Filter and Store. Unavailable rows
show their reason. Enter or Esc closes Help and restores the active draft.
A field's History owns its keys while open.
`--read-only` applies to every file opened by the session.

Hold Ctrl or Alt in Files to show that layer on the bar, as HIEW does. Shift
shows an empty bar. Held Ctrl+Shift shows the Ctrl layer and Alt+Shift the Alt
layer, and a function key pressed then runs that layer's command: Alt+Shift+F6
switches `SizeKb` as Alt+F6 does. History follows the same rule.

Alt+F1 or Alt+F2 `Drive` opens the drive chooser. Windows lists the host's assigned
drive letters, including mapped drives, and shows the selected drive's native
target. Use Left or Right and Enter, type a drive letter, or double-click it.
Unix and macOS have no drive letters, so the chooser lists `/` and the
mounted filesystems, read from the mount table without opening a device.
Pseudo filesystems such as proc, sysfs and devfs, and macOS volumes marked
as not browsable, are left out. The chooser selects the filesystem that holds
the listed directory. Select a row with Enter or double-click it. Escape returns
to the unchanged listing.

Alt+F6 `SizeKb` shows sizes in K below 1 M and then in M, G and T, such as
`1,468 K`. The three digits after the comma are thousandths, cut rather than
rounded. Press it again for bytes. As in HIEW, a size that does not fit in
32 bits uses units in either setting.

Ctrl+F1, Ctrl+F3, Ctrl+F5, and Ctrl+F7 `Store` keep the current directory in
slots 0 through 3. Ctrl+F2, Ctrl+F4, Ctrl+F6, and Ctrl+F8 `recal0` to `recal3`
open the stored directory at its first row, as HIEW does. A recall slot is
gray until it holds a directory. Ctrl+F10 `Home` opens the working directory
at start-up in the same way. The slots last for the current session. Recalling a
missing or inaccessible directory keeps the active listing and selected row.

Ctrl+F9 `StaOn` keeps the state for the next file, and the label changes to
`StaOff`, the key that turns it off. While it is on, a file opened from Files
or with Ctrl+F11 and Ctrl+F12 starts in the mode, at the offset and with the
top row of the file it replaces, and keeps the Text encoding. When the offset
is past the end of the new file, the file starts at offset zero in that mode.
History still restores each file's own place. Bookmarks and blocks are not
carried. The setting lasts for the current session.

Alt+F9 `ArgOn` opens files with the options of the command line, and the label changes
to `ArgOff`. After `hiewbie /Oh=80 first.bin` a file that is not an argument starts in
Text. While the switch is on, each file opened from Files starts in Hex at 80h, also a
file that has a saved position and the file that is open now. The decoder options, such
as `--arch` and `--base`, apply too. An option that a file cannot take, such as an
offset past its end, leaves the current file open and shows the reason. When Ctrl+F9 is
on too, it decides the mode and the offset. History, Tab and the argument keys do not
change. The key is gray when the command line has no such option, and the setting lasts
for the current session.

The drive, size, stored-directory, state and start-option actions are also available
through Files Help.

Alt+F5 `Info` says what the selected file is without opening it: the same rows as
[file information](#implemented-commands) in the editor, from the path to the facts about a program. It also works for
a member of an archive. The movement keys scroll the window (`PgDn` in its frame says that there are more
rows), and another key returns to the same row
([FILE-01](ux-deviations.md#file-01)).

The browser reads up to 16,384 directory entries per batch. When more entries
are available, the border shows `+ F12 More`. Press F12 or press Page Down on
the last listed row of the current batch. You can also run More from Files Help.
Sort, hidden-file visibility, and
the filename mask apply to each batch. Esc preserves the current batch for the
next F9. The browser passes native paths to the file adapter used at startup.

The mouse works in Files, History, and the argument list. A left click selects
a visible entry, and two complete clicks on the same cell open it as Enter
would. The wheel moves the highlight through the list. The title's `[x]`
closes the active list, its filter or error, or nested Help through its usual
Escape path.

### Archives

Enter on an archive in Files asks whether to open a file from it or the archive
itself:

```text
╔═════════ games.zip ══════════╗
║ Open a file from the archive ║
║ Open the archive itself      ║
╚══════════════════════════════╝
```

The first item lists the members. The second one opens the archive for its bytes,
as any other file. Esc opens nothing. `hiewbie games.zip` starts with the same
menu. So does a JAR, an office document or another file with the format of an
archive.

A program with an archive behind it, such as a self-extracting one, asks as well.
The window says so, with the format of the archive, and its own code is the first item:

```text
╔═════════ setup.exe ══════════╗
║ Self-extracting ZIP archive  ║
║ Open the program itself      ║
║ Open a file from the archive ║
╚══════════════════════════════╝
```

hiewbie looks behind the image that the headers describe, without the
certificates of a signed program. The menu comes for ZIP and RAR behind a program for
Windows, DOS, Linux or macOS and for 7z behind one for Windows or DOS. A ZIP in a signed
program, and an archive elsewhere in a program, such as in its resources, give no menu.

In the list `..` leaves the archive. Folders in the archive work like
directories, and so does an archive in an archive, up to eight levels. The Mode
or Attr column shows the packed size instead. Sizes, masks, sorts and stored
paths work as in a directory.

The menu comes for ZIP, 7z, RAR, TAR and compressed TAR, CAB, LHA, ARJ, ACE, AR and
DEB, CPIO, RPM, XAR, WIM, CHM and ISO 9660, and for a single file packed with
gzip, bzip2, XZ, Zstandard, LZ4, LZIP or compress. Alt+F7 `Archiv` also lists
installers and other disk images that
[ArcForge](https://github.com/stokaro/arcforge/blob/main/docs/formats.md) reads.
hiewbie never writes to an archive. The browser has no archive reader and opens the
bytes ([ADR 0019](adr/0019-archive-members.md)).

Enter on a member opens it with the path of the archive in front, such as
`games.zip/ROGUE.EXE`. The title shows this path where it fits, and the name of
the member otherwise. `Archive RO` stands in place of the version for as long as
the member is open: hiewbie does not write to the archive. All views, headers
and searches work. Edits stay in memory, F9 refuses to save them, and Alt+S
writes a new file. Names, marks and
bookmarks have no file beside a member, so they end with the visit. Shift+F12 in
Names exports them.

History, Alt+F4 `ReLoad` and Ctrl+F4 `ReRead` read the member again. The path
also works on the command line, for example
`hiewbie --headers games.zip/ROGUE.EXE`. A file of the host with the same path
comes first.

Alt+F7 `Archiv` lists the members of the selected file without the menu, and
Alt+F8 `Bytes` opens its bytes. On the command line an option such as
`--mode hex` means the bytes, and a path into the archive means the member.

The [setting](settings.md) `archives` can answer for you. With `list`, Enter and
the command line list the members, and a program, a JAR or an office document
opens for its bytes. With `bytes` they open the bytes of every file, as HIEW
does.

An encrypted archive or member asks for the password. The window shows
asterisks. F2 `Show` shows the password until F2 `Hide` or until the window
closes. A wrong password comes back in the field, so it can be corrected.
hiewbie keeps the password in memory while the archive is listed. It never goes
into the input history, the settings or a log. A command without a terminal
cannot ask and reports an error.
Esc stops reading a large archive.

A member up to 64 MiB is held in memory. A larger one goes into a temporary file
without a name, which the system removes even after a crash.

### Native devices

Press F9 to open Files, then Alt+F3 to open the **Devices** list, as in HIEW
8.63. You can also select Device in Files Help and press Space. Windows lists
the assigned drive letters, except `subst` letters, whose target is a folder.
macOS lists `/dev/diskN` and `/dev/diskNsM`. Linux lists the entries of
`/sys/class/block` that report sectors, so unused loop devices are left out.
FreeBSD lists the `ada`, `da`, `nvd`, `nda` and `vtbd` nodes in `/dev` and
their partitions. The list holds at most 256 devices, with numbers in names
compared by value. Up, Down, Home, End, PgUp and PgDn move the highlight.
Enter opens the selected device read-only. On Windows the path is the raw
volume, such as `\\.\C:`. An error stays over the list. Esc returns to Files.
If the host cannot list its devices, the list opens empty under the error.

F3 Path in the list opens **Open Device** for a typed path. Esc there returns
to the list. Use terminal paste or Ctrl+V on Windows to fill the field. Enter
checks read access.
In a writable session, F3 Write and its Help row check write access. Open
Help with F1 or Ctrl+G, select Write, and press Space. A read-only session
shows Write as unavailable. Escape from Help restores the path and caret.

The review shows the device kind, access grant, byte length, logical sector
size, physical sector size when available, and transfer alignment. F1 or
Ctrl+G opens Help for the review. Backspace returns to the path, and Enter
adopts the reviewed device. Reported key-repeat events cannot adopt it.

At startup, `hiewbie --device -- DEVICE` opens a read-only session.
`hiewbie --device --dump --offset 0x200 -- DEVICE` prints a bounded raw dump.
`hiewbie --device-write -- DEVICE` requests the platform's writable access
for an interactive session. These commands require an explicit device path and
use the operating system's device permissions.

F3 starts an overwrite edit. F9 shows the selected target again and asks for
confirmation. Y writes in place, flushes, and rereads the affected data. Esc
cancels before publication and keeps the edit pending. After a partial write,
the editor reports acknowledged ranges, the uncertain span, and flush status.
Use Left and Right to review the reported ranges. F9 or Ctrl+S checks the
same medium and reconciles its current bytes before retrying. The recovery
footer shows F9 Retry and F10 Quit. The initial confirmation still requires Y.
Quit releases the session's recovery data.
[Platform device semantics](architecture.md#4-persistence-and-editing)

### File history and arguments

Ctrl+Backspace opens history from a view. Ctrl+H is the fallback for terminals
that send BS for Ctrl+Backspace. F9 inside Files opens History. F9 inside
History returns to Files. Each list replaces the preceding one. Esc returns
to the current document.

The most recently selected file starts at the top after an explicit open.
Tab cycles the existing order. If any entries are marked, Tab cycles only
those entries. F5 toggles a mark. Hold Ctrl to show `MrkAll` and `DelAll` on
the bar, or Alt to show `UnMark`, also when History opens with Ctrl still held.
Ctrl+F5 marks every entry, the current one included, and Alt+F5 removes every
mark. F2 toggles full paths. F8 removes an inactive entry. Ctrl+F8 asks nothing
and deletes every entry except the current file, which keeps its mark. It is
gray when History lists no other file. The argument list is
independent of History.
File reads still use the native file adapter and the session's read-only setting.

Ctrl+Enter opens a shaded input with the selected History path and its
parent directory in the bottom border. Windows VT can send LF for Ctrl+Enter,
which History accepts through the same Ctrl+J action. F4 AltPth opens the
same input, and Space on AltPth in History Help runs that command. Edit the path
and press Enter to open a regular file. Relative paths resolve from the selected file's
directory. When a native name cannot be represented in the text field, the
blank field opens its original native path. The first typed character replaces
the prefilled path. Escape returns to the selected History row. A failed open
shows an alert. Dismiss it to correct the draft in place. The active document
and original History entry remain available.
F1 or Ctrl+G opens Help in the alternate path field. Enter and Escape return
to the draft at the same caret. Help keeps clipboard and terminal paste out
of the field until it closes.

The last part of a name on the command line can be a mask. `*` stands for any
characters and `?` for one. `hiewbie *.dll` opens the first file, and the others are in
the list of Ctrl+F9. Windows shells pass the mask to the program. On other systems the
shell already replaces it, unless it is in quotes.

- `--subfolders` looks for the masks behind it in all subfolders too, for example
  `hiewbie --subfolders '*.exe' '*.dll'`. On Windows, `/s` does the same.
- The files come in the order of their names, first those of a folder and then those of
  its subfolders. A file that two masks match is in the list once.
- On Windows, letter case makes no difference, and `*.*` also takes names without a
  dot. On other systems letter case counts, and a name that begins with a dot needs
  a mask that does too.
- Links to folders are not followed. A subfolder that cannot be read gives a warning on
  the error output, and the others are still searched.
- A mask without a file is an error, and so are more than 10,000 files.
- A file with exactly this name opens as itself. Behind `--` nothing is a mask.

The same masks work with `--batch` and `--identify`. Other reports take one file, so a mask
there must match exactly one.

Launch with `hiewbie first.bin second.bin` to use argument navigation. Ctrl+F9
shows the supplied names in order. The list has no local F1 command, as verified
in the [paired H15 replay](evidence/hiew-8.63-windows-argument-list.json).
Enter opens the selected file. Esc leaves
the document open and keeps the highlighted argument as the starting point for
Ctrl+F11 and Ctrl+F12. These keys cycle backward or forward and wrap at the ends. If the current
file came from outside the argument list, the commands enter at the last or
first argument. A failed open leaves the current document and argument
position intact. Headless inspection commands take one file. As in HIEW 8.63,
FilArg, PrvFil, and NxtFil are gray when the command line names no other file,
and Leave is gray until another file has been opened.

The session keeps up to 64 visited paths. Reopening a visited file restores
its mode and byte position and uses the saved Hex or Code viewport origin
when it still fits, including a one-byte Hex shift. Text restores its encoding,
wrap, tabs, explicit line-feed choice, and horizontal scroll. An EOF row in
Text or Hex stays selected when it is still at the saved offset. A new file
selected from Files starts in Text at zero.
With no startup options, the first file opens in Text at zero. The argument
list and its shortcuts use the same starting view, even when reopening the
current file.
On-disk history, bookmarks, and other per-file analysis state remain separate
compatibility work.

`/Oh=0` starts in Hex at zero, `/Ot=END` starts at the first row of the last Text page,
and `/Oc=OEP` starts in Decode at the executable entry point. The letters
and `END` and `OEP` keywords are case-insensitive. A short or empty Text file
starts at zero with `/Ot=END`. Numeric offsets use the existing address grammar.
Hex keeps the first page when it contains a numeric startup offset. Otherwise
it puts the row containing that byte at the top, even near EOF. `/Oh=END`
shows the last page and selects its final byte. `/Oc=END` and Ctrl+End
show the last page in x86, ARM and Thumb Decode, and in the code of a plugin
whose instructions are aligned. In x86, ARM and Thumb Decode, Goto and
byte-search results put the target after half the body rows, rounded down,
or as far down as the start of the file allows. An x86 target can select a
later byte of its row. ARM rows step back from the target in whole words, so
the target starts a row; Thumb rows follow each instruction's width, and a
target that no decoded run reaches as a row start stays at the top.
A numeric `/Ot=` opens at the surrounding physical line when its start is in
the Text read window. If the address points at a line ending, it opens at the
next line. Native `--offset` selects the exact byte.
These options and `--mode text|hex|decode` require interactive viewing and an
explicit file. The last legacy `/O` option supplies both the mode and position.
An earlier legacy value can be superseded even if it is invalid. The effective
legacy option conflicts with `--mode`, `--offset`, `--entry`, and `--end`.
Native `--offset`, `--entry`, and `--end` are mutually exclusive. Use `--`
before a path that resembles an option.

Opening an argument with Ctrl+F9 or its shortcuts reapplies a legacy `/O`
mode and position, even for the current file. Analysis options apply before
resolving the position and selecting the startup view. With native options,
the first explicit opening applies startup settings even if Files already
opened the path. Subsequent argument opens with native options use the saved
view and position. Duplicate argument slots share one saved view per path.
History uses that saved view independently of argument startup. An invalid effective
initial target exits with status 1 before entering the terminal. A failed
argument open keeps the active document, cursor, and argument index.

In view mode, Ctrl+F4 (ReRead) refreshes in-place changes when the path still
names the same file. Alt+F4 (ReLoad) reopens the current path explicitly,
including after an external replacement. Both keep the active mode and byte
position with the same viewport rules as History. If the file shrinks past
the saved position, the cursor moves to the last available byte. Both commands
reset revision-dependent navigation and analysis state. A failed refresh keeps the current visit.
Alt+F10 (Leave) closes the current file and returns to the last active visit.
If the previous file cannot be opened, the current visit stays open. Leaving
the last file keeps it open. Use F9 to browse or F10 to quit. Leaving keeps
saved modification times as they are.

Finish an edit with F9 or discard it with Esc before using file lifecycle
commands. Alt+F4 in Hex edit still opens the Qword value editor. If a terminal
intercepts these chords, use the function-key index or the `file.reload`,
`file.reread`, and `file.close` rows in the command catalog.

### Screen bookmarks

In Text, Hex, or Code view, press `+` to store the screen in the first free
slot. Each view has eight slots. A filled view keeps its bookmarks when
you press `+` again. The title shows digits for stored slots, a diamond for the
active slot, and dashes for empty slots.

`-` recalls the active slot. Alt+1 through Alt+8 recall a numbered slot
in the current view and make it active. Alt+Minus empties the active slot and
keeps the other numbers in place. Alt+0 clears all three views' slots without
moving the cursor. Recalling an empty slot leaves the current view as it was.

The restored screen includes the Hex top row and the selected file byte,
Text's horizontal scroll when wrapping is off, or the active Code decoder
mode. History restores the slots for an unchanged visit. To keep them across
sessions, enable bookmark persistence with Ctrl+F3 in Names and save the
[annotation sidecar](annotations.md). A revision mismatch withholds saved
slots. Backspace follows its own return history.

### Screen export

Alt+P or Ctrl+P captures the last displayed frame before showing the native
destination prompt. In the assembler, Alt+P captures the screen and Ctrl+P
opens the patch preview. Enter with an empty path closes the prompt. Type a
destination and press Enter to save. For an existing output, press Y to
replace it or N to edit the path. Esc cancels. The source file and its aliases
are refused as destinations. The path field supports the shared caret and
editing keys. Page Down recalls successfully written paths. Recall fills the
field, and Enter submits that path for the usual checks. Validated paste
accepts Unicode path text as data. Path validation and output publication run
on workers. Esc cancels before publication starts, and resize keeps the
captured frame intact. The path enters history after successful publication.

The default HIEW format writes only the body, including visible dialog cells.
It omits the title, function-key row, scrollbar, and native cursor. It preserves
row widths and trailing spaces, writes CP437 bytes with CRLF, and replaces
unrepresentable cells and DOS control graphics (except the house glyph) with
spaces. F2 in the prompt explicitly selects the full-frame UTF-8 option with
LF endings, which includes the title, function keys, and scrollbar.

F3 `Area` in the prompt chooses a part of the captured screen, for example one
column or the text of a dialog without its frame. The captured screen comes back with a mark on it:

- Press the mouse at one corner and drag to the other. Or move with the arrow
  keys, press `*` or Space at the first corner and move on. Shift and an arrow key do both at once.
  Home, End, Page Up and Page Down go to the edges.
- Enter takes the part and returns to the prompt with `*` in the field, so a second Enter
  copies it. Type a file name to save it instead. Esc returns without a change.
- The part has exactly its cells. A wide character that the edge cuts becomes
  a blank. F2 still changes between UTF-8, the default here, and the HIEW format.

Outside this choice, a drag in Hex and Decode marks a block as before. With `Mouse = Off` the
keys still work.

Resize, format selection, and overwrite confirmation leave the captured
dimensions and content intact. Export preserves the open document, pending
edits, and any underlying dialog. Enter `*` and press Enter to copy the captured
screen. Copying leaves path history intact. On Windows, HIEW format puts the same
body bytes as a file export on the clipboard as OEM text, and full-frame format
publishes Unicode text.

On macOS, Linux and FreeBSD, both formats are copied as Unicode text with LF
endings. The editor starts the clipboard program of the desktop: `pbcopy` on macOS,
`wl-copy` under Wayland, and `xclip` or `xsel` under X11. In an SSH session, or when no
such program exists, it gives up to 64 KiB of text to the terminal with the OSC 52
sequence. Terminals do not confirm this request, and some ignore it or need a setting.
A [paired Windows replay](evidence/hiew-8.63-windows-screen-export-code-pages.json)
matched file and OEM clipboard bytes with the console and Windows system OEM
page independently set to CP437 and CP866. Hiewbie's default rendered glyphs
and file export use CP437.

The browser's Alt+P or Help's **Save screen** action offers a separate
`.screen.txt` download containing the document body visible when the command
was invoked. A later worker frame from resizing or navigation cannot change
the captured rows. The CP437 export uses one byte per cell. In Text, a cell
with multiple Unicode scalars uses the leading scalar, as in the native
capture. The download leaves the selected file and edit transaction untouched.

### Prompt editing and history

Left and Right move across the field. Home and End select an endpoint.
Every field opens in overwrite mode, where a typed character replaces the one
under the cursor. Insert or Ctrl+T switches the open field to insertion and
back, and the [cursor](#terminal-focus) shows the mode. Mac keyboards have no
Insert key: use Ctrl+T in a field, and Ctrl+B where Insert switches the mode
of a Hex or Text edit or the placement of a block. F1 names both keys. The
next field opens in overwrite mode again. The profile setting
[`line_edit_mode`](settings.md#cursor) opens every field in insert mode
instead. Ctrl+U or Page Up
clears the field. Ctrl+End or Alt+X truncates at the caret. Page Down opens a history
chooser where Enter recalls a value into the draft and Esc restores the prior
draft. A second Enter applies the recalled value using the active prompt's
usual validation.

F1 or Ctrl+G opens contextual Help from Goto, Raw Base, Insert, a numeric
header field, or a structural confirmation. Enter and Esc close Help and
restore the draft, caret, or confirmation. A numeric header field uses Enter
to review its value and a second Enter to stage the edit. Rejected paste keeps
an existing review intact. The footer describes the active prompt while it
owns the keyboard.

In editor dialogs such as Goto, the mode chooser, Save Copy As, and screen
export, Escape with a modifier preserves the draft or selection. Use
unmodified Escape to close Help or cancel the active prompt or overwrite
review.

#### Paste bytes

In Hex edit, paste writes bytes at the cursor, as in HIEW 8.63. In the Hex column the text is a
list of bytes. Hiewbie writes all of them or nothing ([CLIP-01](ux-deviations.md#clip-01)):

| Text | Bytes |
| --- | --- |
| `DE AD`, `DEAD`, `DE-AD`, `DE:AD` | DE AD |
| `{0xDE, 0xAD}`, `\xDE\xAD` | DE AD |
| `0x1, 0x23, 0x4` | 01 23 04 |
| `DE AD B` | Refused: `B` is half a byte |
| `0xDEAD` | Refused: the text does not tell the byte order |
| `00000010: DE AD` | Refused: the first number looks like an address |
| `DE AD ; text` | Refused: `t` is not a hex digit |

White space, `,`, `;`, `:`, `-` and brackets separate the numbers. The same rules hold for the Hex
fields of Search, Ctrl+F3, a block fill and XOR string, for hex patterns in several files, for
`--batch` and for the forms of the browser editor. A search pattern can also have `?`. In these fields, complete a
byte before you paste behind its first digit. In the character
column each character is the byte that the current table has for it. A UTF-8 table also
takes characters of several bytes. Paste starts at the whole byte, replaces the bytes
there and makes the file longer when it goes past the end. While the edit inserts, the
bytes go in before the cursor. One Ctrl+Z takes the whole paste back. Use the Paste command of the
terminal, or Ctrl+V or Shift+Insert on Windows. A paste never runs as keys.

Nothing is written when a part of the text is not certainly a byte, when a character has no byte in the
table, or when the text has control characters other than tabs and line breaks or more than 64 KiB of
bytes. The message names the first such part. In Decode and Text edit, paste is
rejected. Any typed high digit, the low-nibble caret, and the edited-byte preview then stay
in place. F9 can still save that high digit with the original low digit.

| Prompt | History and input | Reference evidence and scope |
| --- | --- | --- |
| Goto, Raw Base, Base, Insert | Separate histories. Raw Base, Base and Insert keep accepted values, and Goto also the entries that its red window refused. Goto starts with its last entry and replaces it on first typing. Moving the caret first edits that expression in place. Paste accepts up to 64 ASCII bytes, and in Goto a name of up to 4,096 bytes in any script. | [H10 Goto](reference/hiew-8.63.md#differential-scenario-inventory) covers insertion, trim, cancellation, and reopening. Raw Base, Base, and Insert share the candidate field controls. |
| Search | History records accepted queries with their text, hex, or translation-table representation. Tab converts the one query and maps the caret to the corresponding byte position. Hex paste takes a [list of bytes](#paste-bytes), also with `?` for any digit. Text paste follows the active encoding and case map. Mapped entries require a compatible translation table. | [H10 Search](reference/hiew-8.63.md#differential-scenario-inventory) covers paired fields, Tab, insertion, and trim. |
| Calculator | History records successful expressions, without reevaluating on recall. Ctrl+E still evaluates with overflow checks. Paste accepts up to 512 ASCII bytes. | [Windows Calculator](reference/hiew-8.63.md#calculator) covers clearing, insertion, retained results, and Help. |
| Files mask | F10 opens the current mask. History records accepted masks. Paste accepts up to 40 ASCII bytes. | [Windows Files](reference/hiew-8.63.md#file-listing) covers F10, the initial field, and applying a mask. |
| Screen export path | History records only completed exports. Paste accepts Unicode paths up to 4,096 UTF-8 bytes. The overwrite confirmation accepts explicit key presses. | [H24](reference/hiew-8.63.md#h24-screen-export) covers the original filename prompt, export, and canceled overwrite. Path history is candidate behavior. |
| Code assembler and fill assembler | Separate histories for successfully staged Code instructions and instructions appended to a fill draft. Both fields start in insertion mode and accept printable ASCII source up to 256 bytes. Opening the Code assembler still seeds the current instruction. | [H20](reference/hiew-8.63.md#differential-scenario-inventory) covers the original Code input workflow. The [paired prompt replay](evidence/hiew-8.63-windows-assembly-block-prompts.json) verifies trimming and Shift+Insert. Page Down in the original Code assembler reported no history after staging two instructions. In the fill assembler, Page Down listed an instruction already added to the pattern. |
| Block fill pattern | History records completed fills as bytes and supplies the next draft. The first typed digit or valid paste replaces that draft. Page Down opens history even before the first fill. Esc returns to the draft and Enter on an empty history clears it. Tab preserves the bytes while switching between Hex and ASCII. Paste accepts a [list of bytes](#paste-bytes) in Hex or representable CP437 characters in ASCII, up to 20 pattern bytes. Trimming at a low-nibble caret keeps the high digit and zeroes the low digit. | [H10 pattern and nested assembler](evidence/hiew-8.63-windows-fill-prompts.json) covers trimming, clipboard shortcuts, and history. |
| Save Copy As | History records successfully published copies. F1 opens Help. Closing Help or correcting a failed write restores the path and caret. | Hiewbie recovery workflow. |
| Read block | Separate histories for the source path, offset, and length of completed imports. Insert or Ctrl+B changes destination placement. Ctrl+T or Ctrl+Insert changes typing mode in the active field. F1 opens Help for the active field or review. Enter advances to review or explicitly stages the reviewed range. | The [paired prompt replay](evidence/hiew-8.63-windows-assembly-block-prompts.json) verifies trimming and Shift+Insert and records HIEW sharing the Read and Write block path history. The sampled HIEW import wrote immediately into the marked range. Hiewbie reviewed and staged the write at the cursor. |
| Write block and Export patch | Paths and the Write block offset have separate histories for published output. File fields accept Unicode paths up to 4,096 UTF-8 bytes, and offsets and lengths accept up to 64 ASCII bytes. F1 opens Help for the active field or confirmation. In native Write block, F9 opens Files from the path field, and Space on the same Help row runs the command. While Help is open, Enter only closes Help. Confirmations do not accept paste. | [Windows block export](reference/hiew-8.63.md#block-marking-scoped-search-and-export) covers the original path, offset, and format transitions. The [paired prompt replay](evidence/hiew-8.63-windows-assembly-block-prompts.json) covers path trimming, paste, and history recall. Patch export is a hiewbie workflow. |
| Command filter and JSON arguments | Help and Page Down are available in both fields. Filter history keeps accepted queries. Argument history keeps up to 32 accepted entries across command IDs and recalls entries for the selected command. Paste accepts up to 80 UTF-8 bytes in the filter and 32 KiB in JSON. | Hiewbie command catalog. |
| CodePg | History records applied output codepages. The field accepts up to five decimal digits. | The Windows reference accepts Shift+Insert and opens a separate list with Page Down. Hiewbie also accepts Ctrl+V as an explicit clipboard shortcut. |
| Strings filter | History records filters accepted for collection. The field accepts up to 128 characters and recognizes `*` and `?`. | Candidate field editing and history. Original clipboard behavior is unmeasured. |
| Strings Store | History records successfully published output paths. Recall fills the path without submitting it. Failed or canceled writes keep the path and caret available for retry. Enter submits, and Y confirms replacement. N or Esc returns from confirmation to the path. | The [Windows Store prompt replay](evidence/hiew-8.63-windows-strings-store-prompt.json) covers Shift+Insert, prefill after success, and the result of Page Down. |
| Extension manifest path | From the extension list, choose Load with F2 or from Help with Space. History records paths of successfully loaded manifests. The field accepts Unicode paths up to 4,096 UTF-8 bytes. | Hiewbie manifest workflow. |
| Dword and Qword values | Separate histories for applied values. Paste accepts up to 32 ASCII bytes. The usual width and value validation runs on Enter. | Candidate field editing and history. Original clipboard behavior is unmeasured. |
| Macro load, store, and rename | Separate histories record successful loads, stores, and names. F1 opens field Help. Paths accept up to 4,096 UTF-8 bytes, and names accept up to 128. Recalling a path fills the field. Store still requires a new destination, and loading still requires a second Enter. | [H24 macro files](reference/hiew-8.63.md#h24-macro-files) establishes the original file workflow. The field editing and history described here are candidate behavior. |

The native editor keeps at most 32 distinct values per history in the current
session. HIEW 8.63 also lists the newest 32 Search patterns, whatever
their length. The Search history shows up to the screen height minus 8 rows,
17 at 80×25, as in HIEW 8.63: Page Down shows the next page and selects its
last row, and Page Up the previous page and its first row. Other histories
show 7 rows. Histories follow file switches and are not persisted.
On Windows, Ctrl+V and Shift+Insert request Unicode clipboard text from
the active field. If the terminal intercepts those keys, use Alt+V.
On Unix and Windows consoles with VT input, the terminal's Paste command can
also deliver bracketed data. Control characters and data exceeding the active
limit leave the draft and caret intact. A Help panel or confirmation without
a text field consumes paste while preserving the covered draft and pending
Hex digit. Browser Goto, Search, Write character, and Assembler validate paste
without submitting the form. Complete hexadecimal clipboard values starting
with `0x` or `0X` lose only that prefix in numeric fields. Paths, filters,
Search, and Calculator input retain the original text. Write character accepts
one Unicode scalar and applies the active encoding when submitted. Assembler
accepts up to 256 bytes of printable ASCII. The browser's assembly review span
accepts 1 through 65,536 decimal bytes. Leave it blank to use the current
instruction size.
A pasted span stays in the field until review. Apply stages the reviewed
bytes. The [Chromium replay](../scripts/web_smoke.mjs) checks rejected input,
draft and selection retention, and exact download bytes.
The [H10 observations](reference/hiew-8.63.md#differential-scenario-inventory)
cover selected native Goto and Search behavior.

#### Paste a hex dump

Shift+F5 `PstDmp` in Hex edit pastes the bytes of a hex dump and leaves out its addresses
and its text column. A window first shows the layout, the number of rows, the bytes and the
place. The arrow keys scroll a long dump. Enter writes the bytes at the cursor, and one Ctrl+Z takes them back.

These rows are known. The first one decides, and all others have to be of the same kind:

| Program | Example |
| --- | --- |
| hiewbie and HIEW | `00000010:  DE AD BE EF-00 01 02 03  ...`, also with the bar at the left and a dot before the address |
| `xxd` | `00000010: dead beef 0001 0203  ........`, with any group size |
| `hexdump -C` | `00000010  de ad be ef 00 01 02 03  \|........\|` |

Every address has to follow from the row before, and the text column of `xxd` and `hexdump` has to
show the same bytes. So a missing row and a dump in another byte order (`xxd -e`) are found.
`*` in a dump repeats the row before up to the next address. The first line that does not
fit refuses everything, and the window turns red and names it. The address of the dump does not move the paste.

#### Paste numbers

Shift+F6 `PstNum` in Hex edit pastes a list of numbers that are wider than a byte, such as a
table from a source file. The window shows each number with the bytes it gives, and the arrow keys scroll them.

- F2 `Size` chooses 1, 2, 4 or 8 bytes for each number, and F3 `Order` the byte order.
- A number after `0x` is hexadecimal. F4 `Digits` says what the others are.
- White space, `,`, `;` and brackets separate the numbers. The endings `u` and `l` of C are left
  out. A sign, a name or a calculation refuses the text.
- A number that does not fit the size refuses the text, and the window turns red and names it.

Both windows read the clipboard. When the system gives no access to it, paste the text into the window.
The limit is 64 KiB of bytes. The ordinary paste does not change. The browser editor has only
that one. See [CLIP-03](ux-deviations.md#clip-03).

### Questions and progress

The color of a question tells what an answer can cost.

- A gray question is about something that Undo takes back, or that loses
  nothing: a copy or a move of a block, the changes of an extension, the
  checksum of a PE file, the import of a names file. Y or Enter means yes.
- A red question is about an action that Undo does not take back or that needs
  care: another content for an existing file, a write to a device, a request to
  a server, a program, deleted or truncated bytes. Only Y means yes, and Enter does
  nothing.

N and Escape mean no in both, and other keys keep the question. The answers stand in the lower
frame of the window, for example `(Y)es or (N)o ?`.

A green window shows work that takes time, with ` Esc ` in its lower frame.
Escape or a click on `[x]` stops the work. When the work can no longer stop,
because a file is being replaced, both disappear.

Windows do not list their ordinary keys. The function bar has the function
keys, and F1 or Ctrl+G lists all keys. A window names a key only where it does
something unusual, such as `'Enter' = preview`.
[WIN-01 to WIN-03](ux-deviations.md#win-01) compare this with HIEW 8.63.

A message stands in the rows above the function bar until the next key, and takes at most
a third of the screen. A longer one opens in the window ` Message ` with its whole text. The
arrow keys, PgUp, PgDn, Home, End and the wheel scroll it, the lower frame names the shown
lines, and any other key closes it ([WIN-04](ux-deviations.md#win-04)).

### Sound of alerts

Hiewbie is silent when it starts. Alt+B in Hex, Text or Decode switches the sound,
and the row above the footer says `Sound on` or `Sound off`. While the sound is on, the
bell of the terminal rings once when a red window opens, such as the answer to a wrong
address in F5. A gray or green window does not ring, and the text of the red window is the
same with the sound off. The choice stays when another file opens and ends with the
session. The setting [`alert_sound`](settings.md) or `--alert-sound on` starts with the
sound on.

F1, `/`, `mute` finds the same command where the terminal does not send Alt+B. The
terminal decides what its bell does: it can make a sound, flash or do nothing. The
browser editor has no sound.

### Terminal focus

F4 opens the mode chooser. Up and Down move the highlight and Enter selects.
F1, F2, and F3 select Text, Hex, and Decode directly. F4 while the chooser is
open cycles the view and closes the chooser. F1 opens a contextual index for
the current view, edit session, or Search prompt. Up and Down move the highlight.
Page Down selects the last row of the next page. Page Up selects the first row
of the previous page. Home and End select the first and last entries. Enter and
Esc dismiss Help and restore the previous caret or prompt state. Space runs
the highlighted action when the row has an available binding. Disabled rows
explain the missing capability or document state. The [Help audit](reference/hiew-8.63.md#contextual-help-audit)
records the disposition of former planned commands.
In the Text table pickers, this includes CodePg and alignment when the
highlighted format supports them, plus Next and eligible byte charts. In the
Code assembler, the Select row toggles the encoding-choice list and returns
to the current source and caret. Enter still closes Help.
CodePg hides the field caret while its Help is open and restores it at the
same digit when Help closes.

A paired byte highlight marks the current byte while viewing. In byte editing
an underline marks the next Hex digit or character. In an edit field the cursor
shows the mode, as in HIEW: an underline in overwrite mode and a tall cursor in
insert mode. Insert mode of a Hex edit has the tall cursor too.

In the Windows console the cursor has HIEW's heights, 12% and 90% of the cell.
Other terminals have no height and get an underline or a block. Windows
Terminal is such a terminal: the console behind it keeps the height to itself.
When the cursor hides, hiewbie gives the terminal its previous size and style
back. The profile sets [other shapes](settings.md#cursor) or leaves the cursor
of the terminal alone. Terminal emulators control their presentation. Caret
position and visibility are controlled independently.

At 80 columns, Hex fits 16 bytes in each row, with groups of four and a
CP437 display column. [Wide rows](#hex-viewport-movement) fit up to 32 bytes.
The selected byte is marked in both columns during viewing.
The edit caret sits on the active digit or character and pending changes appear
in bright yellow. Selecting a table changes how the character column displays
and accepts input. Hex digits always address physical bytes.

PE, ELF, Mach-O, and TE Hex viewing and their Text and Decode titles use mapped
virtual addresses where available, as HIEW 8.63 does. The title labels the
format with `PE`, `PE+`, `ELF`, `E64`, `MCH`, `M64`, or `TE` directly before
the address, after the Decode mode such as `a64` when there is one;
`TE64` and `TE?` are hiewbie's labels for TE machines that HIEW does not
recognize. A 64-bit title always shows the full address. Its rows show the low
eight hex digits below 89 columns. Hex editing shows file offsets, and unavailable mappings fall
back to raw offsets. The title uses hiewbie's identity and the Hex function
bar dims unsupported commands.

### Calculator

Alt+= or Ctrl+L opens the Calculator in view or edit mode. Enter evaluates
the expression. Insert toggles between overwrite and insert, Page Up clears
the input, and Esc closes the dialog. Reopening restores the expression and
the last result. `$` in an expression is the last successful result, so `$+10`
continues a calculation. F1 shows operators, number bases, and the cursor-value
tags.
The [expression contract](calculator.md) specifies precedence, associativity,
limits, errors and the distinction between observed HIEW behavior and additions.

In the address entries of Goto, `$` enters the last Calculator result as 16
hexadecimal digits, as in HIEW 8.63. It replaces what was typed. A `+`, a `-`
or a dot at the start stays, so `+$` moves forward by the result and `.$` goes
to it as a mapped address. The result is 0 before the first calculation, and an
error keeps the last good one. In a [name](#goto-name) `$` is an ordinary
character. Enter then goes to the entered address by the
ordinary raw, Base or mapped rules. `$` works the same in the Goto of Strings
and in the Base window, where the result has eight digits. A number in these
entries may end with `h`.

The shared `Editor::calculate` uses hexadecimal by default. Use `0x` or
`h` for explicit hexadecimal, or the `i`, `o`, and `t` suffixes for
binary, octal, and decimal. Quoted ASCII packs up to eight bytes starting
with the high byte. Addition, subtraction, and multiplication wrap at 64
bits. Division and remainder are signed, zero divisors produce an error,
and right shifts fill with zero.

Ctrl+E evaluates the current expression with `Editor::calculate_checked`.
It reports signed 64-bit overflow in addition, subtraction, negation,
multiplication, division, and remainder. Both forms accept full 64-bit bit
patterns. Checked shifts require a count from 0 through 63 and still shift
the bit pattern with zero fill. The same expression can be evaluated again
with Enter using HIEW arithmetic.
The title marks the last checked result or error with `[checked i64]`; Enter
restores the original Calculator title. Clearing the field retains the last
result and its mode label.

`@b`, `@w`, `@d`, and `@q` read signed little-endian values of 1, 2,
4, or 8 bytes. The uppercase versions read the same widths as unsigned
values. The additive suffixes `:le` and `:be` explicitly select little or big
endian for that read; they are case-insensitive. For example, `@W:be` reads an
unsigned big-endian word and `@w:be` sign-extends the same two bytes. Different
orders may appear in one expression, and bare tags remain little endian.
Unknown widths or orders are errors. `@o` uses the local address from the current
executable or raw mapping. `@O` uses the file offset. Reads see the pending byte
transaction and report short reads. Offset tags reject byte-order suffixes. A
previewed high digit stays in the editor until the other digit, a caret move,
or a save applies it to the transaction.

### Inspector

In native wide Hex or Decode, the Inspector starts on. Set
[`layout.inspector` to `false`](settings.md#inspector) to start with it hidden.
Press **F1 then V** to show or hide it for the session, including while editing.
In the browser it starts off. Choose **Show Inspector** or **Hide Inspector**
under View or in Commands for the open file. The panel has no focus or
editing keys. `--hiew-layout` keeps the
classic screen. Text and resident extensions take priority. Return to Hex
or Decode or make the window larger to see the panel again.

| View | Reading | Minimum width in document cells |
| --- | --- | --- |
| Hex | File offset, up to 8 bytes, first byte in bits, unsigned and signed integers | Normal row plus 42. A 16-byte row with 8 address cells needs 120. A 32-byte row needs 184, or 193 with 17 address cells. |
| Decode | Direct destination, mode, addresses and the start of the target block | 146, or the longest visible line plus 42 if it needs more room |

Both require 12 document rows (14 terminal rows). The two-cell gap and
40-cell panel follow the editor. The native divider runs to the bottom
of the document rows. At 142 columns Hex can grow to 32 bytes
and temporarily hide the panel. A right position bar takes one extra
cell. Browser measurements use the actual address width, including 16
digits above 4 GiB.

Hex reads staged bytes. A pending native high digit appears in the
reading without completing the byte. LE means little-endian and BE means
big-endian. Only complete values appear. Over the PE AddressOfEntryPoint
field, check its RVA and virtual address against the file offset and
section. An unbacked address has no file preview.

In Decode, read the first complete instructions at a direct jump or call.
The preview includes the first control-flow terminator and stops there, or
earlier at a known label, a mapping boundary, the panel height, or 48 bytes.
An indirect slot or unavailable destination
gets an explanation. When an instruction description is available, the
Inspector shows it with the destination or under `Instruction`. Description
coverage starts with selected x86 moves, branches, returns and NOP, and
selected ARM, Thumb and AArch64 control flow and NOP. A portable decoder can
also describe the active instruction. Set `layout.instruction_descriptions`
to `false` or choose **Hide instruction descriptions** in the browser's View
menu to hide these readings. Use the
existing number to follow a branch and Backspace to return. Toggling,
resizing and reading the preview leave the return stack alone.

Above 100 columns, Decode shows verified Mach-O, ELF, and PE header bytes
with all bytes of each field on one row. The Inspector shows the selected
field and its value. Mach-O name fields show the text and all stored bytes.
The Inspector explains known CPU types, flags, permissions, versions, sizes,
counts, addresses, and alignments. A numbered key on a checked address or
offset opens its bytes in Hex. Backspace returns to the selected header field.
The wide Decode title shows the current Mach-O segment and section as
`[__TEXT > __text]`. The listing labels the first instruction or data row
at the section's start. Wide Hex and Decode emphasize the current address
in the title and the selected row.
Use F8 to open the full executable header. See
[DEC-44](ux-deviations.md#dec-44).

### Hex viewport movement

Hex fits 32 bytes per row in a pane at least 142 columns wide. PE32+ and
other long addresses take 151 columns because the two eight-digit halves
have a separator. Below the threshold the limit is 16. At 80×25, the usual
16 bytes and 23 data rows remain. Narrower panes step down to 8, 4, 2 or 1
byte. Up and Down move by the displayed row width.

Use `hiewbie --hiew-layout --mode hex file.bin` for the 16-byte maximum.
Use `--wide-layout` to override a saved limit for one run. In Hex view or
edit, F1 then End shows **Settings**. Space switches the limit for the
current session and closes Help. Esc closes Help without changing it.
Switching or resizing keeps the physical byte, active digit, pending
edits, marks, search results and return positions. For a permanent choice,
set [`layout.wide` in the active profile](settings.md#hex-row-width).

`--hex-line-width N` starts Hex with fixed rows of 1 to 64 bytes. A pane
without room for them shows the adaptive rows, and the fixed ones return
when it grows. `view.toggle-hex-width` in Commands switches between the two
for the session. The fixed rows have 16 bytes when no width is set.

`view.align-hex-row` in Commands starts a row at the current byte. The byte
keeps its screen row. Run it again on the same byte to restore the former
rows. With a Unicode table the row starts at the first byte of the current
word. Home restores the usual rows too.

With [`later_keys`](settings.md#later-keys) these actions and the block shift
have the keys of HIEW 8.79 and 8.89:

| Key in Hex view | Command | Without `later_keys` |
| --- | --- | --- |
| Shift+F11 `Width` | `view.toggle-hex-width` | Jump. It stays in Commands as `navigate.offset-relative` |
| `/` | `view.align-hex-row` | No action |
| Shift+Up, Shift+Down with a fixed block | `block.shift-back`, `block.shift-forward` | Up and Down |

In Hex view, Ctrl+Left and Ctrl+Right move the viewport one byte while
Ctrl+Page Up and Ctrl+Page Down move it one row. The cursor stays on its
byte while visible and moves with the viewport when it would leave the
screen. At a viewport origin of zero, Ctrl+Left moves the cursor back one
byte. In Hex edit, these chords leave the cursor and viewport in place.
Page Down stays in the active column and chooses the first row on the next
page when it contains that column. Otherwise it moves to the last available
row in the column on the current page. Page Up moves backward with the same
column. In view, Up and Down require a byte in the target row and column.

Home realigns a shifted viewport, or moves to the first byte of an aligned
row. End selects the last byte of the aligned row. F5 centers its destination
and Ctrl+End displays the last page. During Hex edit, Home and End use the
displayed row, including a one-byte shift. On a short row, End in byte edit
selects the blank position at EOF. For example, with 16 bytes in a 32-byte
row, F3, End, `58`, F9 appends `58` at `10h`. End, F3, `58`, F9 replaces
the last byte at `0Fh`. Both sequences replace that byte on a 16-byte row.
In native Hex edit, [Page Up and Page Down](ux-deviations.md#hex-01)
keep the byte column and active digit. Page Up also works on a final page
of one byte. In insert mode, finish a new byte or cancel the first digit
with Backspace before paging. Esc restores the cursor and viewport from
the start of editing and discards changes on all pages.

During Hex overwrite, Left and Right traverse both digits of a byte in the
hexadecimal column. Up and Down preserve the active digit. Moving away with
a changed high digit applies it with the existing low digit. Tab switches to
the character column, where Left and Right move one cell. That is one byte
in a byte table and one word in aligned Unicode OEM. Switching back to the
hexadecimal column selects the high digit of the active physical byte.

F3 in native Hex byte overwrite restores the byte from the transaction's
source and advances the caret by one byte after success. The shared
`edit.restore-byte` command restores an existing source byte at its current
position and leaves the cursor there. A failed source read preserves the caret and the
pending digit.

At EOF, Backspace can retract the last byte or character typed there in
Hex overwrite. F3 on that last addition retracts it and selects the preceding
cell. Both actions are undoable. They never truncate a middle byte, a
separate Insert operation or a block. After F9 the saved bytes become
ordinary source bytes.

Hex and Decode ignore non-hex characters in the byte column. A partially
entered byte keeps its preview and caret until another digit, a supported
movement or save, a source restore, or cancellation. If a source read fails
while entering the second digit, retry from the same caret with the first
digit still present.

Right from the final byte in Hex view or from its low digit in Hex or Decode
overwrite selects the blank position at EOF. Finishing the last byte or
restoring it with F3 also moves the edit caret there. Left returns to the
previous digit or character cell. Edit Backspace restores the final source
byte. Typing a digit at EOF appends a byte to the transaction. Goto expressions
still require a backed byte for a nonempty file, and block ranges end at the
last backed byte. After saving, Hex can retain EOF. Decode view returns to
a backed byte when one exists.

### Text view

#### Native encoding catalog

In Text, **F8 → F2 Native** opens the shared offline catalog.
If `[XlatTable]` Help is already open, press Esc then F2, or press
End, Up and Space to run the Native row directly. Above 100 columns,
the [wide layout](ux-deviations.md#wide-03) centers Help in an 88-column
frame. With at least 14 terminal rows, [all six commands](ux-deviations.md#wide-04)
are visible together, including F2 Native and F7 Detect. Use `--hiew-layout`
to keep the original width and four visible commands.

Filter the catalog by name, alias, numeric code page or family. Arrows and
Page Up/Down move the selection. The family name appears on the right of the
first row of each group and the bottom border shows the position. The preview
shows original bytes and decoded text before Enter applies the view. Esc leaves the previous
profile and document intact. A pasted filter applies immediately, even
if Enter follows in the same input batch. F2 toggles a favorite only when
a native profile is visible and selected. F3 filters favorites and F5
filters recent profiles. Ctrl+U clears the search text.
Favorites and recents are session-local. In Text, Alt+F8
opens the same quick list as F8. Ctrl+F8 opens the extended list. In
that list the first Help entry runs F2 Native with Space. Inside the
catalog, F1 lists the filter and favorite commands for that window.

The [generated support matrix](encoding-support.md) lists every profile,
source variant, and individual decode/strict encode/search/edit/export
capability. `hiewbie --encodings` prints the same runtime catalog;
`hiewbie --encodings --json` exposes schema version 1 without opening a file.
The browser Text dialog and Strings picker use that same catalog.

Native UTF-16LE/BE and UTF-32LE/BE always honor the selected order. Generic
UTF-16 and UTF-32 negotiate a leading BOM and default to **big endian** when
no BOM is present. Auto checks four-byte UTF-32 markers before UTF-16 prefixes.
It also recognizes validated Unicode structure and can suggest Windows-1250
or ISO-8859-2 when deterministic evidence abstains. Unknown or binary data
uses the raw/OEM fallback. Manual selections take precedence. In the native
Text encoding picker, F7 inspects the marked block or the file prefix. The
browser Text presentation panel offers Detect file and Detect selection.
Both report evidence and the sampled range while preserving the active profile.
An empty document retains the existing UTF-8-compatible presentation default;
this is a viewing policy, not positive detection evidence.

Every decoded scalar, malformed fragment, BOM, and ISO-2022 state transition
retains its source byte span. A selected encoding never changes document bytes
or dirty state. Native character entry strictly rejects unrepresentable text;
it does not use the historical Unicode OEM best-fit conversion. Native UTF-32
searches require four-byte alignment. Single-byte and Unicode case-insensitive
search folds ASCII letters only; exact CJK search validates source character
boundaries, including when a trail byte resembles ASCII. ISO-2022-JP Text
search compares exact decoded characters and reports the full source span,
including any legal designation inside the match.

With ISO-2022-JP selected, Ctrl+E opens the checked Text patch form. In the
browser the same form is available from the Edit menu. It starts with the
marked block or the cursor and a zero length. Enter a hexadecimal physical
offset and length. Set the length to zero for insertion or leave the
replacement empty for deletion. The preview shows the actual splice range,
every replacement byte, inserted decoder designations, and the length change.
Escape cancels the draft or review. Accepting the review stages one undoable
change. F9 saves through the usual transaction workflow.

The decoder bounds individual steps and nearby context probes to 64 KiB.
Native and web consumers share the current document's sparse in-memory
checkpoints. A cold seek without a verified reset can index progressively
from an earlier checkpoint or the file start. Escape cancels the operation
and preserves completed checkpoint work. Raw bytes remain accessible while
the decoder context is unproven.

#### Browser Text columns

Goto, search, block boundaries and edits use byte offsets. A UTF-8 or UTF-16
base letter with a combining accent occupies one visible cell. A wide glyph
uses two columns. Clicking either half selects the first source byte.
Searching or selecting part of the glyph highlights it as a unit without
expanding the byte range. The cursor and active search keep priority over a
fixed block. Each expanded tab column points to the tab. When horizontal
scrolling exposes only half of a wide glyph, the remaining column is blank
and still points to its source. A line ending directly after the last column
starts the next line without inserting an extra blank row.

#### Existing Text workflow

Native Text recognizes UTF-8 from a bounded prefix and displays Unicode
graphemes at their terminal width. The first CR/LF, CR, or LF in the sample
selects the initial delimiter. If none appears in a text sample, the viewer
accepts any of the three when it reaches one. Legacy single-byte text with high
bytes can still detect line endings while retaining PC glyphs. Binary inputs
keep the CP437 view and CR/LF default. The display hides a UTF-8 BOM and renders
malformed bytes as PC glyphs. Raw navigation and edits continue to use byte
offsets.

Up and Down move the first visible row. Page Up moves back one viewport,
stopping at the beginning of the file. Page Down advances only when a full
viewport step reaches another row. Ctrl+Page Up and Ctrl+Page Down move
one displayed row. Ctrl+End starts the last page by counting displayed
rows back from EOF at the current width. F2 toggles wrapping. With wrapping off, Left and Right scroll horizontally,
Ctrl+Left and Ctrl+Right move in 20-column steps, Home resets the column, and
End goes to the last one.
Horizontal scrolling leaves the file offset unchanged.

While Ctrl and Alt are held, a ruler over the title row numbers the visible
columns from the start of the lines: `5<..10....+...20`. The first and last
columns stand at its ends, `+` marks every fifth column, and each multiple of
ten ends at its column. `text.show-ruler` in Commands shows the same ruler
until the next key, for terminals that do not report a released key.
`text.show-screen-ruler` counts from 1 at the left edge of the screen. With
[`later_keys`](settings.md#later-keys) Shift+Ctrl+Alt does that too.

With wrapping on,
Ctrl+Left advances the starting byte and Ctrl+Right moves back one byte.
F6 selects CR/LF, CR, LF, or NULL (a zero byte). Function keys
F1–F4 select a delimiter directly in that dialog. F6 advances to the next
delimiter, arrows move the selection, Enter applies it, and Esc cancels.
Ctrl+F6 toggles tab expansion. The default interval is eight cells.
[Custom tab stops](settings.md#tab-stops-and-decode-comments) do not turn
expansion on. Text navigation retains byte
offsets for Goto, Search, and mode changes. The left scrollbar scales the
whole file percentage through the end of the displayed rows plus 15 bytes.
This calculation uses byte offsets with wrapping on or off. Reaching EOF
fills the track. Horizontal scrolling keeps progress tied to the viewport's
file offset. The [`bar` setting](settings.md#position-bar) moves the scrollbar
to the right edge or replaces it with a percentage in the title row.

A raw move can place the Text origin on CR or LF in a recognized CR/LF pair. The
first backward row step then completes the pair, positioning the view just
after LF. Page Up counts this as one row step. The final CR/LF can expose an
empty row at EOF. With default tab expansion enabled, backward movement and
Goto context in single-byte rows count five columns per tab. Rendering uses
eight-column stops. A different interval uses actual display widths for both. When a Unicode line extends beyond the backward read
window, backward movement fits complete rendered units before the current
position using their terminal widths and tab stops. Raw Goto expressions still
target backed bytes.

F8 opens the Text table chooser with As Is, entries from the local XLT,
Unicode, and Utf-8 in the original order. As Is displays CP437 console
glyphs. Utf-8 selects direct Unicode decoding with a byte fallback.
Ctrl+F8 opens the separate encoding list for Auto, CP866, UTF-16LE, and
UTF-16BE; F2 opens the full native catalog from this list as well. Auto detects
UTF-32 and UTF-16 BOMs before its conservative Unicode heuristics.
Select a UTF-16 byte order explicitly for files without a
BOM. F6 in the encoding list offers even or odd alignment for UTF-16.
F6 in the Text view still selects line endings. In UTF-16, line feeds and NUL
delimiters are whole code units. Lone surrogates, a byte at a misaligned
starting offset, and a trailing byte use the PC glyph fallback for each byte.
Arrow keys, Home, End, Page Up, and Page Down move the highlight.
Enter and a double-click apply the highlighted row. F8 Next applies the
table following the confirmed one and closes the chooser. Esc or the close
control cancels. F1 opens contextual Help. F9 shows the selected single-byte
chart with sixteen rows and columns. Page Up and
Page Down preview adjacent single-byte tables. Up and Down change the preview
background. Left and Right change the preview foreground. The color sample
persists across chart openings. F1 opens chart Help. Enter, Esc, or the close
control returns to the chooser with its previous highlight. The encoding choice
follows the current file when reopening it through History.

Alt+F8 also opens the table chooser in Hex and Decode. In a view, the
selection is shared with Text. F8 in Hex and Decode continues to open executable
headers. The Hex character column applies XLT display mappings per byte.
Utf-8 keeps one cell per byte. A complete scalar occupies its first cell when
it fits, even if its continuation bytes fall on the next row. Continuation
or malformed bytes appear as dots. A scalar that needs more than one cell
or cannot display on its own appears as `?`.
Unicode OEM groups little-endian words at the selected alignment. Like HIEW,
Hex shows a final unpaired `46` as `0046`. The two leading zeros are display
padding. They do not select a byte or change the file length. The character
column keeps the incomplete-word marker `?`. The remaining digits retain
their physical-byte targets, including in edit mode. At the first byte
of `41 00`, F3 places the caret on the `4` in `0041`. Typing `5` shows
`0051`. Typing `2` shows `0052` and places the caret on the first zero,
the next byte's high nibble. F9 saves `52 00`. Esc instead restores
`41 00`. At an unpaired `46`, typing `5A` and saving replaces only `46`.

In the Unicode OEM character column, F3, Tab, `X`, `Y` on `41 04 41 04`
stages `58 00 59 00`. Each character advances the caret by one cell.
F3 restores the current character and Backspace restores the previous one.
Each write or restore is one undo step. End selects a trailing incomplete
word if there is one. Typing `X` there replaces just the low byte. End
after a complete word on a short row selects a blank cell. Typing in a
blank cell explicitly appends a character. If the preceding word lacks a
high byte, the append supplies a zero before the new character to preserve
alignment. Backspace removes the whole append including that zero.

At a requested unaligned offset outside a complete word, Hex can still show
the raw byte. Decode keeps its decoded instructions and offsets.
See the approved differences in [caret position](ux-deviations.md#h25-01),
[incomplete words](ux-deviations.md#h25-03) and
[Utf-8 glyphs](ux-deviations.md#h25-02).

Alt+F8 during Hex or Decode editing lists As Is and installed XLT tables.
Enter applies the output map immediately and keeps the active edit and
pending digit. Esc closes the chooser without applying its draft. After
Tab, Hex character entry uses the confirmed input map for each new byte.
Earlier edits keep their bytes. F9 saves the transaction. Esc in the
editor discards it and keeps the confirmed display table. The
[edit chooser observation](ux-deviations.md#h03-01) covers Enter in Hex.

The Unicode OEM profile interprets the source as UTF-16LE and converts each
scalar to bytes in the selected numeric code page. Text draws those bytes as
PC console glyphs. Highlight Unicode and press F4 CodePg to edit the five-digit
field. Enter stages the number, F6 stages the other word alignment, and Enter
in the chooser applies both. An invalid number keeps the previous page and
returns to the field after the error is dismissed. Page Down opens the
`No history exists` notice. A keypress dismisses it and keeps the current
number and caret. Esc from the field cancels it, then Esc closes the chooser. Applying this profile aligns the origin to the selected
byte within its current pair when that byte exists. Every converted cell
still refers to the original UTF-16 byte range.

Hiewbie bundles 117 numeric mapping tables and has a UTF-8 encoder for page
65001. The OEM and ANSI aliases use page 437 and page 1252, respectively,
on all hosts. Select a numeric page explicitly to match other locales.
The direct UTF-16 profiles remain available for Unicode rendering.

An optional `hiew.xlt` version 5.40 adds display tables. With `--ini`, look
beside that INI file. Otherwise look in the working directory and then beside
the executable. XLT output bytes use the CP437 console mapping by default.
On Windows, a console using CP866 selects the CP866 glyph mapping instead.
F4 CodePg is unavailable on an XLT entry, as in HIEW 8.63. The
`text.xlt_code_page` setting selects an explicit native single-byte target
code page instead. It changes the output glyph interpretation while retaining
the independent XLT input and case maps. Help (F1) lists F4, F6, F8 and F9 in
HIEW's six-row frame; Native and Detect follow them below.
Invalid table files report an error when opening F8, with the built-in choices still
available. The input and case maps are used by the Text [search](#search)
dialog and by encoded character entry. The output maps are also available in
the F2 block export chooser.

Ctrl+E starts Text editing with the selected source encoding. Type a character
to replace the scalar at the cursor. Insert or Ctrl+B switches between
overwrite and insertion. Insertion permits appending at EOF. A character may
occupy one to four bytes. The editor stages
one undoable edit per keystroke, including a replacement that changes the file
length. Cursor positions are raw byte offsets. Overwriting the final scalar
keeps the caret at that scalar, and Insert permits advancing past it.

The Text edit grid displays raw byte positions. Tab switches to raw Hex entry
for malformed data, control bytes, or editing inside a multibyte scalar.
Character entry requires a complete source character for overwrite and a
character boundary for insertion. UTF-16 also requires the selected word
alignment. The editor reports unrepresentable input and keeps the current
bytes, cursor, and history. Ctrl+Z and Ctrl+Y undo and redo one edit. F9 or
Ctrl+S saves the transaction and Esc discards it. This editing workflow is a
hiewbie addition.

In the browser, use **Edit → Begin editing** in Text or press Ctrl+E when the
browser delivers the shortcut. Type a character directly or open **Edit →
Write character** (F2). The dialog accepts one Unicode scalar, including
characters entered through the system input method. Cancel closes the dialog
and preserves earlier staged edits. Choose **Edit → Switch to insertion** or
press Insert to change placement. Use Hex for raw byte entry. F9 saves to the
browser session. **File → Save a modified copy** exports the current bytes to
a separate file.

### Search

In Hex, a successful search selects the first byte of the match in both
the digits and character columns. Text highlights the matching glyphs.
Decode highlights the matching instruction bytes. A Ctrl+F3 replacement
question marks only the first byte in Hex and Decode. The complete match
still determines where forward repeat resumes.

F7/Ctrl+F opens the search dialog. The Text field uses the current Text
encoding when opened from Text. Hex and Decode start with UTF-8.
F3 toggles exact comparison in the paired prompt’s Text field. By default,
UTF-8 and UTF-16 fold ASCII letters and compare other characters exactly. CP437 and CP866 fold
case pairs representable in the selected page.

In Hex and Decode, F6 selects the encoding of typed text: UTF-8, UTF-16LE,
UTF-16BE. The title shows it as `UTF8`, `U16L` or `U16B`, and the Hex field shows
the bytes of the query. To find `Hello` in the strings of a Windows program, press F7,
F6, type `Hello` and press Enter. F6 works in the Text field, and in a Hex
field that is empty or shows the last query; it then moves to the Text field.
These views find UTF-16 text at even and at odd offsets
([H01-09](ux-deviations.md#h01-09)). The next Search keeps the encoding of the last query.

In Text with UTF-16, F6 selects the absolute offsets where a match can start:
even, odd or both. It starts with the alignment of the view. With `Both`, the
search stops at the nearest match of either alignment ([H01-10](ux-deviations.md#h01-10)).
The key shows the next choice, and the title the current one. F6 is muted for other
encodings and for Hex queries. Search in several files always looks at both alignments.

The browser Search form has the same choices in the lists **Text encoding** and
**UTF-16 offsets**, and F6 selects the next entry. F3 is there for supported
character profiles. Press F1 in that form to inspect its keys. Help explains when a
field is unavailable. Esc returns to the query. The bar under the
dialog displays the shortcuts, and the controls inside the dialog
provide their mouse and Tab alternatives.

In either editor, switching to a different
character encoding keeps the old query available for repeat without
reinterpreting the input as a new pattern.

F8 GoStop returns to the place where Esc stopped the last search. It does not
change the last hit, the pattern or the point where Shift+F7 resumes, so F5
GoLast and F8 GoStop can be used in turn. Hiewbie forgets the place after an
edit, a change of the search area or the decode profile, a new pattern search,
or when the file is opened again. Ctrl+F7 Other and reference searches do not
affect it. The key is gray when there is no place to return to.

F11 Count, or Ctrl+N where the desktop keeps F11, counts the matches of the pattern in the
selected area, File or Block, and shows the total. Enter or Esc returns to Search with the
pattern in place. The cursor, the last hit and the point where Shift+F7 resumes do not change.
Matches do not overlap, as with a repeated forward search, also when the direction is backward.
Masks, encodings and instruction patterns count too. Esc during the count shows the matches so far
and the offset it reached. `search.count` does the same for the last pattern without opening Search
([H01-11](ux-deviations.md#h01-11)).

F9 Bytes replaces the pattern with 16 bytes at the cursor. Press it again for
48 bytes. Alt+S and Alt+Shift+S inside Search take 16 and 48 bytes directly.
Near the end of the file the pattern is shorter. The bytes always go to the
Hex field, also when Search was opened from Text, and nothing is searched
until Enter. The single `Unic:` field cannot hold raw bytes, so F9 is gray
there. `search.open-16-bytes` and `search.open-48-bytes` open Search with the
bytes in place and can be assigned to an [alias](settings.md). Outside Search,
Alt+S opens [Save Copy As](#recovery-copy).

In the paired prompt, F7 Asm opens a nested source field when the current
decode profile has an assembler. F2 OpSize cycles x86 instruction size and
F4 Select enables the encoding chooser.

In **Decode**, press F7, F7, type `*ret*` and press Enter once. This starts
an instruction mask search immediately. Shift+F7 resumes at the next
Decode row after the start of a forward match. Two sequences can overlap.
At the last row, Shift+F7 leaves the hit selected without an alert.
Use F2 in Search before entering Asm to [search backward](ux-deviations.md#h19-01).
Open F7 Asm again to edit the last mask.
The first typed character replaces the prefill. Escape closes Asm without
submitting the draft.

- Match the whole instruction with ASCII case ignored. `*` consumes any
  number of characters, including zero. `?` consumes one. `{abc}` and
  `{a-c}` accept one listed character. `{!abc}` excludes the listed characters.
  An initial `!` reverses the match of that item in a mask such as `!ret*`.
  A bare `!nop` has no wildcard and goes to the assembler.
- Write `nop/ret*` to require consecutive instructions. Spaces next to the
  slash count in a mask. When the only wildcards are the two outer
  asterisks, HIEW looks for one literal substring. For example, `*/ret*`
  looks for the literal text `/ret`. Use `*/ret*/` or `?*/ret*` to require
  a row followed by a return. Consecutive x86 NOPs or INT3s share a
  Decode row in groups of up to 15 identical bytes.
  A final slash ends the sequence. An empty interior
  item cannot match. A set without a closing brace or with an invalid range
  cannot produce a positive match.
- Use one space between operation and operands. Keep the displayed number
  width, commas, printable-byte comments and return separator in mind.
  `mov ax,*` finds both encodings of `mov ax,bx`. `retn 3*` allows the
  trailing separator. `ret?` alone does not. A branch mask can include
  its target indicator. Keys already visible in Decode are reused and new
  destinations receive the next available keys as the scan progresses.
  In an object file a branch matches by the target, name or mark that its row
  shows, as in `call *print*` or `call* --X`.
- A mask replaces the outer draft for this search. Ctrl+Enter forces
  assembly, including for a scale such as `mov eax,[eax+ecx*2]`. Ctrl+J
  delivers the same command in terminals that send LF. In Hex, Enter
  always uses the assembler. Byte replacement keeps its encoded input.
  ARM and AArch64 register lists in braces remain assembly source. In a mask
  braces are always a set, so write `?` for the brace of a list, as in
  `push ?r4*`.

For ordinary assembly, Enter appends the selected or default encoding at the
current checked address to the Hex query and clears the instruction field.
Escape returns to Search and keeps any bytes already appended.
In hiewbie, a query built entirely with Asm can search a slash-separated
instruction sequence. Named SSE and AVX comparisons use the low three or
five predicate bits, respectively. They distinguish quiet and signaling
forms and retain the selected opcode, register operands, and addressing
bytes. A numeric predicate uses all eight stored bits. Manually entered Hex
combined with Asm stays an exact byte query. F6 selects `ByCmd` (instruction
starts) or `ByByte` (every byte).
From an unmapped header, gap, or trailer, the assembler uses the first uniquely
backed, aligned address in an executable mapping in file order as its template.
The search still starts at the selected physical offset and keeps the selected
direction and scope. Encoding choices use the same template, and a mixed Hex
query uses the bytes shown in the preview.
An active x86 search keeps the chosen near or short branch form. It recomputes
that form's displacement at each address, including where a shorter form is
out of range. A branch of a different width does not satisfy the query.
The displacement of a memory operand relative to RIP is recomputed too, so
`mov eax,[140001040]` finds every such instruction that reads this address.
`$` is the address of the instruction that the search tests: `jmps $` finds the
jumps to themselves. In x86 code it works only as a distance, and `mov eax,$` is
refused.
For executable images, every byte in a semantic match must have a unique
file-backed instruction address, and addresses must be consecutive across the
entire sequence. Both directions skip unmapped and ambiguous intervals without
reading their bytes, including large sparse gaps. Reverse `ByCmd` repeats step
back from the previous match's
first instruction. For variable-width x86 this uses bounded decode look-behind,
so it cannot prove the original instruction boundaries. ARM, Thumb and AArch64
`ByCmd` uses aligned instruction addresses. Reverse searches can start inside a
short tail and still find an earlier sequence that fits in the selected range.
Both strides skip Mach-O `LC_DATA_IN_CODE` ranges and `$d` ranges in linked
ARM and AArch64 ELF with automatic interpretation. An ARM search also skips
`$t` ranges, and a Thumb search skips `$a` ranges. An instruction or sequence cannot
cross an annotated data boundary. ELF mapping preparation shares the search
read budget and can be canceled. A miss with incomplete boundary metadata
reports the limitation. Hex search can still find the exact bytes in these ranges.
Editing the document or changing its decode profile, raw base, or selected
image expires the compiled instruction query and its highlight. Open Search
to submit the instruction source again. History keeps the source, selected
encodings, and stepping mode. Reopening or recalling a query assembles its
preview at the current template address and resolves symbols again. The selected x86
branch opcode and displacement width stay fixed. If that form cannot reach
the target from the current address, the preview shows `??` in its displacement
cells. A semantic search still matches the selected form with the exact target
where it can be encoded. Appended instructions follow the selected encoded
lengths. Editing or converting the preview uses the shown Hex bytes and masks
as a byte query. Byte queries retain their usual repeat behavior.
Hex compares raw bytes. The field displays one space after each byte and
Left and Right skip these spaces. A lone final hex digit supplies the high digit
of a byte whose low digit is zero. For example, `4` previews and searches for `40`.
`?` matches any value in one nibble. For example, `A? ?? ?F` matches three bytes. Alt+? inserts a whole-byte wildcard. Text shows it as `?` and Hex
shows it as `??`. A plain `?` typed in Text represents the literal character.
Tab preserves the wildcard and exact bytes when the character encoding can
represent them. Nibble masks and UTF-16 byte masks stay in Hex. Confirming
from Text applies its case setting to the exact bytes in the pattern.
Native history and repeat retain the mask, and the browser accepts the same
Hex syntax. The [Hex replay](evidence/hex-mask-search.cast) shows entry and
repeat. The [field replay](evidence/native-search-wildcard-fields.cast) shows
Tab conversion and a case-insensitive repeat on a generated file.
Tab or Up/Down converts the query to the other representation when possible.
In the Hex field, as in HIEW 8.63, hex digits and `?` enter nibbles and other
characters are held back. The third held-back character since the field was
last empty moves everything typed so far to the Text field as text, with
case comparison off. While the caret is in the Hex field, the Text field
previews every byte as the Hex view's glyph, control and non-ASCII bytes
included (`►` for 10h and `½` for ABh with the default table), and `?` for a
byte with a wildcard nibble. Backspace deletes the digit before the caret.
With Unicode OEM selected in Text, Search presents a single `Unic:` field.
Tab, Up, and Down toggle case comparison and F6 selects even, odd or both
alignments. F7 Asm is unavailable in this prompt. Open Search in Hex to enter
or recall raw byte patterns or assemble instruction patterns.
When opened from Text with an XLT table selected, Text entry encodes PC
console glyphs through the table's input map. Its Hex field shows the exact
encoded bytes. Enter from Text compares the stored bytes through the table's
case map. Enter from Hex compares the bytes directly. The XLT prompt leaves
F3 blank. Switching fields keeps
the raw pattern, including when multiple bytes display as the same glyph.
The retained search keeps its encoding, case comparison, and alignment.
Changing an XLT in Text keeps the selected byte and the case map used by
Shift+F7. A new search uses the current table. See
[H07-06](ux-deviations.md#h07-06) and [H07-07](ux-deviations.md#h07-07).
After Ctrl+Home or Ctrl+End, a forward repeat of a Block search starts at
the first byte of that block ([H07-03](ux-deviations.md#h07-03)).
Query history records accepted matches and misses. A canceled or failed scan
leaves the history unchanged. F7 reopens the last completed query in the
field that submitted it when the profile and scope still match. The draft
keeps the active direction. In Text, reopening an XLT character query under a
different table displays its stored bytes through the active table. The
single-byte As Is view also prefills queries it can display losslessly.
The first valid character input or paste replaces the prefilled query, also
after Tab moves it to the other field.
Move the caret to edit the existing value, or press Page Up to clear it.
Page Down opens history inside the Search frame, as HIEW 8.63 does, even
before the first query. Rows list the patterns, newest first, as bytes from
the Hex field and as text from the Text field. Choosing a history row
restores its direction and scope. A scoped query requires the same marked
block. Explicit history recall
of an XLT character query requires the same translation table and console page.
F2 switches the draft's direction. While the dialog is open, the title shows
the draft's direction and area, as in HIEW 8.63. After Esc the title keeps
the canceled direction and area, and the next Search opens with them, until
a query is accepted. Shift+F7 repeats in the canceled direction and area:
a canceled Block area limits a File query to the marked block, and a
canceled File area widens a Block query to the file. Alt+F7 switches direction in
view mode and updates the arrow in the title. The next prompt inherits that
direction.
With a saved pattern, repeat applies the new direction to the last hit. If
the pattern had no hit, reversing an exhausted search starts from the current
cursor. F5 in the dialog jumps to the most recent accepted pattern hit in the
current document generation. Without a pattern hit, F5 is inactive. F10
switches to **Find in files**. F1 describes the active bindings. Select
an available Help row and press Space to run it. The nested Search assembler
has its own F2, F4, and F6 commands and leaves F10 inactive.

Find in files has contextual Help in setup, file-set review, and results.
Its function bar and Help share the active commands. F8 toggles diagnostics
in review and results. F9 and F10 select the decoder and stepping only for
an instruction query in setup. F9 in completed results opens replacement
review if there are hits. In the replacement workflow, Help offers the input
encoding, file inclusion, and the final confirmation from their respective
panels. Opening that confirmation through Help still requires Y to
write. If any included target has [unverifiable metadata](#recovery-copy),
the question names the risk. N or Esc returns to review. Backups contain
logical bytes and cannot restore hidden entries. To save a separate copy,
edit the file individually and use Alt+S. Esc in Help preserves the draft
or selection.

Ctrl+F3 in a view opens the Search window with a replacement part, as in
HIEW 8.63. The search fields start as in F7 Search, with the last query. Enter
checks the pattern and moves the caret to the same field below the `Replace`
separator. Enter without a pattern closes the window. Tab, Up and Down switch
between Text and Hex in the part that has the caret. F2, F4 and F5 work as in
Search, and F7 Asm appends an instruction to the part with the caret. The
replacement takes whole bytes, so `??` masks are refused, and Enter does
nothing while it is empty.

The second Enter closes the window and starts the run, as in HIEW 8.63
([FK-52](ux-deviations.md#fk-52)). A forward run starts at the first byte in
the view and a backward run at the last one. At each match the cursor moves to
the match and a `Replace` window asks `(Y)es, (N)o, (A)ll ?`; the window keeps
off the row of the match. Y replaces the match, N skips it, A replaces it and
every later match without asking. The next search starts after the whole
match, or before it for a backward search. A replacement overwrites only as
many bytes as it has, and never past the end of the file, so the file length
stays the same: replacing `Line 0` with `X` leaves `Xine 00`, and a longer
replacement also overwrites the bytes after the match. Esc stops the run with
`Aborted by hacker`, then shows `Total replaces: N` if something was
replaced; Enter stops it without the first window. At the end of the file the
run reports the total, or `Target not found` when nothing was replaced, and
closing that window returns to the view before the run.

The run writes the file once, when it ends, through the same save path as F9
Update, with its staging and recovery record. Until then the file on disk is
unchanged; the title shows `W` after the first Y and `U` after the write. The
completed write clears the edit history. If the write fails, the replacements
stay pending in edit mode. Ctrl+Z undoes the entire run, Ctrl+Y restores it,
F9 retries the save and Esc discards the edits. A read-only file or a
file opened with a pending recovery keeps the window open with the reason.
Past 1 MiB of replaced bytes, the limit for pending edits in memory, the
replacements move to a private file in hiewbie's state directory and the run
goes on ([ADR 0017](adr/0017-pending-edit-spill.md)). The file on disk still
changes only at the write when the run ends. The same Undo and Redo keys
work across any number of moves to disk. If the private file cannot be
written, the run stops as Esc does and writes what it replaced. After a
successful write the status row keeps the reason for the stop until the
abort window closes. Dismiss that window to see the total.

If a failed save leaves the run in edit mode, insert, delete and truncate
still work on the pending bytes. The same document supports block copies,
moves, fills and imports wherever their usual commands are available.
Crypt and reviewed HEM writes can cross the memory bound. Each keeps its
own command limits and confirmation rules. Undo and Redo restore the logical
offsets as well as the bytes. The [private file limit](settings.md#pending-edits-on-disk)
defaults to 1 GiB. If both copies of a required segment are damaged,
Undo, Redo or save reports the error and keeps the edits pending.

F9 or Save Copy As then shows [Damaged pending edits](ux-deviations.md#spill-01).
The ranges use inclusive Hex offsets in the current layout. These bytes
keep their original values, including any gaps in a sparse segment.
Insertions, moves and all intact edits stay in place. Left and Right
page through the ranges. Resize to at least 54×13 to see a full page.
Only a fresh Y after the full last page appears confirms the indicated
replacement or copy. Hiding that page suspends confirmation until it
appears again.
Esc or N cancels the save and keeps the edits. Esc back in edit mode
discards them. If the editor stops before the write, the last journaled
changes can be [recovered on reopen](#recovering-unsaved-edits).

The next Ctrl+F3 shows the replacement of the last run, in the Text or Hex
field it was typed in, as HIEW 8.63 does; the search part opens in the same
field. The first character typed replaces it. A replacement canceled before
its run is not kept.

F9 Review in the replacement part opens hiewbie's review of every match
instead: Space excludes a match, F9 and Enter write the included matches with
a recovery copy. The review replaces each whole match, so the file length can
change. Without a match it ends in `Target not found`.

**Moving from earlier hiewbie versions.** The second Enter in Ctrl+F3 now
asks at each match and overwrites in place; the review of every match moved
to F9 Review. Ctrl+F3 no longer opens Replace
in current file. Its Source, Hidden and Recur keys belong to file sets: use F7,
F10 Files and F9 in the results to replace in several files. The Text and Hex
fields replace F3 Encode, and F7 Asm builds instruction patterns. F2 sets the
direction. The Text search folds case as in HIEW; use the Hex field for an
exact match. An empty replacement no longer deletes the matches.

Ctrl+F7 (Other) searches the file for the first byte different from the byte
under the cursor, following the current direction. The saved pattern keeps
its own block scope, repeat position, and GoLast hit. A forward miss from a
nonzero byte selects the last byte in Hex or Decode and reaches EOF in Text.
A forward miss from zero or the blank EOF position opens `None` and puts
logical EOF in the editor title. A backward miss opens `None` at the current position.
Either alert retains the cursor and the displayed rows. Dismissing it restores
the ordinary title without running the key's normal command. Backspace returns
from a move made by Other. Ctrl+F7 runs Other in view mode. In edit mode it
belongs to [CrySet](crypt.md). Alt+F3 opens CryBlk in Hex and Code view
with a completed mark. In edit mode, F7 Crypt opens the Crypt window, or
previews the program at the cursor once one is set. In the Crypt window F11
Trace runs one instruction on the registers without touching the file, and
Plus and Minus move the start line.

In the browser, **Navigate → Find different byte** and the Commands palette
provide Other when Ctrl+F7 is reserved. The browser reports the match or miss
in the status line and includes the logical EOF offset for a zero-byte forward
miss. Escape cancels the scan. Ctrl+F7 keeps the CrySet binding while editing.

A new query scans from the cursor inclusive. Shift+F7 resumes after the
full match when searching forward in the terminal and browser. Without a
previous query it opens Search, as in HIEW 8.63. Ctrl+Enter and Ctrl+R
also repeat in the terminal. In both editors Hex highlights only the first
byte in the digits and character columns. Text highlights the matching
glyphs. Backward byte search starts one byte before the start of the last
hit and can find overlapping matches. Cursor movement and F5 Goto
preserve the repeat point.
Ctrl+Home and Ctrl+End reset repeat to the first possible match position in
the saved direction and scope in both editors. In Text after Ctrl+End,
a fresh F7 starts at the first visible row going forward and at the end
of the file going backward. After a Text match, the title identifies the
selected byte. Up, Down, Page Up and Page Down scroll from the first
visible row and leave the repeat point intact.
Esc during a running byte or masked search stops the scan without accepting
a hit or adding a history entry. After dismissing the notice, Shift+F7
retries that same query in its original direction and area from its
original start. F7 still prefills the last completed query. Canceling an
instruction scan keeps the earlier repeat request. Searches stop at the
boundary without wrapping. See [H07-05](ux-deviations.md#h07-05).

After a backward hit, F7, F2, Esc in either editor makes the next repeat
go forward ([FK-42](ux-deviations.md#fk-42)). F4 switches between File
and Block. The browser also offers **Backward** and **Marked block only**.
Esc keeps direction and area for the next repeat and discards any new
pattern text. Changing to Block limits the repeat to a completed mark.
Changing to File allows hits outside it ([FK-54](ux-deviations.md#fk-54)).
In Text, the title still identifies
the match after Esc, even if the first visible line starts earlier. See the
[paired continuation examples](evidence/search-cross-mode.md#registered-comparison).

Native Search shows an offset and a processing panel while pending. A completed
pattern scan with no match displays the inclusive file or block boundary in
the title above the unchanged view. The bar is full for a forward miss and
empty for a backward miss. A repeat that starts beyond the boundary goes
straight to the alert with the ordinary title. Any key dismisses the alert
and restores the title without moving the cursor. Esc during a scan cancels
it and opens an acknowledgment. Dismissing it leaves the cursor and selection
intact.
Following an edit, repeat keeps the request and starts from the current cursor.
The last accepted match uses blue text on a gray background in Text, both Hex
columns, and the Decode byte column. Text and the ordinary Decode view
show the matched range, including wildcards. Hex selects its first byte.
Text keeps the visible lines in place when a match is
already on screen and shows surrounding lines near the middle for an offscreen
hit. Hex centers successful Search and Other hits even if already visible.
Other uses the view's ordinary cursor or Text origin. When forward Other centers
the final nonzero Hex byte, Backspace restores the previous window even if
the selected byte stayed the same. GoLast restores the saved
pattern highlight. Editing hides the highlight. Changing bytes or reopening
a file resets it.

F4 switches between the file and a completed block. A match must fit entirely
inside the selected range. In the browser, Marked block only also applies to
Instructions. Enter exact Hex bytes to choose an alternate encoding there.
Clearing the mark keeps the saved range for repeat. Finish a different
mark to restart a Block repeat inside the new bounds, from the beginning
for forward search and the end for backward search. File repeat ignores
the new mark. See [H07-04](ux-deviations.md#h07-04).
The engine allows up to 4,096 pattern bytes.
A literal step reads at most 64 KiB, plus at most one byte for UTF-16 case
comparison across a read boundary. Its prefix matcher is linear in the input
length. Masked matching uses a table of at most 128 KiB and at most 512 bytes of
active state. Each step performs at most 65,536 word updates, which limits a
maximum-width mask to 1,024 input bytes per step. The terminal checks for
cancellation between steps.

The full HIEW 8.63 comparison remains in the
[reference comparison](reference/hiew-8.63.md#search-fields-direction-and-continuation).

For headless instruction search, run `hiewbie --search-instructions "jmp 80 / ret"
--raw --arch x86-32 code.bin`. The command prints each match as `Match FO
<hex file offset>+<decimal byte length>` or `No match` if the scan completes
without one. It leaves the file unchanged. It uses the active x86-16/32/64 or
AArch64 profile. The command line and the browser's Instructions field
accept assembly source and [instruction masks](evidence/code-assembly-search-acceptance.md#decode-instruction-masks).
They prefer the first encoding of valid assembly, including scaled addressing.
For example, `hiewbie --search-instructions '*ret*' --search-limit 6 --raw --arch x86-16 code.bin`
prints the actual byte width of each return. Quote masks to keep the shell
from expanding them.
For a mapped file, `--entry` or `--offset` can set a file-backed starting address.

`--search-by-byte` tries every byte. `--search-backward` reverses direction.
`--search-range START:END` restricts the scan to a half-open range of physical
file offsets, written in hexadecimal or with `t` for decimal. By default the
search starts at the first byte in scope, or the last byte for a backward search.
`--offset`, `--entry`, and `--end` select an explicit starting point.
`--search-limit N` accepts a decimal count from 1 to 64 and uses the same repeat
rules as the editor. The default is one match. Interrupt the command with
Ctrl+C to stop a long scan.

The [consolidated acceptance trace](evidence/code-assembly-search-acceptance.md)
records the H19 reference boundary and the shared native, headless, browser,
Unix PTY, and Windows ConPTY search evidence.

### Blocks

In Hex and Code view, `*` starts a mark at the cursor. Movement tracks the
other endpoint in either direction. The counter shows the live length in
hexadecimal and decimal. A second `*` fixes the inclusive range. A third
clears it. Esc cancels an active mark. `[` and `]` jump to the first and last
byte; while a mark is active, `[` returns to where marking started and `]`
keeps the cursor. Alt+`*` moves the endpoint of a fixed block nearer to the
cursor, and a tie moves the last byte. A live mark continues to track
movement. Ctrl+`*` or Ctrl+K marks the whole nonempty file without
moving the cursor. Use Ctrl+K if the terminal discards Ctrl on Multiply.
`block.shift-back` and `block.shift-forward` in Commands move a fixed mark by
one Hex row. No byte changes, and a shift across a file end is refused.
[Later keys](settings.md#later-keys) put them on Shift+Up and Shift+Down.
Switching to Text or entering edit mode fixes a live mark.

Alt+F2 opens FilBlk for a fixed, writable Hex or Code block. Input starts in
Hex. The last completed pattern is shown again on reopening. Type or paste to
replace it, or move the caret to edit the existing bytes. Tab switches to the
ASCII field, which uses CP437 in this form. The fields show the same bytes. Hex
spaces are ignored and an unmatched high digit uses a zero low digit. F7 assembles one instruction at a time into the pattern, up to
the same 20-byte limit. The nested prompt stays open after each instruction.
Esc returns from the assembler or cancels the pattern form.

F5 `Random` fills the block with random bytes instead and asks nothing, because
Ctrl+Z takes them back. The document keeps a seed and not the bytes, so a block of any
size takes no time, and Undo, Redo, F9 and a recovered draft have the same bytes. The
generator is SplitMix64, which is not made for secrets or for erasing data. The command
`block.fill-random` takes the seed. A macro with it gives the same bytes on
every replay.

Enter repeats the nonempty pattern from the first marked byte, stopping at the
inclusive last byte. The file length is preserved. Esc cancels the bounded
range check before publication. A changed result stages one undoable edit.
Use F9 to save or Esc to discard after staging. HIEW returns to viewing on
Enter. Hiewbie retains its standard edit transaction until save or discard.

Shift+F5 CpyBlk and Shift+F6 MovBlk use the fixed block and the current file
position in Hex or Decode view. Insert toggles placement before opening the
confirmation. Insert or Ctrl+B also switches placement inside the confirmation.
Y or Enter stages one edit. N or Esc preserves the mark and bytes. Undo and redo apply
to the whole transfer. F9 writes the result. F1 opens Help from the transfer
and length-change confirmations. Close Help before choosing the confirmation
key. Closing Help restores the same placement or pending length change.

An overwrite copies the starting bytes and must fit inside the file. For an
overwrite move, delete only the portion of the original block outside the
destination, and put the cursor at the block's surviving start. Insertion
moves keep the original cursor position. An insertion into the moving block,
including its end boundary, leaves the document unchanged. Successful
transfers clear the mark and invalidate positions tied to the old layout.

The browser exposes the same structural transaction from F2 **PutBlk** and the
command catalog. Insert switches Hex overwrite/insertion, the form stages a
bounded repeated-byte insertion or checked deletion, and F10 confirms truncation
at the cursor. Shift+F2 confirms fixed-block deletion. Shift+F5/Shift+F6 open a
copy/move review with explicit Insert or Overwrite placement; validation yields
through the file worker, Apply publishes one undoable edit, and cancellation or
a rejected range leaves bytes and Undo/Redo unchanged. F9 streams the exact
logical document as a separate download even when its length changed.

Ctrl+U or Alt+J opens the browser **Pending patches** review for the current
generation. Original and current offsets and lengths remain separate, including
insertions and deletions. The selected range shows bounded source/current byte
previews and can be visited without dropping the review. **Take back** restores the original
bytes of the selected range as one step of Undo. **Export .hbp** advances
the shared `PatchEncoder` in bounded worker steps; Esc, a stale generation, or an
invalid original range produces no download. The selected `File` remains
unchanged, and a pending export remains attached to its originating browser file
session across a session switch.

F2 opens Write block in Hex and Decode. With a fixed block in Text, run
`block.export` from the command catalog. Enter accepts the path and output
offset, then opens the table chooser. Tab and Shift+Tab move between fields. A blank offset is
zero, a number is an absolute file position, and `*` appends. **As Is** is
the default and writes the raw logical bytes. Select a named XLT to apply
its output map to each byte of the marked range. The result has the same
length. The chooser warns if the map can merge distinct source bytes.
**Unicode OEM/Even** decodes UTF-16LE starting at the first selected byte
and writes the Windows system OEM code page, with CP437 as the portable
fallback. The first pair can start at an odd file offset. An incomplete
word, malformed UTF-16LE, or unmappable character cancels the export before
publication. The selected output offset still counts bytes.
In Hex and Decode, **Utf-8** writes the exact selected bytes, including NULs
and invalid UTF-8. See the [binary output comparison](evidence/block-output-rows.md).
From Text, select **Utf-8** to export the marked range using the captured
encoding, XLT display map, or aligned UTF-16 profile. The output preserves
decoded line endings and NULs. A split code unit, malformed sequence, or
incomplete character cancels the conversion before publication. Select
**As Is** for a raw export of such a range.

In native Write block, press F9 in the File field to choose an existing file.
F1 or Ctrl+G opens Help, where Space on **Files** runs the same command.
The picker starts in the draft path's parent when that directory exists.
Enter in the picker fills the File field. Escape restores the form and
caret. Continue through the offset and table fields to publish the export.

F8 `Xor` in the File or Offset field combines the block with the file: each byte of the
file from the offset on becomes its value XOR the byte of the block. The row of the offset
then says `XOR with the bytes of the file`. Enter in the Offset field asks about the file at once, because
XOR uses the raw bytes and no table. It needs an existing file that has bytes for the
whole block, so `*` and a new file are refused. The same export again restores
the file.

An existing destination requires Y in a question that names the file and the
table. N or Esc returns to the form. Existing bytes
outside the destination span are preserved. An output offset past EOF
creates a zero-filled gap. Esc from the table chooser returns to the offset
field. Esc during staging cancels the export before commit. Export is
available for a read-only source and requires a distinct regular output file.

In Hex or Decode view, Ctrl+Insert puts the bytes of a fixed block on the clipboard as hex
digits, `41 80 E0 0A`, in rows of 16. Hex edit takes them back. Shift+Delete copies the
characters that Hex shows for the block, as in HIEW 8.63. Tabs and line breaks stay what
they are. Both take up to 1 MiB and are in F1 `/` as `block.copy-bytes` and
`block.copy-text`, for keyboards without these keys. The clipboard is the one of
[Screen export](#screen-export), also in an SSH session.

Shift+F4 PrtBlk, also available as `block.print`, prints a fixed block in Hex
or Decode view to a separate file. The rows are those of the view: its local
addresses or file offsets, its base, its names and comments and its keys. They
have all bytes and the complete operands, whatever the width of the terminal or
of the opcode column is. A hidden opcode column stays hidden. As in HIEW 8.63, a name has its own
line above the row, the last instruction is whole when the block ends inside it,
and only rows on the screen have a key. Hex prints rows of 16 bytes, and the
cells outside the block are blank. With a Unicode OEM table they have the words and the
characters of the view. The file is UTF-8 text with CRLF
([BLK-02](ux-deviations.md#blk-02)). The prompt follows HIEW: its lower frame shows the
working directory, against which a relative path resolves, and F9 Files
chooses an output file. Enter accepts the output path. Confirming an existing
file replaces the whole output. The name `*` puts the printed text on the
clipboard instead, up to 16 MiB, as the prompt's title says. The original
source and its modification time are preserved. Esc cancels before
publication.

Ctrl+F2 GetBlk in Hex or Decode view imports a range from a distinct
regular file. As in HIEW 8.63, it is gray until a block has been marked. Enter accepts the source path, absolute hexadecimal offset,
and hexadecimal length in sequence before showing a review. A blank offset
starts at zero. A blank length reads to the end of the source. Insert or Ctrl+B
switches between overwriting the destination span and inserting at the
initial cursor position. An empty source range or an out-of-range overwrite
is rejected. Loading data into an empty destination requires insertion.

F8 `Xor` switches to a third placement: each byte from the cursor on becomes its value
XOR the byte of the source. The length of the file stays, and a source range
that goes past its end is refused. The same import again restores the bytes. F8 or
Insert ends it.

The Read block window holds the destination and placement, the three
fields and one row for the units, the review or an error. F1 lists its keys.

Leaving a clean file with a completed mark retains its file identity and
marked range for the next file. In Read block, select the placement and then
press F2 PrevBlk or choose PrevBlk in F1 Help and press Space. Review shows the source file, exact
range, size, and destination. The import rejects a replaced or changed source
and source aliases of the current file. Visiting another file replaces the
previous capture. Marks in progress are excluded.

The review shows source bounds, source file size, and the destination
position and placement. Enter copies the source in bounded slices into a
private temporary file. Esc cancels the copy before the edit is staged.
Once staged, Ctrl+Z/Y undo or redo the entire import. F9 saves the document
and Esc discards the edit transaction. The retained bytes come from the
reviewed snapshot even if the import source changes later.

## Names, comments, and saved bookmarks

In Hex and Decode, F12 opens Names, Shift+F12 sets a name, and `;` sets a comment.
As in HIEW 8.63, Alt+F12 shows `AddNam` unavailable and does nothing. Hex also
provides Alt+M for coloring the completed block or current byte, and Alt+N for
following the next active color mark.
Alt+M opens HIEW's attribute palette; the arrows choose a background and a
foreground and Enter applies any of the 256 attributes. One other than the
four [named colors](annotations.md#commands) saves as
[sidecar version 4](annotations.md#sidecar-contract). The named command
`annotations.set-color` takes a name or two hexadecimal digits, as in
`{"color": "4F"}`.
Accepting a color releases the completed block. Escape keeps the selection.
Clear an existing name or comment and press Enter to remove only that entry.
Names is HIEW's list, with HIEW's keys: F2 shows names, comments or both, F3
to F5 sort, F6 shifts the selected name or comment and those after it, F8
clears them, F9 filters with `*` and `?`, typed letters select an entry and
Enter follows it when it has a file offset. Names and Decode mark names
in a zero-filled range with `[virtual]`. Enter on such a row reports
that there is no file offset. F10 Load and F11 Store read and write a binary `.names`
file, F12 Import and Shift+F12 Export a NAMET file, each through HIEW's path
prompt, which offers the document path and lists the directory with F9.
F12 asks for a distance and reports the lines it skips, which the arrows
and page keys scroll when they do not fit; Shift+F12 asks before it
replaces a file. Opening a file without a sidecar asks about the
`<file>.names` beside it, as the `autoload_names` [setting](settings.md)
chooses. The
[annotation commands](annotations.md#commands) list each key. Ctrl+F10 writes the
[revision-bound annotation sidecar](annotations.md). Ctrl+F2 in Names shows every
entry, names and comments only, or color marks only. Ctrl+F3 explicitly
opts the current file into persisting its eight screen slots per view, Ctrl+F4
keeps the entries of a sidecar for another revision and Ctrl+F5 moves the
selected entry to the cursor. Ctrl+F6 opens a window with the selected entry,
its source, its address and its file offset. For a name it adds the names that the
file has there.

A name is an alias. It changes neither the file nor its export and symbol
tables. Decode and Hex show it before the export name. After the alias is removed,
they show the export name of a PE, NE, LE or LX file or the symbol of a Mach-O file
again. Imports and the symbols of other formats have no name of their own there. When
the file has names for the address,
Shift+F12 shows up to three of them above the field:

```text
╔═══════════════ Name at offset .00401090 ═══════════════╗
║ Export: Alpha                                          ║
║ Export: Zeta                                           ║
║ User-defined name:                                     ║
║ Shape_Draw░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░ ║
╚════════════════════════════════════════════════════════╝
```

These are exports, imports and debug symbols. In a terminal with fewer than ten
rows the names give way to the field. F9 and the typed letters in Names find the
entry of a name by them too, and Goto accepts each of them. A comment or a color
mark has no names of the file.
Use F1 and Space to run the selected enabled action in Names or in a linker
map review. The name and comment prompts follow HIEW: the title shows the
address as the title of the view does, and they have no Help or other function
keys. A new name or comment uses the file offset domain.

## Analysis contexts

F8/Ctrl+O opens executable metadata. In the PE summary, F4 GoHdr follows the
PE signature, F5 Entry follows the entry point, and F6 ObjTbl opens the section
table on the section containing the cursor. When no checked section contains
the byte, the first row is selected and the footer reads `Offset out`; F8
Delete removes that label until ObjTbl closes, as in HIEW.
The last row of every header window, below a line, names the decoder that
Decode uses for the file: `x86-64 (built-in)`, `riscv.riscv` for a decoder of a
plugin, or `Unavailable` ([DEC-02](ux-deviations.md#dec-02)).
Enter in ObjTbl follows the selected section's file bytes. In Hex and Decode, these
jumps put the target on the first row, also when it is already visible. F8 OldHdr replaces the summary with the DOS stub
header, also when DOS could not load the stub. The panel lists the stored
words and computes the overlay length and entry offset from them in 32 bits;
GoOvr, Image and Entry stay gray when that offset lies past the end of the
file. F8 NewHdr returns, and Escape closes it. F3 Edit opens HIEW's DOS
header list with the same keys as the PE header list below. F3 on `Bytes on
last page` or `Pages in file` sets both words from the file length in
512-byte pages, and Alt+F3 edits either word as a number. F9 Update stages
the words ([H21-20](ux-deviations.md#h21-20)), and Escape returns to the
panel without them. F3 in the DOS stub of an NE, LE or LX image opens the
same list.
Escape returns one level at a time. F1 opens contextual Help, H opens numeric
header fields and Alt+F9 toggles the timestamp between local time and UTC when
the host supplies a local offset. The summary labels the explicit UTC mode
beside the timestamp. Subsystems use HIEW's names (GUI, Console, EFI app and so
on) and show other values in decimal in parentheses. When bytes follow the last
section's stored data, an Overlay row gives their offset and their size in hex,
in decimal and in Kb, Mb or Gb with three truncated decimals. The compact
layout shows one column below 74 cells.

In the PE summary, F2 Flags shows the set bits of Characteristics and
DllCharacteristics, and F3 Edit lists the header fields. In that list F3 or a
typed character edits the selected value, a flag field opens a bit editor where
F2 inverts a bit, and Machine and Subsystem open a name list. F3 on Checksum
calculates it. F4 restores the stored value of the row, F5 switches between
file and header-relative offsets, and Alt+F3 edits any row as a hexadecimal
number. In the summary, Alt+F5 ImBase opens the same list with the image base
ready to edit ([HDR-24](ux-deviations.md#hdr-24)). F10 Dir in the summary opens the
[data directories](#pe-data-directories), whose RVA and size change in the same
way. ImBase changes only the header
field, four bytes in PE32 and eight in PE32+. Hiewbie applies no relocations
and updates neither the checksum nor a signature. After F9 Update the addresses
in the view follow the new base, and Ctrl+Z restores the old one. The Base
command (Ctrl+F5) changes only how addresses are shown. In ObjTbl, F2 shows the
section's attribute bits, F3 edits the selected header, F4 adds one after the
last section, F5 and F6 shift the RVA or file offset of this and later rows, F7
clears a row and F8 deletes it; F11 and F12 move it up or down. When the table
is full and the header area has room to grow by one FileAlignment unit, F4
offers to expand it. F9 Update stages the list or table as one undoable edit.
From the list of header fields it returns to the view, where F9 saves it as for
any byte edit. From the section table it returns to the summary. Close the
summary with Escape first: F9 in it opens the exports
([H21-12](ux-deviations.md#h21-12)). Escape or Enter on a changed table asks
whether to keep it ([H21-14](ux-deviations.md#h21-14)). These actions need a
writable document.

In the PE fields, file ranges, structure records, and symbol list, F1 or
Ctrl+G opens Help for that page. Space runs the selected enabled
function through the same checks as its key. Escape closes Help at the
current row. A separate Escape returns to the PE summary.

For other supported formats, F5 follows the entry point. F5 in a Mach-O header
also switches to Decode, as HIEW does; ELF and TE entries keep the current
view, except from Code to a [function descriptor](#function-descriptors) that leads
to no code. The TE header window is HIEW's: machine, section count, subsystem,
stripped size, entry point, base of code, image base and the base relocation
and debug directories as `RVA[size]`. A file whose entry point names a function
descriptor has two more rows. HIEW 8.63 opens only i386 TE images;
hiewbie also opens x86-64, ARM, ARM64 and unknown machines
([TE-01](ux-deviations.md#te-01), [TE-02](ux-deviations.md#te-02)). F6
ObjTbl opens HIEW's section table over the header, on the section that
contains the cursor. Its Offset column is the stored raw pointer less the
bytes that the TE header stripped, which is the section's offset in the
file. F2 explains the selected section's characteristics and Enter goes to
its first byte. Fields and Import are on Alt+F4 and Alt+F7, and F9 lists
exports.

A section name that is longer than its column ends in `►`, for example `.text$o►` in an
object file. The row above the function bar has the full name of the selected section then.
This is the same in the section tables of ELF and Mach-O files
([HDR-34](ux-deviations.md#hdr-34)).

A COFF object file, as MSVC, clang-cl and MinGW write it, opens with `COFF` in
the title ([HDR-33](ux-deviations.md#hdr-33)). The same is true of the `/bigobj`
form. An object has no addresses yet, so all rows show file offsets. F8 opens the
PE header window with the rows of the COFF header. F6 ObjTbl lists the sections,
and Enter goes to the bytes of a section. `.bss` has none. F7 lists the symbols
that other files define, and F8 all symbols. F5 is gray, because an object has no
entry point. Alt+F4 lists the header fields, and Alt+F9 toggles UTC. The first
4,095 sections are listed, and a branch in a later one shows `X`. Branches in the
i386 objects of DJGPP, which NASM writes with `-f coff`, are read by the rules of
that compiler: their bytes already include the place of the target.

An object file has no signature. A file whose tables do not agree with its
header stays raw. Members of `.lib` files are not listed.

A file that starts with `VZ` but whose TE header fails its checks keeps the TE
window ([HDR-05](ux-deviations.md#hdr-05)). The window shows what the file
stores: `??` marks each byte past the end of the file, a value that fails its
own check stays in red, and the status row gives the parser's message. F5
goes to the entry when the entry and the stripped size are valid and the
entry falls inside the file. F6 lists every declared section header, with
`??` for headers past the end, but maps none, so Enter does nothing there.
Alt+F4, Alt+F7 and F9 need the checked image and stay gray. Each gray key says
why on the status row. Hex, Decode, addresses and edits still treat the file
as raw bytes.

An MZ file whose `e_lfanew` points to a stored `PE\0\0` but whose PE header
fails its checks keeps the PE window in the same way, whether or not its DOS
header passes its checks. Behind a valid DOS stub the file stays a DOS program
for addresses, Decode and edits; F8 opens the PE window and its status row
gives the PE parser's message, and H, T, N and G open the DOS program's own
pages. The window has HIEW's Overlay row, `????????[????????]` when a
section header it needs is not stored
([HDR-07](ux-deviations.md#hdr-07)), above the `Decoder` row. F2 Flags explains the
header flags when all three are valid, F4 GoHdr goes to the signature, F5
follows an entry point that falls in the stored headers or in a section whose
data the file stores, and F8 OldHdr opens HIEW's stub panel over the stored
DOS header, with the PE parser's message on the status row
([HDR-06](ux-deviations.md#hdr-06)). F6 lists every
declared section header with `??` for missing bytes; F2 there explains valid
characteristics, and Enter does nothing. F3 Edit and the directory pages
(F7, F9 to F12 and Alt+F6) need the checked image and stay gray.

When the section table of a PE, as its header declares it, ends past
`SizeOfHeaders`, opening the file first shows HIEW's alert `Sections count
strange` over a blank screen, with only the file name on the title row
([HDR-08](ux-deviations.md#hdr-08)). HIEW reads a header byte past the end of
the file as zero for this check, and so does hiewbie. Any key closes the
alert and does nothing else. The status row then gives the strict parser's
message when it refused the header. Alt+F4 ReLoad shows the alert again over
the view, which keeps its title row and scroll column; Ctrl+F4 ReRead does
not.

HIEW's other alerts on opening a damaged file follow the same rule, in
HIEW's order, under HIEW's measured conditions
([HDR-09](ux-deviations.md#hdr-09) to [HDR-23](ux-deviations.md#hdr-23)):
`Unknow header magic` for a PE optional header magic other than 10Bh and
20Bh; `Import: Invalid data` under the progress window `Preparing
import...`, `Read error` and `Read errors: N` under `Preparing resource...`,
and `Tls: Read error`, for a PE table that maps to no stored byte; `???
Extra level`, also under `Preparing resource...`, for a resource tree deeper
than three levels; `Invalid phentsize` and `Invalid shentsize` for an ELF
program or section header entry size other than 0 and the class's; `Symbol
section N load failed`, after `SymTbl: not enough memory` or `StrTbl: not
enough memory`, for an ELF symbol or string table that cannot load; `Segment
table: Read error` for an NE segment table past the end of the file;
`LoadCommands not enough memory` and `LC index N out sizeofcmds` for a thin
Mach-O; and `FatArch: not enough memory` for a universal file whose member
table is too large. Each key closes one alert. After the last one the status
row gives the strict parser's message, else the parser's message about the
first table an alert names. Enter on a member of a universal table shows
`Offset out file` when the member starts less than 80h bytes before the end
of the file, `Macho magic X is not support` when it has no Mach-O magic, and
the load command alerts; a key closes the alert and the member is read as
before ([MACHO-04](ux-deviations.md#macho-04) to
[MACHO-07](ux-deviations.md#macho-07)).

The browser shows the same open alerts, in the same order, one at a time in
a dialog over the first view; any key closes one, and the parser's message
then stays on its status row. Reload shows them again. Choosing a universal
member in the browser's Header panel shows no member alert
([open alerts in the browser](ux-deviations.md#open-alerts-in-the-browser)).

A file that starts with `\x7FELF` but whose ELF header fails its checks keeps
the ELF window in the same way. F4 PrgTbl and F6 SecTbl list every header
that a stored table declares, with `??` for missing bytes and the section
names that a stored name table gives, and map none. F5 follows an entry
point inside a stored `PT_LOAD` segment. F3 Edit, F7 Librar, F8 SymTbl, F9
Export and the Alt pages need the checked image and stay gray, as do F3,
GoLink and GoInfo in the tables.

A thin Mach-O file whose header fails its checks keeps the Mach-O window in
the same way. F10 LdCmd lists the stored load commands and Enter goes to the
selected command's bytes. F6 SecTbl and F11 SegTbl list the section and
segment headers that those commands store, with `??` for missing bytes and
failing values in red, and map none; F2 there explains a stored flags value. F5 follows an `LC_MAIN`
entry inside the stored bytes of the only `__TEXT` segment, in the current
mode. F3 Edit, F7 SymTbl, F9 Export and the Alt pages need the checked image
and stay gray.

A universal file that fails its checks opens that window over the first
member whose directory row passes its checks and whose bytes hold a thin
Mach-O header. S lists the stored directory rows with `??` and red cells,
and Enter reads the chosen member and moves to its first byte. When no
member has a header to read, F8 opens the member table alone, and Esc
closes it. A Java class file, which shares the universal magic, has no
executable header and opens HIEW's MZ window
([MACHO-03](ux-deviations.md#macho-03)).

An MZ file whose DOS header fails its checks opens HIEW's MZ window over the
stored words, with `??` for missing bytes, failing words in red and the
parser's message on the status row. GoOvr, Image and Entry are gray when a
word that locates their target is missing or fails its check. F3 Edit opens
the DOS header list when the file stores the whole 28-byte header.

An MZ file whose `e_lfanew` names a stored `NE` header that fails its checks
keeps the NE window in the same way, whether or not its DOS header passes
its checks. F6 SegTbl lists every stored segment descriptor with `??` for
missing bytes and failing values in red; its rows map nothing, so Enter
stays. F2 Flags explains valid flags, F4 GoHdr goes to the signature,
Ctrl+F2 SegRaw to the stored segment table, F5 follows CS:IP inside the
stored data of a plain segment in the current mode, and F8 OldHdr opens the
stub panel with the NE parser's message, as for PE. F3 Edit, F7 ModRef, F9 Export and F10 SelfLd need the checked image and
stay gray.

An MZ file whose `e_lfanew` names a stored `LE` or `LX` header that fails its
checks keeps the LE or LX window in the same way. F6 ObjTbl lists every
stored object row with `??` for missing bytes and failing values in red; its
rows map nothing, so Enter stays. F2 Flags explains valid flags, F4 GoHdr
goes to the signature, F5 follows the entry inside the stored data of a code
object's legal page in the current mode, and F8 OldHdr opens the stub panel
with the parser's message. F3 Edit, F7 Import and F9 Export need the checked
image and stay gray.

ELF and Mach-O headers use the HIEW 8.63 keys. F3 Edit opens the header list
described below. In ELF, F4 PrgTbl lists the program headers, F6 SecTbl the
section headers, and F8 SymTbl the stored symbol table entries. F4 does
nothing in a file without program headers. SecTbl adds F6 GoLink and F7 GoInfo,
which select the section that `sh_link` or `sh_info` names. In Mach-O, F2 Flags
explains the header flags, F4 GoHdr goes to the header bytes, F6 SecTbl lists
the sections, F7 SymTbl the `nlist` entries that `LC_SYMTAB` stores, F10 LdCmd
the load commands, and F11 SegTbl the segment commands. In SecTbl and SegTbl, F2 explains the selected
row's flags, and F11 and F6 switch between the two tables. In every table, F3
edits the selected row's fields and Enter follows the row to its stored file
offset, as HIEW does, even when the row stores no bytes. A table opens on the
row that contains the cursor; `Offset out` in its bottom border means that no
row does.

F3 Edit in the ELF, Mach-O, NE, LE, LX and NetWare windows opens HIEW's
header list for the format, with the keys of the PE header list
([evidence](evidence/hiew-8.63-windows-header-lists.json)). ELF lists the
signature, class, data encoding and version bytes, then the fields from Type
to the string table index at the offsets of its class. Mach-O lists the words
after the magic: CPU type, Machine, Type, the load command count and size,
Module flags and, in a 64-bit header, the reserved word. NE lists the 34
fields of its header, LE and LX the 47 fields of the linear header, and
NetWare the 23 fixed fields from the module version to the module flags.
File class, Data encoding, Type and Machine in ELF, CPU type and OS type in
LE and LX, OS type in NE and Type in NetWare open HIEW's name lists; a flag
field opens the bit editor and any other row the value editor. A value
without a name shows its decimal code in parentheses, such as `00B7/(183)`.
A big-endian ELF or Mach-O header lists the values in the file's byte order
and stores them so ([ELF-02](ux-deviations.md#elf-02)). F9 Update stages the
changed fields as one undoable edit and returns to the view, where F9 saves
them. The H field list keeps hiewbie's reviewed prompt on F3 for every parsed
numeric field.

The ELF header window is HIEW's: sixteen rows from the file class to the
section name string table index, with the values in one column. A file whose entry
point names a [function descriptor](#function-descriptors) has two more. A 64-bit
entry point or table offset starts nine columns earlier, so that its low half
lines up with the other values. HIEW names types 0 to 4 and shows other types
in decimal in parentheses. HIEW 8.63 opens only Intel 386, x86-64 and ARM
files with little-endian data; hiewbie also names other machines
([ELF-01](ux-deviations.md#elf-01)) and reads big-endian files
([ELF-02](ux-deviations.md#elf-02)). PrgTbl, SecTbl, Librar and SymTbl open
over the header. F1 Help lists the image's coverage notes.

F7 Librar opens **Need library**. The first row shows the interpreter path
from `PT_INTERP` or `[No interpreter]`. The remaining rows follow the order
of the `DT_NEEDED` entries. As in HIEW, an unavailable name table gives
an index such as `Idx0_1`, and a bad reference in a readable table gives
`*BADPTR*`. A **►** marks a clipped name. Browse with Up and Down. Enter
and Escape both return to the ELF header with the file cursor unchanged.

The Mach-O header window is HIEW's: one column with the magic, CPU, CPU
subtype (Machine), file type, load command count and size, flags and, in a
64-bit header, the reserved word. HIEW names only the x86 `ALL` subtype and
file types 1 to 0Bh; other values appear in hex. HIEW 8.63 opens only x86 and
x86-64 Mach-O files; hiewbie also names other CPU types, such as ARM64
([MACHO-01](ux-deviations.md#macho-01)). F2 Flags lists the set flags over
the header, from the highest bit, the upper half of the word on the left.
F10 LdCmd lists the command names over the header, as wide as the longest
name; an unknown type appears in hex without the `LC_REQ_DYLD` bit. Enter
follows the selected command to its own bytes. SecTbl, SegTbl and their flag
views also open over the header. F1 Help lists the image's
coverage notes and the S, G, N and T keys, which the window does not show.

In a universal Mach-O, S lists the members over the header in the table HIEW
8.63 shows only before its first screen: offset, size, alignment, CPU type
and subtype, with the CPU names of the header window
([MACHO-02](ux-deviations.md#macho-02)). The table opens on the member in
view. Enter switches to the selected member and returns to its header; Esc
returns without a change. In any other file S reports that the file is not a
universal Mach-O.

SymTbl shows every stored entry, including the reserved null entry, unnamed
entries, and entries that the parsed symbol list leaves out, as HIEW does.
ELF32 rows show the symbol table section, number, name, value, size, binding,
type, and section index; ELF64 rows leave out value and size. Mach-O rows show
the number, type, section, descriptor, value, and name. Enter follows an entry
that is also a parsed symbol, the same as Enter in N; for any other entry it
says that N lists the parsed symbols. SymTbl is disabled when the image has no
`SHT_SYMTAB` or `SHT_DYNSYM` section, or no `LC_SYMTAB` command. F9 Filter
takes a name mask with `*` and `?` and ignores the case of ASCII letters. The
lower border shows the mask, an empty field shows every entry again, and the
mask ends with the window ([HDR-27](ux-deviations.md#hdr-27)). An ELF entry
whose name cannot be read shows `*BADPTR*`, and a Mach-O entry shows `nstrx_`
and its string index, as in HIEW. A Mach-O name that does not fit ends in `>`.
When the table cannot be read, SymTbl and Librar stay empty and the status row
gives the reason.

Hiewbie's own lists stay on modified keys: Alt+F4 Fields, Alt+F6
Region and Alt+F7 Import. F9 Export and S slices are hiewbie additions. This
replaces the earlier hiewbie keys F4 Fields, F6 Region, F7 Import and, in ELF,
F8 Header. Alt+F4 lists every parsed header field in HIEW's magenta field
list, as its PE and ELF F3 editors draw it, in file order: file offset, name,
and the value as `hex/decimal` by its width, `hi`lo` for eight bytes, or text
for a zero-padded name ([HDR-01](ux-deviations.md#hdr-01)). A value too
long for its column ends in `►`. Enter goes to the field's bytes and F3 edits
the selected numeric field. PE uses the same list for H. Alt+F6 lists the load regions in the Mach-O section table frame
over the header: name, memory address and size, file offset and size, and
`rwx` protection ([HDR-02](ux-deviations.md#hdr-02)). It opens on the region
that holds the cursor, `Offset out` in its bottom border means that none does,
and Enter goes to the selected region's file bytes.

G opens the file ranges in the same table over any header window, PE
included ([HDR-03](ux-deviations.md#hdr-03)). Each row shows where the range
starts (`FO` file offset, `VA` zero-fill address, `LM` offset in the DOS load
module, `DS` offset in NetWare data), its size and what it holds. Enter goes
to the range's file bytes, and F2 Block or B marks them as a block. The bottom
border reads `Incomplete` when the inventory does not classify every byte.

Enter in Region follows the selected backed range, and Enter in S selects a
slice. Escape from a flags view returns to its table, Escape from a list or
table returns to the header, and a second Escape closes it. In ELF, Mach-O,
and TE metadata, F1 or Ctrl+G opens contextual Help. Press Space on a function
command to run it through the same checks as its key. Entry is disabled when
the image declares no supported entry point. Escape from Help keeps the
current metadata page and selected row.
On the PE summary, F7 needs an ordinary or delay import with a stored
lookup entry. A bound DLL or an IAT directory alone leaves F7 gray. F9
needs a nonzero export address slot, including one exported by ordinal.
Both keys stay on the summary when gray. F10 still shows the directory
inventory and N lists the available symbols and dependencies. A table
with a zero size can still have checked records. For exports with no
declared extent use R to inspect the address record. Enter cannot tell a
target from a forwarder in that case.

F7 lists parsed imports (Alt+F7 in ELF, Mach-O and TE), F9 exports, and N all
parsed entries. PE imports and exports use the
[HIEW 8.63 lists](reference/hiew-8.63.md#pe-import-and-export-lists). The other
pages show the number, kind, target and name of each entry in the same frame,
with the first coverage note in the bottom border. These pages load
symbols lazily. Enter dispatches `navigate.symbol`; R dispatches
`navigate.symbol-record`. Filtered rows retain their global entry indices, which
are tied to the current document generation and selected image. Indices are not
persistent identifiers across edits or slice changes. The shared PE symbol target is the local
IAT pointer slot. Runtime targets in external modules are unresolved. Unsupported loader
tables appear in coverage notes; an empty parsed list does not establish the
absence of runtime imports/exports. `--symbols`, `--imports` and `--exports`
provide bounded headless equivalents and print every note.

Each row of PE Imports has the hint or the ordinal, the function name and the
DLL. A cut name ends in `→`, and `║` before the DLL marks a delay import. As in
HIEW, a delay import shows a zero hint and no name for an ordinal.

`Info` opens a window with the stored fields of the selected row: the full name
and DLL, the target, the file range of the record, the details with the stored
hint, and the parser's notes about damaged tables
([HDR-28](ux-deviations.md#hdr-28)). It is F2 in PE Imports, in the N lists and
in the DLL and auxiliary windows, and F6 in PE Exports, where F2 sorts. The
letter I works in all of them. Up, Down, PgUp, PgDn, Home and End scroll a text
that is higher than the screen. Any other key closes the window. In the Mach-O
symbol lists F2 `Flags` gives way to it and stays in the header window.

In PE Imports, F3 sorts by the number, F4 by name with ordinal-only entries
first, and F5 by DLL. Equal sort keys keep the order of the stored records.
F9 and F10 apply independent case-insensitive wildcard masks to the function
name and DLL name. Both masks must match. The borders show them: the DLL mask
above the rows and the name mask below. Submit an empty mask or `*` to
clear that field. Esc cancels the draft and keeps the applied masks.
Sorting selects the first visible row. Filtering retains the selected record
while it remains visible.

F7 lists ordinary DLL descriptors and F8 lists delay-load descriptors, both
sorted by name. An image without such descriptors opens no window.
Enter in either window filters Imports to the selected descriptor, puts its
name in the top border and clears both masks. A new DLL mask replaces the
choice. Esc from the window preserves the prior list and selection. Alt+F6
clears the descriptor selection. The same DLL name can appear in both windows,
with separate rows for each descriptor. R in a window
follows the checked descriptor bytes. R in the import list follows the
selected import's own metadata. An ordinary DLL without readable names has one
`<names unavailable>` row. Bound DLL records are in the N list.

An import whose name cannot be read shows `<n/a>` with the number 0 and keeps
its pointer slot, and an export whose name cannot be read has a blank name.
`Info` gives the reason. When the lookup table of an unbound DLL does not map,
the names come from its address table, as in HIEW. A malformed DLL descriptor
keeps its checked 20-byte record when available, without a pointer-slot target.
R opens the original descriptor. The other checked DLLs and their imports
remain available. The symbol, import and export lists hold up to 524,288 rows.

In the PE import list, Enter and F11 Refer start the same shared scan and
open the first checked reference to the selected slot. This can be an
ordinary memory operand. J goes directly to the local pointer slot.
After a name mask matches multiple imports, F12 RefAny finds the first
x86 call or jump through any checked local import slot. The name mask
enables the command. The scan can also find imports hidden by either mask.
Ctrl+Enter or Ctrl+F6 continues that scan in Decode. A miss or canceled
scan preserves the current document position.

Each row of PE Exports has the ordinal, the address and the name. A forwarder
has `=` after the ordinal and shows `name = target`. An export with two names
has two rows ([HDR-29](ux-deviations.md#hdr-29)).

In PE Exports, F2 sorts by ordinal, F3 by the stored address, and F4 by
the stored name. The address sort uses a forwarder's stored string RVA.
The name sort lists unnamed entries before named entries. F9 opens the
case-insensitive wildcard mask for a stored name or forwarder string.
An empty mask restores all rows. Cancel retains the applied mask, and
sorting keeps the selected record, including its exact alias.

F5 `Undec` shows decorated C++ names of Microsoft compilers as a qualified name
and its parameters, `gfx::Shape::Draw(char const *,bool)`, and F5 again shows the
stored names ([HDR-30](ux-deviations.md#hdr-30)). A name that hiewbie cannot
read stays as stored. The mask matches both texts, F4 keeps the order of the
stored names, and the choice stays for the next list. `Info` has the stored name
and, in the `C++` row, the full declaration with its access and return type.

PE header F12 opens the resource list with type, stored size, language, and
name. F2 sorts by type, F3 by ascending payload file offset, and F4 by
descending payload size. Sorting keeps the selected record, and records
without a checked range sort last by offset. Enter follows the payload.
`*` marks exactly the payload as a block and keeps the list open. Tab adds a
column with the address of each payload, relative to the image base, and Tab
again removes it.
R follows the resource data entry. F5 Info shows its place, the place of the
payload, and the notes of the image. F9 Store opens a filename prompt seeded
from the resource type and name. An existing output requires confirmation.
The result contains exactly the selected payload bytes. Store preserves the
source document, cursor, and navigation history and returns to the list.

For ELF32 and ELF64, Alt+F4 and `--headers` show the resolved extended program
and section counts and section-name index. Escaped values link to their source
fields in section header zero. A symbol using `SHN_XINDEX` can be followed
through the same symbol commands when its resolved section provides a valid
file-backed destination.

ELF header T and `--structures` additionally expose program/section records,
REL/RELA scalar relocations and section-backed RELR. Enter on a relocation
follows its checked affected bytes; the companion `.Symbol` row instead follows
the exact raw symbol entry. R follows the source metadata in either case.
Compressed records distinguish the stored payload from unavailable decoded
bytes. Dynamic tag rows follow their exact tag/value bytes with R. F7, F9,
N and their CLI equivalents recover supported symbols after section headers
are stripped. An import's Enter target is its checked pointer slot when one
is available. The symbol record and relocation record have separate source
ranges. The CLI lists ordered dependency declarations separately from version
requirements. See [ELF coverage and address domains](elf-structures.md).

For a compressed ELF row, **D** opens its read-only logical view. **Shift+D**
opens a separate logical source when one is available. **R** follows the
physical provenance. F1 opens navigation Help once decoding finishes. Esc
closes Help and preserves the scroll position. Esc from the logical view
returns to the selected row. Use
`--elf-section INDEX --section-page PAGE` to inspect decoded pages from the
command line. See [compressed ELF sections](elf-structures.md#compressed-sections).

For LE and LX, **F8** opens the format summary and **F6** opens the object
table above it. Up and Down select an object. **Enter** follows its first
checked stored page, **R** follows the exact object-table record, and **Esc**
returns to the summary. Opening the table from a mapped byte selects its
object. **F4 GoHdr** jumps to the linear header and **F5 Entry** follows a
checked stored entry. **F7 Import** shows the imported module names above
the summary. Up and Down select a module. Enter or Esc returns to the
summary, and **R** follows the exact name record in the file. F7 leaves
the summary unchanged when there are no modules. **F9 Export** opens the
export list. **F2 byOrd**, **F3 byOffs**, and **F4 byName** reorder the rows
without changing the selected entry. **F9 Filter** accepts a
wildcard mask. Enter opens a checked local target in Decode or opens
packed bytes read-only. **R** follows the exact entry-table record. An
unresolved forwarder preserves the cursor and the selected row. **H**
shows numeric fields and **T** shows all structure records, including
name aliases, imported procedures, and fixups.

For LE and LX, use **F8**, **T**, then **D** on a packed page or a row with a logical
target. The read-only view opens the row containing the selected decoded
offset and shows the raw payload separately. **R** follows the exact metadata record from the
structure list. On a packed fixup link, **D** opens the logical target when
available, **Shift+D** opens the decoded link word, and **R** follows the
stored packed span. Use `--le-page N` or `--lx-page N` for CLI output.
`N` is the one-based image page number. Add `--section-page P` to select
the decoded output page, starting at zero. See
[LE and LX records](format-records.md#linear-executables-le-and-lx).

In LE/LX, D on a resource or fixup site can open a checked read-only range
spanning multiple pages. Its byte offsets are relative to the selected
range. The view and `--linear-range N --section-page P` show separate
provenance for stored, packed, and zero-filled portions. The record number
N comes from `--structures`; the output page P starts at zero.
`--linear-source-range N` prefers the logical source, as Shift+D does.

The browser exposes the same shared read-only decoders from Header. D and
Shift+D choose the record's destination or source coordinate, Page Up and Page
Down page exact decoded bytes, and R or Shift+R follows checked payload or
metadata provenance. The worker keeps logical coordinates separate from file
offsets and advances decoding in bounded ticketed steps. Unsupported, corrupt,
truncated, over-budget, canceled, or stale requests retain raw inspection and
do not stage edits. Zero-filled LE/LX parts have no raw navigation target.

For DOS MZ, F8 opens the DOS header covering the current file position.
F11 Prev and F12 Next browse contiguous overlay headers without moving the
cursor. On macOS, Ctrl+N also runs Prev in this panel, and the wide function
bar displays C-n Prev. F2 GoOvr follows the first byte after the selected
image. F4 Image, F5 Entry, and F10 GoHdr follow that image's load module,
initial CS:IP, and header. F6 NewExe follows a recognized newer signature
from the root DOS header. In Hex, a successful jump puts the destination's
aligned row at the top. H lists exact header fields, and T lists overlay
headers and the root relocation records. Enter follows a checked header or
a complete two-byte relocation target. R follows the selected metadata
record. In the document view, F5 accepts a hexadecimal segment:offset such
as `0003:0004`, relative to the root DOS load module. An unbacked address
leaves the cursor in place.

F3 Edit opens HIEW's DOS header list for the root header or for the overlay
that the window shows, at that header's offset, with the keys of the OldHdr
list; F9 Update stages the words ([H21-20](ux-deviations.md#h21-20)). In the
H field list, F3 opens a fixed-width hexadecimal review of the selected field.
Enter once previews the value; Enter again stages one ordinary overwrite, and
Escape cancels. The parser and the selected header refresh after
confirmation. Read-only, invalid, and stale
targets remain unchanged. Editing a signature can intentionally leave a raw
document until Undo restores it; the command never repairs or rebuilds the
image.

On a file without an executable header, F8 opens HIEW's MZ window over the
first 40h bytes, with or without the signature
([FK-19](ux-deviations.md#fk-19)). Bytes past the end of a shorter file read
as zero. The window has the DOS header's rows without NewExe offset, and the
overlay length and entry offset are computed in 32 bits as in the PE stub
panel. F2 GoOvr, F4 Image and F5 Entry jump to their targets and close the
window; when a target lies past the end of the file, the key is gray and
explains why. F6 NewExe and F8 NewHdr are gray, as in HIEW. F10 GoHdr goes to
offset 0. F3 Edit opens HIEW's 15-row DOS header list over the same bytes,
as F3 in OldHdr does, and F9 there stages the words as one edit
([H21-20](ux-deviations.md#h21-20)). Fields past the end of a short file
read as zero; editing one says that it lies past the end, so an edit never
extends the file. Escape returns to the window. Other keys do nothing. Hex, Decode and addressing stay raw, so
the pages for regions, imports, symbols and structures keep reporting that the
file has no executable metadata. A plugin format view that claims the file
still opens instead.

In Decode, a DOS far jump or call gets a JumpTable label when exactly one
relocation identifies its immediate segment word, the rest of the instruction
has no relocations, and its target is backed by the load module. After following
the label, near branches use that code segment. Backspace or the JumpTable
return key restores the origin and viewport. An edit clears the inferred
segment, and Entry restores the initial CS.

An absolute CS-relative near or far call or jump in DOS MZ can use a stored
pointer with a 16- or 32-bit offset field. The full pointer must be backed
by the load module and fit inside the current segment. A near pointer keeps
CS and must be untouched by relocations. A far pointer requires exactly one
relocation on its segment word. In both cases the destination IP must fit
within 16 bits. Other segment overrides and register-indexed
forms need runtime state. Follow the JumpTable label for the final Code
destination or use `navigate.open-branch-slot` with that label's one-based
index to open the pointer in Hex. A backed slot remains available when its
contents cannot be followed. Backspace restores the Decode viewport.
This command catalog entry is a hiewbie addition.
[Intel JMP](https://intel.github.io/SDM/instruction/JMP.html)
[Intel CALL](https://intel.github.io/SDM/instruction/CALL.html)

F8 opens the two-column NE header. F2 Flags explains the three flag bytes.
F4 GoHdr follows the header bytes and F5 Entry follows the initial CS:IP.
F6 SegTbl opens the nested segment
list and selects the segment containing the cursor when one is mapped.
Enter follows that segment's stored bytes and closes both windows. Escape
from the table returns to the summary. Ctrl+F2 follows the on-disk segment
table directly. F7 ModRef lists imported modules in reference-table order.
Enter or Escape returns to the NE header. F3 Edit opens HIEW's NE header
list. F8 OldHdr opens the checked DOS stub header, where F3 opens the DOS
header list. F8 NewHdr returns to NE, while Escape closes the header view.
F2 GoOvr, F4 Image, F5 Entry, F6 NewExe, and F10 GoHdr jump to the file
positions that the stored DOS words name, when those lie in the file. F9
Export lists named entries. F2 sorts by
ordinal, F3 by file offset, and F4 by name. Sorting preserves the selected
record. F9 in the list edits the case-insensitive `*` and `?` mask. Escape
cancels the filter or returns from the list to the NE header. Enter follows
the checked entry and opens Decode. H opens exact header fields. T opens all loader
records, including fixup records and their separate source sites. Enter
follows a checked local target. R follows a fixup, source site, or imported
procedure name at its exact file offset. Outside the dialog, F5 Goto accepts `.10004` or `0001:0004` for offset 4 in segment 1. A shorter
dotted value such as `.4` uses the cursor's mapped NE segment. Raw file
offsets remain available.

F10 SelfLd opens the Win16 self-loader panel when the image contains a
recognized table. F2 Reload, F5 Startup, and F6 Exit follow checked
procedures when available. Open Help with F1 or Ctrl+G, choose a procedure
with the arrow keys, and press Space to follow it. The panel and Help
disable unavailable procedures. Escape from Help restores the same panel.

In NE Decode, a far CALL or JMP gets a destination label when one checked
internal non-additive fixup replaces the entire immediate far pointer.
An absolute CS-relative memory operand can name a checked near or far
pointer in the same segment. Use **Open branch slot** to inspect the pointer
in Hex. Near branches use an unchanged 16- or 32-bit offset or one exact
non-additive internal offset fixup in the same segment. Far branches
require one complete non-additive internal pointer fixup. Fixed segment
entries and movable entry ordinals can target backed 16-bit code in another
segment. Backspace restores the
original Decode viewport. Imported procedures, additive or overlapping
writes, and incomplete fixup tables leave the destination unresolved.
Inspect the physical fixup record and source bytes through T.
[Microsoft New Executable format](https://msarchive.pcjs.org/mspl13/msdos/encyclopedia/appendix-k/)

For an iterated NE segment, Enter in SegTbl opens the packed bytes in Hex.
F5 Entry from that header can open the corresponding stored position.
Use D on the segment or a record with a logical target to inspect the
read-only expanded bytes. Shift+D follows a logical fixup source. The
expanded view shows the segment descriptor, packed payload, and decoded
offsets. The CLI equivalent is `--ne-segment N --section-page P`, where
`N` starts at one and `P` starts at zero.

In an LE or LX header, F2 Flags shows module flags and numeric metadata.
Enter or Esc returns to the linear header. F3 Edit opens HIEW's LE or LX
header list. F8 OldHdr opens a checked DOS stub, with the same file-position
and F3 commands as the NE DOS panel. F8 NewHdr
returns to LE or LX, and Esc closes the header. The active image retains its
linear address mappings. In ordinary LE/LX modules, F10 EntDDB leaves the
header open without moving the editor.

In the PE summary, Alt+F4 Except lists the exception entries
([HDR-25](ux-deviations.md#hdr-25)): AMD64 and AArch64 runtime functions, or
the SafeSEH handlers of an x86 image. All columns are RVAs, and dashes mark a
value that the entry does not store. The status row shows the entry's file range
and the decoded unwind fields. Enter goes to the function, or to the x86
handler, R to the table entry, F5 to the handler and F6 to the unwind record. An
unknown unwind version keeps its row and its record. `incomplete` in the frame
means that the table has entries the parser could not check. F10 Dir and T
still lead to its bytes.

In a NetWare header, F2 shows flags, F3 Edit opens HIEW's NetWare header
list, F4 Unload, F5 Entry, and F6 Exit follow file-backed procedures, and F7
Librar browses the autoload library names.
Esc or Enter returns from the library list without moving the editor.
Ctrl+F2 Custom, Ctrl+F9 Code, and Ctrl+F10 Data follow the corresponding
payloads. H opens numeric fields and T opens structure records, including
imports and checked fixup sites. N opens symbols, including public and debug
names and external records. Dotted Goto uses a code-relative offset, and an
ordinary Goto uses a file offset.

A NetWare header that fails its checks keeps the NetWare window over the
stored bytes ([HDR-05](ux-deviations.md#hdr-05)): missing bytes show as
`??`, values that fail their checks are red, and the parser's message is on
the status row. The payload keys work when their stored range is valid.
The procedure keys F4 Unload, F5 Entry and F6 Exit also need a version 4
header that is not packed. F3 Edit and F7 Librar stay gray and say why.

In the NE, LE/LX, and NetWare flags and module or library lists, F1 and
Ctrl+G open local Help. Escape restores the current panel and selected row.
Enter or Escape then returns to the header. In LE/LX module lists, R follows
the selected module's exact file record.

F3 Edit opens the checked fixed and present optional numeric fields for NLM,
LAN, and DSK. The same preview and confirmation used by DOS stage one exact
overwrite and refresh the summary and checked procedure targets. Missing or
clipped optional records, unsupported versions, and packed containers stay
raw and cannot acquire invented fields.

For PE, F7 includes ordinary imports and delay IAT slots.
Enter or F11 finds the first checked slot reference. J follows the local
slot, and R follows the selected lookup or DLL descriptor.
Within Imports, F7 lists ordinary DLL descriptors and F8 lists delay-load
DLLs. F1 or Ctrl+G opens Help for the picker. Escape from Help restores the
selected DLL. Enter filters Imports to that descriptor, and R follows its
stored file record. Escape from the picker keeps the previous filter.
Alt+F6 All clears the selected descriptor.
F6 Raw shows the stored import tables
([HDR-26](ux-deviations.md#hdr-26)), ordinary descriptors first and delay-load
descriptors after them. The INT and IAT columns hold the table addresses in a
descriptor row and the stored values in an import row. Names and ordinals come
from the lookup table, or from an unbound IAT when that table is absent. Enter
goes to the IAT entry, R to the descriptor or lookup entry and F5 to the DLL
name or the hint. Esc returns to the same import, with its masks. A damaged
table keeps its earlier rows and shows the reason. The masks, the sort order
and the selected DLL do not change the raw tables.
In F9 Exports, Enter on a forwarded export opens the stored forwarder string
in Hex. R follows the export table entry. The external definition stays
unresolved. `--exports` prints the string and table entry file ranges separately.

In PE imports, F9 filters names and F10 filters DLLs. In PE, NE, LE, and LX
exports, F9 filters exports. In each list, F1 opens Help and Space on the
desired Filter row opens the same mask field. Inside the field, F1 explains
the wildcard syntax, and Esc returns from Help to the same draft and caret.
Page Down recalls an accepted mask for that field. Enter applies it. Esc
cancels the draft and keeps the previous filter and selection. The field takes
up to 40 characters, typed or pasted, and letters outside ASCII match exactly. Help and History leave the draft alone
while either panel is open.

<a id="pe-data-directories"></a>
F10 Dir in the PE header lists the data directories with their stored RVA and
size. The Security row holds a file offset. F5 or Enter opens a checked payload
in Hex, including a file-backed certificate. A MIPS GP row with zero size opens
the file position of its address. A row with no target in the file leaves the
list and the cursor in place. R goes to the stored RVA and size.
F3 Edit opens the RVA and the size of the row. F9 Update puts both into the
edit and returns to the table, and Escape drops them. F7 Clear fills both with
zeros. The file does not change yet: close the header, then F9 in the view
saves and Undo restores ([H21-21](ux-deviations.md#h21-21)). F2 Info shows
where the row is stored, which bytes it names and what they hold.
Alt+F6 opens the PE resource-string list. F9 opens a case-insensitive mask
over the complete string, so `b*` matches `Beta`. In the native list, F1 or
Ctrl+G opens Help. Space on **Filter** opens the same mask field. Inside the
field, F1 or Ctrl+G opens field Help, Page Up clears the draft, Page Down
recalls an accepted mask, Enter applies it, and Esc keeps the previous mask.
History keeps its own input until it closes. In the list, J jumps to the
UTF-16 value bytes, R inspects the slot's length word, and Esc returns to the
PE header.

Ctrl+Enter looks for code that loads the selected string. It opens Decode at the
first instruction that passes the ID: a push, or in x86-64 a `mov` of the ID to
`ecx`, `edx`, `r8d` or `r9d`. Ctrl+Enter or Ctrl+F6 goes to the next one. Only
executable sections are searched. The number alone proves nothing, and a small ID
gives many false hits. The call that reads the string can be far below
([HDR-35](ux-deviations.md#hdr-35)).

This list uses the resource tree. The file-wide Strings scan has
its own command and scope.
N also exposes embedded COFF symbols. On a symbol with auxiliary records,
A opens their individual file spans and details. Up/Down, Page Up/Page Down
and Home/End select a record. A row cuts long details with `→`, and F2 `Info`
or I shows them in full.
Enter follows its raw bytes, and Esc returns to the selected primary symbol.
F1 or Ctrl+G opens Help for the auxiliary records. Enter or Escape from
Help returns to the same auxiliary record.
Changes to the image invalidate the selection. `--symbols` prints auxiliary
records below their owners, subject to the output limit. In T, CodeView
targets are the in-file debug payloads. The external PDB path is shown as
metadata.

T opens [format structure records](format-records.md). Each row shows its number,
status, kind and name. F2 Info shows the exact metadata span, the checked target and
the details of the selected record.
Enter follows the target and R follows the source record. A missing target
displays the row's diagnostic and leaves the cursor in place. Mach-O
`LC_DYSYMTAB` rows distinguish each checked raw table from its offset and
count fields.
Up/Down, Page Up/Page Down and Home/End select every bounded record.
`--structures --structure-page N` provides the complete
headless equivalent in zero-based pages of 64 records, including all notes.
`--structure-page` is invalid without `--structures`.

G opens [image ranges](format-records.md#inspecting-file-and-virtual-ranges).
Enter follows the first byte of a physical range and B marks the entire range
for block export. The map shows declared zero-fill in the virtual address
domain. In a universal Mach-O file, the directory, member gaps, and unclaimed
container tail can be followed or marked in the file address domain.
Headless `--ranges --range-page N` pages the same rows.
`--range-bytes N` writes the exact physical bytes of the displayed row index
to standard output. Use the same `--slice` or `--dos-com` as the range listing.
`--headers --header-page N` pages the field, region, and member lists.

The record selection includes logical generation and complete selected-member
identity, so callers cannot reuse an index after editing or selecting another fat
slice. Mach-O object references retain section-relative file targets; thread PC
and CPSR state are separate. TE entry pointers keep the original value while
navigation accounts for stripped-header bias and any Thumb state bit. These
controls are additive hiewbie behavior, without an original HIEW table-layout
or contextual-key parity claim. No navigation command applies a relocation,
reconstructs a header or repairs a file.

In x86 Mach-O with dyld fixups or indirect pointer sections, following a
numbered branch loads the selected member's relocation records on demand.
A matching classic pointer rebase or a supported unauthenticated chained
rebase can take Decode to its checked code destination. For an import binding,
a conflicting indirect symbol, incomplete metadata, or a destination
outside the mapped file, the key has the mark `*` and opens the pointer
member in Hex, and Backspace returns.

Use `navigate.open-branch-slot` to open a complete, file-backed slot in
Hex. The Imports dialog also opens an import slot, and R follows its source
record. Return restores the Decode viewport. F6 can find the operand that
names the slot or the rebase that names the code destination. Overlapping
import and rebase records do not produce a guessed destination.

An x86-64 indirect jump assembled with Apple clang and linked with
`-fixup_chains` and `-no_fixup_chains` exercised follow, slot inspection,
and return in the native CLI and Chromium. Native PTY tests exercised
the numbered branch and return keys for both files. CLI reference lists retained
the preferred destination, the encoded pointer bytes, and the distinct
classic rebase record or in-slot chained record.
[Apple chained fixup layouts](https://raw.githubusercontent.com/apple-oss-distributions/dyld/main/include/mach-o/fixup-chains.h)

In PE32 and PE32+, following an indirect branch checks the ordinary, bound,
and delay IAT slots on demand. A pointer overlapping an import slot needs
runtime loader state, even when the file contains a VA within the current
image. The key of such a row opens the slot in Hex, as
`navigate.open-branch-slot` does. Imports
also link to the slot and the original lookup record. A checked pointer
outside the IAT can still follow its stored destination.
[Microsoft PE import tables](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#import-address-table)

With an explicit flat raw virtual base in x86-32 or x86-64 Decode, statically
addressed near indirect operands can open the slot in Hex or follow the value
stored in the slot to Code. Both actions check the file mapping, and return
restores the original Decode viewport. An x86-32 pointer cannot wrap across
the 32-bit address limit. FS/GS-relative and register-indirect destinations
still require runtime state.
Decode and F6 require the complete source instruction to fit in the
selected flat address space. A crossing source keeps its stored bytes with
a diagnostic. A complete instruction ending at the address limit can
still use wrapped next-IP arithmetic.
[Intel 64 address calculations](https://cdrdv2-public.intel.com/812382/253665-sdm-vol-1.pdf#page=72)

In x86 ELF images with loader metadata, Decode checks the dynamic relocations
when it shows a row that branches through a slot. A full-width
relative relocation uses the explicit RELA addend or the value stored at a
REL or RELR slot. An ELF executable with fixed addresses can also follow
a stored pointer after the loader tables establish that its slot has no
applicable relocation. Bindings and resolver slots require runtime loader state.
Incomplete, overlapping, and unsupported relocation metadata can hide the
destination of a slot. Its key then opens the slot in Hex. These
checks use the logical bytes and preferred virtual addresses.
[ELF gABI relocation rules](https://gabi.xinuos.com/elf/06-reloc.html)

ARM/Thumb symbol metadata supplies an advisory decoder hint below an explicit
user profile. Successful absolute/entry/region/record navigation, byte-generation
changes and slice selection clear it; failure leaves the context unchanged.
Moves to a row on the screen (Home, End, a click, the wheel) and bytes
overwritten in the listing keep it. Goto with a name selects it as Enter in
Names does.
Branch return restores such a hint only when the logical generation is unchanged.
This keeps mixed ARM/Thumb navigation separate from persistent user overrides.

A32 data-processing instructions that write PC have a Decode label when
their result is known from the original instruction and its address.
Examples include a PC-relative branch formed by ADD or SUB and a MOV with a
constant operand. ARMv6 and ARMv6T2 apply ARM-state word alignment. Without a
selected revision, the result must be word-aligned to resolve to the same
destination across revisions. Missing register, carry, or saved processor
state leaves the cursor in place and gives a reason. The checked source
remains available to F6 when the code destination is resolved. Thumb
`MOV PC, PC` follows a checked Thumb destination at source VA + 4, including
from the final slot of an IT block.
[Arm ALUWritePC rules](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=48).

A32 and Thumb-2 `LDR PC` literal rows support both
`navigate.open-branch-slot` to inspect the word in Hex and
`navigate.follow-branch` to follow its checked ARM or Thumb destination.
The first Decode label opens the slot and the second follows the destination. Direct and literal branches into Thumb
both require a complete instruction. Decode reads the first halfword in the
active instruction byte order and checks both halves of a wide instruction,
including classic ARMv6 Thumb `BL` and `BLX` pairs. Both halves must belong to
one contiguous, unambiguous file span within the Thumb code range and the
32-bit address space. Goto can still inspect an incomplete instruction.
A resolved branch restores its source viewport and interpretation on return. `--disassemble` displays the pointer
slot and any destination available to the viewport without a loader scan.
For linked ARM ELF32 with PT_DYNAMIC, follow checks the relocation table on
demand. A unique symbol-zero R_ARM_RELATIVE or RELR entry that covers the
word can supply a preferred pointer. Bindings, overlapping writes, and
unavailable metadata leave the checked slot inspectable in Hex.
Register-dependent ARM and AArch64 branches require runtime register state.
[Arm ELF32 dynamic relocation rules](https://github.com/ARM-software/abi-aa/blob/main/aaelf32/aaelf32.rst#dynamic-relocations)

In ARM Mach-O32, following the label checks the four-byte literal slot against
dyld rebase records. A verified local rebase supplies the preferred pointer
with its ARM or Thumb state bit. A bind or unverified rebase leaves the slot
available in Hex and reports why Decode cannot follow it.
dyld rebase streams can end at the declared length after a complete opcode.
[Apple Mach-O dyld information](https://github.com/apple-oss-distributions/xnu/blob/main/EXTERNAL_HEADERS/mach-o/loader.h) ·
[Apple rebase reader](https://github.com/apple-oss-distributions/dyld/blob/main/common/MachOAnalyzer.cpp#L3700) ·
[Arm interworking addresses](https://support.arm.com/documentation/ddi0406/b/System-Level-Architecture/The-System-Level-Programmers--Model/ARM-processor-modes-and-core-registers/ARM-core-registers)

In PE and TE, an exact `HIGHLOW` or `DIR64` relocation can identify the
stored preferred target. x86 can also use an unchanged pointer slot.
An x86-32 absolute `CALL` or `JMP` may have a separate `HIGHLOW` relocation
on the encoded slot address. ARM literal branches require `HIGHLOW` or
a fixed PE with stripped relocations. Conflicting base writes, imports,
and unavailable metadata can leave the code destination unresolved while
the backed slot stays available. Windows Thumb code pointers must carry
the Thumb state bit.
[PE base relocation types](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#base-relocation-types) ·
[Windows on ARM calling conventions](https://learn.microsoft.com/en-us/cpp/build/overview-of-arm-abi-conventions#instruction-set).

Shift+F1 (DisAsm) in Decode switches between x86 and ARM at the same width,
as HIEW 8.63 does: x86-16 and Thumb, x86-32 and ARM, x86-64 and Thumb. The
title keeps the x86 width, and the next press restores the previous decoder.
From the Thumb, ARM or AArch64 that hiewbie picks for an ARM image it
switches to x86-32 or x86-64 ([SHIFT-02](ux-deviations.md#shift-02),
[SHIFT-03](ux-deviations.md#shift-03)). Hex and Text leave Shift+F1 blank.
Ctrl+A opens the decoder chooser in the frame of HIEW's F4 Select mode
window ([HDR-04](ux-deviations.md#hdr-04)): the decoders as rows, a divider,
and the current settings as label and value rows. Keys 0–6 or the arrows
choose automatic architecture, x86-16, x86-32, x86-64, ARM, Thumb or AArch64;
the Auto row shows the decoder it resolves to. Enter applies it and
opens Code. Automatic uses image metadata. For an unrecognized file it uses
the [detected architecture](#raw-code-detection), or x86-32 when none is
clear. F2 Endian cycles little, big and inferred byte order,
F3 Raw toggles raw interpretation, F4 Base opens the raw base field, F5 ArmRev
steps through the [ARM versions](#arm-and-thumb-decode) and F6 CPU the CPU profile. The letters L/B/E, R, V, A
and C still do the same. Help lists the engine and version behind each
decoder. Enter in the raw base field applies that base and
returns to the decoder picker with the same row selected. Esc discards the
draft and returns to the same picker. A forced raw profile or invalid image
can require an explicit decoder. In Code, Ctrl+F1/Ctrl+B selects the next
width: x86 16, 32 and 64, or ARM 16 (Thumb) and 32. After each width once
the automatic width returns, and Shift+F1 starts the count again.
C immediately cycles the [CPU profile](cpu-encodings.md) for the highlighted
architecture, or for the code at the cursor on Auto. For a decoder that needs a file,
C asks for the file, on Auto when this decoder is in use. For x86 the stops are
Intel x87 compatibility, Intel signature 90672, the AMD opcode map, AMD
signature 800F12, strict reserved encodings and off. For ARM and Thumb they
are Cortex-A9 r2p0, r3p0 and off, and for AArch64 Cortex-A53 r0p4,
Cortex-A710 r2p0, r2p1 and off. Esc closes the picker
without applying the highlighted architecture. Use `--cpu intel-x87`,
`--cpu intel-90672`, `--cpu amd-x87`, `--cpu amd-SIGNATURE` (for example
`amd-800f12` or `amd-f17-m01-s2`), `--cpu x86-strict` or an Arm core such as
`--cpu cortex-a53-r0p4` at startup.
CPU comments follow operands, immediate comments, symbols and navigation.
The native viewport omits a note that would only fit in part.
F1 or Ctrl+G opens Help in the decoder picker and the raw base field.

The decoders of loaded extensions ([ADR 0015](adr/0015-extension-contribution-points.md))
follow the built-in rows as `<plugin>.<decoder>` with the extension's name on
the right, from key 7 on, and leave the
list when their plugin unloads. C cycles the profiles of their `cpu=` lines,
then off, which leaves the choice to the plugin. On the command line `--arch`
and `--cpu` accept these names only with
[`--contribution decoder` or `assembler`](#contribution-points-on-the-command-line),
which load the module; `--disassemble`, `--assemble` without `--contribution`
and the other commands refuse them. If the
plugin is unloaded or stops for the document, Code shows the bytes as data rows
with the reason; Hex and the bytes are not affected. The
[`chip8-decoder` example](../examples/plugins/chip8-decoder/README.md) shows
the workflow.

A plugin with `machine=` lines decodes ELF, PE, TE, COFF and Mach-O files with those
machine values as soon as it is loaded, unless hiewbie has its own decoder for
the machine. The header may also select the CPU profile, for example from the
ELF flags. The Decoder window then shows the decoder at Auto and the profile as
`auto, <name>`. If two
loaded plugins claim the machine, the one loaded first decodes the file. An
architecture, CPU profile or byte order that you choose wins, also after the
plugin is loaded again. An instruction in the delay slot of a branch has the
comment `; delay slot`, or `; delay slot (conditional)` when it runs only if
the branch is taken. Instructions may have up to 32 bytes: when the opcode
column shows all bytes it grows for them as far as the window has room, and
editing shows the part of the row where the cursor is.
[Reference search](#reference-search) also finds the targets that the plugin
names.

Some decoders of plugins need a file that describes the instruction set, such as
[`microcode`](../plugins/microcode/README.md) and the
[`opcode-table` example](../examples/plugins/opcode-table/README.md). Go to the
first instruction in Hex, press Ctrl+A and choose the decoder. Its CPU row says `needs a
file`, and Enter opens a window for the name of the file
([DEC-19](ux-deviations.md#dec-19)); F9 opens Files. The plugin checks the file. If
it does not take it, a red window shows the reason and nothing changes.
Otherwise Code opens, and the CPU row has the name of what the file describes.
The instruction at the cursor is record 0, all instructions have the same size,
and the bytes in front of record 0 stay data. C or F6 in the Decoder window
enters another file and makes the cursor record 0 again. The file belongs to the
open document: other decoders and Hex do not change it, and hiewbie does not
read it again. F6 does not search references in such code. The browser asks for
the file when you choose the decoder in **Headers** on the toolbar, and the button beside the
list takes another one.

Some instruction sets have a second mode for compact code, such as MIPS16e and
microMIPS. A branch that changes the mode, an odd entry point and a function
symbol of the other mode then switch the decoder, and Backspace switches it
back, as between ARM and Thumb.

The rows of an extension have the columns and colors of the x86 and ARM rows
when the plugin says where the mnemonic, the registers and the numbers are.
With addresses of 32 bits or more, a branch target is written as in those rows:
in the current address mode, or as the name of the target. The browser shows the
same rows. The command line shows the text of the plugin.

| Plugin | Instruction set |
| --- | --- |
| [`loongarch`](../plugins/loongarch/README.md) | LoongArch LA64 and LA32 |
| [`alpha`](../plugins/alpha/README.md) | DEC Alpha 21064 to 21264A |
| [`avr`](../plugins/avr/README.md) | AVR of the ATmega328P, or of all classic cores; also assembles |
| [`ebc`](../plugins/ebc/README.md) | EFI Byte Code, virtual machine 1.0 |
| [`ebpf`](../plugins/ebpf/README.md) | eBPF versions 1 to 4 |
| [`gameboy`](../plugins/gameboy/README.md) | Sharp SM83 of the Game Boy and Game Boy Color |
| [`huc6280`](../plugins/huc6280/README.md) | Hudson HuC6280 of the PC Engine, and 65C02 |
| [`ia64`](../plugins/ia64/README.md) | IA-64 of all Itanium processors |
| [`m68k`](../plugins/m68k/README.md) | Motorola 68000, 68008, 68010, 68020, 68030, 68040 and CPU32, and ColdFire |
| [`mos6502`](../plugins/mos6502/README.md) | 6502, 6507, 6510, 65C02, R65C02 and W65C02S |
| [`mips`](../plugins/mips/README.md) | MIPS I to V, MIPS32 and MIPS64 up to Release 6, MIPS16e, microMIPS |
| [`msp430`](../plugins/msp430/README.md) | TI MSP430 and MSP430X |
| [`pic`](../plugins/pic/README.md) | Microchip PIC10, PIC12, PIC16 and PIC18 |
| [`pdp11`](../plugins/pdp11/README.md) | PDP-11 with EIS, FIS and FP11, K1801VM1 and K1801VM2 |
| [`ppc`](../plugins/ppc/README.md) | PowerPC 601 to 750, G4 and 970, Power ISA 2.07 to 3.1 |
| [`riscv`](../plugins/riscv/README.md) | RISC-V RV32GC and RV64GC |
| [`s390`](../plugins/s390/README.md) | ESA/390 and z/Architecture up to the z17 |
| [`sparc`](../plugins/sparc/README.md) | SPARC V8, V8+ and V9 |
| [`superh`](../plugins/superh/README.md) | SuperH SH-1 to SH-4A, SH-2A and the DSP models |
| [`w65816`](../plugins/w65816/README.md) | WDC 65C816 and Sony SPC700 |
| [`xtensa`](../plugins/xtensa/README.md) | Xtensa of the ESP8266, ESP32, ESP32-S2 and ESP32-S3 |
| [`z80`](../plugins/z80/README.md) | Zilog Z80, Intel 8080 and 8085 |
| [`mcs51`](../plugins/mcs51/README.md) | Intel 8051 and 8052 (MCS-51) |
| [`chip8`](../plugins/chip8/README.md) | CHIP-8, SUPER-CHIP 1.1 and XO-CHIP |
| [`cosmac`](../plugins/cosmac/README.md) | RCA CDP1802, CDP1804, CDP1805 and CDP1806 |
| [`tms9900`](../plugins/tms9900/README.md) | TI TMS9900 and TMS9995 |
| [`m6809`](../plugins/m6809/README.md) | Motorola 6809 and Hitachi 6309 |

The `mos6502`, `z80`, `w65816`, `mcs51`, `huc6280`, `pdp11`, `chip8`, `cosmac`,
`tms9900` and `m6809` plugins read no file header, so their decoders never start by
themselves. Choose `mos6502.mos6502`, `huc6280.huc6280`, `z80.z80`, `z80.8080`,
`w65816.w65816`, `w65816.spc700`, `mcs51.8051`, `pdp11.pdp`, `pdp11.pdphex`,
`chip8.chip8`, `cosmac.1802`, `tms9900.9900` or `m6809.6809` in Ctrl+A, the processor with
C and the address of the first byte with F4. A ROM of a Z80 or of an 1802 and an 8051
image usually start at 0, a CP/M `.COM` program at 100, a CHIP-8 program at 200, a
cartridge of the TI-99/4A at 6000, one of the Color Computer at C000, and the first bank
of a PC Engine card at E000 after reset.
Without a terminal, use `--contribution decoder` with `--base` and `--arch` or `--cpu`. A
target outside the address space or outside the file has no key.

`pdp11.pdp` writes octal numbers and `pdp11.pdphex` hexadecimal ones. The base is
hexadecimal for both, so octal 1000 is 200.

An address of the 65C816 has 24 bits: `18000` is 8000h in bank 1. Its flags M and X
give immediate operands 8 or 16 bits, so C selects these widths: M8 X8, M8 X16, M16 X8
or M16 X16. In a straight run of code the decoder follows `REP` and `SEP`. Each such row
says which width it has: `LDA #$1234 ; M16 by REP`, or `; M16` for the profile.

An ELF file of the MSP430 chooses `msp430.msp430` by itself, and the flags of its
header choose the MSP430 or the MSP430X. The compiler of TI writes 0 there, which
names no processor and chooses the MSP430X. For another file choose the decoder in
Ctrl+A, the processor with C and the address of the first byte with F4. Without a
terminal, use `--contribution decoder` with `--entry` for an ELF file, and with
`--base` and `--arch` or `--cpu` for a raw one
([plugin](../plugins/msp430/README.md)).

The `pic` plugin reads no file header, and the ELF machine number of a PIC does not name
the family. Choose `pic.p16` for the PIC10, PIC12 and PIC16 or
`pic.p18` for the PIC18 in Ctrl+A, the family or the extended instruction set
with C, and press Enter. Program memory has words of two bytes, and Code shows
word addresses for all of them: the word at file offset 8 is `.00000004`. F4
in the window takes the word address of the first byte, and Goto `.ADDR` takes a
word address too, except in Hex and Text of an executable, which show byte
addresses. The plugin declares this with a `unit=` line
([ADR 0015](adr/0015-extension-contribution-points.md#address-units)).
Without a terminal, `--base`, `--address` and `--offset .ADDR` count words. The
program counter of a PIC10, PIC12 or PIC16 counts words too. That of a PIC18
counts bytes, and its data sheets and tools write byte addresses, which are twice
the addresses in Code.
Its programs store byte addresses too, so the reference search and the offset
table read the pointers of `pic.p18` as bytes.

An ELF file of machine 4 or a Mach-O file of the 68000 family names its processor,
so Code uses `m68k.m68k` as soon as the [`m68k` plugin](../plugins/m68k/README.md)
is loaded. The profile is `68040` unless the header says more: the ELF flags of
the 68000 select `68000`, those of CPU32 and Fido select `cpu32`, and a Mach-O file
for the 68030 alone selects `68030`. The GNU tools set the flag of the 68000 for code
of the 68010 too, so choose `68010` for it with C in Ctrl+A or with
`--cpu m68k.m68k.68010`. The ELF flags of ColdFire select its instruction set and
its multiply-accumulate unit, for example `isa-b-emac`. For a
ROM or a dump, open the file, press Ctrl+A in Hex or Code, move to `m68k.m68k`,
press C for the processor (the 68000 without a choice), press F4, type the address
of the first byte in hexadecimal and press Enter, then Enter again to open Code.
A Mega Drive ROM starts at 0. Without a terminal, use `--contribution decoder` with
`--base` and `--arch m68k.m68k` or `--cpu m68k.m68k.68020`; in the browser, set the
base with `analysis.set-raw-base` and choose the decoder and, under CPU, the
processor in **Headers** on the toolbar. A target outside the file has no key.

A Game Boy cartridge has a header, so Code uses `gameboy.sm83` with the addresses of
the cartridge as soon as the plugin is loaded. Bank 0 is at 0000h. Select the bank at
4000h with F8, F6, with Shift+F8 or with `analysis.select-bank`; without a selection
a call to 4000h to 7FFFh has no key. For a dump without a header choose
`gameboy.sm83` in Ctrl+A and set the address of the first byte with F4, or use
`--contribution decoder` with `--base`. The decoder has no CPU profiles.

A Game Boy Advance cartridge has a header too. With the [`gba` plugin](../plugins/gba/README.md) Code
uses the editor's own ARM decoder as ARMv4T, with the cartridge
at 08000000h, and Goto also takes the addresses of its mirrors at 0A000000h and
0C000000h. For a multiboot image select 02000000h with F8, F6, with Shift+F8 or with
`analysis.select-bank 0 1`. The key of `bx pc` leads from Thumb to ARM code; to read
other Thumb code choose `Thumb` in Ctrl+A. For a dump without a header choose `ARM` or `Thumb` there,
`armv4t` with F5 and the address of the first byte with F4. Without a terminal, use
`--contribution address-map --count N` with `--entry` or `--address`,
and `--bank 0:1` for a multiboot image.

An AVR firmware image that starts with `jmp` uses `avr.avr` with Flash byte
addresses as soon as the plugin is loaded, and F8 in Hex or Code lists the vectors
of the ATmega328P. A chip with one-word `rjmp` vectors, such as the ATtiny85 or
ATmega8, has other names and addresses. Code for an ELF file of AVR uses
`avr.avr` too, with the profile of its header; there F8 keeps the ELF header. For
another raw image choose `avr.avr` in Ctrl+A,
and name `avr.flash` in `analysis.set-address-map` and `avr` in
`analysis.set-format-view` for the vectors. In Edit, F2 assembles the typed
instruction.

An application image for the ESP32, ESP32-S2 or ESP32-S3 names its chip, the address of
each segment and the entry point. One for the ESP8266 has a shorter header without the
chip, and the plugin recognizes it by that. With the plugin loaded, Code uses
`xtensa.xtensa` with the instructions of the chip, and Entry goes to the first
instruction. An instruction that the chip lacks says why, as in
`#UNK ; Windowed Register Option`. A file can hold several images, such as a boot loader
and a program. Then the addresses, Entry and F8 are those of the second one, and F8, F7,
or Shift+F8, or `analysis.select-bank 0 0` selects another one. An image for a chip with
a RISC-V processor, such as the ESP32-C3, has its addresses but no decoder: choose
`riscv.riscv` of the [`riscv` plugin](../plugins/riscv/README.md) in Ctrl+A, and `RV32GC`
with C, because these processors have 32 bits. For code without a header choose
`xtensa.xtensa` there, the chip with C and the address of the first byte with F4. A
little-endian ELF file chooses the decoder but does not name the chip. Without a choice Code knows the
instructions of all four chips but the GPIO instructions of the ESP32-S2, whose places
the ESP32-S3 uses for others. Without a terminal, use `--contribution decoder` with
`--entry`, `--address` or `--base`, `--cpu xtensa.xtensa.esp32` for the chip and
`--bank 0:0` for the first image.

For an NVIDIA Hopper kernel, load the [SASS extension](../plugins/sass/README.md)
and choose `sass.sm90` in Ctrl+A. In the browser, choose the profile in
F8 Header and switch to Decode with F4. The plugin recognizes a subset of
`sm_90`. The [CUBIN index](../plugins/cubin/README.md) opens a kernel in
Decode when that decoder is active and the image matches its profile.
In the [sample](../tests/fixtures/gpu/sass-sm90.cubin), go to B70h. Down
steps 16 bytes to B80h. Up and the number beside `@P1 BRA` take you to
AF0h. Backspace returns to B70h. F8 still shows the ELF header.

IA-64 packs three instructions into a bundle of 16 bytes with one address. Code
shows the address in the first row of the bundle and joins its rows with a
bracket. The title and the name prompt show the address of the bundle plus the
number of the instruction, from 0: `.00401002` is the third one. Goto in Code
takes the same form, and also the address of any other byte of a row. In Edit
and with file offsets the title shows the offset of the byte.

<a id="function-descriptors"></a>
In a 64-bit PowerPC file the entry point and the function symbols can be
addresses of function descriptors, which are data. So are the entry point and
the exported functions of a PE or TE image for IA-64. With or without the
plugin, Entry in Code follows the descriptor to the code, and Entry in Hex or
Text opens the descriptor. A descriptor that leads to no code of the file opens
in Hex, with the reason on the bottom row. F8 shows both addresses, as
`Entry point` and `Code entry point`. `--entry` follows the descriptor with
`--mode code`, `--disassemble`, `--assemble` and `--contribution decoder`. The three
listings refuse a descriptor that leads to no code, and `--mode code` opens each such
file of the command line as Entry does. A symbol or a branch in Code opens a
descriptor in Hex. The entry point of an IA-64 image in a section with code names a
descriptor when its first eight bytes are the address of code. Otherwise it is code.

An extension can also give a file its CPU addresses with an address map
([ADR 0015](adr/0015-extension-contribution-points.md)). While a map applies,
Goto with a leading dot, Entry, the vectors and the branch targets of Code use
it, and Hex and Code show its addresses. An address outside the map, or in a
range without file bytes, is refused with that reason. Shift+F8, which HIEW
8.63 leaves unbound, lists the slots, banks and vectors of the map in Hex and
Code; Enter on a bank shows it in its slot and keeps the cursor at the same
address, and Enter on a vector goes to it. A map can name a decoder of the same
plugin, which Code then uses without a choice in Ctrl+A, the processor that the file
is for, and a short format name, which the title shows in Hex where HIEW shows `PE`.
F6 has no address rules for such a map and says so. Backspace returns to the previous
bank and address, and two mirrors of the same bytes stay separate history
entries. A map that was chosen by the bytes of the file, and the F8 view of its
plugin, stay while you edit those bytes. The selected banks and the mirror stay while
that map applies, also when other extensions are loaded or unloaded. If the plugin has no map for the edited file,
for example without the magic number of an ESP image, the file has no addresses until
an edit or an undo makes it whole again. `analysis.select-bank`,
`analysis.set-address-map` and
`analysis.open-address-map` are the commands; the browser has the first two.
Built-in formats keep their own addresses unless a map is chosen by name. The
[`banked-map` example](../examples/plugins/banked-map/README.md) shows the
workflow.

A loaded extension with `contributes=format-view@2` gives F8 its own screens by
the same rule: for a file that no built-in format claims and that matches the
plugin's signature, or for any file after `analysis.set-format-view` names the
plugin. The screens use HIEW's windows: the gray window of the PE header, the
magenta field list, the cyan table and the cyan value list
([EXT-01](ux-deviations.md#ext-01), [NES-02](ux-deviations.md#nes-02)). The
plugin moves its own cursor and names its function keys; the editor draws the
windows and the key bar. F1 lists the keys of the screen, and Esc goes back one
window. A dimmed key does nothing now and says why. When the plugin asks for a
value, a file to read or a new file to write, the editor opens the prompt.
Proposed bytes go through the usual review and become one undo step. An error
is a red window that the next key closes. Without such a plugin F8 is
unchanged. The [`header-fields` example](../examples/plugins/header-fields/README.md)
and the [NES cartridge plugin](nes-cartridges.md) show the workflow.

A loaded extension with `contributes=pixels@1` draws a grid of colored cells
in a resident view, by the same rule; `analysis.set-pixel-view` names the view
for other files. Each character shows two cells, one above the other. The
arrows, PgUp, PgDn, Home and End move the cell cursor, Enter goes to the bytes
of the cell, and other printable keys go to the plugin. A plugin with
`capability=edit` answers a key with the bytes to change and the grid as it
would be; the review is the usual one, Esc discards the proposal and the grid
returns, and an applied proposal is one undo step. The
[`tile-pixels` example](../examples/plugins/tile-pixels/README.md) shows the
workflow.
An explicit big-endian override is supported for ARM and Thumb. For x86 and
AArch64 it returns `Unsupported` with the stored bytes. Automatic AArch64 uses
little-endian instruction bytes with either executable data order.
[AArch64 Decode coverage](aarch64-decode-coverage.md)

The Decode viewport shows addresses, contiguous opcode bytes, mnemonic and
operands on rows between the title and function keys. The x86 view groups runs
of single-byte NOPs and INT3 instructions into bounded rows. Up and Down select an instruction while
keeping it visible, and Page Up and Page Down move by displayed rows.
Recognized legacy-only instructions in long mode display `#UD(64)`.
Incomplete and unrecognized encodings preserve the current byte for
inspection. A VEX prefix whose opcode the decoder does not support is shown
with that opcode as one `#UD` row, or `#UD(32)` and `#UD(64)` when the C4
opcode map is not 1 to 3. In x86-16, and in x86-32 before a memory ModR/M
byte, C4 and C5 are LES and LDS instead.

In a raw file, a direct branch whose destination has no file offset shows
`X` instead of a jump key and cannot be followed. Without a virtual base, its
destination is computed as HIEW 8.63 does: a 16-bit short branch is not
wrapped at 64 KiB, and an x86-64 destination keeps its low 32 bits. Near
16-bit branches still wrap.

Rows without a virtual address, as after the last section of a PE file, count
from the file offset. HIEW 8.63 marks each direct branch there with `X`. A
destination in a section shows its virtual address.

In an ELF, COFF or Mach-O object file, a branch leads to its target after linking.
This is the same for each architecture, x86 and ARM included
([DEC-11](ux-deviations.md#dec-11)):

- Without a relocation, a destination in the same section has a jump key.
- With a relocation, the symbol and the addend give the destination. It has a
  jump key when the symbol is in the file.
- A symbol of another file shows its name, as in `call printf` or
  `jmp printf+8`, and has no key. Alt+F11 shows the address from the bytes with
  `X` instead.
- An unknown type of relocation, a damaged table, or a destination outside the
  file or the section shows `X`. So does a call of MIPS16 or microMIPS code,
  because the next instruction set has another decoder.

F6, instruction masks and `--disassemble` use the same destinations. HIEW 8.63
ignores the relocations. It marks each branch of an ELF object file with `X`. In
a Mach-O object file it follows the bytes, so a call of another file leads to the
next instruction.

A literal of ARM or Thumb code, as in `ldr r0,[00000010]`, counts from the
aligned start of its section, also when the section starts at an odd offset in
the file.

A size prefix does not hide the name of a branch: `66 E8` is `call` and `66 EB`
is `jmps`. In 32-bit code prefix 66 cuts the destination to 16 bits. It has
eight digits there and no key. A far address is `callf 05678:01234`, the segment
first, with `X` in 16-bit code of a raw file. Returns use `retn` and `retf`, F1 is `#ICE1`,
and far indirect branches are `callf` and `jmpf`. A stated memory size uses
the short prefix, such as `w,` or `f,`, in any operand and bitness, and
`bound` states none. Every `retn`, `retf`, and `iret` row ends with the
` ; -^-^` procedure separator. The character comment of `enter` shows the
two-byte frame size when it is at least 20h, and otherwise the nesting level. See the [x86 Decode capability table](x86-decode-coverage.md)
for tested encodings and HIEW 8.63 observations.

Interactive 16-bit Decode uses HIEW's legacy LES, LDS, and BOUND boundaries.
A register-only form displays `#UD(mod)` or `#UD(lock)` and decoding resumes
at the ModR/M byte. The 32- and 64-bit views reproduce the tested VEX, XOP,
EVEX, and system-opcode diagnostics and their different byte spans.
Instruction movement and aligned F6 searches share these boundaries.
Headless `--disassemble` uses the portable decoder's instruction interpretation.
An undefined opcode has the same mark there, on a row of one byte.

In Code view outside edit mode, the displayed labels follow destinations in the
current window. The default keys are 1–9 and A–Z. Direct branches keep Code open.
An AArch64 branch requires an aligned destination with all four instruction
bytes backed by a contiguous file span. In automatic AArch64 ELF Decode,
`$x` markers start instruction ranges and `$d` markers display inline data as
raw bytes. The entire destination instruction must fit within its range.
Branches into marked data or unverified ranges after a mapping failure
have no follow label. A PC-relative data operand can still open the backed
bytes in Hex. In a mapped x86 image,
fixed-address and PC-relative memory operands and address-like MOV literals
open Hex at the target byte. A numbered near indirect CALL or JMP reads the
complete file-backed pointer and opens Code at its checked destination. The
operand still displays the slot address. Decode checks the source bytes and
destination in both mapping directions. Overlapping source mappings retain
raw inspection without assigning a destination label. When the file does not
tell the destination, the key opens the cell with the pointer in Hex. When the
cell has no complete place in the file either, the cursor and the return history
stay as they are. In raw and mapped ARM and Thumb
files, numbered ADR, literal loads into general-purpose registers, and supported
PC-relative stores open the backed target byte in Hex. AArch64 ADR, ADRP, and
literal memory operands also open Hex when the checked target has file backing.

In the HIEW x86 profile, following a numbered code target starts Decode at
the destination byte. The configured return key (0 by default) restores the
previous Decode window after a branch or a data operand and cycles through
reference hits. The configured
branch key still follows a physical branch origin after an ordinary byte edit.
Backspace uses the general history and cycles through current Decode references. Windows contain at most 256 rows.
Code navigation and movement histories are bounded
to 256 entries. Home and End select the first and the last instruction
on the screen and do not scroll; HIEW 8.63 does nothing on these keys
([DEC-16](ux-deviations.md#dec-16)). Ctrl+Home and Ctrl+End go to the first and
the last byte of the file. Up selects the preceding displayed row or retraces a
known forward step. At the top of an x86 Decode view with no remembered
step, it decodes forward from up to 15 bytes per visible row before the
current row and takes the last earlier start. On ambiguous input, changing
the window height can change the instruction boundaries, as in
[HIEW 8.63](reference/hiew-8.63.md#scrolling-up-in-x86-decode).
Without a displayed x86 window or a known step, movement falls back to
one byte or the ISA's minimum alignment. Use `/` to resynchronize at the
current byte.
Targets that need an unknown segment selector, runtime register values, or a
runtime loader binding remain unresolved.
In Code edit mode, digits enter byte values, Backspace cancels a pending digit
or restores the preceding source byte and moves there, and vertical navigation
follows the byte grid. The active context distinguishes restoration from the
Code-view branch return command.

### Raw code detection

A file without a recognized executable format can still hold code, such as a
firmware image. The standard profile examines its first 4096 bytes once, when
the file opens, and starts Decode with the detected architecture. The title
shows `A64` for AArch64, `THM` for Thumb and, as in HIEW, `a32` for A32. Auto
in Ctrl+A returns to the detected decoder.

An explicit choice always wins: any `--arch`, including `--arch auto`,
Shift+F1, Ctrl+F1, a decoder chosen in Ctrl+A, and a choice that a saved visit
restores. Detection does not change the mode after such a choice, and an edit
of the examined bytes does not run it again. A forced raw interpretation
(`--raw`) still needs an architecture. The setting `raw_code_detection`
[turns detection off](settings.md#native-configuration-version-1). It is off
in the `hiew-8.63` profile, which keeps HIEW's own rule for ARM
([RAW-01](ux-deviations.md#raw-01)).

Four detectors read the same bytes in little-endian order, after zero padding
at the end is removed. Fewer than 64 bytes, and UTF-8 text without unusual
control characters, have no candidates. A detector needs two things: a share
of units that look like common instructions, and exact encodings that compilers
emit around functions.

| Detector | Common instructions | Encodings around functions |
| --- | --- | --- |
| A32 | At least 5 in 8 words have the condition AL | Two of these kinds, one for every 32 words: a return (`bx lr`, `mov pc,lr`, a pop of PC), a push of LR, `bl`, an immediate added to or subtracted from SP, `ldr pc,[pc,#n]` |
| Thumb | At least 3 in 8 instructions begin with one of 35 frequent high bytes or are `bl` or `blx`; 3 in 10 when a push of LR follows a return within four halfwords | At least three pushes of LR and returns, with one of each, and two calls |
| AArch64 | At least 3 in 4 words begin with one of 80 frequent top bytes | Two of these kinds, three in all and one for every 32 words: `ret` or a pointer authentication or landing pad hint, a pair with X29 and X30 on the stack, an immediate added to or subtracted from SP, `bl`, `adrp`. One of the first two kinds is required |
| RISC-V | At least 19 in 20 units are valid 16-bit or 32-bit encodings of the base sets and the A, C, D and F extensions | Three of these kinds, four in all and one for every 40 units: `ret`, a call that writes RA, a stack adjustment, RA stored to or loaded from the stack. RV64 needs more doubleword forms than 32-bit saves of RA, otherwise the result is RV32 |

The share of common instructions is the confidence of the candidate. A single
candidate decides. Between two, the higher confidence decides only with a lead
of 25 points; otherwise the profile's `raw_decoder` stays. x86 has no detector,
because it is the usual default.

RISC-V needs the [`riscv` plugin](../plugins/riscv/README.md). While it is
loaded, a recognized file uses its decoder; without it the default stays.
`--disassemble` loads no plugin. It names every result under its profile line:

```text
Profile: aarch64; little-endian; backend yaxpeax-arm 0.5.0; raw
Raw code: AArch64, confidence 95%
```

```text
Profile: x86-32; little-endian; backend iced-x86 1.23.0; raw
Raw code: RISC-V RV32, confidence 100%; no decoder
```

The rules are heuristics. In Debian's static busybox, cut into 3,000 random
windows of 4096 bytes for each architecture, they gave the right result for
92% of the arm64 windows, 93% of armel (A32), 91% of armhf (Thumb) and 94% of
riscv64. The others kept the default, and no window of i386, amd64, mipsel or
mips64el had a candidate. Neither had any of 111,855 files from a macOS
installation and its packages, executables and firmware excluded. The
thresholds were chosen with the same data, so other files can give worse
results. Shorter windows are recognized less often: about half of them at 256
bytes, and a quarter for Thumb.

### ARM and Thumb Decode

`--arm-revision VERSION` reads ARM and Thumb as one architecture version:
`armv4t`, `armv5t`, `armv5te`, `armv5tej`, `armv6`, `armv6k`, `armv6t2`,
`armv7` or `armv8`. In the decoder window F5 or A steps through the same
versions and back to `any`, the default, which decodes everything that hiewbie
knows. The title shows the version, as in `ARMv5TE` or `THM v7`. It stays
selected when a branch exchanges ARM and Thumb. A change resets the decoded
rows and the navigation history that came from them.

An instruction outside the version keeps its bytes, has no target and names
the version that has it, as in `unsupported: requires ARMv7`. ARMv5TE reads A32
as HIEW 8.63 does: `00F020E3` is `msr CPSR,#0`, and a word with wrong
should-be bits shows its instruction with the comment `UNPREDICTABLE`. The
[version table](arm-revision-coverage.md) lists what each version adds and
which words change their meaning.

Versions before ARMv6T2 have only 16-bit Thumb and the older two-halfword `BL`
and `BLX`. A complete call occupies four bytes. An unmatched prefix or suffix
occupies one halfword and leaves the next row available to Decode and F6.
Unknown and truncated inputs remain visible. ARMv6T2 and later keep the full
span of a 32-bit Thumb row whose opcode is unknown. Aligned reference scans use
the same boundary.

Decode preserves all bytes of an A32 or Thumb instruction that crosses
`0xffffffff` and reports the unsupported instruction fetch. The row supplies
no branch or data destination and F6 skips it. A two-byte Thumb instruction
starting at `0xfffffffe` fits, including when its PC-relative address
calculation wraps. [Arm address space limits](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=104)

Decode includes the A32 and T32 floating-point and Advanced SIMD instructions
up to ARMv8: scalar arithmetic and conversions, loads and stores, same- and
mixed-width register arithmetic, lane multiplication and permutations,
modified immediates and shifts, element and structure transfers, and the
dot-product, complex and matrix classes. T32 displays the active IT condition
on permitted forms and reports forbidden ones with their raw bytes. CP15
barriers, `DMB`, `DSB` and `ISB` show their options by name.

In automatic mode, a checked ARM ELF32 symbol table can describe mixed code
and data within a section. `$a` starts ARM instructions, `$t` starts Thumb
instructions, and `$d` displays raw `db` rows for inline data. A row is bounded
by the next marker or the section end. The headless report names instruction
modes that differ from its opening profile. Selecting an explicit architecture
uses that mode throughout. Stripped files use entry and navigation hints.
Following a checked branch beyond the section covered by mapping symbols
keeps the branch's destination mode. Return restores the previous Decode context.
In object files, following a tagged ELF32 function or a Mach-O Thumb
definition selects the indicated mode and opens its file-backed section
offset. Symbols shows these destinations as `ARM FO` or `Thumb FO`.
R opens the original symbol record. Return restores the previous Decode mode.

Thumb Decode carries the conditions from an IT instruction through its block,
including mixed 16- and 32-bit instructions. After a jump, it can recover the
context from a known instruction start up to 18 contiguous bytes earlier. If
the context cannot be recovered, the first decoded row is marked `IT?`.
An IT block covers at most four instructions, so four decoded rows without
an IT end that uncertainty, and later rows follow the rows above them.
The headless report spells out `Thumb IT context unknown`.
Invalid IT conditions and masks are reported with both stored bytes, including
after a manual resynchronization without known block context.
A PC-writing instruction in a nonfinal slot is rejected. `CPS` and `SETEND`
are rejected in any slot. A stack, register, or indexed table branch without a
proven destination reports that runtime state is required.
Start at the IT instruction and decode forward to see its conditions. Byte
edits, profile changes, and resynchronization invalidate remembered context.
For ARM and Thumb, inferred order uses the selected image's data byte order.
Linked ARM ELF32 images marked `EF_ARM_BE8` use little-endian instructions even
when ELF headers and data are big-endian. Set `--endian big` or select B to
interpret raw input as BE32. Thumb32 keeps its two halfwords in instruction
order. The byte column shows the original file order. A followed ARM/Thumb
mode exchange anchors Decode at the checked destination boundary. Branch return
restores the originating instruction mode and viewport. The [mixed source
fixture](../tests/fixtures/arm-mapping.s) assembles with LLVM MC 23.1.6 and
`-triple=armebv7-none-eabi -filetype=obj`. Link with LLD `-m armelfb --be8`
and one executable `PT_LOAD` at `0x10000` to check the linked route. The
assembler's `.o` exercises the section-relative route.

### Resize the Decode opcode column

The columns of Decode depend on the width of the terminal, the architecture
and the length of the addresses, and never on the rows of the page. They stay
in place while the page scrolls. In a raw file the address of the last byte decides.
An 80-column row keeps room for a key, so the
opcode column shows 11 bytes for x86 with 32-bit addresses, 10 for ARM, Thumb
and plugin decoders, and 9 or 8 with 64-bit addresses. From 100 columns it
shows the 15 bytes of the longest x86 instruction, and a plugin with longer
instructions gets more. `…` marks an instruction with more bytes than the
column shows. Hex shows all of them.

In the native Decode view, Ctrl+Left shortens the opcode column and Ctrl+Right
widens it. Each step adds or removes space for one byte. The width cycles from
zero to 15 bytes, or to the longest instruction of the plugin. In a terminal without
room for that it cycles to the widest column that leaves room for a mnemonic. The selected
file byte, decoded instruction span, and branch targets stay in place. The
command catalog also provides both controls. On return to its first width, the
column follows the width of the terminal again. A narrow terminal limits your
width, and a wider one restores it. If you hid the opcode bytes, they stay
hidden.

An operand or a name that is too long for its row ends with `…`, and the keys
behind it stay visible. The key still follows the full address. The value of a
literal load is cut before its operand. Before anything is cut, the comment with
the characters of a number is left out, and in a row without a name the gap
behind the mnemonic shrinks.

Ctrl+F8 `Row` or Space opens a window with the complete current row: the address
and the file offset, all bytes, the name, the instruction with its operands and
keys, and the comment. The arrow keys scroll it, and any other key closes it.
macOS can take Ctrl+F8 for its status menus, and Space works there. The browser
has the same window on both keys.

F3 opens editing with a 15-byte column where it fits. As in HIEW 8.63, the
rows drop their branch arrows and keys such as `--↓1` while editing and show
them again after F9 or Esc. Ctrl+Left and Ctrl+Right
leave the edit width in place. On return to view, the previous width applies
again. The native session retains the setting across views and files.

Below 63 columns, Decode compacts the byte column and mnemonic spacing and
puts the architecture and complete cursor address first in the title. If the
terminal clips the selected byte, the visible byte window follows it inside
the instruction. At the smallest widths `…` marks abbreviated 64-bit row
addresses. Widening the terminal restores the configured columns. Selecting a
universal Mach-O member in the header panel starts Decode at that member's
first byte with its inferred architecture or the current explicit override.

The browser editor shows the same rows in the same columns. Its page has no
control for the width of the opcode column and none for Naked operands.

### Highlight a text in Decode

Press Alt+L in Decode and enter a text, such as `eax`, `[ebp][8]` or the name of a
function. Every place on the screen that has the text gets a gray background.
Uppercase and lowercase letters count as equal, and a part of a word counts too, so
`bp` also marks `ebp`. The text is looked for in the instruction and its comment, and
not in the addresses and the bytes. Spaces count as they are on the screen.

The highlight stays when you move, edit or change the view. Alt+L shows the text
again, and the first letter that you type replaces it. Enter with an empty field removes
the highlight, and Esc keeps it as it was. Nothing is written to the file. The native
editor has this key.

### Show names and comments in Decode

In the native wide layout, a label that is too long for the address field
appears on its own row immediately before the instruction. Both rows show
the same address. Clicking the label selects that instruction. Decode edit
and the classic layout keep their compact rows.

As in HIEW 8.63, Decode shows names in place of addresses. Alt+F11 switches
between names and numbers, and the command catalog has the same control.

A name set with Shift+F12 stands in the address column of its row, as
`MyFunction:`, and in every branch, memory operand and immediate that refers
to its address: `call MyFunction`, `mov eax,[MyData]`. The exports of a PE
image name their rows and the near calls and jumps to them. An export without
a name shows its ordinal, as `#4`. A short branch and an ARM branch to an
export keep the number, except in edit and next to file offsets. Memory
operands and immediates use the name of exported data, `mov eax,[gCounter]`, and
keep the number of an exported function
([HDR-32](ux-deviations.md#hdr-32)). The name of the user comes first, then the
name from an extension, then the export.

The symbols of a Mach-O file are names too. Each symbol with bytes in the file
names its row, of two symbols at one address the first one in the table.
Branches and memory operands show it as they show an export, `call _alpha --↓1` and
`mov eax,[_gCounter] --↓2`, and immediates keep the number. A call of a stub
shows the function of the other file, `call _printf`, and the stub shows what it
jumps to, `jmp q,[_printf]`. In a 64-bit object file the linker still has to fill
in the memory operands, so they keep their numbers there. In edit the names are
those of the file on disk ([DEC-34](ux-deviations.md#dec-34)). Of other formats
Decode shows no symbols, as in HIEW 8.63.

A row name longer than the address column covers the opcode bytes and ends with
`→` before the mnemonic. On the row of the cursor and in edit it is cut at the
opcode column. An operand shows up to 24 cells of a name and ends with `→`.
A near branch to an export and a call of an import show the whole name when
the row has room for it and its key. A longer name ends with `…`.

For mapped PE32 and PE32+ x86 rows, Decode shows named import slots by
name and ordinal imports as `library.ordinal`. Edit and raw interpretation
use numeric import operands.
A matching import name identifies a checked file-backed slot. The file does
not tell where the import will be loaded, so the key of the row opens the
slot. Duplicate claims,
malformed import metadata, and unresolved slots retain numeric operands.

A comment ends its row, after the keys: `call MyFunction --↓1 ;Check this`.
After a return it takes the place of the separator. A comment on a later byte
of an instruction appears on the same row. A comment from an extension starts
with its `[id]`.

### Resolve ARM PC-relative operands in Decode

As in HIEW 8.63, ARM and Thumb view rows show the address of a PC-relative
operand instead of its offset from PC. A load also shows the value it reads,
at the width of the load: `ldr r2,[000401018] --↓1 ;=E58F2010`,
`ldrb r2,[000401020] ;=04`, `ldrh r2,[000401024] ;=2010` and
`ldrd r2,r3,[00040102C] ;=E59F2FFCE51FF004`. A store, a preload and a
coprocessor transfer show only the address, and so does a load whose bytes
the file does not store. ADR and ADD or SUB with PC show `adr r2,00040103C`.
The address follows the address column: with file offsets shown it is the
file offset. A register offset such as `ldr r2,[pc,r3]` has no single
address and stays as encoded.

Decode edit keeps the resolved operands, at file offsets like its address
column and without label keys: `ldr r2,[000000418] ;=E58F2010`. A long row
is cut at the right edge there without a mark, as in HIEW.

AArch64 rows show the value of `ldr` and `ldrsw` with a literal in the same
way: `ldr x0, 0x140001018 --↓1 ;=0000000140002000 --↓2`.

Rows that lead to the same place share one label key, as in HIEW: every
branch to one target, and every data operand of one address, an ARM literal
slot included. A branch and a data operand to the same address take
different keys, and a target row reached by two keys shows `*`. An x86
call or jump through memory follows its pointer and shares the key of its
destination. When the file does not tell the destination, as for an import,
the key opens the cell that holds the address in Hex, and `*` behind the key
says so: `call CreateFileW --↓2*`. Each of these calls has a key of its own, also
when two of them name one import. A call or jump whose destination is known has
a second key for the cell: `call d,[0004013D0] --↓2 --↓4*`. A plugin row whose only target is a `vector`
has the same mark. A plugin row without a code target that names two different
data addresses with bytes in the file, as a HuC6280 block transfer does, has a
key for each, and each opens its bytes in Hex. An x86 immediate that is
as wide as an address and leads to a byte of the file is a data operand too:
`push 000402008 --↓1`. An instruction with a memory address and such an
immediate has two keys, the memory address first:
`mov d,[000402000],000402008 --↓1 --↓2`. With a key, the characters of the
immediate are not shown. Alt+F11 Naked drops the keys of x86 immediates and
shows the characters. An ARM,
Thumb or AArch64 literal load that reads an address in the file gets a second
key for it, and each key stands next to its address:
`ldr pc,[000401020] --↓1 ;=00401040 --↓2`. The first key opens the slot
in Hex; the second follows the checked destination of `LDR PC`, or opens the
loaded address of another load in Decode. An address that cannot be code opens
in Hex: a string at an unaligned address, or bytes that a mapping symbol marks
as data. In an ELF image with dynamic
relocations or a Mach-O image with pointer fixups, `LDR PC` keeps the second
key even when the stored word is not an address, because the loader record
supplies the destination; HIEW reads no loader records and shows only the
slot key there ([ARM-09](ux-deviations.md#arm-09), approved). Without a
proven destination the second key reports why.

Alt+F11 Naked switches these rows to the encoded operands, as HIEW's Naked
does: `ldr r2,[pc,#010]` and `add r2,pc,#000000010` in A32, and
`ldr r2,[pc,#0010]` and `add r2,pc,#4` in Thumb. The same key controls the
PE import names above. Unlike HIEW, the rows keep their label keys. The
`naked_operands` profile field and `--naked-operands on` start Decode in
that state (see [Settings and session state](settings.md)).

The [assembler](arm-text-assembly.md) takes both forms: the resolved address,
as in `ldr r2,[401018]`, and the encoded offset, as in `ldr r2,[pc,#0x10]`.
`--disassemble`, instruction search and the headless frontend keep the
decoder's UAL text, such as `ldr r2, [pc, 0x10]`.

### Configure Decode keys

Native startup and editing settings can come from saved profiles or selected
HIEW INI fields. See [Settings and session state](settings.md) for precedence,
keyboard typeahead, accessible palettes, and the isolated Ctrl+F10 SavSta
destination.

In the native editor, use `--ini PATH` or HIEW's `/INI=PATH` to select an INI
file. Otherwise the editor tries `hiew8.ini` in the process working directory,
then in the executable's directory. It reads the selected file once at
interactive startup and uses the table for every file in the session.

An INI file begins with `[HiewIni 5.03]`. A minimal example is:

```ini
[HiewIni 5.03]
JumpTable = "ZQS"
```

Here Z returns, and Q and S label the first two destinations. The same label
appears on the source row, the target marker, and in Decode Help. Input is
case-insensitive, and Cyrillic keys such as Й and Ы use their QWERTY equivalents.
Backspace retains its view-specific role. The value accepts 1 to 36 distinct
ASCII letters or digits. An absent setting uses the default. Malformed settings
report an error at startup. The loader accepts comments and legacy bytes in
unrelated entries and limits the file to 64 KiB.

[Native JumpTable recording](evidence/native-jump-table.cast)

`ColorCodeMemory` and `ColorCodeNumber` set the DOS attributes for memory
and numeric operands. `ColorCodeName` sets the attribute of split x86
immediates beginning with A–F. Each accepts a byte, such as `0x1E`.
[Later INI mode](settings.md#later-ini-settings) also accepts
`ColorCodeComment` for Decode comments, including comments on instructions
without operands. The defaults are `0x1A`, green, for memory and `0x1D`, magenta, for
numbers, as in the `hiew8.ini` of HIEW 8.63.

#### NE ordinal names

In mapped NE Decode, Alt+F5 loads `hiew7.ord` from the working directory or
from beside the executable. The table starts with `[HiewOrd 5.30]`, then
uses case-insensitive module sections such as `[GDI]` and rows containing a
decimal ordinal and a display name. Semicolons start comments. The file is
limited to 512 KiB and 16,384 names. No ordinal-name table is bundled.

Alt+F5 subsequently switches between the loaded names and the numeric
`module.ordinal` labels. Its caption names the next step: OrdLdr before a
table is loaded, OrdOff while names are shown, and OrdOn while they are
hidden. As in HIEW 8.63, the key works in every file; outside NE Decode the
listing has no ordinal operands to rename. Set `AutoloadOrdinals = On` in the INI to load on
the first mapped NE Decode view. It defaults to Off. A missing or malformed
table leaves the numeric labels available and Alt+F5 can retry the load.
Textual labels only decorate checked far call and jump operands. Their
external targets stay unresolved for branch navigation and reference search.

#### Instruction relocations

In Hex and Decode, dark cyan digits in Classic mark bytes that the DOS MZ
or PE loader will adjust. Other palettes underline those digits. For example,
in `9A 04 00 01 00` a relocation on the segment word marks only `01 00`.
The mark follows the file bytes in view and edit mode. Selection, changed
bytes and saved color marks take priority. Raw interpretation hides the marks.

In DOS MZ or PE Decode view, press Shift+F8 **Reloc**. If an extension uses
Shift+F8 for **Banks**, open **Instruction relocations** through F1, then `/`.
The browser also lists it under **Commands → Advanced commands**. The list shows
checked DOS MZ or PE32/PE32+ loader writes that overlap the current
instruction. Each row gives the relocation type, the file byte range it
writes, and the file offset of the table record.

In PE32, look for a `HIGHLOW` entry on a stored 32-bit address. In PE32+,
a 64-bit address can have a `DIR64` entry. A relative `call`, `jmp` or
RIP-relative load usually has no base relocation because moving the whole
image preserves the distance to the destination. Use F6 for references
to an address.

Enter opens the selected table record in Hex. Backspace returns to the
instruction. Esc closes the list. When part of the table could not be
validated, the list shows its checked results with an incomplete-table
message. The command leaves the file and edit state untouched.

#### Reference search

F6 or Ctrl+D finds the first reference to the address at the cursor. Starting
in Hex switches to Decode for an instruction hit. Ctrl+F6 or Ctrl+T
continues forward from Decode or after a relocation hit in Hex. Before any F6
search, Ctrl+F6 in Decode shows `No target`, as in HIEW 8.63; Esc or Enter
closes it. Esc cancels an in-progress scan and
keeps the current byte selected. A miss displays `Target not found` and leaves
the cursor on its previous byte. The scan yields after at most 256 indirect
branch probes per step so Esc remains responsive in files with many pointer
slots. The result list shares the same bound and keeps hits in file order.

With the decoder of an extension the search calls the plugin as Code does. An
instruction whose jump, branch or call target is the address is a `Branch`, and
one that reads, writes or takes a vector from it is `Memory`. All targets that
the plugin names count, also those that a Code row has no room for. A step
asks for at most 256 instructions, so Esc works with a slow plugin too. If the
plugin stops, the search ends with the reason, and the list keeps the hits
found before. Alt+F9 decodes at every byte; without it the search starts at
the scope and mapped bounds and follows the alignment that the plugin declares.

In an ELF or COFF object file the search has a file offset as its target. It
goes through the code sections and finds branches only, because a pointer or a
memory operand gets its address from the linker. The list names the target
`file offset`, and JSON output uses the domain `object_file`.

While an extension's address map applies, the search goes through its ranges
with their addresses. Bytes that the map does not have, and banks that are not
selected, are skipped.

In the browser, F6 DatRef in Hex and F6 Refer in Decode use the same search.
Ctrl+F6 continues the query.

For version 4 NetWare modules, F6 on backed host code finds unchanged near
branches and checked local code-base fixups. F6 on backed host data or
shared code and data finds local fixups to the selected file offset. The
file-offset query uses loader records and reports no instruction starts.
A fixup hit opens its stored word in Hex and shows the separate loader
record in the result list. [NetWare formats and verification](format-records.md#netwarex86-nlm-lan-and-dsk).

Alt+F9 toggles the default instruction-aligned scan and a scan that tries every
byte as an instruction start. The scan starts at file byte zero for raw input
or at the selected image's first file-backed span. It finds x86 near branch
operands in raw files. An explicit flat x86-32 or x86-64 raw base also enables
references to complete, file-backed near indirect jump and call slots.
Search from the slot address to find the instruction that reads it. Search
from the code destination to find the same near indirect instruction when
Decode can resolve the stored pointer. ARM and Thumb literal loads into PC use
the same rule with the current source instruction profile and checked target
state. Runtime-dependent pointers remain searchable by the slot address.
In mapped images the scan also matches RIP/EIP-relative and fixed-address
memory operands and full-width address-like immediates. A near indirect x86
call or jump must have a complete, unambiguously mapped slot to appear as a
slot reference. For A32, Thumb, and AArch64, direct branch references require
a complete backed destination instruction in the branch's destination mode.
A32 and Thumb literal loads into PC require a complete backed word within the
32-bit address space to appear as slot references or open the slot in Hex.
[Arm address space limits](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=104)

Other PC-relative data hits include A32 and Thumb ADR and literal loads,
supported A32 PC-relative stores, and AArch64 ADR, ADRP, LDR, LDRSW, and PRFM
literals.
ADRP matches the page address it encodes. The instruction-aligned Thumb scan
carries known IT state between chunks and into Decode when opening a hit.
The Code return key restores that state when cycling through visited hits
from the current document generation and interpretation.
Byte-by-byte scanning does not establish IT state. Automatic ELF interpretation
uses mapping symbols to select A32, Thumb, or AArch64 ranges. Both scan
strides skip marked data as an instruction source.
Unmapped and ambiguous bytes are skipped. An instruction can span adjacent
load mappings when every byte maps in both directions and the file and virtual
addresses remain contiguous. Source bytes shared by multiple virtual mappings,
including a zero-fill alias, cannot produce an instruction hit. Embedded data
outside marked ranges can decode as instructions, especially in the byte-by-byte scan. The search
uses the current decoder profile. A relocation hit opens the validated source
bytes in Hex and reports its record offset. It covers PE/TE HIGHLOW and DIR64
fields and linked ELF RELATIVE and RELR sections. ELF RELA uses its explicit
addend, while REL and RELR read the affected bytes in the file's data order.
The destination is a unique file-backed preferred address. A Decode query
on a complete, file-backed Thumb instruction in ARM ELF32, Mach-O32, PE32, or TE32 also matches
relocation-backed words with the Thumb state bit set. The query keeps the aligned code
address, and the result preserves the original pointer bytes and record.
Thumb-only PE32 and TE32 use the state bit for this code match. Hex queries
use the exact numeric address. PE import slots are excluded from preferred
relocation hits. F6 and the reference list use their byte budget to read
ordinary and delay import descriptors and thunks before checking indirect
destinations. An unfinished inventory is discarded on cancellation or when
the document or interpretation changes. In PE and TE, overlapping base writes
suppress affected candidates and the scan retains independent checked hits. An unreadable
relocation table or unknown write width prevents reporting a complete
relocation scan.
[Arm ELF32 symbol values](https://github.com/ARM-software/abi-aa/blob/main/aaelf32/aaelf32.rst#symbol-values)

On-demand ELF loader coverage includes DT_REL, DT_RELA, and DT_RELR in
PT_DYNAMIC, plus DT_JMPREL, including sectionless files. The first F6 or
reference-list scan reads those tables in steps using the scan's byte budget.
A partial record resumes at the next byte. Cancellation drops unfinished
preparation, and a document or interpretation change invalidates it.
The completed inventory and branch write index are cached for the logical
image. Automatic ARM and AArch64 ELF searches also prepare mapping symbols in
budgeted steps before checking instruction sources. The initial query marks
that preparation as pending. The completed code and data boundaries are
cached independently of the ordinary symbol list. Compressed mapping tables
use the same input budget and bounded decompression work. Canceling a scan
releases its unfinished mapping preparation.
A write that intersects any byte of an ELF pointer slot suppresses
the conflicting result. Unaffected slots retain their exact bytes and record
offsets. Unknown write extents limit the usable range, and unreadable loader
tables can leave the entire ELF relocation inventory unavailable.
For Mach-O images and objects, Decode displays checked `LC_DATA_IN_CODE`
ranges as stored data. Aligned and byte-by-byte F6 scans skip those bytes as
instruction starts. Direct and statically addressed indirect x86 branches
cannot open such a destination in Decode. F6 omits branch hits to that
destination and still finds data operands referencing those bytes or the
checked pointer slot. An incomplete table leaves verified ranges in effect
and prevents a complete reference report. Use raw interpretation to inspect
the same bytes as instructions. [Mach-O data records](format-records.md#mach-o32-mach-o64-and-universal-members)

Mach-O covers classic pointer rebases and supported untagged chained
rebases. An arm64e authenticated local rebase can match a preferred destination
with an unambiguous file mapping. Its relocation hit opens the encoded eight-byte
slot in Hex. Format 14 resolves that preferred address within the segment
named by the stored word. The encoded slot supplies no signed runtime
branch value.
The record offset is the emitting opcode for classic rebases and the encoded
word for chained rebases. F6 and the result list read load-command records,
classic dyld streams, classic and chained pointer slots, and indirect symbols
within the scan's byte budget. They retain partial records between steps and
discard unfinished metadata on cancellation. Binding conflicts are checked
before the prepared pointers become available to the scan. The scanner
does not inflate a zlib name pool. An unreadable chained import name
leaves its checked bind slot and independent rebases available. An
invalid chain discards that segment's partial results.
Unreadable indirect symbols can
invalidate all candidate slots. Unresolved binds, runtime resolvers, and
general pointer tables are outside the search's scope.
[Apple chained fixup layout](https://github.com/apple-oss-distributions/dyld/blob/main/include/mach-o/fixup-chains.h)

For DOS MZ in x86-16, F6 scans the stored bytes of the active code segment.
The segment starts at the initial CS and changes when following a checked
far branch. Near targets use a 16-bit IP within that CS. Far immediate
targets require a single relocation on the segment word and stable bytes
throughout the rest of the instruction. An absolute CS-relative call or
jump can match its resolved destination through a complete pointer. The near
form requires an unchanged IP field. The far form requires a checked selector
relocation. Query the pointer's own address to find the instruction that reads
the slot, even if its final destination is unavailable.
Results show the exact instruction bytes and a target relative to the load module. An image or region query
ends at the segment or stored load-module boundary, whichever comes first.
A selected block must be within those bounds. A missing or capped part of
the relocation table produces an incomplete result.

With explicit DOS COM interpretation in x86-16, F6 scans the backed
program bytes from segment offset 0100h through at most FFFFh. It finds
direct near branches, absolute CS-relative pointer accesses, and checked
destinations of near indirect CALL and JMP. JumpTable follows the checked
near destination, and `navigate.open-branch-slot` opens the complete
pointer independently. Far destinations require a runtime segment value.
The reference view labels addresses as `DOS COM 0000:offset`. JSON reference
output uses domain `com`. [DOS COM mapping](format-records.md#headerless-dos-com)

For NE, the target address names a segment-table ordinal and an offset. In
x86-16, F6 finds near branches within the same backed code segment, far
immediates with checked internal fixups, and CS-relative near and far
branches with checked slots and destinations. A query for the slot itself
can find the referring instruction as an absolute memory reference. An
internal far pointer or a same-segment offset fixup has a separate Hex
hit with its stored bytes and fixup record. The search skips iterated code,
imported targets, additive writes,
and operands whose addresses require runtime segment registers. A malformed
fixup stream leaves its segment's instruction candidates unverified and is
reported as incomplete when the scan ends.
[Microsoft New Executable format](https://msarchive.pcjs.org/mspl13/msdos/encyclopedia/appendix-k/)

For LE and LX in x86-32, F6 can find a direct branch whose trailing rel32
operand has a checked local fixup. For absolute indirect calls and jumps,
it can find the referring instruction by the checked pointer slot or its
checked code destination. A separate Hex hit shows the original
four-byte fixup source and its loader record. Matching cross-page records
with contiguous backing produce one source hit. Open an indirect slot
independently with `navigate.open-branch-slot`. For an unsupported or unbacked
destination, Follow opens the slot in Hex, and Backspace returns.
[Linear executable fixups](format-records.md#linear-executables-le-and-lx)

Backspace restores the preceding view and position. Malformed, overlapping, or
capped relocation metadata produces an incomplete-scan notice when the search
exhausts its scope. If automatic ARM or AArch64 ELF mapping symbols are damaged or exceed
inspection limits, F6 and the result list scan only verified code ranges and
backed relocations. They report the missing mapping metadata at the end of the
scan. A stripped image or an explicitly selected Decode profile can use its own
default instruction boundaries.
[Arm ELF32 mapping symbols](https://github.com/ARM-software/abi-aa/blob/main/aaelf32/aaelf32.rst#mapping-symbols) ·
[AArch64 ELF mapping symbols](https://github.com/ARM-software/abi-aa/blob/2025Q1/aaelf64/aaelf64.rst#565-mapping-symbols)

Choose `analysis.reference-list` in the F1 command catalog to browse results.
Leave the argument field empty to scan the selected image or the entire raw
file. Pass `{"scope":"region"}` for the file-backed region containing the
target, or `{"scope":"selection"}` for the completed block. The list shows
the target address domain, source range, decoder profile, Cmd or 1b strategy,
and the reference classes being scanned. Rows show the exact source offset,
bytes, and kind. Data relocation rows also carry their physical record offset.

For a raw file, `{"raw_pointers":true}` also looks for literal pointer-width
values using the current decoder mode and byte order. Cmd checks naturally
aligned addresses. 1b checks every byte. These data hits are labeled as raw
pointer candidates. A decoded instruction takes priority over a raw pointer
candidate at the same offset. A distinct pointer starting inside that
instruction remains available. When an instruction and a relocation match
at different offsets, both keep their own source bytes and navigation target.
After a relocation hit, an instruction-aligned search resumes from the next
established instruction boundary, which can fall inside the relocated bytes.

Page Down and Page Up move through the results. Enter opens the selected
source in Decode for instructions or Hex for data. F1 or Ctrl+G opens Help
for the list. Help pauses an active scan. Escape from Help restores the same
page and selection and resumes scanning. The results use unmodified navigation keys. Backspace restores the query target,
page, and selected row. After an explicit interpretation change,
Backspace returns to the query's file position and viewport under the new
interpretation. Esc closes the list. The scanner keeps
64 visible hits, one lookahead hit, and up to 32 backtracking checkpoints.
The list exposes scan progress and distinguishes no matches from incomplete
relocation metadata. In the native terminal and browser, F6 and the list show
the number of metadata bytes read while loader preparation is pending. The
counter includes the records read to validate relocation and import claims.
The scan position appears once the instruction and data scan starts. Escape
cancels the active phase. The metadata counter is a hiewbie extension.
F6 and the result list bind their results to the document revision captured
when the scan starts. Replacing the document, editing its
bytes, or changing the analysis context invalidates the search and results.
Returning to a previous slice, architecture, byte order, or base requires a
fresh scan. Mach-O queries load dyld pointer records for the selected member.
Headless replays include the current page in the `references` report. Its scope,
instruction-start policy, profile, backend version, byte order, reference
classes, and scan position describe the analysis. Each instruction row also
reports its effective mode, including hits in mixed ARM and Thumb code.
In automatic ARM and AArch64 ELF interpretation, the terminal and browser list the source
profiles in the selected range and show that ELF boundaries limit instruction
starts. Both strides skip ELF-marked data as instruction sources. A range
containing only marked data can still return relocation hits. JSON preserves
the default `profile` and adds `source_profiles`, which is empty when there
are no checked instruction sources. On incomplete scans it also reports
`incomplete_reason`. An explicit Decode profile bypasses ELF mapping annotations.

[Microsoft PE base relocation types](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#base-relocation-types),
the [ELF generic ABI relocation rules](https://gabi.xinuos.com/elf/06-reloc.html),
and [Apple's chained fixup layouts](https://github.com/apple-oss-distributions/dyld/blob/main/include/mach-o/fixup-chains.h)
define the recorded fields and addends.

Parsed metadata is tied to the logical document generation. Edits, undo, discard,
save, and slice changes cause fresh interpretation before use. A malformed
pending header leaves raw byte editing available and cannot retain stale mappings.
Symbols use the same logical generation and selected slice, with separate lazy
read/entry/text budgets. Their failures do not invalidate otherwise usable image
mappings. Following a metadata record performs ordinary byte navigation; it
never rebuilds symbols, relocations or checksums. See the
[symbol decision](adr/0005-symbol-navigation.md) for supported tables and gaps.

After save succeeds the frontend calls `complete_save` with the verified source.
After a precommit error it retains the transaction. After a post-replacement
refresh error it keeps the error visible and requires reopening; it cannot send
further writes through stale source state.

## Portable extensions

In view mode, **F11 Hem** or **Ctrl+N** opens the native catalog in HIEW's
window: 70 cells wide, from the third row to four rows above the bottom, with
the extension directory in its bottom frame. A loaded entry has a bullet before
its name. Use Up/Down and Enter, or select and double-click an entry. The rows
below the divider show the selected entry's description and the state of the
original HEM modules. Without the helper program beside the editor that line is
`HEM helper is not installed`, and F6 Info of every entry says which file is
missing. The `.hxe` extensions work without the helper. The keys follow HIEW, with three additions in slots HIEW leaves empty:

| Key | Action |
| --- | --- |
| F2 Path | Load a binary `.hxe` extension selected by path (hiewbie) |
| F3 Follow | Run the selected analysis again as the cursor moves (hiewbie) |
| F4 Rescan | Reload the extension directory and read the HEM folder again (hiewbie) |
| F5 Hidden | Show or hide the entries that are not loaded |
| F6 Info | Show what is known about the selected entry, read-only |
| F9 Unload | Unload the selected extension or HEM module; its row stays without a bullet |
| F10 Load | Load the selected entry that is not loaded, from its file |
| F11 Hem | Run the selected entry, as Enter does |

F9 and F10 are dimmed where they do nothing, and say why when pressed. A
console wider than 80 columns shows twelve slots, as HIEW does. F6 Info
shows the file, name, version and ID, the description, the input and traits,
the decisions, the first half of the SHA-256 and the last result of an
extension. For a HEM
module it shows the loader status, the resource budgets, whether it stays
resident and the last result. HIEW loads every module at startup; hiewbie
does not run module code at startup. F6 on a HEM module that has not
registered in this session loads it for its registration, after the same
consent as a run (F5 once, Alt+F5 always allows the file) and through the
same helper; its load code runs, its entry point does not. Esc in the
consent or while it loads still opens Info, without the registration. Info
then shows HIEW's
rows with the short name as the title: the three about lines, the module and
SDK versions, the modes, the file kinds and whether it offers a Hem2Hem gate.
The file kinds include the TE kinds and show any bit the SDK does not define
as its value. Then come the preferred base from the PE header, the last load
address marked `(historical)` once its helper ended (`Emulator load
address:` in the portable runtime), HIEW's `Memory stat:`, an `SDK memory:`
row with the HEM SDK memory calls of the last run (not process memory), the
`DEP:` state of the helper that loaded it, and `N/A` where hiewbie does not
know a value. Separate rows say whether F11 offers the module, whether its
registration was retrieved and why not, and whether a helper holds it now.
A module with a Hem2Hem gate and no entry point is a peer: Info says that
direct execution is unavailable, and Enter loads it and runs nothing. A
failed load shows `Load error:` with the reason in place of the last result.
Info wraps long paths and About text by terminal cell width, keeping
combining marks with their base character. A box taller than the screen
scrolls with Up, Down, PgUp, PgDn, Home and End.
Info keeps the registration while the file's SHA-256 stays the same. For an extension that keeps decisions or private
data, **F8 Forget** in Info asks first; Y removes them, and N or Escape keeps
them. Escape closes Info, the load form or the catalog. The browser opens the same catalog with the Hem button or F11 when
the browser forwards it.
The browser load control reads one selected `.hxe` file locally.
On macOS, the native bar shows `C-n Hem` and Help lists `C-n`. Press Ctrl+N
even if the terminal is too narrow to display the slot. On any platform,
click the Hem slot when it is visible. From Help, use F1 → Tab → Left,
select Hem, and press Enter.

Mark a fixed block with **`*`** at both endpoints in Hex or Decode. The
bundled **First block byte** action jumps to the block start and records a
return position in the shared navigation history. **Invert block bits** stages
one reversible overwrite of up to 64 KiB. Its bytes stay pending until the
normal native save or browser patched-copy action. Inversion is denied in a
read-only document. Neither operation is available during an edit or scan.

Every installed extension is one binary `.hxe` file: a standard Core Wasm
module with exactly one `hiewbie.manifest` custom section. That section contains
UTF-8 schema 4 metadata. Code, labels, capabilities, command declarations and
service requirements travel together. The filename can change without changing
the embedded ID. There is no adjacent module file, filename lookup, embedded
self-hash, text `.hxe` reader, or compatibility route for schemas 1–3.

To create a data-only entry, write this UTF-8 source to `complement.manifest`:

```text
hiewbie-extension 4
kind=operation
id=local-complement
name=Complement the selection
operation=invert-block
```

Package it without an executable module:

```sh
cargo xtask extension pack --manifest complement.manifest --output complement.hxe
cargo xtask extension inspect complement.hxe --json
```

The packer emits a minimal valid Wasm file with its embedded declarations.
Supported operation identifiers are `first-block-byte` and `invert-block`;
key maps have their own `kind=key-map`. Inspection validates the complete file
and displays its declarations and whole-artifact SHA-256 without executing code.
Use a unique 1–32 character ID made of lowercase ASCII letters, digits or
hyphens. The display name is 1–40 printable ASCII characters. LF and CRLF
are supported. A manifest is limited to 4,096 bytes and each opened document
can register up to 80 local entries. Registration is in memory for that
document's session. For original HEM DLLs see
[Original HEM modules](#original-hem-modules).
[Extension boundary and ABI decision](adr/0007-extension-boundary.md)

### Key maps

An entry with `kind=key-map` changes the characters that keys type. It has
1 to 16 `map=` lines. Each one names printable ASCII keys, a space, and the
characters that they type, in the same order.

```text
hiewbie-extension 4
kind=key-map
id=greek-keys
name=Greek letters
map=abgd αβγδ
map=ABGD ΑΒΓΔ
```

A key without a pair types itself, and a manifest names each key once. Package
this source with `cargo xtask extension pack --manifest keys.manifest --output
keys.hxe`, omitting `--module`. Put the resulting `.hxe` in the extension
directory, or load it with F2. Enter on its row turns it
on and Enter again turns it off; another map that was on goes off. F9 and a
rescan with F4 turn it off too. The map applies to characters that you type in
a Text edit and in the character column of a Hex edit. Hexadecimal digits,
dialogs, pasted text and commands do not use it. A character that the selected
encoding does not have is refused with a message. The
[examples](../examples/key-maps/README.md) have Russian and Ukrainian layouts
and box drawing characters.

The Hex character column accepts CP437 by default. Alt+F8 can select an XLT
input map, Utf-8 with ASCII input, or Unicode OEM. In a Unicode OEM word,
the character must fit one visible cell and round-trip through the current
table. If only a low byte exists, the value must also fit that byte.

### Installed extensions

The first F8, F11, F1 or Ctrl+A list of a native session loads each `.hxe` file in
the extension directory, in byte order of the file names. On macOS, Linux and
FreeBSD the directory is `$XDG_CONFIG_HOME/hiewbie/extensions` or
`$HOME/.config/hiewbie/extensions`; on Windows it is
`%APPDATA%/hiewbie/extensions`. It sits beside the default
[settings file](settings.md#load-and-precedence) and does not follow
`--config`. A missing directory is not an error. Other file types are
ignored, and a directory with more than 1,024 entries is reported instead of
read.

A file does not wait for that list. When it opens, the editor reads the
manifests in the directory and loads the plugins that claim the file, before
the first screen. A plugin claims a file with a `format=` signature that
matches its bytes or a `machine=` line that names its machine, and no other
module is compiled. The other extensions wait for the first list. When a plugin
did not load, the file opens without it. F11 then says `1 hidden; F5 shows it`, and
F5 shows the row with the reason. The
manifests are read once per session, up to 32 MiB of packages in the order of
their names. The key of a loaded command loads the whole directory first, so
that a second extension with the same key is seen.

A file that no plugin claims opens a few milliseconds later than with an empty
directory. On December 23, 2026 a release build on an Apple M3 Pro opened a
4,096-byte file 40 times with each directory, in turn. The time is from the
start of the program to its first screen in a pseudoterminal.

| Directory | Packages | Median | 90th percentile |
| --- | --- | --- | --- |
| Empty | 0 | 107.1 ms | 115.8 ms |
| 30 packages, 111 KB | 30 | 110.8 ms | 121.9 ms |
| Every extension of this repository, 694 KB | 44 | 113.9 ms | 123.0 ms |

An artifact that does not load is listed as `name.hxe (not loaded)` while
F5 shows hidden entries; otherwise the divider counts it. Its error appears on
the detail line, Enter repeats it, and F10 tries the file again. An ID that is
already registered, the 64-entry limit, invalid embedded metadata and invalid
Wasm are reported the same way. A problem that is not an extension file, such
as an unreadable directory or decision file, always shows. The detail line of
an analysis entry shows its input and version.

**F4** reloads the directory. It unloads the entries that came from it and
scans again, so added, changed and removed files take effect, including the
ones F9 unloaded. Extensions loaded with F2 stay; a directory artifact with the
same ID is reported. **F9** unloads the selected local entry and its module.
The row keeps its place without the bullet, and **F10** loads the same file
again. Bundled entries cannot be unloaded. A HEM module unloaded with F9 does
not run from Enter until F10; one that stayed resident for a hook ends. The browser has no extension directory;
load one `.hxe` at a time with its picker.

### Letters for plugins and modules

F11 and a letter run one entry without a search in the list. The letters are in a text
file `hemkeys.ini`, as in HIEW 8.63. The file in the HEM folder gives letters to the
modules there, and a file with the same name in the extension directory gives letters to the
plugins:

```text
[HemKeys 7.45]
; letter: beginning of the file name
w: FileWalker.hem
v: PEVERIFY
```

- The first line that is not empty and no comment is the header. Lines with `;` in front
  are comments.
- The letter and the name ignore letter case. The first file whose name begins with the
  text gets the letter, and the list shows it in front of the name: `•W FileWalker.hem`.
- A letter belongs to one file, and a file has one letter. The line above wins. The
  list names a line that is damaged, comes too late or fits no file.
- A letter does the same as Enter on the row. The first run of a file and a changed file still
  ask, and a file that cannot run says why.
- F4 reads the files again. Bundled commands are no files and have no letters. A
  digit or a sign can stand in place of the letter, except `:`.

### Analysis extensions

An embedded manifest with `kind=plugin` describes executable WebAssembly.
The author keeps this source in `int3-runs.manifest`:

```text
hiewbie-extension 4
kind=plugin
id=int3-runs
name=Int3 padding runs
version=1.0.0
input=window
```

After compiling and optimizing the guest, package it with:

```sh
cargo xtask extension pack --manifest int3-runs.manifest \
  --module target/int3-runs.wasm --output int3-runs.hxe
```

Distribute only `int3-runs.hxe`. `module=` and `sha256=` are forbidden in
embedded metadata. The host computes SHA-256 over the entire immutable file,
including metadata, and loads those same bytes. Saved permission decisions bind
to that identity: metadata changes require a new decision even when code, ID
and plugin version stay the same. Renaming or moving the unchanged file does
not alter its identity. Source manifest version 4 is independent of plugin
version and guest ABI 1 or 2.

The lines must appear in this order. `version` is a dotted number of up to 16
characters. `input=block` analyzes the finished marked block in Hex or Decode,
which can have up to 64 KiB. `input=window` analyzes up to 64 KiB from the
cursor. `input=document` lets the module read any part of the open file,
whatever its size, so use it for longer blocks too. All three use the current logical bytes, including staged changes. More
lines are optional after `input`, in this order: `format=` lines make F8
[open the module](#opening-a-format) for matching files, `contributes=decoder@1`
or `contributes=decoder@2` with its `decoder=` and `cpu=` lines adds an
[architecture to Code](adr/0015-extension-contribution-points.md#decoder),
`contributes=assembler@1` lets the module
[assemble](adr/0015-extension-contribution-points.md#assembler) for it,
`machine=` lines let the header of a file
[choose it](adr/0015-extension-contribution-points.md#decoder-version-2),
`contributes=address-map@2` with its `address-space=`, `code=` and `label=` lines an
[address map](adr/0015-extension-contribution-points.md#address-map),
`contributes=format-view@2` the [F8 screens](adr/0015-extension-contribution-points.md#format-view)
and `contributes=pixels@1` a [grid of cells](adr/0015-extension-contribution-points.md#pixels),
`reads=names` gives the module your
[names and comments](#names-for-a-module), `reads=image` gives it the
[sections and addresses](#sections-for-a-module), `storage=private` lets it
[keep data](#private-data) between runs, `output=text` or `output=bytes` lets
it [derive a file](#derived-output) from the input, `run=long` allows it a
[longer run](#long-runs), up to four `uses=` lines name
[services](#services-of-other-modules) of other modules, up to four `argument=`
lines ask for [values](#values-for-a-module) before each run, `http=` lines name
[servers](#requests-to-a-server), `link=` lines servers of
[links](#links-and-the-file-time), `program=` lines [programs](#other-programs), and up to
eight `key=` lines [function keys](#function-keys-of-a-view), which `asks=` lines join to one
of the values. `writes=modified-time` lets it
offer a [file time](#links-and-the-file-time). `capability=edit` or
`capability=resize` lets it propose [edits](#edit-extensions) instead of an output.
Analysis is unavailable during an edit, a search, or a block transfer.

Enter on the entry runs the module on a worker thread. Escape or Ctrl+C
cancels the run. The results list shows each finding's file offset, length
and label. Up/Down, PageUp/PageDown, Home and End select a finding. Enter
jumps to it and records a return position. Escape returns to the catalog.

A module can also report rows of its own view, such as the parsed fields of
a header. The results then open on the view, which widens the dialog to fit
120-character rows. The module can show parts of a row as a heading, dimmed, good, a
warning or an error, in colors that the editor chooses. A row tied to a range shows its file offset; Enter goes
there and records a return position, and Enter on a row without one says so.
A row can also carry a command, such as marking its range as a block or
decoding it. The lower border of the list names the command of the selected
row in the editor's own words. Enter closes the dialog and then runs the
command once on that range; Escape leaves without running it. If the document
changed after the run, or the command is unavailable in the current view, the
dialog stays open and says why. A row without a range can have a command too,
such as opening the file history, the search, the macros or the calculator. The
[command-menu example](../examples/plugins/README.md) is a menu of these. No such
command changes bytes, and only a dialog that you confirm writes a file. The
[ABI](adr/0008-wasm-plugin-runtime.md#row-commands) lists them. A row can also offer a
[link or a file time](#links-and-the-file-time).
Left and Right scroll long rows by eight columns. **Tab** switches between
the view and the findings when the module reports both.
A row can also have several addresses, one for each part of its text, like a map of the
file. Then Left and Right, or a click, select a part, and the row shows its file offset.
A part wider than the window scrolls to its end before the next one is selected.
Enter or a double click goes there. Up and Down stay in the same column. The
[byte-map example](../examples/plugins/README.md) shows the whole file this way; **+** and
**-** change how much of it the map covers.
Some modules accept keys in their view. Letters, digits, punctuation and
Space go to the module with the selected row, and so does Enter on a row
without an address. The
module answers with new rows, for example with a section folded. Escape
cancels a slow answer. After a canceled or failed answer the rows stay and
still go to their addresses, but the module receives no more keys until the
next run. A module can also have [function keys](#function-keys-of-a-view) of its own.
**F3 Mark** underlines every finding in Hex, Code and Text until the document
changes; F3 again clears the marks, and unloading the extension removes
them. With the cursor on a marked byte, the status line shows the finding's
label after the extension ID, as in `[int3-runs] int3 padding`. Your own name
and comment for that byte come first, and a user color keeps its color. An extension can
also choose one of the four colors of [Names](annotations.md) for a finding. The list
shows its offset in that color, and F3 the bytes, underlined. The
[png-chunks example](../examples/plugins/README.md) colors the fields of a PNG image. Marks
are not annotations: they are never saved and do not appear in the annotation
list. Analysis without the edit capability never changes the document and needs
no permission. The module sees only the selected bytes, or with
`input=document` the open file: no path, no other file and no network.

**F4 Keep** adds the findings to [Names](annotations.md), each at its first byte.
A finding becomes a comment. A module can also suggest a name for a place; the list
shows such a finding as `run_once · name`, and it becomes a name.
Ctrl+F10 saves them with your own annotations, so they are there the next time you
open the file. The extension ID comes first, as in `; [int3-runs] int3 padding`. A
byte that already has a name keeps it, and so does a byte with a comment, whether it
is yours or that of another extension; the dialog counts such findings. F4 on the same
findings removes the entries again, and F4 after another run of the extension replaces
them. Once you edit or reattach such an entry it is yours, and F4 leaves it alone.
Unloading the extension does not remove them.

The native and browser results show each action only when it has work to do.
For example, **Checksum of the block** reports a value without findings.
Its summary, Help, and Esc stay available. A report that produces a file or
text keeps its output controls. On an empty rerun, **F3 Clear** clears any
marks the extension owns from an earlier run. **F4 Remove** deletes only
that extension's entries from Names. Each cleanup action disappears after use.
Neither action changes another extension's marks or your own annotations.
F3 and F4 are unavailable while analysis or edit review is in progress.

**F3 Follow** in the catalog lets the selected extension follow the cursor. The
editor then runs it again after each cursor move and each change of the
document, and shows its findings as marks in the views. The marks are a separate
layer: the ones **F3 Mark** made stay. The run takes place between key presses,
so moving the cursor never waits for it, and a newer position replaces an
unfinished run. An edit, a search or an open dialog pauses it. One extension
follows at a time. F3 on the same row stops it, as does unloading the extension,
and its marks disappear at once. Following continues in the next file you open. If
a run fails, it stops and the status line gives the reason. Extensions that
propose edits, analyze a marked block, keep data, ask for values or take minutes
cannot follow.
The [same-bytes example](../examples/plugins/README.md) uses this
to mark copies of the four bytes at the cursor.

Loading retains the 1 MiB module budget, with up to 4,096 bytes of metadata and
27 bytes of section framing added (1,052,699 bytes total). It rejects a module with a start function or with
imports that its other manifest lines do not allow, a module
without the required plugin ABI 1 or 2 exports, and a module that uses an unsupported Wasm
proposal. Each run uses a fresh instance with at most 16 MiB of memory, 200
million fuel units and 10 seconds. A key in a view has the same limits. Only the
analysis of a module with `run=long` gets [more](#long-runs).

In the browser, choose **Load extension (.hxe)** in the Extensions panel and
select one file. An empty or generic MIME type is accepted; the binary format
and embedded metadata determine validity. Running an entry shows its progress on the status line, and
Escape cancels it. The findings panel lists the module's view first, then
the same findings; choosing a finding or a view row with an address jumps to
it with a return position, and Escape closes the panel. A row with a command
shows what it does after its text; choosing it closes the panel and runs the
command once. The panel stays open with the reason if the browser does not have the
command, as for the recording of macros. When a view accepts keys, they go to the module with the
focused row. **F3 Mark in views**, or F3, underlines the findings in Hex and Code until the
document changes, and the status line shows the label at the cursor when it
has no other message; the browser Text view shows neither annotation colors nor
marks. **F4 Keep in Names**, or F4, adds the findings to Names, and the sidecar
export includes them. **Follow with** next to an entry does the same as F3 in the native
catalog, and **Stop following with** ends it. The
[Wasm plugin runtime decision](adr/0008-wasm-plugin-runtime.md#production-analysis-abi)
describes the ABI, and [examples/plugins](../examples/plugins/README.md) has
buildable examples.

A `kind=plugin` manifest can contribute a namespaced command such as
`extension.block-sum.checksum`. It appears in the native and browser Advanced
commands index as soon as the extension is loaded; installed native extensions
are discovered when the index first opens, without opening F11. The index shows
the current reason when the command needs a block, mode, writable document, file
format, idle editor, or loaded service. Dispatch checks those conditions again
and then uses the same argument form, result view, output, edit review, and
cancellation path as an explicit F11 run. All command examples use this route,
including commands with choices, numeric bounds, files, service dependencies,
protected native effects, outputs, and reviewed edits. In the native editor
press F1, then `/`, type the command ID, and press Enter. The compact terminal
has no separate application or pointer-context menu, so its searchable index is
the keyboard surface for every placement. In the browser choose **Commands →
Advanced commands**, use a command declared for `main` from the ordinary
**Tools** menu, or use a command declared for `context` from the byte or
instruction context menu.

A manifest may suggest a shortcut without taking ownership away from the
editor. Built-in bindings and explicit user aliases run first. A unique
unreserved suggestion dispatches the same namespaced command; two loaded
plugins suggesting the same chord remain unbound and report the conflict. The
`command-menu` example demonstrates **Alt+Shift+G** and the command-index
fallback with the same `extension.command-menu.open` identity. Browsers keep
operating-system and browser-reserved chords and always retain the menu and
Advanced commands fallback.

ABI 2 adds invocation and context imports plus bounded replacement updates for
a host-rendered resident view. `byte-map`, `entropy-map`, and `same-bytes` open
resident map or list views through their namespaced commands. At 80 columns the
view is a window over the native editor while it has the keys; at 96 columns or
wider they are shown side by side. Tab focuses the view from the editor, and F1 in
the view shows its keys and the text of the plugin. Escape returns focus
to the editor; another plain Escape closes the unfocused view, even when it
first has to cancel a subscribed redraw. Ctrl+C cancels the redraw without
closing the view. In the browser **← Editor** returns focus, the title-bar
toggle focuses the view, and **×** closes it. Both frontends support arrow and
pointer selection, Enter and double-click navigation, resize updates, and the
subscriptions declared by the manifest. The complete contract and all-example
migration are specified in
[ADR 0013](adr/0013-integrated-plugin-workflows.md) under #503.

### Share a session

An AI assistant that is an MCP client can work in the editor that you have open. It sees the bytes with your edits that are not
saved, the cursor, the marked block and the decoder, and you see its moves.

1. Press F1 and `/`, type `share` and press Enter. F2 `Share` in the window starts it. The title says `MCP waiting`.
2. Let the client start `hiewbie --mcp`. Most clients take a command and its arguments:

```json
{"mcpServers": {"hiewbie": {"command": "hiewbie", "args": ["--mcp"]}}}
```

The title then says `MCP connected`. With several shared editors, add `"--session"` and the number that the window shows.

| Tool | What it does |
| --- | --- |
| `session_state` | The file, its length and revision, the cursor with its address, the block, the view and the decoder |
| `read_bytes` | Up to 65,536 bytes |
| `disassemble` | Up to 512 rows with the decoder of the editor |
| `find` | A hex pattern with `??`, or a text in UTF-8 or UTF-16. The cursor stays |
| `sections`, `symbols` | The format, the entry point, the sections, the imports, exports and symbols |
| `go_to`, `select` | Move the cursor, choose the view, and mark a block. Backspace returns |
| `propose_edit` | Asks you to replace bytes with as many others |

A change shows the old and the new bytes and the reason. Y or Enter takes it into the edit, where Ctrl+Z undoes it, and N or Esc
refuses it. F3 `Edits` in the window refuses all changes. No tool saves the file, opens another one or types keys. While you have a window
open, the program can read and cannot move.

F2 `Stop`, or the end of the editor, ends the session. Only programs of your user on this computer can connect. What the
assistant reads goes to its model, so share no file that the model must not see. [Decision and limits](adr/0020-live-sessions-over-mcp.md)

### Fields of a parser

Two plugins show the structure of a file without a plugin written for its format.

[`ksy`](../plugins/ksy/README.md) reads a Kaitai Struct description, a `.ksy` file. It knows [a part of
the language](../plugins/ksy/README.md#what-a-description-can-have), without `imports` and `process`. Its view
stays open beside the editor, selects the field at the cursor, and reads the file again after
each edit. The format can begin at the start of the file, at the cursor or in the marked block.

[`parser-output`](../plugins/parser-output/README.md) runs the program `hiewbie-parser`, which can be a
small script around any parser, and shows the fields that it prints. The editor asks before it
runs the program.

In both, Enter goes to the bytes of a field. A parser that stops early keeps the fields
before that place and says `Incomplete`.

### Detect It Easy

The plugin [`detect-it-easy`](../plugins/detect-it-easy/README.md) runs `diec`, the command line program of an installed
Detect It Easy, after a question. It shows the compiler, packer and protector that the program finds, and Enter goes to the parts of the
file, such as an overlay. Findings with `(Heur)` are guesses. [Why it is not a part of hiewbie](adr/0022-detect-it-easy.md)

### Python scripts

Two plugins run a Python script of yours on the open file. The editor asks before it starts `python3`.

[`python`](../plugins/python/README.md) shows what the script prints, goes to the places that it names, and opens the bytes
that it makes as a read-only document. [inflate.py](../plugins/python/scripts/inflate.py) unpacks a marked zlib stream, and
[copy-as.py](../plugins/python/scripts/copy-as.py) writes a marked block as source text.

[`python-edit`](../plugins/python-edit/README.md) is for a script that changes bytes. The editor shows the changes and asks
you, and they are one step of Undo.

A script uses the module `hiewbie` or [a part of the module `hiew`](../plugins/python/README.md#the-module-hiew) that scripts for
PyHiew 0.5 use. Python and the script have all your rights.

### Extensions on the command line

`--run-extension` runs one analysis module on one file without a terminal and
prints its report:

```sh
hiewbie --run-extension zip-entries.hxe archive.zip
hiewbie --run-extension int3-runs.hxe --offset 0x400 --json program.exe
hiewbie --run-extension int3-to-nop.hxe --extension-block 400:600 program.exe
```

The embedded metadata, whole-artifact identity, limits and module's view of the
file are the same as in the editor. A module with `input=window` starts at the position
that `--offset`, `--entry` or `--end` selects. A module with `input=block` needs
`--extension-block START:END`, a half-open range of hexadecimal file offsets. The
report lists the message, the view rows and the findings with their file
offsets. `--json` prints the same as a schema version 1 object, with offsets and
lengths as decimal text, and also the parts of a row that have an offset of their own and the
[fields of a parser](adr/0008-wasm-plugin-runtime.md#parsed-fields). Keys are never sent to the module, so a view with
several pages shows its first one. Data-only operation and key-map artifacts have no analysis entry point
and are refused by this CLI command.

An edit extension prints a summary of its proposal and whether a saved decision
covers it. Nothing is applied. With `--extension-copy OUTPUT` the command writes
the file with the proposal applied to a new path; the input file never changes,
and an existing output is never replaced. That needs the decision **Always**,
saved in the editor for that exact module. Without one the command ends with
`approval required`, and after **Never** with `edit denied`. Both exit with an
error, write no file and never wait for an answer. Session decisions belong to
an open editor and do not count.

A module that derives output prints its size and kind. `--extension-output OUTPUT`
writes the output to a new path, under the same rule: the input file and an
existing file are never replaced. `--extension-append OUTPUT` adds it to the end of
a file, or creates the file, so a script can collect the output of several runs. You
name the file, so no saved decision is needed.

`--extension-argument ID=VALUE` sets one value the module asks for and can be
repeated. The other values keep the defaults from the manifest. A value that does
not fit its kind ends the command before the module runs. `--bank SLOT:BANK` selects a
bank of the module's own [address map](#contribution-points-on-the-command-line)
first and can be repeated for other slots.

#### Inspect an embedded document

`--extension-child FILE.hxe` runs the named analyzer on the one member
selected by the first plugin. For example, choose the second sm_90 CUBIN in
the [sample library](../tests/fixtures/gpu/cuda-host.elf) by its record ID.

```sh
hiewbie --json --run-extension plugins/fatbin/fatbin.hxe \
  --extension-argument member=CB0 --extension-child plugins/cubin/cubin.hxe tests/fixtures/gpu/cuda-host.elf
```

The report describes the child. In JSON, `member.source` is the parent
file range in decimal. `member.offsets` is `slice` for a direct mapping or
`logical` for decoded bytes. All targets refer to the read-only child.
No temporary file is needed. The command requires two offline document
plugins without edit capability or private storage. A missing or ambiguous
member fails the run. Use the export options separately to save a copy.

### Contribution points on the command line

`--contribution POINT[:ID]` runs one
[contribution point](adr/0015-extension-contribution-points.md) of the module
in place of its analysis command. The module goes through the same calls,
host checks and limits as in the editor, and the command prints the checked
result:

```sh
hiewbie --run-extension chip8-decoder.hxe --contribution decoder --base 200 game.ch8
hiewbie --run-extension chip8-decoder.hxe --contribution decoder:chip8 --offset 0 --address 200 --count 4 --cpu chip8-decoder.chip8.schip game.ch8
hiewbie --run-extension chip8-decoder.hxe --contribution decoder --base 200 --address 22A --references game.ch8
hiewbie --run-extension opcode-table.hxe --contribution decoder --extension-argument table=toy16.txt --offset 4 demo.toy
hiewbie --run-extension avr.hxe --contribution assembler --offset 74 --assemble "ldi r16,0x2b" firmware.bin
hiewbie --run-extension banked-map.hxe --contribution address-map --bank 0:1 --address 8000 --offset 2010 game.bnk
hiewbie --run-extension gba.hxe --contribution address-map --entry --count 16 game.gba
hiewbie --run-extension header-fields.hxe --contribution format-view --json file.hdf
hiewbie --run-extension header-fields.hxe --contribution format-view --extension-key Down --extension-key Down --extension-key Down --extension-key F3 --extension-key =1234 --extension-copy new.hdf file.hdf
hiewbie --run-extension tile-pixels.hxe --contribution pixels:grid --json tiles.pxt
```

The point needs a `contributes=` line of the module. The id may be left out
when the module declares one decoder, one address space or one pixel view.
Naming the module applies its point to any file, as choosing it by name does
in the editor; `format=` lines are not checked.

`decoder[:ID]` decodes up to `--count N` instructions, 16 by default and at
most 1024, from the position that `--offset`, `--entry` or `--end` selects.
Without them it starts at offset 0. The address of the first instruction is
the one that Code shows there: through the module's address map when one
applies, the virtual address of an executable, or the raw base of `--base`.
`--address ADDR` alone goes to that address as Goto `.ADDR` does; with a
position option it names the address of that position. For a decoder with
[address units](adr/0015-extension-contribution-points.md#address-units), as the
`pic` plugin has, `--base`, `--address`, `--offset .ADDR` and every address of the
report count units. `--arch` may repeat
the decoder as `PLUGIN.DECODER`, and `--cpu PLUGIN.DECODER.PROFILE` selects one
of its profiles, and with it the decoder when nothing else names one; without `--cpu` the header of the file selects it when the
module claims the machine of the file or its address map names the processor, and
otherwise the module uses its default. Such a claim also selects the decoder when the module has several.
`--endian little` or `--endian big` overrides the byte order of the file for a
decoder of version 2. `--extension-argument ID=FILE` gives the file that a decoder
with a `config=` line needs. The first row is then record 0, and the profile line
and `configuration` in JSON have the name and the bytes of a record. The decoder gets
the windows that Code gives it: batches of up to 64 instructions, cut at the
end of the file, of the address space and of a mapped range, and an
instruction that may continue past a window is decoded again at the start of
the next one. Each row has the file offset, the address, the bytes, the text
or the mark of Code, `delay slot` for such an instruction, and the static
targets; JSON has the status by name, the operand spans, `delay_slot`
(`always` or `conditional`) and `profile_from_header`. For IA-64 only the first
row of a bundle has an address, and `--address` can name a slot as in Code, also
together with a position. JSON has `bundle` with the `address` of the bundle, the
`slot`, its `first_bit` and its number of `bits`. The `address` of such a row is that
of its slot. A row without `bundle`, which starts between two slots, has the address
of its first byte, so one address can stand for two places. In an ELF or COFF object file the addresses are those of
Code, and a target comes from the relocation of its instruction: a linked one
replaces the number in the text, and a symbol of another file has no target and
is the `external` field of the row in JSON. The
last line tells you whether decoding reached the requested count or the end
of the file, address space, mapped range or code section.

An [`elf-code=` profile](adr/0015-extension-contribution-points.md#explicit-elf-code-profiles)
checks the current ELF file before decoding. Start inside an executable
section. A batch that stops at its boundary reports `"end": "section"` in
JSON, even if another kernel follows immediately. For example, the last
instruction of `tile` is the only row printed by this command.

```sh
hiewbie --json --run-extension plugins/sass/sass.hxe --contribution decoder --offset 9F0 --count 2 tests/fixtures/gpu/sass-sm90.cubin
```

`--references` lists what refers to that address instead, as the
[reference list](#reference-search) of the editor does for the whole file or
image: the file offset, the address, the bytes and the kind of up to `--count`
places. In an object file, which has no addresses before it is linked, it takes a
position instead of an address. The address of a reference in the data of an IA-64
image is that of its bytes, not of a slot. The last line says whether the search
reached the end of the file or the count, or what it could not check.

`assembler[:ID]` assembles the instruction of `--assemble TEXT` with the
assembler of the module, for the decoder `ID`, for example `assembler:avr`. It
takes the address from `--offset`, `--entry`, `--end` or `--address`, but not
from a position and `--address` together. `--arch`, `--cpu`, `--endian`, `--raw`
and `--base` work as for `decoder`. The command is not in Edit, so a plain
destination is the address that the rows of view mode show, not a file offset.
It prints one line of hexadecimal bytes for each encoding, the preferred one
first, and writes nothing. It does not check
whether the bytes fit at that place. A refused instruction ends with status 1 and
the reason of the module. `--json` has `profile`, `profile_from_header` when the
header of the file selects the profile, `address_bits`, `offset`, `address` and
`candidates`.

`address-map[:ID]` prints the ranges, mirrors, slots, banks and vectors of the
module's map for the file, as Shift+F8 lists them, and the processor when the map
names one. `--bank SLOT:BANK` selects a bank first, as Enter on a bank does, and can
be repeated for other slots. `--address ADDR` prints the file offset of that address,
and a position option prints the address of that file offset; when there is none, the
line gives the reason, and the command still succeeds. With
`--count N` and a map that names a decoder in its `code=` line, it also prints up to N rows of Code from `--address`,
`--offset` or `--entry`, in JSON under `code`.

`format-view` prints the first screen that F8 shows in a terminal of 80 by 25
cells: each window with its form, title and lines, the function keys, and the
message, prompt or notice of the module. The selected line starts with `>`.
`--extension-key KEY` presses a key first and can be repeated up to 256 times,
in order: `F2` to `F12`, `Enter`, `Tab`, `Esc`, `Up`, `Down`, `Left`, `Right`,
`PgUp`, `PgDn`, `Home`, `End` or one character. `=TEXT` answers an open prompt;
for a file prompt it is the path of the file. The command prints the screen
after the last key. A key that the editor would not pass to the module ends the
command with an error. Proposed bytes are printed as an edit that is not
applied, and the keys after them see the unchanged file. With
`--extension-copy OUTPUT` the copy rules of the analysis command above apply: a
saved **Always** decision, a new file, and an input file that never changes.

`pixels[:VIEW]` prints the grid of a `view=` line of the kind `pixels`: its
size, the palette as RGB hex, one hex digit per cell for its palette index,
and the byte range of each cell range. `--extension-argument`,
`--extension-service` and `--extension-allow` work as for the analysis
command; the module sees the view's invocation and a view of 80 columns by
20 rows.

A format view or a pixel view reads and keeps the module's private data as
in the editor. Options that a point does not take are refused, and so are
`--extension-block`, `--extension-output` and `--extension-append`. `--json`
prints a schema version 3 object: `extension`, `contribution` with the point,
its version, the full name and the title, and then `instructions` with
`profile`, `address_bits` and `end`; the `candidates` of the assembler;
`address_map` with `address_bits`; the
screen as `keys`, `windows`, `function_keys`, `message`, `alert`, `prompt`,
`action`, `notice`, `review` and `proposed_edit`; or `pixels`. Offsets, lengths
and addresses are decimal text. A target of an instruction has a `decoder` when
the code there needs another one; the text output has its name in parentheses
after the address.

The command exits with status 0 when it printed its result, and with status 1
for any error, as the other commands do. An invalid option, a module without
the point, a module that traps, runs out of fuel or time or gives a reply that
the host refuses, and a copy that cannot be written all end with status 1 and
one line on standard error that names the point and the reason, for example
`hiewbie: the decoder chip8-decoder.chip8 stopped: module trapped`. Nothing is
printed on standard output then, and no byte of any file changes. A file for which
the module has no map ends a command that shows or takes its addresses in the same way,
as in `hiewbie: the map of banked-map has no range for this file`. `format-view` still
shows its screen, and `decoder` reads such a file with `--raw` or `--base`. An address
that the map does not have is a result of `address-map`, not an error.

### Services of other modules

Some modules need another one. The catalog shows **uses a service** for such a module,
and **Serves other extensions** for one that only answers others. Load both, in any
order, or install both in the extension directory. If the service is missing, running the
module says which one to load, for example **Load an extension that provides base64 1**.
The number is the version of the service; another version does not count. The service
gets only what the module sends to it and cannot read your file.

On the command line, `--extension-service MANIFEST` loads the service. The
[base64-text example](../examples/plugins/README.md) finds base64 and shows the text in
it with the help of the base64-decoder example.

### Requests to a server

A module can ask a server on the Internet, for example whether a file with this hash is
known. Its manifest names every server:

```text
http=https://hashlookup.circl.lu
http=http://127.0.0.1:5000
```

The catalog shows `sends requests` for such an entry. Nothing is sent without your
decision. When the module wants to send something, the run stops and the dialog shows
the extension, the method, the whole address, and which headers and how many bytes go
with it. Read the address: it can contain parts of the open file.

| Key | Effect |
| --- | --- |
| Y | Send this request, and ask again for the next one |
| F5 Allow | Send it and the later requests of this module to this server, until the module is unloaded or the editor exits |
| F8 Deny | Refuse them for the same time |
| Alt+F5 Always, Alt+F8 Never | The same, and save the decision |
| N or Escape | Refuse this module's requests to this server for the rest of the run |

A decision belongs to one module with its ID and SHA-256, and to one server. A changed
module asks again, and so does another server. The catalog shows `requests allowed` or
`requests denied` when there is a decision, and **F8 Forget** in F6 Info removes it. Ctrl+C at the
question ends the run. Saved decisions are in the same `extension-grants.json` as those
about [edits](#edit-extensions). The time you need for an answer does not count for the
limits of the run.

A module that gets no answer can go on without it. The results then say why, for example
that the requests to the server are refused or that there is no connection.

On the command line nobody can answer, so `--run-extension` sends a request only with the
saved decision **Always**, or if you name the server:

```sh
hiewbie --run-extension known-file.hxe --extension-allow https://hashlookup.circl.lu FILE
```

`--extension-allow NAME` counts for this run and saves nothing. The server, or the
[program](#other-programs), must be one of the manifest. You can repeat the option.

The browser asks the same question with the buttons **Send**, **Allow**, **Deny**,
**Always**, **Never** and **Esc Refuse**. It has two limits of its own. A server
answers a web page only if it allows other sites, and many do not. The request then fails
with "no connection, or the server does not allow requests from this page". And a page
cannot see where a redirect goes, so the browser does not follow one.

The [known-file example](../examples/plugins/README.md) looks up the hash of the open
file. The public server in its list does not allow other sites, so use it from the
terminal.

### Other programs

A module can run a program that is installed on your computer, for example `file`, and
show what it says. Its manifest has the whole command:

```text
program=file --brief {document}
program=diec {document}
```

The catalog shows `runs programs` for such an entry, and nothing runs without your
decision. The dialog shows the command, the file that the editor found for it in the
directories of `PATH`, and how many bytes the module passes to it. `{document}` is a
private copy of the open file with the changes that you have not saved. The program cannot
change the open file through it, and the copy is removed afterward.

**A program has all your rights, and the editor does not limit it.** Allow only commands
that you would type yourself. Be careful with a command that starts a shell or another
interpreter, because the module then decides what it does.

The keys are the same as for [requests](#requests-to-a-server). A decision belongs to one
module, one command and one program. When the program changes, for example after an
update, the editor asks again. The catalog shows `a program is allowed` or `a program is
denied` when there is a decision. Escape ends a program that takes too long, and one that
wants to read from the terminal ends at once. On Windows,
programs that this one started can go on.

On the command line, name the program:

```sh
hiewbie --run-extension file-type.hxe --extension-allow file FILE
```

If a program fails, the results show its exit status and the first line of its error
output. The browser cannot run programs; a module gets a refusal there and can go on
without them.

The [file-type example](../examples/plugins/README.md) asks `file` or the command line
program of Detect It Easy.

### Links and the file time

A row of a module can open a page in your web browser or give the open file another
modification time. Enter on such a row only opens a question. The editor does nothing
before you answer it, and it asks every time, because no decision is saved.

For a link, the question shows the whole address. Read it before you open it, because the
address can contain parts of the open file. Y opens it, `*` copies it, and N or Escape goes
back to the rows. The manifest names the servers, and a link to any other one ends the run
with an error:

```text
link=https://learn.microsoft.com
```

The editor hands the address over to `open` on macOS, to the handler of the system on
Windows, and to `xdg-open` elsewhere. The environment variable `BROWSER` with the name or
the path of one program comes first on macOS, Linux and FreeBSD. Over SSH, or without a
desktop, the editor says so. You can still copy the link then.

A module with `writes=modified-time` in its manifest can offer a time. The question shows it
in UTC, and Y sets it. The bytes stay as they are, and the result shows the old time,
which you need if you want to go back, because the editor cannot undo this. It
refuses the change for a read-only file, a device, and a file with changes that you have
not saved. If you save the file later, leaving it [restores](#modification-time-on-exit) the new time and not
the old one. A browser cannot change the time of a file.

The catalog shows `has links` and `sets the time` for such modules. `--run-extension` lists
these rows with their command and never carries them out.

The [pe-time example](../examples/plugins/README.md) offers the link time of a PE file as
its file time.

### Long runs

The usual limits end a module after about 200 MB of input. A module that reads more
says `run=long` in its manifest, and the catalog then shows **can take minutes**. Its
analysis can take 10 minutes and 200 billion fuel units. While it runs, the dialog, or
the status line in the browser, shows what the module says about its progress, such as
`12 of 4096 MiB`. Escape cancels the run at any time, and the document is unchanged.
`--run-extension` shows the same text on a terminal, and nothing when standard error
goes to a file.

A module can also show what it has found so far. The rows appear during the run, with the
newest ones at the bottom. They do nothing until the run ends. Escape then stops the run
and keeps them: the message starts with **Not complete**, and Enter, F3 and F4 work as
after a finished run. The rows also stay when the run reaches its limit, but not when
the module fails.

The [entropy-map example](../examples/plugins/README.md) reads the whole file and shows
how random each of its parts is. Each part appears when it is done. The example needs
about 30 seconds for each GiB on a current computer.

### Help for a module

The last lines of a manifest can say what the extension does and how to use it:

```text
help=Computes one checksum of the marked block.
help=
help=CRC-16    polynomial A001, as in LHA and ARC
```

**F1** shows this text above the keys, after the name and the version: in the catalog
for the selected extension, in its form, and over its results. A manifest can have 24
such lines with up to 62 printable characters each, in any language.

In the browser, F1 does the same, and the form and the results have an **F1 Help**
button. **Editor help** in that panel opens the general help.

### Values for a module

A module can ask for up to four values before it runs, for example a key or a
range of addresses. Each one is a manifest line with an ID, a kind, a label and the
text the field starts with:

```text
argument=low:number:Lowest value:400000
argument=key:hex:Key bytes:
```

| Kind | What you enter | What the module gets |
| --- | --- | --- |
| `text` | Text, or nothing | UTF-8 |
| `hex` | Pairs of hexadecimal digits, with or without spaces | The bytes |
| `number` | Hexadecimal, or decimal with the suffix `t` | An unsigned 64-bit number, least significant byte first |
| `file` | The path of a file of at most 1 MiB; in the browser, a file you choose | The content of the file |
| `large-file` | The same, with at most 64 MiB | The content, in the parts it asks for |
| `choice` | One of up to 16 texts that the manifest lists | The text |

Enter on such an entry opens a form. Typing replaces the value a field starts
with; a caret key keeps it for editing. Tab, Up and Down change the field, Enter
runs the module, and Escape returns to the catalog. A value that does not fit its
kind is reported next to the form, and nothing runs. The form starts with your last
values until the extension is unloaded. A value is limited to 256 bytes. The ID
follows the rules of an extension ID, and a label has up to 24 characters. The
catalog shows `has values` for such an entry.

For a `choice` the manifest lists the texts in place of the default, each with at most
32 characters, and the form starts with the first one:

```text
argument=sum:choice:Checksum:CRC-32|CRC-16|Adler-32
```

Left and Right go through the list, Home and End go to its ends, and a letter goes to
the next text that starts with it. On the command line, give the text as it is in the
manifest. The [block-sum example](../examples/plugins/README.md) computes the checksum
that you choose.

A `file` or `large-file` with the default `optional` may stay empty; the module then
gets no bytes for it. The [NES plugin](../plugins/nes-cartridge/README.md) asks for its
asset profile this way:

```text
argument=profile:file:Asset profile:optional
```

The browser shows the same form after you choose the entry.
The [dwords-in-range example](../examples/plugins/README.md) finds 32-bit values
between two numbers.

### Native SDK libraries

Use Wasm `.hxe` for new extensions that fit the editor's services. A Native
SDK library can be useful for an OS-specific service or an in-process native
dependency. Open **F11**, press **F2** and enter the library's path. Select its
**Native SDK** row and press **Enter** or **F11**. The editor shows the path and
SHA-256 before loading the library. Press **Y** to approve one run. The worker
runs with your OS permissions.

The ABI passes a snapshot of up to 64 KiB of the marked block, or the bytes
from the cursor without a mark. It includes pending edits. The result appears
in the catalog's Info window. **Esc** closes it or stops a running invocation.
[ABI, build commands and example](../examples/native-plugin/README.md)

### HEM modules built from source

The source of a HEM module can be built for the system of the editor with
[`hem.h`](../crates/hiewbie-native-plugin/include/hem.h). Put the library (`.so`, `.dylib` or `.dll`) into the
folder for HEM modules. F11 lists it as `HEM · Rebuilt`, and `--run-hem` takes its path. A library of the
folder without the export `Hem_Load` is not listed. Messages, menus, input, the block, names, colors and the
edit that it proposes work as for an original module. Such a module needs no helper and no interpreter.

It runs in a process of the editor with your rights, which does not contain it, so the first run asks like
for an original module on Windows. A crash ends only that process and leaves the document as it is. These modules
do not see each other through Hem2Hem. [Build commands, examples and the changes that a source
needs](../examples/hem-modules/README.md)

### Original HEM modules

In the Windows x64 and ARM64 editors, F11 lists the `.hem` files of the `Hem` folder next to
`hiewbie.exe` after the portable extensions, marked `(HEM)`. Enter on one runs it.
A file that is not a 32-bit x86 DLL is refused at once. The first run of a file shows its path and SHA-256 and says that the module is
native code: the helper loads it with your rights and does not contain it. **F5**
runs it once, **Alt+F5** always runs this file, and **F8** or Escape cancels. A
saved grant names the hash in `hem-grants.json` in the configuration folder, so
a changed file asks again.

On macOS, Linux, and FreeBSD, registering legacy x86 code in the portable
interpreter can take noticeably longer than loading the DLL natively. The
editor stays responsive and shows a green progress window with the current stage and
elapsed time. Escape stops the helper immediately, discards its guest state,
and returns to the catalog without changing the document. This progress dialog
is additive hiewbie feedback for emulated loading; the native Windows helper
continues to lend the console while a module registers, as HIEW does.

The module's messages, windows, menus with their function keys, and text and byte
input appear as dialogs. In byte input, Tab switches between text and
hexadecimal. While the module works and asks nothing, the console is its own,
as in HIEW: the editor neither draws nor reads keys, so a module such as Map and
Jump can draw its own screen and read arrow keys. Only a wait message the module
asks for is drawn. When the module asks something, the editor takes the screen
back for the dialog and then returns the module's screen and console modes to
it. Escape reaches the module's key check. An Escape that the module leaves
unread for half a second asks it to stop and shows the run, and a second Escape
ends the helper. When the module returns, a review
shows its result, notes, the edit it proposes and the names, comments and colored
ranges it adds. As in HIEW, they show in the views at once: each range underlined
in its color, and a name or comment on the status line at its byte. They stay
until the document changes, another extension shows its own, or **F3** hides them;
**F3** again shows them. **F4** keeps them as the module's own entries in Names
and as color marks, and **F4** again removes them. **F5** applies the edit as one
undo step; keep the results first. **F8** or Escape closes the review and discards
the edit. A module that fails, crashes or is stopped leaves the document as it was,
and the next run starts a new helper. A module can also change the file on disk
itself, as PE CheckSum Adjuster does. When the file's length, modification time
or contents differ after the run, the review says so and drops the module's
proposed edit, which describes the old bytes; closing the review reads the file
again, as Alt+F4 does. Contents are compared by hash for files up to 64 MiB. A
larger file is not read: Windows tells the editor when any program writes it
during the run, also through a mapped view, which keeps the modification time.
Where Windows cannot watch the file, the review says that the module may have
changed it, drops the proposed edit and reads the file again too. Reading the
file again waits for unsaved edits to be saved or discarded.

A module may ask for another module by its short name (Hem2Hem), as CalcLuator
asks for SciView and HiewLua. F11 then looks in the `Hem` folder for a module
whose file name without `.hem` is that short name, ignoring case. A file with a
saved grant loads at once; otherwise a dialog names the asking module, the file
and its SHA-256: **F5** loads it once, **Alt+F5** always allows the file, and
**F8** or Escape answers "not found". The peer runs in the same helper until the
module ends. A module whose short name differs from its file name, such as the
SDK's Sample2 ("Sample TWO"), is found only after a rename. Without a matching
file, the request gets "not found" and a note. On portable hosts, F11 labels
exact artifacts with replay evidence **Qualified** and other validated
artifacts **Best effort**. Both may run after the same SHA-256-bound consent
under the same restricted policy. Invalid files and unavailable backends show
their reason in the catalog.

`--run-hem` runs one original HIEW external module (a 32-bit `.hem` DLL) on one
file without a terminal and prints its report. The editor looks next to itself
for the platform helper, or uses the path in `HIEWBIE_HEM_HOST`. The Windows
x64 and ARM64 archives carry the 32-bit `hiewbie-hem-host.exe`. The
[ARM64 package replay](adr/0012-windows-hem-helper.md#packaged-windows-arm64-replay)
checks the generated fixture, XorBlock 1.00 and PeEntryPointHere 1.05 in F11
and the CLI. Other Windows ARM64 modules have no result from that replay.
Qualified macOS, GNU/Linux, and FreeBSD packages carry
`hiewbie-hem-portable-host`, which
interprets validated PE32 x86 HEM images under one generic restricted policy.
Thirty-seven exact artifacts are shown as **Qualified** because 70 recorded
scenarios bind their SHA-256, reached calls, resource profile, and checked
behavior in the [qualification record](evidence/hem/portable-qualified-traces.json).
The [corpus results](hem-corpus-results.md) show all 34 included variants passing
on macOS arm64 and on the x86-64 binary under Rosetta 2; SECTOR is excluded.
Other validated artifacts are shown as **Best effort** in F11 and headless mode and
carry no parity or support claim. Both statuses get the same
bounded HEM bridge, safe compiler-runtime Win32 shims, resource ceilings and
host-authority denials. A primary module may name one or more peers with
`--hem-peer`; peers stay in the same interpreter instance, as HEM-to-HEM calls
require. Other packages do not yet carry a HEM helper.
Build the Windows helper with
`cargo build --release --target i686-pc-windows-msvc -p hiewbie-hem-host`, or
build the same-target portable helper with
`cargo build --release -p hiewbie-hem-portable --bin hiewbie-hem-portable-host`.
The portable helper allows 120 seconds of cumulative guest execution for
initialization, each command, and unload. Time spent waiting for an editor
gateway reply does not consume that execution budget, but one reply may wait at
most 600 seconds. A timeout ends only the helper, reports which limit expired,
and leaves the editor available for a clean successor run. The editor's
existing 20-second load and 5-second unload wall-clock limits remain stricter;
the child limits are the final boundary for other callers and entry commands.

Some legacy modules ask for input and output file names through ordinary text
dialogs. On a portable host, an entered existing regular file of at most 4 MiB
is copied into that invocation read-only. An entered missing path can become a
create-only output of the same maximum size. The interpreter sees only the
copied bytes, not the host filesystem. After a successful return, hiewbie
stages and syncs the complete output beside the destination, then publishes it
without replacing a file that already exists or appeared while the module was
running. A canceled, failed, crashed or stopped invocation publishes nothing.
Modules that generate files without a text prompt may create up to eight
private sibling outputs, each at most 4 MiB, under a simple ASCII leaf name or
the exact open-document name plus a simple suffix. The parent checks the
returned paths again and publishes them beside the document only after a
successful return, without replacing an existing file. Directory traversal,
enumeration, oversized files and other host paths remain unavailable.

The portable helper receives one immutable resource policy before it opens any
module. Native [settings](settings.md#portable-hem-resources) can raise or
lower its default 16 MiB per file, 64 MiB combined raw input, nine loaded
modules, 64 MiB guest allocation budget, and 1 GiB guest address space within
documented implementation ranges. Guest memory is zero-filled on demand. It
grows past the budget only to map the modules at their preferred bases, as
Windows does, and the guest's own allocations stay within the budget.
Exact SHA-256 overrides are selected from the complete bounded file and
rechecked by the runtime. They change only resources, never execution grants or
qualification status. The F11 row shows global values, its consent
dialog shows the primary artifact's effective values, and JSON `--run-hem`
output records exact values in `portable_resources`. Invalid settings are
reported and all built-in values are used. The native Windows helper does not
use these interpreter limits; the browser does not claim them until #517.

Before a portable invocation, hiewbie copies the current logical document into
the child under the exact path returned by HEM `GetData`. Pending edits are in
the copy. The direct Win32 file view is limited to 4 MiB; a larger document
remains available through the normal HEM document services and the run reports
that no direct-file snapshot was granted. In a read-only editor the copy is
read-only: a module that tries to change it stops, and the dialog names the
module and the refused change ([HEM-01](ux-deviations.md#hem-01)). Otherwise, a module can write or truncate the private copy, and a
successful change becomes one reviewed, undoable edit. The child never opens
the host path.

```sh
hiewbie --run-hem XorBlock.hem --mode hex --extension-block 10:20 --hem-answer hex:FF --extension-copy out.bin data.bin
hiewbie --run-hem PeEntryPointHere.hem --mode code --offset 500 --hem-answer y --json program.exe
```

#### Paired HIEW 8.63 oracle replay

On an interactive Windows 10 desktop, the paired runner can execute one named
scenario first in a registered HIEW 8.63 installation and then in hiewbie. The
operator supplies the private executable and INI paths at run time; neither is
hashed, printed, or placed in a retained artifact. A temporary derived INI is
made for each scenario and removed after reduction. Public modules and generated
inputs are copied into two independent temporary folders. Use
`--candidate-host` to force the portable emulated helper instead of the native
Windows helper.

```powershell
py scripts/hem_oracle_pair.py run `
  --hiew 'C:\private\hiew32.exe' `
  --hiew-config 'C:\private\hiew8.ini' `
  --hiewbie 'C:\candidate\hiewbie.exe' `
  --candidate-host 'C:\candidate\hiewbie-hem-portable-host.exe' `
  --modules 'C:\public-hem-corpus' `
  --scenario pe-entry --scenario pe-entry-declined `
  --scenario xor --scenario xor-cancel `
  --output 'C:\evidence\paired-oracle.json'
```

The runner derives a temporary INI from the private configuration, changing
only `StartMode`, `KbdFlush`, and `HemPath` for the scenario. It removes the
temporary INI, raw ConPTY frames, traces, and isolated application state after
reduction. The retained JSON contains generated-input identities, exact changed
bytes, cursor and geometry, process exit status, public module
title/version/description, and semantic tokens such as the legacy yes/no
control versus hiewbie's Enter/Escape control. It contains no raw screen, HIEW
binary identity, configuration value, local path, or license data. If the
Windows driver stops early, the same output path receives the sanitized sides
that completed, a missing-side diagnostic, and tokenized frames up to the
failure. When both sides completed before a later driver error, their first
semantic divergence remains available.

Both programs must reach a scenario-specific visible result as well as a
captured frame, return status `ok`, exit with code zero, and avoid forced
termination. The report separates process success from evidence that the action
ran. An unchanged file and a clean editor exit cannot qualify an inert module;
when no reliable result marker exists, execution remains unverified. For an
editing scenario, HIEW
commits the module write directly. Hiewbie first
shows its additive transaction review; the candidate side therefore presses
F5 to apply and F9 to publish before the final bytes are compared. Final hash,
length, and every changed byte are a mandatory oracle. A theme or geometry
difference is retained separately and does not excuse a byte difference.
`pe-entry`, `pe-entry-declined`, `xor`, `xor-cancel`, `hashes`, `copyas`,
`sample1`, `sample3-sum`, and `sample3-end` are named module scenarios.
`hem-catalog` opens the same single-public-module folder on both sides and sends
F6 Info, F9 Unload, and F10 Load in the original sequence. Since the owner's
F11 decisions both sides expose these keys; the semantic diff still records
the controls each side shows and does not reinterpret physical keys.
For module scenarios, the runner moves past hiewbie's two bundled commands to
the HEM row before pressing Enter. Those navigation frames remain in the
candidate transcript and are excluded only from step alignment.
`share-locked-edit` holds the generated PE open without write sharing and
records F3, then sends Abort to close HIEW's sharing-violation prompt;
`share-released-edit` repeats F3 after that lock has been released.
They distinguish HIEW's sharing-violation dialog from hiewbie's feedback and
prove that neither side changed the input. Only scenarios present in the
retained evidence are qualified; the list is not a blanket claim about all
paths through those modules or every Windows file-lock source.

The [paired Windows 10 replay](evidence/hem/paired-hiew-863.json) uses the
packaged hiewbie candidate from `e3eee91b` and its matching portable child.
It contains 12 named scenarios. All 12 have equal final bytes, including the
same changed entrypoint byte in `pe-entry` and the same 16 changed block bytes
in `xor`. Six scenarios satisfy both sides' required visible-state markers;
five lack a required marker on the hiewbie side, and the unlocked F3 edit has
no reliable marker on either side. The accepted entrypoint edit reached the
same final bytes, but the candidate capture did not show HIEW's confirmation
state, so the execution oracle still marks that scenario as a mismatch. The
record retains the first semantic divergence, including the HEM-only catalog
and sharing-violation prompt in HIEW versus hiewbie's combined catalog and
different locked-file feedback. Equal unchanged bytes in the other scenarios
do not establish module parity. This replay qualifies the stated byte
comparisons on these generated inputs, not the differing UI workflows or
unrecorded paths through the modules.

CI cannot run the licensed side. It instead exercises the same reducer and
failure rule with generated fake sides:

```sh
python3 scripts/hem_oracle_pair.py fake --output target/evidence/hem-oracle-fake.json
```

Install modules as for HIEW, with the folder of the `hiewbie` executable in the
place of the HIEW folder and modules in a `Hem` folder below it. On Windows,
put companion DLLs, settings and scripts next to `hiewbie.exe` (for example
`HiewLua.dll` and the `LuaScripts` folder). Windows looks for a module's DLLs in
the module's folder, then in that folder, then in the system folders. When a
DLL is missing, the error names it,
for example `MSVCR100.dll` from the Visual C++ 2010 runtime (x86). pyhiew 0.30
needs a 32-bit Python 2.7, or Python 2.5 for its `python25` module, and its
`PyHiew` folder next to `hiewbie.exe`.
pyhiew 0.5.1 needs a 32-bit Python 3, such as the embeddable package from
python.org unpacked next to `hiewbie.exe`, and its `pyhiew` folder there. Windows
names ignore case, so the two versions need separate copies of hiewbie.

On Windows, the module shares the editor's console, as it shares HIEW's.
EntropyAnalyzer and PInvoker find the editor's window through the console title
and open their .NET viewers over it; without a console window they report that
they cannot find it. The restricted portable profiles do not expose console or
GUI services.

A HEM contains native x86 code. The Windows helper executes it with your rights,
so it can read and change anything your account can; run only modules you trust.
The portable helper instead interprets the selected image through a generic
restricted policy. It permits checked document reads and proposed writes plus
bounded editor-owned dialogs and annotations, but denies arbitrary file,
network, process, device, console, GUI, dynamic-dependency, and unknown shim
operations. A qualification record changes the evidence label, not that
authority. Both helpers keep the module out of the editor process, but the
child process is a failure boundary, not an operating-system sandbox.

On Windows, most published modules predate data execution prevention (DEP), and
some run code that DEP stops, such as modules packed with ASPack. The native
helper keeps DEP on when the module and every `--hem-peer` are marked compatible
with it, as current linkers mark them. Otherwise DEP is off for that run, and
the report says so and names the file; the F11 grant dialog says so before the
first run.

The module runs only when its registration accepts the view mode, the kind of
file and the block, as in the F11 menu of HIEW; otherwise the command names what is
missing. `--mode` selects the view mode for this run. The module's questions
take the `--hem-answer` values in order:

| Question | Answer |
| --- | --- |
| Message | A key: a letter such as `y`, `Enter` or `Esc` |
| Menu | The 1-based item number, a function key such as `F2` or `Shift+F10`, or `Esc` |
| Window | A function key the window offers, or anything else to close it |
| Text or file name | `Enter` to keep the text the module offers, the text, `text:TEXT` for text that would read as another answer, or `Esc` |
| Text or hex bytes | `Enter` to keep the bytes the module offers, `text:TEXT`, `hex:BYTES` or `Esc` |
| Esc in a wait loop | `Break` when it is the next answer; other answers wait for the next question |

A question without an answer gets Esc. What the module writes does not reach the
file. The module reads its own writes during the run, and the report shows the
bytes that differ as one proposed edit. Only `--extension-copy PATH` stores the
edited bytes, in a new file. A module that
returns an error loses its writes. The report lists the questions and answers, the
result, the error text the module set, where it asked the editor to go, the
Hem2Hem gates it asked for, the names, comments and colors it proposes, and notes
about services it used that hiewbie does not provide yet. When the module asks
the editor to read the file again, the report says so (`reload` in JSON). When
the module changed the file on disk itself, the report says that too
(`file_changed`), drops the proposed edit and writes no copy; the command then
fails if `--extension-copy` was given. For a file above 64 MiB that Windows could
not watch, the report says that the module may have changed it
(`file_unverified`) and does the same. The run ends when the threads the module
started during the call have ended too, or after 2 seconds, since HIEW goes on
with the module loaded: Hiew Keyboard Helper types its key from such a thread.
Keys the module typed into the console input are then taken from it and listed
(`console_keys` in JSON), so they do not reach the shell; any other key that
waits there then is taken as well. A module that replaced console functions in
the imports of the program, as CURSOR and KBD_CYR do in HIEW's, has them listed
(`hooks`). For `WriteConsoleOutputW` the run passes a probe screen of 80 by 25
cells, light gray on blue (17h) with the cursor attribute 71h at row 3, columns
10 and 11, through the module, and lists the runs of cells it changed
(`screen_changes`, with the row, the first and last column, the new attribute
and any new text). The probe goes to a console screen buffer that is never
shown. For `ReadConsoleInputA` the run passes eight key records through the
module: F down and up, Left Ctrl down, Left Shift down and up, Left Ctrl up, and
F down and up again. It lists the records the module changed (`key_changes`,
with the record's index, its virtual key, whether it is a press, and the
character byte before and after, or none when the module swallowed the key). In
the editor such a module stays loaded and every screen or every key passes
through it; see ADR 0012. `--json` prints the same as a schema version 3 object.
On hosts that use the portable interpreter, each module row includes
`portable_status`: `Qualified` names the exact evidence-bound artifact, while
`Best effort` explicitly makes no parity or support claim. The native Windows
helper omits this portable-only field. A module row also has `load_address`,
the hexadecimal address where the helper mapped the image, as F6 Info shows it
after a run; the address was valid only while the helper ran.

A module that neither returns nor asks anything for 120 seconds is stopped, for
example one that opens a window of its own that no one can close.
`--hem-timeout SECONDS` changes the limit, from 1 to 3600 seconds. The report still
shows what the module did, with no result, and the command fails. A stopped module
loses its writes.

Some modules call other modules directly through Hem2Hem: CalcLuator shows its
output in SciView and evaluates with HiewLua. HIEW loads every module in its `Hem`
folder at startup; hiewbie loads only the modules you name. Name each module that
the first one calls with `--hem-peer MODULE`. A peer is native code too and runs
with your rights. Peers load in the same helper after the module, at most 16, and
each one gets its own handle. A request for a module that was not named gets the
SDK's "module not found" status, and the report says to name it:

```sh
hiewbie --run-hem Hem/CalcLuator.hem --hem-peer Hem/SciView.hem --hem-peer Hem/HiewLua.hem data.bin
```

A module that only serves other modules, such as SciView, cannot run on its own: `--run-hem` loads it, says so and names `--hem-peer`.
A module that asks for the path of its program, with `GetModuleFileName`, gets the
path of `hiewbie.exe`, as a module in HIEW gets HIEW's. Elevate uses it to start
`hiewbie.exe` again as administrator, with HIEW's `/O` option for the current mode
and offset; Windows asks for consent first, and the running editor stays open.

A module can name and comment bytes and color ranges through the Names and
ColorMarker services, as kiewtai does for each field it parses. In HIEW they go
straight into the names list. Here they show until the document changes, and only
F4 in the review puts them in Names and the
[annotation sidecar](annotations.md). The module sees its own entries and your
names and comments, but it cannot delete yours, and what F4 keeps never replaces
your entries: where your color covers the same bytes, yours shows. A local address
is a virtual address in an executable. A color is the console attribute the module
gave, shown as the nearest of the four mark colors by its background. Cyan is also
the color of the Hex body, so a kept cyan range looks like its neighbors there; the
underline shows it while the review's results are shown. `--run-hem` lists the
names and colors and keeps nothing. A module that returns an error loses its names
and colors, like its writes. See
[ADR 0012](adr/0012-windows-hem-helper.md#names-and-colors) for the limits.

A `file` gives a module more than fits in a field, such as a list of patterns. The
module gets the content and never the path, and it cannot open another file. A
manifest cannot have a default for it, so a module never suggests a file of yours.
Devices, pipes and directories are refused. The file is read again for each run in the
native editor; the browser keeps the content you chose until you choose another one or
close the page. The [pattern-list example](../examples/plugins/README.md) finds the
byte patterns listed in a text file.

Enter `*` instead of a path to give the module the text on the clipboard, up to
16 MiB of UTF-8. The browser has a **Use clipboard text** button below the field. A
module cannot ask for the clipboard, and it cannot tell this text from a file. An SSH
session has no clipboard to read.

A `large-file` has the same rules and up to 64 MiB. A module has 16 MiB of memory, so it
reads such a file in parts. The [file-diff example](../examples/plugins/README.md)
compares the open file with another one and lists the differences.

### Microcode listings

The [`microcode` plugin](../plugins/microcode/README.md) decodes the control words of
a microprogram. It needs a profile, a JSON file that says what the bits of a word mean.
For Code, move the cursor to the first word in Hex, press Ctrl+A, choose
`microcode.microcode` and enter the profile. For a listing in a window, choose
**Microcode** in F11 at the first word and then the profile.
The same plugin reads the words of any machine that has a profile. Profiles of the
Intel 8086 and of an invented machine come with it, and
[PROFILES.md](../plugins/microcode/PROFILES.md) describes how to write another one.

Enter on a row goes to the bytes of the word, and F5 and F6 turn the pages of 256
words. The listing is a result window. It does not change the Code view and its decoder.

### Opening a format

For an [NES or Famicom cartridge](nes-cartridges.md), install or load the
[NES plugin](../plugins/nes-cartridge/README.md); without it the editor shows
the file as ordinary bytes. Then choose F4, F2 for
Hex, then F8 for the cartridge header. F5 follows RESET in the current mode.
In Hex, press Enter to decode the same bytes in the editor. `/` places the
selected instruction at the top. F2 shows flags, F3 opens the field editor,
F4 goes to the header bytes and F6 selects banks. F7 browses CHR tiles,
F9 or F12 opens profile assets and F10 lists the cartridge records. The index
of the plugin is under F1, /. Commands with a format condition
check the current document signature when you open the list and again
when you invoke the command.

For a Game Boy or Game Boy Color cartridge, install or load the
[Game Boy plugin](../plugins/gameboy/README.md). F8 then shows the header with its
checksums, F5 goes to the entry and F6 lists the banks. The
[Game Boy Advance plugin](../plugins/gba/README.md) does the same for a `.gba` file, and
F6 selects the address of a multiboot image. For the firmware of an ESP8266 or ESP32
board, load the [Xtensa plugin](../plugins/xtensa/README.md): F8 shows the image header
with its checksum, F5 goes to the entry point, F6 lists the segments with their addresses
and F7 the images of a file that holds several.

For a raw AVR firmware image that starts with `jmp`, the
[AVR plugin](../plugins/avr/README.md) shows the vectors of the ATmega328P on F8
in Hex or Code. Enter opens Code at one, F4 its bytes in Hex, and F5 goes to the reset vector.

F8 in Hex and Decode shows the header of an executable. For another file it can open
an extension that knows the format. The manifest names the files by their bytes:

```text
input=document
format=0:504B0304
format=0:504B0506
```

Each `format=` line has a file offset and up to 16 bytes, both hexadecimal, with `??`
for a byte that can have any value, as in `format=0:E9????????????40`. A module
can have up to four lines, and one match is enough. Such a module reads the whole
file with `input=document`; it cannot ask for values or propose an edit, because F8
runs it at once.

A header that the editor recognizes always comes first. If several extensions match,
the first one in the catalog opens. Staged bytes count. An installed plugin that
matches [loads with the file](#installed-extensions), and the first F8 on a file
without a header loads the rest of the extension directory. Escape in the results
returns to the file. **F8 Header** there shows the editor's own page for a raw file.
The catalog shows `opens with F8` for such an entry. In the browser, F8 and
**Executable headers** work the same way.

The [zip-entries example](../examples/plugins/README.md) opens ZIP archives.

### Names for a module

A module whose manifest says `reads=names` gets your names and comments on its
input, so it can use them in its report or write them in another format. It gets a
copy and cannot change them, so it needs no permission. Comments that another
extension left are included, colors and stale entries are not. The catalog shows
`reads names` for such an entry.

In the editor these are the names you see, saved or not. `--run-extension` reads
them from the sidecar next to the file. A sidecar for another revision of the file
ends the command with an error; reconcile it in the editor first. The
[names-to-header example](../examples/plugins/README.md) writes the names as a C
header.

### Sections for a module

A module whose manifest says `reads=image` gets what the editor knows about the open
file: its name without the directory, the current view and decoder, and for an
executable the format, the base address, the entry point, the mapped ranges and the
sections. So it can show virtual addresses and work on one section without its own
parser. The catalog shows `reads sections` for such an entry. The
[section-entropy example](../examples/plugins/README.md) lists the sections with their
entropy.

### Size of a view

A module whose manifest says `reads=view` learns how many characters and rows of its view
fit into the window, and draws the view again when you resize it. The catalog shows
`fits the window` for such an entry. `--run-extension` has no window, so the module gets
80 columns and 20 rows there.

### Function keys of a view

`key=` lines in a manifest give the view of a module function keys of its own, for
example `key=F5:Fold:Fold both sections`. The bar shows their labels next to **F3 Mark**
and **F4 Keep** while the view is open, and holding Shift, Ctrl or Alt shows the keys with
that modifier. F1 lists them with their descriptions under the help of the module, and
Space there runs the selected one. A dimmed label means that the key does nothing in this
view; press it, or look at the help, to see why.

A module can use F5, F6, F7 and F9, alone or with one of the modifiers. The keys work on
the selected row. They are not there in the list of findings, and they stop with the
module after a canceled or failed answer.

A key can ask for a value first. The manifest joins it to one of the module's
[values](#values-for-a-module) with a line such as `asks=F5:filter`. The key then opens a
field over the view with the last value. Enter passes the new one to the module, which
draws its view again, and Escape returns to the view without a change. The
[library-symbols example](../examples/plugins/README.md) asks for a part of a name this way
and shows the symbols of a static library that contain it.

In the browser each key is a button below the view as well, and its tooltip has the
description. F5 does not reload the page while the view of such a module is open.

### Derived output

A module whose manifest says `output=text` or `output=bytes` can build data from
its input, up to 16 MiB a run: source code, a decoded block, unpacked content.
The module never writes it anywhere. The results show its size, and you decide
whether to save it:

- In the native editor, **F2 Save** asks for a path. Enter creates the file; the
  open document and an existing file are refused, and the path stays in the field
  for a correction. **F2 Append** adds the output to the end of an existing file
  instead, or creates it. Page Down lists earlier paths. `*` copies text output to
  the clipboard, as in the [screen export](#screen-export).
- In the browser, **F2 Save** in the results panel prepares a download link, and
  F2 again starts the download. **Copy** puts text output on the clipboard.

Appending puts nothing between the old end and the output. The editor replaces the
file with a complete copy, so a failure leaves the old file. It refuses a link, the
open document under any name, and a file above 256 MiB.

The output belongs to the results on screen: closing them drops it, and a key that
changes the module's view replaces it. Text output must be valid UTF-8 without NUL
characters. The catalog shows `has output` for such an entry. An extension that
follows the cursor only marks its findings, so its output is ignored. The
[copy-as-c example](../examples/plugins/README.md) writes a marked block as a C
array.

### Private data

A module whose manifest says `storage=private` can keep one block of up to
64 KiB, for example its settings. The editor stores it under the extension ID
after a run or a view key that succeeded; a canceled or failed one stores
nothing. The module cannot name a file or reach the data of another extension,
so it needs no permission. The catalog shows `keeps data` for such an entry.

The native editor and `--run-extension` use the file `extension-ID.data` in
`$XDG_STATE_HOME/hiewbie/extensions`, `~/.local/state/hiewbie/extensions` or
`%LOCALAPPDATA%\hiewbie\extensions`. The browser uses its local storage for this
site. The data survives unload, rescan, restart and a new module version with the
same ID. A module can store parts of a file it analyzed there. **F8 Forget** in
F6 Info, after Y, or **Forget** next to the entry in the browser, removes the data.
Two editors that run the same extension at once keep the data stored last.
An extension that keeps data cannot follow the cursor.

### Edit extensions

A schema 4 plugin manifest may declare `capability=edit` before its optional help. Such a
module may change its copy of the input, and the editor then offers the
changed bytes as a proposal. The catalog detail line shows
`proposes edits` for these entries.

With `capability=resize` instead, a module may replace ranges of its input with more
or fewer bytes, so the file can get longer or shorter. One run may replace up to 256
ranges with at most 64 KiB each and 1 MiB in all. It also works with
`input=document`, and then reaches any part of the open file. The catalog shows
`proposes edits, can resize`. The summary then counts the removed and the added bytes,
as in `-11 +4 bytes in 1 range, 00000000-0000000A`, and another line says whether the
bytes after the change move. All ranges are one undoable edit. A device keeps its
length, so such proposals are discarded there. The
[hex-to-bytes example](../examples/plugins/README.md) replaces hexadecimal text with
the bytes it spells. Any other `capability=` value rejects the manifest.

When the run finishes, the dialog names the extension, the number of changed
bytes and ranges, the first and last changed offsets, and the first change as
hex bytes before and after. **Enter** applies the proposal as one undoable
edit and enters edit mode; the bytes stay pending until **F9** saves
them, and Ctrl+Z undoes them. **Escape** or Ctrl+C discards the proposal and
shows the findings. Nothing reaches the document before Enter.

**F5 Allow** applies the proposal and applies the module's later proposals
without asking. **F8 Deny** discards it and discards the later ones. Either
decision belongs to that exact module, its ID and SHA-256, and lasts until
the module is unloaded with F9 in the catalog or by a rescan, or until the
editor exits. A changed module asks again. The catalog detail line shows
`edits allowed` or `edits denied`. An allowed proposal still goes through
the same checks and stages one undoable edit; the status line names
the module.

**Alt+F5 Always** and **Alt+F8 Never** make the same decisions and save
them in `extension-grants.json` in the configuration directory
(`$XDG_CONFIG_HOME/hiewbie`, `~/.config/hiewbie`, or `%APPDATA%\hiewbie`).
The file holds the extension ID, the module SHA-256, the decision, and the server if
it is about [requests](#requests-to-a-server); no paths or document bytes. A saved decision survives unload, rescan and
restart, and still matches only that module: an updated module asks again.
The catalog shows `edits always allowed` or `edits never allowed`. **F8
Forget** in F6 Info asks, then Y removes the session and saved decisions of
the selected extension, and its private data. When the file cannot be written, nothing is saved and
the proposal stays in the review. A file at that path that is not a list
of decisions is reported in the catalog and never replaced.

A read-only document, or a run started in Text view,
discards the proposal and says why: Text view has its own edit encodings,
so run edit extensions from Hex or Decode.
The editor applies a proposal only to the document revision the module read;
a proposal from an earlier revision or another document is rejected. A module
without the capability can still write to its buffer, but the host never
reads it back.

The browser shows the same summary and preview in the findings panel.
**Apply** stages the bytes as one undoable edit; F9 saves the browser session
and Undo reverts them. **Allow** and **Deny** record the same decisions as F5
and F8 until the page reloads. **Always** and **Never** save them in the
browser's local storage for this site, shared by the documents open in the
page; a browser without local storage refuses them. **Forget** next to an
entry in the Extensions panel removes its decisions and its private data. **Esc Discard**, or Escape, discards the
proposal and shows the findings.
