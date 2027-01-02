# HIEW UX decisions

[HIEW 8.63](reference/hiew-8.63.md) is the baseline. This register tracks
intentional differences separately from bugs and gaps in the evidence.
The owner decides each one after seeing the comparison in the conversation.
No screenshots, recordings, private paths, or original runtime files belong
in the register. Use the
[design code](../.agents/skills/hiew-design-code/SKILL.md) for measurements.

Give each difference its own ID. Record the starting state, keys, reference
result, proposed result, user impact, and the decision with its scope.
Use **Pending** until the owner explicitly decides. An accepted difference
applies only to its stated scope. For a declined proposal, keep the baseline
and link a regression. A visual bug has no implicit approval.

The built-in Help lists the approved differences that a user of HIEW notices. Such an
entry ends with a paragraph of this form, in plain text and with one of the parts of the
program that the list has:

```text
**In Help**, Code: What hiewbie does. What HIEW does. *Why:* The reason.
```

`HIEWBIE_UPDATE_DIFFERENCES=1 cargo test -p hiewbie --bin hiewbie differences` writes the
list. The same test fails when the two differ or when the entry is not approved.

One general rule applies to formats that hiewbie reads and HIEW 8.63 does
not. The owner set it on 2026-12-19 with [NES-02](#nes-02). F8 shows
information specific to the format, drawn with HIEW's windows, colors and
keys. Hiewbie does not show HIEW's MZ reading of such a file only to match
HIEW. Each such window still needs its own entry.

A second rule is from 2026-12-25: keep what users of HIEW are used to, and do not
copy its errors, its loss of data or the limits of DOS and Windows. For a processor
that HIEW does not know, its way to draw rows is not a limit either. Such
differences still get an entry. The color of a window has a meaning: red is for
warnings and for actions that cannot be taken back.

A third rule is from 2027-01-01: each new function looks as if it had always been a part
of HIEW. A list is a cyan window with a double frame, the names of its columns in the
upper border, and its keys on the function bar. What a row has no place for is in a window
on a key, such as F2 `Info`. An approved function does not approve a window that looks
different.

## Questions, progress and key texts

The owner decided these on 2026-12-25 for
[#1192](https://github.com/stokaro/hiewbie/issues/1192). They cover every window of
the native editor.

### WIN-01

**Approved by the owner on 2026-12-25**. HIEW 8.63 draws each question in red, for
example `Copy and overwrite block` after Shift+F5 (44×3 at 11,18, 80×25), and
answers with Y and N. Hiewbie keeps the window, its place and the answers in the
lower frame. Red stays for warnings and for actions that Undo does not take
back, and there only Y means yes. An ordinary question is black on gray, and Enter
means yes too. Ordinary are block copies and moves, the changes of an extension,
the PE checksum, the import of a names file, a dense copy and the return of a
file that an interrupted save set aside. A question about an existing file names the
file, because the window covers the path. The regressions are
[`ordinary_questions_are_gray_and_take_enter`](../crates/hiewbie/src/terminal/window_key_tests.rs)
and
[`red_questions_need_y`](../crates/hiewbie/src/terminal/window_key_tests.rs).

**In Help**, Windows: Only a question about a loss is red and needs Y. Others are gray,
and Enter means yes. HIEW draws all of them red. *Why:* Red means that Undo does not
help.

### WIN-02

**Approved by the owner on 2026-12-25**. HIEW 8.63 shows work in a green window with a
dark `[x]` and no word about Escape, which stops it. Hiewbie shows the same window
with ` Esc ` in the middle of the lower frame. A click on `[x]` stops the work too.
When the work can no longer stop, for example while a file is being replaced, the
window has neither. The regression is
[`a_progress_window_names_esc_only_while_it_can_stop`](../crates/hiewbie/src/terminal/window_key_tests.rs).

**In Help**, Windows: A window of long work names Esc, which stops it. HIEW does not say
so. *Why:* You know that you can stop.

### WIN-03

**Approved by the owner on 2026-12-25**. Like HIEW 8.63, hiewbie names keys on the function
bar and in Help, not inside a window. The exception is a key that does something
unusual in that window. The lower frame names it in the form of HIEW's
`Enter filename, '*' = save to clipboard`, for example `'Enter' = preview` in the
header field, `'Space' = switch the hit` in Replace in files and `'Tab' = view` in
the results of an extension. The regression is
[`a_window_names_only_unusual_keys`](../crates/hiewbie/src/terminal/window_key_tests.rs).

### WIN-04

**Approved by the owner on 2026-12-27** for [#1614](https://github.com/stokaro/hiewbie/issues/1614). HIEW 8.63 shows
an error in a red window with a short text. Hiewbie has messages with a path or with
the reason of the system, and shows them on the last row of the view. A message that is
longer than the row takes as many rows from the bottom as it needs, so that the reason
at its end is visible. A message that fits keeps its one row. In Hex the row of the
edited byte stays visible, and the message is above it. The regression is
[`a_long_message_shows_its_whole_text_and_keeps_the_edited_row`](../crates/hiewbie/src/terminal/tests.rs).

The owner added a limit of a third of the screen. A longer message opens in the window
` Message ` with the whole text, and the lower frame names the lines that it shows, such as
` 1-17 of 40 `. The arrow keys, PgUp, PgDn, Home, End and the wheel scroll, and another key
closes it ([#1632](https://github.com/stokaro/hiewbie/issues/1632)):
[`a_message_longer_than_a_third_of_the_screen_scrolls_in_a_window`](../crates/hiewbie/src/terminal/tests.rs).

**In Help**, Files: A long message takes as many rows as it needs. HIEW has short texts
only. *Why:* The reason at the end of a message stays visible.

## H20 x86 assembly

The [paired source and selection tables](evidence/x86-8.63-family-matrix.md)
use registered 8.63 on Windows x64 at 100×35. These decisions cover ISA-001,
ISA-002, ASM-001 and ASM-007 in the [x86 assembler](../crates/hiewbie-core/src/assembly/x86.rs)
and [native picker](../crates/hiewbie/src/terminal/assembly.rs) from
[#809](https://github.com/stokaro/hiewbie/pull/809). See the
[migration notes](commands.md#decode-assembler).

### H20-01

**Accepted by the owner on 2026-12-16** in [#681](https://github.com/stokaro/hiewbie/issues/681).
Open F2 in Decode edit, enable F4 and submit `add eax,1` or `sal eax,1`.
HIEW presents longer alternatives first. Hiewbie sorts by length and bytes.
With F4 off both editors select the same short encoding. With F4 on a
different row can be needed to keep the original instruction length.
Keep the shortest encoding first so that the first row matches the
default. The [candidate regression](../crates/hiewbie-core/src/assembly/tests.rs)
checks the full order, including ties. The [native F4 test](../crates/hiewbie/src/terminal/assembly_tests.rs)
selects the second row in both cases and undoes the patch.

**In Help**, Code: The shortest form of an instruction is the first row of the choice.
HIEW starts with longer ones. *Why:* The first row is what Enter writes without the
choice.

### H20-02

**Accepted by the owner on 2026-12-16** in [#681](https://github.com/stokaro/hiewbie/issues/681).
Enter `vaddps xmm1,xmm2,[eax]` in 16-bit Decode edit. HIEW wrote
`C5 E8 58 08`. Hiewbie includes a leading 67h to request the 32-bit
address register explicitly. This requires one more byte in the patch.
The 16-bit listing still interprets C5 as a legacy opcode.
The [native](../crates/hiewbie/src/terminal/assembly_tests.rs) and
[browser](../scripts/web_smoke.mjs) tests use the same five-byte span.

### H20-03

**Approved by the owner on 2026-12-24** for
[#1307](https://github.com/stokaro/hiewbie/issues/1307). In Decode edit, open
F2 on a one-byte instruction and enter `jmp 10` in 32-bit code. HIEW 8.63
writes the five bytes at once, so the four bytes after the old instruction are
lost without a word. Hiewbie writes the same bytes, and first asks
`Overwrite the next 4 bytes ?` in HIEW's red question window. Y writes, N and
Esc return to the input. `confirm_longer_instruction` in a profile turns the
question off. It is off in the `hiew-8.63` profile. The regression is
[`assembler_asks_before_a_longer_instruction_overwrites_the_next_bytes`](../crates/hiewbie/src/terminal/assembly_tests.rs).

**In Help**, Code: A new instruction that is longer asks before it overwrites the next
ones. HIEW overwrites them without a word. *Why:* The bytes behind it are not lost by
accident. confirm_longer_instruction turns the question off.

### H20-04

**Declined by the owner on 2026-12-27** for [#1307](https://github.com/stokaro/hiewbie/issues/1307).
Hiewbie now follows HIEW 8.63. A 16-byte raw file ends with the two-byte `7405`. In Decode
edit, choose the four-byte encoding of the same `jz` and press F9. Both editors write all
four bytes, and the file has 18 bytes after that. The proposal refused the instruction with
`The instruction needs 4 bytes. The file ends after 2.` Hiewbie still says this for a device,
which cannot grow. It also names the number of the added bytes before F9, which HIEW does
not. Everywhere else both editors only overwrite. The regressions for
[#1629](https://github.com/stokaro/hiewbie/issues/1629) are
[`an_instruction_at_the_end_of_the_file_adds_its_bytes`](../crates/hiewbie-core/src/command/assembly_patch_tests.rs)
and
[`assembler_asks_before_a_longer_instruction_overwrites_the_next_bytes`](../crates/hiewbie/src/terminal/assembly_tests.rs).

### H20-05

**Approved by the owner on 2026-12-27** for [#1320](https://github.com/stokaro/hiewbie/issues/1320). A PE32
file has its code at file offset 200h and address 401000h. In Decode edit, enter
`mov eax,[230]`. HIEW 8.63 writes `A1 30 02 00 00`, the address 230h, and
shows it as `[000000230]`. Its rows show the stored address of a 32-bit operand
also in edit. The rows of hiewbie show the file offset of the data
([DEC-17](#dec-17)), so hiewbie reads 230h as a file offset and writes
`A1 30 10 40 00`. `mov eax,[.401030]` gives the same bytes in both editors. In
hiewbie `mov eax,[.230]` gives `A1 30 02 00 00`, and the row shows this operand as
`[.00000230]`. In a PE32+ file both read `[230]` as a file offset, and both read the plain
number of a branch as one.

A plain number that is no file offset of the image is an error in hiewbie. HIEW takes
`mov eax,[401030]` of a PE32 file as the address, writes `mov ecx,[401040]` of a PE32+
file relative to RIP as if the number were an offset, and writes
`A1 40 10 00 40 01 00 00 00` for `mov eax,[140001040]`. In hiewbie the address needs its
dot. For ``mov eax,[.1`40001040]`` it lists the shorter form relative to RIP first, which
reads the same address, and the form of HIEW after it. The regressions are in
[`assembly_number_tests.rs`](../crates/hiewbie-core/src/command/assembly_number_tests.rs).

The owner chose that a number means what the view shows, in 32-bit and 64-bit images, that
an address has a dot beside file offsets, and that an offset without an address is an
error ([#1630](https://github.com/stokaro/hiewbie/issues/1630)). `[eax+230]` keeps its
meaning.

**In Help**, Code: The number in mov eax,[230] is what the rows show: a file offset in
the view of offsets, an address in the other view. HIEW always writes it as an address.
*Why:* The instruction reads the byte that you see. A dot, [.401030], always means an
address.

### H20-06

**Approved by the owner on 2026-12-25** for
[#1334](https://github.com/stokaro/hiewbie/issues/1334). The owner saw what both
editors write in this example, and was told which row comes first with
CommandSelect on. In 64-bit Decode edit, open F2 on `48 83 E4 F0` and press Enter
without typing. HIEW 8.63 writes `48 81 E4 F0 00 00 00`: the constant -10h becomes
0F0h, and the next three bytes of the code are lost. It also shortens `endbr64`
and drops prefixes.
Hiewbie keeps the stored bytes of every instruction and moves on. With
CommandSelect on, the stored bytes are the first row of the list. The other
encodings follow in the order of [H20-01](#h20-01). The regressions are
[`assembler_keeps_the_stored_bytes_of_an_unchanged_text`](../crates/hiewbie/src/terminal/assembly_tests.rs)
and `the_text_of_every_instruction_gives_its_stored_bytes` in the
[core tests](../crates/hiewbie-core/src/command/assembly_patch_tests.rs).

**In Help**, Code: Enter without a change keeps the bytes of the instruction. HIEW can
write another form. *Why:* A look at an instruction does not change the file.

### H20-07

**Approved by the owner on 2026-12-25** for
[#1342](https://github.com/stokaro/hiewbie/issues/1342). The owner saw the field of
both editors in this example. In 64-bit Decode edit, open F2 on `48 83 E4 F0`.
Both editors show the row as `and rsp,0F0`. The field of HIEW 8.63 has the same
text, and the assembler reads `0F0` as 240. After a change of `rsp` to `rbx` HIEW
writes `48 81 E3 F0 00 00 00`, so the constant has changed too. The field of
hiewbie has `and rsp,-010`, and the change gives `48 83 E3 F0`. The row keeps the
text of HIEW. A typed `0F0` means 240 in both editors. The regression is
`the_text_of_every_instruction_gives_its_stored_bytes` in the
[core tests](../crates/hiewbie-core/src/command/assembly_patch_tests.rs).

### H20-08

**Approved by the owner on 2026-12-30.** Open the Decode assembler on the
[generated DOS far call](reference/hiew-8.63.md#dos-mz-decode-assembly).
HIEW 8.63 leaves the instruction intact when Del is the first key.
In hiewbie the first Del clears the line. This gives a blank input before
typing without changing any bytes. In both editors a first printable
character replaces the instruction and Home then Del deletes just its
first character. The [assembler tests](../crates/hiewbie/src/terminal/assembly_tests.rs)
check the initial field, caret movement and the next instruction.

## H22 annotation controls

The owner decided H22-01 to H22-05 on 2026-12-18 in
[#667](https://github.com/stokaro/hiewbie/issues/667). H22-11 and H22-12
come from FK-39; the owner approved both on 2026-12-19. H22-13 to H22-18
come from the Names file key capture of
[#942](https://github.com/stokaro/hiewbie/issues/942); the owner decided them
on 2026-12-19.
The [paired observations](evidence/annotation-interchange.md) use generated
data. Saved bytes, sidecars and field geometry are separate from these decisions.

### H22-01

**Approved by the owner on 2026-12-18.** Create a name and a comment at
one address, open F12 and press Delete. The reference left both entries in
the list. Hiewbie removes the selected entry immediately in memory. Keeping
that shortcut allows precise removal alongside the reference's clear-field
gesture. The regression is
[`h22_confirming_a_color_exposes_the_whole_mark_and_cancel_keeps_the_block`](../crates/hiewbie/src/terminal/annotation_view_tests.rs).

### H22-02

**Declined by the owner on 2026-12-18.** At a named byte in Hex the measured
reference printed the name and comment over the byte rows. The proposal kept
them in the status area. Hiewbie now follows the reference: black on gray
(70h) from the cell after the row address and its colon, the name four rows
below the cursor and the comment, with its semicolon, on the next row. When
that second row would fall below the last Hex row, both start four rows above
the cursor. The text stops two cells before the right edge and disappears when
the cursor leaves the byte. A name or comment that an extension owns keeps its
`[owner]` prefix, as in Names. The label of a temporary extension mark has no
HIEW counterpart and stays on the status line, so it never covers byte rows.
Text keeps the status line. Decode follows HIEW since
[#1175](https://github.com/stokaro/hiewbie/issues/1175): names stand in the
address column and a comment ends its row. **Accepted by the owner on
2026-12-18:** the `[owner]` prefix before an extension's name or comment in
the Hex overlay, and the temporary mark label on the status line in every
view. Both apply only to entries and marks that come from an extension; the
user's own names and comments print exactly as HIEW prints them. The
regressions are
[`h22_hex_prints_the_name_and_comment_over_the_rows_as_hiew_does`](../crates/hiewbie/src/terminal/annotation_view_tests.rs),
[`h22_hex_notes_move_above_the_cursor_near_the_last_row_and_stop_before_the_edge`](../crates/hiewbie/src/terminal/annotation_view_tests.rs)
and [`findings_marked_with_f3_underline_bytes_until_cleared_or_unloaded`](../crates/hiewbie/src/terminal/extensions_tests.rs).

### H22-03

**Approved by the owner on 2026-12-18.** With no completed block, Alt+M had
no visible effect in the measured reference. Hiewbie opens the palette for
the current byte, so a single byte can be marked directly. The regression is
[`h22_palette_arrows_wrap_each_half_and_enter_keeps_any_of_the_256_attributes`](../crates/hiewbie/src/terminal/annotation_view_tests.rs).

### H22-04

**Declined by the owner on 2026-12-18.** With a completed block, Alt+M opened
a palette in the reference. The proposal offered four named colors with digit
shortcuts. Hiewbie now opens the measured palette: a centered 58×21 gray
surface with a dimmed shadow, the Hex table name (`As Is`) at the top, a row of
low digits and sixteen rows of characters, and `Color: XX` in the bottom frame,
drawn in attribute XX. It starts at 70h, then at the last chosen attribute.
Up and Down change the background, Left and Right the foreground, each wrapping
within its four bits. Enter or Page Up applies, Esc cancels and keeps the block, and the
function bar is blank. The digit shortcuts are gone.
Enter applies any of the 256 attributes, as HIEW does. The owner decided on
2026-12-18 to store them all and accepted that hiewbie versions before
[sidecar version 4](annotations.md#sidecar-contract) do not read a file with
such a mark. Attributes 1Eh, 30h, 1Ah and 1Dh keep the yellow, cyan, green
and magenta names, so a file with only those colors is still written in the
older version. The regressions are
[`h22_alt_m_opens_the_measured_hiew_palette`](../crates/hiewbie/src/terminal/annotation_view_tests.rs),
[`h22_palette_arrows_wrap_each_half_and_enter_keeps_any_of_the_256_attributes`](../crates/hiewbie/src/terminal/annotation_view_tests.rs)
the sidecar version tests in
[`sidecar.rs`](../crates/hiewbie-core/src/annotations/sidecar.rs)
and the `revision_bound_annotations` scenario in the [PTY suite](../scripts/pty_smoke.py).

### H22-05

**Approved by the owner on 2026-12-18.** After moving beyond a cyan range,
Alt+N then Enter cleared the highlight in the reference probe. Hiewbie uses
Alt+N to follow the next range and F12 Delete to remove it. The follow
operation preserves the range and records the origin for Backspace. The
regression is
[`h22_confirming_a_color_exposes_the_whole_mark_and_cancel_keeps_the_block`](../crates/hiewbie/src/terminal/annotation_view_tests.rs).

### H22-11

**Approved by the owner on 2026-12-19.** Open Names with F12 and hold Ctrl.
HIEW leaves the Ctrl layer blank. Hiewbie adds Ctrl+F3 `Bkmark`: it saves
the eight screen bookmarks of each view with the names in the sidecar, or
stops saving them. Before FK-39 this was F3 in hiewbie's Names window, a
slot that HIEW gives to Local. The opt-in has no other key. The addition
gives the user a persistence choice that HIEW lacks, on a layer that HIEW
leaves empty. The regression is
[`names_ctrl_layer_keeps_bookmarks_reconciliation_and_reattach`](../crates/hiewbie/src/terminal/names_list_tests.rs).

### H22-12

**Approved by the owner on 2026-12-19.** Change a file after saving its
names, reopen it and press F12. HIEW has no revision-bound sidecar and lists
the names as they are. Hiewbie adds a revision check: it draws the entries
of the other revision gray (37h); Enter on one reports that it is stale, and
Load, Store, Import and Export stay unavailable. Ctrl+F4 `Recon` keeps the
entries for this revision, and Ctrl+F5 `Attach` moves the selected entry to
the cursor or the completed block. Before FK-39 these were F4 and R in
hiewbie's Names window; HIEW gives F4 to Global and R to the typed-letter
search. With these additions the user can repair names after an edit outside
the editor instead of losing them. The regression is
[`names_ctrl_layer_keeps_bookmarks_reconciliation_and_reattach`](../crates/hiewbie/src/terminal/names_list_tests.rs).

**In Help**, Names: The names of a changed file are gray in the list. HIEW shows them as
before. *Why:* They can be at the wrong place now. Ctrl+F4 keeps them for the new
version.

### H22-13

**Approved by the owner on 2026-12-19.** In Names, press F12 or Shift+F12
and enter a path that ends in `.map` or `.lldmap`. HIEW 8.63 reads and
writes only NAMET text with these keys; a map file gives one `Syntax` line
per line. Hiewbie keeps its checked linker map routes on the same keys: F12
opens its map review, where F2 merges and F3 replaces the names and
comments, and Shift+F12 writes the map dialect that the name selects. A
NAMET or `.names` path follows HIEW exactly. The routes keep the imports
from COFF, GNU ld, LLD, Borland and DeDe maps that hiewbie already offers.
The regression is [`names_transfer`](../scripts/pty_smoke.py).

### H22-14

**Approved by the owner on 2026-12-19.** Press F6 with a distance that
would move a name before offset 0 or past the end of the file, or a local
address outside the backed sections; or import or load a record at such an
address. HIEW 8.63 moves or adds the entry. A name before offset 0 shows
`FFFFFFF4`. Hiewbie refuses overflow, underflow, file offsets outside
the file, and virtual addresses in gaps or ambiguous mappings. It checks
all entries before applying the move. The owner decided "Reject arithmetic overflow and
underflow. Support names at valid virtual addresses without file-backed
bytes, including BSS and zero-filled sections. Clearly mark such names and
disable file navigation when no corresponding file offset exists. Preserve
transactional behavior for invalid operations. Track virtual-only names as
a separate core enhancement if necessary." [#1073](https://github.com/stokaro/hiewbie/issues/1073)
keeps virtual names and comments in a unique zero-fill range, including
BSS. Names and Decode mark them `[virtual]`. Enter reports the missing
file offset without moving. [Sidecar version 5](annotations.md#sidecar-contract),
NAMET and binary Names preserve them. The regressions include
[`virtual_only_names_mark_the_list_and_decode_and_never_navigate_to_a_file_byte`](../crates/hiewbie/src/terminal/names_list_tests.rs),
[`names_f6_shifts_the_names_from_the_selected_one_and_reports_the_count`](../crates/hiewbie/src/terminal/names_list_tests.rs)
and
[`names_f12_imports_after_shift_offsets_and_reports_the_skipped_lines`](../crates/hiewbie/src/terminal/names_file_tests.rs).

### H22-15

**Approved by the owner on 2026-12-19.** Mark a range with Alt+M and press
F12. HIEW 8.63 does not list color marks in Names, and F8, F10 and F11
ignore them. Hiewbie lists each mark with a two-cell swatch in the mark's
palette attribute, its color and its length, such as `■■ Green  length 4`,
so that Enter follows it and Delete removes it ([H22-05](#h22-05)).
Ctrl+F2 `Colors`, on the Ctrl layer that HIEW leaves blank, cycles the list
through every entry, names and comments only, and color marks only. Every
entry is the default; the other two add ` Names ` or ` Colors ` after HIEW's
marker in the top frame. F2 and the other HIEW keys work as before, and F8,
F10 and F11 keep and ignore the marks as HIEW does. The owner decided: "Keep
color marks visible in the Names list and preserve keyboard deletion via
F12 → Delete. Add a color swatch alongside the textual color name and range
length. Introduce a keyboard-accessible filter cycling between All, Names
only, and Color marks only, with All as the default. Preserve existing HIEW
navigation and shortcuts. Document this as an intentional UX improvement
over HIEW." The regression is
[`names_ctrl_f2_cycles_names_and_color_marks_shown_with_a_swatch`](../crates/hiewbie/src/terminal/names_list_tests.rs).

**In Help**, Names: Marked ranges are in the list of names, with color and length.
*Why:* You find a mark again without a search.

### H22-16

**Approved by the owner on 2026-12-19.** Import a NAMET file with 30 lines
at the addresses of existing names at 80×25. HIEW 8.63 shows 16 lines and
`...and more (13)...`, one fewer than the 14 lines it does not show;
Enter, Space, Y and Escape close the window. Hiewbie keeps the window and
its first 16 lines, counts the lines below them, `...and more (14)...`, and
shows the range and the total in the bottom frame, ` 1-16 of 30 `. Up,
Down, Page Up, Page Down, Home and End scroll the lines; when the rest fits,
the last row shows a line instead of the count. Other keys close the window
as in HIEW, and a report that fits has no range and closes at any of these
keys too. The owner decided: "Display the correct number of hidden entries.
Make the import report scrollable using Up/Down, Page Up/Down, Home and End,
so every conflict can be inspected. Preserve HIEW's visual layout and
display the current visible range and total count. Document this as an
intentional UX improvement over HIEW." The regression is
[`names_f12_report_counts_and_scrolls_the_lines_it_cannot_show`](../crates/hiewbie/src/terminal/names_file_tests.rs).

### H22-17

**Approved by the owner on 2026-12-19.** Store names with F11 next to a
file as `<file>.names` and open the file again. HIEW 8.63 loads that file
and lists its names. Hiewbie prefers its sidecar, which checks that the file
has not changed. Without a sidecar it asks `Import names from <file>.names`
in HIEW's question window: Y imports, N or Escape skips the file until the
next visit. An import replaces the names and comments as F10 does and saves
them in the sidecar at once; the `.names` file stays as it is. The profile
key `autoload_names` chooses `ask`, the default, `always`, which imports
without asking as HIEW does and which the `hiew-8.63` profile uses, or
`never`. F10 still loads any `.names` file.
The owner decided: "Prefer a revision-matched Hiewbie sidecar. When no
sidecar exists and a sibling .names file is detected, offer a one-time
import with an option to remember the decision. Persist imported metadata
using Hiewbie's native sidecar format without modifying the original .names
file. Provide a configurable automatic import mode for HIEW compatibility.
Preserve explicit F10 loading." On 2026-12-22 the owner dropped the option
to remember the decision in the window: Y and N are enough, and the profile
key covers the rest ([#1190](https://github.com/stokaro/hiewbie/issues/1190)).
The regressions are
[`names_beside_a_document_are_offered_when_it_has_no_sidecar`](../crates/hiewbie/src/terminal/names_file_tests.rs)
and `names_transfer` in the [PTY suite](../scripts/pty_smoke.py).

**In Help**, Names: A .names file beside the program is imported after a question. HIEW
loads it at once. *Why:* The names can be for another version of the file.

### H22-18

**Approved by the owner on 2026-12-19.** Import names with F12, close Names
and press Esc in the view. HIEW 8.63 asks `Names are changed. Save to file ?`
in the red F8 box; N and Esc quit without storing them. After Esc closed the
import report, it asked `Really quit (Y)es or (N)o ?` instead, as after an
aborted run ([FK-53](#fk-53)). After F10 or F11 followed by F8 it quit
without asking. Hiewbie asks `Unsaved annotations` with S to save the
sidecar, D to discard and Esc to stay, whenever the names, comments or marks
differ from the sidecar. The sidecar keeps the names with the file revision,
and Esc does not lose them. The regression is `names_transfer` in the
[PTY suite](../scripts/pty_smoke.py).

### H22-19

**Approved by the owner on 2026-12-22.** Load or store the names of a file with F10
or F11 in a `.names` file of another folder, save with Ctrl+F10 and open the
file again. HIEW 8.63 [forgets that path](reference/hiew-8.63.md#external-names-file-and-savsta)
and proposes `<file>.names`. HIEW 8.68 keeps the path in its state file.
Hiewbie keeps it in the sidecar and proposes it in F10 and F11, as
[#193](https://github.com/stokaro/hiewbie/issues/193) asks. The names still
come from the sidecar, nothing is read before Enter, and a sidecar of
another revision does not propose the path. The regressions are
[`the_names_file_of_load_and_store_is_proposed_on_the_next_visit`](../crates/hiewbie/src/terminal/names_file_tests.rs)
and `names_association` in the [PTY suite](../scripts/pty_smoke.py).

### H22-20

**Approved by the owner on 2026-12-22.** Open a PE file `app.exe` with a
linker map `app.map` and no sidecar beside it. HIEW 8.63 ignores the map.
Hiewbie asks `Import names from app.map` in HIEW's question window, with the
same answers as [H22-17](#h22-17). The profile key `autoload_map` chooses
`ask`, the default, `always` or `never`. The `hiew-8.63` profile uses `never`.
Hiewix 1.00 announced automatic loading of a `.map` for PE. The
[rules](annotations.md#linker-map-beside-a-pe-file) for order and conflicts
are hiewbie's ([#193](https://github.com/stokaro/hiewbie/issues/193)). The
regressions are
[`a_linker_map_beside_a_pe_file_is_offered`](../crates/hiewbie/src/terminal/names_file_tests.rs)
and `names_association` in the [PTY suite](../scripts/pty_smoke.py).

**In Help**, Names: A linker map beside a PE file is offered for import. HIEW 8.63
ignores it. *Why:* The names of the linker are in the code at once. autoload_map changes
the question.

### H22-21

**Approved by the owner on 2026-12-25.** The owner decided on 2026-12-24 that a name
at an exported address is an alias ([DEC-17](#dec-17)). In a file with exports press
Shift+F12 on one of them in Decode. HIEW 8.63 puts the export name into the field and answers Enter
with `Error 422`. Hiewbie adds lines above the field, `Export: Alpha` and
`User-defined name:`, and leaves the field empty or shows the alias. An address
without a name in the file has HIEW's window. In Names, Ctrl+F6 `Info`, which
HIEW leaves blank, shows the alias together with the names of the file, and F9
and the typed letters find the entry by both. Removing the alias brings the export
name back. Info also says where the entry comes from: the user, an extension, a map
file or a names file, as the owner asked
([#1543](https://github.com/stokaro/hiewbie/issues/1543)). The
[observation](reference/hiew-8.63.md#names-comments-and-keys-in-decode) has HIEW's side.
Regressions:
[`a_name_at_an_exported_address_is_an_alias`](../crates/hiewbie/src/terminal/names_list_tests.rs),
[`names_find_an_alias_by_the_name_of_the_file`](../crates/hiewbie/src/terminal/names_list_tests.rs),
[`info_names_the_source_of_each_entry`](../crates/hiewbie/src/terminal/names_list_tests.rs) and
[`a_name_of_the_user_keeps_the_names_of_the_file`](../crates/hiewbie-core/src/command/file_names.rs).

**In Help**, Names: Shift+F12 at an exported address adds your own name, and the export
name stays. HIEW says Error 422. *Why:* You can name each address.

## H22 Strings

The following Strings comparisons use registered 8.63 on Windows x64
at 80×25 and 100×35. See [the fixtures and results](evidence/strings-boundaries.md)
for SEARCH-003 and [#804](https://github.com/stokaro/hiewbie/pull/804).

### H22-06

**Accepted by the owner on 2026-12-16** in [#672](https://github.com/stokaro/hiewbie/issues/672).
Follow the `AL*` match with Enter and press Backspace. HIEW uses the
earlier Hex location if available. Hiewbie returns to the selected row of
the filtered list, keeping the previous Goto behind it. The
[list return](../crates/hiewbie/src/terminal/strings.rs) lets the user
continue through the matches. Reaching the earlier location takes an
extra step.

**In Help**, Search and Goto: After Enter in the list of strings Backspace returns to
its row. HIEW returns to the place before the list. *Why:* You go on through the found
strings.

### H22-07

**Approved by the owner on 2026-12-18** in [#667](https://github.com/stokaro/hiewbie/issues/667)
as a hybrid that takes the best of both: the window position as in HIEW,
HIEW's status line in the bottom frame, and hiewbie's status line kept at
the top. Open Alt+F6 at 80×25 or 100×35. Both applications inset the frame six columns
from each side, from row 3 to four rows above the bottom, with the close box
above its right corner. The bottom frame shows the count, type and minimum
length centered, as in ` 6 [A01 minlen=4] `. Hiewbie keeps its summary row
with type, scope, minimum, page, count and paging state, the length and
encoding columns for multiple profiles, and ` Strings ` as the top title,
where HIEW shows the filter mask. The first string therefore starts one row
lower and 25 cells further right than in HIEW. **Accepted by the owner on
2026-12-18:** the ` Strings ` top title in place of the filter mask, and the
first string on the row after the summary. This covers the Alt+F6 list at
every terminal size; the frame, the bottom status and the other rows follow
HIEW as described above. The regression is
[`h22_strings_list_takes_the_hiew_frame_and_bottom_status_and_keeps_the_summary`](../crates/hiewbie/src/terminal/strings_tests.rs).

### H22-08

**Accepted by the owner on 2026-12-16** in [#672](https://github.com/stokaro/hiewbie/issues/672).
Store a run crossing or starting at 10000h. HIEW inserts 07h at the
boundary in the tested rows. Hiewbie keeps the payload contiguous and
places the marker only after a terminated run. This preserves the
string bytes at the cost of a different export length. See
[Store](../crates/hiewbie-core/src/strings/store.rs) and the [boundary
tests](../crates/hiewbie-core/src/strings_tests.rs).

### H22-09

**Approved by the owner on 2026-12-18** in [#667](https://github.com/stokaro/hiewbie/issues/667).
After Store, Page Down in the original referred to history without
showing the completed path in the sampled result. Hiewbie lists successful
paths for recall without submitting them. The regression is
[`strings_store_prefills_only_the_last_published_path`](../crates/hiewbie/src/terminal/strings_tests.rs).

### H22-10

**Approved by the owner on 2026-12-18** in [#667](https://github.com/stokaro/hiewbie/issues/667).
In Store, submit a path with a missing parent directory. Hiewbie keeps the
failed submission editable under
[#376](https://github.com/stokaro/hiewbie/issues/376). The original
dismissed the sampled missing-parent draft. The regression is
[`strings_store_requires_plain_press_and_keeps_failed_write_editable`](../crates/hiewbie/src/terminal/strings_tests.rs).

## Binary display tables

The [December 21 comparison](evidence/binary-table-editing.md) extends the
[original replay](evidence/hiew-8.63-windows-binary-tables.json). It separates
display, input, and persistence. The [native tests](../crates/hiewbie/src/terminal/binary_table_tests.rs)
check the caret, the visible cells, and the transaction. The
[PTY test](../scripts/pty_smoke.py) `hex_translation_tables` also saves
and reopens each edited file. These four decisions apply to native Hex.

### H25-01

**Approved by the owner on 2026-12-21.** In Unicode OEM/Even, select
offset 00h in `41 00` and press F3. HIEW starts at column 13 of `0041`.
Typing `5` then `2` shows `5041` then `5241`. F9 writes `41 52`.
Hiewbie starts on the selected byte at column 15, shows `0051` at 16,
then `0052` at 13 as the caret advances to byte one. F9 writes `52 00`.
Esc restores `41 00` in both. The caret identifies the nibble that the
next digit will change, even when physical order takes it left on screen.
See `h25_first_edit_digit_points_to_the_low_byte_of_the_word` and
`h25_high_byte_edit_advances_to_the_next_physical_byte_at_either_alignment`.
The [character-column checks](evidence/binary-table-editing.md#unicode-oem-character-input)
also follow Tab back to a physical byte after editing a complete pair.

### H25-02

**Approved by the owner on 2026-12-21.** Choose Alt+F8, End, Enter on
the [Utf-8 fixture](evidence/binary-table-editing.md#utf-8-byte-cells).
HIEW showed `A?.Bé.C...D....é` in the first sixteen character cells.
Keep `AЖ.Bé.C€..D?...é` in hiewbie. A valid scalar that fits one cell
appears at its lead byte. Use `?` for a valid scalar that cannot stand
alone in one cell. Dots preserve continuation and malformed byte positions.
The final accent uses both rows. Its continuation occupies the first cell
of row two in both editors. See
`h25_utf8_glyphs_keep_a_cell_for_each_byte_of_the_paired_input` and
`h25_utf8_cross_row_edit_updates_the_lead_cell_and_cancels_without_shifting_bytes`.

### H25-03

**Approved by the owner on 2026-12-21.** In Unicode OEM/Even the unpaired
last byte `46` at 14h displays as `0046` in both editors. Press F3,
`5`, `A`, F9. HIEW saves `46 5A` at the end and grows from 21 to 22 bytes.
Hiewbie overwrites the existing byte with `5A` and stays at 21 bytes.
Keep the two leading zeros for display only. They supply neither a
selection target nor an implicit write. Explicit input at EOF keeps its
ordinary append semantics. See `h25_partial_word_pads_only_the_missing_high_byte`
and `h25_word_padding_follows_the_alignment_and_stops_at_eof`.
End selects the existing byte of a partial word. Tab and `X` there replace
that byte alone. A separate `Y` in the next blank character cell appends
`00 59 00`. Backspace retracts [the entire addition](evidence/binary-table-editing.md#unicode-oem-character-input),
including the alignment zero.

### H03-01

**Approved by the owner on 2026-12-21.** With `ABCD` open, use F3,
Alt+F8, Down, Enter to select the generated XLT. The
[controlled Windows comparison](evidence/binary-table-editing.md#xlt-selection-in-editmode)
confirmed that the list stayed open in HIEW. The result also held with
ConPTY input, HIEW's own macro playback, and a mouse double-click.
Choosing the same table before F3 worked in both editors.

In hiewbie, close the list and show `xyCD` immediately. Preserve the active
edit. Tab and `q` stage `BBCD` and F9 writes those four bytes. HIEW kept
`ABCD` on this path. Esc in hiewbie's chooser leaves the prior map active.
Esc in the editor discards the byte change. See
`h03_selecting_xlt_during_edit_returns_to_the_active_transaction` and
`h03_edit_chooser_cancel_keeps_the_map_and_confirm_changes_only_future_input`.

## H07 Search continuation

The [Windows x64 comparison](evidence/search-cross-mode.md) uses registered
8.63 with injected console keys. SEARCH-002 uses the accepted query in
[the editor](../crates/hiewbie-core/src/command.rs). The
[native regressions](../crates/hiewbie/src/terminal/tests.rs) from
[#812](https://github.com/stokaro/hiewbie/pull/812) cover repeat and cancel.
H07-01 and H07-02 apply only to canceling the F7 prompt. H07-03 through
H07-05 record separate, preexisting requirements of
[SEARCH-002](compatibility.md#7-search-annotations-and-advanced-parity).
Their [native regressions](../crates/hiewbie/src/terminal/search_scope_tests.rs)
check the title offset, hit and unchanged document revision.

### H07-01

**Superseded by [FK-42](#fk-42) on 2026-12-18 by the owner's decision.** Hiewbie
repeats in the canceled direction, as HIEW does. It was
**accepted by the owner on 2026-12-16** in [#671](https://github.com/stokaro/hiewbie/issues/671).
At a backward hit at 1Ch in the [marked MOV case](evidence/search-cross-mode.md),
press F7, F2, Esc, Shift+F7. The original applies the canceled direction
change and advances to 2Ch. Hiewbie retains the accepted backward direction
under SEARCH-002 and returns to 0Ch. This lets Esc discard the entire
draft. In the [earlier replay](evidence/hiew-8.63-windows-search-origin.json)
at 12h this means 0Eh in hiewbie and 13h in HIEW.

### H07-02

**Accepted by the owner on 2026-12-16** in [#671](https://github.com/stokaro/hiewbie/issues/671).
At the 1Ch Text hit, F7 and Esc show the first visible row at 00h in the
original and the selected hit at 1Ch in hiewbie. The first visible line and
next hit at 2Ch agree. The [Unicode OEM case](evidence/search-cross-mode.md)
also distinguishes the selected offset from the line origin. Keep the
match address visible so the title identifies the byte used for repeat.

### H07-03

**Approved by the owner on 2026-12-21.** Keep the [#50](https://github.com/stokaro/hiewbie/issues/50)
block bounds for forward repeat after Ctrl+Home or Ctrl+End.
Mark 03h through 06h in
`A--A--A--A---ABABA`, find `41` forward in Block and repeat to 06h.
Press Ctrl+Home or Ctrl+End and Shift+F7. In the
[registered replay](reference/hiew-8.63.md#registered-windows-search-replay)
HIEW found 00h while still showing Block. Hiewbie finds 03h, the first
match inside the captured bounds. Backward repeat finds 06h in both.
The regression is `forward_repeat_after_either_file_edge_keeps_the_block`.

### H07-04

**Declined by the owner on 2026-12-21.** Follow HIEW when replacing a
mark. Find `41 ?? 41` in FFFEh through 10022h. After the hit at FFFEh,
mark 1FFFFh through 20002h and press Shift+F7. The
[registered replay](evidence/hiew-8.63-windows-search-spans.json)
found 1FFFFh. Hiewbie previously found 10020h in the old range.
The [new regression](../crates/hiewbie/src/terminal/search_scope_tests.rs)
`replacing_the_mark_restarts_the_masked_search_inside_the_new_block`
requires 1FFFFh, then a miss at 20002h. Clearing a mark without finishing a
replacement still preserves the captured bounds.

### H07-05

**Declined by the owner on 2026-12-21.** Follow HIEW when Esc interrupts
a running byte search. Accept a forward `41` hit at 00h, go to the
last byte of the [256 MiB input](evidence/hiew-8.63-windows-search-spans.json)
and start `5A ?? 5A` backward. Stop it with Esc, dismiss the notice and
press Shift+F7. Hiewbie used to find 03h by repeating the previous
forward search. Both now retry the interrupted request backward and miss
at 00h. See `cancel_during_backward_scan_repeats_the_interrupted_mask_from_its_origin`.
Esc in the prompt still follows [FK-42](#fk-42) and [FK-54](#fk-54).
The decision leaves instruction and Other searches unchanged.

### H07-06

**Approved by the owner on 2026-12-21.** In Text, find `Q` in the
[generated input](evidence/binary-table-editing.md#text-search-across-a-table-change)
`21 80 2D 81`, then use F8 to change Map Q to Map Z. Both editors
show `!Z-z`. HIEW shows 00h at the start of the displayed data. Keep
the selected hit at 01h in hiewbie so that the title still identifies
the byte that matched. The [native regression](../crates/hiewbie/src/terminal/binary_table_tests.rs)
`h07_switching_xlt_preserves_the_hit_and_original_case_map_until_a_new_search`
checks both the title and the physical hit.

### H07-07

**Approved by the owner on 2026-12-21.** After [H07-06](#h07-06), press
Shift+F7. If both maps fold `80` and `81` to the same value, both editors
find 03h. If only Map Q folds them, HIEW reports a miss at 03h.
Keep the [#50](https://github.com/stokaro/hiewbie/issues/50) rule in
hiewbie. Repeat uses the original bytes and case map and finds 03h.
A fresh query uses the new map. The
[controlled replay](evidence/binary-table-editing.md#text-search-across-a-table-change)
and `h07_switching_xlt_preserves_the_hit_and_original_case_map_until_a_new_search`
distinguish a hit from a miss with the same title offset.

## H19 Instruction masks

### H19-01

**Approved by the owner on 2026-12-21.** Start in x86-16 Decode at
08h in the [return fixture](../tests/fixtures/h19-instruction-masks.json).
Press F7, F2, F7, type `*ret*`, press Enter and then Shift+F7. Both
editors show `Backward` before submission. [HIEW 8.63](reference/hiew-8.63.md#decode-mask-input)
finds 09h and 0Dh, the same hits as in the forward control. Hiewbie
keeps the displayed direction and finds 07h and 03h. This lets users
search earlier instructions as required by [#79](https://github.com/stokaro/hiewbie/issues/79).
The decision covers only backward Decode masks, including repeat.
The [native regression](../crates/hiewbie/src/terminal/tests.rs)
`h19_decode_masks_keep_the_displayed_direction_on_enter_and_repeat`
checks both directions and each match length. The
[terminal replays](evidence/code-assembly-search-acceptance.md#decode-instruction-masks)
check the physical offsets and unchanged source.

## H01 Search and Goto keys

The [paired screen comparison](evidence/hiew-8.63-windows-screen-differences.json)
for [#667](https://github.com/stokaro/hiewbie/issues/667) uses registered 8.63
in a Windows console at 80×25 and 100×35 against candidate `edad774c`. The
paired views were shown privately. These decisions add bindings to slots that
HIEW leaves blank; other Search and Goto keys keep the HIEW bindings.

### H01-01

**Approved by the owner on 2026-12-17.** Press F7 in Hex and move to the
ASCII field. HIEW leaves slot 3 of the footer blank and ignores F3. Hiewbie
labels it `Case` and F3 switches case-sensitive matching for the text query.
This makes the case policy visible and reachable without leaving the dialog.
Approval covers the caption and the binding in the ASCII field. The regression
is [`text_search_uses_the_selected_dos_encoding_and_retains_its_case_policy`](../crates/hiewbie/src/terminal/tests.rs).

**In Help**, Search and Goto: F3 in Search switches between exact and any case of
letters. *Why:* HIEW has no key for it in this window.

### H01-02

**Approved by the owner on 2026-12-17.** In the same Search dialog, HIEW
leaves slot 10 blank. Hiewbie labels it `Files` and F10 opens the file-set
search over several files. Approval covers the caption and the binding in
Search. The regression is
[`search_help_and_footer_share_the_active_function_bindings`](../crates/hiewbie/src/terminal/tests.rs).

**In Help**, Search and Goto: F10 in Search looks through several files. *Why:* HIEW
searches one file at a time.

### H01-03

**Approved by the owner on 2026-12-17.** Press F5 in Hex and then F1. HIEW
ignores F1 in Goto and keeps the caret at the first field cell. Hiewbie opens
Help, as in its other dialogs, and Esc returns to Goto with the caret in the
same cell. Approval covers F1 Help from Goto. The regression is
[`caret_returns_to_its_cell_after_help_in_edit_search_and_goto`](../crates/hiewbie/src/terminal/tests.rs).

### H01-04

**Approved by the owner on 2026-12-24.** For
[#1172](https://github.com/stokaro/hiewbie/issues/1172), open a file of 10007
bytes in Hex, press Ctrl+F5 and enter `1000`, then press F5 and enter `50%`.
HIEW 8.63 takes half of the file length, 138Bh, as a displayed address and goes
to file offset 38Bh. With the same Base it answers `20%` with `Jump out of
file`. Hiewbie goes to file offset 138Bh, the middle of the file, so a
percentage means the same with and without a Base. `+10%` and `-10%` count from
the cursor in both. The regression is
[`a_goto_percentage_is_a_share_of_the_file_with_a_base`](../crates/hiewbie-core/src/tests.rs).

**In Help**, Search and Goto: 50% in Goto is the middle of the file, also with a Base.
HIEW takes the result as an address with the Base. *Why:* A percentage means the same
place every time.

### H01-05

**Approved by the owner on 2026-12-25**. For
[#1255](https://github.com/stokaro/hiewbie/issues/1255) the owner asked on 2026-12-24 for navigation by every name of an address. Press F5
in a DLL with the export `Zeta` and type its name. The field of HIEW 8.63 takes
only the characters of an address, so it shows `ea` and Enter goes to EAh.
Hiewbie goes to the address of the name. An address wins over a name, so `Add`
is offset ADDh and `"Add"` in double quotes is the name. A name of the user
comes first, then one of an extension, an export, another symbol and an import.
A stale name is not an address, so the window says
`The name is stale: the file has changed`. In Decode the named
instruction is the first row with every decoder, as after Enter in Names
([#1283](https://github.com/stokaro/hiewbie/issues/1283)); an address stays in
the middle of the screen, as in HIEW. The approval covers the use of F5 and of the
quotes. The regressions are
[`goto_finds_every_name_of_an_address_and_names_of_the_user_first`](../crates/hiewbie/src/terminal/file_text_tests.rs)
and
[`goto_by_name_starts_decode_at_the_named_instruction`](../crates/hiewbie/src/terminal/file_text_tests.rs).

### H01-06

**Approved by the owner on 2026-12-25** for
[#1271](https://github.com/stokaro/hiewbie/issues/1271) and
[#1540](https://github.com/stokaro/hiewbie/issues/1540). Press F5 in a PE file and
enter `.FFFF0000`. HIEW 8.63 answers with its red window `Offset is out of file`,
and the next key closes the window and the field (recorded at 80×25). Hiewbie shows
the same window with a second line that says why, for example `address has no file-backed mapping`. An offset outside
the file has only HIEW's line, `Jump out of file`. HIEW's field drops the letters of
a name and the colons of an address in an ordinary file, so it has no answer to
them. Hiewbie uses the window for these too, with `The file has no such name` and
`This is not an address`. A key closes only the window: the field stays open with
the typed value, so it can be corrected, and Esc leaves it. The regressions are
`goto_answers_an_address_outside_the_file_like_hiew` and
`goto_keeps_a_wrong_entry_for_a_correction` in the
[Goto tests](../crates/hiewbie/src/terminal/goto_alert_tests.rs).

### H01-07

**Approved by the owner on 2026-12-27** for [#260](https://github.com/stokaro/hiewbie/issues/260). Press F1, `/` and
type `export block`. HIEW 8.63 has no list of commands: its F1 window shows the keys of
the current view only. Hiewbie has had this window since
[#171](https://github.com/stokaro/hiewbie/pull/171), and it found parts of the command IDs
and of the descriptions. Now each command has a name and other words for its task. A row
shows the name, the function key of the view and the ID, the rows below the list show
the description of the selected command, its lower border says why the command does not
work now, and F2 `Steps` shows an example. The windows and keys of HIEW do not change.
[`command_index_finds_a_task_and_shows_its_steps`](../crates/hiewbie/src/terminal/tests.rs)
checks the window at 80×25, and
[`a_task_finds_its_command_first`](../crates/hiewbie-core/src/command/task_search.rs)
the answers to 29 tasks.

The owner added that other words for the same task must find the command. `save selection`,
`dump block`, `export block` and `write range` all find `block.export`, because words such as
save and export count as one word in a search. A command that has the word itself comes first
([`other_words_for_a_task_find_the_same_command`](../crates/hiewbie-core/src/command/task_search.rs),
[#1633](https://github.com/stokaro/hiewbie/issues/1633)).

### H01-08

**Approved by the owner on 2026-12-27** for [#653](https://github.com/stokaro/hiewbie/issues/653). HIEW 8.67
[added Alt+B](https://eugenys.blogspot.com/2019/02/867.html) to switch its beeper. The
announcement does not say which events beep, whether the sound is on at the start or
whether HIEW keeps the choice. HIEW 8.63 has no such key. Hiewbie starts silent, Alt+B
switches the sound for the session, and the row above the footer says `Sound on` or
`Sound off`. While the sound is on, the bell of the terminal rings once when a red window
opens. The profile field [`alert_sound`](settings.md) keeps the choice. The `Beep` key of
a HIEW 8.63 INI file is still reported and not applied. The regressions are in the
[sound tests](../crates/hiewbie/src/terminal/alert_sound_tests.rs).

### H01-09

**Approved by the owner on 2027-01-01** for [#1786](https://github.com/stokaro/hiewbie/issues/1786). In Hex, press F7 and
type `Hello`. HIEW 8.63 takes the text as single bytes, shows `Even` in the title and a
gray `Even` in slot 6, and F6 does nothing. Text in UTF-16 is then not found, although
the character column shows `H e l l o`. In Hex and Decode hiewbie uses F6 for the encoding of typed text:
`Utf16`, `Utf16B` and `Utf8` name the next one. The title has `UTF8`, `U16L` or `U16B` in the
place of `Even`, which says nothing about UTF-8. The Hex field shows the bytes, and a search looks at even and
odd offsets. The first search starts with UTF-8, so the keys of HIEW give the same result as before.
The owner also asked for the name `Text:` in Search and Ctrl+F3, in every view, where HIEW has
`ASCII:`: the field takes other encodings too. `Unic:` stays as in HIEW.
[Hiewix 1.30](https://eugenys.blogspot.com/2026/12/hiewix-130.html) announces a search
for Unicode in Hex without a screen or a key. The regressions are
[`hex_and_decode_search_typed_text_as_utf16_at_any_offset`](../crates/hiewbie/src/terminal/tests.rs)
and
[`f6_offers_text_encodings_in_hex_only_while_text_can_be_typed`](../crates/hiewbie/src/terminal/tests.rs).

**In Help**, Search and Goto: F6 in Search finds UTF-16 text from Hex and Decode. HIEW finds
it only in Text. *Why:* Strings of Windows programs are in UTF-16.

### H01-10

**Approved by the owner on 2027-01-01** for [#1787](https://github.com/stokaro/hiewbie/issues/1787). In Text with UTF-16, press F7
and F6 twice. In HIEW 8.63 F6 switches between `Even` and `Odd`, and a search finds text
at one of them only. Hiewbie has a third state, `Both`, which stops at the nearest match of
either alignment. A search still starts with the alignment of the view. Hiewix 1.30
announces a search at even and odd addresses at once. The regression is
[`text_utf16_search_can_look_at_even_and_odd_offsets_at_once`](../crates/hiewbie/src/terminal/tests.rs).

**In Help**, Search and Goto: F6 in Search of UTF-16 Text has a third choice, Both, for even
and odd offsets. *Why:* HIEW finds a text at one of them only.

### H01-11

**Approved by the owner on 2027-01-01** for [#1788](https://github.com/stokaro/hiewbie/issues/1788). In Hex, press F7 and type
a pattern. HIEW 8.63 has no key that counts its matches. Slot 11 of a wide footer is blank, and Enter
ignores an empty replacement in Ctrl+F3, which earlier versions
[used as a counter](https://eugenys.blogspot.com/2013/02/blog-post.html). In hiewbie F11 `Count`
counts in the File or Block area, shows `Total matches: N` in a gray window of the size of HIEW's
`Target not found`, and returns to Search. Ctrl+N does the same. At 80 columns the slot is not visible, and F1
lists the key. [Hiewix 1.30](https://eugenys.blogspot.com/2026/12/hiewix-130.html) announces a counter on F7, F6.
The owner decided to keep F6 for the alignment and the encoding. The cursor and the place where Shift+F7
goes on do not change. The regressions are
[`f11_in_search_counts_the_area_and_returns_to_the_same_window`](../crates/hiewbie/src/terminal/tests.rs)
and [`a_stopped_count_says_how_far_it_came`](../crates/hiewbie/src/terminal/tests.rs).

**In Help**, Search and Goto: F11 or Ctrl+N in Search counts the matches. HIEW has no
counter. *Why:* You see how often a pattern occurs and keep your place.

## FK function-key sweep

The [function-key sweep](evidence/hiew-8.63-windows-function-key-sweep.json)
for [#907](https://github.com/stokaro/hiewbie/issues/907) presses each of the
48 function-key chords in eleven states. It compares registered HIEW 8.63 with
hiewbie in a Windows console at 80×25 and 100×35. The generated file has 32
text lines. Window positions are zero-based row, column, width and height of
the double frame at 80×25. [#913](https://github.com/stokaro/hiewbie/pull/913)
fixed the footer labels, the Search title, Shift+F7 without a query, Global on
a raw file, the cleared shadows and the `jc` mnemonic. Each entry below was
decided by the owner on 2026-12-18. Each entry that follows HIEW names its
regression; [#920](https://github.com/stokaro/hiewbie/issues/920) tracked them
until each had one.

### FK-01

**Approved by the owner on 2026-12-18.** In Text, Hex or Decode, in view or edit, press a chord that has no
binding or whose command does not apply, such as Ctrl+F1 in Text or Shift+F5
without a block. HIEW changes nothing. Hiewbie writes the reason on the row
above the footer, for example that a block must be marked first. The sweep
found 111 such chords at each size. The notice explains the refusal but adds a
message the HIEW user does not expect.

**In Help**, Hex: A key that does nothing says why on the row above the key bar. HIEW
stays silent. *Why:* You learn what is missing, for example a marked block.

### FK-02

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk_02_held_layers_leave_commands_that_never_apply_blank`](../crates/hiewbie/src/terminal/function_key_footer_tests.rs)). Hold Ctrl in Text or Hex, or Ctrl or Alt in edit. HIEW leaves a
slot blank when its command does not apply there: OpSize, GetBlk and Base in
Text, OpSize in Hex, ReRead and Base in edit, and ReLoad and Leave in Decode
edit. Hiewbie draws these labels in the unavailable color, and Leave also in
Hex edit. The user sees where each command lives but reads more labels than
in HIEW.

### FK-03

**Approved by the owner on 2026-12-18.** Hex Shift+F1 is already blank as in HIEW since [#905](https://github.com/stokaro/hiewbie/pull/905); the approval keeps `Profil` in Text. In Text or Hex, hold Shift or press Shift+F1. HIEW leaves the slot
blank and nothing happens. Hiewbie labels it `Profil` and opens the
full-screen decoder and raw addressing panel (2,2 76×21). The profile choice
is reachable from every view at the cost of a binding HIEW does not have.

### FK-04

**Declined by the owner on 2026-12-18** as [SHIFT-02](#shift-02): [#905](https://github.com/stokaro/hiewbie/pull/905) made Shift+F1 in Decode switch between x86 and ARM as HIEW does. The text below describes the state before that change. In Decode, press Shift+F1. HIEW labels it `DisAsm` and redraws
Decode with the next disassembler at once. Hiewbie labels it `Profil` and opens
the profile panel, where the user picks the decoder. The HIEW cycle takes one
key; the panel shows every profile and its addressing.

### FK-05

**Approved by the owner on 2026-12-18.** In Text, press Ctrl+F8. HIEW leaves the slot blank. Hiewbie labels
it `Encode` and opens the encoding chooser (10,29 22×6). This adds a direct
route to the Text encoding.

### FK-06

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk_06_fk_08_file_commands_are_unavailable_without_another_file`](../crates/hiewbie/src/terminal/function_key_availability_tests.rs)). With one file on the command line, press Ctrl+F9 in a view. HIEW
grays `FilArg` and nothing happens. Hiewbie draws it available and opens a
one-entry argument list (3,32 16×19). The list can reopen the file with
startup options; with one argument HIEW offers nothing.

### FK-07

**Declined by the owner on 2026-12-18.** Hiewbie now opens the prompt without a configured state file ([`fk_07_savsta_asks_for_a_state_file_name`](../crates/hiewbie/src/terminal/function_key_availability_tests.rs)); [SAV-01](#sav-01) records the prompt with a configured state file. In a view without a configured state file, press Ctrl+F10. HIEW
opens a one-line prompt for the state file name (11,7 66×3) with F9 Files.
Hiewbie grays `SavSta` and says to use `--state` or `remember_position`.
Saving the state to a path chosen in the editor is not available in hiewbie.

### FK-08

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk_06_fk_08_file_commands_are_unavailable_without_another_file`](../crates/hiewbie/src/terminal/function_key_availability_tests.rs), [`file_choices_follow_the_command_line_and_the_visits`](../crates/hiewbie/src/terminal/file_history/tests.rs)). With one file open, hold Alt in a view. HIEW grays `Leave`, and
at 100 columns also `PrvFil` and `NxtFil` on the Ctrl layer. Hiewbie draws
them available, and Alt+F10, Ctrl+F11 and Ctrl+F12 do nothing because there is
no other file. The availability does not match the result.

### FK-09

**Declined by the owner on 2026-12-18.** Without a block hiewbie now grays `GetBlk` as HIEW does ([`fk_09_getblk_needs_a_marked_block`](../crates/hiewbie/src/terminal/function_key_availability_tests.rs)); [BLK-01](#blk-01) records the Read block window. In Hex or Decode view without a block, press Ctrl+F2. HIEW grays
`GetBlk` and nothing happens. Hiewbie opens Read block (7,7 66×10) and reads a
file at the cursor without a block. With a completed block both open Read
block, HIEW at 9,7 66×7 and hiewbie at 7,7 66×10. In edit, HIEW leaves the
slot blank; hiewbie labels `GetBlk` as available and refuses with a notice.

### FK-10

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW: Ctrl+F3
in a view opens the Search window with a replacement part (8,5 70×9 at 80×25,
13,15 70×9 at 100×35). It has the Search title and footer, ASCII and Hex search
fields, a `Replace` separator and ASCII and Hex replacement fields. Enter
moves from the search fields to the replacement fields. The second Enter
starts the run that asks at each match ([FK-52](#fk-52)). Replacement in
several files stays in Search: F7, F10 Files and F9 in the results. The
regression is
[`fk_10_ctrl_f3_opens_the_hiew_replace_window_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/replace_window_tests.rs).

### FK-11

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk_11_alt_f12_shows_addnam_unavailable`](../crates/hiewbie/src/terminal/function_key_availability_tests.rs)). In Hex or Decode view, press Alt+F12. HIEW does nothing; at 100
columns it shows `AddNam` in the unavailable color. Hiewbie draws `AddNam`
available and opens the name prompt (11,7 66×3). This adds a second route to
the name prompt.

### FK-12

**Declined by the owner on 2026-12-18.** Hiewbie follows HIEW since [#905](https://github.com/stokaro/hiewbie/pull/905) ([`fk_12_shift_f12_names_a_decode_row`](../crates/hiewbie/src/terminal/function_key_availability_tests.rs)). In Decode view, press Shift+F12. HIEW opens the name prompt for
the current offset (11,7 66×3) and labels the slot `AddNam` at 100 columns.
Hiewbie leaves the slot blank and reports that the binding is not
implemented; Alt+F12 opens the prompt there. A HIEW user cannot name a Decode
row with the HIEW key.

### FK-13

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk13_name_prompt_uses_hiews_title_field_and_footer_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/fk_prompt_tests.rs)). In Hex, press Shift+F12. Both open a one-line prompt at
11,7 66×3. HIEW titles it with the offset, shades the input field and leaves
the footer blank. Hiewbie titled it with column names, listed Enter, F1 and Esc
in the lower frame and offered F1 Help and F2 Domain on the footer.
Neither the name prompt nor the comment prompt has function keys, and a new name or
comment uses the file offset domain.

### FK-14

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk14_insert_count_uses_hiews_one_line_prompt_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/fk_prompt_tests.rs)). In Hex or Decode view, press Shift+F3. HIEW opens a one-line
untitled count prompt (11,17 46×3) with a blank footer. Hiewbie opened a titled
Insert window (10,9 62×5) with F1 Help.
The count starts at 1 as in HIEW. The optional fill byte after the count
remains; Help is gone.

### FK-15

**Approved by the owner on 2026-12-18.** This is the same decision as [SHIFT-01](#shift-01). In Hex or Decode edit, hold Shift or press Shift+F3. HIEW leaves
the whole Shift layer blank and nothing happens. Hiewbie labels slot 3
`Insert` and opens Insert. Hiewbie allows a structural insert while an
overwrite edit is pending.

### FK-16

**Declined by the owner on 2026-12-18.** In Hex at offset 0 of a file without references, press F6. HIEW
switches to Decode, scans to the end and shows the last instructions. Hiewbie
stays in Hex and shows that no target was found (11,18 44×3). The HIEW user
loses the Hex position; the hiewbie user keeps it.
A remeasurement for [#920](https://github.com/stokaro/hiewbie/issues/920)
found that HIEW returns to the Hex position after the message, so hiewbie
needed no change; [REF-01](#ref-01) records the remaining difference, which
the owner approved. F6 in Hex view without a hit opens the reference notice
and keeps the mode and offset
([`every_contract_binding_acts_in_its_context`](../crates/hiewbie/src/terminal/contract_binding_tests.rs),
[contract binding results](reference/native-contract-bindings.md)).

### FK-17

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk_17_nextrf_reports_no_target_before_a_reference_search`](../crates/hiewbie/src/terminal/function_key_availability_tests.rs)). In Decode before any reference search, press Ctrl+F6. HIEW keeps
`NextRf` available and shows a message window (11,18 44×3). Hiewbie grays the
label and writes a notice to use F6 first.

### FK-18

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk_18_ordldr_steps_through_its_states_on_any_file`](../crates/hiewbie/src/terminal/function_key_availability_tests.rs)). In Decode on a file that is not NE, hold Alt. HIEW draws `OrdLdr`
available, and Alt+F5 has no visible effect. Hiewbie grays it and explains
that it needs a mapped NE image.

### FK-19

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk_19_raw_mz_window_matches_hiew_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/structure_tests.rs), [`fk_19_raw_mz_edit_opens_hiews_dos_list_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/pe_edit_tests.rs), [#959](https://github.com/stokaro/hiewbie/issues/959)). On a file with no executable header, press F8 in any view. HIEW
opens its header window at 5,18 44×16 with GoOvr, Edit, Image, Entry, NewExe,
NewHdr and GoHdr. Hiewbie opened a full-screen Executable headers window
(2,2 76×21) whose footer was a line of key hints instead of function slots.

HIEW reads the first 40h bytes as an MZ header whether or not they hold the
signature, and bytes past the end of a shorter file as zero. It draws NewExe
and NewHdr gray, also when 3Ch points into the file, and F3 Edit opens its
15-row field list from `00000000: Signature` to `0000003C: NewExe offset`
([measurements](evidence/hiew-8.63-windows-raw-mz-window.json)). Hiewbie
draws the same window, footer and field list, and adds the row `Decoder` below
the header ([DEC-02](#dec-02)). As the owner decided on
2026-12-18, GoOvr, Image and Entry are gray with a message when the target
lies past the end of the file, as in [H21-18](#h21-18); HIEW moves to the
end of the file instead. F3 opens the DOS header list of
[H21-20](#h21-20) at offset 0, and F9 there stages the words as H21-20
records. Both programs show the fields past the end of a short file as zero;
hiewbie refuses to edit them, so an edit never extends the file. HIEW's
response to such an edit was not captured. The Executable
headers window remains for recognized formats only: on a file without one,
F8 no longer leads to its empty regions, imports, exports, symbols,
structures, slices and file ranges pages.

### FK-20

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk_20_decode_edit_hides_the_branch_arrows`](../crates/hiewbie/src/terminal/decode_navigation_tests.rs)). In Decode, press F3. HIEW removes the branch arrows such as
`--↓1` from the rows while editing and restores them after F9. Hiewbie keeps
them in edit.

### FK-21

**Declined by the owner on 2026-12-18.** Hiewbie now opens the bit editors in Decode edit ([`fk_21_decode_edit_opens_the_bit_editors`](../crates/hiewbie/src/terminal/function_key_availability_tests.rs)); [FK-22](#fk-22) covers the panel. In Decode edit, press F4, F5 or F6. HIEW opens the bit panel for
a byte, word or dword (11,15 50×3). Hiewbie grays the slots and says the
integer editors are available in Hex edit.

### FK-22

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk22_bit_panels_use_hiews_one_line_window_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/fk_integer_tests.rs)). In Hex edit, press F4, F5 or F6. HIEW opens a one-line untitled
bit panel (11,15 50×3) with the bits on the gray panel, then `▌` and the value
in hex. Hiewbie opened a titled panel (9,15 50×6), for example Byte bits, with
a width, byte order and bit number line. The footers match.

### FK-23

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk23_value_fields_use_hiews_one_line_window_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/fk_integer_tests.rs)). In Hex edit, press Alt+F3 or Alt+F4. HIEW opens a one-line
untitled value field (11,32 15×3 or 11,27 26×3) with a blank footer. Hiewbie
opened a titled Dword or Qword value panel (9,15 50×6) with F1 Help and F9
Update. The value field no longer has Help or F9; Enter and Ctrl+S still apply
it, and an invalid value is reported above the function bar.

### FK-24

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`crypt_window_matches_hiew_geometry`](../crates/hiewbie/src/terminal/tests.rs)). In edit press F7 or Ctrl+F7, or with a block press Alt+F3. HIEW
opens the Crypt window at 3,10 60×19, titled with the unit and direction, and
labels F7 `Exit`. Hiewbie opened a window at 5,4 72×15 titled Crypt, CrySet or
CryBlk and labeled F7 `Prevw` or `Done`. It now draws the HIEW window with the
numbered program, the register column and the instruction field. The offset
and length fields are gone; mark a block for another range. F7 `Exit` keeps the
program; in CryBlk it opens the preview, and Enter there stages the bytes that
HIEW writes at once. F11 `Trace`, the Plus and Minus keys that move the start
line, the Enter check with its `Illegal instruction` alert and Insert follow
HIEW ([`crypt_trace_tests`](../crates/hiewbie/src/terminal/crypt_trace_tests.rs),
[#937](https://github.com/stokaro/hiewbie/issues/937)). Comment and blank lines
and the instruction-number gutter are [CRY-01](#cry-01).

The [browser draft](crypt.md#browser-workflow) uses the same core operations
for F11 Trace, Plus and Minus. A program with no instruction disables the
controls. The arrow and LOOP use the same instruction numbers across blank
lines and comments. The source field keeps text entry while focused. The
browser exposes the keys as buttons for hosts that reserve a shortcut.
The [session tests](../crates/hiewbie-web/src/session/crypt.rs) cover stale
requests, division by zero, cursor and byte preservation, and preview from
the chosen start. The [Chromium replay](../scripts/web_smoke.mjs) checks the
registers and arrow across a LOOP.

### FK-25

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`xor_string_window_matches_hiew_geometry`](../crates/hiewbie/src/terminal/tests.rs)). In edit, press F8 the first time or Ctrl+F8. HIEW opens the XOR
string window at 10,5 70×5 with the caption centered. Hiewbie drew it at
10,4 71×5 with the caption at the left. The F1 slot is now blank as in HIEW;
Ctrl+G still opens Help.

### FK-26

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk26_truncate_asks_hiews_yes_or_no_question_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/fk_prompt_tests.rs)). In edit, press F10. HIEW asks for confirmation in a one-line
untitled window (11,18 44×3) with a blank footer. Hiewbie opened a titled Trunc
window (10,16 48×4) with F1 Help.
Only Y and N answer; Y stages the truncation in the edit transaction.

### FK-27

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk27_delete_block_asks_hiews_yes_or_no_question_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/fk_prompt_tests.rs)). With a completed block, press Shift+F2. HIEW asks a Yes or No
question in a one-line untitled window (11,18 44×3). Hiewbie opened a titled
DelBlk window (10,16 48×4) that staged the deletion on Enter.
Only Y and N answer; Enter no longer stages the deletion.

### FK-28

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk28_print_prompt_uses_hiews_file_name_prompt_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/fk_prompt_tests.rs)). With a completed block, press Shift+F4. HIEW opens a one-line
file name prompt (11,7 66×3) with F9 Files. Hiewbie opened Print Hex block or
Print Decode block (10,7 66×5) with F1 Help.
The name `*` copies the printed block to the clipboard, as the title says.
Help is gone.

### FK-29

**Approved by the owner on 2026-12-18.** Mark a block with the keypad `*`. HIEW shows no message. Hiewbie
writes marking hints on the row above the footer while marking and after the
block is complete.

**In Help**, Hex: Marking a block shows its next step on the row above the key bar.
*Why:* HIEW gives no sign that the marking goes on.

### FK-30

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW
([`fk_30_held_ctrl_and_alt_show_hiew_files_layers_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/file_picker/tests.rs),
[`fk_30_store_recall_and_home_open_directories_at_the_first_row`](../crates/hiewbie/src/terminal/file_picker/tests.rs),
[`fk_30_sta_keeps_mode_and_offset_for_files_and_arguments_but_not_history`](../crates/hiewbie/src/terminal/file_history/tests.rs)).
In Files, hold Ctrl or Alt. HIEW shows the Ctrl layer (`Store`, `recal0` to
`recal3`, `StaOn`, `Home`) and the Alt layer (`Drive`, `Device`, `ReRead`,
`SizeKb`); Shift shows an empty bar. The proposal kept the plain footer and
listed the slots in Help. A recall slot is gray until its Store. A recall and
Ctrl+F10 `Home` open the directory at its first row; `Home` is the working
directory at start-up. Ctrl+F9 changes the label to `StaOff`. While it is on,
a file opened from Files or with Ctrl+F11 and Ctrl+F12 starts in the mode, at
the offset and with the top row of the file it replaces, or at offset 0 in
that mode when the offset is past its end. History keeps each file's own
place. Unix and macOS have no drive letters, so `Drive` lists `/` and the
mounted filesystems from the mount table without opening a device.
The 5bf9f907 rerun of the sweep found that HIEW also shows the Ctrl layer
while Ctrl+Shift is held and the Alt layer for Alt+Shift, and runs that
layer's keys: Alt+Shift+F6 switches `SizeKb`. Hiewbie now does the same
([`held_pairs_show_and_run_the_ctrl_and_alt_files_layers_like_hiew`](../crates/hiewbie/src/terminal/file_picker/tests.rs)).

### FK-31

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW
([`fk_31_alt_f6_shows_sizes_in_hiew_units_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/file_picker/tests.rs),
[`fk_31_sizes_in_units_match_the_measured_hiew_strings`](../crates/hiewbie/src/terminal/file_picker/tests.rs)).
In Files, press Alt+F6. HIEW shows the sizes in K below 1 M and then in M, G
and T, with three digits after the comma cut rather than rounded, such as
`1,468 K`. The label stays `SizeKb` and the next press shows bytes. A size
that does not fit in 32 bits uses units in either setting. The proposal had
no binding and kept bytes. Ctrl+F9 `StaOn` and Ctrl+F10 `Home` are described
in [FK-30](#fk-30).

### FK-32

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW
([`fk_32_alt_f3_lists_devices_in_hiew_window_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/file_picker/tests.rs),
[`fk_32_the_devices_list_moves_its_highlight_and_blanks_held_layers`](../crates/hiewbie/src/terminal/file_picker/tests.rs),
[#959](https://github.com/stokaro/hiewbie/issues/959)). In Files, press
Alt+F3. HIEW lists the drive letters in ` Devices `, an 18×3 frame at 11,31
(16,41 at 100×35) on a 22×5 gray surface, one row per drive with a 14-cell
0Fh highlight from the third column, no caret and a blank bar on every layer.
F1, F2, F10 and letters do nothing; Enter opens the raw volume (`\\.\C:`)
and Esc returns to Files. HIEW leaves out a `subst` letter that the logical
drive mask reports. The proposal opened Open Device (8,6 68×8) for a typed
path. On the owner's decision of 2026-12-18, Unix lists block devices
(macOS `diskN` and `diskNsM`, Linux `/sys/class/block`, FreeBSD `ada`, `da`,
`nvd`, `nda` and `vtbd`) and Enter opens the selected device read-only. The
key that keeps Open Device reachable is FK-32-KEY.

### FK-32-KEY

**Approved by the owner on 2026-12-19:** F3 opens Open Device from the
Devices list, and the bar labels it `3Path`
([`fk_32_alt_f3_lists_devices_in_hiew_window_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/file_picker/tests.rs)).
On 2026-12-18 the owner had approved only that Open Device stays reachable
from the list on its own key. In the list, HIEW's bar is blank on every layer
and F3 does nothing. Hiewbie draws the same window, position, colors and
highlight; only `3Path` differs, and a held modifier blanks the bar as in
HIEW. The declined alternative kept F3 working behind a blank bar. Scope: the
Devices list in Files.

### FK-33

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW
([`fk_33_a_long_directory_caption_shows_its_end_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/file_picker/tests.rs)).
Press F9 in a directory with a long name. Both Files windows are at 3,13
53×19. HIEW fills the caption with the end of the directory name and keeps
one border cell on each side; a name that fits is centered. The proposal
showed only the last 26 characters.

### FK-34

**Approved by the owner on 2026-12-18.** In Files with four files whose times show the same second, press
F5. HIEW lists them in an order that follows neither the names nor the order
in which they were written. Hiewbie keeps them in name order. The cause of
the HIEW order is not known.

### FK-35

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW
([`fk_35_held_ctrl_and_alt_show_hiew_history_layers_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/file_history/tests.rs),
[`fk_35_delall_keeps_only_the_current_file_and_its_mark`](../crates/hiewbie/src/terminal/file_history/tests.rs)).
In History, hold Ctrl or Alt. HIEW shows `MrkAll` and `DelAll` on the Ctrl
layer and `UnMark` on the Alt layer, also when History opens with Ctrl still
held. `DelAll` is gray with one entry. Ctrl+F5 marks every entry, the current
one included. Ctrl+F8 asks nothing, deletes every entry except the current
file and keeps its mark. The proposal kept the plain footer and unmarked the
current file.
The 5bf9f907 rerun of the sweep found that HIEW also shows the Ctrl layer
while Ctrl+Shift is held and the Alt layer for Alt+Shift. Hiewbie now does
the same ([`held_pairs_and_the_panel_follow_hiew_in_history`](../crates/hiewbie/src/terminal/file_history/tests.rs)).

### FK-36

**Approved by the owner on 2026-12-18.** Ctrl+Enter still opens the alternate path as in HIEW. In History, press F4. HIEW leaves the slot blank. Hiewbie labels
it `AltPth` and opens the alternate path prompt (11,7 66×3). HIEW reaches the
same field with Ctrl+Enter.

### FK-37

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk_37_held_modifiers_blank_the_search_and_goto_footers`](../crates/hiewbie/src/terminal/function_key_footer_tests.rs)). Hold Shift, Ctrl or Alt in Search or Goto. HIEW shows a footer
with every slot blank. Hiewbie keeps the plain footer. Modified function keys
do nothing in either editor.
The 5bf9f907 rerun of the sweep found that HIEW draws slot 1 of the Ctrl
layer in Search, also with Shift held, in the available color. Hiewbie now
does the same
([`search_draws_slot_1_of_the_held_ctrl_layer_available_like_hiew`](../crates/hiewbie/src/terminal/function_key_footer_tests.rs)).

### FK-38

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk38_search_and_edit_help_use_hiews_frames_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/fk_help_tests.rs), [`fk38_files_help_uses_hiews_frame_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/file_picker/tests.rs)). Press F1 in Search, in Hex edit at 100×35 or in Files at
100×35. HIEW opens Help at 4,6 68×17, 8,6 88×20 and 3,6 88×29. Hiewbie opened
it at 3,6 68×19, 3,6 88×29 and 4,6 88×28. The sizes follow the number of Help
rows in each editor. Hiewbie now uses HIEW's frame heights for these topics
and scrolls any further rows inside the frame.

### FK-39

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`names_list_takes_the_hiew_frame_title_rows_and_footer`](../crates/hiewbie/src/terminal/names_list_tests.rs)). In a view, press F12. Both lists are at the same position. HIEW
offers Coment, Local, Global, Names, Shift, Clear, Filter and Load. Hiewbie
titled the window Names and comments and offered Save, Bkmark, Recon and Edit.
It now draws the [measured list](reference/hiew-8.63.md#h22-names-list): `+;`
in the top border, HIEW's rows and typed-letter search, and its footer and
keys with the same availability. Save moved to Ctrl+F10 and the Leave prompt;
Edit to Enter followed by Shift+F12 or `;`. Bkmark, Recon and Reattach moved
to the Ctrl layer, approved as H22-11 and H22-12. Delete keeps H22-01.
F10 to Shift+F12 open HIEW's path prompt and follow HIEW's Load, Store,
Import and Export ([#942](https://github.com/stokaro/hiewbie/issues/942),
[`names_file_prompt_takes_the_hiew_cells_at_both_screen_sizes`](../crates/hiewbie/src/terminal/names_file_tests.rs));
H22-13 to H22-18 record the approved differences.

### FK-40

**Approved by the owner on 2026-12-18.** In Strings (Alt+F6), hiewbie labels F5 `Goto`. HIEW leaves the
slot blank. See H22-07 for the window inset and caption.

### FK-41

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk_41_goto_draws_twelve_slots_above_80_columns`](../crates/hiewbie/src/terminal/function_key_footer_tests.rs)). Open Goto (F5) in a 100×35 console. HIEW shows twelve blank
eight-cell slots and its shaded end cells. Hiewbie shows `Help` and nine
blank slots spread over the width. [BAR-01](#bar-01) covers the spread; the
number of slots differs only here. Hiewbie now draws twelve slots, and slot 1
keeps `Help` under [H01-03](#h01-03).

### FK-42

FK-42 to FK-51 come from the [#920 paired captures](evidence/hiew-8.63-windows-paired-dialogs.json)
and the repeated sweep, at 80×25 like the entries above.

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`canceled_search_keeps_its_direction_and_area_like_hiew`](../crates/hiewbie/src/terminal/tests.rs)). Open Search, press F2 and F4, then Esc. HIEW keeps the canceled
direction and area in the title, `↑` and `B`, in Hex and Text and also after
an accepted query, and the next Search opens with them. Shift+F7 then
repeats in the canceled direction. Hiewbie showed the accepted `↓` and `F`
again and repeated in the accepted direction. The owner chose HIEW's
behavior for all three, which supersedes [H07-01](#h07-01).

### FK-43

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW
([`search_hex_field_moves_typed_text_to_the_text_field_like_hiew`](../crates/hiewbie/src/terminal/tests.rs)). Open Search in Hex and type `Line 05` while the caret is in the
Hex field. HIEW moves the typed text to the ASCII field, switches the title
to `noCase`, puts the caret at the end of the ASCII text (20,11) and finds
the text on Enter. Hiewbie kept `Li ne 05` in the Hex field and Enter
reported an invalid pattern. Later captures settled the rule: HIEW shows hex
digits and `?` as nibbles and counts every other character, the space
included, without showing it. The third counted character since the field
was last empty moves everything typed since then to the ASCII field. So
`41 4Zq` moves on `q`, `gh` shows nothing and `ghi` moves.

### FK-44

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`search_history_window_uses_the_hiew_frame_with_or_without_patterns`](../crates/hiewbie/src/terminal/tests.rs)). In Search, press Page Down. HIEW clears the inside of the Search
frame and opens a History window inside it (11,8 64×3, or 12,8 64×2 with no
entries) that lists the earlier patterns, hides the caret and blanks the
footer. Hiewbie opened a smaller window over the fields (11,25 30×3) that
prefixed each pattern with its field, `ASCII`, and opened nothing when there
were no patterns. Enter recalls the pattern and returns the caret to the same
cell in both.

### FK-45

**Approved by the owner on 2026-12-18** for `Native` and `Detect` in slots 2
and 7 and for the notice on F4 and F6. **Declined** for `CodePg` and Help:
hiewbie now keeps `CodePg` unavailable on a table from the translation file
and opens Help at 10,6 68×6, as HIEW does
([`table_chooser_keeps_codepg_off_an_xlt_table_and_opens_hiew_help`](../crates/hiewbie/src/terminal/tests.rs)). In Text, press F8. Both open the table chooser with the same
tables from the same translation file, and F9 opens the same byte chart.
HIEW leaves slots 2 and 7 blank; hiewbie labels them `Native` (2,4 72×20,
the native encodings) and `Detect` (8,6 68×8). F4 and F6 are unavailable in
both on `As Is`; HIEW ignores them and hiewbie writes a notice. On a table
from the translation file HIEW keeps `CodePg` unavailable; hiewbie made it
available. F1 opens Help at 10,6 68×6 in HIEW; hiewbie opened it at 9,6 68×8.
The [later width](#wide-03) and [height](#wide-04) decisions leave
this 80-column comparison and the 100-column frame unchanged.

### FK-46

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`fk_46_held_modifiers_blank_the_table_chooser_chart_and_bit_editor`](../crates/hiewbie/src/terminal/function_key_footer_tests.rs)). Hold Shift, Ctrl, Alt or a pair of them in the table chooser,
the byte chart or the bit editor. HIEW blanks every slot of the footer,
including `Help`. Hiewbie keeps the plain footer. [FK-37](#fk-37) records the
same in Search and Goto.

### FK-47

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`held_ctrl_alt_panel_matches_hiew_cells_at_both_sizes`](../crates/hiewbie/src/terminal/license_tests.rs)). Hold Ctrl and Alt in any state of the sweep, including edit,
block, Search, Goto, the table chooser, the byte chart and the bit editor.
HIEW shows a license panel (8,9 62×10) only while both keys are held and
blanks the footer; F2 does nothing, I hides the panel until the next key and
releasing Alt hides it. Hiewbie opened a License dialog (9,21 38×7) in view
and edit but not over another window, and it stayed after the keys were
released. There I opened File information (8,6 68×8) and Esc closed the
dialog.
The panel text is hiewbie's own: name, version, file, MIT license, project
URL and host. A terminal that reports no key releases cannot hold the panel
open, so there F1 then I opens the same panel and the next key closes it;
F2 or I in that panel opens File information, where Enter or Esc returns to
Help. File information keeps its existing keys.
The 5bf9f907 rerun of the sweep found the panel missing over Files and History,
where HIEW draws it at the same place. Hiewbie now draws it there too
([`held_ctrl_and_alt_show_the_information_panel_over_files_like_hiew`](../crates/hiewbie/src/terminal/file_picker/tests.rs),
[`held_pairs_and_the_panel_follow_hiew_in_history`](../crates/hiewbie/src/terminal/file_history/tests.rs)).

### FK-48

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW ([`macro_list_matches_hiew_cells_at_both_sizes`](../crates/hiewbie/src/terminal/macros_tests.rs)). Press Ctrl+Minus. HIEW opens a list of the nine macro slots 0
to 8 (7,10 59×11) with a column header and a row per slot, and a footer:
`Help`, `From 0`, `Delay`, `Rename`, `Unload`, `Store` and `Load`, with
`Loop` and `FailSr` on the Alt layer. Delay, Rename and Load open one-line
prompts (11,23 34×3, 11,22 36×3 and 11,7 66×3), and Alt+F1 and Alt+F2 change
the list. Hiewbie opened a Macros panel (6,7 66×13) driven by letter keys
with a blank footer. F1 opened Help in both (6,6 68×13 in HIEW, 7,6 68×11 in
hiewbie); the other function keys did nothing in hiewbie.
Each slot keeps a portable recording with its name, delay, Loop and FailSr,
and Store and Load use the existing JSON files with an optional `playback`
object; files written before it load with no delay, Loop or FailSr. The
differences inside the list are [MAC-01](#mac-01) to [MAC-04](#mac-04).
The 5bf9f907 rerun of the sweep found three more details, and hiewbie now
follows HIEW in each
([`an_empty_slot_0_offers_loop_and_failsr_like_hiew`](../crates/hiewbie/src/terminal/macros_tests.rs),
[`macro_list_help_uses_hiews_frame`](../crates/hiewbie/src/terminal/macros_tests.rs)). HIEW draws the blank
F3 slot available where Delay is, and hiewbie has `Apply` there since [MAC-12](#mac-12). On slot 0, also while it is empty, the Alt layer
offers `Loop` and `FailSr`, also with Alt+Shift held, and Alt+F1 and Alt+F2
switch them. Help opens in a 68×13 frame (6,6 at 80×25, 11,6 88×13 at
100×35) and scrolls the further rows.

### FK-49

**Approved by the owner on 2026-12-18** for the hints on the row above the
footer. **Declined** for the title: hiewbie now shows `R` as HIEW does
([`fk_49_recording_and_playback_mark_the_title_before_the_arrow`](../crates/hiewbie/src/terminal/function_key_footer_tests.rs)).
Press Ctrl+Period to record a macro. HIEW shows `R` in the
title before the direction arrow and nothing else. Hiewbie shows `RECORD` in
the title and a hint on the row above the footer while recording, and
another hint with the number of recorded commands when recording stops.
While a macro plays, HIEW shows the slot digit in the same cell, and so does
hiewbie now.

### FK-50

**Approved by the owner on 2026-12-18.** Hiewbie keeps deleting one digit
([`search_hex_backspace_deletes_one_digit`](../crates/hiewbie/src/terminal/tests.rs)).
Open Search in Hex and type `123` in the Hex field, then press
Backspace. HIEW deletes the whole byte before the byte that holds the caret,
leaves `30` and moves the caret to the start of the field; after `12` it
empties the field, and in the first byte, after `1`, it changes nothing.
Backspace also lowers HIEW's count of held-back characters from
[FK-43](#fk-43). Hiewbie deletes the digit before the caret: `123` becomes
`12`, `12` becomes `10` and `1` empties the field. Hiewbie's Backspace edits
the digit the user just typed; HIEW's can remove a byte typed earlier.

### FK-51

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW and previews
every byte with the glyphs of the Hex view
([`search_ascii_preview_shows_hex_bytes_as_hex_view_glyphs`](../crates/hiewbie/src/terminal/tests.rs)).
Open Search in Hex and type `1`, `2` or `abcAF` in the Hex
field. HIEW previews every byte in the ASCII field as a console glyph:
`►` for 10h, `↕` for 12h, and `½╩≡` for AB CA F0. Hiewbie showed
`<unavailable>` while any byte was below 20h or above 7Fh, because Search
from Hex view converted the field as UTF-8 text without control characters.
The bytes and the search
result are the same; only the preview differs.

### FK-52

**Approved by the owner on 2026-12-19** as a hybrid; hiewbie now follows HIEW
for the run and keeps its review on F9
([#1001](https://github.com/stokaro/hiewbie/issues/1001)). In Hex, press
Ctrl+F3, type a pattern and Enter, then a replacement and Enter. Both close
the window and ask at each match in a `Replace` window
(11,18 44×3 at 80×25, 16,28 at 100×35) with `(Y)es, (N)o, (A)ll ?`; the window
starts at least two rows below the match, or ends three rows above it when it
would move more than three rows down. Hex and Decode mark only the first byte
of the match. Y replaces the match, N skips it, A replaces the rest, Esc
stops with `Aborted by hacker` and Enter stops quietly; `Total replaces: N`
follows when something was replaced, and `Target not found` ends a run
without a replacement and returns to the view before it. A forward run starts
at the first byte in the view, a backward run at the last one, and the next
search starts after the whole match. A replacement overwrites only its own
length, never past the end of the file, so the file length stays the same.
HIEW 8.63 keeps the replacements in memory and writes them when the run ends;
hiewbie writes them then through its save path, with staging and a recovery
record, outside the edit undo. F9 Review, an empty slot in HIEW's window,
opens hiewbie's review of every match, which replaces whole matches with a
recovery copy. The next Ctrl+F3 shows the replacement of the last run in the
field it was typed in, as in HIEW
([#1010](https://github.com/stokaro/hiewbie/issues/1010)). A run that
replaces more than 1 MiB of bytes, hiewbie's limit for pending edits in
memory, keeps the rest in a private file until the write
([ADR 0017](adr/0017-pending-edit-spill.md)). If the write fails, hiewbie
keeps the run as one Undo step in edit mode, including the bytes on disk.
The [per-document limits](settings.md#pending-edits-on-disk) default to
1 GiB and 65,536 segments. The
[current limitations](adr/0017-pending-edit-spill.md#current-limitations)
still include structural edits before the write, loss on a crash before
save and the lack of partial recovery if both segment copies are damaged.
On the [paired Windows runs](reference/hiew-8.63.md#replacement-write-times),
both editors showed the new file time at the total. Esc from the main view
restored the opening time and F10 kept the write time. The regressions are in
[`native_replacement`](../scripts/pty_smoke.py),
[`replace_run_tests.rs`](../crates/hiewbie/src/terminal/replace_run_tests.rs),
[`replace_spill_tests.rs`](../crates/hiewbie/src/terminal/replace_spill_tests.rs)
and
[`fk52_f9_review_writes_the_reviewed_bytes_and_saves_the_document`](../crates/hiewbie/src/terminal/replace_window_tests.rs).

### FK-53

**Approved by the owner on 2026-12-19.** In Hex, press Ctrl+F3, type `Line 0`,
Enter, `X`, Enter, then Esc at the first question, Esc on `Aborted by hacker`
and Esc in the view. HIEW 8.63 asks `Really quit (Y)es or (N)o ?` in a 44×3
window; hiewbie quits. HIEW asks only while no other key came after the abort:
Enter on `Aborted by hacker`, Down, F7 or N at the question clears it, and a
run that ends without Esc never asks. The replacements are already written by
then, so the question protects nothing that the plain quit would lose. Hiewbie
keeps quitting at that Esc, as everywhere else in the view
([#1010](https://github.com/stokaro/hiewbie/issues/1010),
`fk53_escape_after_an_aborted_run_quits` in
[`replace_run_tests.rs`](../crates/hiewbie/src/terminal/replace_run_tests.rs)).
The difference is limited to the run: after an F7 Search or Shift+F7 repeat
stopped with `Aborted by hacker`, HIEW 8.63 quits at the next Esc in the view
without a question, as hiewbie does
(`fk53_escape_after_an_aborted_search_quits_like_hiew`).

### FK-54

**Declined by the owner on 2026-12-19.** Hiewbie now follows HIEW
([`canceled_search_area_applies_to_the_repeat_like_hiew`](../crates/hiewbie/src/terminal/tests.rs),
[`a_new_search_scope_applies_to_the_repeat`](../crates/hiewbie-core/src/tests.rs)).
In Hex, accept a File Search for `ne 0`, mark a block that ends before the
next match, then press F7, F4 and Esc, and Shift+F7. HIEW 8.63 repeats in the
canceled area: it searches only the block and reports `Target not found`.
With a Block query, F7, F4 to File and Esc, Shift+F7 finds the next match
outside the block. Hiewbie repeated in the area of the accepted query in both
cases. [FK-42](#fk-42) had left the area of the repeat unmeasured.

### FK-55

**Declined by the owner on 2026-12-19.** Hiewbie now follows HIEW
([`search_history_keeps_the_newest_32_patterns_like_hiew`](../crates/hiewbie/src/terminal/tests.rs)).
Accept more than 32 queries and press F7, then Page Down. Both editors keep
the newest 32 patterns. HIEW 8.63 shows up to the screen height minus 8 rows,
17 at 80×25 and 27 at 100×35, in a frame from row 3. Page Down shows the next
page and selects its last row, Page Up the previous page and its first row,
and the arrows scroll the page only when the selection leaves it. Hiewbie
showed 7 rows and paged by 7 rows. The other histories keep 7 rows.

### FK-56

**Approved by the owner on 2026-12-19:** hiewbie now follows HIEW's rows and
frame with its own text
([`fk_56_a_marked_block_adds_its_range_and_length_like_hiew`](../crates/hiewbie/src/terminal/license_tests.rs)).
In Hex, mark a block over offsets 0 to 2 with keypad *, then hold Ctrl and
Alt. HIEW 8.63 adds two rows to the panel after `FileLen`: `Block` with the
first and last offset and `BlkLen` with the length in hex, decimal and Kb,
and the frame grows from 8,9 62×10 to 7,9 62×12 at 80×25 (12,19 at 100×35).
Hiewbie kept its own panel text ([FK-47](#fk-47)) in the 62×10 frame and
showed nothing about the block. It now adds `Block` with the first and last
offset and `Length` in its own words after `Size`, in HIEW's 62×12 frame.

### FK-57

**Approved by the owner on 2026-12-19:** hiewbie keeps its BitsEdit Help, with
all eight rows visible without scrolling when the screen has room, as an
intentional improvement
([`fk57_bits_help_keeps_its_eight_rows_visible`](../crates/hiewbie/src/terminal/fk_integer_tests.rs)).
In Hex edit, press F4 for the bit editor and then F1. HIEW 8.63 opens Help at
8,6 68×9 with seven rows: Escape, a divider for the function keys, F2, F3 and
F9, a divider for cursor movement and Backspace. Hiewbie opens it at 8,6
68×10 (13,6 88×10 at 100×35) with eight rows in its own words, without the
second divider and with `0 or 1` and `Enter, Ctrl-S`, which the editor
accepts. Its frame is not cut to HIEW's height, so every key stays in view.

### FK-58

**Declined by the owner on 2026-12-19.** Hiewbie now follows HIEW
([`fk_58_reread_and_reload_keep_the_held_layer_until_release`](../crates/hiewbie/src/terminal/file_history/tests.rs)).
In Hex, hold Ctrl and press F4 ReRead, or hold Alt and press F4 ReLoad. Both
editors reopen the file without moving the rows or the position. HIEW 8.63
keeps the Ctrl or Alt layer on the bar until the key is released. Hiewbie
showed the plain bar at once, because reopening the file cleared the held
state. Reopening now keeps the held state, and the release restores the
plain bar.

### FK-59

**Approved by the owner on 2026-12-22.** In Hex, press F7. HIEW 8.63 leaves
slots 8 and 9 of the Search footer blank and both keys do nothing. Hiewbie
adds two keys there
([#184](https://github.com/stokaro/hiewbie/issues/184)):

| Key | Result |
| --- | --- |
| F8 `GoStop` | Go to where Esc stopped the last pattern search. Gray until a search was stopped |
| F9 `Bytes` | Fill the Hex field with 16 bytes at the cursor. A second press takes 48 |
| Alt+S, Alt+Shift+S | Fill 16 or 48 bytes, as announced for Hiew 8.79 |

Later HIEW versions use other keys. [Hiew 8.76](https://eugenys.blogspot.com/2022/04/876.html)
puts the first command on F10, which opens `Files` in hiewbie.
[Hiew 8.79](https://eugenys.blogspot.com/2023/07/879.html) puts the second one
on Alt+S, which saves a copy in the hiewbie views. Both hiewbie commands keep
their keys, and Alt+S takes bytes only inside Search. The Ctrl+F3 window keeps
the HIEW footer. Tests: [stopped position](../crates/hiewbie/src/terminal/search_scope_tests.rs),
[footer colors](../crates/hiewbie/src/terminal/tests.rs).

**In Help**, Search and Goto: F8 in Search goes to the place where Esc stopped, and F9
takes the bytes at the cursor. *Why:* Both slots are blank in HIEW 8.63.

### REF-01

**Approved by the owner on 2026-12-18:** hiewbie keeps the Hex rows behind
the message. In Hex at offset 0 of a file without references, press F6.
Both show `Target not found` (11,18 44×3) with a blank footer and a progress
bar in the title, and the next key returns to Hex at the original position;
HIEW does the same from offset 170h. Behind the message HIEW 8.63 draws
Decode rows from offset 0 with `a16` and 5DEh in the title. Hiewbie keeps the
Hex rows and shows 5DFh. Only the view behind the message differs.

### SAV-01

**Approved by the owner on 2026-12-18:** hiewbie follows HIEW and proposes
`hiewbie.sav` instead of `hiew.sav`
([`sav_01_savsta_proposes_the_configured_file_and_lists_the_folder`](../crates/hiewbie/src/terminal/function_key_availability_tests.rs)).
In a view, press Ctrl+F10. HIEW 8.63 and hiewbie always open
`Save state file name` (11,7 66×3). The field proposes the last saved name,
the configured state file (`/SAV`, `--state` or `remember_position`) or the
default name, and the lower frame shows the current folder. The footer is
blank until the first key and then shows `9Files`. F9 lists the folder in the
Files window with its footer, and Enter in the list puts the full path into
the field. Enter writes the file without a message. HIEW proposes
`hiew.sav`; hiewbie writes its own state format, so it proposes
`hiewbie.sav` to avoid replacing a HIEW state file in the same folder.

### SAV-02

**Decided by the owner on 2026-12-27** for [#1544](https://github.com/stokaro/hiewbie/issues/1544)
and [#1636](https://github.com/stokaro/hiewbie/issues/1636). In Hex, press F3, type `58`,
press F9, and open the file again. Press F3 twice. In HIEW 8.63 the second F3 leaves `58`,
because an edit ends with F9. Hiewbie does the same by default. With `save_edit_undo` or
`--save-edit-undo on` it gives the byte its value from before the save, as a pending change,
and F9 writes it. No key, window or label changes. HIEW 8.73 has a setting for this,
`SaveEditUndo`, and its author says only that it saves changed bytes.

The first version led to the first value at once. The owner declined that and chose these
rules:

- F3 leads to the value from before the last saved edit of this byte, through the draft. A
  save of another place is no edit of this byte, and a saved step back is an edit itself.
- F3 again, before F9, does not walk through the history. It goes back to the saved value.
- The first value has a command without a key, `edit.restore-first-value`.
- The setting stays off by default, the records have a size limit, and
  `file.forget-saved-edits` deletes the record of a file.
- The older values are in a private folder of the user, not beside the edited file. They
  count only while the file has the length and the changed bytes of the last save.

A list of all saved values of a byte is not planned. The regressions are
[`a_step_takes_back_one_save_of_the_byte`](../crates/hiewbie-core/src/document/originals_tests.rs),
[`the_first_value_and_the_end_of_the_history_are_commands`](../crates/hiewbie/src/terminal/saved_undo_tests.rs)
and
[`a_file_that_another_program_changed_has_no_originals`](../crates/hiewbie/src/file/recovery/originals_tests.rs).

### SAV-03

**Approved by the owner on 2026-12-28:** read the HIEW save-state file and
write the imported information in hiewbie's own format. HIEW 8.63 on Windows
opens the saved session with `/SAV=`. Its observed format-4 sessions made with
synthetic files stored paths in recency order, with mode, cursor and viewport.
The [one-way native importer](settings.md#import-hiew-863-session-history)
writes a separate hiewbie state file. The user can map Windows paths when
moving files between systems. The existing `--state` workflow consumes the
result, and the original file remains available to HIEW. Scope is document
visits in the observed format, under UI-016.

### BLK-01

**Approved by the owner on 2026-12-18:** hiewbie keeps its Read block fields
and fits the window to them
([`blk_01_read_block_fits_its_rows`](../crates/hiewbie/src/terminal/function_key_availability_tests.rs)).
In Hex or Decode view with a completed block, press Ctrl+F2. HIEW 8.63 opens
Read block (9,7 66×7) with the block bounds, its length, a 54-cell File
field, `Table: As Is` and, after Enter on File, a 21-cell Offset field.
Hiewbie opens Read block 66×7 with the destination and placement, the path,
offset and length, and one row for the units, the review or an error. It
reviews the bytes before staging them. Its keys are in F1 and F2 `PrevBlk`
on the bar. Following HIEW would remove the length, the insert placement and
the review. Without a block both gray `GetBlk` ([FK-09](#fk-09)).

### BLK-02

**Approved by the owner on 2026-12-25** for
[#1282](https://github.com/stokaro/hiewbie/issues/1282). Mark a
block in Decode or Hex and press Shift+F4. Both programs print the rows of the
view: addresses, bytes, instructions, names, comments and the keys that are on
the screen. HIEW 8.63 differs in three places, and hiewbie loses nothing there:

| Place | HIEW 8.63 | Hiewbie |
| --- | --- | --- |
| Address of a 64-bit image in Decode | 18 characters over the first bytes: `.00000001`4000100010000` | `.00000001`40001000: FF15CA110000` |
| Address of a 64-bit image in Hex | The low 32 bits: `.40001000:` | `.00000001`40001000:` |
| Arrow of a key, and characters below 20h | A blank | As on the screen: `--↓1`, `⌂ELF☻☺☺` |

HIEW writes characters above 7Fh as bytes of the console code page. Hiewbie
writes UTF-8, so names in any script keep their letters. The text does not depend on
the width of the terminal: it has the full addresses, bytes, names, operands and
comments, also when Ctrl+Left made the opcode column narrow. A hidden opcode column
stays hidden.
[`a_printed_block_has_the_rows_of_decode`](../crates/hiewbie/src/terminal/print_tests.rs),
[`a_long_address_stays_beside_the_printed_bytes`](../crates/hiewbie/src/terminal/print_tests.rs)
and
[`a_printed_hex_block_has_the_addresses_and_characters_of_hex`](../crates/hiewbie/src/terminal/print_tests.rs)
check it.

**In Help**, Code: A printed block has the whole address and all characters. HIEW cuts
the address of a 64-bit program. *Why:* The text has everything that the screen shows.

### BLK-03

**Pending**, for [#192](https://github.com/stokaro/hiewbie/issues/192). A later HIEW has XOR in Get and
Put of a block. The [announcement](https://eugenys.blogspot.com/2023/11/880.html) gives no details,
and HIEW 8.63 has nothing like it, so the rules are those of hiewbie. Press Ctrl+F2 with a completed block, or F2.
Both windows have the new key F8 with the label `Xor`:

| Window | Before | After F8 |
| --- | --- | --- |
| Read block, first row | `At file offset 00000010   Overwrite` | `At file offset 00000010   XOR` |
| Write block, row of the offset | `('*' = append)` | `XOR with the bytes of the file` |

In Write block the table chooser does not come then, and the question about the existing file says
`XOR into the existing file`. The key, its label and the texts wait for approval.
The regressions are
[`f8_makes_get_combine_the_bytes_and_insertion_ends_it`](../crates/hiewbie/src/terminal/block_xor_tests.rs)
and
[`f8_makes_put_combine_the_bytes_of_the_file_without_a_table`](../crates/hiewbie/src/terminal/block_xor_tests.rs).

### BLK-04

**Pending**, for [#192](https://github.com/stokaro/hiewbie/issues/192). HIEW 8.71 added
[random bytes](https://eugenys.blogspot.com/2020/12/871.html) for a block, and the announcement names no key. HIEW 8.63 has
none. The window of Alt+F2 has the new key F5 with the label `Random`. It fills the block at once and closes the
window, because Ctrl+Z takes the bytes back. The key and the label wait for approval. The regression is
[`f5_fills_the_block_with_random_bytes_that_undo_takes_back`](../crates/hiewbie/src/terminal/block_xor_tests.rs).

### FK-60

**Approved by the owner on 2026-12-27** for [#652](https://github.com/stokaro/hiewbie/issues/652). HIEW 8.74
[added Alt+F9](https://eugenys.blogspot.com/2021/07/874.html) to Files to switch the use of
the command-line arguments. The announcement does not say which arguments count, what the
state is at the start or whether HIEW keeps it. HIEW 8.63 has no Alt+F9 there. Hiewbie
starts with the switch off, so Files works as in 8.63. While it is on, each file opened
from Files takes the mode, position and decoder of the command line. The labels `ArgOn`
and `ArgOff` follow `StaOn` and `StaOff` of Ctrl+F9 ([FK-30](#fk-30)), and the choice
ends with the session. The regressions are
[`files_reuse_the_start_options_only_while_the_switch_is_on`](../crates/hiewbie/src/terminal/file_history/tests.rs)
and
[`alt_f9_switches_the_start_options_only_when_the_command_line_has_them`](../crates/hiewbie/src/terminal/file_picker/tests.rs).

**In Help**, Files: Alt+F9 in Files gives each opened file the mode, the position and
the decoder of the command line. *Why:* You look at the same place in many files without
a new start.

## NES-01

**Declined by the owner on 2026-12-16.** Enter the header in Hex and press F5 Entry.
On a generated PE32, HIEW moves to the entry point in Hex. The NES implementation in
`ae0cf41f` also selects Code when jumping to RESET. This saves a mode switch
for disassembly and interrupts inspection of the original bytes. The paired
80×25 views were shown privately. Keep the current mode when following Entry.
In Hex, Enter then switches to the main Code view at the same byte. Code
stays in Code. The regression is [`nes_entry_preserves_mode_and_hex_enter_decodes_the_same_byte`](../crates/hiewbie/src/terminal/nes_tests.rs).

## BAR-01

**Approved by the owner on 2026-12-16.** Open a PE header in a 100×35 console.
HIEW uses twelve eight-cell slots and four shaded cells on the right. The existing UI-008
contract spreads the slots across the window. This uses all columns and
moves some click boundaries. The paired bars were shown privately.
Both layouts have ten eight-cell slots at 80 columns. Approval covers the
shared wide bar and matching click boundaries, including PE and NES.
Color, availability and command labels remain separate decisions.

## PAL-01

**Approved by the owner as an opt-in palette.** Open a raw file in Hex in the
HIEW 8.63 distribution on the 80×25 Windows x64 console. The measured screen
uses the original console colors for the [Hex viewport](reference/hiew-8.63.md#hex-viewport).
Hiewbie keeps that visual baseline in Classic and offers Forest from the
[Hex and Decode layout study](evidence/wide-inspector-1146.md) in [#1709](https://github.com/stokaro/hiewbie/pull/1709).
Forest uses a dark green background, lighter green bars, and lime focus accents.
In native dialogs, including Help, the frame and unselected rows use the
same panel surface, distinct from the editor background.
The selected row stands out from that surface across its full width.
The choice applies only when selected in native settings, via `--theme forest`,
or in the browser's **Terminal colors** picker. Native Forest requires truecolor.
The same views, key bindings, and edit operations are available in each palette.
UI-009 is covered by the [native palette checks](settings.md#verification) and
the [browser replay](../scripts/web_smoke.mjs).

## CUR-01

**Approved by the owner on 2026-12-24.** For
[#1224](https://github.com/stokaro/hiewbie/issues/1224), press F5 and then
Insert, or Ctrl+T on a keyboard without that key, in the Windows console, in
Windows Terminal and in another terminal. HIEW 8.63 draws a cursor of 12% of
the cell in overwrite mode and of 90% in insert mode, and has no setting for
the two heights. Hiewbie draws the same heights in the Windows console.

- A terminal without a cursor height, Windows Terminal included, gets a steady
  underline for overwrite and a steady block for insert mode.
- Insert mode of a Hex edit, which HIEW does not have, uses the insert cursor.
- The profile object [`cursor`](settings.md#cursor) changes the shapes or
  leaves the cursor of the terminal alone. Its defaults are HIEW's heights.

`cursor_modes` in the [PTY smoke script](../scripts/pty_smoke.py) checks the
shapes and both `keep` values. `check_caret_shape` in the
[dialog walk](../crates/hiewbie/src/terminal/dialog_inventory_tests.rs) presses
Insert in every field.

## WIDE-01

**Approved by the owner on 2026-12-21.** For [#896](https://github.com/stokaro/hiewbie/issues/896),
use up to 32 bytes per Hex row by default when all three fields fit.
`--hiew-layout` keeps the HIEW limit of 16 bytes.

Start Hex at offset zero on repeated ASCII `ABCDEFGHIJKLMNOPQRSTUVWXYZ012345`.
Press Down, then F3. These text sketches abbreviate the middle bytes.
Brackets mark the high digit under the edit caret.

```text
80x25
HIEW 8.63   00000010: [5]1 52 ... 34 35   QRSTUVWXYZ012345
hiewbie     00000010: [5]1 52 ... 34 35   QRSTUVWXYZ012345

160x35
HIEW 8.63   00000010: [5]1 52 ... 34 35   QRSTUVWXYZ012345
hiewbie     00000020: [4]1 42 ... 34 35   ABCDEFGHIJKLMNOPQRSTUVWXYZ012345
--hiew-layout
hiewbie     00000010: [5]1 52 ... 34 35   QRSTUVWXYZ012345
```

In the paired Windows x64 console check the character column started
at 62 with 16 bytes or 110 with 32 bytes, counting from zero. The first
digit stayed at column 13. Esc preserved the file and timestamp. Only the
Hex row width changes, including the distance traveled by Up and Down.
The [profile setting](settings.md#hex-row-width) can also restore the
16-byte limit. Long addresses retain their full field. BAR-01 is independent
of this decision.
The [cell tests](../crates/hiewbie/src/terminal/wide_layout_tests.rs)
check the last mouse target and both sides of each threshold.

**In Help**, Hex: A wide terminal shows up to 32 bytes in a row. HIEW shows 16. *Why:*
More of the file is on the screen. --hiew-layout brings 16 back.

## WIDE-02

**Approved by the owner on 2026-12-21.** In Hex view and edit, F1 then End
shows a Settings section for [#896](https://github.com/stokaro/hiewbie/issues/896).
HIEW 8.63 has no such row. In hiewbie Space on that row changes the limit
for this run and returns to the same physical byte, including an incomplete
input digit.
Esc leaves the limit alone. Existing Help commands and frame dimensions
stay in place. The [paired Windows test](evidence/binary-table-editing.md#changing-row-width-during-an-edit)
uses the original Help file and checks the pending digit after both
choices. The [Windows replay](../scripts/windows_wide_layout_replay.ps1)
and [Unix PTY replay](../scripts/pty_smoke.py) check the edited file.

## WIDE-03

**Approved by the owner on 2026-12-22.** Center the native `[XlatTable]`
Help frame and limit it to 88 columns when the console exceeds 100 columns.
This applies to the Text table chooser and the binary table chooser.
The table list, byte chart and native encoding catalog retain their own sizes.
[WIDE-05](#wide-05) later extended the limit to the other Help windows.

In Text, press F8 then F1 on a generated ASCII file. The
[Windows observations](reference/hiew-8.63.md#translation-table-help-on-wide-consoles)
and the published [v0.1.0](https://github.com/stokaro/hiewbie/releases/tag/v0.1.0)
have the same width. Coordinates below start at zero. Each pair is the
left border and the frame width, excluding the green margin and shadow.

| Columns | HIEW 8.63 and v0.1.0 | Wide layout after v0.1.0 | `--hiew-layout` |
| ---: | ---: | ---: | ---: |
| 80 | 6, 68 | 6, 68 | 6, 68 |
| 100 | 6, 88 | 6, 88 | 6, 88 |
| 160 | 6, 148 | 36, 88 | 6, 148 |
| 240 | 6, 228 | 76, 88 | 6, 228 |
| 300 | 6, 288 | 106, 88 | 6, 288 |

The selection covers 84 cells in the 88-column frame. Esc returns to
the selected table. A second Esc returns to the document. The
[layout preference](settings.md#hex-row-width) applies at startup.
The temporary Hex row switch in [WIDE-02](#wide-02) leaves this frame alone,
including after [switching files](../crates/hiewbie/src/terminal/file_history/tests.rs).
The [cell tests](../crates/hiewbie/src/terminal/fk_help_tests.rs) also
exercise 101 and 335 columns, the moving close mark, input focus and
a pending Hex digit. The [PTY test](../scripts/pty_smoke.py) reaches
Native through Help after switching the Hex row limit.

## WIDE-04

**Approved by the owner on 2026-12-22.** In Text, use F8 then F1.
In the wide layout, show all six table Help commands together if the
terminal has more than 100 columns and at least 14 rows. The last two
commands are F2 Native and F7 Detect, approved under [FK-45](#fk-45).
The extra rows make these commands visible without scrolling.

| Text table Help | HIEW 8.63 | hiewbie v0.1.0 | Wide layout after v0.1.0 | `--hiew-layout` |
| --- | --- | --- | --- | --- |
| 80×25 | 68×6 | 68×6 | 68×6 | 68×6 |
| 100×35 | 88×6 | 88×6 | 88×6 | 88×6 |
| 160×35 | 148×6 | 148×6 | 88×8 | 148×6 |
| 300×35 | 288×6 | 288×6 | 88×8 | 288×6 |

These are frame dimensions in cells. The [width limit](#wide-03) also
applies to Hex and Decode, whose Help keeps its four visible commands.
The [Windows comparison](reference/hiew-8.63.md#translation-table-help-on-wide-consoles)
records the reference measurements separately from hiewbie.

The [resize tests](../crates/hiewbie/src/terminal/fk_help_tests.rs)
cover the 100/101-column and 13/14-row boundaries. Narrowing or shortening
the window keeps the selected command visible. A shorter frame scrolls
to reveal the last rows. The [PTY test](../scripts/pty_smoke.py) uses
End, Up and Space to run Native in either layout. Esc cancels the catalog
without changing the file.

## WIDE-05

**Approved by the owner on 2026-12-22.** Apply the [WIDE-03](#wide-03)
frame to every F1 Help window. In the wide layout above 100 columns the
frame is centered and 88 columns wide. HIEW 8.63 stretches Help with the
console, keeping six columns on either side.

In Text, press F8, F2 and F1 at 335 columns. The `[Encoding]` frame was
323 columns wide. It is now 88.

A row that needs more room widens the frame, so no command is cut:

| Help window at 120 columns or more | Frame width |
| --- | ---: |
| Hex edit, Decode edit, PE symbols | 90 |
| Assembler | 93 |
| F11 extensions | 103 |

The width comes from every row of the window, including rows that need
scrolling, and stays the same while the selection moves. Between 101 and
110 columns the frame can use part of the side margins before a row is
clipped with `►`. The clip counts terminal cells and keeps combining marks.
At 100 columns or fewer, and with `--hiew-layout`, the HIEW width remains.
Frame heights do not change.

The [Help tests](../crates/hiewbie/src/terminal/fk_help_tests.rs) cover the
100/101-column boundary, long rows, the close mark, mouse targets and a
pending Hex digit. The [PTY replay](../scripts/pty_smoke.py) resizes nested
Help through 335, 80 and 160 columns in both layouts.

## WIDE-06

**Approved by the owner on 2026-12-28** for [#1146](https://github.com/stokaro/hiewbie/issues/1146).
The observed [Hex](reference/hiew-8.63.md#hex-viewport) and
[Decode](reference/hiew-8.63.md#x86-decode-viewport) screens have one
document pane. The owner reviewed the [two layouts](evidence/wide-inspector-1146.md)
and chose a single passive stack, close to the document. Two independent
columns would put the second reading farther away and need more space.

The [native control](https://github.com/stokaro/hiewbie/issues/1715) is F1
then V in wide Hex or Decode, including edit. The
[browser control](https://github.com/stokaro/hiewbie/issues/1716) is Show
Inspector or Hide Inspector. The original default was off. The native
default changed in [WIDE-09](#wide-09). Reserve two spaces and 40 cells
only after fitting the ordinary row. Hide below 12 body rows, in Text, in
the classic layout and beside a resident extension. A resize can hide the
stack even when widening to a 32-byte row. Keep the setting and editor
focus. The [controls](commands.md#inspector) give the exact thresholds.

**In Help**, Hex: F1 then V toggles the Inspector in wide Hex and Decode. It hides when space is short. *Why:* Read details beside the document without moving the cursor.

## WIDE-07

**Approved by the owner on 2026-12-28** for [#1714](https://github.com/stokaro/hiewbie/issues/1714).
In addition to the [Hex viewport](reference/hiew-8.63.md#hex-viewport),
show up to eight bytes, the first byte in bits, signed and unsigned 8-,
16- and 32-bit integers and both byte orders where applicable. Omit
incomplete values. Include the PE entry field, RVA, VA, backed offset
and section when available. This gives immediate context on raw data
and one common header field while bounding the work on every move.
More interpretations are [deferred](https://github.com/stokaro/hiewbie/issues/1718).

**In Help**, Hex: The Inspector reads bits, integers and the PE entry field at the cursor. It leaves out incomplete values. *Why:* Compare byte orders without leaving Hex or guessing missing bytes.

## WIDE-08

**Approved by the owner on 2026-12-28** for [#1714](https://github.com/stokaro/hiewbie/issues/1714).
Keep the [Decode jump labels](reference/hiew-8.63.md#x86-decode-viewport)
and add a preview for a checked direct destination. Show its addresses,
mode and the first instructions from at most 48 bytes. The owner expanded the
original three-instruction limit on December 28. Include the first control-flow
terminator, or stop earlier at a known label, a mapping boundary, or the
available height. Explain unavailable targets. Indirect branches do not
trigger speculative reads. Only explicit navigation adds a
return position. See the [acceptance checks](evidence/wide-inspector-1146.md#delivery).
Returns name the source of the runtime address when known. Long explanations
wrap within the panel, and preview opcode bytes use a quieter color.

**In Help**, Code: The Inspector previews a direct branch. Use the usual number to follow it and Backspace to return. *Why:* See the destination while keeping the caller and return history in place.

## WIDE-09

**Approved by the owner on 2026-12-28.** In the native wide layout, the
[Inspector](commands.md#inspector) starts on and its left divider runs
through the last document row. HIEW 8.63 has one
[Hex viewport](reference/hiew-8.63.md#hex-viewport).
This updates the earlier native default in [WIDE-06](#wide-06). The owner
asked to see the panel without opening Help first. Set
[`layout.inspector` to `false`](settings.md#inspector) for a quieter startup.
The panel still requires spare room and shares the current cursor and edit.
The [native PTY replay](../scripts/pty_smoke.py) checks both startup values
and verifies the divider through the bottom of the view.

**In Help**, Hex: The native Inspector starts on. Set layout.inspector to false to start with it hidden. *Why:* Cursor and destination details can be shown as soon as the wide view opens.

## WIDE-10

**Approved by the owner on 2026-12-28** for [#1720](https://github.com/stokaro/hiewbie/issues/1720).
HIEW 8.63 shows its Decode row in the document viewport. Wide Decode can
also give a short static reading of that instruction in the existing
Inspector. An ordinary instruction uses the `Instruction` heading. A branch
or return keeps its heading, existing actions, and a preview when available.
For example, `mov eax, 42` shows `Writes 42 to EAX.` The user can disable
instruction descriptions independently of the Inspector. The setting is on
by default and applies to built-in and portable decoder descriptions.

## ENC-01

**Approved by the owner on 2026-12-22.** Draw the native encoding catalog
in the colors of the F8 table chooser. HIEW 8.63 has no such window. F2 in
the chooser is a hiewbie addition approved under [FK-45](#fk-45).

In Text, press F8 then F2. The frame stays at 72×20.

| Part | v0.1.0 | After v0.1.0 |
| --- | --- | --- |
| Colors | Gray panel, black text | Cyan panel, blue names, as in F8 |
| Rows | Family on every row, then the name | Name first, family once per group on the right |
| Position | `116 matches` above the list | Filter mode and `2/116` in the bottom border |
| Footer | Bytes and text between fixed notes about Enter, Esc and undo | Capabilities, bytes, text and a warning, each only when it applies |

Keys, filtering, favorites and the selected profile are unchanged. In a
short window the filter and the selected row stay visible and a decoding
warning takes priority over the byte preview. The
[catalog tests](../crates/hiewbie/src/terminal/native_encoding_tests.rs)
check the colors, the group labels, heights from 8 to 35 rows, mouse
selection after a resize and unchanged source bytes.

## SPILL-01

**Approved by the owner on 2026-12-21.** For [#1079](https://github.com/stokaro/hiewbie/issues/1079),
require review of every affected range and explicit confirmation before
saving intact edits to the original file or a separate copy.

H05 records F9 saving the edited byte and returning to view in HIEW 8.63.
That observation covers an ordinary save. Hiewbie's two-copy store is an
implementation detail and the fault injection has no measured HIEW equivalent.
An ordinary save in hiewbie still follows the observed path.

When both copies fail, F9 or Save Copy As instead opens
`Damaged pending edits`. The [range review](adr/0017-pending-edit-spill.md#saving-the-intact-edits)
lists the bytes that keep their baseline values. Right advances through
the pages. Esc cancels and preserves the pending transaction. Y on the
last page writes the intact edits to the chosen destination. Only a fresh
keypress while the full page is visible can confirm. This decision
covers only the additional review after a failed integrity check.

## SPILL-02

**Approved by the owner on 2026-12-21.** For [#1080](https://github.com/stokaro/hiewbie/issues/1080),
enable a private [pre-save journal](adr/0017-pending-edit-spill.md#pre-save-journal)
by default for writable regular files. Drafts can contain original and
edited bytes in plain form. Set [`spill.journal`](settings.md#pending-edits-on-disk)
to `false` to disable the journal.

In the [paired Windows test](reference/hiew-8.63.md#process-exit-before-f9),
terminating HIEW 8.63 after a completed overwrite but before F9 left
the original bytes on disk. The next open showed the original bytes
without offering the edit. Hiewbie follows the same path when there
is no draft.

After an interrupted edit the next writable visit can show the question
of [H05-04](#h05-04). Y restores one pending Hex edit, N deletes
the draft, and Esc leaves it for another visit. Y and N require a fresh
keypress while the question is visible. Accepting the draft
leaves the original file untouched. Only an explicit save writes it.
The [terminal tests](../crates/hiewbie/src/terminal/pending_tests.rs)
check the offer, the minimum size, ignored keys and later visits.

**In Help**, Saving: Unsaved changes survive a crash or a closed terminal. The next
start offers them. HIEW forgets them. *Why:* Your work is not lost. The setting
spill.journal turns the draft off.

## CRY-01

**Approved by the owner on 2026-12-19** in
[#937](https://github.com/stokaro/hiewbie/issues/937) as an intentional
improvement: "Keep comments and blank lines as an intentional extension over
HIEW. Add a dedicated instruction-number gutter, leaving it blank for comments
and empty lines. Use the same numbering convention as LOOP targets. Keep the
execution arrow in a separate column. F11 Trace and Plus/Minus must skip
non-executable lines. Preserve HIEW-compatible behavior for programs without
comments. Document this as an intentional UX improvement."

Open Crypt in edit with Ctrl+F7 and enter `; note` in the instruction field.
HIEW 8.63 refuses it with the red `Illegal instruction` alert, so its programs
hold only instructions, every line is numbered and `LOOP n` goes to line n.
Hiewbie accepts `;` comments, instructions followed by a comment, and blank
lines. The number column is the instruction-number gutter: it counts
instructions as `LOOP` targets do, stays blank on comment and blank lines, and
gives the empty input line the next number. The start arrow keeps its own
column, and F11 Trace, Plus and Minus pass the lines without an instruction. A
program without comments or blank lines draws HIEW's cells.

In the same issue the owner chose HIEW's Enter check and Insert. Enter refuses
any other line that is not an instruction with HIEW's alert. HIEW's Insert adds
an empty line at once, counts it as an error (`Errors: 1` under R15) and keeps
the arrow on its line number, so a line inserted there takes the arrow. Here
the empty line is a valid blank line: no error count appears, and the arrow
stays on its instruction until the new line holds one.
[`plus_and_minus_move_the_start_line_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/crypt_trace_tests.rs),
`insert_adds_an_empty_line_and_enter_closes_its_field`,
`enter_refuses_an_illegal_instruction_with_hiews_alert` and
[`moving_the_start_skips_comments_and_stops_at_the_ends`](../crates/hiewbie-core/src/transform/tests.rs)
check it.

**In Help**, Hex: A Crypt program can have comments and empty lines. *Why:* You can read
a stored program later.

## CRY-02

**Approved by the owner on 2026-12-25** for
[#1258](https://github.com/stokaro/hiewbie/issues/1258). A Mac keyboard has no Insert key.
Open Crypt in edit with Ctrl+F7 and press Ctrl+B in the program list. HIEW 8.63
does nothing. Hiewbie adds an empty line after the selected one, as Insert does.
Ctrl+B already stands in for Insert in Hex edit, in a block transfer and in Read
block. Help shows `Ctrl-B / Insert` on macOS and `Insert / Ctrl-B` elsewhere.
`insert_adds_an_empty_line_and_enter_closes_its_field` checks both keys.

## CLIP-01

**Approved by the owner on 2027-01-01** for [#1789](https://github.com/stokaro/hiewbie/issues/1789), as a
divergence for data integrity. In Hex edit, paste starts at the cursor as in the
[observation](reference/hiew-8.63.md#paste-and-copy-through-the-clipboard) of HIEW 8.63, which skips
everything that is no hex digit and joins the digits that remain. So `0xDE, 0xAD` becomes 0D E0 AD,
`0x1, 0x23, 0x4` becomes 01 02 30, and `DE AD B` becomes DE AD without a message. In hiewbie a text that is
not certain changes neither the file nor the cursor, and Undo is no excuse for it. Each number after `0x` or
`\x` is one byte, so `0x1, 0x2` is 01 02. The whole text is refused when bare digits do not pair up, when a
prefixed number is wider than a byte, when a number before a colon looks like an address, and when there is
any other character. The message names the part. Text with control characters, which a terminal can send, is
refused too. Ctrl+V pastes as Shift+Insert does, and one Ctrl+Z takes the whole paste back.

Every field that takes bytes uses the same [parser](../crates/hiewbie-core/src/hex_text.rs), also in Search and
Ctrl+F3. The regressions are with the parser and in the
[clipboard tests](../crates/hiewbie/src/terminal/hex_clipboard_tests.rs). Heuristics for dumps and a choice of
the byte order do not belong in this paste. They can become commands of their own.

**In Help**, Hex: Paste writes all bytes of a hex text or nothing, and says what is not clear.
HIEW skips unknown characters and joins the other digits. *Why:* No wrong byte gets in unnoticed.

## CLIP-02

**Approved by the owner on 2027-01-01** for [#1789](https://github.com/stokaro/hiewbie/issues/1789). Mark a block in
Hex. HIEW 8.63 copies it with Shift+Delete as characters, and it has no key that copies the bytes:
Ctrl+Insert does nothing. In hiewbie Ctrl+Insert copies the bytes as hex digits, which Hex edit pastes
back. Shift+Delete copies the characters as in HIEW, with one difference that the owner approved by name.
HIEW ends the text at the first zero byte. Hiewbie writes the blank that Hex shows and
goes on. The regression is
[`a_marked_block_goes_out_as_digits_or_characters_and_back`](../crates/hiewbie/src/terminal/hex_clipboard_tests.rs).

**In Help**, Hex: Ctrl+Insert copies a marked block as hex digits, which Hex edit pastes back.
HIEW has no such key. *Why:* Bytes go to another file or program without a file between.

## CLIP-03

**Approved by the owner on 2027-01-01**, and the look of the windows on 2027-01-02, for
[#1798](https://github.com/stokaro/hiewbie/issues/1798) and
[#1799](https://github.com/stokaro/hiewbie/issues/1799). HIEW 8.63 has no command for a hex dump or for
numbers on the clipboard, and its Hex edit has no Shift+F5 and no Shift+F6. In hiewbie Shift+F5 `PstDmp` pastes the
bytes of a dump, and Shift+F6 `PstNum` pastes numbers with a chosen size and byte order:

```text
╔═══════════════ Paste numbers ════════════════╗
║ Size     4 bytes, low byte first             ║
║ Digits   hexadecimal without 0x              ║
║ Numbers  2                                   ║
║          0000DEAD -> AD DE 00 00             ║
║          00000001 -> 01 00 00 00             ║
║ Place    8 bytes at 00000000 to 00000007     ║
╚════ Enter writes the bytes, Esc cancels ═════╝
```

The windows are cyan lists with a label at each fact. The rows of a long text scroll between the labels.
When the text cannot be pasted, the same window is red and says why, for example `0xDEAD does not fit 1 byte`.

Nothing is written before Enter. A line, an address, a text column or a number that does not fit
refuses the whole text, as in [CLIP-01](#clip-01). Tests:
[`a_dump_is_reviewed_before_its_bytes_are_written`](../crates/hiewbie/src/terminal/hex_clipboard_tests.rs),
[`numbers_take_their_size_and_byte_order_from_the_window`](../crates/hiewbie/src/terminal/hex_clipboard_tests.rs).

**In Help**, Hex: Shift+F5 pastes the bytes of a hex dump, and Shift+F6 numbers of 1 to 8 bytes.
HIEW has no such keys. *Why:* A window shows the bytes and their place before Enter writes them.

## CLIP-04

**Approved by the owner on 2027-01-01**, for [#1790](https://github.com/stokaro/hiewbie/issues/1790). Press Alt+P. HIEW 8.63 asks for a
file and writes the whole screen without its first and last row, or copies it with `*`. Hiewbie also has F3
`Area` in this window. The captured screen comes back, and the mouse or the arrow keys mark a part of
it. Enter returns with `*` in the field, so a second Enter copies the part:

```text
Alt+P, F3, drag over the cells, Enter, Enter
Alt+P, F3, arrows, *, arrows, Enter, Enter
```

Only the chosen cells go out, so the text of a dialog comes without its frame. Everything else in the
window stays as in HIEW, and a drag in Hex and Decode still marks a block. Hiewix 1.30, a later
version of HIEW, selects with the mouse at any time. Tests:
[`the_arrow_keys_take_a_part_of_a_dialog_without_its_frame`](../crates/hiewbie/src/terminal/screen_export.rs),
[`shift_and_an_arrow_or_a_drag_choose_the_same_part`](../crates/hiewbie/src/terminal/screen_export.rs).

**In Help**, Windows: F3 in the window of Alt+P takes a part of the screen. HIEW takes the whole
screen. *Why:* The text of a window comes without its frame.

## HEX-01

**Approved by the owner on 2026-12-28** for [#1711](https://github.com/stokaro/hiewbie/issues/1711)
(UI-004, UI-005, EDIT-002 and EDIT-003). In the
[Windows observation](reference/hiew-8.63.md#hex-viewport), HIEW 8.63
ignores Page Down and Page Up during Hex edit. In view, Page Up also stays
on a final page of one byte. Open 369 bytes at 80×25 and press F3, Page
Down, Page Up. The [native Hex editor](../crates/hiewbie/src/terminal/hex_view.rs)
now moves from 0000h to 0170h and back to 0160h. Both keys keep the column
and digit, including on a byte-shifted screen. An accidental page key can
now move the cursor, but Esc still discards the entire edit. The
[terminal tests](../crates/hiewbie/src/terminal/tests.rs) named
`hex_edit_paging_*` cover the single byte and a partial overwrite.

**In Help**, Hex: Page Up and Page Down keep the column and digit in F3
edit. HIEW 8.63 ignores both keys there. *Why:* You can edit distant bytes
in one transaction and return from a final page of one byte.

## DEC-01

**Approved by the owner on 2026-12-17.** Load an HXE plugin with `contributes=decoder@1`, such as
[`chip8-decoder`](../examples/plugins/chip8-decoder/README.md), and press
Ctrl+A in Hex at 80×25. HIEW 8.63 has no decoders from
extensions, so its picker and the Code title show only built-in
architectures. The candidate adds one row per extension decoder after the
built-in rows, as `<key>  <plugin>.<decoder> [<name>, extension]`, and the
Code title shows the first four characters of the decoder id in upper case,
such as `CHIP`. C on such a row cycles the plugin's profiles, and the CPU
field shows the profile name instead of its id. The rows exist only while the
plugin is loaded, so a file without such a plugin looks as before. Approval
covers the picker rows, the short Code title and the profile names in the CPU
field. Since [HDR-04](#hdr-04) the row reads `<plugin>.<decoder>` with the
extension's name on the right, and Help names the engine as an extension.

## DEC-02

**Approved by the owner on 2026-12-24** for
[#964](https://github.com/stokaro/hiewbie/issues/964) and
[#1259](https://github.com/stokaro/hiewbie/issues/1259). Press F8 in a file with an
executable header, or in Hex or Code of a file without one. HIEW 8.63 shows only the
values of the header
and has no decoders from extensions. Hiewbie adds a rule across the frame and
one more row below it, `Decoder`, to the header window of each format and to the window
of a raw file ([FK-19](#fk-19)). At 80×25 that window is 44×18 at 4,18, where HIEW's is
44×16 at 5,18:

- `<plugin>.<decoder>`, such as `riscv.riscv`, for a decoder of a plugin
- the built-in decoder, such as `x86-64 (built-in)` or `Thumb (built-in)`
- `Unavailable` when no loaded decoder reads the code

The row names the decoder that Code uses, so it follows a choice in the Decoder
window. The rule separates it from the header, because the decoder belongs to
hiewbie and not to the file. The DOS stub window of a newer executable and the
windows of format plugins do not have the row. When the terminal is too low for
both, the rows of the header stay. In the Decoder window CPU reads
`auto, <profile name>` while the header selects the profile.
[`the_header_windows_name_the_decoder`](../crates/hiewbie/src/terminal/extensions_tests.rs)
and
[`the_decoder_window_shows_the_profile_that_the_header_selected`](../crates/hiewbie/src/terminal/extensions_tests.rs)
check it.

## DEC-03

**Approved by the owner on 2026-12-24** for [#964](https://github.com/stokaro/hiewbie/issues/964). Open the
same file in Code at a branch with a delay slot. HIEW 8.63 decodes no
architecture with delay slots. Hiewbie adds ` ; delay slot` after the
instruction, in the comment color, and changes neither the order of the rows
nor their indentation. The right edge may cut the comment, as it cuts a long
instruction. A plugin with instructions of more than 15 bytes has a wider opcode
column when the terminal has room for it ([DEC-17](#dec-17)).
[`a_file_whose_machine_a_plugin_claims_opens_in_code_with_its_delay_slots`](../crates/hiewbie/src/terminal/extensions_tests.rs)
and
[`the_bytes_of_a_long_instruction_stay_reachable_in_a_narrow_column`](../crates/hiewbie/src/terminal/extensions_tests.rs)
check it at 80×25 and 100×35.

A slot that runs only when the branch is taken has the comment
`; delay slot (conditional)`, as the owner asked ([#1248](https://github.com/stokaro/hiewbie/issues/1248)):
after a MIPS branch-likely instruction and after a SPARC conditional branch with
the annul bit. The decoder says so in its record, and the comment does not
depend on whether the branch is on the screen. There is no setting for it.
[`a_slot_that_needs_a_taken_branch_is_conditional`](../crates/hiewbie-plugin/src/tests/isa.rs)
checks it.

## DEC-04

**Approved by the owner on 2026-12-23** for
[#1209](https://github.com/stokaro/hiewbie/issues/1209). Open a file in Code
that a plugin decodes, for example a RISC-V ELF file with the
[`riscv` plugin](../plugins/riscv/README.md) or a cartridge with the
[NES plugin](../plugins/nes-cartridge/README.md). HIEW 8.63 has no decoders from
extensions. Its x86 and ARM rows have a mnemonic column of 12 cells, colors for
registers and numbers, and a dotted branch target that a name can replace. The
rows of a plugin have the same layout, as in
`jal        .00001010C --↓1`. A plugin with fewer than 32 address bits, such as
`chip8-decoder`, keeps its own notation of the target. The browser has the same
rows, and the command line shows the plain text.
[`riscv_code_shows_its_rows_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25 and 100×35, with file offsets and with a name.

## DEC-05

**Approved by the owner on 2026-12-24** for [#967](https://github.com/stokaro/hiewbie/issues/967). Load the
[`riscv` plugin](../plugins/riscv/README.md) and open an ELF, PE or TE file for
RISC-V, or raw RISC-V code, in Code. HIEW 8.63 has no RISC-V decoder and shows
such code as x86. Hiewbie shows RISC-V instructions in the syntax of GNU
objdump, with the decoder and the profile chosen from the header. Without the
plugin nothing changes.
[`a_riscv_header_selects_the_profile`](../crates/hiewbie-plugin/src/tests/isa.rs)
checks it.

## DEC-06

**Approved by the owner on 2026-12-24** for [#965](https://github.com/stokaro/hiewbie/issues/965). Load the
[`mips` plugin](../plugins/mips/README.md) and open an ELF or PE file for MIPS
in Code. HIEW 8.63 has no MIPS decoder and shows such code as x86. Hiewbie
shows MIPS instructions in the syntax of GNU objdump, with the decoder, the
profile and the byte order from the header. A branch, an entry point or a
symbol of MIPS16e or microMIPS code switches the decoder and Backspace switches
it back, as HIEW does between ARM and Thumb. Without the plugin nothing
changes.
[`mips_code_shows_delay_slots_and_follows_an_exchange_to_mips16`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25 and 100×35.

**In Help**, Code: MIPS and other processors have decoders in plugins. HIEW shows such
code as x86. *Why:* The rows are the instructions of the file.

## DEC-07

**Approved by the owner on 2026-12-24** for [#966](https://github.com/stokaro/hiewbie/issues/966). Load the
[`ppc` plugin](../plugins/ppc/README.md) and open an ELF, PE or Mach-O file for
PowerPC in Code. HIEW 8.63 has no PowerPC decoder and shows such code as x86.
Hiewbie shows PowerPC instructions in the syntax of GNU objdump, with the
profile and the byte order from the header. Without the plugin the
instructions do not change. In a 64-bit file of the first ABI a symbol that
leads to a function descriptor switches from Code to Hex, because a descriptor
is data; this needs no plugin.
[`powerpc_code_shows_its_rows_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks the rows at 80×25 and 100×35, and
[`powerpc64_function_descriptors_open_in_hex`](../crates/hiewbie-core/src/symbols/elf_tests.rs)
the descriptors.

**Approved by the owner on 2026-12-24** for [#1251](https://github.com/stokaro/hiewbie/issues/1251):
Entry (F8 F5) in Code follows a function descriptor to the code, and Entry in
Hex or Text opens the descriptor itself. A descriptor that is cut, or that names
data or an address without file bytes, opens in Hex with the reason on the
bottom row. The F8 window of an ELF or TE file with a descriptor has two more rows
below the entry point, `Entry descriptor` and `Code entry point`. The PE window has one
more, with both. Other files keep the rows of HIEW. The rule comes from the format and
its ABI: 64-bit PowerPC ELF files of the first ABI, and PE and TE images for IA-64,
name a descriptor. IA-64 ELF files and the second PowerPC ABI name the code. In an
IA-64 image a descriptor can also be in a section with code
([#1457](https://github.com/stokaro/hiewbie/issues/1457)). There it counts when its
first eight bytes name code.

HIEW 8.63 opens such a PE file for IA-64 after an alert ([H21-09](#h21-09)). At 80×25 and
100×35 on Windows its F8 window says nothing about a descriptor, and F5 goes to the
descriptor in the current mode. Decode shows it as x86-64 instructions, for example
`1010 adc [rax],dl` ([observation](reference/hiew-8.63.md#pe-entry-descriptor)). HIEW
does not open the other files this way: it reads an ELF file only for Intel 386, x86-64
and ARM ([ELF-01](#elf-01)), and a TE image only for i386 ([TE-01](#te-01)).
[`entry_in_code_follows_the_function_descriptor`](../crates/hiewbie-core/src/formats/descriptor_tests.rs)
and
[`header_windows_show_the_code_behind_a_function_descriptor`](../crates/hiewbie/src/terminal/entry_descriptor_tests.rs)
check it.

## DEC-08

**Approved by the owner on 2026-12-24** for [#968](https://github.com/stokaro/hiewbie/issues/968). Load the
[`loongarch` plugin](../plugins/loongarch/README.md) and open an ELF, PE or TE
file for LoongArch in Code. HIEW 8.63 has no LoongArch decoder. Hiewbie
shows LoongArch instructions in the syntax of GNU objdump, with the profile
from the header. Without the plugin nothing changes.
[`loongarch_code_shows_its_rows_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25 and 100×35.

## DEC-09

**Approved by the owner on 2026-12-24** for [#969](https://github.com/stokaro/hiewbie/issues/969). Load the
[`sparc` plugin](../plugins/sparc/README.md) and open an ELF or Mach-O file for
SPARC in Code. HIEW 8.63 has no SPARC decoder. Hiewbie shows SPARC
instructions in the syntax of GNU objdump, with the profile from the header and
a mark on each delay slot that the processor can execute. Without the plugin
nothing changes.
[`sparc_code_marks_delay_slots_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25 and 100×35.

## DEC-10

**Approved by the owner on 2026-12-24** for [#970](https://github.com/stokaro/hiewbie/issues/970). Load the
[`s390` plugin](../plugins/s390/README.md) and open an ELF file for S/390 in
Code. HIEW 8.63 has no S/390 decoder. Hiewbie shows ESA/390 and
z/Architecture instructions in the syntax of GNU objdump, with the profile from
the header. Without the plugin nothing changes.
[`s390_code_shows_three_instruction_lengths_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25 and 100×35.

## DEC-11

**Approved by the owner on 2026-12-24** for [#971](https://github.com/stokaro/hiewbie/issues/971). Load the
[`ebpf` plugin](../plugins/ebpf/README.md) and open an ELF file with eBPF
programs in Code. HIEW 8.63 has no eBPF decoder. Hiewbie shows eBPF
instructions in the syntax of llvm-objdump, with the byte order from the header.

Branches in ELF, COFF and Mach-O object files have keys, for every decoder. HIEW
8.63 marks every direct branch of an ELF object file with `--X` and does not
follow it
([observation](reference/hiew-8.63.md#branches-without-a-virtual-address)). The
bytes of such a branch often hold no target yet, so hiewbie asks the relocation
table. **Approved by the owner on 2026-12-24** for
[#1249](https://github.com/stokaro/hiewbie/issues/1249):

| Branch | HIEW 8.63 | hiewbie |
| --- | --- | --- |
| Inside the section, no relocation | `call 000000088 --X` | `call 000000088 --↓1` |
| Relocation to a symbol or a section of the file | The address from the bytes, `--X` | The address of the symbol, `--↓1` |
| Relocation to a symbol of another file | The address from the bytes, `--X` | `call printf`, no key |
| Unknown relocation, target outside the file | `--X` | `--X` |

In a Mach-O object file HIEW 8.63 ignores the relocations too, but it gives every
branch a key ([observation](reference/hiew-8.63.md#mach-o-object-files)). For
x86-64 code, with `_g` in the file and `_ext` in another one:

| Branch | HIEW 8.63 | hiewbie |
| --- | --- | --- |
| Inside the section, no relocation | `call .000000012 --↓1` | The same |
| Relocation to a symbol of the file | `call .00000000A --↓2`, the next instruction | `call .000000020 --↓2`, the function `_g` |
| Relocation to a symbol of another file | `call .00000000F --↓3`, the next instruction | `call _ext`, no key |
| F6 at `_g` | `Target not found` | The call |

HIEW 8.63 does not read Mach-O files for ARM64 and
[does not recognize COFF objects](reference/hiew-8.63.md#coff-object-files)
([HDR-33](#hdr-33)), so there is nothing to compare for them.

Backspace returns, and F6 finds the same branches. In linked files nothing
changes. The tests are
[`branches_of_object_files_have_keys_inside_their_section`](../crates/hiewbie/src/terminal/branch_form_tests.rs),
[`a_call_of_another_file_shows_its_name_without_a_key`](../crates/hiewbie/src/terminal/branch_form_tests.rs),
[`a_relocation_gives_the_target_of_a_branch`](../crates/hiewbie-core/src/analysis/object_links_tests.rs),
[`branches_of_every_machine_follow_the_relocations_of_an_object_file`](../crates/hiewbie-plugin/src/tests/isa.rs),
and for eBPF at 80×25 and 100×35
[`ebpf_code_follows_jumps_and_calls_in_images_and_object_files`](../crates/hiewbie/src/terminal/extensions_tests.rs).

**In Help**, Code: A call in an object file shows the name of its target, or a key. HIEW
marks each one with --X. *Why:* The relocation table says where the call goes.

## DEC-12

**Approved by the owner on 2026-12-24** for [#972](https://github.com/stokaro/hiewbie/issues/972). Load the
[`alpha` plugin](../plugins/alpha/README.md) and open an ELF or PE file for DEC
Alpha in Code. HIEW 8.63 has no Alpha decoder. Hiewbie shows Alpha
instructions in the syntax of GNU objdump, with the profile of the newest
processor. Without the plugin nothing changes.
[`alpha_code_shows_its_rows_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25 and 100×35.

## DEC-13

**Approved by the owner on 2026-12-24** for [#973](https://github.com/stokaro/hiewbie/issues/973). Load the
[`superh` plugin](../plugins/superh/README.md) and open an ELF or PE file for
SuperH in Code. HIEW 8.63 has no SuperH decoder. Hiewbie shows SuperH
instructions in the syntax of GNU objdump, with the processor of the header and
a mark on each delay slot. Without the plugin nothing changes.
[`superh_code_shows_its_rows_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25 and 100×35.

## DEC-14

**Approved by the owner on 2026-12-24** for [#974](https://github.com/stokaro/hiewbie/issues/974). Load the
[`ebc` plugin](../plugins/ebc/README.md) and open a PE or TE image with EFI Byte
Code in Code. HIEW 8.63 has no decoder for it. Hiewbie shows the
instructions in the syntax of the UEFI Specification, with the letter `a` for an
absolute jump as well as for an absolute call. Without the plugin nothing
changes.
[`efi_byte_code_shows_its_rows_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25 and 100×35.

## DEC-15

**Approved by the owner on 2026-12-24** for [#914](https://github.com/stokaro/hiewbie/issues/914). The owner
approved IA-64 decoding itself in [H21-11](#h21-11); this entry is about the
form of its rows. Load the [`ia64` plugin](../plugins/ia64/README.md) and open
an ELF, PE or TE file for IA-64 in Code. HIEW 8.63 has no decoder for it. Hiewbie
shows a row for each slot of a bundle in the syntax of GNU objdump. The unit of
the slot is in front, as in `M ld8 r14=[r12],8`, and `;;` at the end is a stop. In a PE or TE image, Entry
in Code follows the function descriptor, as it does for PowerPC
([DEC-07](#dec-07)).
[`ia64_code_shows_a_row_for_each_slot_and_follows_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25 and 100×35.

The owner approved a row for each instruction and asked for a visible bundle
([#1250](https://github.com/stokaro/hiewbie/issues/1250)): only its first row
has an address, the bundles are apart, and the bytes do not look as if they
belonged to one instruction.

The owner approved the way to draw it on 2026-12-25. A bracket in the cell in front
of the bytes joins the rows of a bundle, so all rows of the screen show
instructions. An empty row between two bundles was the alternative. Each row starts at the
byte with the first bit of its slot, 0, 5 and 10 bytes from the start of the
bundle. The title, Goto and the name prompt use the address of the bundle plus
the slot, such as `.00401002`, as GDB and ELF relocations do.
[`ia64_code_names_an_instruction_by_its_bundle_and_slot`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks the addresses,
[`a_bundle_at_the_edge_of_the_screen_keeps_its_rows`](../crates/hiewbie/src/terminal/extensions_tests.rs)
the edges of the screen, and
[`a_bundle_keeps_its_bytes_in_edit_and_its_names`](../crates/hiewbie/src/terminal/extensions_tests.rs)
Edit and names.

## DEC-16

**Approved by the owner on 2026-12-24** for [#1170](https://github.com/stokaro/hiewbie/issues/1170).
Press Home or End in Code. HIEW 8.63 does nothing there. In hiewbie Home puts
the cursor on the first instruction of the screen and End on the last one. The
screen does not scroll. Ctrl+Home and Ctrl+End go to the start and the end of
the file, and Page Up and Page Down turn the page, as in Text and Hex. `/`
puts the current instruction on the first row.
[`home_and_end_in_code_stay_on_the_screen`](../crates/hiewbie/src/terminal/tests.rs)
checks it.

**In Help**, Code: Home and End go to the first and the last instruction of the screen.
HIEW ignores them. *Why:* They work as in Text and Hex.

## DEC-17

**Approved by the owner on 2026-12-24** for
[#1177](https://github.com/stokaro/hiewbie/issues/1177), for every architecture. HIEW 8.63
differs in each case of the table. Two later cases are not decided and have entries of
their own: a branch to memory without file bytes ([DEC-35](#dec-35)) and the data operands
of architectures with short addresses ([DEC-36](#dec-36)).

| Case | HIEW 8.63 | Decision | State |
| --- | --- | --- | --- |
| Bytes that are not an instruction | `#UD` | `#UD` when the architecture forbids it, `#UNK` when the decoder does not know it, `#TRUNC` when bytes are missing | Done in [#1246](https://github.com/stokaro/hiewbie/issues/1246); see below |
| Columns at 80 cells | Fixed, without room for some keys | Fixed for a terminal width, with room for a key; cut bytes end with `…` | Done in [#1247](https://github.com/stokaro/hiewbie/issues/1247); see below |
| Call through memory, call of an import | A key only when the cell holds the address of code in the file | Also a key to the cell with the address, with its own mark | Done in [#1252](https://github.com/stokaro/hiewbie/issues/1252); see below. The owner approved the mark `*` on 2026-12-25 and asked for a way to the cell of a known target too, done in [#1541](https://github.com/stokaro/hiewbie/issues/1541) |
| Second key of an ARM literal load with file offsets | Not shown | Shown when the value is an address in the file; each key stands next to its address | Done in [#1252](https://github.com/stokaro/hiewbie/issues/1252) |
| x64 operand with file offsets | Offset of the next instruction plus the displacement | File offset of the data, or the virtual address with a dot | Done in [#1253](https://github.com/stokaro/hiewbie/issues/1253); see below |
| Absolute x86-32 operand with file offsets | The stored address | The same as for x64 | Done in [#1253](https://github.com/stokaro/hiewbie/issues/1253); see below |
| Shift+F12 at an exported address | `Error 422` | The name is an alias, the export name stays | Done in [#1254](https://github.com/stokaro/hiewbie/issues/1254); see [H22-21](#h22-21) |
| Control characters and invalid bytes in names | Glyphs of the DOS code page | `\x01`, `\x80`, and `\\` for a backslash | Done in [#1255](https://github.com/stokaro/hiewbie/issues/1255); see below |
| Several export names for one address | The last name in the table, or the name of another function | The first name in lexical order | Done; [`exports_name_their_rows_and_near_branches`](../crates/hiewbie/src/terminal/code_names_tests.rs) checks it |

The marks for bytes that are not an instruction are the same for every decoder,
built-in or from a plugin, in Code, in the browser, in copied text and in
`--disassemble`. x86 rows for which HIEW shows `#UD`, `#UD(64)` or `#UD(lock)`
keep its text. `--disassemble` has the same marks for x86, on rows of one byte, and one
row for an instruction that the file cuts ([DEC-33](#dec-33)). AArch64 shows `#UD`
with the reason when hiewbie knows the reserved field and `#UNK` for every other
rejected word, as does a plugin that cannot tell a reserved encoding from
one that it lacks. A reason follows as a comment, as in
`#UD ; undocumented` for a NES opcode. Two kinds of rows keep their own text: an
ARM instruction of another version says which version it needs (Code writes
`unsupported:` in front of it), and an x87
encoding that only some processors have keeps its bytes and the note of the
[CPU catalog](cpu-encodings.md).
[`bytes_that_are_not_an_instruction_have_the_mark_of_their_reason`](../crates/hiewbie-plugin/src/tests/isa.rs)
checks the plugins.

The columns depend on the width of the terminal, the architecture and the length
of the addresses, not on the rows of the page. HIEW 8.63 has a 15-byte opcode
column at every width and cuts a long row at the right edge. At 80 columns
hiewbie shows 11 bytes for x86 with 32-bit addresses, 10 for ARM, Thumb and
plugins, and 9 or 8 with 64-bit addresses, so that the operands and a key fit.
From 100 columns it shows the 15 bytes of HIEW. Edit keeps HIEW's column. The owner
approved these widths on 2026-12-25 and asked that the full text of a cut row can be
reached. The [window of the row](#dec-32) has it.
When a row is still too long, the comment with the characters of a number is left
out, and in a row without a name the gap behind the mnemonic shrinks. Then its
value, its operand or its name ends with `…`, and the key stays.
[`the_columns_stay_in_place_when_keys_scroll_into_view`](../crates/hiewbie/src/terminal/code_columns_tests.rs)
and
[`long_opcodes_end_with_a_mark_and_leave_room_for_operands_and_keys`](../crates/hiewbie/src/terminal/code_columns_tests.rs)
check it at 80×25, 100×35 and 140×40.

The key of a call or a jump without a mark leads to code, and the key of another
instruction with a memory address, such as `mov eax,[000402000] --↓1`, opens the
data in Hex. As in HIEW 8.63, a call through a cell that
holds the address of code in the file has such a key and opens that code. When
the file does not tell the destination, as for an import, the key opens the cell
in Hex and has the mark `--↓1*`. When it does, the row has both keys, and the
second one opens the cell: `call d,[0004013D0] --↓2 --↓4*`. HIEW 8.63 shows only
the first one. These second keys get the last numbers of the page, so
they do not move the others. The key of `ldr r0,[000401018]` stands behind the address, and the key
of the loaded address behind the value: `--↓1 ;=00402000 --↓2`. Alt+F11 and
Alt+F1 change the text of these rows and leave their keys, as in
[ARM-07](#arm-07).
[`keys_of_x86_calls_tell_code_from_the_cell_with_an_address`](../crates/hiewbie/src/terminal/code_columns_tests.rs),
[`a_long_import_name_leaves_its_key_on_the_screen`](../crates/hiewbie/src/terminal/code_columns_tests.rs)
and
[`literal_loads_have_a_key_for_the_cell_and_one_for_an_address_in_it`](../crates/hiewbie/src/terminal/code_columns_tests.rs)
check it.

Beside file offsets, which are the view after Alt+F1, a Base and Edit, an
operand shows the file offset of its data for every architecture. HIEW 8.63 adds
the displacement of a RIP operand to the file offset of the next instruction. In
a [generated PE32+ file](reference/hiew-8.63.md#operands-beside-file-offsets)
the row `FF15CA110000` at 200h reads `call q,[0000013D0]`, which is 206h plus
11CAh, and the cell is at file offset 5D0h. HIEW keeps the stored address of an
absolute x86-32 operand. Hiewbie maps both through the sections. When the file
does not store the data, the operand has the virtual address with a dot:
``mov rax,[.1`40002300]``. The rule is for addresses that the decoder reports,
so an immediate keeps its value, and an operand that counts from a 16-bit
segment does too. In raw code with an address of its own the dot stands at each
address outside the file. In a file with an address map the map tells the offset
([#1432](https://github.com/stokaro/hiewbie/issues/1432)). In an LE or LX
program the row shows the address that the loader writes
([#1507](https://github.com/stokaro/hiewbie/issues/1507)). A plugin whose
architecture has addresses of less than 32 bits keeps its own notation: for the
target of a branch see [DEC-04](#dec-04), for data operands [DEC-36](#dec-36). The
browser and printed blocks follow the same rule.
`--disassemble` prints the file offset and the virtual address of each row, and
its operands are virtual addresses.
[ARM-08](#arm-08) has the ARM row.
[`operands_show_the_file_offset_of_their_data_beside_file_offsets`](../crates/hiewbie/src/terminal/operand_offsets_tests.rs)
and
[`a_plugin_operand_shows_the_file_offset_of_its_data`](../crates/hiewbie/src/terminal/operand_offsets_tests.rs)
check it.

A name or another string from a file has one text in every list, header window,
prompt and command-line output, and in the browser. Printable UTF-8 stays as it
is and a backslash is doubled. Each byte of anything else is `\x` and two hex
digits: control characters, bytes that are not UTF-8, and characters that are
invisible or change the direction of text. The bytes `ctl 01 80 name` give
`ctl\x01\x80name`, where HIEW 8.63 draws `ctl☺Çname`. The bytes can be read back
from the text, and filters, Goto and copied text use the same form. Names and
strings of PE resources are UTF-16, so such a character shows its two bytes in
the order of the file. The list of resource strings also shows `?` for a character
outside Windows-1252, as HIEW does. `--structures` prints the character.

A PE, TE or Mach-O name that needs more cells than its column has ends in `►`
([HDR-34](#hdr-34)).
The field for the name of a PE section keeps the characters of HIEW: each byte
has one cell with its glyph in Hex. The labels of opened files follow the rule for
names, but a Windows path keeps its single backslashes.

| Place | Test |
| --- | --- |
| Goto in six formats | [`every_format_shows_the_bytes_of_a_name_and_goto_finds_it`](../crates/hiewbie/src/terminal/file_text_tests.rs) |
| Lists of exports, imports, symbols and sections | [`every_list_of_names_shows_the_same_text`](../crates/hiewbie/src/terminal/file_text_tests.rs) |
| Mask and Info of a list | [`the_export_list_its_mask_and_info_use_the_text_of_the_name`](../crates/hiewbie/src/terminal/file_text_tests.rs), [`the_mask_of_a_list_takes_letters_outside_ascii`](../crates/hiewbie/src/terminal/file_text_tests.rs) |
| Columns of the header tables | [`wide_and_long_names_keep_the_columns_of_the_tables`](../crates/hiewbie/src/terminal/file_text_tests.rs) |
| PE resources | [`resource_names_and_strings_show_the_bytes_of_their_units`](../crates/hiewbie/src/terminal/file_text_tests.rs) |
| Header window of NetWare | [`a_refused_netware_module_shows_the_same_texts`](../crates/hiewbie/src/terminal/file_text_tests.rs) |
| Field of a section name | [`the_field_of_a_section_name_has_one_cell_for_each_byte`](../crates/hiewbie/src/terminal/pe_edit_tests.rs) |
| Browser | [`browser_lists_show_the_bytes_of_a_name`](../crates/hiewbie-web/src/session.rs) |

## DEC-18

**Approved by the owner on 2026-12-24** for [#977](https://github.com/stokaro/hiewbie/issues/977). Load the
[`mos6502` plugin](../plugins/mos6502/README.md), open a raw file with code of a
6502, press Ctrl+A in Hex, move to `mos6502.mos6502`, select the processor with C
and the address of the first byte with F4, and press Enter twice. HIEW 8.63 has no
6502 decoder. Hiewbie shows the instructions in the syntax of the manuals, as in
`LDA ($12),Y`. The rows, colors and keys are those of the other plugins
([DEC-17](#dec-17)). An absolute address of data has a key that opens the byte in
Hex, as a memory operand has in HIEW. The
[NES plugin](../plugins/nes-cartridge/README.md) uses the same decoder and has
these keys too. Without a plugin nothing changes.
[`code_of_a_6502_shows_its_rows_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25 and 100×35.

## DEC-19

**Approved by the owner on 2026-12-25** for
[#745](https://github.com/stokaro/hiewbie/issues/745). Load the
[`microcode` plugin](../plugins/microcode/README.md), open a file with control
words, go to the first one, press Ctrl+A in Hex, choose `microcode.microcode` and
press Enter. HIEW 8.63 has no decoder for such code and no decoder that needs a
file. In hiewbie the CPU row of the Decoder window says `needs a file`, and Enter
opens the one-line file name window of HIEW with the name of the argument in the
title, the folder in the lower border and F9 Files. After Enter Decode shows a row
for each record from the cursor on, with the marks, colors and keys of the other
plugins ([DEC-17](#dec-17)). Bytes in front of the first record are data rows, as
is a file without its profile. A file that the plugin does not take gives a red
window with the reason. The decoder and the file that were active before stay
active. C in the Decoder window enters another
file. Without a plugin nothing changes.
[`a_decoder_asks_for_its_file_in_the_file_name_window`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25.

## DEC-20

**Approved by the owner on 2026-12-25** for [#981](https://github.com/stokaro/hiewbie/issues/981),
from a written description. The owner was told that a digit follows a target, where
#981 says Enter, and that there was no side-by-side with HIEW 8.63. The defects
[#1358](https://github.com/stokaro/hiewbie/issues/1358) (header rows cut without a sign)
and [#1359](https://github.com/stokaro/hiewbie/issues/1359) (bank 0 at 4000h on small
cartridges) were open then and not part of the approval. Both are fixed. Load the
[`gameboy` plugin](../plugins/gameboy/README.md) and open a Game Boy cartridge in Hex
at 80×25. HIEW 8.63 has no SM83 decoder and shows such a file as bytes with file
offsets. Hiewbie shows `GB` in the title and the CPU addresses, as
[MAP-02](#map-02) decided for a file with an address map.

- Code has the syntax of Pan Docs, as in `LDH ($FF44),A` and `LD (HL+),A`. The rows,
  colors and keys are those of the other plugins ([DEC-17](#dec-17)).
- A call into 4000h to 7FFFh has a key only while a bank is selected there.
- F8 opens a gray window with the cartridge header, and F6 a cyan table of the banks,
  in the forms of [EXT-01](#ext-01) and [NES-02](#nes-02). F4 goes to the header,
  F5 to the entry in the current mode, and Enter in the table selects a bank. A `!`
  marks a wrong checksum.

Without the plugin nothing changes. The
[terminal tests](../crates/hiewbie/src/terminal/gameboy_tests.rs) check Code and both
windows at 80×25 and 100×35.

## DEC-21

**Approved by the owner on 2026-12-24** for
[#873](https://github.com/stokaro/hiewbie/issues/873) and
[#982](https://github.com/stokaro/hiewbie/issues/982), from the rows of the same bytes
with and without the plugin. Load the
[`z80` plugin](../plugins/z80/README.md), open a raw file with code of a Z80 or
8080, press Ctrl+A in Hex, move to `z80.z80` or `z80.8080`, select the processor
with C and the address of the first byte with F4, and press Enter twice. HIEW 8.63
has no decoder for these processors and shows x86 rows. Hiewbie shows the
instructions in the syntax of the Zilog and Intel manuals, as in
`LD A,(IX+05h)` and `LDA 2000h`, with the numbers of these manuals. The rows, colors
and keys are those of the [`mos6502` plugin](#dec-18). The profile `8085x` says what
an undocumented instruction does, as in `DSUB ; undocumented, HL=HL-BC`. Without the
plugin nothing changes.
[`code_of_a_z80_shows_its_rows_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
and
[`code_of_an_8085_explains_its_undocumented_instructions`](../crates/hiewbie/src/terminal/extensions_tests.rs)
check it at 80×25 and 100×35. `z80_program` in
[`pty_smoke.py`](../scripts/pty_smoke.py) replays it in a terminal and
[`web_smoke.mjs`](../scripts/web_smoke.mjs) in Chromium.

## DEC-22

**Approved by the owner on 2026-12-24** for [#992](https://github.com/stokaro/hiewbie/issues/992),
as far as it matches the rest of hiewbie and its documents. The owner saw the header
window, the list of the load addresses and Code. Load the
[`gba` plugin](../plugins/gba/README.md) and open a Game Boy Advance cartridge in Hex at
80×25. HIEW 8.63 does not know the format. It shows such a file as bytes with file
offsets, and decodes it as ARMv5 after Shift+F1 ([ARM-06](#arm-06)). Hiewbie shows `GBA`
in the title and the addresses of the cartridge from 08000000h, as [MAP-02](#map-02)
decided for a file with an address map.

- Code is the one of the built-in ARM and Thumb decoder with ARMv4T
  ([ARM-01](#arm-01) to [ARM-06](#arm-06)). Until #1523 the plugin had decoders of its own.
  [`armv4t_rows_have_the_text_of_objdump`](../crates/hiewbie/src/terminal/gba_tests.rs)
  compares about 1,500 rows with GNU objdump.
- The key of `bx pc` changes between Thumb and ARM code, and Backspace changes back. The
  title shows `ARMv4T` or `THM v4T`.
- F8 opens a gray window with the cartridge header, and F6 a cyan list of the two load
  addresses, in the forms of [EXT-01](#ext-01) and [NES-02](#nes-02). F4 goes to the
  header, F5 to the entry in the current mode, and Enter in the list gives the file the
  addresses of a cartridge or of a multiboot image. A `!` marks a wrong checksum. The
  window does not show the logo.

**Approved by the owner on 2027-01-02**, for [#1523](https://github.com/stokaro/hiewbie/issues/1523): the rows have all that the
built-in rows have. A literal load shows the loaded value and a key for it, as
[ARM-03](#arm-03) decided, F2 assembles ARMv4T, and the destination of a branch outside the file has a
dot. The instructions of a later version say `unsupported: requires ARMv5T` without the mark `#UD`.
`gba.arm` and `gba.thumb` are gone from Ctrl+A. A key whose target is already on the screen
leaves the rows where they are, as in other ARM files, while the decoders of plugins put it
on the first row.

Without the plugin nothing changes. The
[terminal tests](../crates/hiewbie/src/terminal/gba_tests.rs) check Code and both windows
at 80×25 and 100×35.

## DEC-23

**Approved by the owner on 2026-12-25** for [#978](https://github.com/stokaro/hiewbie/issues/978). Load the
[`w65816` plugin](../plugins/w65816/README.md), open a raw file with code of a Super
Nintendo or an Apple IIGS, press Ctrl+A in Hex, move to `w65816.w65816` or
`w65816.spc700`, set the address of the first byte with F4, and press Enter twice. HIEW
8.63 has no decoder for these processors and shows x86 rows. Hiewbie shows the
instructions in the syntax of their manuals, as in `LDA ($12,S),Y` and
`MOV A,!$1234+X`. The rows, colors and keys are those of the
[`mos6502` plugin](#dec-18).

The bytes of a 65C816 instruction do not say whether an immediate operand has 8 or 16
bits. C in the Decoder window selects the widths, as it selects a processor for other
decoders, and the decoder follows `REP` and `SEP` in a straight run of code. The row has
a comment with the width: `LDA #$1234 ; M16` for the selected one, and
`LDA #$1234 ; M16 by REP`. Without the plugin nothing changes.
[`code_of_a_65816_shows_the_widths_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
and
[`code_of_an_spc700_follows_calls_and_shows_the_table_of_tcall`](../crates/hiewbie/src/terminal/extensions_tests.rs)
check it at 80×25 and 100×35.

## DEC-24

**Approved by the owner on 2026-12-25** for [#983](https://github.com/stokaro/hiewbie/issues/983),
from a description of Code with and without the plugin. Load the
[`mcs51` plugin](../plugins/mcs51/README.md), open a raw 8051 image, press Ctrl+A in
Hex, move to `mcs51.8051`, select the processor with C and the address of the first
byte with F4, and press Enter twice. HIEW 8.63 has no 8051 decoder and shows x86
rows. Hiewbie shows the instructions in the syntax of the Intel manual, as in
`MOV PSW,#18h` and `JB ACC.7,0008h`, with the names of the special function
registers and of their bits. The title shows `8051`. The rows, colors and keys are
those of the [`mos6502` plugin](#dec-18). An address of the internal RAM has no key,
because it is not in the code memory that the file holds. Without the plugin
nothing changes.
[`code_of_an_8051_shows_its_rows_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25 and 100×35. `mcs51_program` in
[`pty_smoke.py`](../scripts/pty_smoke.py) replays it in a terminal and
[`web_smoke.mjs`](../scripts/web_smoke.mjs) in Chromium.

## DEC-25

**Approved by the owner on 2026-12-24** for [#990](https://github.com/stokaro/hiewbie/issues/990),
from the views of Code with and without the plugin. Load the
[`pic` plugin](../plugins/pic/README.md), open a dump of the program memory of a
PIC, press Ctrl+A in Hex, move to `pic.p16` or `pic.p18`, select the family with C
and the word address of the first byte with F4, and press Enter twice. HIEW 8.63
has no decoder for these processors and shows x86 rows. Hiewbie shows the
instructions with the names of Microchip, as in `CALL 123h ;PCLATH` and
`MOVWF 80h,ACCESS`. The rows, colors and keys are those of the
[`mos6502` plugin](#dec-18). One rule is new and beyond HIEW: the address column,
the title, the raw base and Goto `.ADDR` count words of two bytes, as the data
sheets of the PIC16 do, while file offsets and Hex stay bytes; Goto `.ADDR` in Hex
and Text of an executable, which show byte addresses, takes bytes. The data sheets and
the tools of the PIC18 write byte addresses, so its addresses here are half of
theirs; the `unit=` line of the manifest sets the unit of each decoder. Without the
plugin nothing changes.
[`code_of_a_pic_shows_word_addresses_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
and `code_of_a_pic18_steps_two_word_instructions_as_one` check it at 80×25 and
100×35.

## DEC-26

**Approved by the owner on 2026-12-25** for [#991](https://github.com/stokaro/hiewbie/issues/991),
from the views of Code with and without the plugin. Load the
[`msp430` plugin](../plugins/msp430/README.md), open a raw file with code of an
MSP430, press Ctrl+A in Hex, move to `msp430.msp430`, select the processor with C
and the address of the first byte with F4, and press Enter twice. An ELF file of
the MSP430 needs none of these steps: the flags of its header choose the
processor, and a file whose flags name none, as the compiler of TI writes it,
opens as an MSP430X. HIEW 8.63 has no decoder for this processor and shows x86
rows. Hiewbie shows the instructions in the syntax of TI, as in `MOV.B @R5+,R15`
and `CALL #0C000h`, and a repetition in the notation of GNU as, as in
`RPT #4 { RRAX R5`. TI's guide SLAU208 could only be read in quotes of a web
search. The title shows `MSP4`, the first four characters of the decoder's id. The
rows, colors and keys are those of the [`mos6502` plugin](#dec-18). A row with two
addresses of data in the file, as `MOV &0200h,&0202h` of an image that starts at 0,
has a key for each ([DEC-27](#dec-27)). Without the plugin nothing changes.
[`code_of_an_msp430_shows_its_rows_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25 and 100×35.

## DEC-27

**Approved by the owner on 2026-12-24** for [#979](https://github.com/stokaro/hiewbie/issues/979).
The owner saw Code with and without the plugin side by side. Load the
[`huc6280` plugin](../plugins/huc6280/README.md), open a raw file with code of the
PC Engine, press Ctrl+A in Hex, move to `huc6280.huc6280`, press F4, type `E000`
and press Enter twice. HIEW 8.63 has no decoder for the HuC6280 and shows x86
rows. Hiewbie shows the HuC6280 instructions, as in `TAM #$01` and
`TII $2000,$3000,$0010`. The rows, colors and keys are those of the
[`mos6502` plugin](#dec-18). A block transfer has a key for its source and a
second one for its destination, and each opens the byte in Hex. The second key of
a data address is new for the rows of plugins. Without the plugin nothing
changes.
[`code_of_a_huc6280_shows_its_rows_and_opens_both_ends_of_a_block_transfer`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25 and 100×35.

## DEC-28

**Approved by the owner on 2026-12-25** for [#985](https://github.com/stokaro/hiewbie/issues/985).
The owner saw rows of the plugin beside the x86 rows of the same bytes without it,
and a part of Code of an ELF file. The owner was also told that a digit follows a
target and Backspace returns, where #985 says Enter and return. Load the
[`m68k` plugin](../plugins/m68k/README.md), open a raw file with code of a 68000,
press Ctrl+A in Hex, move to `m68k.m68k`, select the processor with C and the address
of the first byte with F4, and press Enter twice. An ELF or Mach-O file of the family
needs no choice. HIEW 8.63 has no decoder for these processors and shows x86 rows
for such code. Hiewbie shows the instructions in Motorola syntax, as in
`move.l d0,(a0)+` and `lea ($1016,pc),a0`, with `$` before hexadecimal numbers, small
counts in decimal and the address that a PC relative operand names. The rows, colors
and keys are those of the other plugins ([DEC-17](#dec-17)). A key follows a branch, a call or a static
jump, an absolute or PC relative data address has a key that opens the byte in Hex,
and Backspace returns. A row with two such addresses in the file, as
`move.l ($c).l,($10).l`, has a key for each ([DEC-27](#dec-27)).
An instruction or addressing mode that only another processor
of the family has is `#UNK`, and an encoding that none has is `#UD`, with `line A`
or `line F` for those lines. Users of
these machines can read their code in the syntax of their tools. The text differs
in form from HIEW's x86 rows, and the plugin does not name system calls. The entry
applies to the rows of this plugin. Without the plugin nothing changes.
[`m68k_code_shows_its_rows_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
and `a_m68k_row_with_two_data_addresses_has_a_key_for_each` check it at 80×25 and
100×35.

## DEC-29

**Approved by the owner on 2026-12-25** for [#986](https://github.com/stokaro/hiewbie/issues/986), requirement
ISA-008. Load the [`pdp11` plugin](../plugins/pdp11/README.md), open a raw file with
code of a PDP-11 or a K1801, press Ctrl+A in Hex, move to `pdp11.pdp` or
`pdp11.pdphex`, select the processor with C and the address of the first byte with F4,
and press Enter twice. HIEW 8.63 has no PDP-11 decoder and shows x86 rows for a raw
file, as in the [observations on Windows x64](reference/hiew-8.63.md) of raw files; no
HIEW ran for this entry. Hiewbie shows the instructions in the syntax of MACRO-11, as
in `MOV #1000,SP` and `JSR PC,@#001012`. The numbers are octal with `pdp11.pdp`, which
is first in the list, and hexadecimal with `pdp11.pdphex`, as in `MOV #0x0200,SP`. The
owner compared the Code views of both at 80×25 in a Linux terminal, approved the entry
and chose octal as the default, so `pdp11.pdp` stays first.

The Code title has the first four characters of the decoder id, so the ids are `pdp`
and `pdphex`, with the titles `PDP` and `PDPH`: an id `pdp11` would give `PDP1`, which
names another DEC computer. The rows, colors and keys are those of the other plugins
([DEC-17](#dec-17), [DEC-18](#dec-18)). The issue says that Enter follows the `JSR`.
Enter in Code changes the view mode, as in HIEW, so the call is followed with its row
key, 1, as with the other decoder plugins.

The benefit is that code of these processors is readable and its branches and calls can
be followed. The trade-offs: the address column and the F4 base stay hexadecimal while
the operands of `pdp` are octal, MACRO-11 does not read the `0x` of `pdphex`, and Enter
does not follow. The entry is about a file for which a decoder of this plugin is chosen.
Without the plugin nothing changes. The decoder is in
[`decode.rs`](../plugins/pdp11/src/decode.rs), and
[`code_of_a_pdp11_shows_its_rows_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25 and 100×35.

## DEC-30

**Approved by the owner on 2026-12-25** for [#836](https://github.com/stokaro/hiewbie/issues/836)
(ISA-008). The owner saw text of the screens at 80×25: Code of one raw image with the
plugin beside the x86 rows of the same bytes without it, a part of the F8 table, the
question before a longer instruction and a part of the patch preview. Load the
[`avr` plugin](../plugins/avr/README.md) and open a
raw AVR firmware image that starts with `jmp`, such as the generated one of
[`avr_images.rs`](../tests/fixtures/avr_images.rs), in Hex at 80×25. Press F8, then
Enter on `RESET`. HIEW 8.63 decodes x86 and ARM and has no decoder or assembler for
AVR. No AVR file was run in HIEW for this entry. Hiewbie does this:

- The title shows `AVR`, and the offsets are Flash byte addresses, as
  [MAP-02](#map-02) decided for a file with an address map.
- F8 opens a window with the 26 vectors of the ATmega328P, their word and byte
  addresses and the instruction of each, in the forms of [EXT-01](#ext-01) and
  [NES-02](#nes-02). Enter opens Code at the vector, F4 shows its bytes in Hex and F5
  goes to the reset vector.
- Code has the rows, colors and keys of the [`mos6502` plugin](#dec-18). The names
  are those of `avr-objdump`, a target is a Flash byte address with its word address
  in a comment, and an I/O operand has its data address in a comment. In Edit a
  target is a file offset, as for every architecture, and so is a plain target typed
  in the field.
- F3, then F2 or Enter, opens the field of the built-in assembler for one AVR
  instruction. A longer instruction follows [H20-03](#h20-03) and
  [H20-04](#h20-04). A red window shows why the plugin refuses a text.

The benefit is that an AVR firmware image can be read and patched in place. One
trade-off is that another file that starts with the bytes `0C 94` gets the AVR map
and F8 table while the plugin is loaded; `analysis.set-address-map` and
`analysis.set-format-view`, each with `none`, turn them off. The map, the decoder
and the F8 table stay while those first bytes are edited. The vector names and
addresses fit the ATmega328P and are wrong for a chip with one-word `rjmp`
vectors.

The scope of this entry is the plugin. Two rules of the
[host](adr/0015-extension-contribution-points.md#address-map) that the change adds
also hold without it: over the map of any extension, each byte of a patch needs
the address that follows from the first, and an automatically chosen map stays,
with the format view of its plugin, while its signature is edited.
[`a_firmware_opens_with_its_vectors_and_its_branches_lead_back`](../crates/hiewbie/src/terminal/avr_tests.rs),
[`the_jump_to_word_2_is_followed_to_byte_4_and_back`](../crates/hiewbie/src/terminal/avr_tests.rs),
[`a_reviewed_instruction_is_one_edit_that_is_saved_and_read_back`](../crates/hiewbie/src/terminal/avr_tests.rs)
and
[`a_longer_instruction_overwrites_the_next_one_only_after_a_question`](../crates/hiewbie/src/terminal/avr_tests.rs)
check it. `avr_flash` in [`pty_smoke.py`](../scripts/pty_smoke.py) replays it in a
terminal, and a step of [`web_smoke.mjs`](../scripts/web_smoke.mjs) decodes and
assembles AVR in Chromium.

## DEC-31

**Approved by the owner on 2026-12-25** for [#989](https://github.com/stokaro/hiewbie/issues/989)
(ISA-008, FMT-010). The owner saw pictures of the screens at 80×25: Hex, Code and F8 of an
ESP32 image with the plugin beside those without it, the tables of the segments and of the
images, and Code of an ESP8266 image with an instruction that the chip lacks. The owner
was also told the two trade-offs below. Load the
[`xtensa` plugin](../plugins/xtensa/README.md) and open an application image for an ESP32
or ESP8266 in Hex at 80×25, such as the generated ones of
[`esp_images.rs`](../tests/fixtures/esp_images.rs). HIEW 8.63 knows neither the
format nor the processor. No ESP image was run in HIEW for this entry; for another raw
file it shows file offsets and x86 rows, as in the
[observations on Windows x64](reference/hiew-8.63.md). Hiewbie shows `ESP` in the title and
the load addresses of the segments, as [MAP-02](#map-02) decided for a file with an
address map.

- Code shows Xtensa instructions in the syntax of GNU objdump, as in
  `call8      .04008002C --↓2` and `l32r        a2,0x40080000 --↑1`, for the chip of the
  image. The rows, colors and keys are those of the other plugins ([DEC-17](#dec-17)).
  The title shows `XTEN`, the first four characters of the decoder's id.
- An instruction that this chip lacks has the mark of [DEC-17](#dec-17) with the missing
  option, as in `#UNK ; Windowed Register Option`.
- A file with a boot loader and a program has the addresses and the entry point of the
  program, the second image. F8, F7 or Shift+F8 select another one. The file still opens
  at its first byte.
- F8 opens a gray window with the image header, F6 a cyan table of the segments and F7
  one of the images, in the forms of [EXT-01](#ext-01) and [NES-02](#nes-02). F4 goes to
  the header, F5 to the entry point in the current mode, and Enter in a table to the
  bytes of the segment, or it shows the image. F4 in the tables and F5 in the table of the
  images open Hex, because the addresses on the screen can be those of another image. A
  `!` marks a wrong checksum.

The addresses and the syntax are those of the listings and map files that the tools for
these boards write, so users can compare both. The trade-offs: another file with the bytes
E9h at offset 0 and 40h at offset 7, for example a DOS program that starts with a jump,
gets the F8 window, and also addresses when its other fields fit an image.
`analysis.set-address-map` and `analysis.set-format-view`, each with `none`, turn them off.
A literal load has the key of its address, but not the loaded value and the key behind it, because
a decoder of a plugin gets no bytes outside the window that it decodes.

The scope of this entry is the plugin. One rule of the
[host](adr/0015-extension-contribution-points.md#address-map) that the change adds also
holds without it: a file for which a plugin has no map can get one through an edit or an
undo. Before, the plugin was stopped for the document. The
[terminal tests](../crates/hiewbie/src/terminal/esp_tests.rs) check Code and the windows
at 80×25 and 100×35, and `an_edited_header_can_take_the_addresses_and_give_them_back` the
rule.

## DEC-32

**Approved by the owner on 2026-12-27** for
[#1542](https://github.com/stokaro/hiewbie/issues/1542). The owner asked on 2026-12-25
for a way to the full text of a shortened row. HIEW 8.63 cuts a long row at the right edge.
In Decode, Ctrl+F8 `Row` or Space opens a window with the parts of the current row:
`Address`, `Offset`, `Bytes`, `Name`, `Code`, `CPU` and `Comment`. A part that the row
does not have is left out, and a long part continues on the next line. The arrow keys
scroll the window, and any other key closes it. Ctrl+F8 has no function in Decode of
HIEW 8.63. Space is there because macOS can take Ctrl+F8 for its status menus.
The browser opens the same parts in a panel with the same keys.
[`a_window_shows_the_complete_text_of_a_row`](../crates/hiewbie/src/terminal/code_columns_tests.rs)
checks it at 80×25.

## DEC-33

**Approved by the owner on 2026-12-27** for [#1530](https://github.com/stokaro/hiewbie/issues/1530)
and [#1639](https://github.com/stokaro/hiewbie/issues/1639). An instruction without all of its
bytes, at the end of the file, is one row with the bytes that are there and `#TRUNC`. This
is the same in every decoder: x86, A32, Thumb, A64 and the decoders of plugins.

| Code at the end of a file | HIEW 8.63 | Hiewbie |
| --- | --- | --- |
| x86 `21 90` | `and [eax][0],edx`, as if zeros followed | `2190 #TRUNC` |
| x86 `83 C0` | `add eax,0` | `83C0 #TRUNC` |
| A32 with 2 bytes left | The last byte in a row of its own | `0000 #TRUNC`, and the cursor on its last byte |
| x86 `0F 04`, undefined with any next byte | `#UD` | `#UD` |

HIEW shows an operand that is not in the file, and this can hide a cut file. After
Ctrl+End the last page has the rows of a walk from the start: each row begins where an
instruction can begin. x86 instructions can begin at each byte, so there the walk begins
a page before, as in HIEW. F3 and F2 with the cursor on the last byte replace the whole
last row in aligned code, and the file grows by the missing bytes. Goto still begins the
page at the exact byte, also between two instructions, so that code at an odd place can
be read. Decoders with bundles, records or addresses of several bytes keep their own rules.

The regressions are
[`every_built_in_decoder_shows_a_cut_instruction_as_one_row`](../crates/hiewbie/src/terminal/cut_row_tests.rs),
[`the_last_page_of_aligned_plugin_code_has_the_rows_of_a_walk_from_the_start`](../crates/hiewbie/src/terminal/extensions_tests.rs)
and, for the browser,
[`browser_shows_a_cut_instruction_as_one_row_and_replaces_it`](../crates/hiewbie-web/src/session.rs).

**In Help**, Code: An instruction that the end of the file cuts is #TRUNC. HIEW reads
zeros behind the file and shows an instruction. *Why:* A cut file does not look
complete.

## DEC-34

**Approved by the owner on 2026-12-27** for [#1583](https://github.com/stokaro/hiewbie/issues/1583). Open an x86
Mach-O file with symbols in Code. HIEW 8.63 shows the symbols as names
([observation](reference/hiew-8.63.md#names-comments-and-keys-in-decode)), and hiewbie
shows them by its rules for PE exports ([DEC-17](#dec-17)):

| Row | HIEW 8.63 | hiewbie |
| --- | --- | --- |
| Near call | `call _alpha`, no key | `call _alpha --↓1` |
| Near `jmp` and `jcc` | `jmp .000000050 --↓1` | `jmp _alpha --↓1` |
| Memory operand | `cmp _gCounter,5 --↓3` | `cmp d,[_gCounter],5 --↓3` |
| `mov rax` with an address, in edit | `mov rax,_alpha` | The number, as outside edit |
| Memory operand, in edit | `mov eax,[_gCounter]` | The file offset, as for PE files |
| Symbol at address 0 of an object | No name | `_start:` |
| ARM64 code | No Decode for this processor | Names on rows and branches |

The size and the brackets say what the instruction reads, and the key leads to the
destination. The assembler takes the names of the symbols in the file, so each such row
can be typed as it is shown. An imported name stands for a stub and for a pointer, and
the assembler refuses it.
[`symbols_of_a_macho_file_name_rows_branches_and_data`](../crates/hiewbie/src/terminal/code_names_tests.rs)
and
[`symbols_of_a_macho_object_name_what_its_operands_hold`](../crates/hiewbie/src/terminal/code_names_tests.rs)
check the rows.

**In Help**, Code: A call or a jump to a symbol of a Mach-O file shows the name and a
key. HIEW shows one of them. *Why:* You see where it goes and can follow it.

## DEC-35

**Approved by the owner on 2026-12-27** for [#1424](https://github.com/stokaro/hiewbie/issues/1424). Show file offsets
in Code, for example with Alt+F1, and move to a branch into memory that the file does not
store. When the file has no bytes at the destination, as
at the entry of a packed program, HIEW 8.63 shows the file offset of the next
instruction plus the displacement in Edit. That number can also be the offset of
other bytes. Hiewbie shows the whole virtual address with a dot, such as
``jmp .00000001`40002300``. The assembler field has the text of the row.
[`a_branch_without_file_bytes_keeps_its_whole_address_and_a_mark`](../crates/hiewbie/src/terminal/operand_offsets_tests.rs)
checks it.

The owner made the dot a general rule for addresses, in display and in input. Since
[#1630](https://github.com/stokaro/hiewbie/issues/1630) memory operands, AArch64 code and
the rows of plugins have it too: beside file offsets a plain number is a file offset, and
a number with a dot is an address.

**In Help**, Code: A target without bytes in the file shows its address with a dot. HIEW
shows an offset that can belong to other bytes. *Why:* The number leads to nothing
wrong, for example in a packed program.

## DEC-36

**Approved by the owner on 2026-12-27** for [#1512](https://github.com/stokaro/hiewbie/issues/1512). Show file offsets
in Code of a plugin whose architecture has addresses of less than 32 bits, such as
`mos6502`. HIEW 8.63 has no decoders of plugins. For its own decoders hiewbie shows the
file offset of the data of an operand ([DEC-17](#dec-17)). The operands of such a plugin
keep the notation and the addresses of the architecture, as the targets of its branches
do ([DEC-04](#dec-04)).

## DEC-37

**Approved by the owner on 2026-12-27** for [#1601](https://github.com/stokaro/hiewbie/issues/1601). Open a raw file of
more than 64 KiB with the 16-bit decoder, go to a near branch whose 16-bit displacement
wraps, such as `E8 00 10` at 1F005h, and press F3. The view of HIEW 8.63 shows
`call 000010008`, and its Edit shows `call 000020008`
([observation](reference/hiew-8.63.md#branches-in-16-bit-code-behind-64-kib)). The
processor goes to one of these places only, and the key of the view leads to the first
one. Hiewbie shows the number of the view in both, and the assembler takes it.
[`sixteen_bit_branches_stay_in_their_64_kib_of_a_flat_file`](../crates/hiewbie-core/src/analysis_tests.rs)
checks the destinations.

**In Help**, Code: A near branch of 16-bit code has the same target in the view and in
the edit. HIEW shows two. *Why:* The processor goes to only one of them.

## DEC-38

**Approved by the owner on 2026-12-27** for [#984](https://github.com/stokaro/hiewbie/issues/984) and
[#988](https://github.com/stokaro/hiewbie/issues/988). Load the
[`chip8`](../plugins/chip8/README.md) or the [`cosmac`](../plugins/cosmac/README.md)
plugin, open a program, press Ctrl+A in Hex, move to the decoder, select the dialect or
the processor with C and the address of the first byte with F4, and press Enter twice.
HIEW 8.63 has no decoder for these programs and shows x86 rows. Hiewbie shows
`CALL 208h` and `SE V1,05h` with the mnemonics of Cowgod's reference, and `BR 0004h` and
`SEP R3` with those of the RCA manual. The title shows `CHIP` or `1802`. The rows,
colors and keys are those of the [`mos6502` plugin](#dec-18). A skip has a key for the
instruction behind the skipped one, although its text has no address, as in the
[`pic` plugin](../plugins/pic/README.md). Without the plugins nothing changes.
[`retro_code_shows_its_rows_and_follows_calls_and_branches`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks both at 80×25 and 100×35.

## DEC-39

**Approved by the owner on 2026-12-27** for [#987](https://github.com/stokaro/hiewbie/issues/987) and
[#980](https://github.com/stokaro/hiewbie/issues/980). Load the
[`tms9900`](../plugins/tms9900/README.md) or the [`m6809`](../plugins/m6809/README.md)
plugin, open a ROM, press Ctrl+A in Hex, move to the decoder, select the processor with
C and the address of the first byte with F4, and press Enter twice. HIEW 8.63 has no
decoder for these programs and shows x86 rows. Hiewbie shows `MOV @>8300,R1` and `RT`
as the assembler of Texas Instruments writes them, and `LDA 05h,X` and
`LEAX 0C00Fh,PCR` as the Motorola manual does, with the numbers of the other plugins.
The title shows `9900` or `6809`. The rows, colors and keys are those of the
[`mos6502` plugin](#dec-18). A 6809 operand relative to the program counter has a key,
because its address is known. One in the direct page has none, because its page is in a
register. Without the plugins nothing changes. The same test as for
[DEC-38](#dec-38) checks both at 80×25 and 100×35.

## DEC-40

**Approved by the owner on 2026-12-27** for [#1706](https://github.com/stokaro/hiewbie/issues/1706).
The owner reported that HIEW confines editing to the current screen and
asked to restore free movement in hiewbie. This is the owner's observation,
without a new Windows measurement. In the native editor open Code, press F3
and move Down from the last row or Up from the first. At 80×25, Down used to
put the next instruction on row 1 and Up stopped there. Down now keeps the
caret on row 23 and Up at the top reveals one previous row. Up and Down keep
the active digit. Left and Right still move by digit and keep the instruction
visible when they cross an edge. Unsaved edits stay in place. See [DEC-41](#dec-41) for the separate page key decision. The [terminal tests](../crates/hiewbie/src/terminal/tests.rs)
cover both edges, a partially typed byte, Esc and bounded reads on a large file.

**In Help**, Code: In F3 edit, Up and Down scroll one row at the screen edges.
HIEW keeps the edit on one screen. *Why:* You can edit adjacent instructions
across a screen boundary without leaving the edit.

## DEC-41

**Approved by the owner on 2026-12-28** for [#1711](https://github.com/stokaro/hiewbie/issues/1711)
(UI-004, UI-005, EDIT-002, EDIT-003 and EDIT-011). The Windows
[HIEW 8.63 replay](reference/hiew-8.63.md#pages-in-decode) measured paging
in x86 Decode view. The owner reported a screen limit in edit. The two
page keys in edit have no separate Windows measurement. In the
[native Decode editor](../crates/hiewbie/src/terminal/code_view.rs), open
repeated `50 83 C0 01` in raw x86-32 at 80×25. Press F3, Page Down, Page
Up. The cursor now goes from 00h to 2Dh to 2Ch. Overwriting the high digit
at 2Ch with 7 moves the next page to 2Eh. Reuse recent instruction starts
only while the bytes and decoder match. Beyond that history, bounded
backward decoding can resolve ambiguous x86 bytes differently. The
[terminal tests](../crates/hiewbie/src/terminal/tests.rs) cover the changed
instruction length, Esc and repeated paging in a 16 GiB source.

**In Help**, Code: Page Down and Page Up follow instruction boundaries in
F3 edit and keep the active digit. *Why:* You can change instructions on
several screens before deciding whether to save.

## DEC-42

**Approved by the owner on 2026-12-28.** The
[HIEW 8.63 Decode viewport](reference/hiew-8.63.md#x86-decode-viewport)
on Windows x64 puts the address, bytes and operation on one line. The
hiewbie wide view gives a long address label its own line above the
instruction. Both lines show the same address, and the label begins in the
opcode byte column. This keeps the opcode
visible and uses more room for the name. The extra line takes one screen
row. The label selects the same instruction; linear movement and branch
keys still count instructions. In wide F3 edit, the caret stays on the bytes
of the instruction below the label. The classic layout uses compact rows.
The [native name tests](../crates/hiewbie/src/terminal/code_names_tests.rs)
exercise a long Mach-O symbol, the instruction at the same address, and
paging around labelled rows.

**In Help**, Code: Wide Decode shows a long label on the line above its instruction at the same address. *Why:* Read long symbols with the instruction bytes still visible.

## DEC-43

**Approved by the owner on 2026-12-28.** Wide native Decode and browser
Decode show readable Rust v0 and hashed legacy names from the binary in
symbol labels and operands. For example, a compiler name can display as
`hiew_test::decode_instruction_target`. The listing keeps at most 64 cells
per symbol, shortened in the middle to preserve its identifying suffix.
Row details and symbol lists show
the original text for copying and search. User and extension annotations
and the native classic layout use their original names.

## DEC-44

**Approved by the owner on 2026-12-28** for
[#1729](https://github.com/stokaro/hiewbie/issues/1729). HIEW 8.63 shows raw
bytes for an ARM64 Mach-O file. In wide Decode above 100 columns, native and
browser hiewbie display the complete bytes and name of each checked header
field on one row. The Inspector shows the field at the cursor and its parsed
value, with readable text and all stored bytes for Mach-O names.
Known Mach-O fields show their names, units, or flag meanings. Checked
header destinations use the existing numbered keys to open Hex and return.
The wide Decode title shows the current file-backed Mach-O segment and
section as `[__TEXT > __text]`, and the listing labels the start of the section.
This applies to Mach-O headers and commands,
ELF headers and header tables, and PE headers and section table, using file
ranges from the parser independently of the selected architecture.
The classic profile and explicit raw interpretation retain byte decoding.
F8 still opens the format's existing header view.
AArch64 uses the usual Decode color roles for registers, immediates, memory,
and return mnemonics while keeping its existing assembly spelling.

## DEC-45

**Approved by the owner on 2026-12-28** for [#1722](https://github.com/stokaro/hiewbie/issues/1722).
Wide Decode names such as `mesh::Grid::solve(int)` replace the encoded
Itanium or MSVC spelling in labels and operands. Native Classic uses the
existing symbol text. Row details keep the original spelling, and DEC-43
provides the same 64-cell limit and middle shortening.

## DEC-46

**Approved by the owner on 2026-12-28** for [#1723](https://github.com/stokaro/hiewbie/issues/1723).
Wide Decode removes one Mach-O linkage underscore and the checked x86
Windows cdecl, stdcall, or fastcall markers. An original spelling like
`_stdcall_value@8` keeps its stack-byte count in row details. The executable
header supplies the format and machine, independently of Decode mode.

## DEC-47

**Approved by the owner on 2026-12-28** for [#1724](https://github.com/stokaro/hiewbie/issues/1724).
Wide Decode can name a function and its destination operand from a checked
Go `pclntab` range in ELF, Mach-O, or PE. Names keep their package paths and
wrapper suffixes, including in files without an ordinary symbol table.

## DEC-48

**Approved by the owner on 2026-12-28** for [#1725](https://github.com/stokaro/hiewbie/issues/1725).
Wide Decode uses readable Swift stable symbols for methods and generated
metadata. The binary symbol stays available in row details. Pre-stable forms
outside the explicit Swift 4 postfix form retain their original text.

## DEC-49

**Approved by the owner on 2026-12-28** for [#1726](https://github.com/stokaro/hiewbie/issues/1726).
Linked 64-bit Mach-O metadata can name a backed implementation as
`-[Grid move:]` or its class/category equivalent. `selector move:` marks the
address of a selector reference. Message dispatch retains its existing
destination and navigation behavior.

## DEC-50

**Approved by the owner on 2026-12-28** for [#1727](https://github.com/stokaro/hiewbie/issues/1727).
Wide Decode presents valid D ABI names with module qualification and
parameters. Unrecognized or over-budget names use the stored spelling.

## DEC-51

**Approved by the owner on 2026-12-28** for [#1728](https://github.com/stokaro/hiewbie/issues/1728).
Wide Decode presents identifiable GNU Fortran module members as `mesh.solve`.
Ambiguous external names such as `solve_` retain their exact spelling.

## DEC-52

**Approved by the owner on 2026-12-28.** In DOS MZ and PE Decode view,
Shift+F8 `Reloc` opens a list of loader writes touching the current
instruction. Each row gives the type, byte range, and table record offset.
Enter opens the record in Hex and Backspace returns to the instruction.
`Banks` keeps the key where an extension address map is active, and
`Instruction relocations` remains available through Commands.

In HIEW 8.63, F6 on the generated DOS far call at 74h showed
`Target not found`. The digit next to the operand followed the call's code
destination. HIEW 8.63 leaves Shift+F8 unbound in this view. Hiewbie retains
F6 for references and adds the separate path to the loader table.

## DEC-53

**Approved by the owner on 2027-01-01.** Press Alt+L in Decode ([#1791](https://github.com/stokaro/hiewbie/issues/1791)).
The window, the key and the colors are those of HIEW 8.63. Its field takes 20 characters
there. In hiewbie it takes 80 and scrolls, because the name of a function can be longer.
Test: [`alt_l_highlights_a_text_in_every_row_of_decode`](../crates/hiewbie/src/terminal/code_columns_tests.rs).

**In Help**, Code: Alt+L takes a text of up to 80 characters. HIEW takes 20. *Why:* The name
of a function can be longer.

## EXT-01

**Approved by the owner on 2026-12-19** for item 7 of
[#957](https://github.com/stokaro/hiewbie/issues/957). Load an HXE plugin
with `contributes=format-view@2`, such as
[`header-fields`](../examples/plugins/header-fields/README.md), and press F8
on a file it claims. HIEW 8.63 has no format views from extensions. Hiewbie
drew the pages in its 74-column Extensions window, with the summary and a
line of key hints as prose in the last two rows. Decision: extension format
views look and behave like the built-in ones. This is the standard for every
format-view extension:

- The pages take HIEW's header list, the component of the F3 lists and of
  [HDR-01](#hdr-01): magenta, 72 columns, no title, screen rows minus 8,
  lower-centered, the selected row white on black.
- A row is its offset as `00000000: ` and the plugin's own text, with the
  plugin's columns and colors (in colors readable on magenta). A row without
  an offset is indented by the same ten cells. A row that opens a child page
  ends in `►`.
- No row is cut without a sign. Text past the right edge ends in `→`, text
  scrolled past the left edge starts with `←`, and Left and Right scroll.
- The summary, the plugin's message or an error is on the status row; F3
  Edit and F8 are on the key bar, and no row explains the keys.
- Up, Down, PgUp, PgDn, Home, End, Enter, Esc, the mouse, F3 forms and
  reviews, and resizing work as before.

The [extension tests](../crates/hiewbie/src/terminal/extensions_tests.rs)
keep the cells and colors at 80×25 and 100×35, the status row, a click, the
child page, the F3 review and the cut marks.

**In Help**, Extensions: A plugin can show the windows of a file format on F8. *Why:*
HIEW 8.63 has no such extensions.

## EXT-02

**Approved by the owner on 2026-12-23** for
[#875](https://github.com/stokaro/hiewbie/issues/875). Open the F8 screens of
[`nes-cartridge`](nes-cartridges.md) and of
[`header-fields`](../examples/plugins/header-fields/README.md). HIEW 8.63 opens
F8 only for the formats that it knows, and no module can add one. A HEM module can show
a menu, a prompt, a message or a text window while it runs. The plugin names a window form of HIEW for each of
its screens, and these rules hold for all of them:

- A value of a field is asked in HIEW's one-line prompt and a choice in its
  cyan value list.
- An error of the plugin is a red window that the next key closes, not a line
  on the status row.
- Enter on an ordinary row of `header-fields` goes to its bytes. Left and Right
  do not scroll these rows; a cut row still ends in `→`.
- The review lists the changed bytes under the plugin's own two lines. Its key
  bar has `1Help`, `5Allow` and `8Deny`, as every extension edit. Keys typed
  before the review was on the screen do not answer it.
- Esc leads out of every screen after 16 presses in a row at the latest,
  whatever the plugin answers.
- F1 opens a list of the keys on every screen, the Flags window and the value
  lists included.
- F3 `Edit` is dimmed in the NES assets list until a profile is loaded.
- After an applied edit the title shows `FWO` and the format name `NES`, as for
  an executable.
- An installed plugin that supports the open file loads with it. A cartridge
  has the name `NES`, its CPU addresses and 2A03 code from the first screen
  ([#1215](https://github.com/stokaro/hiewbie/issues/1215)). The rest of the
  extension directory loads with the first F8, F11, F1 or Ctrl+A list.
- In the code of an extension's decoder a followed branch puts its target on the
  first row, and the return key restores the previous rows, as HIEW does for x86.

## EXT-03

**Approved by the owner on 2026-12-24** for [#742](https://github.com/stokaro/hiewbie/issues/742). Load the
[`microcode` plugin](../plugins/microcode/README.md), move the cursor to the first
control word, choose **Microcode** in F11 and then a profile file. HIEW
8.63 has no decoder for control words. A HEM module can show lines of text there in a
gray window ([measured](evidence/hem/window-scroll-hiew-863.json)), with a cursor line
and without a position or an effect of Left and Right. Hiewbie shows the words in the
result window that every HXE extension uses. Its rows start with their file offset. A row has the number
of the record, its bytes and its operations with `|` between those that run at the
same time. Enter goes to the bytes, F5 `Next` and F6 `Prev` turn the pages, and a
word without a rule has the mark `#UNK`, as an unknown instruction has in Code.
Without the plugin nothing changes.
[`a_microcode_listing_leads_to_its_words`](../crates/hiewbie/src/terminal/extensions_tests.rs)
checks it at 80×25.

## EXT-04

**Approved by the owner on 2026-12-30** for [#1650](https://github.com/stokaro/hiewbie/issues/1650).
Open the [sample host ELF](../tests/fixtures/gpu/cuda-host.elf) in Hex at
80×25. HIEW 8.63 shows host bytes and has no HXE image list. In hiewbie,
select **CUDA fatbin** in F11. On row `CB0`, Enter shows the stored bytes
at `CF0` in that file. Pressing `o` and then Enter opens an independent
read-only document at offset zero. The title shows `CF0+45A` and
`Logical RO` for the compressed image, or `Slice RO` for a direct slice.
F8 now shows the child's ELF. Backspace retraces jumps in the image first,
then restores the host and the selected row. The key `x` still extracts a
separate copy. No global key changes. The
[terminal](../crates/hiewbie/src/terminal/extensions_tests.rs)
test `fatbin_member_returns_through_child_history_to_the_same_parent_row`
and [Chromium replay](../scripts/web_smoke.mjs) follow the same kernel.

## EXT-05

**Approved by the owner on 2026-12-30** for [#1757](https://github.com/stokaro/hiewbie/issues/1757).
Open the [Hopper sample](../tests/fixtures/gpu/sass-sm90.cubin) at B70h
in an 80×25 terminal. HIEW 8.63 offers raw bytes and no SASS profile.
In hiewbie, load the optional NVIDIA SASS extension and choose `sass.sm90`
with Ctrl+A. The regular Decode view shows `@P1 BRA`. Down advances to
B80h. Up and the number beside the branch take you to AF0h. Backspace
returns to B70h. The CUBIN directory closes on Enter and keeps Decode
when the selected decoder covers the chosen kernel. Unrecognized slots
remain bytes. No new mode, key binding or disassembly dialog is needed.
In the wide layout the [existing Inspector](#wide-08) shows the first
block at AF0h within its 48-byte limit. At B90h it stops after the
branch at C10h. The cursor and jump history stay in the main listing.
The [terminal test](../crates/hiewbie/src/terminal/extensions_tests.rs)
`sass_steps_and_follows_a_cubin_branch_in_the_main_decode_view` and
[Chromium replay](../scripts/web_smoke.mjs) exercise this path.

## MAP-01

**Approved by the owner on 2026-12-17.** Load an HXE plugin with `contributes=address-map@2`, such as
[`banked-map`](../examples/plugins/banked-map/README.md), open a file that its
map applies to, and hold Shift in Hex or Code at 80×25. HIEW 8.63 has no
address maps from extensions and leaves Shift+F8 unbound in these views. The
candidate labels slot 8 of the Shift bar `Banks` only while a map applies, so
other files show the bar as before. Shift+F8 opens a centered list, 54 cells
wide, with the close mark `[x]` above its top right corner:

```text
╔════════════ BNK1 CPU (banked-map.cpu) ═════════════╗
║ Slot 0  Switchable                                 ║
║  *    0  Bank 0                   1010+1000        ║
║       1  Bank 1                   2010+1000        ║
║ Vectors                                            ║
║    .F008  NMI                                      ║
║    .F000  RESET            entry                   ║
║    .F008  IRQ                                      ║
╚════════════════════════════════════════════════════╝
```

The title is the plugin's address-space name and `<plugin>.<id>`. Each slot
has a heading with its number and name, then one row per bank with `*` at the
shown bank, the bank number, the plugin's bank name and its file offset and
length. The vectors follow with their dotted address, name and `entry`. The
selection starts on the shown bank and skips the headings; Up, Down, Page Up,
Page Down, Home, End, the mouse and Enter work as in the other lists. Enter on
a bank shows it in its slot and hints `Slot 0 shows bank 1`; Enter on a vector
goes to it; Esc closes. The decision covers the Shift bar label, the list and
its row texts.

## MAP-02

**Approved by the owner on 2026-12-17.** In the same state, without holding Shift, look at Hex and Code.
HIEW 8.63 shows file offsets for a file that it does not recognize. The
candidate shows the plugin's addresses instead, as for a PE image: Hex shows
`.0000F000` for the first byte of the fixed bank, and Code shows `0000F000`
with branch targets such as `JSR         $8000 --↑1`. Bytes outside the map, such as
the 16-byte header, keep their file offsets in Hex and are data rows in Code
with the comment `; not in the address map of BNK1 CPU`, or `; Switchable
bank 0 is not selected` for a bank that its slot does not show. F5 Goto
refuses a dotted address outside the map with `address 4000 is not in the
address map of BNK1 CPU (banked-map.cpu)`. The decision covers the mapped
addresses of a file that no built-in format claims and these comments and
messages.

## VIEW-01

**Approved by the owner on 2026-12-17.** Load an HXE plugin with `contributes=format-view@2`, such as
[`header-fields`](../examples/plugins/header-fields/README.md), open a file
that its view applies to, and press F8 in Hex at 80×25. [EXT-01](#ext-01)
replaced the box below, and [WIN-03](#win-03) removed the keys lines. HIEW 8.63 has no format
views from extensions; its F8 shows only its own executable information. The
candidate opens the plugin's header page in the box that extension results
already use, 74 cells wide, with the close mark `[x]` above its top right
corner:

```text
╔══════════════════════════════ Extensions ══════════════════════════════╗
║ 00000000 Magic           HDF1                                          ║
║ 00000004 Version         1                                             ║
║ 00000005 Flags           00000101                                      ║
║ 00000006 Load address    8000                                          ║
║ 00000008 Title           DEMO                                          ║
║ 00000018 Region          Europe                                        ║
║ 0000001C Payload length  0020                                          ║
║ 0000001E Checksum        02D1 correct                                  ║
║          Flag bits                                                     ║
║          Checksum                                                      ║
║                                                                        ║
║ HDF1 header, version 1                                                 ║
║ Enter goes to the address | F3 Edit | Esc returns                      ║
╚════════════════════════════════════════════════════════════════════════╝
```

Rows with a range start with its file offset; Enter goes there, as in other
extension views. A row without an offset that the plugin marks with `P`, such
as *Flag bits*, opens a child page: on it the keys line says `Enter opens the
page`. The child page replaces the rows in the same box, and Esc returns to
the page before it with the same row selected; Esc on the header page closes
the box:

```text
╔══════════════════════════════ Extensions ══════════════════════════════╗
║ 00000005 Bit 0     Payload checksum  set                               ║
║ 00000005 Bit 1     Read-only         clear                             ║
║ 00000005 Bit 2     Debug build       set                               ║
║ 00000005 Bits 3-7  Reserved          zero                              ║
║                                                                        ║
║ Flags 00000101                                                         ║
║ Enter goes to the address | Esc returns                                ║
╚════════════════════════════════════════════════════════════════════════╝
```

The view applies only where an address map would (MAP-02): to a file that no
built-in format claims and that matches the plugin's signature, or to any file
after `analysis.set-format-view` names the plugin. Other files keep F8 as
before. The browser shows the same rows in its extension panel, a child-page
row ends with `· opens the page`, and the close button reads **Esc Back** on a
child page. The decision covers F8 opening the plugin's pages, child-page rows
and their keys line, and Esc returning to the parent page.

## VIEW-02

**Superseded by [EXT-02](#ext-02) on 2026-12-23 by the owner's decision.** In the same state, select *Load address* and press F3. HIEW 8.63
has no fields from extensions. The candidate labels F3 `Edit` in the function
bar and in the keys line of a page that has editable fields, in place of
`Mark`, which these pages do not offer. F3 opens a form, 62 cells wide:

```text
╔════════════════════════ Extensions ════════════════════════╗
║ HDF1 header: the new value of a field                      ║
║ Load address: 2 bytes at 00000006, uint-be                 ║
║ Now: 8000                                                  ║
║ New: 8000                                                  ║
║ Enter a hexadecimal number, or decimal with the suffix t   ║
║ Enter asks the extension | Esc returns                     ║
╚════════════════════════════════════════════════════════════╝
```

The first typed character replaces the value. A choice
field shows `New: < Europe >` and the hint `Left and Right choose a value,
4 of 4`. Enter passes the value to the plugin, and its proposal opens the
review that other extension edits already use:

```text
╔════════════════════════ Extensions ════════════════════════╗
║ HDF1 header proposes changes                               ║
║ 3 bytes in 2 ranges, 00000006-0000001E                     ║
║ 00000006: 80 00 → 12 34                                    ║
║ Load address changed; the checksum follows it              ║
║                                                            ║
║ F5/F8 decide until unload; Alt+F5/Alt+F8 save the decision ║
║ Applied bytes stay pending until F9 saves; Ctrl+Z undoes   ║
╚═Enter applies once | F5 Allow | F8 Deny | Esc discards═════╝
```

After Enter or F5 the page stays open and shows the new values, with
`Staged 3 changed bytes; F9 saves, Ctrl+Z undoes` in place of the plugin's
message. Esc in the review discards the proposal and returns to the page. A
value that does not fit the field, or one the plugin refuses, shows the
reason and changes nothing. In the browser, **F3 Edit** opens the same form
with **Ask the extension**, and the review keeps the page. The decision covers
the F3 label, the form and the page staying open after a reviewed change.

## PIX-01

**Approved by the owner on 2026-12-18.** Load an HXE plugin with `contributes=pixels@1`, such as
[`tile-pixels`](../examples/plugins/tile-pixels/README.md), open a file that
its view applies to, and run `extension.tile-pixels.tiles` from the F1 command
index in Hex at 80×25. HIEW 8.63 has no pixel views and no views from
extensions. The candidate opens a resident view (ADR 0013) in a window over the
document while it has the focus, as the byte map does. Since 2027-01-01 it has the
frame and the function bar of a HIEW list:

```text
╔═════════════════════════════ PXT1 tiles ═════════════════════════════╗
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║                                                                      ║
║                                                                      ║
║                                                                      ║
║                                                                      ║
║                                                                      ║
║                                                                      ║
║                                                                      ║
║ Cell 0,0 = 0  FO 00000008                                            ║
╚══════════════════ PXT1: 3 1-bit and 4 2-bit tiles ═══════════════════╝
 1Help   2       3       4       5       6       7       8       9      10
```

Each character shows two cells with the upper half block `▀`: the upper cell
in the foreground color, the lower cell in the background color, from the
plugin's palette in 24-bit color. Here the grid has 32 by 18 cells, four
8-by-8 tiles in a row. The cell under the cursor is drawn black or white,
whichever stands out from its color. Below the grid are the cell line
`Cell <x>,<y> = <index>  FO <offset>` (`no bytes` for a cell without bytes,
`No cells` for an empty grid). The plugin's message or `<width> x <height>
cells` is in the lower border. The arrows move by a cell, PgUp
and PgDn by a page, Home and End to the ends of the row; a click selects a
cell and the wheel moves two rows. Enter or a double click goes to the first
byte of the cell's tile and gives the keys to the editor, or says `This cell
has no bytes`. Other printable keys go to the plugin. Tab and Esc work as in
other resident views. At 96 columns or wider the view stays beside the bytes,
36 cells wide. The browser draws the grid on a canvas in its resident panel,
with a frame round the selected cell and the cell line under it.

The view opens only where an address map would (MAP-02): for a file that no
built-in format claims and that matches the plugin's signature. Otherwise the
Commands index says `PXT1 tiles does not apply to this file; see
analysis.set-pixel-view`. `analysis.set-pixel-view` with `<plugin>.<view>`
opens it for any file, and `none` keeps pixel views closed. The decision
covers the half-block grid, the cursor cell, the line under the grid, its
keys and the opening rule.

## PIX-02

**Approved by the owner on 2026-12-18.** In the same state, select pixel 2,0 and press `0`. HIEW 8.63 has
no edits from extension views. The plugin answers with the changed bytes and
the grid as it would be. At 80 columns the review that other extension edits
use opens over the editor:

```text
╔════════════════════════ Extensions ════════════════════════╗
║ PXT1 tiles proposes changes                                ║
║ 1 byte in 1 range, 00000008-00000008                       ║
║ 00000008: 3C → 1C                                          ║
║ 1-bit tile 0, pixel 2,0: 1 to 0                            ║
║                                                            ║
║ F5/F8 decide until unload; Alt+F5/Alt+F8 save the decision ║
║ Applied bytes stay pending until F9 saves; Ctrl+Z undoes   ║
╚═Enter applies once | F5 Allow | F8 Deny | Esc discards═════╝
```

Since [WIN-01](#win-01) the review is an ordinary question: it asks `Apply the
changes`, takes Y or Enter, and names F5 and F8 on the function bar only.

At 96 columns or wider the view stays beside the review and already shows the
changed pixel, with `Cell 2,0 = 0`. Enter, F5, F8, Alt+F5 and Alt+F8 decide as
in VIEW-02; each closes the review and returns to the view, which shows the
result in its lower border:

```text
╔═════════════════════════════ PXT1 tiles ═════════════════════════════╗
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║                                                                      ║
║                                                                      ║
║                                                                      ║
║                                                                      ║
║                                                                      ║
║                                                                      ║
║                                                                      ║
║ Cell 2,0 = 0  FO 00000008                                            ║
╚═══════════ Staged 1 changed byte; F9 saves, Ctrl+Z undoes ═══════════╝
 1Help   2       3       4       5       6       7       8       9      10
```

Esc discards the proposal; the grid and the plugin's message from before
return, with `Changes discarded; the document is unchanged` until the next
key. After F5 the next proposals apply without a review. Each applied proposal
is one undo step. In the browser the extension panel shows the proposal with
**Apply**, **Allow**, **Deny**, **Always**, **Never** and **Esc Discard**, the
view shows the proposed grid until the decision, and closing the panel
discards. The decision covers the review over the editor at 80 columns, the
proposed grid beside it, and the return to the view with its message.

## PIX-03

**Approved by the owner on 2026-12-18.** In the same state, let the plugin fail on a key, for example with
a trap. HIEW 8.63 has no extension views that can fail. The view keeps its
last grid, its lower border shows the reason, keys do nothing and no byte
changes:

```text
╔═════════════════════════════ PXT1 tiles ═════════════════════════════╗
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀                                     ║
║                                                                      ║
║                                                                      ║
║                                                                      ║
║                                                                      ║
║                                                                      ║
║                                                                      ║
║                                                                      ║
║ Cell 2,0 = 3  FO 00000008                                            ║
╚═════════════════════ Extension: module trapped ══════════════════════╝
 1Help   2       3       4       5       6       7       8       9      10
```

After Esc closes the view, the command does not open it again for this
document; the Commands index says `tile-pixels.grid stopped for this
document: module trapped`. Unloading and loading the plugin again, or
opening another file, clears the stop. The decision covers the stop for the document and its
message.

## F11 catalog comparisons

These [paired observations](evidence/extension-discovery.md#f11-comparison)
start in Hex at byte 4 at 80×25 and 100×35. The owner decided each entry on
2026-12-18 in [#667](https://github.com/stokaro/hiewbie/issues/667) after
seeing the paired views. The cell tests are in
[`f11_catalog_tests.rs`](../crates/hiewbie/src/terminal/f11_catalog_tests.rs).

### F11-01

**Approved by the owner as a hybrid on 2026-12-18.** F11 in HIEW opens a list
of HEM modules only. Hiewbie keeps its combined list of bundled operations,
HXE entries and HEM rows in HIEW's window. The window is 70 cells wide and four
rows shorter than the terminal, two rows from the top, centered. It is cyan
(30h) with its frame inset by two columns and one row, and `[x]` (38h) at the
top right. A shadow (03h) falls two columns right and one row down. At 80×25
the frame covers columns 7 to 72 and rows 3 to 21; at 100×35 columns 17 to 82
and rows 3 to 31. A loaded entry has a bullet in the first column of its row
and its name three columns later. The bottom frame shows the extension
directory, or the HEM folder without one. The title stays ` Extensions `,
because the list holds more than HEM modules. The regression is
[`f11_01_the_catalog_uses_the_hiew_window_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/f11_catalog_tests.rs).

### F11-02

**Approved by the owner as a hybrid on 2026-12-18.** Down moves the selected
row (0Fh) and leaves the others 31h, as in HIEW. Hiewbie keeps its one-line
description of the selection in the bottom three rows of the same frame: a
divider, the description or the last message, and the line about HEM modules.
Without the helper program this line says `HEM helper is not installed`, a text
that the owner approved on 2026-12-23, and F6 Info has the full reason. The
divider says how many entries F5 would show. A [long HEM outcome](evidence/extension-discovery.md#f11-comparison)
uses the filename and shorter wording in that same row when needed. An
ellipsis marks any remaining cut. The regressions are
[`f11_01_the_catalog_uses_the_hiew_window_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/f11_catalog_tests.rs)
and [`the_extension_catalog_footer_stays_outside_the_selectable_list`](../crates/hiewbie/src/terminal/extensions_tests.rs).

### F11-03

**Declined by the owner on 2026-12-18.** The proposal kept F6 Forget, which
removes saved decisions and private data with one key. Hiewbie now follows
HIEW: F6 opens a read-only Info box for the selected entry, 66 cells wide,
centered, gray (70h), four rows taller than its lines, with the entry name as
its title. It shows the file, name, version and ID, the description, the input
and traits, the decisions, the first half of the SHA-256 and the last result;
for a HEM module the loader status, budgets, resident state and last result.
Forget moved into the box as F8, offered for an extension that keeps decisions
or data, and asks first: only Y forgets. The regressions are
[`f11_03_info_is_a_read_only_box_over_the_list_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/f11_catalog_tests.rs),
[`f11_03_forget_needs_info_f8_and_y`](../crates/hiewbie/src/terminal/f11_catalog_tests.rs)
and [`a_saved_decision_survives_restart_and_unload_until_f6_forgets_it`](../crates/hiewbie/src/terminal/extensions_tests.rs).

### F11-04

**Declined by the owner on 2026-12-18.** The proposal kept F8 Unload, which
removed the row. Hiewbie now follows HIEW: F9 unloads the selected local
extension or HEM module and its row stays without the bullet. F9 is dimmed on a
bundled row and on a row that is not loaded, and says why when pressed. The
regressions are
[`f11_04_and_f11_05_hidden_unload_and_load_keep_the_row`](../crates/hiewbie/src/terminal/f11_catalog_tests.rs)
and [`f11_03_the_bar_dims_unload_and_load_where_they_do_nothing`](../crates/hiewbie/src/terminal/f11_catalog_tests.rs).

### F11-05

**Declined by the owner on 2026-12-18.** The proposal kept F2 for a path and F5
Rescan in place of HIEW's F10 Load and F5 Hidden. Hiewbie now follows HIEW: F10
loads the selected entry that is not loaded from its file, and F5 shows or hides
the entries that are not loaded, keeping the selection on its entry. Files that
did not load and HEM modules that cannot run here count as not loaded. The
regressions are
[`f11_04_and_f11_05_hidden_unload_and_load_keep_the_row`](../crates/hiewbie/src/terminal/f11_catalog_tests.rs)
and [`the_extension_directory_loads_in_name_order_and_rescans`](../crates/hiewbie/src/terminal/extensions_tests.rs).

**Accepted by the owner on 2026-12-18 as additive keys:** F2 Path loads a
binary `.hxe` from a path, and F4 Rescan reloads the extension directory and
reads the HEM folder again. HIEW leaves both slots empty in this window. F3
Follow keeps its slot.

### F11-06

**Resolved.** F11 then Esc restores the editor grid in both programs. The
earlier record showed the reported console position one column apart at 80
columns. At 8b35b903, and again with the hybrid window at 571fa60b,
hiewbie reported (79,24) before F11 and after Esc, and both programs
restored all 2,000 cells; the shift did not reproduce. See the
[measurement](evidence/extension-discovery.md#f11-comparison).

### F11-07

**Approved by the owner on 2026-12-19 as an improvement over HIEW.** HIEW
8.63 loads every module in its folder at startup, so F6 Info shows the
registration before anything runs. Hiewbie finds the modules at startup
without running their code. F6 on a module that has not registered in this
session loads it for its registration: the same grant as a run (F5 once or
Alt+F5 always, which grants this file for later runs and loads and never
loads it at startup), the same helper and sandbox, and the same Load dialog
with its stages and Esc. Loading runs the module's load and registration
code; nothing calls its entry point. The consent says so. Its title is
`Load HEM module X to retrieve metadata?` and its bar reads
`F5 load once | Alt+F5 always allow this file | F8 or Esc cancel`, so that
Alt+F5 does not read as a promise to run the module. Info then shows HIEW's
rows with the short name as the title. Hiewbie keeps the registration for
the session, separately from how the last run ended, and shows it again at
once while the file's SHA-256 is the same; a changed file loads again. F8 or
Esc in the consent, or Esc while it loads, still opens Info with what is
known without loading.

On 2026-12-19 the owner also asked to keep four facts apart and never to call
a module loaded after a declined load or after its helper ended. The first
version had one `State:` row that read `loaded` for a module offered in F11,
even next to a note that it was not loaded. Info now has a row for each:
`Discovery:` (`offered`, `withdrawn with F9; F10 offers it again`, or
`cannot run here`), `Metadata:` (`registered; cached until the file
changes`, or `not retrieved:` and why: the load failed, loading was declined,
loading was canceled, the helper did not start), `Resident:` (whether a
helper holds the module now), and `Last result:` or `Load error:`. The native
Windows helper and the portable runtime behave the same.
The regressions are
[`info_loads_a_module_for_its_registration_after_the_same_grant_as_a_run`](../crates/hiewbie/src/terminal/hem_tests.rs),
[`info_shows_a_cached_registration_in_hiews_rows_and_the_diagnostics`](../crates/hiewbie/src/terminal/hem_tests.rs),
[`info_names_discovery_metadata_residency_and_result_apart`](../crates/hiewbie/src/terminal/hem_tests.rs)
and, with the generated fixture through both helpers in Windows CI,
[`info_registers_the_fixture_once_and_keeps_the_counters_of_its_last_run`](../crates/hiewbie/src/terminal/hem_tests.rs);
see the [measurement](evidence/extension-discovery.md#hem-module-info).

**In Help**, Extensions: A HEM module starts only after you allowed its file. HIEW loads
each module at the start. *Why:* A module can change the file and the system.

### F11-08

**Approved by the owner on 2026-12-19 as an improvement over HIEW.** HIEW's
Info shows `Hem address:` with eight hexadecimal digits, where it loaded the
module in its own process. Hiewbie shows two rows in its place.
`Preferred base:` is `ImageBase` from the module's PE header, read without
loading it, so it shows before the first run. `Last load address:` is where
the native Windows helper mapped the image at the last load, for a run or
for Info. Because the helper ends after each run, the value says
`(historical)`, or `(its resident helper keeps it loaded)` for a module that
stays loaded for a console hook; it is never shown as a current address.
Either row is `N/A` when hiewbie does not know it. The helper protocol
(version 11) reports the address with the registration.

The portable runtime labels the row `Emulator load address:`, as the owner
chose on 2026-12-19 (option A): the address is a guest address inside the x86
interpreter. Since #1041 the runtime maps a module and its peers at their
preferred bases, as Windows does for a free range, when the guest address
space (`hem.portable.address_space_bytes`) reaches them: XorBlock shows
`26000000`, Sample2 `22000000` and PeEntryPointHere `2A000000`, as in HIEW.
All 37 qualified artifacts load at their preferred bases under the built-in
policy. Windows can still place a module marked for ASLR elsewhere (Hashes
2.00 at `75350000` in one native run), while the interpreter keeps its
`ImageBase` (`10000000`). With an address space no larger than the allocation
budget, every image is relocated into the budget, so the row shows a low
address such as `00A16000`. The regressions are
[`diagnostics_name_the_address_runtime_and_dep_state`](../crates/hiewbie/src/terminal/extensions/catalog.rs),
[`info_shows_a_cached_registration_in_hiews_rows_and_the_diagnostics`](../crates/hiewbie/src/terminal/hem_tests.rs),
[`info_registers_the_fixture_once_and_keeps_the_counters_of_its_last_run`](../crates/hiewbie/src/terminal/hem_tests.rs),
`generated_fixture_registers_through_the_portable_runtime`,
`generated_fixture_loads_at_its_preferred_base_only_within_the_ceiling` and
`guest_memory_holds_preferred_images_above_the_budget` in
`hiewbie-hem-portable`.

### F11-09

**Approved by the owner on 2026-12-19 as an improvement over HIEW.** HIEW's
Info shows `Memory stat: balance +0, reallocs 0`. Hiewbie counts the HEM SDK
memory calls of each module (GetMemory, FreeMemory and ReallocMemory) in the
gateway that both helpers share, and keeps the counts of the last run after
its helper ends. It keeps HIEW's row, where the balance is allocations less
frees, and adds `SDK memory:` with the allocations, frees, live blocks and
bytes, and the peak of live bytes. The row says that it counts HEM SDK
calls only, not process memory: retrowin32's guest heap, the helper's own
allocations and the resident set are not in it. Before a run, or after a run
that ended without counts, both rows read `N/A`. The regressions are
[`memory_calls_count_for_the_calling_module`](../crates/hiewbie-hem/src/gateway.rs),
[`a_ledger_counts_a_foreign_free_without_going_negative`](../crates/hiewbie-hem/src/gateway.rs),
[`info_shows_a_cached_registration_in_hiews_rows_and_the_diagnostics`](../crates/hiewbie/src/terminal/hem_tests.rs),
and the fixture XOR run in
[`info_registers_the_fixture_once_and_keeps_the_counters_of_its_last_run`](../crates/hiewbie/src/terminal/hem_tests.rs),
one 4096-byte buffer allocated and freed through both helpers.
[`xorblock_from_f11_xors_the_block_with_the_entered_mask`](../crates/hiewbie/src/terminal/hem_tests.rs) checks
HIEW's `balance +0, reallocs 0` for the real XorBlock in the portable runtime.

### F11-10

**Approved by the owner on 2026-12-19 as an improvement over HIEW.** For a
module that registers no entry point, such as the SDK sample `Sample TWO`,
HIEW keeps the registration rows and ends with `Load error:  No entrypoint`.
Hiewbie treats a module with a Hem2Hem gate and no entry point as a peer,
not a failure: both helpers register it, report it as peer-only with its
registration (`PeerOnly` in protocol version 11), and unload it. Info shows
the short name, about lines, versions, modes, kinds and
`Hem2HemGate: Present`, then
`Direct execution: unavailable (Hem2Hem-only module)`,
and keeps `Last result:`. Enter loads it and says in the list that other
HEM modules call it through Hem2Hem, without running anything; `--run-hem`
says so and points to `--hem-peer`. `Load error:` is kept for a load or
registration that failed.

DEP has a row of its own for every module, which the owner chose on
2026-12-19 as a diagnostic improvement over HIEW, which shows none. It
reports the policy that the helper process had, not a guess from the PE
mark: the native helper asks Windows (`GetProcessDEPPolicy`) after the load,
including a load that failed, and reports `Enabled`, `Disabled (legacy
compatibility)` when it turned DEP off for a module without the
NX-compatible mark, `Disabled (system policy)`, or `Unknown` when Windows
does not say. Before a load the row reads `Unknown`. The portable runtime
interprets x86 and has no DEP, so its row reads `N/A (emulated x86
execution)`; the consent says `no DEP-equivalent protection` and does not
claim that DEP is off or on. The native consent says what the helper will
do for this load. Protocol version 11 carries the state with the
registration and with a failed load. The regressions are
[`diagnostics_name_the_address_runtime_and_dep_state`](../crates/hiewbie/src/terminal/extensions/catalog.rs),
[`an_undefined_dep_state_is_malformed`](../crates/hiewbie-hem/src/wire.rs),
[`info_shows_a_peer_only_module_with_its_registration_and_no_load_error`](../crates/hiewbie/src/terminal/hem_tests.rs),
[`a_hem2hem_only_fixture_registers_as_a_peer_and_runs_nothing`](../crates/hiewbie/src/terminal/hem_tests.rs)
through both helpers in Windows CI,
`a_hem2hem_only_fixture_loads_as_a_peer_and_is_not_invoked` in
`hiewbie-hem-portable` and
[`a_hem2hem_only_module_registers_and_does_not_run_alone`](../crates/hiewbie/tests/hem_cli.rs).

### F11-11

**Approved by the owner on 2026-12-19 as an improvement over HIEW.** A module
that registers every file kind fills the `Type(s):` row; HIEW writes it
through the right frame and the next label spills over the left frame of the
row below. Hiewbie treats the decoding and the layout separately. The
decoding follows the SDK's `hem.h`: HIEW's twelve names in HIEW's order, then
`TE` (10000h, SDK 0.52) and `TE64` (20000h, SDK 0.53), for which HIEW shows
nothing; every other set bit outside the modes and the block flag shows as
its value, such as `0x00000020`. The SDK defines no Hem2Hem kind bit: the
gate is a registration field and has its own row. A labeled row too long for
the box continues on the next rows under its value, broken between tokens.
The box grows with its rows up to the screen; a taller box keeps its last
row for its position, such as `Rows 2-20 of 21; ↑/↓ scroll`, and scrolls with Up, Down,
PgUp, PgDn, Home and End. Both helpers report the same flags, so both show
the same rows. The regressions are
[`info_wraps_type_rows_inside_the_frame_and_scrolls_a_tall_box`](../crates/hiewbie/src/terminal/hem_tests.rs) at
80×25 and 100×35 with the Hashes mask 3FFDFh and unknown bits, and
[`every_sdk_file_kind_has_one_name`](../crates/hiewbie/src/terminal/extensions/catalog.rs),
[`the_hashes_mask_names_every_kind_in_hiews_order`](../crates/hiewbie/src/terminal/extensions/catalog.rs),
[`undefined_bits_show_as_their_values`](../crates/hiewbie/src/terminal/extensions/catalog.rs) and
[`labeled_rows_continue_under_their_value`](../crates/hiewbie/src/terminal/extensions/catalog.rs).

### F11-12

**Approved by the owner on 2026-12-27.** In Hex at offset 4 on the 80×25
[reference fixture](evidence/extension-discovery.md#f11-comparison), HIEW
8.63 on Windows x64 lists HEM modules on F11 and leaves F2 empty. On the
same fixture in the macOS ARM64 terminal, F11, F2 and the path of a library
add a row marked Native SDK. Enter shows the path and SHA-256 and asks
whether to run the library once with the user's OS permissions. N returns
to the list. The next Enter asks again. Y runs the library in a worker and
opens its report in Info. The example received the 124 bytes from offset 4
to the end of the fixture. The file stayed unchanged.

The decision covers only manually added Native SDK libraries in the native
catalog, their label, one authorization per invocation and the Info report.
It grants no standing permission to load code. See the [implementation](../crates/hiewbie/src/terminal/extensions/native.rs),
[PTY replay](../scripts/replay_native_plugin_f11.py) and [#1701](https://github.com/stokaro/hiewbie/pull/1701)
for EXT-003 and EXT-004 under [#253](https://github.com/stokaro/hiewbie/issues/253).

**In Help**, Extensions: F11, F2 adds a Native SDK library. Enter asks before
each run and Info shows the result. HIEW 8.63 lists only HEM modules.
*Why:* Native code runs with your OS permissions.

### F11-13

**Approved by the owner on 2027-01-01.** Put `hemkeys.ini` into the HEM folder and press F11 and a letter
([#1793](https://github.com/stokaro/hiewbie/issues/1793)). The format, the place of the letter in
the row and the run are those of [HIEW 8.63](reference/hiew-8.63.md#letters-for-hem-modules).
Hiewbie differs in three places:

- The same file in the extension directory gives letters to plugins.
- HIEW stops at each wrong line with a window such as `HemKeys.ini (line 4): Key collision`.
  Hiewbie opens the list at once and has the first message under it, with the number of the others.
- A line that fits no file gets a message too. What HIEW does then was not tested.

Tests: [`a_letter_runs_the_module_as_enter_on_its_row_does`](../crates/hiewbie/src/terminal/hem_tests.rs),
[`a_letter_runs_an_installed_plugin`](../crates/hiewbie/src/terminal/extensions_tests.rs).

**In Help**, Extensions: hemkeys.ini in the folder of a plugin gives it a letter after F11. HIEW does so for HEM
modules only. *Why:* One key runs the plugin that you use most.

### F11-14

**Approved by the owner on 2027-01-01**, for [#254](https://github.com/stokaro/hiewbie/issues/254). HIEW 8.63 shows the fields of the formats
that it knows, and the HEM module Kiewtai adds formats that were compiled into it. In hiewbie the plugin `ksy`
reads a `.ksy` description from a file. It knows a [part of the Kaitai Struct
language](../plugins/ksy/README.md#what-a-description-can-have), and another key in a description is an error with its line. Its
view stays beside the editor:

```text
 00000000:  50 41 52 43-01 00 02 00 ╔══════════════ Fields ══════════════╗
 00000010:  ...                     ║ 00000000 parcel                    ║
                                    ║ 00000000   magic = 50 41 52 43     ║
                                    ║ 00000004   version = 1             ║
                                    ║ 0000000B   items = 2 elements      ║
                                    ║ 0000000B     items[0]: item        ║
                                    ║ 0000000B       code = note (1)     ║
                                    ╚═════════════ 21 rows ══════════════╝
```

A view with parsed fields opens at the smallest field with the byte at the cursor and follows the cursor. Other
views open at their first row, as before. Tests:
[`parser_fields_tests.rs`](../crates/hiewbie/src/terminal/parser_fields_tests.rs).

**In Help**, Extensions: The plugin ksy shows the fields of a .ksy description beside the editor. HIEW has no reader for
such files. *Why:* A format needs a description and no new program.

### F11-15

**Pending**, for [#253](https://github.com/stokaro/hiewbie/issues/253). HIEW 8.63 lists the `.hem` files of its folder.
Hiewbie also lists a library of that folder that is a module built from source for this system. The row and
its run are those of an original module:

```text
 •  xor-mask.so (HEM · Rebuilt)
```

The question before the first run says `It was built for this system. A process of its own loads it with your
rights and does not contain it`. F5 runs it once, Alt+F5 always runs this file, and Esc cancels. Tests: the PTY
scenario `rebuilt_hem_modules` in [`pty_smoke.py`](../scripts/pty_smoke.py).

## H21 header comparisons

The owner decided each entry on 2026-12-18 in
[#667](https://github.com/stokaro/hiewbie/issues/667) and kept hiewbie's
behavior in all eight. Where HIEW guesses from doubtful data, hiewbie refuses
to follow it. The [generated workflows](evidence/legacy-header-workflows.md)
identify the reference probes and regressions. These entries preserve
existing byte and navigation contracts.

### H21-01

**Approved by the owner on 2026-12-18.** In Hex on a compact LINK 4 NE with a 34h or 36h segment
table, F8 in HIEW reads an OS byte of 20h from the descriptor. Keep the
candidate's missing-field display so the adjacent segment bytes cannot
be mistaken for OS metadata. See the [compact field cases](format-records.md#ne).

### H21-02

**Approved by the owner on 2026-12-18**, who noted that using the standard
alignment is more sensible than jumping to an invalid address. In Hex, F8
then F5 on a short LINK 3 NE with no alignment word leads to 5h or 6h in
HIEW. Keep the documented 512-byte default and 204h entry in the candidate.
A different choice also moves the data segment. The regression is
`early_ne_replay_keeps_flag_cells_and_loader_records_independent`.
The owner asked to confirm 512 against the old NE specification. Microsoft's
[Appendix K of The MS-DOS Encyclopedia](https://msarchive.pcjs.org/mspl13/msdos/encyclopedia/appendix-k/)
lists offset 32h as "Alignment shift count (0 is equivalent to 9)", and
segment offsets are shifted left by that count. Microsoft KB
[Q65122](https://jeffpar.github.io/kbarchive/kb/065/Q65122/) (Windows SDK 3.0
and 3.1) gives the same word as the log2 of the segment sector size,
"default 9". A shift of 9 is 512 bytes. Neither source describes a header
that ends before 32h, so applying the default when the word is absent is
hiewbie's choice, not a documented rule. See [NE](format-records.md#ne).

### H21-03

**Approved by the owner on 2026-12-18.** On an allocation-only NE segment, F8, F6 and Enter in HIEW
select file offset zero. Keep the candidate's selection and explanation
so an unbacked segment cannot appear to start at the DOS signature.
See `ne_header_keys_browse_exact_segments_and_skip_unbacked_targets`.

### H21-04

**Approved by the owner on 2026-12-18.** On the reordered LE image, follow Run from F8 Export.
HIEW shows 90h from file offset 410h. Keep the mapped C3h at 1410h
to inspect the actual export. See the [paired export replay](evidence/hiew-8.63-windows-linear-headers.json).

### H21-05

**Approved by the owner on 2026-12-18.** From F8 on the [LE and LX page controls](format-records.md#linear-executables-le-and-lx),
Entry and object navigation in HIEW can land on nominal physical bytes or
offset zero for unresolved pages. Keep raw descriptors accessible and
require a checked mapping or a separate read-only logical view. Affected
users can inspect packed storage without editing expanded bytes.
See `linear_entry_refusal_keeps_mapped_origin_and_navigation_history_in_hex_and_code`.

### H21-06

**Approved by the owner on 2026-12-18.** From a mapped Hex position, follow an NE export or Mach-O
header target and press Backspace. HIEW can remain at the destination.
The candidate uses KEY-004 to recover the origin, including its mode.
This also affects the next table selection. See the [H21 observations](reference/hiew-8.63.md)
and `macho_header_keys_reach_the_header_load_commands_and_segments`.

### H21-07

**Approved by the owner on 2026-12-18.** In Hex, press F8 then F5 on the generated NLM with a packed
marker or an unsupported version. HIEW displays EXE controls and selects
EOF. The candidate invents no entry. It first kept its raw diagnostic
there; since [HDR-05](#hdr-05) it opens the NetWare window with the
version in red. F5 Entry, F4 Unload and F6 Exit, whose procedures lie in
the code image, stay gray and the status row says why; the payload keys,
which reach file offsets, work when their stored range checks. See
`truncated_and_unsupported_netware_headers_keep_the_netware_window`.

### H21-08

**Approved by the owner on 2026-12-18.** Repeat F8 then F5 on a 129-byte v4 NLM prefix. HIEW displays
the NetWare header and reaches EOF. Keep raw access without following a
truncated header. See `h21_netware_entry_exit_autoload_and_shared_payloads`.

## PE machines and the held Shift layer

The owner decided these entries on 2026-12-18 in
[#889](https://github.com/stokaro/hiewbie/issues/889) after seeing the
paired views. H21-16 and SHIFT-03 came from the Shift+F1 replay and were
decided later the same day. The owner also approved [H21-17](#h21-17)
on December 18.
The [paired captures](evidence/hiew-8.63-windows-screen-differences.json)
use the images of [`pe_header_edits.rs`](../tests/fixtures/pe_header_edits.rs)
at 80×25 and 100×35. The summary rows themselves match; see
`summary_names_machines_like_hiew` and `held_shift_layers_match_hiew` in the
[cell tests](../crates/hiewbie/src/terminal/pe_edit_tests.rs).

### H21-09

**Approved by the owner on 2026-12-18.** Open `machine-1c4.exe`,
`machine-aa64.exe` or `machine-200.exe` in Hex. HIEW first shows a 48×5
alert, `Machine 01C4 is not support` with the machine in four hex digits,
and Escape closes it. It does so for every measured machine except 14Ch,
8664h, 1C0h and 1C2h. Hiewbie opens the file without an alert. The alert
reports only the missing x86 or ARM decoder, and the next entries cover the
decoders that hiewbie uses instead.

### H21-10

**Approved by the owner on 2026-12-18.** In the same files press Enter. For
1C4h HIEW decodes 32-bit x86 and the title reads `a32`. For AA64h it decodes
64-bit x86 with `a64`. Hiewbie decodes Thumb with `THM` and AArch64 with
`A64`, from the machine field, so the listing shows the code that the
machine runs. Shift+F1 switches to x86 of the same width
([SHIFT-02](#shift-02)), and Ctrl+A selects any decoder.

### H21-11

**Approved by the owner on 2026-12-18**, who asked for IA-64 decoding as
well. [#914](https://github.com/stokaro/hiewbie/issues/914) tracks it. In
`machine-200.exe` press Enter. HIEW decodes 64-bit x86 with `a64`. With the
[`ia64` plugin](../plugins/ia64/README.md) hiewbie decodes the bundles
([DEC-15](#dec-15)). Without it hiewbie shows the raw byte list with the "Code
unavailable" note, F6 DatRef in Hex is gray instead of active, and Ctrl+A
selects x86-64 explicitly.

### H21-16

**Declined by the owner on 2026-12-18.** Open `machine-1c0.exe`, which the
[replay script](../scripts/windows_screen_comparison.ps1) writes from
`sections-32.exe` with machine 1C0h, and press Enter. Both programs decode
ARM without an alert. HIEW titles it with the width, `a32`, as it does for
x86. The proposal named the decoder, `ARM`. Hiewbie now follows HIEW:
automatic ARM decoding is titled `a32`, and after Shift+F1 both show x86-32
with `a32`. ARM chosen with Ctrl+A keeps `ARM`, and a chosen ARM version
keeps its name, such as `ARMv6` or `ARMv6T2`. The regression is
[`h21_16_automatic_arm_keeps_the_width_in_the_title`](../crates/hiewbie/src/terminal/pe_edit_tests.rs).

### H21-17

**Approved by the owner on 2026-12-18**, consistent with [H21-10](#h21-10). Change the machine word of `sections-32.exe` at 84h to 1C2h
(THUMB) and press Enter. HIEW opens it without an alert and decodes ARM with
`a32`: `4D5A0000 andeq r5,r0,sp,asr #20`. Hiewbie decodes Thumb with `THM`,
`4D5A ldrh r5, [r1, r1]`, from the machine name, as it does for 1C4h in
[H21-10](#h21-10). Shift+F1 switches it to x86-32. This was an exploratory
capture at 80×25 and is not in the replay.

### H21-19

**Approved by the owner on 2026-12-18** as an improvement over HIEW. Open
`machine-aa64.exe` and press F8. HIEW 8.63 has no name for AA64h in its
machine list and shows `Machine (43620)` in the summary. Hiewbie shows
`Machine ARM64`, the name that the ELF and Mach-O headers and the TE window
([TE-01](#te-01)) use, so one machine has one name everywhere. Other
machines that HIEW does not list stay decimal in parentheses, such as
`(452)` for 1C4h, and the F2 machine picker keeps HIEW's list. The
regressions are `summary_names_machines_like_hiew` in the
[PE cell tests](../crates/hiewbie/src/terminal/pe_edit_tests.rs) and
`te_header_names_machines_that_hiew_reads_as_mz` in the
[TE cell tests](../crates/hiewbie/src/terminal/te_header_tests.rs).

### SHIFT-01

**Approved by the owner on 2026-12-18.** Press F3 in Hex or Decode and hold
Shift. HIEW shows an empty bar, and Shift+F3 does not insert bytes. Hiewbie
shows `Insert` in slot 3 and Shift+F3 opens its insertion count, so bytes
can be inserted without leaving edit. The
[structural confirmation replay](../scripts/pty_smoke.py) uses it with a
pending digit.

### SHIFT-02

**Declined by the owner on 2026-12-18.** The proposal kept the `DisAsm`
caption on a key that opened the decoder list. Hiewbie now follows HIEW:
Shift+F1 in Decode keeps the x86 width and switches the instruction set at
each press. On a 32-bit image x86-32 becomes ARM, and on a 16-bit raw file
x86-16 becomes Thumb. The title keeps the x86 width, such as `a32`. The
next press restores the decoder that the first replaced, whether automatic
or chosen. Hiewbie also switches its own ARM decoders back: Thumb (1C4h)
and ARM (1C0h) to x86-32, AArch64 (AA64h) to x86-64. In Hex, Text and edit,
Shift+F1 stays blank and inert. The decoder list stays on Ctrl+A. Ctrl+F1
follows HIEW on both sides: it selects each width of the current set once,
x86 16, 32 and 64 or ARM 16 (Thumb) and 32, and then returns to the
automatic width. Shift+F1 starts that count again, and a chosen x86 64
becomes ARM 32. The regressions are
[`shift_f1_toggles_x86_and_arm_in_decode_like_hiew`](../crates/hiewbie/src/terminal/pe_edit_tests.rs),
[`shift_f1_restores_an_explicit_decoder_and_ctrl_a_keeps_the_list`](../crates/hiewbie/src/terminal/pe_edit_tests.rs)
and [`ctrl_f1_visits_each_width_and_returns_to_automatic_like_hiew`](../crates/hiewbie/src/terminal/pe_edit_tests.rs).

### SHIFT-03

**Approved by the owner on 2026-12-18.** Open `sections-64.exe`, press Enter and then Shift+F1. HIEW
has no 64-bit ARM decoder and decodes Thumb, but it advances eight bytes per
row: the row at `.40000000` shows `4D5A000000000000` and decodes only
`ldrh r5,[r1,r1]` from the first two, and the six bytes after each Thumb
instruction are never decoded. Hiewbie decodes the same Thumb instructions
and advances by their length, two or four bytes, so no byte is skipped.
See `shift_f1_toggles_x86_and_arm_in_decode_like_hiew`.

## Mach-O header window

Captured on 2026-12-18 for [#957](https://github.com/stokaro/hiewbie/issues/957)
with generated Mach-O files at 80×25 and 100×35. Hiewbie draws HIEW's
header window, Flags view and LdCmd list
([evidence](evidence/hiew-8.63-windows-macho-header.json)). The entry below
covers files that HIEW does not open.

### MACHO-01

**Approved by the owner on 2026-12-18.** Open a thin Mach-O whose CPU type
is not x86 or x86-64, such as ARM64, and press F8. HIEW 8.63 refuses the
file with `Macho cputype 0100000C is not support` and shows raw bytes.
Hiewbie parses the file and draws the same header window. The CPU row names
the `CPU_TYPE_` constant of `<mach/machine.h>` without its prefix (`ARM`,
`ARM64`, `ARM64_32`, `POWERPC`, `POWERPC64`, `MC680x0`, `MC98000`, `HPPA`,
`MC88000`, `SPARC`, `I860`), or the value in hex. The Machine row shows the
subtype in hex, because HIEW's only subtype names, `I386_ALL` and
`LIB64|I386_ALL`, belong to x86. Hiewbie keeps these names, so that an ARM64
header reads like an x86 one. See
`macho_header_names_cpus_that_hiew_does_not_open`.

**In Help**, Headers: Mach-O files for ARM64 have their window on F8. HIEW refuses them
and shows raw bytes. *Why:* These are the programs of a Mac of today.

## ELF header window

Captured on 2026-12-18 for [#957](https://github.com/stokaro/hiewbie/issues/957)
with generated ELF files at 80×25 and 100×35. Hiewbie draws HIEW's header
window and opens its tables over it
([evidence](evidence/hiew-8.63-windows-elf-header.json)). The entries below
cover files that HIEW does not open as ELF.

### ELF-01

**Approved by the owner on 2026-12-18.** Open an ELF file whose machine is
not Intel 386, x86-64 or ARM, such as AArch64, and press F8. HIEW 8.63
shows `Machine 00B7 is not support` before the first screen. After a key
dismisses it, the file keeps ELF addressing, F8 opens the ELF window with
Machine `(183)` and F3 lists Machine as `00B7/(183)`
([list evidence](evidence/hiew-8.63-windows-header-lists.json); the first
capture pressed F8 while the message was open and recorded no window).
Hiewbie shows no message and draws the same header window. The Machine row names the machine in the style of HIEW's
names: `SPARC`, `MIPS`, `PowerPC`, `PowerPC64`, `S/390`, `SPARC V9`,
`IA-64`, `AArch64`, `RISC-V` and `LoongArch`. Other values appear in decimal
in parentheses, as HIEW shows an unknown type. Hiewbie keeps the window and
these names. See
`elf_header_opens_machines_and_byte_orders_that_hiew_does_not`.

### ELF-02

**Approved by the owner on 2026-12-18.** Open a big-endian ELF file of
either class and press F8. HIEW 8.63 reads the file as MZ and shows the DOS
header fields. Hiewbie parses it as ELF. Decision: the ELF header window
with `Big endian` in Data encoding and the values read in the file's byte
order. See `elf_header_opens_machines_and_byte_orders_that_hiew_does_not`.

**In Help**, Headers: A big-endian ELF file has the ELF window on F8. HIEW shows the
fields of a DOS header. *Why:* The values are the ones of the file.

## Header lists

Captured on 2026-12-19 for [#957](https://github.com/stokaro/hiewbie/issues/957)
at 80×25 and 100×35. F3 in the ELF, Mach-O, NE, LE, LX, NetWare and DOS
windows opens HIEW's header list, the engine of the PE list, with HIEW's
rows, name lists and editors
([evidence](evidence/hiew-8.63-windows-header-lists.json)). The differences
follow decisions recorded elsewhere: F9 Update stages the list as one edit
([H21-12](#h21-12), [H21-20](#h21-20)), and a read-only document keeps F3
gray, where HIEW also wrote a file with the Windows ReadOnly attribute. A
big-endian ELF or Mach-O header, which HIEW does not open ([ELF-02](#elf-02)),
lists the same rows with the values in the file's byte order. Hiewbie's
reviewed field prompt moved from F3 in the window to F3 in the H field list
([HDR-01](#hdr-01)), which also lists the optional NetWare fields that HIEW's
list leaves out. The list tests keep the cells:
[header_list_tests.rs](../crates/hiewbie/src/terminal/header_list_tests.rs).

## Header windows that HIEW lacks

These decisions for [#957](https://github.com/stokaro/hiewbie/issues/957)
cover windows that HIEW 8.63 does not have. Each one uses the layout of the
nearest HIEW window, measured at 80×25. The
[Mach-O evidence](evidence/hiew-8.63-windows-macho-header.json) records the
Mach-O windows, and the ELF and TE evidence files record the others.
COM-01 and NES-02 follow the general rule at the top of this register.

### COM-01

**Approved by the owner on 2026-12-19** for item 5 of
[#957](https://github.com/stokaro/hiewbie/issues/957). Open a file with
`--dos-com` (or `analysis.set-dos-com`) and press F8. HIEW 8.63 has no COM
interpretation. It reads a `.com` file as raw bytes, and F8 shows its MZ
window over the first 40h bytes, which hold program code
([FK-19](#fk-19)). Hiewbie showed its generic window with key hints as
prose. Decision: a COM window with the frame, place, colors and key bar of
HIEW's MZ window. Its rows describe how DOS loads the program:

- Program size: the file length.
- Mapped bytes: the bytes up to the end of the segment, at most FF00h.
- Bytes past the segment: the bytes that the segment cannot hold.
- First address, Last address and CS:IP, relative to the program segment
  prefix (`PSP:0100`), because DOS chooses the segment at run time.
- Entry file offset: the file offset of PSP:0100.

F5 Entry goes to file offset 0. An empty program shows `none` for its
addresses and entry, and F5 stays gray. A program longer than FF00h ends at
PSP:FFFF, with the rest counted as bytes past the segment; nothing wraps.
The [COM window tests](../crates/hiewbie/src/terminal/com_window_tests.rs)
keep the cells, colors and keys at 80×25 and 100×35, and the empty, 1-byte,
FF00h, FF10h and 20000h programs.

### NES-02

**Approved by the owner on 2026-12-19** for item 8 of
[#957](https://github.com/stokaro/hiewbie/issues/957). Open an iNES or NES
2.0 cartridge and press F8. HIEW 8.63 has no NES format and shows its MZ
window over the first 40h bytes. Hiewbie draws the cartridge header in the
frame, colors and place of HIEW's PE window (70×16 with a divider), with
2Flags, 3Edit, 4GoHdr, 5Entry, 6Banks, 7Tiles, 9Assets and 10Dir. Decision:
keep that window as it is. Later NES changes belong to
[#263](https://github.com/stokaro/hiewbie/issues/263) and
[#875](https://github.com/stokaro/hiewbie/issues/875). The general rule at
the top of this register comes from this decision. The regression is
[`nes_dialogs_match_the_863_pe_cell_roles_at_both_widths`](../crates/hiewbie/src/terminal/nes_tests.rs).

### MACHO-02

**Approved by the owner on 2026-12-18.** Open a universal Mach-O, press F8,
then S. HIEW 8.63 lists the members in a 51-column chooser (`Offset Size
Align Cputype CpuSubtype`) only before the first screen and cannot change
the member later. Hiewbie shows the members as prose in the 76-column
window. Decision: open HIEW's member table over the selected member's
header, with that member selected. Enter switches members and returns to the
header; Esc returns without a change. CPU names follow MACHO-01.

The table takes HIEW's frame, 51 columns, the title, the row format and
colors: the selected row's text in 0Fh with one 30h cell on each side, the
other rows in 31h. An alignment above 99999 shows as a power of two, such as
`2^20`. S in a file without members reports that and keeps the header. The
[table tests](../crates/hiewbie/src/terminal/header_table_tests.rs) keep the
cells at 80×25 and 100×35, Enter and Esc.

### MACHO-03

**Approved by the owner on 2026-12-19.** Open a file that starts with
`CAFEBABE`, the magic of a universal Mach-O and of a Java class file, and
press F8. HIEW 8.63 reads it as a class file, with its raw view and its MZ
window, when the member count is zero, or when the count is nine or more
and the first member ends past the end of the file
([measurements](reference/hiew-8.63.md#universal-mach-o-and-java-class-files)).
Otherwise it lists the members and checks one only when it is chosen.
Owner's decision, verbatim: "Distinguish Universal Mach-O from Java class
files using structural validation rather than blindly copying HIEW's
member-count heuristic. For recognized Universal Mach-O files, display the
member table even when no member is usable. Mark missing values with `??`,
invalid values in red, and retain parser diagnostics. Do not silently
reinterpret damaged Universal Mach-O files as raw data. Document
intentional differences from HIEW and add regression tests for ambiguous
CAFEBABE signatures."

Hiewbie reads the file as a Java class when the word at offset 6, the
class file's major version, is 45 to 255, the constant pool count at 8 is
not zero, and the first constant pool tag at 10 is a valid tag. In a
universal file these bytes are the low half of the member count and the
first member's CPU type, whose third byte is zero for every Mach-O CPU
type, and no tag is zero. So a file whose first member row holds a CPU type
is universal whatever its count, and a count below 45 is never a class
file. A missing byte does not count against the class file.

Differences from HIEW: a universal file with a member count of zero, or
with nine or more members of which the first ends past the end of the
file, keeps the universal reading. When no member has a header to read,
F8 opens the [MACHO-02](#macho-02) table alone, with `??` for missing bytes,
failing values in red and the parser's message on the status row; Enter
says why a member is not read, and Esc closes the table to the view. A
class file follows [FK-19](#fk-19). See
`a_universal_file_with_no_member_to_read_opens_its_member_table`,
`a_java_class_file_opens_the_raw_mz_window` and the core tests
`java_class_files_are_not_universal_mach_o` and
`ambiguous_cafebabe_files_read_as_universal_when_a_member_row_is_stored`.

### MACHO-04

**Approved by the owner on 2026-12-19** ("Yes, same rule"). Open a
universal Mach-O, press F8 or S for its member table, and Enter on a member
whose offset plus 80h reaches the end of the file. HIEW 8.63 shows the
alert `Offset out file` over the table, which stays
([measurements](reference/hiew-8.63.md#further-alerts-on-opening-a-damaged-file)).
Hiewbie showed only its parser's message. Decision: HIEW's alert in HIEW's
cells over the table under HIEW's condition; any key closes it, and hiewbie
then reads the member as before, with its parser's message on the status
row. Difference from HIEW: a file that HIEW reads as raw data and hiewbie as
universal ([MACHO-03](#macho-03)) shows the alert on Enter too. See
`enter_on_a_damaged_universal_member_shows_hiews_alert_over_the_table` and
the core test `enter_on_a_universal_member_alerts_only_on_damage`.

### MACHO-05

**Approved by the owner on 2026-12-19** ("Only real damage"). Enter on a
universal member whose first four bytes, as a little-endian double word,
are not FEEDFACEh or FEEDFACFh. HIEW 8.63 shows `Macho magic %08X is not
support` and then its raw view. Decision: the alert, as in
[MACHO-04](#macho-04), for a member that has no Mach-O magic at all; the
table stays and the status row gives hiewbie's message. Difference from
HIEW: a big-endian member (HIEW shows `Macho magic CFFAEDFE is not
support`) shows no alert, because hiewbie reads both byte orders.

### MACHO-06

**Approved by the owner on 2026-12-19** ("Only real damage"). Enter on a
universal member for any CPU but x86 and x86-64. HIEW 8.63 shows `Macho
cputype %08X is not support`, with the CPU type of the member's header:
0100000Ch for ARM64, 0000000Ch, 0200000Ch and 00000012h for the others it
was given. Difference from HIEW: no alert. Hiewbie reads these members and
decodes ARM, AArch64 and the others it supports; the alert reports a limit
of HIEW and no damage.

### MACHO-07

**Approved by the owner on 2026-12-19** ("Only real damage"). Open a
universal Mach-O with more members than the screen has rows minus 8 (17 at
80×25). HIEW 8.63 shows `nfat_arch out rows`. Difference from HIEW: no
alert for a count that hiewbie accepts; its table scrolls up to 64 members.
A larger count stays red with the parser's message, as before.

### TE-01

**Approved by the owner on 2026-12-18.** Open a TE image for x86-64, ARM or
AArch64 and press F8. HIEW 8.63 reads such a file as DOS MZ fields. Hiewbie
shows the generic window. Decision: HIEW's TE window, rows and value columns
(53×13 at 13,6), with the machine named as in the PE summary (`AMD64`,
`ARM`, and `ARM64` per [H21-19](#h21-19)) and F5 Entry and F6 ObjTbl in the
footer. The [TE evidence](evidence/hiew-8.63-windows-te-header.json) records
HIEW's i386 window and ObjTbl.

### TE-02

**Approved by the owner on 2026-12-18.** Open a TE image whose machine
hiewbie does not know and press F8. HIEW 8.63 reads it as DOS MZ fields.
Decision: the TE-01 window with the machine in decimal in parentheses, as
HIEW shows an unknown TE subsystem.

### HDR-01

**Approved by the owner on 2026-12-18.** In any header window press Alt+F4
Fields. HIEW has no such page; its nearest window is the ELF field editor on
F3 (72×19 at 4,3). Hiewbie lists `Name = value FO offset+size` lines under
two lines of key hints. Decision: the field editor layout, `offset: name
value/decimal`, sorted by offset, with 64-bit values split by a backquote.
Enter follows the field's bytes and F3 edits the selected field. The
[table tests](../crates/hiewbie/src/terminal/header_table_tests.rs) keep
the Mach-O cells at 80×25 and 100×35 and the file order for ELF, TE and
Mach-O objects.

### HDR-02

**Approved by the owner on 2026-12-18.** In a header window press Alt+F6
Region. HIEW's nearest window is the Mach-O section table, a 70-column table
over the header. Hiewbie lists the regions as prose. Decision: the same
table over the header, with name, memory address and size, file offset and
size, and protection columns. Enter follows the selected range. The
[table tests](../crates/hiewbie/src/terminal/header_table_tests.rs) keep
the ELF and Mach-O cells at 80×25 and 100×35.

### HDR-03

**Approved by the owner on 2026-12-18.** In a header window press G. Hiewbie
opens "Image file ranges" with a line of key hints over the ranges.
Decision: the HDR-02 table with start, size and kind columns. F2 Block marks
the selected range (B still works) and Enter follows its file bytes. The
same tests keep the Mach-O and PE cells.

### HDR-04

**Approved by the owner on 2026-12-18.** Press Ctrl+A. HIEW's nearest window
is the F4 Select mode chooser (25×5, cyan). Hiewbie opens a 76-column window
with two lines of key hints and the decoder engine and version on each row.
Decision: the chooser frame with the decoders as rows, a divider, and the
endian, raw, raw base, ARM revision and CPU settings as label and value
rows. The settings move to the footer as F2 Endian, F3 Raw, F4 Base, F5
ArmRev and F6 CPU; the letter keys keep working. Engine versions move to
Help.

The window is 34×18 and lower-centered by HIEW's mode window rule, so its
frame starts at row 5 at 80×25 and row 10 at 100×35. The selected row is
0Fh, the other decoder rows 31h, the frame and settings 30h. Endian shows
the inferred order after `auto`, as the old window did. When the screen is
too short, the decoder rows scroll and the settings stay. An extension's
decoder ([DEC-01](#dec-01)) shows its id with the extension's name on the
right. The [table tests](../crates/hiewbie/src/terminal/header_table_tests.rs)
keep the cells at 80×25 and 100×35, the colors, the keys and the Help rows.

### HDR-05

**Approved by the owner on 2026-12-19** for item 6 of
[#957](https://github.com/stokaro/hiewbie/issues/957), implemented in
[#1037](https://github.com/stokaro/hiewbie/issues/1037). Open a file whose
signature names a format but whose header fails to parse, such as a TE cut to
39 bytes, and press F8. HIEW 8.63 draws its window for the format from the
stored bytes and reads the missing bytes as zero; F5 and F6 still work.
Hiewbie showed its generic window with the parser's message. Decision: the
format's own HIEW window over a tolerant reading, with three deliberate
differences from HIEW:

- A byte past the end of the file shows as `??`, never as zero. A value with
  some bytes stored is incomplete (`00002040[??000038]`); one with none is
  all `??`.
- A stored value that fails its own check (an extent that overflows 32 bits,
  a pointer past the end of the file, a stripped size smaller than the
  header) keeps its digits in red.
- The parser's message is on the status row while the window is open. A key
  is gray only when its target cannot be checked, and it says why when
  pressed: F5 Entry needs a stored entry inside the file and a valid
  stripped size, F6 ObjTbl a stored section header, and the pages that need
  the checked image (Alt+F4 Fields, Alt+F7 Import, F9 Export) stay gray.
  ObjTbl lists every declared section header and maps none, so Enter stays.

In the PE window, F2 Flags needs valid Characteristics, DllCharacteristics
and LoaderFlags, F4 GoHdr a stored `e_lfanew`, F5 Entry an entry point in
the stored headers or in a section whose data the file stores, and F6 ObjTbl
a stored section header; F2 in ObjTbl needs the selected section's valid
characteristics. F8 OldHdr opens the stored DOS header in HIEW's stub panel,
with the PE parser's message on the status row ([HDR-06](#hdr-06)), and the
window has HIEW's Overlay row ([HDR-07](#hdr-07)) above the `Decoder` row
([DEC-02](#dec-02)). F3 Edit and the
directory pages (F7 Import, F9 Export, F10 Dir, F11 Tls, F12 Resour,
Alt+F6 StrRes) need the checked image and stay gray. A PE is recognized by a
stored `PE\0\0` at `e_lfanew`; an `e_lfanew` past the end of the file names
no PE header, so the file stays a DOS program and its MZ window explains the
pointer. Behind a valid DOS stub, strict parsing keeps a file whose PE
header fails its checks as a DOS program, as before; F8 still opens the PE
window over the tolerant reading of the PE header, with the PE parser's
message on the status row. The DOS program keeps addresses, Decode and
edits. H, T, N and G in the PE window open the DOS program's own field,
structure, symbol and file range pages.

In the ELF window, F4 PrgTbl and F6 SecTbl list every header that a stored
table declares, with section names from a stored name table, and map none.
F5 Entry needs the entry inside a stored `PT_LOAD` segment. F3 Edit, F7
Librar, F8 SymTbl, F9 Export and the Alt pages need the checked image and
stay gray, as do F3, GoLink and GoInfo in the tables. An unknown class
reads as ELF32 and an unknown byte order as little endian; both values stay
red.

In the Mach-O window of a thin file, F10 LdCmd lists the stored load
commands until one has no valid size, and Enter goes to the selected
command's bytes as in HIEW. F6 SecTbl and F11 SegTbl list the section and
segment headers that those commands store and map none; F2 there needs a
stored flags value. F5 Entry needs an `LC_MAIN` entry inside the stored
bytes of the only `__TEXT` segment, and stays in the current mode, because
Decode needs the checked image to choose the instruction set. F3 Edit,
F7 SymTbl, F9 Export and the Alt pages need the checked image and stay
gray. The header window shows a CPU of the other header width, a command
count over the limit and load commands that end past the end of the file
in red. SegTbl and SecTbl show a segment that ends past the end of the
file, more sections than the command holds and a section other than zero
fill that ends past the end of the file in red, as ObjTbl does; LdCmd stops
at a command whose size is too small, misaligned or past the commands.

A universal file whose directory or every member fails its checks opens
the same window over one member's stored header, at that member's file
offsets: the first member whose directory row passes the strict checks and
whose bytes start with a thin Mach-O magic. S opens the
[MACHO-02](#macho-02) member table over the stored directory. A member
count of zero or over the limit, and a row that overlaps the table, is not
aligned, has no size, ends past the end of the file, overlaps an earlier
member or has an alignment too large to shift are red; so is a member
header whose CPU type or subtype differs from its row. Enter reads the
chosen member when its row passes its checks; otherwise the status row says
why and the table stays. A universal file with no such member opens the
member table alone, and a Java class file, which shares the magic, opens
HIEW's MZ window ([MACHO-03](#macho-03)).

An MZ file whose DOS header fails its checks (no pages, a header smaller
than 28 bytes or past the declared image, a relocation table outside the
header, a file shorter than the declared image) opens HIEW's MZ window over
the stored words, as HIEW does, with the same three differences. A derived
row (Overlay length, Entry point) is `????????` when a word it needs is
missing and red when one fails its check. F2 GoOvr needs valid page words,
F4 Image a valid header size and F5 Entry an entry that those words place in
the file. F3 Edit opens HIEW's DOS header list as in
[FK-19](#fk-19) when the file stores the whole 28-byte header; a fix saved
there is checked again.

In the NE window, the summary keeps HIEW's rows over the stored header;
a word past the end of the file is `??`, and a sector shift that overflows a
file offset, a segment table inside the header or past the end of the file
and a segment count over the limit are red. F6 SegTbl lists every stored
descriptor with its area in the file, which is `?` when a word it needs is
missing and red dashes when the shift or a word fails its check. A sector
inside the header or segment table, a segment that overlaps an earlier one
and a plain segment that ends past the end of the file are red, as in strict
parsing; an iterated stream past the end is unsupported data there, so it
stays in the window's colors. F2 Flags needs valid flags, F4 GoHdr goes to
the signature, F5 Entry needs CS:IP inside the stored data of a plain
segment, and F6 SegTbl and Ctrl+F2 SegRaw need a stored descriptor. F3
Edit, F7 ModRef, F9 Export and F10 SelfLd need the checked image and stay
gray. SegTbl rows map nothing, so Enter stays, and F8 OldHdr opens the stored
DOS header as in the PE window ([HDR-06](#hdr-06)). Behind a valid DOS stub,
as for PE, the file stays a DOS program for addresses, Decode and edits, and
H, T, N and G open its own pages.

In the LE and LX windows, the summary keeps HIEW's rows over the stored
header; a double word past the end of the file is `??`. A byte or word order
other than little-endian, a format level other than 0, a page size that is
not a power of two up to 64 KiB, a last page larger than a page (LE) or a
page offset shift over 31 (LX), a page count over the limit, an object
table inside the header, an object count that the loader section or the
file cannot hold, a loader section past the end of the file, data pages
inside the loader section and a page map outside it are red, as in strict
parsing. F6 ObjTbl lists every stored
object row; an object that ends past 4 GiB, more pages than its size needs
and a first page that is 0, past the page limit or claimed by an earlier
object are red. F2 Flags needs valid flags, F4 GoHdr goes to the signature,
F5 Entry needs EntryObject and EntryOffset inside a code object whose page
map row is stored and legal and whose page data is stored, and F6 ObjTbl
needs a stored object row. F3 Edit, F7 Import and F9 Export need the checked
image and stay gray. ObjTbl rows map nothing, so Enter stays, and F8 OldHdr
opens HIEW's stub panel with the parser's message, as for PE and NE. Behind
a valid DOS stub, the file stays a DOS program for addresses, Decode and
edits, as for PE and NE.

In the NetWare window, the summary keeps HIEW's rows over the stored fixed
header, the description, screen and thread names and the stack size; a
double word past the end of the file shows its stored digits and `??`, and
a text whose length is not stored is `??`. A version other than 4, a packed
module, a module type other than generic, LAN or disk, a module name length
outside 1 to 12 or without its zero, a text longer than its field or
without its zero, and a code, data or custom payload that starts inside the
header, ends past the end of the file or overlaps another payload are red,
as in strict parsing. The fields after a text that is longer than its field
have no known place and are `??`. F2 Flags needs stored flags. F4 Unload,
F6 Exit and F5 Entry reach a procedure in the code image, so they need a
version 4 header, which is not packed, and their code-relative offset
inside valid stored code; otherwise they stay gray and the status row says
why, so no target is invented ([H21-07](#h21-07)). Ctrl+F2 Custom, Ctrl+F9
Code and Ctrl+F10 Data reach file offsets and need a valid payload. F3 Edit
and F7 Librar need the checked image and stay gray.

Difference from HIEW for other NetWare versions, **approved by the owner
on 2026-12-19** ("Keep the window"): registered HIEW 8.63 shows its raw
view, with no NetWare window, for NetWare versions 0, 2, 3 and 5
([format records](format-records.md#netwarex86-nlm-lan-and-dsk)). Hiewbie
opens the NetWare window for those versions, with the version in red and
the parser's message on the status row; F5 Entry, F4 Unload and F6 Exit
stay gray. This rule covers a format that hiewbie recognizes, and the
general F8 rule of [NES-02](#nes-02) has hiewbie show its own window where
HIEW has none.

Strict parsing still decides addresses, Decode and every edit; the tolerant
reading only feeds F8 and offers no field to an editor. TE, PE, ELF, MZ,
thin and universal Mach-O, NE, LE, LX and NetWare are done; a universal
file with no readable member opens its member table ([MACHO-03](#macho-03)).
The
[TE window tests](../crates/hiewbie/src/terminal/te_header_tests.rs), the
[PE window tests](../crates/hiewbie/src/terminal/pe_inspection_tests.rs),
the [ELF window tests](../crates/hiewbie/src/terminal/elf_inspection_tests.rs),
the [Mach-O window tests](../crates/hiewbie/src/terminal/macho_inspection_tests.rs),
the [MZ window tests](../crates/hiewbie/src/terminal/mz_inspection_tests.rs),
the [NE window tests](../crates/hiewbie/src/terminal/ne_inspection_tests.rs),
the [LE/LX window tests](../crates/hiewbie/src/terminal/linear_inspection_tests.rs)
and the [NetWare window tests](../crates/hiewbie/src/terminal/netware_inspection_tests.rs)
keep the cells, colors, status row and gray keys at 80×25 and 100×35 for a
truncated header, a section table past the end, a value out of range and a
pointer past the end; the [core tests](../crates/hiewbie-core/src/formats/te_tests.rs),
the PE, ELF, MZ and Mach-O cases in [`formats/tests.rs`](../crates/hiewbie-core/src/formats/tests.rs)
the NE cases in [`formats/ne_tests.rs`](../crates/hiewbie-core/src/formats/ne_tests.rs),
the LE/LX cases in [`formats/linear_tests.rs`](../crates/hiewbie-core/src/formats/linear_tests.rs)
and the NetWare cases in [`formats/netware_tests.rs`](../crates/hiewbie-core/src/formats/netware_tests.rs)
check each field state and offset rule. For a truncated header of each
format, [`tolerant_header_tests.rs`](../crates/hiewbie/src/terminal/tolerant_header_tests.rs)
checks that Edit, typed values and Update change no byte and leave nothing
to save, that Help explains `??` and red values, and the `??` cells of a
universal directory cut inside a row at 80×25 and 100×35.

**In Help**, Headers: A cut header shows ?? for a byte that is not in the file. HIEW
shows zero. *Why:* A missing value does not look like a real one.

### HDR-06

**Approved by the owner on 2026-12-19**, option C. Open a PE or NE whose
newer header fails its checks behind a valid DOS stub, press F8, then F8
OldHdr. The paired capture used `pe32` from the PE window tests with a valid
DOS header (one page, four paragraphs, `e_lfanew` 80h), cut after 58 bytes
of the optional header, and the same file with an image base of FFFFF000.
HIEW 8.63 reads both as PE. F8 opens its PE window, and OldHdr opens the DOS
stub panel that it shows for a valid PE (`at 00000000`, with a
`NewExe offset` row); NewHdr returns. Hiewbie kept such a file as a DOS
program and showed nothing for it before #1037.

Decision: OldHdr opens HIEW's stub panel over the stored DOS header, and the
newer header's parse message stays on the status row while the panel is
open. The same holds when the DOS header fails its checks too. The panel's
keys reach the same offsets as in HIEW: GoOvr and NewExe the end of the DOS
image and `e_lfanew`, Image and Entry the load module and CS:IP, GoHdr 0.
H, T, N and G in the PE or NE window still open the pages of the DOS program
that strict parsing keeps. The options were the DOS program's MZ window (A)
and the stub panel without the message (B). The regressions are
[`a_pe_behind_a_valid_dos_stub_opens_hiews_stub_panel_on_oldhdr`](../crates/hiewbie/src/terminal/pe_inspection_tests.rs),
`an_ne_segment_past_the_end_keeps_the_ne_window` and
[`dos_header_keys_use_exact_load_overlay_entry_and_relocation_positions`](../crates/hiewbie/src/terminal/structure_tests.rs).

### HDR-07

**Approved by the owner on 2026-12-19**, option A. Open the files of
[HDR-06](#hdr-06) and press F8. HIEW's PE window adds an `Overlay` row
computed from the section table: `00000600[00000020/32/0,031 Kb]` for the
FFFFF000 file, whose section table is stored, and
`00000000[000000D2/210/0,205 Kb]` for the cut file, whose section table lies
past the end and reads as zero. Hiewbie's window over a tolerant reading had
no Overlay row. Decision: HIEW's row when every section header it needs is
stored; `????????[????????]` when one is missing, never HIEW's zeros; red
digits when a value it needs fails its check, as the derived MZ rows of
[HDR-05](#hdr-05) do. The window grows by that row, as HIEW's does. The
option was to keep the window without the row. The
[PE window tests](../crates/hiewbie/src/terminal/pe_inspection_tests.rs)
keep the row at 80×25 and 100×35 for a stored table, a missing table and a
table that is partly stored and partly fails its checks.

### HDR-08

**Approved by the owner on 2026-12-19**, option B. Open the cut file of
[HDR-06](#hdr-06). Before the first screen HIEW 8.63 shows a 44×3 alert,
`Sections count strange`; the FFFFF000 file and a valid PE open without it.
Hiewbie opened the file without an alert and showed the parse message only
on the status row of the F8 window. Decision: HIEW's alert and text under
HIEW's condition, plus the parse message on the status row after it closes.
The options were the alert alone (A) and no alert (C).

Further captures of 72 generated files pinned the condition, as
[recorded](reference/hiew-8.63.md#alerts-on-opening-a-damaged-header): a PE
whose optional header magic is 10Bh or 20Bh, a nonzero
`NumberOfSections`, and a section table that, as `e_lfanew`,
`SizeOfOptionalHeader` and the count declare it, ends past
`SizeOfHeaders`. HIEW reads a byte past the end of the file as zero for
this check, so the cut file shows the alert. Hiewbie raises the alert on
the same files: for this check only it also reads a missing byte as zero,
and no window shows that zero. It draws the alert in HIEW's cells over a
blank screen and a key bar without labels, and the title row holds only
the file name from column 5, as HIEW's does before its first screen. Any
key closes it and does nothing else; the strict parser's message then
stays on the status row, unless a save recovery record needs that row. The
alert reads only those header bytes, and it also shows for a PE that
strict parsing accepts.

The owner asked on 2026-12-19 to follow HIEW for the title row and for
ReRead and ReLoad. HIEW shows no alert after Ctrl+F4 ReRead of such a
file. After Alt+F4 ReLoad it shows the alert again over the view: the
title row and the scroll column stay, the rest of the view is cleared in
its colors, and the key bar shows only the digits. Hiewbie does the same.
Opening another such file from Files or History shows the alert as on
open; HIEW was not measured there. The regressions are
[`hiews_section_count_alert_compares_the_table_with_size_of_headers`](../crates/hiewbie-core/src/formats/tests.rs),
[`opening_a_pe_whose_section_table_ends_past_size_of_headers_shows_hiews_alert`](../crates/hiewbie/src/terminal/pe_inspection_tests.rs)
and
[`reload_shows_hiews_open_alert_again_over_the_cleared_view_and_reread_does_not`](../crates/hiewbie/src/terminal/pe_inspection_tests.rs).
The other alerts that HIEW shows on opening a damaged header follow the
same decision ([HDR-09](#hdr-09) to [HDR-23](#hdr-23)). The browser follows
this entry too ([open alerts in the browser](#open-alerts-in-the-browser)).

### Open alerts after HDR-08

The owner applied the [HDR-08](#hdr-08) rule to the other alerts that HIEW
8.63 shows on opening a damaged file: "Same as HDR-08" on 2026-12-19 for
HDR-09, HDR-11, HDR-14, HDR-17 and HDR-18, "Yes, same rule" the same day for
HDR-10, HDR-12, HDR-13, HDR-15, HDR-16, HDR-19 and HDR-20, and "Как HDR-08"
(the same as HDR-08) the same day for HDR-21 to HDR-23. Each alert shows under HIEW's measured condition
([measurements](reference/hiew-8.63.md#further-alerts-on-opening-a-damaged-file)),
in HIEW's cells, order and colors over the blank screen of HDR-08, and any
key closes one and shows the next. The import and resource alerts stand
under HIEW's green progress window. Alt+F4 ReLoad shows them all again and
Ctrl+F4 ReRead none. After the last one the status row gives the strict
parser's message, else hiewbie's message about the first table an alert
names, else nothing.

Differences common to these entries: the status row message, which HIEW
does not show; the window after the alerts, which is hiewbie's reading of
the file ([HDR-05](#hdr-05)) where HIEW falls back to MZ or raw data; and a
bound of 4096 table entries (sections, descriptors, resource entries, load
commands) and 16384 import thunks per check, past which a walk stops
without an alert. HIEW does not read a big-endian ELF as ELF, and a
big-endian thin Mach-O was not measured; both show none. The regressions are the core tests in
[`formats/open_alert_tests.rs`](../crates/hiewbie-core/src/formats/open_alert_tests.rs)
and the cell tests in
[`open_alert_tests.rs`](../crates/hiewbie/src/terminal/open_alert_tests.rs)
at 80×25 and 100×35.

### Open alerts in the browser

The browser frontend follows [HDR-08](#hdr-08) and the entries after it
through the same core rules ([#1074](https://github.com/stokaro/hiewbie/issues/1074)).
Its worker asks the core for the alerts once it reads the selected file, and
the page shows them one at a time, in the core's order, in its usual dialog
panel over the first view. The panel is titled with the file name, as HIEW's
title row holds only the file name while it shows the alert, and the text of
HIEW's progress window stands above the alert's text. Any key closes one
alert and does nothing else, except a modifier alone and the browser's own
chords, which it leaves to the browser; so do Close and a click outside the
panel. A key that reaches the worker after the next alert has replaced the
closed one does not close that one too. After the last alert the parser's
message stays on the browser status row. Reload opens the file again and
shows the alerts again; the browser has no ReRead. The panel is the
browser's presentation of an alert, not HIEW's cells, which the native
terminal keeps. The regressions are the tests for each family in
[`session/open_alert_tests.rs`](../crates/hiewbie-web/src/session/open_alert_tests.rs)
and the Chromium replay in [`web_smoke.mjs`](../scripts/web_smoke.mjs).

### HDR-09

**Approved by the owner on 2026-12-19.** `Unknow header magic: %04X`, alone,
for a PE whose optional header magic is neither 10Bh nor 20Bh; a missing
byte reads as zero, so a file cut before the magic shows `0000`. HIEW then
reads the file as MZ; hiewbie keeps its PE window over the stored bytes. The
browser follows it ([browser](#open-alerts-in-the-browser)).

### HDR-10

**Approved by the owner on 2026-12-19.** `Import: Invalid data` under
`Preparing import...`, for an import RVA, a thunk list or a hint and name
RVA that maps to no stored byte, or a descriptor without thunk lists. The
status row then names the import directory when hiewbie cannot map it
either; hiewbie lists unmapped names in its Imports view without a message.
The browser follows it ([browser](#open-alerts-in-the-browser)).

### HDR-11

**Approved by the owner on 2026-12-19.** `Read error` under
`Preparing resource...`, for a resource root that maps to no stored byte
or the first directory, name or data entry that starts past the end of the
file. The browser follows it ([browser](#open-alerts-in-the-browser)).

### HDR-12

**Approved by the owner on 2026-12-19.** `Read errors: %d` under
`Preparing resource...` after [HDR-11](#hdr-11) when the walk finds two or
more errors. Hiewbie leaves it out when the walk stops at its bound, where
the count would be short. The browser follows it
([browser](#open-alerts-in-the-browser)).

### HDR-13

**Approved by the owner on 2026-12-19.** `Tls: Read error`, for a TLS
directory with a size whose RVA maps to no stored byte. The browser follows
it ([browser](#open-alerts-in-the-browser)).

### HDR-14

**Approved by the owner on 2026-12-19.** `Symbol section %d load failed`,
for a little-endian ELF whose relocation section names a symbol or string
table that is out of range, empty, or starts past the end of the file. The
status row then gives the symbol parser's message. The browser follows it
([browser](#open-alerts-in-the-browser)).

### HDR-15

**Approved by the owner on 2026-12-19.** `SymTbl: not enough memory` before
[HDR-14](#hdr-14), for a symbol table whose size plus 2 exceeds 16 MiB in
32 bits. The browser follows it ([browser](#open-alerts-in-the-browser)).

### HDR-16

**Approved by the owner on 2026-12-19.** `StrTbl: not enough memory` before
[HDR-14](#hdr-14), for the string table of that symbol table, under the
same condition as [HDR-15](#hdr-15). The browser follows it
([browser](#open-alerts-in-the-browser)).

### HDR-17

**Approved by the owner on 2026-12-19.** `Segment table: Read error`, for an
NE header whose last segment row starts past the end of the file. HIEW then
reads the file as MZ; hiewbie keeps its NE window. The browser follows it
([browser](#open-alerts-in-the-browser)).

### HDR-18

**Approved by the owner on 2026-12-19.** `LoadCommands not enough memory`,
for a little-endian thin Mach-O whose `sizeofcmds` plus 2 exceeds 16 MiB in
32 bits, and for such a member on Enter in a universal table
([MACHO-04](#macho-04)). The browser follows it on opening
([browser](#open-alerts-in-the-browser)); its member list does not show the
alert on choosing a member.

### HDR-19

**Approved by the owner on 2026-12-19.** `LC index %d out sizeofcmds`, for
the first load command that ends past `sizeofcmds`, also for a member on
Enter. HIEW shows its raw view after index 0; hiewbie keeps its Mach-O
window. The browser follows it on opening
([browser](#open-alerts-in-the-browser)); its member list does not show the
alert on choosing a member.

### HDR-20

**Approved by the owner on 2026-12-19.** `FatArch: not enough memory`, for a
universal Mach-O whose member count times 20 plus 2 exceeds 16 MiB in 32
bits. A Java class file ([MACHO-03](#macho-03)) shows no alert, whatever
its version words. The browser follows it
([browser](#open-alerts-in-the-browser)).

### HDR-21

**Approved by the owner on 2026-12-19.** `??? Extra level` under
`Preparing resource...`, once, for the first directory of the resource walk
that a third-level entry points to and that is stored whole. It comes in
walk order with [HDR-11](#hdr-11) and does not count toward
[HDR-12](#hdr-12); HIEW does not walk into it, and one past the end of the
file is a read error instead. The status row then gives the resource
parser's message, which refuses a tree deeper than three levels. The browser
follows it ([browser](#open-alerts-in-the-browser)).

### HDR-22

**Approved by the owner on 2026-12-19.** `Invalid shentsize`, alone, for a
little-endian ELF whose `e_shentsize` is neither 0 nor the class's entry
size (40h for ELF64, 28h for ELF32), whatever its section count, table
offset and type. Zero stands for the class's size, so the symbol alerts of
[HDR-14](#hdr-14) still apply. HIEW then reads the file as raw data and
checks no symbol table. Hiewbie keeps its ELF window and marks the size in
red. The status row gives the stored and expected sizes, including for an
empty table with a nonzero, unusual stride. Larger entries retain their
stride ([#1071](https://github.com/stokaro/hiewbie/issues/1071)). HIEW
checks `e_phentsize` first ([HDR-23](#hdr-23)).
The [browser](#open-alerts-in-the-browser) uses the same alert and status message.

### HDR-23

**Approved by the owner on 2026-12-19.** `Invalid phentsize`, alone and before
[HDR-22](#hdr-22), for a little-endian ELF whose `e_phentsize` is neither 0
nor the class's entry size (38h for ELF64, 20h for ELF32), whatever its
program header count. HIEW then reads the file as raw data; hiewbie keeps
its ELF window. The status row identifies the stored and expected sizes
and the header marks the unusual size in red. A nonempty table with short
entries fails the checked parse. Larger entries retain their stride
([#1071](https://github.com/stokaro/hiewbie/issues/1071)).
The [browser](#open-alerts-in-the-browser) uses the same alert and status message.

### HDR-24

**Approved by the owner on 2026-12-22, for PE32 as well.** In a PE file press
F8, then Alt+F5. HIEW 8.63 has no command there. Hiewbie adds `ImBase`
([#190](https://github.com/stokaro/hiewbie/issues/190)): it opens the F3
header list with the image base selected and its value editor open. Enter puts
the value in the list, F4 restores it and F9 Update stages it.
[Hiew 8.69](https://eugenys.blogspot.com/2020/03/869.html) announces the same
keys for PE32+ only and does not describe the screen. The PE32 key is a
hiewbie extension. When the header list changes the image base, the status row
shows the old and new values:
`Header ImageBase 140000000 -> 180000000 staged | F9 saves | Esc discards`.
Tests: [`hdr_24_*`](../crates/hiewbie/src/terminal/pe_edit_tests.rs) and the
PE header [terminal replay](../scripts/pty_smoke.py).

**In Help**, Headers: Alt+F5 in the PE window changes the image base. *Why:* HIEW 8.63
has no key for it.

### HDR-25

**Approved by the owner on 2026-12-22.** In a PE file press F8, then Alt+F4. HIEW 8.63 has no command
there. Hiewbie adds `Except`
([#189](https://github.com/stokaro/hiewbie/issues/189)): a table with the
begin, end, unwind and handler RVA of each stored entry. AMD64 and AArch64 rows
come from the exception directory, x86 rows from the SafeSEH handlers of the
load configuration. A value that is not stored shows as dashes, and the Note
column gives the reason. The frame says `incomplete` when the parser stopped
before the end of the table. Enter goes to the function, or to the x86 handler,
R to the table entry, F5 to the handler and F6 to the unwind record.
[Hiew 8.75](https://eugenys.blogspot.com/2021/12/875.html) announces the same
keys and does not describe the screen. Without a readable entry the key is gray
and points to F10 Dir. Tests:
[`hdr_25_*`](../crates/hiewbie/src/terminal/pe_exceptions_tests.rs) and the
[terminal replay](../scripts/pty_smoke.py).

**In Help**, Headers: Alt+F4 in the PE window lists the exception table. *Why:* HIEW
8.63 has no view of it.

### HDR-26

**Approved by the owner on 2026-12-22.** In a PE file press F8, F7, then F6. Hiewbie used F6 for `All`,
which clears the selected DLL descriptor. F6 now opens `Raw`, the stored import
tables, and `All` moves to Alt+F6
([#189](https://github.com/stokaro/hiewbie/issues/189)). A descriptor row shows
the stored addresses of its lookup table (INT) and import address table (IAT).
The rows below it show the value in each table, the hint and the name or
ordinal. A bound address without a lookup table gets no name. The rows before a
damaged place stay, and the next row gives the reason. Enter goes to the IAT,
R to the descriptor or lookup entry and F5 to the stored name. Esc returns to
the same import row, sort order and masks.
[Hiew 8.90B](https://eugenys.blogspot.com/2026/07/890b.html) announces the same
keys and does not describe the screen. Tests:
[`hdr_26_*`](../crates/hiewbie/src/terminal/pe_raw_imports_tests.rs) and the
[terminal replay](../scripts/pty_smoke.py).

### HDR-27

**Approved by the owner on 2026-12-22.** In an ELF file press F8, F8, then F9;
in a Mach-O file F8, F7, F9. HIEW 8.63 has no command there. Hiewbie adds
`Filter` ([#188](https://github.com/stokaro/hiewbie/issues/188)): a name mask
with `*` and `?`, in the field of the import and export lists. The mask stands
in the lower border and the selected entry stays selected when the mask keeps
it. [Hiew 8.68](https://eugenys.blogspot.com/2019/08/868.html) announces the
filter for Mach-O and [8.69](https://eugenys.blogspot.com/2020/03/869.html) for
ELF, without keys or screens. Tests:
[`hdr_27_*`](../crates/hiewbie/src/terminal/header_reference_tests.rs).

### HDR-28

**Decided by the owner on 2026-12-22.** In a PE file press F8, then F7 or F9.
HIEW 8.63 has no details of the selected row under its import and export lists.
Hiewbie proposed them on the status row. The owner declined that and asked for a
key that opens them in a separate window
([#1173](https://github.com/stokaro/hiewbie/issues/1173)). The status row keeps
the bytes of the view, as in HIEW. `Info` on F2, on F6 in the export list where
F2 sorts, or I opens a window in the style of the DLL list: the full name and
DLL, the target, the file range of the stored entry, its details and the
parser's notes. Any key closes it, as in HIEW's alerts. The N list, which HIEW
does not have, and the DLL and COFF auxiliary windows have the same key. J goes
to the pointer slot and R to the entry. Tests:
[`hdr_28_*`](../crates/hiewbie/src/terminal/pe_lists_tests.rs).

**In Help**, Headers: F2 in the list of imports opens a window with the complete name
and its DLL. *Why:* A long name does not fit into the row.

### HDR-29

**Approved by the owner on 2026-12-22.** In a PE file where two exported names share an ordinal, press F8,
then F9. HIEW 8.63 shows one row with the last of the names. Hiewbie shows a row
for each name, so every name can be found by eye, by F4 and by the F9 mask
([#1173](https://github.com/stokaro/hiewbie/issues/1173)). Test:
[`pe_exports_sort_and_mask_keep_the_checked_selected_row`](../crates/hiewbie/src/terminal/symbol_tests.rs).

### HDR-30

**Approved by the owner on 2026-12-22.** In a PE file press F8, F9, then F5.
HIEW 8.63 has no command there and shows the stored names. Hiewbie adds `Undec`
([#188](https://github.com/stokaro/hiewbie/issues/188)): it shows decorated C++
names as a qualified name with parameters, and F5 again shows the stored names.
The list opens with the stored names. `Info` has both forms. [Hiew
8.69](https://eugenys.blogspot.com/2020/03/869.html) announces "undecorate pe
export" without a key or a screen. Tests:
[`hdr_30_*`](../crates/hiewbie/src/terminal/pointer_names_tests.rs) and the
[name reader](../crates/hiewbie-core/src/symbols/msvc_name_tests.rs).

**In Help**, Headers: F5 in the list of exports shows C++ names as declarations. *Why:*
The stored names are hard to read.

### HDR-31

**Approved by the owner on 2026-12-22.** In Hex or Decode press Shift+F9 on a
table of pointers. HIEW 8.63 shows the address and the value. Hiewbie adds what
the value points to and the kind of that name
([#188](https://github.com/stokaro/hiewbie/issues/188)): a name of the user, an
export, an import, a string of the resources or a text. The window then has two
cells of margin on each side. In a file that is not PE and has no names it keeps
the size of HIEW 8.63. [Hiew
8.66](https://eugenys.blogspot.com/2018/11/866.html) announces
"names|export|peimport|pestring" for OffTbl without a screen. Names of the user
in other formats, the import slots and the texts are hiewbie choices. Tests:
[`hdr_31_*`](../crates/hiewbie/src/terminal/pointer_names_tests.rs).

**In Help**, Hex: Shift+F9 on a table of pointers also shows what each pointer leads to.
HIEW shows the address only. *Why:* You do not have to visit each target.

### HDR-32

**Approved by the owner on 2026-12-22.** Open a PE file in Decode where `mov
eax,[00402000]` reads an exported variable. HIEW 8.63 keeps the number. Hiewbie
shows the export, `mov eax,[gCounter]`
([#188](https://github.com/stokaro/hiewbie/issues/188)). An immediate that holds
the address of exported data gets the name too. The address of an exported
function keeps its number there, as in HIEW 8.63. Alt+F11 shows all numbers.
[Hiew 8.66](https://eugenys.blogspot.com/2018/11/866.html) announces the export
names of non-functions in the code without a screen. Tests: [Decode
names](../crates/hiewbie/src/terminal/code_names_tests.rs).

**In Help**, Code: mov eax,[402000] shows the name of exported data. HIEW shows the
number. *Why:* You see which data the code uses. Alt+F11 shows the numbers.

### HDR-33

**Approved by the owner on 2026-12-25** for
[#1269](https://github.com/stokaro/hiewbie/issues/1269). Open an
object file of MSVC, clang-cl or MinGW, with the extension `.obj` or `.o`. HIEW
8.63 does not recognize it
([observation](reference/hiew-8.63.md#coff-object-files)). It shows raw bytes,
Decode starts in x86-16, and F8 reads the first bytes as an MZ header.

Hiewbie reads the COFF object and its `/bigobj` form. The title shows `COFF`, and
Decode uses the machine of the header. The addresses are file offsets, as in ELF
object files. F8 opens the PE header window with the three rows that an object
has. F6 ObjTbl lists the sections in HIEW's section table, F7 Import the symbols
of other files, and F8 SymTbl all symbols. F5 Entry is gray, because an object
has no entry point. Branches follow the relocation table
([DEC-11](#dec-11)).

An object has no signature. A file is read as one only when its header, section
table and symbol table agree, so other files stay raw. Tests: [COFF
objects](../crates/hiewbie/src/terminal/coff_object_tests.rs).

### HDR-34

**Approved by the owner on 2026-12-27** for [#1473](https://github.com/stokaro/hiewbie/issues/1473). Open an
object file with the section `.text$ordinary` and press F8 and F6. The column of a
section name has eight cells, as in HIEW 8.63. There each byte of a PE name takes one
cell, so a name always fits. In hiewbie a name can need more cells: a long name of an
object file, a character with two cells, or a byte that is written as `\x80`
([DEC-17](#dec-17)). Such a name ends in `►`, for example `.text$o►`. Regression:
[`wide_and_long_names_keep_the_columns_of_the_tables`](../crates/hiewbie/src/terminal/file_text_tests.rs).

The owner added that the row above the function bar shows the full name of the selected
section when its cell is cut. This is the same for ELF and Mach-O, where the column has 12,
17 or 16 cells ([#1638](https://github.com/stokaro/hiewbie/issues/1638)):
[`a_cut_section_name_is_complete_above_the_function_bar`](../crates/hiewbie/src/terminal/file_text_tests.rs).

### HDR-35

**Approved by the owner on 2027-01-01.** In a PE file, press F8, then Alt+F6, select a string and press
Ctrl+Enter ([#1792](https://github.com/stokaro/hiewbie/issues/1792)). HIEW 8.63 goes to
the first `push` of the string's ID, in code or in data, and finds nothing in an x86-64
file, where `LoadString` gets the ID in a register. Hiewbie also finds a `mov` of
the ID to one of the four registers for arguments in x86-64 code, and it reads
only executable sections. The status row says that the number may be no ID and names
the key for the next one. In the resource list (F8, F12) Tab adds the same column as in
HIEW, with the title `RVA` instead of `Offset`, because it has no file offsets. Tests:
[`code_that_passes_the_id_of_a_resource_string_is_found`](../crates/hiewbie/src/terminal/structure_tests.rs),
[`the_search_for_a_string_id_reads_only_executable_sections`](../crates/hiewbie/src/terminal/structure_tests.rs),
[`tab_shows_and_hides_the_addresses_of_pe_resources`](../crates/hiewbie/src/terminal/structure_tests.rs).

The list has HIEW's names of types and its columns: `Type`, `Size`, the language under
`ID`, and `Name`. F5 `Info`, a slot that HIEW leaves empty here, shows the place, the code page and
the notes of the selected resource. Test:
[`pe_resources_have_the_columns_of_hiew`](../crates/hiewbie/src/terminal/window_form_tests.rs).

**In Help**, Headers: Ctrl+Enter in the strings of a PE file also finds x86-64 code that loads
the string. HIEW looks for push only. *Why:* A 64-bit program passes the number in a register.

## x86 Decode against the Intel SDM

The [raw-row comparison](evidence/hiew-8.63-windows-x86-raw-rows.json) of
2026-12-10 paired generated raw files, each followed by 90 bytes, at 80×25.
Its only remaining differences are [X86-SDM-1](#x86-sdm-1) and [X86-SDM-2](#x86-sdm-2), captured again on
2026-12-19 for [#1014](https://github.com/stokaro/hiewbie/issues/1014). The
owner decided both on 2026-12-19 after seeing the paired views, and
`decode_follows_the_intel_sdm_where_hiew_8_63_differs` keeps hiewbie's rows.

### X86-SDM-1

**Approved by the owner on 2026-12-19** as an improvement over HIEW. Decode
`C5 F8 90` followed by 90 bytes in x86-32 and x86-64. HIEW shows one `#UD`
row over three bytes. Hiewbie shows `kmovw k2,[eax][-06F6F6F70]` over eight
bytes, and `[rax]` in x86-64. The Intel SDM defines VEX.L0.0F.W0 90 /r as
KMOVW k1, k2/m16 of AVX-512F, which HIEW 8.63 does not decode.

### X86-SDM-2

**Approved by the owner on 2026-12-19** as an improvement over HIEW. Decode
`C4 C1 7D 58` followed by 90 bytes in x86-32. Both show
`vaddpd ymm2,ymm0,` over nine bytes. HIEW names the memory base `[r8d]`, and
hiewbie names it `[eax]`. Outside 64-bit mode the processor ignores VEX.B
(Intel SDM, VEX prefix), and R8D does not exist there. In x86-64 both show
`[r8]`.

### X86-SDM-3

**Approved by the owner on 2026-12-25** for
[#1256](https://github.com/stokaro/hiewbie/issues/1256). Decode
these bytes in x86-64:

| Bytes | HIEW 8.63 | hiewbie |
| --- | --- | --- |
| `66 E8`, `66 E9`, `66 0F 80` to `66 0F 8F` | A branch with a 16-bit displacement | A branch with a 32-bit displacement |
| `63 C1` | `movsxd rax,ecx` | `movsxd eax,ecx` |
| `63 51 10` | `movsxd rdx,d,[rcx][010]` | `movsxd edx,[rcx][010]` |
| `66 63 C1` | `movsxd rax,ecx` | `movsxd ax,cx` |
| `48 ED` | `in rax,dx` | `in eax,dx` |

Hiewbie follows the Intel SDM: a near branch ignores the operand size prefix in
64-bit mode, `movsxd` writes 64 bits only with REX.W, and port input and output
have no 64-bit form. The first group depends on the processor. On an Intel
processor the next row of HIEW starts two bytes too early. An AMD processor
reads a 16-bit displacement, as HIEW does, so there the row of hiewbie is two bytes
too long, also with an AMD profile in `--cpu`. The AMD64 manual defines this, as
[an AMD engineer explains](https://lkml.indiana.edu/hypermail/linux/kernel/0402.3/0758.html),
and Intel leaves the prefix to the implementation. The rest of the opcode map has
HIEW's text. See the [opcode sweep](x86-decode-coverage.md#opcode-sweep).
[`hiew_opcode_sweep_keeps_the_observed_boundaries_and_names`](../crates/hiewbie-core/src/instructions/tests.rs)
checks that the rows differ, and
[`sixty_four_bit_rows_that_differ_from_hiew_have_these_texts`](../crates/hiewbie-core/src/instructions/tests.rs)
checks the text of hiewbie.

## ARM Decode syntax

Captured on 2026-12-18 for [#889](https://github.com/stokaro/hiewbie/issues/889)
with generated A32 and Thumb inputs, in a PE with machine 1C0h and as raw
files, at 80×25 and for A32 also at 100×35. Hiewbie prints the HIEW layout, punctuation and
numbers (see [the reference](reference/hiew-8.63.md#x86-decode-viewport)).
The entries below are the remaining rows, where the two decoders differ.

### ARM-01

**Approved by the owner on 2026-12-18** as an improvement over HIEW.
Decode `08D05DB2`, `0100A021`, `30402DE9`, `3080BDE8`,
`0E0091E8` and `563412EF` as A32. HIEW uses the older ARM spelling:
`sublts sp,sp,#8`, `movcs r0,r1`, `stmfd sp!,{r4,r5,lr}`,
`ldmfd sp!,{r4,r5,pc}`, `ldmia r1,{r1-r3}` and `swi 0123456`. Hiewbie uses
the unified spelling that its assembler accepts: `subslt`, `movhs`,
`push {r4,r5,lr}`, `pop {r4,r5,pc}`, `ldm` and `svc`. `D820C1E1` is
`ldrd r2,[r1,#8]` in HIEW and `ldrd r2,r3,[r1,#8]` in hiewbie, which names
the second register. Hiewbie keeps the Unified Assembler Language of the
ARM Architecture Reference Manual (DDI 0406C), which names both LDRD
registers, so a Decode row reads the same as Arm's documentation and
toolchains.

**In Help**, ARM: ARM code has the names of the current ARM manual, as push {r4,lr}.
HIEW has the older stmfd sp!,{r4,lr}. *Why:* The text is the same as in the manual and
in other tools.

### ARM-02

**Approved by the owner on 2026-12-18** as an improvement over HIEW.
Decode Thumb `8800`, `8818`, `1220`, `5142`, `5143`, `02B0`
and `0EC9`. HIEW prints the 16-bit forms without the flag suffix and with
two operands where the encoding has two: `lsl r0,r1,#2`, `add r0,r1,r2`,
`mov r0,#012`, `neg r1,r2`, `mul r1,r2`, `add sp,#8` and
`ldmia r1!,{r1-r3}`, and `0000` is `lsl r0,r0,#0`. Hiewbie prints the
unified forms: `lsls`, `adds`, `movs`, `rsbs r1,r2,#0`, `muls r1,r2,r1`,
`add sp,sp,#8`, `ldm r1,{r1-r3}` and `movs r0,r0`. HIEW's `!` on an LDM
whose base is in the list does not match the encoding, which does not write
back (DDI 0406C, LDM encoding T1). Outside an IT block these 16-bit
encodings set the flags, which the unified `s` suffix states. Hiewbie keeps
the unified spelling for the same reason as ARM-01.

### ARM-03

**Decided by the owner on 2026-12-18: follow HIEW, with a switch back to the
encoded form.** Decode A32 `10209FE5` at `.004010A8` and Thumb `044A` and
`01A2`. HIEW resolves a PC-relative load to its address and the loaded
word, `ldr r2,[0004010C0] ;=E1D120B2`, and ADR to its address,
`adr r2,000401068`, with a label key. Hiewbie printed the encoded offset,
`ldr r2,[pc,#010]` and `adr r2,#4`. It now resolves the operands as HIEW
does, by the rules measured in the
[reference](reference/hiew-8.63.md#x86-decode-viewport), including the load
width and Decode edit at file offsets. The key stands behind the address and
the value behind the key ([DEC-17](#dec-17)). Alt+F11 Naked
switches to the encoded operands as in HIEW. The `naked_operands` profile
field and `--naked-operands` choose that state at startup; HIEW has no such
setting. The A32 and Thumb literal forms that HIEW shows as `#UD` are
resolved the same way ([ARM-06](#arm-06)). The owner approved the two
remaining differences, [ARM-07](#arm-07) and [ARM-08](#arm-08). Repeated
addresses now share their keys as in HIEW
([#976](https://github.com/stokaro/hiewbie/issues/976)).

### ARM-04

**Approved by the owner on 2026-12-18** as an improvement over HIEW.
Decode A32 `731220E1`. HIEW prints `bkpt 000123`, six digits for a 16-bit
field, and hiewbie prints `bkpt 0123`. Thumb `12BE` is `bkpt 012` in both.
The A32 BKPT immediate is 16 bits (DDI 0406C, BKPT encoding A1), so hiewbie
keeps HIEW's usual shortest number.

### ARM-05

**Approved by the owner on 2026-12-18** as an improvement over HIEW.
Decode A32 `9203E1E0`. HIEW prints `smla r0,r1,r2,r3`, which names a
different instruction. The encoding is SMLAL (DDI 0406C, SMLAL encoding
A1), and hiewbie prints `smlal r0,r1,r2,r3`.

### ARM-06

**Approved by the owner on 2026-12-18** as an improvement over HIEW.
HIEW decodes A32 as an ARMv5 core. It reads `FF2001E3` and
`341200E3` as `tst r1,#0000000FF` and `tst r0,#040000003` where hiewbie
decodes ARMv6T2 `movw`, and it shows `#UD` for `ubfx`, `udf`, `FFFFFFFF`
and the ARMv7 hint `5FF07FF5`. `00F020E3` is `msr CPSR,#0` in HIEW and
`nop` in hiewbie. HIEW also decodes encodings that hiewbie rejects as
invalid or unknown: `teq`, `cmn`, `mov` and `mvn` with nonzero should-be-zero
fields, `cdp p15,1,c3,c2,c4,2`, and coprocessor 10 operations
`cdp p10,3,c1,c0,c2` and `ldc p10,c0,[r1]`, which hiewbie leaves to VFP.
Hiewbie keeps its ARMv7 decoder as the default. Decoding follows the ARM
specifications, not HIEW, and each intentional difference from HIEW is
recorded as an improvement.

The [architecture versions](arm-revision-coverage.md) from ARMv4T to ARMv8
([#946](https://github.com/stokaro/hiewbie/issues/946)) give HIEW's reading.
With `--arm-revision armv5te`, or F5 in the decoder window, `00F020E3` is
`msr CPSR,#0`, and `teq`, `cmn`, `mov` and `mvn` with nonzero should-be-zero
fields show the instruction. These differences remain there. Such a row ends
with the comment `UNPREDICTABLE`, the word DDI 0100I uses for it. `movw`,
`ubfx` and `dmb` read `unsupported: requires ARMv6T2` or `ARMv7` where HIEW
writes `tst` or `#UD`: ARMv5 leaves `FF2001E3` undefined (DDI 0100I figure A3-1).
Coprocessors 10 and 11 are VFPv2 in ARMv5TE, and `armv5t` shows them as
`cdp p10` and `ldc p10`, as HIEW does. `cdp p15` stays invalid in every
version, because CP15 has no data operation (DDI 0100I B3.2.1).

**In Help**, ARM: Newer instructions such as movw are decoded. HIEW shows another
instruction or #UD. *Why:* --arm-revision selects an older processor.

### ARM-07

**Approved by the owner on 2026-12-18** as an improvement over HIEW.
Alt+F11 Naked in ARM and Thumb Decode. HIEW drops the label keys of the
PC-relative rows, `ldr r2,[pc,#010]`, because the row no longer shows the
address. Hiewbie keeps `--↓1` and the key, so Naked changes only the operand
text and the keys still jump to the targets. The same rule holds for the calls
through memory of every architecture ([DEC-17](#dec-17)).

### ARM-08

**Approved by the owner on 2026-12-18** as an improvement over HIEW.
Decode edit of an A32 load at file offset 430h whose literal is in `.data`
at `.00402034`. HIEW adds the PC offset to the file offset and shows
`ldr r2,[000001434]`, past the end of the file, with no value. Hiewbie maps
the address to its file offset and shows `ldr r2,[000000634] ;=90909090`,
the bytes the instruction reads. A target in the same section is the same
in both. [DEC-17](#dec-17) has the rule for all architectures.

**In Help**, ARM: The address of a loaded value is translated through the sections. HIEW
adds the distance to the file offset. *Why:* The number leads to the value that the code
loads.

### ARM-09

**Approved by the owner on 2026-12-19** as an improvement over HIEW. An ARM ELF shared object has `ldr pc,[pc]` at `.00400200`. Its
literal slot at `.00400208` holds 0, and an `R_ARM_RELATIVE` RELA record
supplies `.00400211`. HIEW reads no loader records: the row shows
`ldr pc,[000400208] ;=00000000 --↓1`, key 1 opens the slot in Hex and key 2
does nothing. Hiewbie shows `--↓1 ;=00000000 --↓2`: key 1 opens the slot and key 2
follows the checked destination, Thumb at `.00400210`, whose row shows `2`.
The same applies to a Mach-O image with pointer fixups; HIEW 8.63 exits
without opening that file. Before [#976](https://github.com/stokaro/hiewbie/issues/976)
the only key of these rows followed the destination. Hiewbie keeps the
second key, so a loader-checked destination stays one key away; HIEW's slot
key only was the declined alternative.

## PE header and section editing

The owner decided each entry on 2026-12-18 in
[#889](https://github.com/stokaro/hiewbie/issues/889) after seeing the
paired views, and kept hiewbie's behavior in all four.
The [paired captures](evidence/hiew-8.63-windows-screen-differences.json)
use `sections-32.exe` from [`pe_header_edits.rs`](../tests/fixtures/pe_header_edits.rs)
at 80×25. The lists, editors, dialogs and written bytes otherwise match; the
[cell tests](../crates/hiewbie/src/terminal/pe_edit_tests.rs) keep them.

### H21-12

**Approved by the owner on 2026-12-18.** In F8 F3 change TimeStamp and press F9. HIEW writes the bytes
to the file at once and returns to Hex. The same happens after F9 in F8 F6
and after Y in its Escape or Enter question. The candidate stages the change
as one edit transaction and opens Hex edit with
`PE header staged | F9 saves | Esc discards`. From ObjTbl it returns to the
summary, or after Enter to the selected row, with the table staged. F9 in
the view saves, and Escape or Undo discards. The file changes only through
the save path that byte edits use.

**In Help**, Saving: F9 in the lists of PE fields and sections puts the changes into the
edit. A second F9 saves. HIEW writes the file at once. *Why:* You can look at the bytes
and take them back.

### H21-13

**Approved by the owner on 2026-12-18.** In F8 F6 on a table with 16 rows press F4. HIEW asks `Expand the
header`, and Y writes the file grown by one FileAlignment unit at once, before
the table is saved or discarded. The candidate keeps the inserted bytes in the
working copy and stages them with the table, so N at the next question leaves
the file unchanged.

### H21-14

**Approved by the owner on 2026-12-18.** Change a row in F8 F6 and press Escape or Enter. HIEW asks
`Save changes to disk ?` in a 48×5 box. The candidate asks `Keep the changed
section table ?` in the same box, because Y stages the table instead of
writing it.

### H21-15

**Approved by the owner on 2026-12-18.** Change a row in F8 F6, press Enter and then Escape at the
question. HIEW ends with exit code 1 and leaves the file unchanged. The
candidate closes the question and returns to the changed table, so no work
is lost.

**In Help**, Saving: Esc at the question about changed sections returns to the table.
HIEW ends the program. *Why:* The changed table is not lost.

## PE DOS stub jumps

[#889](https://github.com/stokaro/hiewbie/issues/889) compared F8 F8 on 25
DOS stubs written into `sections-32.exe` from
[`pe_header_edits.rs`](../tests/fixtures/pe_header_edits.rs) at 80×25, with
the panel also at 100×35. The panels, the summary and the Hex view match; the
[paired measurements](evidence/hiew-8.63-windows-screen-differences.json)
and `old_header_reads_any_pe_stub_like_hiew` in the
[cell tests](../crates/hiewbie/src/terminal/pe_edit_tests.rs) keep them.

### H21-18

**Approved by the owner on 2026-12-18** as an improvement over HIEW.
Set `e_cblp` to 90h, `e_cp` to 0 and `e_cparhdr` to 4 in
`sections-32.exe`, a 0A00h-byte file, press F8 F8 and then F2 GoOvr. Both
programs show `Overlay length 00000B70`, because the declared image size
wraps below zero in 32 bits. HIEW keeps GoOvr active and moves to the end of
the file: the first Hex row reads `00000A00:` with no bytes. It does the same
for F4 Image and F5 Entry when the load module or the entry lies past the end,
for example CS:IP `FFF0:0010` with entry `000FFF50`. Hiewbie grays these keys
in that case and keeps the panel open with `No file-backed DOS overlay`, `load
module` or `entry`, because its cursor always stays on a stored byte. A jump
whose target lies in the file behaves the same in both programs.

### H21-20

**Approved by the owner on 2026-12-19**, consistent with [H21-12](#h21-12).
F3 Edit in this panel opens HIEW's 15-row DOS header list
([#958](https://github.com/stokaro/hiewbie/issues/958)). Its frame, rows,
colors, value editor, `Number too great` alert and footer match the PE
header list, and F3 on `Bytes on last page` or `Pages in file` sets both
words from the file length in both programs. In `sections-32.exe` change
`Bytes on last page` to 1234h and press F9. HIEW writes `34 12` at 02h at
once and returns to Hex with `FRO`. Hiewbie stages the change as one edit
transaction and opens Hex edit with `DOS header staged | F9 saves | Esc
discards`. F9 in the view saves, and Escape or Undo discards. This is the
staging that [H21-12](#h21-12) approved for the PE header list, in a new
place. The regressions are `dos_stub_list_matches_hiew_cells_at_80x25_and_100x35`,
`dos_size_rows_calculate_both_words_from_the_file_length` and
`dos_list_update_stages_one_undoable_edit_for_save` in the
[cell tests](../crates/hiewbie/src/terminal/pe_edit_tests.rs).

### H21-21

**Approved by the owner on 2026-12-27.** F8 F10 opens HIEW's table of data directories
with the same frame, rows, colors and keys: F3 Edit, F5 RVA and F7 Clear
([#1311](https://github.com/stokaro/hiewbie/issues/1311)). The list that F3
opens has HIEW's two rows, `RVA` and `Size`. Two things differ:

- In HIEW, F9 in that list and F7 in the table write to the file at once.
  Hiewbie puts the change into the edit, as [H21-12](#h21-12) approved for the
  PE header list, and keeps the table open with
  `Import directory staged | Close the header, then F9 saves`.
- F2 Info opens a window with the place of the row, its target and what the
  parser found there. HIEW has no key in this slot.

The regressions are the
[directory tests](../crates/hiewbie/src/terminal/pe_directories_tests.rs).

### H21-22

**Pending** for [#1311](https://github.com/stokaro/hiewbie/issues/1311). An optional
header can have room for more than 16 data directories. In F8 F10 HIEW 8.63 shows the
first 16. Hiewbie shows the later rows too, as `#16` and up. The regressions are in the
[directory tests](../crates/hiewbie/src/terminal/pe_directories_tests.rs).

## RAW-01

**Decided by the owner on 2026-12-19: follow HIEW in the `hiew-8.63` profile.**
Hiewbie now matches every measured HIEW case, so this entry records a
decision, not a difference.

HIEW 8.63 has `ArmCodeDetection` in hiew8.ini, On by default since 8.00. With
it On, HIEW opened a generated raw file of A32 instructions in ARM (`a32`); with
it Off, the same file opened in x86-16 (`a16`), as hiewbie did. The owner chose:

- In the `hiew-8.63` profile, reproduce HIEW's rule. The profile's
  `arm_code_detection` is on, and hiew8.ini's `ArmCodeDetection` is imported
  ([settings](settings.md)).
- In hiewbie's standard profile, a separate, extensible detector set, on by
  default and switched with `raw_code_detection`. It covers A32, Thumb,
  AArch64 and RISC-V
  ([#1027](https://github.com/stokaro/hiewbie/issues/1027);
  [rules](commands.md#raw-code-detection)). It does not run in the
  `hiew-8.63` profile.
- An explicit choice always wins over detection: `--arch`, Shift+F1, or a
  decoder chosen in Ctrl+A. Recognized executables keep their metadata.

HIEW's rule was measured from outside, on 643 generated raw files at 80×25,
two of them also at 100×35. HIEW opened a file in ARM when all three held:

- The file held more than 64 bytes. A 64-byte file stayed x86, a 65-byte one
  did not.
- At least eight of the first sixteen little-endian words carried the AL
  condition. Words after the first sixteen did not count.
- At least one of the first 1024 bytes was below 8, in any position. A file
  of `pop {r4,lr}` (`E8BD4010`) stayed x86; changing any of its three low
  bytes to 00h to 07h, or one byte anywhere before offset 400h to 00h, made it
  ARM.

Hiewbie implements that rule (`hiew_arm_detection_matches_every_measured_probe`,
`hiew_arm_detection_matches_the_single_byte_sweeps`,
`hiew_arm_detection_reads_the_first_1024_bytes`,
`hiew_profile_starts_arm_looking_raw_files_in_a32_below_explicit_choices`).
The hiew32.exe code was not read.

## H05 native file replacement

The [Hex edit replay](reference/hiew-8.63.md#incomplete-hex-bytes) on
registered HIEW 8.63 for Windows x64 establishes the ordinary F9 outcome.
On a generated file, enter Hex edit with F3, type F over 00 and press F9.
The saved byte is F0. This observation establishes neither HIEW's handling
of a competing path nor its treatment of hidden metadata. These safeguards
are hiewbie storage decisions for EDIT-018. Neither is a finding about a
defect in HIEW.

### H05-01

**Accepted** by the owner on December 16, 2026 for
[#676](https://github.com/stokaro/hiewbie/issues/676) in
[#793](https://github.com/stokaro/hiewbie/pull/793). On native filesystems
without atomic exchange, F9 retains the displaced entry and publishes
without overwriting a competing file. If publication fails, it attempts
restoration to a vacant path. This preserves a competing writer's bytes
at the cost of a brief interval when the path is absent. Interruption can
require manual recovery. See the [storage policy](adr/0001-document-storage.md#initial-policy-and-limits),
[implementation](../crates/hiewbie/src/file/checked_rename/fallback.rs)
and [publication fault tests](../crates/hiewbie/src/file/save_faults.rs).

### H05-02

**Accepted** by the owner on December 16, 2026 for
[#677](https://github.com/stokaro/hiewbie/issues/677). In native file edit,
when FreeBSD system attributes or Windows audit policy are unreadable,
F9 warns of possible loss before replacement. Alt+S writes the edits
separately, Esc keeps them pending and Y permits replacement. This gives
the user a way to preserve the original. Even plain files require a choice
under those permissions. For a reviewed set, Esc returns to review and Y
confirms the disclosed risk. Use individual edits to save separate copies.
See the [decision and host fixtures](adr/0001-document-storage.md#hidden-metadata-and-separate-output),
[save commands](../crates/hiewbie/src/terminal/save.rs),
[batch confirmation](../crates/hiewbie/src/terminal/replacement.rs) and
[terminal regressions](../crates/hiewbie/src/terminal/tests.rs).

**In Help**, Saving: F9 asks first when the system hides attributes of the file that a
save can lose. *Why:* Alt+S writes a copy and keeps the original as it is.

### H05-03

**Approved by the owner on 2026-12-18** for
[#881](https://github.com/stokaro/hiewbie/issues/881) in
[#903](https://github.com/stokaro/hiewbie/pull/903). HIEW 8.63 has no
interrupted-save recovery, so there is no reference screen. Stop F9 on the
fallback path after the original was set aside and before the edit was
linked, so the path is empty and the original is in
`.hiewbie-reserve-*/original`. Open the path from the command line. A
centered window names the missing file and the reservation and asks `Move it
back` as an ordinary question ([WIN-01](#win-01)), over a blank function bar. Y links the
original back, removes the reservation and opens the file with
`Original file moved back. Run hiewbie --recovery FILE.` in the message line.
Esc, N or Ctrl+C changes nothing and exits with a message that names the
reservation. `hiewbie --recovery FILE` asks `Move it back to FILE? (Y/N)` on
a terminal, and `hiewbie --restore-original FILE` moves it back without a
prompt. Approval covers these three entry points and their messages.

On 2026-12-18 the owner asked for the same window when the path is opened
from Files or History ([#916](https://github.com/stokaro/hiewbie/issues/916)).
The window, its text, keys and blank function bar are the same; the list
and the document stay visible around it, as around other list alerts. Y
moves the original back and opens it with the same notice. Esc, N or Ctrl+C
changes nothing and returns to the list, whose message box shows
`FILE is missing. The original file is still in .hiewbie-reserve-*/original. Run hiewbie --recovery FILE.`
The current document stays open and unchanged. History covers a chosen row
and the F4 path. The argument list, Tab, Ctrl+F11, Ctrl+F12 and Alt+F10 show
that message without the window. See the
[offer](../crates/hiewbie/src/terminal/restore_offer.rs), the
[reservation tests](../crates/hiewbie/src/file/recovery/tests/reservation.rs),
the [CLI tests](../crates/hiewbie/tests/recovery_cli.rs), the
[History tests](../crates/hiewbie/src/terminal/file_history/restore_tests.rs),
the [Files tests](../crates/hiewbie/src/terminal/file_picker/restore_tests.rs)
and the [lifecycle fault replay](../scripts/pty_lifecycle_faults.py).

### H05-04

**Approved by the owner on 2026-12-25** for
[#1536](https://github.com/stokaro/hiewbie/issues/1536). HIEW 8.63 keeps
nothing of an edit that did not reach the file, so there is no reference
screen. An edit that a save or an earlier visit left behind is offered in one
window. A save asks with F3 or another command that changes bytes, or right
after an F9 that could not finish. A draft asks when the file is opened.

The window is a red HIEW question with `(Y)es, (N)o or (C)ancel ?` in its
lower border. Inside, blue Hex rows show the bytes before and after the edit,
with the changed ones in another color. Yes opens the same changes in Hex
edit. No erases the earlier edit and starts over. Cancel does not edit and
keeps everything. F1 shows the folder and the names of the files and how to
see them. The owner gave the three answers, the list of changes and the text
of F1. See the [command guide](commands.md#recovering-unsaved-edits), the
[window](../crates/hiewbie/src/terminal/unfinished.rs), its
[tests](../crates/hiewbie/src/terminal/unfinished_tests.rs) and the
[record tests](../crates/hiewbie/src/file/recovery/unfinished/tests.rs).

**In Help**, Saving: A window lists what an interrupted edit changed, and asks whether
to continue with it. *Why:* You see the old and the new bytes before you decide.

### H05-05

**Approved by the owner on 2026-12-27** for [#1308](https://github.com/stokaro/hiewbie/issues/1308) and
[#1340](https://github.com/stokaro/hiewbie/issues/1340). Change a byte and press F9.
HIEW 8.63 writes the byte into the file
([observation](reference/hiew-8.63.md#what-f9-does-to-the-file)), and a power loss in
the middle can leave a part of the edit. Hiewbie writes a complete new file beside the
original and exchanges the two, so the path has the old file or the new one. In a file of at
least 32 MiB it writes into the file as HIEW does, when the edit keeps the length and
changes at most 4 MiB. Before that it puts the old and the new bytes into a hidden
record beside the file and removes the record after the save.

After an interruption `hiewbie --recovery FILE` lists the ranges and asks `Put the
original bytes back into FILE? (Y/N)`, and `hiewbie --restore-original FILE` does it
without a question. In the editor the window of [H05-04](#h05-04) offers the edit. See
the [storage decision](adr/0001-document-storage.md#in-place-saves-of-large-files) and
the [tests](../crates/hiewbie/src/file/recovery/in_place/tests.rs).

The owner asked to check the rights, attributes and links of a file on both sides of the
limit of 32 MiB ([#1635](https://github.com/stokaro/hiewbie/issues/1635)). Both ways keep
the same metadata now. Before, a new file lost the hidden flag on macOS and the creation time
on macOS and Windows. The [table](adr/0001-document-storage.md#in-place-saves-of-large-files)
lists what each way keeps. For files with several names see [H05-07](#h05-07).

**In Help**, Saving: F9 writes a small file anew and exchanges the two, or writes the
changed bytes of a large one after a record of them. HIEW writes into the file at once.
*Why:* A power loss does not leave a half of your change.

### H05-06

**Approved by the owner on 2026-12-27** for [#1594](https://github.com/stokaro/hiewbie/issues/1594). On Windows
open a program that is running, press F3, change a byte and press F9. HIEW 8.63 stops at
F3 with a red window, `Sharing violation` and `(R)etry or (A)bort ?`
([observation](reference/hiew-8.63.md#what-f9-does-to-the-file)). Hiewbie shows `File in
use. Alt-S saves a copy. F9 works after its program ends.` in the message line when the
file is opened and after F3, and starts the edit. F9 repeats the message, writes nothing and
keeps the edit. The same edit can go to a copy with Alt+S, or into the file after the
program ends. `a_running_program_is_not_written_in_place` in the
[tests](../crates/hiewbie/src/file/recovery/in_place/tests.rs) checks the save.

The owner added that F9 must save in the same session when the program has ended
([#1631](https://github.com/stokaro/hiewbie/issues/1631)). While the message line says that
the file is in use, hiewbie looks at it once a second. When it is free, the line says `The
file is free again. F9 saves the edit.` without a key. Each save checks that the file is
the opened one and did not change. Otherwise F9 refuses it with the reason and keeps the
edit. `an_edit_of_a_running_program_is_saved_after_its_end` in the
[tests](../crates/hiewbie/src/terminal/pending_tests.rs) checks both with a real program.

**In Help**, Saving: A running Windows program can be edited. F9 works after its end,
and Alt+S saves a copy. HIEW refuses the edit. *Why:* The edit does not have to wait for
the program.

### H05-08

**Pending**, for [#1640](https://github.com/stokaro/hiewbie/issues/1640), the first of the owner's
proposals of 2026-12-27. HIEW 8.63 has no list of pending changes. Its F3 in an edit restores the
byte at the cursor. The list of hiewbie on Ctrl+U has a new key F3 with the label `Undo`: it takes back the
selected change, or all changes that Space marked with `*`. The others stay, and nothing asks,
because Ctrl+Z brings the changes again. The keys and the label wait for approval. The regressions are
[`f3_takes_back_one_change_and_leaves_the_others`](../crates/hiewbie/src/terminal/patches_tests.rs)
and
[`marked_changes_are_taken_back_together`](../crates/hiewbie/src/terminal/patches_tests.rs).

### H05-07

**Pending**, found in [#1635](https://github.com/stokaro/hiewbie/issues/1635). A file has two
hard links. Press F3, change a byte and press F9. HIEW 8.63 writes into the file, so the
change is under both names, and says nothing
([observation](reference/hiew-8.63.md#what-f9-does-to-the-file)). Hiewbie refused such a
file. It now writes into the file at any size, after the same recovery record as for a large
file, and F3 shows `The file has several names. F9 changes it under all of them.` in the
message line. An edit that changes the length or more than 4 MiB needs a new file, which would keep only one of
the names, so F9 refuses it with the reason and keeps the edit. Alt+S saves a copy. The
regression is `an_edit_of_a_file_with_several_names_is_visible_under_all_of_them` in the
[tests](../crates/hiewbie/src/file/recovery/in_place/tests.rs).

## Decode differences in #1014

Captured on 2026-12-19 for [#1014](https://github.com/stokaro/hiewbie/issues/1014)
with generated fixtures at 80×25, registered HIEW 8.63 and a Windows build of
hiewbie in the same Windows console. The owner decided each entry on
2026-12-19 after seeing the paired views. The Decode titles of NE, LE and LX
images and the bottom row after F5 Entry now match HIEW
([reference](reference/hiew-8.63.md#x86-reference-search)).

### ARM-10

**Approved by the owner on 2026-12-19** as an improvement over HIEW. A raw
file of Thumb NOPs, `00BF`, holds IT EQ, `08BF`, at 3Ch and ADDS r0,#1,
`0130`, at 3Eh. In Thumb Decode, Goto 3C. HIEW has no IT: it shows `#UD` for
`00BF` and `08BF` and `add r0,#1` without the condition. Hiewbie shows `nop`,
`it eq` and `addeq r0,#1`. In the ARM ARM (DDI 0406C, IT) the instruction
after IT EQ executes only if EQ holds, and the unified form names the
condition, for the same reason as [ARM-01](#arm-01).

**In Help**, ARM: Thumb code shows it eq and the condition of the next instructions.
HIEW does not know IT. *Why:* The condition decides whether the instruction runs.

### ARM-11

**Approved by the owner on 2026-12-19** as an improvement over HIEW.
Halfwords `00F0` fill 0 to 23h, IT EQ is at 24h and ADDS r0,#1 at 26h. In
Thumb Decode, Goto 26. Whether 24h starts an instruction depends on where
the `00F0` run starts, and the file start is more than 18 bytes back.
Hiewbie marks the first row `IT?` because its IT state cannot be proven;
HIEW has no IT state and no marker. Four decoded rows without an IT end the
uncertainty, so a later row follows the rows above it: after `b.w` at 22h,
26h is `adds r0,#1`
(`thumb_rows_after_an_unknown_start_do_not_take_a_state_from_another_boundary`).

### NE-01

**Approved by the owner on 2026-12-19** as an improvement over HIEW. The
generated NE image `with_indirect_near_slots` has `call w,cs:[00016]` at
the entry and `jmp d,cs:[0001A]` at 0010h. The CALL slot holds 000Ch, and
the JMP slot has an offset32 fixup to 000Eh. HIEW gives neither row a label
key. Hiewbie gives them `--↓1` and `--↑2` and marks the destinations; the
key follows the checked destination and `navigate.open-branch-slot` opens
the slot. HIEW gives the same keys to memory operands in PE.

### NE-02

**Approved by the owner on 2026-12-19:** follow HIEW without its stray byte.
On the entry row of the same image HIEW writes the resident name in the
address column as `First☺:`. The `☺` is 01h, the low byte of the ordinal
that follows the name in the table. Hiewbie wrote `.00010004:` and now
writes `First:`, the first resident name of an entry that starts on the
row, as it does for LE and LX export names
(`dos_ne_le_and_lx_titles_and_entry_match_hiew`).

### DOS-01

**Approved by the owner on 2026-12-19** as an improvement over HIEW. The
generated DOS MZ image `near_slot_mz` has `call w,cs:[00020]` at the entry.
The slot is backed by the load module and untouched by relocations. HIEW
gives the row no label key; hiewbie gives it `--↓1`, as in
[NE-01](#ne-01).

### DOS-02

**Approved by the owner on 2026-12-19** for Decode: keep hiewbie as it is.
In DOS MZ Decode HIEW numbers rows by physical file offset, `00000074`, and
its title shows no format tag: `a16     00000074`. Hiewbie numbers Decode rows
by load-module address, `.00000034`, the file offset minus the header, and
writes `a16  MZ         .00000034`. CS-relative operands and F5 Entry use
load-module addresses. Hex rows show physical offsets in both. HIEW's Hex
title is `00000074`, and hiewbie's is `MZ          00000074`. The owner left
the Hex title to the project on 2026-12-19; it keeps `MZ` to stay consistent
with Decode.

### LX-01

**Approved by the owner on 2026-12-19** as an improvement over HIEW. A
generated LX image has `mov eax,[000010040]` and `call d,[000010040]`, whose
slot holds the entry address. The branch rows, keys and targets match. HIEW
gives the two memory rows no key; hiewbie gives them `--↓4` and `--↓5`. An LE
image gives the same rows. HIEW gives the same keys to memory operands in
PE.

## HEM-01

**Approved by the owner on 2026-12-17.** Open a generated PE32 with a wrong checksum using `--read-only`
in the macOS portable runtime. Press F11 and run the CheckSumAdjust 1.33
command **Adjust file to conform PE CheckSum**. HIEW 8.63 has no such
session, so the [licensed replay](evidence/hem/checksum-adjust-read-only-hiew-863.json)
sets the file's read-only attribute instead. The module still writes the
same three bytes as on a writable file and shows its own
"File successfully adjusted!" message. hiewbie refuses the write, stops the
module and leaves the file unchanged. The HEM module dialog names the module and
the refused change. It wraps a long outcome, note or error over up to three
rows instead of cutting it at the dialog edge. A user who opened the file
read-only must reopen it for writing to adjust the checksum. The paired
80×25 views were shown privately. Approval covers modules in the portable
runtime that try to change a read-only document or another file granted only
for reading, and the wrapped outcome, note and error rows of the result
dialog. See `checksum_adjust` in the
[catalog tests](../crates/hiewbie/src/terminal/hem_catalog_tests.rs) and
[ADR 0011](adr/0011-portable-hem-runtime.md).

## H24 macro slots

These entries compare the Ctrl+Minus list of nine slots, which follows HIEW
8.63 for FK-48, with the reference at 80×25 in the #920 captures. The owner
decided MAC-01 to MAC-04 on 2026-12-18 and MAC-05 to MAC-08, from the #920
replay measurements, on 2026-12-19, after seeing the paired views. The cell and
state tests are in
[`macros_tests.rs`](../crates/hiewbie/src/terminal/macros_tests.rs).

### MAC-01

**Approved by the owner on 2026-12-18.** Record Right, Right into slot 0,
open the list and press I. HIEW ignores the key. Hiewbie opens the commands
of the selected slot with their arguments, where U, D and X or Delete reorder
and remove steps, as the former Macros panel did; the slot then counts as
changed. Without this view a wrong step can only be fixed by recording again.
The regression is
[`macro_list_keeps_hiewbies_steps_names_and_command_counts`](../crates/hiewbie/src/terminal/macros_tests.rs).

**In Help**, Macros: I in the list of macros shows the steps, and you can move or remove
one. *Why:* You can repair a macro without a new recording.

### MAC-02

**Approved by the owner on 2026-12-18.** In the list, select the empty slot
1, press F5, type `xy` and press Enter. HIEW marks slot 1 with `*` and shows
`xy` in the Name column of every empty slot. Hiewbie marks slot 1 and shows
`xy` only there. The other empty slots have no name of their own in HIEW
either, so their rows show a name that belongs to slot 1. The regression is
[`macro_list_keeps_hiewbies_steps_names_and_command_counts`](../crates/hiewbie/src/terminal/macros_tests.rs).

### MAC-03

**Declined by the owner on 2026-12-18.** Hiewbie now follows HIEW where the
keys differ. Copy a recording into slot 7 with F2 and press Ctrl+7 in the
editor: HIEW plays slot 7. Hiewbie plays it in the Windows console with
win32-input-mode and with the kitty keyboard protocol, which report Ctrl+7
apart from Ctrl+/. Legacy terminals send both as the same control byte, so
there that byte stays the Help alias and Enter on slot 7 in the list plays
the slot. The regressions are
[`ctrl_7_plays_slot_7_only_where_the_terminal_tells_it_from_ctrl_slash`](../crates/hiewbie/src/terminal/macros_tests.rs)
and
[`only_the_kitty_protocol_tells_ctrl_7_from_ctrl_slash`](../crates/hiewbie/src/terminal/lifecycle/tests.rs).

### MAC-04

**Approved by the owner on 2026-12-18.** Record F5, `2`, Enter and open the
list. HIEW counts three keys in the Keys column. Hiewbie counts one command,
the accepted Goto, because a recording keeps accepted commands and their
arguments rather than keys (KEY-008 in the
[compatibility contract](compatibility.md#2-compatibility-contract)). The
regression is
[`macro_list_keeps_hiewbies_steps_names_and_command_counts`](../crates/hiewbie/src/terminal/macros_tests.rs).

### MAC-05

**Approved by the owner on 2026-12-19** with a command-line extension.
Record Right into slot 0 at offset 0, move to 21h and play the slot with
Enter in the list or Ctrl+0. HIEW 8.63 replays the key at the cursor and moves
to 22h. Hiewbie first restored the mode and offset the recording started
from, which a portable recording carries, and moved to 1, so each replay
landed on the same place. Interactive playback now starts at the cursor in
the current mode and context, without the recorded setup or the file check
([`a_slot_plays_at_the_cursor_in_the_current_mode_like_hiew`](../crates/hiewbie/src/terminal/macros_tests.rs)).
`--macro` and `--replay-commands` keep the recorded start by default, and the
hiewbie options `--replay-offset` and `--replay-mode` replace the recorded
offset and mode for reusable automation
([`a_startup_macro_starts_where_it_was_recorded_unless_told_otherwise`](../crates/hiewbie/src/terminal/macros_tests.rs),
[`a_playback_starts_where_its_policy_says_and_keeps_the_recording`](../crates/hiewbie-core/src/command/script.rs)).
The recording format does not depend on where a playback starts.
[#1294](https://github.com/stokaro/hiewbie/issues/1294) completed the rule for
every movement key and for an edit. In HIEW 8.63 a macro of F3, `41`, Down and
Left plays again in Hex edit and changes the next row, and a recording can also
start there. Hiewbie kept Down, End and the page keys with their offset and
refused to record or play in an edit
([`a_recorded_movement_is_the_same_from_another_place`](../crates/hiewbie/src/terminal/macros_tests.rs),
[`a_macro_works_in_an_edit_like_hiew`](../crates/hiewbie/src/terminal/macros_tests.rs)).

[#1479](https://github.com/stokaro/hiewbie/issues/1479) records the paging keys
as keys, so a slot turns a page of its own window from every row, as HIEW does
([`a_page_key_turns_the_page_from_every_row`](../crates/hiewbie/src/terminal/macros_tests.rs)).

In HIEW a played F3 is Undo when an edit is open; [MAC-10](#mac-10) has the
difference.

### MAC-06

**Declined by the owner on 2026-12-19.** Hiewbie now follows HIEW
([`ctrl_digit_on_an_empty_slot_shows_hiews_not_loaded_window`](../crates/hiewbie/src/terminal/macros_tests.rs)).
With slot 1 empty, press Ctrl+1 in the editor. HIEW 8.63 shows
`Macro 1: not loaded` in a 44×3 message (11,18 at 80×25) over a blank footer;
the next key closes it and does nothing else. Hiewbie did nothing. Ctrl+9
does nothing in either, as there is no slot 9.

### MAC-07

**Declined by the owner on 2026-12-19.** Hiewbie now follows HIEW
([`macro_questions_and_errors_use_hiews_red_windows`](../crates/hiewbie/src/terminal/macros_tests.rs)).
In the list, select the empty slot 1 and press Enter. Both show a 44×3
message in the same place; HIEW 8.63 says `Macro 1: not loaded` and hiewbie
said `Macro 1 is empty`.

### MAC-08

**Declined by the owner on 2026-12-19.** Hiewbie now follows HIEW
([`leaving_asks_to_store_each_changed_slot`](../crates/hiewbie/src/terminal/macros_tests.rs)).
Record into slot 0 and press Esc in the view without storing it. Both ask in
a 44×3 window with `(Y)es or (N)o ?` on the lower frame; HIEW 8.63 asks
`Save macro #0 "" changes`, with the slot name in quotes, and hiewbie asked
`Store the changes to macro 0?`. The Unload question in the list keeps
hiewbie's text; HIEW's was not measured.

### MAC-09

**Approved by the owner on 2026-12-24** for [#1294](https://github.com/stokaro/hiewbie/issues/1294). Press
F3 in Hex, then Ctrl+Minus. HIEW 8.63 does nothing in an edit. Hiewbie opens
the list of macros there, because a slot also plays in an edit: the list shows
what each slot holds and plays any of them with Enter. The edit stays pending.
The regression is
[`macro_management_preserves_pending_bytes_and_input`](../crates/hiewbie/src/terminal/tests.rs).

### MAC-10

**Approved by the owner on 2026-12-27** for [#1480](https://github.com/stokaro/hiewbie/issues/1480). Open a file of
400h bytes of 33h in Hex and go to 100h. Record F3, `4`, `1`, Down and Left from the
view, play the macro twice in the edit and press F9. HIEW 8.63 has 41h at 100h, 111h and
122h ([measured](reference/hiew-8.63.md)): the played F3 is Undo, as F3 is in an edit,
and Undo also moves on by one byte. Hiewbie has 41h at 100h, 110h and 120h. It records
the command that starts an edit, and this command does nothing in one, so a macro that
starts with F3 changes the same column in each row. The same keys pressed by hand give
HIEW's offsets in both programs. Regression:
[`a_macro_with_f3_changes_the_same_column`](../crates/hiewbie/src/terminal/macros_tests.rs).

**In Help**, Macros: A macro that starts an edit also works inside an edit. In HIEW its
F3 becomes Undo. *Why:* The macro does the same each time.

### MAC-11

**Approved by the owner on 2026-12-27** for [#1480](https://github.com/stokaro/hiewbie/issues/1480). Record a macro
with an edit and press F9 before the recording ends. HIEW 8.63 saves the file and records
the key, so a playback also saves. Hiewbie refuses F9 with `Stop the recording before
saving or switching files` and goes on with the recording. A macro therefore never
writes to a file, and its changes stay in the edit until the user presses F9.
Regression:
[`a_recording_refuses_to_save`](../crates/hiewbie/src/terminal/macros_tests.rs).

The owner added that a macro can be applied to the whole draft before one F9. See
[MAC-12](#mac-12).

**In Help**, Macros: A recording refuses F9, so a macro never saves. HIEW records F9.
*Why:* You look at the changes before one F9.

### MAC-12

**Pending**, for [#1637](https://github.com/stokaro/hiewbie/issues/1637). The owner asked on
2026-12-27 for a macro over the whole draft with one F9 after it. The key and its label wait for approval.
Record a change of one row that ends on the next row, open the list with Ctrl+Minus and press F3. In
HIEW 8.63 F3 has no label there, is drawn as available and does nothing. Loop repeats the slot until Esc, also when the
last row stays the same.

In hiewbie the slot has the label `Apply`. F3 plays the macro over the marked block, or from
the cursor to the end of the file, without the delay of the slot. The run ends when the next
pass would start behind the range or the macro does not move forward. A pass that fails, that
Esc stops, or that would write behind the block or make the file longer is taken back as a
whole. The message line says `Applied 47 times, 94 changes. Ctrl+Z takes it back.`, and one
Ctrl+Z takes back the whole run. Nothing is saved before F9. The regressions are
[`f3_applies_a_macro_to_the_end_of_the_file_as_one_step_of_undo`](../crates/hiewbie/src/terminal/macros_tests.rs),
[`f3_applies_a_macro_inside_the_block`](../crates/hiewbie/src/terminal/macros_tests.rs)
and [the tests of the passes](../crates/hiewbie-core/src/command/passes_tests.rs).

## Patch files

### PATCH-01

**Pending**, for [#1643](https://github.com/stokaro/hiewbie/issues/1643), the fifth of the owner's
proposals of 2026-12-27. HIEW 8.63 has no patch files. The list of pending changes, on Ctrl+U,
has the new key F4 with the label `Import`. It asks for a file in the
[patch format](patch-format.md) of hiewbie, compares the original bytes and puts the changes into the edit.
When the replaced bytes are the same and others differ, the editor applies the patch and says so,
because the user sees the changes before F9. The command `--apply-patch` refuses such a file. The key, its label
and this rule wait for approval. The regression is
[`f4_puts_the_changes_of_a_patch_file_into_the_edit`](../crates/hiewbie/src/terminal/patches_tests.rs).

### PATCH-02

**Approved by the owner on 2027-01-01**, for [#256](https://github.com/stokaro/hiewbie/issues/256). HIEW 8.63 has no list of pending
changes and no groups. In hiewbie F5 in the list of pending changes (Ctrl+U) opens the
[patch groups](patch-format.md#patch-groups):

```text
╔═    Group                              Size    First at ═════════════╗
║ [x] Skip the check                      2 B    00000000              ║
║ [ ] Second                              2 B    00000102 chosen on    ║
║                                                                      ║
║ For the old format                                                   ║
║                                                                      ║
╚════════════════════════ 'Space' = on or off ═════════════════════════╝
 1Help   2Add    3Name   4Note   5Chosen 6       7Accept 8Delete
```

The groups are in a file beside the inspected one, `NAME.hiewbie-groups.json`. After a start they are off until F5,
because a program should not change a file that was only opened. Test:
[`groups_take_a_name_switch_their_bytes_and_leave_other_edits`](../crates/hiewbie/src/terminal/patches_tests.rs).

**In Help**, Hex: F5 in the list of changes (Ctrl+U) keeps changes as named groups, which go on and off.
HIEW has no such list. *Why:* You can compare two experiments without making them again.

## Navigation

### NAV-01

**Pending**, for [#1642](https://github.com/stokaro/hiewbie/issues/1642), the fourth of the owner's
proposals of 2026-12-27. After Goto `10`, `100` and `280`, Backspace returns to `100`, `10` and `0`, and then
starts at `100` again ([observation](reference/hiew-8.63.md)). HIEW 8.63 has no way forward: from `10` the way to `280` leads
through the whole cycle, and a place that no jump started from is not in it. In hiewbie Alt+Backspace goes
to the place that Backspace left, with its view and rows, up to 256 times. A new jump ends
this way, as in a browser. Backspace alone works as in HIEW. The key waits for approval. The
regressions are
[`forward_repeats_the_way_that_the_returns_took`](../crates/hiewbie-core/src/navigation_tests.rs),
[`forward_follows_branches_and_reference_hits_again`](../crates/hiewbie-core/src/navigation_tests.rs)
and
[`alt_backspace_goes_forward_with_the_rows_of_the_place`](../crates/hiewbie/src/terminal/tests.rs).

## Help

### HLP-01

**Pending**, for [#1644](https://github.com/stokaro/hiewbie/issues/1644), the sixth of the owner's
proposals of 2026-12-27. Press F1 and then `D`. HIEW 8.63 has no such key. Hiewbie opens a window
of the size of its Help with the differences from HIEW 8.63, one or two sentences each, the reason and the
ID of the entry here. Typed letters search it, and the title has the words and the number of
entries found. Esc returns to Help. The command `view.hiew-changes` opens it too. The key and the
window wait for approval. The regressions are
[`help_lists_the_differences_from_hiew_and_filters_them`](../crates/hiewbie/src/terminal/tests.rs)
and
[`the_list_of_help_is_the_one_of_the_register`](../crates/hiewbie/src/terminal/differences.rs).

## Files

### FILE-01

**Approved by the owner on 2026-12-27** for [#994](https://github.com/stokaro/hiewbie/issues/994).
In [Files on Windows](reference/hiew-8.63.md#file-listing) at 80×25 and 100×35, HIEW 8.63
leaves F5 blank while Alt is held. In hiewbie, Alt+F5 `Info` identifies the selected file or archive
member without replacing the open document. The window shows the path and file details, followed
by the type and the executable facts from `--identify`. PgDn and PgUp in its frame indicate more
rows. Esc returns to the same selection. A slow read shows progress and accepts Esc.
F1 → I → F2 in the editor and File → File information in the browser show the same summary
of the current bytes, including pending edits. The browser only has the metadata the page can read.
Identifying a file costs an extra read on request, and the browser download includes the type rules.
See [Files tests](../crates/hiewbie/src/terminal/file_picker/shelf_tests.rs),
[editor tests](../crates/hiewbie/src/terminal/file_picker/information.rs) and
[browser tests](../scripts/web_smoke.mjs).

**In Help**, Files: Alt+F5 Info shows the type of the selected file and details about a program.
HIEW leaves Alt+F5 blank in Files. *Why:* You can check a file inside an archive before opening it.

### FILE-02

**Approved by the owner on 2026-12-28.** The
[Files window in HIEW 8.63](reference/hiew-8.63.md#file-listing) on Windows
x64 at 80×25 and 100×35 identifies directories in the size column.
The hiewbie wide layout adds a one-cell prefix to the name. Use the host
path separator for a directory and the
[Midnight Commander type marks](https://source.midnight-commander.org/man/mc.html)
for executable files, links and special filesystem entries. A plain file
has a one-cell indent when the list includes a subdirectory. A prefix can
consume the last available cell of a long name. The classic layout keeps
the original name geometry. The [Files tests](../crates/hiewbie/src/terminal/file_picker/tests.rs)
check the marks, crop boundary, filtering and opening by the actual path.

**In Help**, Files: Wide Files puts the directory separator or the file type before the name. *Why:* The type is visible beside the name even when the size and Mode columns are far away.

### FILE-04

**Approved by the owner on 2027-01-01**, for [#257](https://github.com/stokaro/hiewbie/issues/257). HIEW 8.63 compares no files. Its modules
CRACK and others list the differences of two files at equal offsets. In hiewbie Alt+D shows the open file and
another one, one above the other, as vbindiff does:

```text
 ► old.bin                                   00000200 of 00001000
 000001F0:  01 02 03 04-05 06 07 08-09 0A 0B 0C-0D 0E 0F 10  ☺☻♥♦♣♠•◘○◙♂♀♪♫☼►
 00000200:  74 05 90 90-...
   new.bin                                   00000240 of 00001040  1 anchor
 00000230:  01 02 03 04-05 06 07 08-09 0A 0B 0C-0D 0E 0F 10  ☺☻♥♦♣♠•◘○◙♂♀♪♫☼►
 00000240:  EB 05 90 90-...
 2 bytes changed
 1Help   2Export 3Unlink 4Anchor 5Goto   6PrevDf 7NextDf 8Forget 9Reread
```

Red is used here for bytes that differ, and not for a warning. Alt+D has no function in HIEW. Without an anchor
the lower title says `by offset` and the message `3584 bytes differ at equal offsets`, because a few inserted bytes
give every later byte another partner. Tests: [`compare_tests.rs`](../crates/hiewbie/src/terminal/compare_tests.rs).

**In Help**, Files: Alt+D compares the open file with another one, and F4 pairs two places. HIEW compares no
files. *Why:* You see both files at the place of a difference.

### LIVE-01

**Pending**, for [#262](https://github.com/stokaro/hiewbie/issues/262). HIEW 8.63 has no interface for other programs except
its modules. In hiewbie the command `session.share` (F1, `/`) opens a window that lets one program work in the session
([ADR 0020](adr/0020-live-sessions-over-mcp.md)):

```text
╔════════════════ Share this session with a program ═════════════════╗
║ State    Claude is connected, 12 calls                             ║
║ Edits    ask about each one                                        ║
║ Client   hiewbie --mcp --session 4711                              ║
╚═════════ It reads and moves here as you do. Only you save ═════════╝
 1Help   2Stop   3Edits  4Discon
```

While the session is shared, the title has `MCP waiting` or `MCP connected` in the place of the version. A proposed
change is an ordinary question: who changes how many bytes at which offset, the old and the new bytes, and the reason. Tests:
[`live_tests.rs`](../crates/hiewbie/src/terminal/live_tests.rs) and the PTY scenario `live_session`.

### FILE-05

**Pending**, for [#1813](https://github.com/stokaro/hiewbie/issues/1813). HIEW 8.63 compares no files. In the
comparison of hiewbie F10 `Align` finds inserted and removed bytes and sets the anchors that F4 sets by hand:

```text
 1 new anchor: 32 bytes inserted, 0 removed, 1 changed
 1Help   2Export 3Unlink 4Anchor 5Goto   6PrevDf 7NextDf 8Forget 9Reread10Align
```

The comparison does not do it at its start, because a large file takes time. Tests:
[`align/tests.rs`](../crates/hiewbie-core/src/compare/align/tests.rs),
[`f10_finds_an_insertion_and_keeps_the_anchors_of_the_user`](../crates/hiewbie/src/terminal/compare_tests.rs).

### FILE-03

**Approved by the owner on 2027-01-01.** Start hiewbie with a mask, such as `hiewbie *.dll`
([#1794](https://github.com/stokaro/hiewbie/issues/1794)). The
[list of files](reference/hiew-8.63.md#masks-on-the-command-line) is that of HIEW 8.63.
There are two differences. A mask without a file is an error that names the mask, and
HIEW leaves it out without a word. `/s` works on Windows only, because it is a path
elsewhere, and `--subfolders` works on every system. Tests:
[`masks_give_files_in_the_order_of_names_and_folders`](../crates/hiewbie/src/file/masks.rs),
[`a_mask_fills_the_list_of_files`](../crates/hiewbie/src/main.rs).

**In Help**, Files: A mask on the command line that fits no file is an error. HIEW leaves it out. *Why:* A
typing mistake does not go unnoticed.

## Addresses

### ADR-01

**Pending**, for [#1641](https://github.com/stokaro/hiewbie/issues/1641), the second of the owner's
proposals of 2026-12-27. HIEW 8.63 shows either the file offset or the address, and Alt+F1 switches between
them. No window has both, and an RVA is only in the header windows. In hiewbie Alt+A opens a window with
all numbers of the byte at the cursor, in the form of the Row window of Decode:

```text
╔═════════ Addresses ══════════╗
║ File offset  0000021A        ║
║ Address      .0040101A       ║
║ RVA          0000101A        ║
║ Section      .text, byte 1Ah of 200h ║
╚══════════════════════════════╝
```

A number that does not exist has the reason in its place, for example `none, no section has this
byte` after the last section, or `none, only PE and TE files have it`. With a Base the window has
its number too. Goto takes `rva 101A` or `rva:101A`, which is never an offset or an address. The dotted form of HIEW,
`.101A`, works as before. The key and the window wait for approval. The regressions are
[`a_pe_byte_has_every_number_and_goto_takes_each_of_them`](../crates/hiewbie-core/src/command/addresses.rs)
and
[`alt_a_shows_all_numbers_of_the_byte`](../crates/hiewbie/src/terminal/pe_edit_tests.rs).

## ARC Archives

HIEW 8.63 has no archive support. It opens an archive as any other file.

### ARC-01

**Approved by the owner on 2026-12-25** for
[#995](https://github.com/stokaro/hiewbie/issues/995), and with the menu for
[#1560](https://github.com/stokaro/hiewbie/issues/1560). Select `tools.zip` in Files
and press Enter. HIEW 8.63 opens the bytes. Hiewbie asks first, in the frame of
HIEW's small menus:

```text
╔═════════ tools.zip ══════════╗
║ Open a file from the archive ║
║ Open the archive itself      ║
╚══════════════════════════════╝
```

The second item opens the bytes, and Esc opens nothing. The first one shows the
members in the list of Files, with the packed size in the attribute column:

```text
╔═C:\games\tools.zip══════════════════════════════════════╗
║ ..          │>UP---DIR<│Packed    │---Date---│--Time-- ║
║ docs        │>SUB--DIR<│          │17-04-2026│12:20:15 ║
║ HELLO.EXE   │      2560│       229│17-04-2026│12:20:15 ║
```

Alt+F7 `Archiv` and Alt+F8 `Bytes`, which HIEW leaves blank in Files, list the
members or open the bytes of the selected file without the menu. The profile
key `archives` is `ask`, `list` or `bytes`. The `hiew-8.63` profile uses `bytes`.
The same rules hold for an archive inside an archive and for one on the command
line. Regressions:
[`enter_asks_whether_to_open_an_archive_or_a_file_from_it`](../crates/hiewbie/src/terminal/file_picker/shelf_tests.rs),
[`an_archive_is_listed_like_a_directory`](../crates/hiewbie/src/terminal/file_picker/shelf_tests.rs),
[`alt_f7_and_alt_f8_choose_between_members_and_bytes`](../crates/hiewbie/src/terminal/file_picker/shelf_tests.rs)
and `archive_members` in the [PTY suite](../scripts/pty_smoke.py).

**In Help**, Files: A ZIP or another archive asks whether to open a file from it or the
archive itself. HIEW opens the bytes of the archive. *Why:* You can work with a file
without unpacking the archive first.

### ARC-02

**Approved by the owner on 2026-12-25** for
[#995](https://github.com/stokaro/hiewbie/issues/995). An encrypted archive asks
for its password in the window that HIEW uses for a file name, with the title
`Password` and the name of the archive under the field. The field shows asterisks.
F2 `Show` shows the password until F2 `Hide` or until the window closes. After a
wrong password the window comes back with `The password is wrong` and with the
password in the field, hidden, so that it can be corrected. The password goes into
no input history, settings file or log. Regressions:
[`a_password_is_on_the_screen_only_while_f2_shows_it`](../crates/hiewbie/src/terminal/archive_open_tests.rs),
[`a_wrong_password_comes_back_hidden_and_can_be_corrected`](../crates/hiewbie/src/terminal/archive_open_tests.rs)
and `archive_password` in the [PTY suite](../scripts/pty_smoke.py).

**In Help**, Files: An archive with a password asks for it, and F2 shows what you typed.
*Why:* HIEW has no archives.

### ARC-03

**Approved by the owner on 2026-12-25** for
[#995](https://github.com/stokaro/hiewbie/issues/995). The title of a member begins
with the name of the archive, `tools.zip/HELLO.EXE`, where the file name field has
room. At 80 columns the field has 15 cells, so it usually shows only `HELLO.EXE`.
The last field of the title says `Archive RO` for as long as the member is open, in
place of the version, as `Device RO` does for a device:

```text
▲    HELLO.EXE        ↓FRO --------                  00000000│Archive RO
```

Regression:
[`the_title_names_the_archive_where_it_fits_and_always_says_archive`](../crates/hiewbie/src/terminal/archive_member_tests.rs).

### ARC-04

**Approved by the owner on 2026-12-27** for [#1563](https://github.com/stokaro/hiewbie/issues/1563). Select a
self-extracting program in Files and press Enter. HIEW 8.63 opens the program.
Hiewbie sees the archive behind its image and asks, in the menu of
[ARC-01](#arc-01). The program is the first item, so Enter twice does what HIEW does:

```text
╔═════════ setup.exe ══════════╗
║ Self-extracting ZIP archive  ║
║ Open the program itself      ║
║ Open a file from the archive ║
╚══════════════════════════════╝
```

A program without an archive opens at once. With the setting `archives` at `list` or
`bytes` there is no question and the program opens. Regressions:
[`a_program_with_an_archive_behind_it_is_recognized`](../crates/hiewbie/src/archive_tests.rs),
[`the_menu_of_a_self_extracting_program_offers_the_program_first`](../crates/hiewbie/src/terminal/archive_open_tests.rs)
and
[`enter_asks_whether_to_open_an_archive_or_a_file_from_it`](../crates/hiewbie/src/terminal/file_picker/shelf_tests.rs).

The owner asked for the first line, which says why there is a question and names the format:
ZIP, 7z or RAR ([#1634](https://github.com/stokaro/hiewbie/issues/1634)).
