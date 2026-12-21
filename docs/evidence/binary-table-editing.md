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
