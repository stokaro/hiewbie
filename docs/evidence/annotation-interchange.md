# Names, saved colors and interchange

H22, META-001 and META-003. The measured behavior below covers the
[annotation contract](../annotations.md). The [candidate changes](https://github.com/stokaro/hiewbie/commit/1945026f8af1dfe8f3186b14bad3acccfb126be5)
have separate terminal and packaged browser regressions. Use generated
data only. Coordinates start at zero.

## Windows comparison

In Windows Server 2022 x64 console sessions, open eight repetitions of
ASCII `0123456789ABCDEF` at file offset 4 in Hex. Send separate console
events with keyboard flushing off. The paired programs were registered
8.63 and [hiewbie at d40d374e](https://github.com/stokaro/hiewbie/actions/runs/49783983044).
The source length, bytes and last write time survived every session.
These are observations of fields, positions and attributes. They do
not establish physical-key timing or acceptance of every screen cell.

| Action | Registered 8.63 | Earlier candidate | Current regression |
| --- | --- | --- | --- |
| Shift+F12, type AlphaMix, Enter. Type a semicolon, CommentOne, Enter. | At 80×25 and 100×35 the field starts at (9,12) and (9,17), respectively. The double border starts at column 7. Text is white on cyan (3Fh). | Input starts at (7,12) and (17,17), white on black. | Both field origins, borders, colors and caret after Help match the measured positions. |
| Replace the name with DropMe and cancel. Reopen, replace with BetaMix and replace the comment with NoteTwo. | Escape leaves AlphaMix and CommentOne at 4. Both accepted replacements remain at 4. | Same stored results. | Escape preserves both entries. The field accepts changes without writing file bytes. |
| Move right twice, F12, Down, Enter. | At either size the frame starts at (6,3). Name and comment text start at (19,4) and (19,5). White on black (0Fh) follows focus from row 4 to 5. The other row is blue on cyan (31h). Return lands at 4. | Rows 8 and 9 or 13 and 14. The comment starts four columns before the name. Return lands at 4. | Both rows, focus stripes, and the return to 4 are checked. Backspace restores 6. |
| From the initial pair at 80×25 clear the name with eight Backspaces, Enter. Clear the comment with ten Backspaces, Enter. | Only the comment remains after the first accept. F12 has neither entry after the second. | First accept leaves the empty field open with a validation error. | Accepted empty edits remove only the saved ID. Escape and an empty new field cannot delete an entry. |
| Multiply, Right twice, Multiply. Alt+M, Escape. Move past the end. | Bytes 4–6 retain the selection (5Eh). | Same. | Cancel leaves the selection and clean metadata. A full color table refuses the new range without consuming that block. |
| Repeat, choose cyan, move to 9. | Four Up events and Enter in the observed palette. Digits at 4–6 now have attribute 30h, against 1Bh on either side. | Key 2 leaves the selection (5Eh) over the stored mark. Without the selection, cyan and ordinary bytes share 1Bh. | The completed block clears on success. All three bytes have black digits on cyan. Temporary extension colors retain their underline. |
| Follow and remove the range. | At 9, Alt+N then Enter cleared the three highlighted bytes in the measured run. | Alt+N moves to 4. In Names, Delete removes the selected range. | Follow lands at 4. Removing the range preserves that cursor and the file. |

[Native cell tests](../../crates/hiewbie/src/terminal/annotation_view_tests.rs)
exercise both sizes, four narrow resizes, the four named colors and
attribute 4Eh in Hex, Text and Decode. The [Chromium replay](../../scripts/web_smoke.mjs) compares
six distinct computed palettes (ordinary, four named colors and attribute 4Fh) on
single-byte instructions, then compares the bytes and modification time
of the original file. The earlier browser Text view lost all four styles.
Selection and search retain priority. See the [H22 decisions](../ux-deviations.md#h22-annotation-controls)
for the command and presentation differences.

## Names at the cursor and the Alt+M palette

Later registered 8.63 sessions on the same Windows console used the same
data and separate console events. The fixtures and their write times were
unchanged. Rows and columns are screen cells from zero.

| Action | Registered 8.63 | hiewbie regression |
| --- | --- | --- |
| Name AlphaMix and comment CommentOne at 4, cursor on screen row 1. | AlphaMix on row 5 and `; CommentOne` on row 6 from column 12, black on gray (70h), over the byte rows. Both disappear when the cursor leaves the byte and return with it. The same rows at 100×35. A comment alone takes the first row. | `h22_hex_prints_the_name_and_comment_over_the_rows_as_hiew_does` |
| Repeat with the cursor on rows 7, 8 and 18 to 23 at 80×25. | From the cursor on row 18 the text starts four rows below it (22). From row 19 on it starts four rows above it (15 to 19), with or without a comment. Long text stops at column 77 at 80 columns. | `h22_hex_notes_move_above_the_cursor_near_the_last_row_and_stop_before_the_edge` |
| Multiply, Right twice, Multiply, Alt+M. | A gray 58×21 surface from (11,2) with a dimmed shadow, frame from (13,3) to (66,21), `As Is` at the top and `Color: 70` at the bottom in attribute 70h. One header row of low digits and sixteen rows of CP437 characters. The function bar is blank. At 100×35 the frame is at (23,8) to (76,26). | `h22_alt_m_opens_the_measured_hiew_palette` |
| Up, Down, Left, Right, Home, End, Space, Tab; Page Up. | Up and Down change the high digit, Left and Right the low digit, each wrapping (70h, 60h … 00h, F0h; 70h, 7Fh). Home, End, Space and Tab have no effect. Enter and Page Up apply and close. Reopening on the same block starts at the last attribute. | `h22_palette_arrows_wrap_each_half_and_enter_keeps_any_of_the_256_attributes` |

HIEW applies all 256 attributes, and so does hiewbie. A mark with an
attribute other than 1Eh, 30h, 1Ah and 1Dh, the attributes hiewbie draws for
its yellow, cyan, green and magenta marks, is saved in [sidecar version
4](../annotations.md#sidecar-contract), which older hiewbie versions refuse
without changing it. The PTY scenario saves attribute 4Fh and checks the
version.

## Persistence and transfer

Use `cargo xtask check` for the portable, native storage and worker tests.
Run `revision_bound_annotations`, `names_transfer` and `wasm_analysis`
in [the PTY suite](../../scripts/pty_smoke.py) for real terminal input,
export refusal, reopen, Help, extension ownership and stale revisions.
[Sidecar evidence](../annotations.md#verification) separates native v2
identity checks and portable v3 exact-content imports. The native and
browser tests keep the original file intact, cancel an import before
commit and reject or quarantine stale metadata. Bookmark snapshots are
opt-in. [Slot qualification](https://github.com/stokaro/hiewbie/pull/763)
covers eight positions per mode, holes and full tables independently of
navigation history.

Each row below covers both supported directions. The detailed
[format inventory](../annotations.md#hiew-names-text-transfer) records
reader versions and exceptions. No new external qualification is needed
for the dialects in META-003.

| Format | Independent input and import checks | Output and limits |
| --- | --- | --- |
| 8.63 binary Names | [19 distinct original exports](../../tests/fixtures/hiew_names/README.md), four checksum tail lengths, address domains and CP437 kinds. | The independent literal writer's bytes reopened in 8.63 and match the native export. Reject bad flags, bounds, checksums and conflicts. Other versions are outside this baseline. |
| CP437 NAMET | Three original companion files and generated raw and mapped addresses with names and comments. | Exact CRLF output including CP437. Reject unrepresentable text before publication. |
| PE COFF | Microsoft LINK and LLD emit PE32 and PE32+ maps. Check section, offset, preferred base and backed VA. | Exact public rows and independent NamesPeMap reads, with the observed PE32 underscore normalization. |
| GNU ld | Generated 2.42 inputs. Check target, base, section and flat VA. | GCC Map Analyzer recovered names and addresses for both widths. LoadMapEx covered PE32 only. |
| LLD /LLDMAP | LLD 22.1.8 RVA hierarchy checked against PE sections. | [Linker Map Viewer](https://github.com/stokaro/hiewbie/issues/337) recovered zero-size symbols. Empty LoadMapEx output is insufficient. |
| Borland ILINK32 | [Short and detailed tables](../../crates/hiewbie-core/tests/borland_names.rs), logical segments, aliases, unbacked BSS and TLS. | Both public sort orders, checked segment starts and [independent readers](https://github.com/stokaro/hiewbie/issues/338). |
| DeDe IDA MAP | [Populated 3.50.02 export](dede-335/README.md#original-dede-35002-populated-export) in the 3.11 dialect. 145 rows at 144 addresses include a shared handler and control. | [Exact MAP and NAMET](../../crates/hiewbie-core/tests/dede_names.rs), separate name and reference choices, independent Windows reader. LoadMapEx retained 67 rows. Its losses are recorded in [the observation matrix](loadmapex-336/hiew-8.63-observations.json). |

[Core transfer tests](../../crates/hiewbie-core/src/annotations/name_transfer.rs)
cover conflicts, invalid encodings, limits, coordinate mismatch and
preserving unrelated metadata through merge and replacement. The
[populated comparison](https://github.com/stokaro/hiewbie/issues/343)
supersedes the earlier empty-table qualification.
