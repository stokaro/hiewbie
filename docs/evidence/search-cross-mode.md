# Cross-mode search and encoding choice

This covers UX-SRCH-01–06, H06–H10 and H19 for
[#671](https://github.com/stokaro/hiewbie/issues/671). On 2026-12-16,
paired Windows x64 console sessions on build 20348 used registered HIEW
8.63 and hiewbie `d40d374e`. Input was injected. File bytes and modification
time stayed unchanged. The observations below describe those builds.
The regression checks below cover hiewbie after [#812](https://github.com/stokaro/hiewbie/pull/812).

## Reproduce the input

Write the integers in [the generated array](../../tests/fixtures/h19-search.json)
in order as 128 raw bytes. The base is 90h. The following offsets are hex.

| Bytes | Starts | Purpose |
| --- | --- | --- |
| 88 C8 | 08, 14, 28 | First encoding of `mov al,cl` |
| 8A C1 | 0C, 1C, 2C | Alternate encoding |
| 41 42 61 | 3C, 40, 4E, 52 | Mixed case |
| 41 00 | 5A, 5F | Uppercase, even and odd |
| 61 00 | 64, 69 | Lowercase, even and odd |

## Registered comparison

Start at zero in each of Hex, Text and Decode. Press F7, F7, F4, enter
`mov al,cl`, then press Enter. Both lists put 88C8 before 8AC1. Down
moved selection to 8AC1. Enter, Esc returned to the parent with `8A C1`.
Enter, Shift+F7, F7, Esc, Shift+F7 gave 0C, 1C, 2C in all six runs.
The second encoding stayed selected for repeat. Canceling in Text exposed
different header offsets at the same first visible line.

In Hex the reference title started at (33,11) at 80×25 and (43,16) at
100×35, with coordinates starting at zero. The first pair of digits started
at (25,12) and (35,17). Down exchanged attributes 0Fh and 31h between the
adjacent choices. The old candidate drew the list a row too high over the
source dialog. [#808](https://github.com/stokaro/hiewbie/issues/808) centers
the picker at the same rows and hides the child source field while choosing.
Esc from the picker restores the source text and caret.

Repeat the initial search, then use the following sequence without reopening
the prompt. Hits agreed in all three starting modes.

| Action after hit 0C | Result in both consoles |
| --- | --- |
| F5, 1, Enter | 01 in Hex and Decode, first row 00 in Text |
| Shift+F7 | 1C |
| Enter to cycle the view, Shift+F7 | 2C |
| Ctrl+Home, Shift+F7 | 0C |
| Alt+F7, Ctrl+End, Shift+F7 | 2C |
| Backspace, Shift+F7 | 1C |

After Decode switched to Text, the reference showed 1C on entry and 00
after Backspace. Hiewbie showed 00 and 2C. The table records the subsequent
hits separately from those title changes.

In Hex, mark 00 through 2D inclusive with *, F5, 2D, Enter, * and return
with Ctrl+Home. Choose Block with F4 in Search and the second encoding as
above. Both found 0C, repeated to 1C, cycled mode and repeated to 2C.
Alt+F7 and Shift+F7 returned to 1C. After F7, F2, Esc, the next repeat
went to 2C in the original and 0C in hiewbie. Compare the earlier
[direction replay](hiew-8.63-windows-search-origin.json).

In Text select Unicode OEM with F8, End, Up, Enter. Search for `a` and
repeat. Both found 5A and 64. Ctrl+Home, F7, F6, Enter and repeat found
5F and 69. Ctrl+Home showed 01 in the original and 00 in hiewbie.
F7, Tab, Enter selected only the lowercase word at 69. F7, F6, Esc
returned to 00 in the original and 69 in hiewbie. Both exhausted at 7F.
The owner [accepted both differences](../ux-deviations.md#h07-search-continuation)
on December 16, 2026. On December 18, [FK-42](../ux-deviations.md#fk-42)
superseded H07-01. The terminal and [browser](browser-core-parity-acceptance.md#search-direction-and-area)
keep the direction chosen before Esc. [FK-54](../ux-deviations.md#fk-54)
also applies the chosen area to repeat. H07-02 still keeps the selected
match address in the Text header. The [browser scroll replay](browser-core-parity-acceptance.md#text-scrolling-after-a-hit)
checks that movement starts at the displayed first row.
The measured Backspace behavior remains separate.

## Regression coverage

- The [core tests](../../crates/hiewbie-core/src/tests.rs) select the second
  encoding in both directions, by command and by byte. They cover the file,
  0C–2D and each one-byte contraction. Only complete instructions qualify.
  Each case switches mode, repeats through exhaustion and compares all bytes.
- The [native tests](../../crates/hiewbie/src/terminal/tests.rs) named
  `h19_*` verify picker geometry, cancel and selection, prefill, captured
  block, endpoint resets and Unicode OEM. The same suite checks overlap,
  unmarked blocks, last-page Text origin, the XLT case map, wildcard history,
  recorded direction and a mapped template from an unmapped header.
  See the [paired field and mapping observations](../reference/hiew-8.63.md#registered-windows-search-replay)
  and [hit spans](hiew-8.63-windows-search-spans.json). SEARCH-001 requires
  semantic scans to skip unmapped and ambiguous intervals. Raw byte searches
  remain available there.
- The [worker test](../../crates/hiewbie-web/src/session.rs) requires a
  finished mark, even for Instructions. The
  [packaged Chromium replay](../../scripts/web_smoke.mjs) finds 08 then 14
  by default. With 0C–2D marked, a new instruction search starts at 14 and
  repeats to 28. Previously the browser discarded this checkbox
  ([#810](https://github.com/stokaro/hiewbie/issues/810)). Hex input
  `8A C1` selects the alternate bytes in the browser, which has no native
  encoding picker. Goto, prompt cancellation, mode changes and reversal
  keep the sequence 0C, 1C, 2C, 1C, 0C.
- The [browser character replay](browser-core-parity-acceptance.md#character-case-and-utf-16-alignment)
  uses the same four UTF-16 offsets. The worker covers both byte orders
  and both directions, including exact case. The page also exercises
  [F5 GoLast](browser-core-parity-acceptance.md#go-to-the-last-pattern-hit)
  after a Ctrl+F7 scan and after changing an unsubmitted draft.
