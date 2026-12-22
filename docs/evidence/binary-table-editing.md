# Byte editing and display tables in HIEW 8.63

On December 21, 2026, we compared registered HIEW 8.63 with the
[hiewbie Windows x64 build](https://github.com/stokaro/hiewbie/commit/0f484e99d9594ddadeaf4b4800e584021334b5ef)
in Windows Server 2022 (build 20348), using isolated ConPTY sessions.
The normal size was 80×25. Each save and cancel started with a fresh
generated file. Positions below are zero-based. Only the observations
needed to reproduce the cases are recorded.

The [earlier measurements](hiew-8.63-windows-binary-tables.json) describe
`448375dc`. In particular, that run stopped at the initial word caret.
The new comparison follows the digits and reads the entire file after
exit. The [native tests](../../crates/hiewbie/src/terminal/binary_table_tests.rs)
and [PTY scenario](../../scripts/pty_smoke.py) `hex_translation_tables`
also passed on macOS ARM64 at
[`50a71483`](https://github.com/stokaro/hiewbie/commit/50a7148320c5f37a9d2eff113b3e2266e0b6108b).
The PTY checks the corrected final word, the original modification time
before saving, and the saved contents after a fresh start.

## Unicode OEM byte order

Use Hex, Alt+F8, End, Up, Enter for Unicode OEM/Even. Open these 21 bytes.

```text
41 00 E9 00 42 00 34 01 10 04 00 D8 FF FF 43 00 44 00 45 00 46
```

At offset 00h, the column on row 1 and the file after exit agreed across
80×25 and 100×35. Esc and F9 are separate endings after the second digit.

| Step | HIEW 8.63 | hiewbie |
| --- | --- | --- |
| F3 | `0041`, column 13 | `0041`, column 15 |
| 5 | `5041`, column 14 | `0051`, column 16 |
| 2 | `5241`, column 15 | `0052`, column 13 |
| Esc | `0041`, original file and modification time | `0041`, original file and modification time |
| F9 | `41 52` followed by the original 19 bytes | `52 00` followed by the original 19 bytes |

[H25-01](../ux-deviations.md#h25-01) keeps the caret over the selected
physical byte. The first nibble is a preview in hiewbie. Completing it
moves to the next byte in file order. The regressions also select the high
byte first at each alignment and step back across the word boundary.

## Incomplete word

At 80×25, use F5, `14`, Enter to select the last byte. The earlier Windows
candidate and `0f484e99` displayed blanks in the missing high-byte cells.
The current renderer supplies two zeros. The saved bytes in the Windows
candidate and the macOS PTY agree.

| Step | HIEW 8.63 | hiewbie with numeric padding |
| --- | --- | --- |
| F3 on row 2 | `0046`, column 23 | `0046`, column 25 |
| 5 | `5046`, column 24 | `0056`, column 26 |
| A | `5A46` | `005A` |
| F9 | Original 21 bytes then `5A`, 22 bytes | Original first 20 bytes then `5A`, 21 bytes |

[H25-03](../ux-deviations.md#h25-03) retains the numeric padding and
prevents an overwrite of the final byte from extending the file. Neither
padding cell is a mouse target. The placeholder in the character column
remains `?`. The native test also checks the position after stepping back
from EOF. Esc discards the edit. The separate EOF append test still writes
a byte when the user types at EOF.

## End in Hex view and edit

On December 21, 2026, we ran registered HIEW 8.63 and the
[earlier Windows x64 package](https://github.com/stokaro/hiewbie/commit/b380a6ea5d7aebb2ad726523fb103c4434202805)
in separate ConPTY sessions on Windows Server 2022. Each run started
with a new file of repeated `41` bytes. We compared the editing caret,
the length, every changed offset, the tail and the modification time
after exit. The earlier package selected the final byte in nine cases
where End during editing should have reached EOF. The
[corrected editor](https://github.com/stokaro/hiewbie/commit/1667cee53967c4b57baac282294a0d75a70dc07b)
matched the 24 reference runs with `--hiew-layout`. These checks used
a locally built x64 executable on Windows.

| Start and keys | Result in HIEW 8.63 and hiewbie with 16-byte rows |
| --- | --- |
| Five bytes, End, F3, `58`, F9 | Replace offset 4. The file is `41 41 41 41 58`. |
| Five bytes, F3, End, `58`, F9 | End selects column 28. The two digits move to 29 and 31. Append `58` at offset 5. |
| Five bytes, F3, Tab, End, `X`, F9 | Append the same byte at offset 5. |
| Five bytes, F3, End, `58`, Esc | Keep all five original bytes. |
| Sixteen bytes, either order of End and F3, `58`, F9 | Change only the byte at `0Fh`. |
| 1,536 bytes, F5, `5FD`, Enter, Ctrl+Right, F3, End, `58`, F9 | The shifted row starts at `5F1h`. End selects column 58 and the write appends at `600h`. |
| 1,537 bytes, same keys | Change only the existing byte at `600h`. |

At 80×25 the two key orders covered lengths 1, 5, 15, 16, 17, 31, 32
and 33. From length 17 onward we selected `10h` first. The last case
therefore exercises a full second row with another byte below it. The
shifted checks used 160×35 and lengths 1,535 through 1,537.

Fourteen additional hiewbie runs used 32-byte rows at 160×35. With
16 bytes, End before F3 selects `0Fh`. End after F3 selects `10h`.
At 32 and 33 bytes, either sequence targets `1Fh`. For a shifted view
at `5FDh`, End in view follows the normal grid to `5FFh`, bounded by
the last byte. In edit it follows the displayed row to `600h`, bounded
by EOF. The [row tests](../../crates/hiewbie/src/terminal/wide_layout_tests.rs)
also exercise a source of length `u64::MAX` across a resize. The
[PTY replay](../../scripts/pty_smoke.py) uses a real 16-byte file in
both layouts and checks the saved contents after exit.

## Unicode OEM character input

In Windows x64 ConPTY at 80×25, repeat `41 04` to the required length
and choose Alt+F8, End, Up, Enter. For odd alignment also press F6
before Enter. Start each sequence on a fresh file. Use F9 to save and
Esc to exit. In the six-byte case, after F3 and Tab the earlier package
wrote `58 59 41 04 41 04` for `X`, `Y`. The caret stayed in the first
character cell for the first key. The corrected editor and HIEW agree
on the following results in the character column.

| Input after F3 and Tab | Caret columns and file after exit |
| --- | --- |
| `X`, `Y` | 54 → 55 → 56. Save `58 00 59 00 41 04`. |
| `X`, Left, F3 | 54 → 55 → 54 → 55. Restore both bytes. Save the original six bytes. |
| `X`, `Y`, Backspace, `Z` | 54 → 55 → 56 → 55 → 56. Save `58 00 5A 00 41 04`. |
| End, `X`, Backspace | 54 → 57 → 58 → 57. Remove the new pair. Save the original six bytes. |
| `X`, `Y` on seven bytes with odd alignment | 54 → 55 → 56. Save `41 58 00 59 00 04 41`. |
| `X`, `Y`, Esc in place of F9 | Discard both pending pairs. Keep the six bytes and modification time. |

With the byte table active, F3, End, `58`, `59`, Backspace twice
returns to six bytes. After a single `58`, Left then F3 removes that
last addition and selects its predecessor. F3 and Backspace cannot
remove an earlier addition while a later byte follows it.

The 96 paired input checks included 16 byte-table controls and 12
row-end checks using repeated `41 00`. Final file contents agreed in
71 cases. The other cases exercise the following boundaries. Agreement
on a final file does not establish an identical intermediate caret.

- [H25-01](../ux-deviations.md#h25-01) applies when Tab returns to the
  digits. After `X`, Tab, `5A`, hiewbie saves `58 00 5A 04 41 04`.
  HIEW writes the high byte of the second word instead. With odd alignment
  and F5 to offset 2, Tab selects the word at 1 in hiewbie and at 3 in
  HIEW. Down on an 18-byte input can then reach offset 17 in hiewbie.
- [H25-03](../ux-deviations.md#h25-03) protects a trailing low byte.
  On five bytes, End, `X` in the character column writes `58` at offset
  4. HIEW adds a zero. Hiewbie stays at five bytes. Only typing again
  in the next blank cell appends the alignment zero and the new pair.
  Backspace retracts all three appended bytes. On six complete bytes,
  End in the numeric column then `5A` appends one physical byte in
  hiewbie. HIEW appends `00 5A`.
- Two controls exercised preexisting hiewbie contracts outside word
  overwrite. Insert, `X` inserts one byte at offset zero in hiewbie.
  HIEW overwrote the first pair with `58 00`. A console key record
  carrying U+00E9 produced `E9 00` in both. U+0416 produced `3F 00` in
  the reference environment. Hiewbie rejected the lossy conversion and
  kept the original file. These controls describe the tested input path
  and code page only.

The [terminal tests](../../crates/hiewbie/src/terminal/binary_table_tests.rs)
check the caret, both alignments, a short last word, undo and redo,
reflow and cancellation. The [core tests](../../crates/hiewbie-core/src/document/spill_tests/mapping.rs)
restore a pair whose source bytes are no longer adjacent. The
`hex_translation_tables` and `hex_eof_append_and_reedit` PTY cases check
the bytes on disk independently of the rendered cells.

## Utf-8 byte cells

Choose Alt+F8, End, Enter on this 25-byte Hex fixture.

```text
41 D0 96 42 C3 A9 43 E2 82 AC 44 F0 9F 99 82 C3
A9 45 FF 46 C2 47 80 48 C2
```

| Row offset | HIEW 8.63 | hiewbie |
| --- | --- | --- |
| 00h | `A?.Bé.C...D....é` | `AЖ.Bé.C€..D?...é` |
| 10h | `.E.F.G.H.` | `.E.F.G.H.` |

Both Windows sizes gave these character cells. Both programs retained the
Hex digits and left the file intact. In [H25-02](../ux-deviations.md#h25-02)
each byte keeps its column. The final `C3` on row one and the opening
`A9` on row two produce one `é` and one continuation dot. The four-byte
wide character uses `?...`. A missing continuation, an isolated continuation,
and a truncated lead each use a dot. Native tests split two-, three-, and
four-byte sequences at every interior boundary and edit the second row.
The preview updates the lead cell on the first row. Esc restores both rows.

The [PTY test](../../scripts/pty_smoke.py) `utf8_edit_across_hex_rows`
also puts 31 ASCII `A` bytes before `C3 A9 5A`. With 32 bytes per row,
Down then F3 selects the continuation at 20h. Typing `B` previews `B9`
and changes the preceding row's final glyph from `é` to `ù`. Narrowing
the terminal from 160 to 80 columns keeps the caret on the low digit.
Typing `1` completes `B1`, displays `ñ` and advances to `5A`. Widening
and canceling restores `é`, all 34 original bytes and the timestamp.
Repeating the edit and saving leaves exactly `C3 B1 5A` after the prefix.
Reopening at 80 columns shows the same glyph, continuation dot and `Z`.

## Wide Hex rows

On December 21, 2026, we ran the same four steps in HIEW 8.63 and
[hiewbie at f36929cf](https://github.com/stokaro/hiewbie/commit/f36929cf216733fe0da40d4204bf2878a0eb39fe).
Open Hex at zero, press Down, enter edit mode with F3, then cancel with
Esc. Each Windows Server 2022 x64 ConPTY session had 35 rows. The raw
input repeated `ABCDEFGHIJKLMNOPQRSTUVWXYZ012345` 48 times. The
generated 2,048-byte PE32+ input had an image base of `00400000h`.
Each pair in the table gives **bytes per row / first character column**.
The caret column is the first digit after F3 in both programs.

| Input | Columns tested | HIEW 8.63 | hiewbie with `--hiew-layout` | hiewbie with wide rows | Caret column |
| --- | --- | --- | --- | --- | --- |
| Raw | 80, 141 | 16 / 62 | 16 / 62 | 16 / 62 | 13 |
| Raw | 142, 160, 240, 300 | 16 / 62 | 16 / 62 | 32 / 110 | 13 |
| PE32+ | 80, 88 | 16 / 62 | 16 / 62 | 16 / 62 | 13 |
| PE32+ | 89, 150 | 16 / 71 | 16 / 71 | 16 / 71 | 22 |
| PE32+ | 151, 160, 240, 300 | 16 / 71 | 16 / 71 | 32 / 119 | 22 |

Down selected file offset `10h` or `20h`. On PE32+ the low eight
address digits on the second row changed from `00400010` to `00000010`
or from `00400020` to `00000020` on F3. Esc restored the mapped address.
All 42 launches preserved the original bytes and modification time.
We repeated the 28 hiewbie cases with the [Windows x64 package](https://github.com/stokaro/hiewbie/actions/runs/50716695310/job/156499430479).
The addresses, columns, edit caret and file checks matched the development
build. See [WIDE-01](../ux-deviations.md#wide-01) for the decision status.

The following checks cover hiewbie alone. In a macOS ARM64 PTY, a
33-byte input held 16 little-endian `0041` words and the single byte
`46`. After the first digit of an edit at `1Eh`, resizing to 80 columns
and back kept the low digit on the same physical byte. Esc discarded
the edit. Editing `20h` across a resize to 141 columns and saving `5A`
changed only the last byte. The file stayed 33 bytes long. This passed
at starting widths 142, 160, 240 and 300. All six interior splits of
`é`, `€` and `🙂` across offset `20h` also kept their byte cells as
the width changed through 142, 141, 300, 80 and 142 columns.
The [cell tests](../../crates/hiewbie/src/terminal/binary_table_tests.rs)
check the two row lengths, the pending digit, clicks on padding and Esc.

### Changing row width during an edit

We used the same 1,536-byte pattern as above in Windows x64 ConPTY
at 142×25 and 160×35. HIEW 8.63 had its supplied Help file. The
[hiewbie build](https://github.com/stokaro/hiewbie/commit/f36929cf216733fe0da40d4204bf2878a0eb39fe)
started with `--hiew-layout`. Down, F3 and `6` left byte `10h`
displayed as `61`, with the low digit pending at column 14 in the
second data row. We opened HexEdit Help with F1 and pressed End.
Each result below starts from a fresh file. Columns start at zero.

| Keys after End | HIEW 8.63 | hiewbie |
| --- | --- | --- |
| Esc, 2, F9 | Esc returned to column 14 in the second row. F9 saved `62h`. | The same digit, row and byte were saved. The row width stayed at 16. |
| Space, 2, F9 | Help stayed open through F9. Exiting without saving preserved `51h`. | Space returned to column 62 of the first row at 32 bytes per row. F9 saved `62h`. |

Across all eight launches the only byte that could change was `10h`.
The length and modification time stayed unchanged after exit. The
[packaged x64 editor](https://github.com/stokaro/hiewbie/actions/runs/50733016035/job/156551110281)
also reproduced all four hiewbie outcomes. See
[WIDE-02](../ux-deviations.md#wide-02) for the separate Help decision.

## XLT selection in EDITMODE

Open `41 42 43 44` (`ABCD`) in Hex. Generate one XLT 5.40 record named
`Fixture` with three identity maps. In the output map set `41 → 78`
and `42 → 79`. In the input map set `71 → 42`. Keep the case map unchanged.
Place `hiew.xlt` beside the reference executable and beside the isolated
INI used by hiewbie. Check that the chooser lists the generated entry.
The positive control must show `xyCD` before typing.

1. For the control, use Alt+F8, Down, Enter, then F3.
2. In a separate session, use F3, Alt+F8, Down, Enter.
3. In each session type Tab, `q`, F9. Exit the editor and read all four bytes.

| Input and stage | HIEW 8.63 | hiewbie |
| --- | --- | --- |
| Choose before F3 | `xyCD` immediately, `yyCD` after input, saved `42 42 43 44` | Same |
| Enter inside EDITMODE | Highlight remains on Fixture in the open list | List closes, `xyCD` immediately, edit still active |
| Tab, q, F9 after that Enter | List receives input, file stays `41 42 43 44` | `yyCD`, saved `42 42 43 44` |
| Switch from Fixture to As Is in EDITMODE, then Tab, q, F9 | List stays open, file stays `41 42 43 44` | Original glyphs reappear, saved `71 42 43 44` |

### Independent controls for Enter

The initial Windows replay used Win32 key records. To test whether the
input driver caused the open list, we repeated the working view route
and the edit route with each of the following controls.

| Route | Selection before F3 in HIEW | Selection inside EDITMODE in HIEW |
| --- | --- | --- |
| Win32 key-down and key-up records | Applied | Stayed open |
| Separate Alt press, F8 and release, then a carriage return byte through the ConPTY input pipe after Down | Applied | Stayed open |
| HIEW's own recorded Alt+F8, Down, Enter sequence, replayed with Ctrl+0 | Applied | Stayed open |
| Console mouse double-click on the generated entry | Applied | Moved the highlight to Fixture and stayed open |

The attribute change on the two list rows confirmed that Down moved the
highlight. The control and edit sessions both received `0D` through the
pipe independently of the console key-record writer. Hiewbie confirmed
the selection and saved `BBCD` in both. The input driver used for the
original replay therefore does not account for the difference.

For the macro control, start and stop recording with Ctrl+Period around
the successful **view** sequence, restore As Is with Alt+F8, Home, Enter,
then play the same recording before or after F3. Allow playback to finish
without sending further keys. In edit, Esc closed the still-open list.
Tab, `q`, F9 then saved `71 42 43 44` (`qBCD`), proving the old input map
remained active. An ordinary edit replay at 100×35 also produced `qBCD`
after dismissing the list. Mouse records were generated programmatically.
These measurements make no claim of a physical keyboard run.

[H03-01](../ux-deviations.md#h03-01) keeps immediate selection in
hiewbie. Canceling the chooser leaves the previous map active. Canceling
the transaction after confirmation restores the original file and retains
the confirmed display table. Switching tables never rewrites an earlier
staged byte. The comparison covers Hex edit only.

## Text search across a table change

These controls apply to F8 in Text separately from Alt+F8 in Hex edit.
Use `21 80 2D 81`. Map Q displays `80 81` as `Qq` and maps that pair back
on input. Map Z does the same for `Zz`. Start with identity case maps.
In Map Q set both `80` and `81` to `90` for comparison. In the first
control make the same change to Map Z. In the second leave Map Z's case
map unchanged.

At 80×25 choose Map Q, search for `Q` with F7 and select Map Z with F8.
Both editors found 01h in `!Q-q` and then displayed `!Z-z`. The table
change showed 00h in HIEW and kept 01h in hiewbie. Press Shift+F7.

| Repeat control | HIEW 8.63 | hiewbie |
| --- | --- | --- |
| Stay on Map Q | Hit at 03h | Hit at 03h |
| Map Z uses the same case map | Hit at 03h | Hit at 03h |
| Map Z distinguishes the bytes | Miss at 03h | Hit at 03h |
| Switch to As Is | Miss at 03h | Hit at 03h |

The miss and hit share a title offset at the end of this file. We checked
the miss notice as well as the address. With `21 80 2D 80` and identity
case maps, both editors also repeated successfully to 03h. All runs left
the input bytes unchanged. The owner accepted
[retaining the selected byte](../ux-deviations.md#h07-06) and
[retaining the original comparison](../ux-deviations.md#h07-07) separately.

The [native PTY replay](../../scripts/pty_smoke.py) runs
`text_repeat_after_xlt` with both Map Z case tables. It checks the
displayed text and 01h after the switch, then requires a repeat hit at
03h. Ctrl+Home must return to 00h. A fresh F7 search for `Z` finds 01h
and uses Map Z for its repeat. Only the table that distinguishes the
two bytes gives a miss. Both runs check the complete file and its
modification time after exit.

The [Windows replay](../../scripts/windows_tables_replay.ps1) runs
the same Text controls at 80×25, 100×35 and 160×35, alongside the
Hex editing cases for H25 and H03. It reads the live Windows console
and checks the saved files. See the [replay command](../development-workflow.md#native-terminal-regression-checks).
