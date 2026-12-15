# Measured screens

## Scope and method

Observed with the licensed Windows HIEW 8.63 runtime in isolated Win32
ConPTY on Windows build 20348. The test driver used UTF-8 output and
read UTF-16 console cells and 16-bit attributes directly. It sent one
console key at a time with keyboard flushing off and waited for the
screen to settle. The generated inputs came from
[pe_workflows.rs](../../../../tests/fixtures/pe_workflows.rs).
The main fixtures were `coverage-32.exe`, `coverage-64.exe` and
`resource-store-32.exe`. Open them as data. Start in Hex at file offset
zero except where indicated. Each sequence starts fresh.

These are measurements of HIEW, independent of hiewbie. The dimensions
describe **visible double borders**, in `x,y width×height`. For the padded
surface subtract (2,1) from the origin and add (4,2) to its size.
Measurements with different fixture names, bits, overlays, names or
entry counts can legitimately differ. A dash means unmeasured.

## Modes, commands and input

| Keys or state | 80×25 | 100×35 | What to check |
| --- | --- | --- | --- |
| Text → F4, Down, Up, F2 | 27,10 25×5 | 37,15 25×5 in Hex | The current mode starts selected. The inverse stripe spans 21 cells. F2 accepts Hex. Escape restores the previous mode. |
| Hex → F4, F3, Down, Enter, Enter | Full viewport | — | Decode, Text, Hex use the same document. Code changes the reference command on F6. |
| F5, 2, Escape | Inline (1,1) | Inline (1,1) | 24 yellow-on-blue cells, caret from x=1 to 2 on input. Blank action labels. |
| F7, Tab, A, Escape | 4,10 71×5 | 14,15 71×5 | Starting Hex field 60 cells. Tab activates the 20-cell text field. Caret (13,13) → (13,11) or (23,18) → (23,16). |
| F7, eight F digits, Enter on coverage-32 | 18,11 44×3 | — | Short red alert. Dismiss and inspect the original viewport. |
| F1 on this installation | 18,11 44×3 | 28,16 44×3 | Missing help file produced the red alert. The successful help layout comes from [earlier observations](../../hiew-ux/references/observed-ux.md#main-commands-and-transient-input). Keep the two cases separate. |
| Right, F3, A, 1, F3, Escape | Document | — | Hex edit caret starts at (16,1), advances to (17,1), then (19,1). A changed byte and text cell use 1E. Undo returns to the original bytes. |
| Star, Right twice, Star, F2 | 7,9 66×7 | — | Both representations reflect the block. The Write Block file field has 54 active cells starting at (17,12). Escape leaves the block available. |
| F9, Down, Up | 4,3 72×19 | 13,3 73×29 on coverage-64 | Files uses the full column set, selected row and lower-border state. Check dynamic width with the same names. |
| Files → F10, Escape, Escape | 18,11 44×3 | 28,16 44×3 | A smaller prompt covers the list. Escape restores the list, then the document. |

## Headers and resources

| Keys from the document | 80×25 | 100×35 | What to check |
| --- | --- | --- | --- |
| F8 on coverage-32 | 5,5 70×16 | 15,10 70×16 | Neutral two-column summary. No command hints in the window. At 80 columns labels begin at x=7 and 42, divider at x=40, values end at x=38 and 72. |
| F8 on coverage-64 | — | 15,9 70×17 | Additional 64-bit fields affect height. |
| F8 on resource-store-32 | 5,5 70×15 | 15,10 70×15 | No extra overlay row. |
| F8, F2 | 9,10 61×5 | 19,15 61×5 | A gray, two-column flag summary for this fixture. Blank captions. Down or Escape dismisses it without moving the parent. |
| F8, F3, Down | 4,3 72×19 | 14,3 72×29 | Magenta field list. Selected row advances from y=4 to 5. At 80 columns the stripe is x=6…73. |
| F8, F3, Down, F3 | 30,3 20×19 | — | An enumerated value opens a cyan choice list above the magenta editor. |
| F8, F3, Down, Tab | 4,11 72×3 | — | Numeric input in a gray prompt. Escape restores the same field. |
| F8, F4 or F5 | Document | — | GoHdr lands on the PE signature and Entry on the entry point. Both kept Hex in Hex and Decode in Decode. Test the mode as well as the address. |
| F8, F6 | 8,6 63×14 | 18,11 63×14 | Cyan object table over the gray summary. On 80×25 the first selected row is x=10…68 at y=7. Headings in the upper border. Empty rows stay cyan. |
| F8, F6, F5 or F6 | 30,11 19×3 | — | Shift prompts with a 15-cell active field. These are section-editing operations. Avoid repurposing them as generic address jumps. |
| F8, F7 | 22,3 36×19 | 32,3 36×29 | Imports on coverage-32. Verify that focus moves within the list. |
| F8, F9 | 6,3 68×19 | 6,3 88×29 | Exports on coverage-32. Width is responsive. |
| F8, F10 | 23,4 34×18 | 33,9 34×18 | Directory list. Its action row belongs to the selected directory. |
| F8, F12 on resource-store-32 | 4,3 72×19 | 14,3 72×29 | Resource list, blue text on cyan. F12 works even when only ten slots fit. |
| F8, F12, Down, F9 | 7,11 66×3 | 17,16 66×3 | Gray Store prompt over resources. The active input spans 62 cells. Cancel to the selected resource. |

From the object table, Enter followed the selected section into the document.
Escape stepped through the summary first. Recheck both paths. A normal
cancellation must restore position, visible selection, diagnostics, mode,
bank context, bar and bytes. For editing, exercise cancel before review,
cancel during review, accept, undo, redo, explicit save and reopen on a
disposable copy. Record unsupported operations separately.

## Measure without saving screens

The repository's [Windows probe](../../../../scripts/hiew_reference_probe.ps1)
emits a JSON report to stdout when `-Output` is omitted. Use a private,
isolated console with a user-supplied installation and temporary INI and
state files. Do not pipe raw data through logs, tee, CI or a public terminal
recording. Pass the report directly to the checker over stdin, for example
in a local PowerShell session with Python available.

```powershell
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)
& ./scripts/hiew_reference_probe.ps1 -Binary $reference -Fixture $generatedPe32 -Arguments $isolatedHexOptions -Actions F8,F6,Escape,Escape,F10 |
    python .agents/skills/hiew-design-code/scripts/check_cells.py --frame 2 --family objects --selected 0
```

The checker accepts a single frame or a probe report. It verifies the
geometry, inset, border attributes, close mark and optional selection stripe
for the named family. It reports coordinates and counts only. Check both
the reference and its candidate. For a cartridge bank list use `objects`.
For an edit list use `fields`. Compare the summary family appropriate to
its row count. The check cannot establish wording, caret visibility, exact
glyph rendering, action behavior, clipping, or complete screen agreement.
Inspect those independently.

When a change is intentional, show the owner the same step from both
sessions directly in the conversation. For focus or timing, show the
key, its preceding frame, and the result in order. Never store comparison
images. The [decision register](../../../../docs/ux-deviations.md)
contains the choices and reproducible steps only.
