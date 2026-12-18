# H22 Strings boundaries and return paths

For [#672](https://github.com/stokaro/hiewbie/issues/672), use the generated
[mixed fixture](hiew-8.63-windows-strings.json) with 128 bytes and the
[Store prompt fixture](hiew-8.63-windows-strings-store-prompt.json). The new
paired runs used Windows x64 build 20348, Win32 key records in ConPTY, keyboard
flushing off, registered HIEW 8.63 and hiewbie d40d374e. Each run checked
unchanged source bytes and last write time. Coordinates below are zero-based
console cells. They establish neither pixel color nor physical cursor shape.

## Following the filtered hit

Open Hex at zero. Use Alt+F6, F9, `AL*`, Enter to apply the filter, Enter
to follow the only match, then Backspace. For the marked variant, start
with Multiply, F5, `70`, Enter, Multiply. That Goto adds a prior location.

| Setup | Hit in both | HIEW after Backspace | hiewbie after Backspace |
| --- | --- | --- | --- |
| File, 80×25 and 100×35 | Hex 18h | Hex 18h | Filtered list, origin 00h |
| Mark 00h through 70h, 80×25 | Hex 18h | Hex 00h | Filtered list, origin 70h |

This separates the original's earlier Goto from a return to the collection.
Hiewbie reopens the selected list and can still use the earlier history.
At 80×25 the original frame extends from (6,3) through (73,21) and the
earlier candidate from (3,3) through (76,21). At 100×35 the frames extend
from (6,3) through (93,31) and (3,3) through (96,31). The original centers
its count, type and minimum, ` 6 [A01 minlen=4] `, in the bottom frame from
(31,21) at 80×25 and (41,31) at 100×35, and puts the filter mask in the top
frame. Under the approved H22-07 hybrid hiewbie now uses the original frame
and bottom status at both sizes and keeps its summary row, per-row offset,
byte length and encoding, and the ` Strings ` title. With the filter active,
`ALPHA123` starts at (8,4) in the original and at (33,5) in hiewbie.
[Decision register](../ux-deviations.md#h22-07)

## Store at the 64 KiB boundary

At 80×25, create three zero-filled files of length `offset + 14`. Put
`HEAD` at zero and `TAIL` at the named offset. Open Hex at zero, Alt+F6,
F10, type a fresh name, Enter. All six outputs start with
` 00000000: HEAD\x07\r\n`. The second row begins with a space, eight
uppercase hexadecimal offset digits, a colon and a space, and ends with CRLF.

| Offset | HIEW payload (hex) | hiewbie payload (hex) |
| --- | --- | --- |
| 0000FFFF | 54 07 41 49 4C 07 | 54 41 49 4C 07 |
| 00010000 | 07 54 41 49 4C 07 | 54 41 49 4C 07 |
| 00010001 | 54 41 49 4C 07 | 54 41 49 4C 07 |

The first two rows demonstrate an extra control byte at the boundary, even
inside the word. The owner accepted the retained list and the single trailing marker
independently in [H22-06 and H22-08](../ux-deviations.md#h22-strings).
The shared writer uses the captured NUL. The
[core regression](../../crates/hiewbie-core/src/strings_tests.rs) checks the
entire export at two read budgets and a clipped range without the terminator.

## Current implementation checks

- [Native tests](../../crates/hiewbie/src/terminal/strings_tests.rs) check
  the five-step F6 cycle in three modes, actual encoding and physical
  span of each result, explicit alignment, XLT, detected UTF-16LE across
  64 KiB, selection scope and cancellation.
- [Packaged Chromium](../../scripts/web_smoke.mjs) and the terminal tests
  start with eight marked strings, select File and `A--`, apply `HIT*`,
  cross the 512-row page, follow hit 520 at 10000h, return and reread the
  first page. The source contains seven ASCII bytes per row followed by NUL.
  Rows 0–518 start at eight times the row number. Row 519 starts at 10000h.
  The browser supports collection and navigation. Store is native.
- [PTY](../../scripts/pty_smoke.py) and [Windows prompt replay](../../scripts/windows_prompt_smoke.ps1)
  check Store paths and bytes. A new session starts empty. The next prompt
  suggests the most recently published destination. A first valid character
  replaces that suggestion and moving the caret edits it. Failure, draft
  cancellation, history recall and reopening the prompt cannot publish a file.
  Explicit confirmation is required to replace an output.
