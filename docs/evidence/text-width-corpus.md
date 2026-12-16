# Text columns, byte ranges and Windows code pages

[Issue #674](https://github.com/stokaro/hiewbie/issues/674) covers H25,
UX-TEXT-01/02, UX-FRM-08 and TERM-010. All samples below are generated.
The worker, terminal buffer and packaged Chrome checks use the implementation
at `0825f47a`. Commit `e2e42efb` adds the conversion test below.

## Mapping the display back to bytes

Encode `e\u0301界🙂\tZ\r\nok` without a BOM. Offsets below are decimal and
ranges exclude the end. Use Auto line endings and eight-column tabs.

| Display | Columns from zero | UTF-8 bytes | UTF-16LE or BE bytes |
| --- | --- | --- | --- |
| e plus U+0301 | 0 | 0–3 | 0–4 |
| 界 | 1–2 | 3–6 | 4–6 |
| 🙂 | 3–4 | 6–10 | 6–10 |
| Tab spaces | 5–7 | 10–11 | 10–12 |
| Z | 8 | 11–12 | 12–14 |
| CR and LF | No glyph | 12–14 | 14–18 |
| Next row | 0 | 14 onward | 18 onward |

The [worker layout tests](../../crates/hiewbie-web/src/text.rs) render at
80, 4, 100, 4 and 80 columns. At four columns the UTF-8 rows start at
0, 6, 11 and 14. Both UTF-16 orders use 0, 6, 12 and 18.
`x界🙂e\u0301` in a two-column unwrapped window clips both edges at
horizontal position 2. Each remaining blank column selects the source of
its own glyph. Invalid bytes and directional controls stop joins. A
standalone zero-width mark gets a visible fallback.

| Reproduction before the fix | Expected and observed after the fix |
| --- | --- |
| [#815](https://github.com/stokaro/hiewbie/issues/815) split the accent from its base and counted a wide glyph as one column. | Byte 2 selects the entire first glyph. A click on the second half of 界 points to byte 3. |
| [#816](https://github.com/stokaro/hiewbie/issues/816) inserted a blank row after a full line. | `ABCD\r\nEFGH\n\nI` at width four starts at 0, 6, 11 and 12. The intentional empty line remains. |
| [#817](https://github.com/stokaro/hiewbie/issues/817) moved from byte 2400 to 1636 on Up at width 80. | In 1,500 repetitions of `a\n`, Up reaches 2398 at widths 80, 160 and 100. |
| [#818](https://github.com/stokaro/hiewbie/issues/818) kept the Hex block but rendered no mark in Text. | Prefix the first example with X and select [3,12). The [worker frame](../../crates/hiewbie-web/src/session.rs) marks the accented e, both wide glyphs and two tab spaces. The selection still has nine bytes. |

The [packaged Chromium check](../../scripts/web_smoke.mjs) opens
`ширина-界.bin`, measures the first row at 680×400 and 1120×720 CSS pixels,
clicks the right half of 界, restores the viewport, moves up one short
line, reopens and checks the mark on [4,11) and the original bytes. This
sample replaces `ok` with 1,500 short lines. The first short line starts
at byte 14, so Up from 096Eh lands at 096Ch.

The [native buffer check](../../crates/hiewbie/src/terminal/tests.rs)
adds a UTF-8 BOM, shifting source offsets by three bytes. At 80, 23, 100,
23 and 80 columns it checks both halves of each wide glyph, tab cells and
horizontal scroll. It restores the origin before testing each click because
the selected native byte becomes the next page origin. The
[history test](../../crates/hiewbie/src/terminal/file_history/tests.rs)
reopens the original path after switching files, including a Unicode name,
a Unix escape character and a non-UTF-8 byte on non-macOS Unix. The native
label test separately checks raw Unix bytes and an unpaired Windows
surrogate. The CLI tests cover Unicode paths and escaped diagnostics.

On macOS arm64, [PTY cases](../../scripts/pty_smoke.py)
`unicode_text_lines`, `utf16_text_lines`, `text_code_page`,
`malformed_text_raw_edit` and `malformed_text_block_export` passed.
The raw-edit case rejects character replacement and then checks discard
and F9 with the precise repaired bytes. The earlier [Windows comparison](hiew-8.63-windows-malformed-text-edit.json)
records which editor can enter Text edit, where the malformed UTF-8 and
UTF-16LE bytes appear, and the independent Hex results. The native buffer
and PTY checks do not measure graphical caret shape.

## Central European Windows replay

The earlier [paired replay](hiew-8.63-windows-unicode-codepg-aliases.json)
covers system OEM/ANSI pairs 437/1252 and 866/1251. On Windows Server Core
2022 x64 the [third paired replay](hiew-8.63-windows-unicode-codepg-852.json)
ran registered HIEW 8.63 and hiewbie `d40d374e` in separate Hyper-V
containers with 80×25 consoles. The measured system pages were
852/1250 (`GetOEMCP` and `GetACP`). Console input and output were both
852. The selected display table was Unicode, even alignment.

Generate `ROW|Č|ř|Ž|é|€|Ж|引|Z\r\nSECOND|END\r\n` as UTF-16LE without a BOM.
Send F4, F1 and F8. Select Unicode with End, Up in the reference with
external tables installed and Down in hiewbie, then press Enter.
For each page below use F8, F4, the digits,
Enter to stage and Enter to apply. Read Win32 cells after the dialog closes.

| CodePg | Staged label | First row in both editors |
| --- | --- | --- |
| Default, 1, 852 | OEM for 1, 852 for the number | `ROW\|Č\|ř\|Ž\|é\|?\|?\|?\|Z` |
| 0, 1250 | ANSI for 0, 1250 for the number | `ROW\|╚\|°\|Ä\|Ú\|Ç\|?\|?\|Z` |

The actual entry order was 1, 0, 852 and 1250. A final 99999 produced an
invalid-page notice. The program exited normally. Source bytes and last
write time matched their pre-open values. The [alias test](../../crates/hiewbie/src/terminal/text_encoding.rs)
replays all four conversions with explicit system pages on every host.

All 15 samples matched, including the five displayed rows, five prompts,
four staged choices and the rejection of 99999. The row stayed visible
under the prompt and the notice. This checks the first generated row
and the indicated control states, without claiming a full frame match.
After restoring the reference container, the measured system pages were
again 437/1252.
