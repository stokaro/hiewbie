# Hiew 8.63 reference comparison

Initial comparison date: **2026-11-28**. Audited hiewbie baseline:
[`3410f36`](https://github.com/stokaro/hiewbie/tree/3410f369e0abdc185409c646524f8f221a39b2fd).
Implementation notes also incorporate the analysis merged in
[`8d74d74`](https://github.com/stokaro/hiewbie/tree/8d74d74512c3ad659eee3cc92628e7f80b97962c)
and its integration with these reference controls.
Later sections identify their own tested revisions, dates, and evidence.
This comparison covers HIEW 8.63. The 8.89F/8.90C feature-page snapshot in
the compatibility contract describes later releases.
[Versioned reference scope](../compatibility.md#1-purpose-and-evidence)

Related contracts: UI-001/002/004/005/011, KEY-003..008, EDIT-002..006,
ADDR-001..006, SEARCH-001/002, META-001, MACRO-001/002, TEST-001/003/011.

## Reference identity and evidence

The owner supplied a local Hiew distribution containing `hiew32.exe`, the
English and Russian manuals, contextual help, and configuration. The manuals
identify **8.63**, with a 2018-12-31 release entry. Static file inspection
identifies the executable as PE32, i386, Windows console. The initial Windows
capture showed Hiew 8.63 without identifying the enabled edition. The later
paired replays labeled licensed verified the registered build. The separate
public demo replay identifies its edition explicitly.

Sources in this report are paraphrased from the supplied executable, English and
Russian manuals, contextual help, and configuration, with text decoded as CP866.
Section names and original line numbers make the findings reproducible for an
owner with the same distribution; the proprietary files and their fingerprints
are not included.

Evidence labels have distinct meanings:

- **Documented**: a behavior described by the supplied author documentation.
- **Implemented/tested**: a hiewbie behavior covered by its own tests; the PR's
  validation records the actual commands and host.
- **Observed**: a behavior recorded while running the named original executable
  in the recorded Windows environment.
- **Open**: a detail requiring a reference run, or an unimplemented parity gap.

### Runtime attempt

Wine 11.0 amd64 WoW64 itself reported its version. Both the Windows command
interpreter probe and `wine hiew32.exe /Oh=0 probe.bin` failed before the
reference program started:

```text
wineserver: socket: Operation not permitted
```

Exit status was 1. The generated 1,024-byte fixture remained unchanged. The
[attempt record](../evidence/hiew-8.63-runtime-attempt.json) identifies the
runtime and input without distributing either binary. This establishes a local
execution restriction, not an application defect or a Hiew/Wine incompatibility.

### Windows runtime observation

The supplied executable subsequently ran in a Windows 11 22H2 x86-64 environment
through an isolated Windows Server Core LTSC 2022 container and an 80 by
25 interactive console. The program identified itself as Hiew 8.63. Observation
used a generated 1,024-byte raw fixture and the supplied executable as a read-only
PE fixture. The original distribution and raw terminal capture remain outside
the repository.

Observed scenarios covered the Text, Hex, and 16-bit x86 Code views; F4 mode
selection and Enter cycling; contextual Help, Goto, Search, and Calculator;
Hex nibble editing, current-byte F3 restore, Escape discard, and F9 save; block
selection and export form; startup file browser; and PE summary/section overlays.
The sanitized [observation record](../evidence/hiew-8.63-windows-observation.json),
[UX skill](../../.agents/skills/hiew-ux/SKILL.md), and
[acceptance matrix](../../.agents/skills/hiew-ux/references/acceptance-matrix.md)
preserve the environment, visible state transitions, implementation guidance,
and explicit gates for remaining unknowns.

### Contextual Help

F1 opens a green command index with a double black frame and white-on-black
selected row. The page depends on the underlying view, edit session, or Search
prompt. Page Down selects the last row of the next page, and Page Up selects
the first row of the previous page. Enter and Escape close Help. F1 leaves an
open Help page in place. Closing Help above an input field restores its caret.

Hiewbie reproduces the frame and paging. CodeEdit keeps the 19-row frame
observed at 80 by 25 and scrolls to additional commands. Hiewbie uses
independently written descriptions and reports active and unavailable
bindings. The reference rejected a 52 by 17
console. Hiewbie clips the panel and keeps paging available in narrow terminals.
[Paired Windows observations](../evidence/hiew-8.63-windows-help.json)

### Command context inventory

The [native document inventory](native-document-functions.md) is checked against
the current function-key resolver. It covers plain, Shift, Ctrl, and Alt for the
three view and edit modes, with selection and access differences. The
[native dialog inventory](native-dialog-functions.md) is checked against the
binding tables used by the rendered footer and records availability in specific
dialog states. It also checks modified Help shortcuts in Files, History, and
the PE header. The native PTY replays the Files recall command through Help
after reopening the picker. It also checks that Ctrl+G in the reference list
retains the selected hit and that plain Enter follows its exact source after
Help closes. See [#370](https://github.com/stokaro/hiewbie/issues/370).
The checksum scan and logical section decode expose their cancellation
controls. Their completed panes expose F1 Help and Ctrl+G. A checksum review
requires explicit Enter to stage the field before the editor can save it.
Plain navigation scrolls the read-only logical view. The native PTY checks
that modified End and Help leave that viewport intact, Escape restores the
selected executable record, and the source bytes and modification time
remain unchanged. These are hiewbie controls for its executable reviews.
See [#372](https://github.com/stokaro/hiewbie/issues/372).

Hiewbie's save and device-write confirmations show their local controls.
The device recovery panel offers Retry through F9 or Ctrl+S. Generated
terminal states verify that both keys request the same reconciliation,
that moving between recovery ranges does not retry, and that canceling the
initial write keeps pending bytes. These checks cover hiewbie's recovery UI.
See [#374](https://github.com/stokaro/hiewbie/issues/374).

The following guides record ordinary keys and frontend entry points.

| Context | Command and evidence source | Acceptance owner |
| --- | --- | --- |
| Editor navigation, modes, and pending edits | [Native controls](../commands.md#navigation-return), [size changes](../commands.md#size-changing-edits), and [initial reference bindings](../compatibility.md#21-initial-binding-inventory) | [#213](https://github.com/stokaro/hiewbie/issues/213) |
| Block selection, placement, and output | [Blocks](../commands.md#blocks) and H12–H14 | [#42](https://github.com/stokaro/hiewbie/issues/42), [#43](https://github.com/stokaro/hiewbie/issues/43) |
| Search, file-set replacement, assembler, numeric inputs, and masks | [Search](../commands.md#search), [prompt editing and history](../commands.md#prompt-editing-and-history), and H10 | [#212](https://github.com/stokaro/hiewbie/issues/212), [#210](https://github.com/stokaro/hiewbie/issues/210) |
| File picker, History, arguments, and timestamps | [File browser](../commands.md#file-browser), [History and arguments](../commands.md#file-history-and-arguments), and H15 | [#213](https://github.com/stokaro/hiewbie/issues/213) |
| Executable panels and nested detail | [Analysis contexts](../commands.md#analysis-contexts) and H16–H21 | Scenario-specific owners in the reference inventory |
| Names, calculator, strings, Crypt, macros, and screen export | [Command guide](../commands.md) and H14, H22–H24 | Scenario-specific owners in the reference inventory |
| Startup flags, INI profiles, capability reports, and semantic IDs | [Native startup and command-line inventory](native-startup-commands.md), [startup observations](#repeatable-reference-capture), and [versioned command schema](../commands.md#command-catalog-and-replay) | [#34](https://github.com/stokaro/hiewbie/issues/34), [#24](https://github.com/stokaro/hiewbie/issues/24) |

### Mouse command model

The bundled HIEW 8.63 Help is authoritative author-documentation evidence for
the common pointer gestures. `[Mouse]` assigns wheel-button click to navigation
return, a left click on the percent bar to proportional Goto, a wheel over that
bar to Page Up or Page Down, and Ctrl+left-button motion to screen shifting.
The Hex and Decode sections add double-click block marking. The 8.40 changelog
introduces the `Mouse = On/Off` setting, and 8.43 records a Unicode edit hit-test
fix for nondefault Hex widths.

A fresh licensed HIEW 8.63 runtime observation used an 80 by 25 Windows console
and a generated 1,024-byte fixture. In Hex, a click selected the exact byte, a
body wheel notch moved four 16-byte rows, a wheel notch over the scrollbar also
moved four rows, and a track click jumped proportionally. A middle-button click
restored the position saved by Goto. In Decode, opcode clicks selected an exact
byte while instruction-text clicks selected the instruction start. Mode, Help,
and Files clicks and wheel events moved only their active selection; a click on
the document behind the mode chooser did nothing.

A [paired PercentBar replay](../evidence/hiew-8.63-windows-percentbar.json)
compared licensed HIEW and hiewbie at 80×25 and 100×35 on generated files of
0, 47, and 10,003 bytes in Text and Hex. Both editors matched the displayed
offset and first content row in all 252 frames. The run covered the outer
markers, page arrows, five track positions, the middle button, and Backspace.
The interior step is the file length divided by the number of track rows
plus one, rounded down before multiplying by the one-based track row.
In Hex, clicking the track centers the target byte. Text places its context
using the existing Goto row rules. Source bytes and timestamps matched their
initial values after each scenario.

Double-clicking a Hex byte or Decode opcode byte started block tracking. A
double-click at the other endpoint fixed the inclusive byte range, and a third
double-click cleared it. Decode instruction text and an ordinary left-button
drag did not mark a reference block. A click in reference Text was inert, while
its wheel navigation moved four display rows. Ctrl+left vertical motion shifted
the Hex and wrapped-Text viewports by one rendered row per injected motion. The
measured single horizontal motion event did not shift either view. With
`Mouse = Off`, the inactive scrollbar endpoints proved that the alternate
setting loaded and keyboard navigation remained available. Synthetic Win32
mouse records still reached the process because that injection bypasses host
mouse reporting. The sanitized event method, coordinates, results, and limits
are recorded in the [mouse observation].

Hiewbie preserves the common command meanings and keeps its additive
interactions explicit: Text clicks select exact bytes; a completed unmodified
drag directly fixes an inclusive Hex or Decode block; Decode instruction text
is an instruction-start block target; and Ctrl-drag initiation does not first
retarget the document cursor. Its deterministic hit-target tests cover Text,
Hex, Decode, dialogs, narrow layouts, horizontal offsets, scrollbars, resize
invalidation, pending digits, and exact function-bar release. The native PTY
replays SGR click, wheel, middle-button, drag, modal, resize, opt-out, and cleanup
sequences. The Windows native-console replay injects click, wheel, middle-button,
and drag records and checks the exact saved bytes. The packaged Chromium replay
uses exact rendered cell metadata and checks a reversed drag, middle-button
return, wheel navigation, dialog isolation, and low-digit editing without
changing the selected source file.

[mouse observation]: ../evidence/hiew-8.63-windows-mouse.json

## Corrections to the existing editor

These changes address existing M1 commands and coexist with the initial
Code/format implementation from [PR #6](https://github.com/stokaro/hiewbie/pull/6).
The remaining analysis and parity requirements stay in
[the implementation epic](https://github.com/stokaro/hiewbie/issues/1).

| Command | Baseline behavior | Refined hiewbie behavior and evidence |
| --- | --- | --- |
| Edit Backspace | Moves left and leaves the edited byte changed | Restore the preceding byte from the transaction's source, then move there. Hex and Decode overwrite retain a pending high digit (see the registered observation below). Documented: `hiew8.hlp`, `[HexEdit]`, line 337. |
| Edit F3 | Reports byte restore as unavailable | Restore the byte at the cursor to its source value, preserving other edits. Documented: `[HexEdit]`, line 323. |
| View F4 | Shares Enter's immediate mode cycle | Hiewbie implements an explicit Text/Hex/Code chooser using the shared `view.set-mode` command; Enter cycles all three. Observed Hiew 8.63 opens a centered Text/Hex/Decode chooser with the current mode selected and F1-F4 shortcuts for Text/Hex/Decode/Next. |
| View Shift+F7 | Rejected as an unsupported modified key | Invoke the same repeat-search path as Ctrl+Enter and Ctrl+R. Documented: `[Text]`, line 232; `[Hex]`, line 295. Original search continuation semantics remain a separate gap. |

Restore is deliberately distinct from undo history. For example, change byte 0
twice, change byte 1, return to byte 0, and press F3: byte 0 must return to its
source value while byte 1 stays changed. Undoing the most recent edit would act
on the wrong byte. Hiewbie keeps Ctrl+Z/Y as additive command-history operations;
restores themselves are undoable. A successful save establishes a new source
baseline for later transactions.

Previous-byte restore at offset zero is a no-op in hiewbie. A failed
source read preserves bytes, history and cursor. The
[boundary replay](../evidence/integer-edit-boundaries.md) separates registered
digit and cursor observations from hiewbie read-window tests. Code is
available in the chooser and uses the same byte transaction. In Code view, Backspace returns from a followed branch; in Code
edit mode it restores the previous byte. Text editing remains a hiewbie addition
rather than a verified original Text-mode command.

### Initial reference-controls validation

The initial controls commit
[`c4ded29`](https://github.com/stokaro/hiewbie/tree/c4ded2970784df2d9b6d087f9891a0ecb58c1a0d),
before integration with the analysis implementation, was checked on Linux
x86_64 with pinned Rust 1.90.0:

- `cargo xtask check` passed formatting, workspace Clippy with warnings denied,
  target-manifest validation and all **79 Rust tests**.
- `python3 -m unittest discover -s scripts -p 'test_pty_smoke.py' -v` passed
  all **8 harness lifecycle tests**.
- `python3 scripts/pty_smoke.py --binary <built-hiewbie> --record
  docs/evidence/native-editor.cast` passed **4 real PTY sessions**: mode
  selection/byte restoration/save, Shift+F7 repeat/save, discard/resize, and
  read-only refusal. They also checked exact terminal restoration.
- The [terminal recording](../evidence/native-editor.cast) shows the hiewbie
  workflow on a generated fixture and is refreshed when that workflow changes.
  It is not a recording of Hiew.

Those counts describe the initial commit, not the combined analysis/controls
suite. [PR #7](https://github.com/stokaro/hiewbie/pull/7) records validation of the
integrated head, including the executable-analysis PTY scenario. Native hiewbie
evidence does not establish original Hiew, Windows ConPTY, macOS terminal-
application, browser or release-matrix parity.

## Next development priorities

### Search fields, direction, and continuation

The English manual documents case-insensitive ASCII-field confirmation and
exact Hex-field confirmation (`hiew_en.txt`, Search and replace, lines 255–258).
The Russian manual includes Russian letters and describes continuation from
the last hit after ordinary movement, with resets on Ctrl+Home/End, F5 and a
new F7 query (`hiew_ru.txt`, lines 265–274). Translation tables include search
case mappings (`hiew_en.txt`, lines 516–521). The 8.63 in-program help
(`hiew8.hlp`, FindEdit) identifies F2 for direction, F4 for search area, F5
for the last hit, F6 for even/odd alignment in Unicode search, and F7 for
assembler input.

Hiewbie's paired Search prompt displays character and Hex representations
of one query. The character field uses the active Text encoding when opened
from Text and UTF-8 in other views. CP437 and CP866 fold representable case
pairs. UTF-8 and UTF-16 fold ASCII letters. XLT input and case maps apply when
a user table is selected. Hiewbie offers F3 exact comparison in its built-in
paired character fields. The XLT character field leaves F3 blank, as observed
in HIEW. F6 switches even or odd alignment for UTF-16. The Hex field compares
specified nibbles exactly. F2 changes direction and F5 follows the last hit. Shift+F7 uses saved continuation independent of
cursor movement and F5 Goto. Ctrl+Home/End restart repeat at the boundary
in the saved direction.
Esc in the prompt preserves the accepted pattern. Esc during a running
byte scan keeps the interrupted request for repeat. Native and core tests
exercise these rules and the no-wrap boundary policy. Alt+F7 reverses direction.
Ctrl+F7 uses the cursor byte as the comparison value and scans the file in
the current direction. The previous pattern and its block bounds remain intact.

F4 selects File or Block even before a mark exists. Confirming a Block
search without a completed mark opens the `Block not marked` alert. GoLast
requires a recorded match. The [marked block capture](../evidence/hiew-8.63-windows-blocks.json)
records the first exact byte hit within a completed block. Hiewbie
keeps the complete range for repeat in all three views. It accepts `??` for a
byte wildcard and `?` for a nibble mask in the Hex field. Alt+? inserts a
whole-byte wildcard.

#### Supplemental Windows demo search replay

The public Hiew32 Demo from the April 2025 archive ran in an 80×25 Windows
console with generated byte fixtures and direct keyboard input records. Shift+F7
found hits at hexadecimal offsets `3`, `6`, and `9` for byte `41` in
`A--A--A--A---ABABA`, even after the cursor moved from `6` past the next hit to
`B`. Alt+F7 moved subsequent repeats from `6` back to `3` and then `0`. In a
separate run, F5 Goto from `9` to `2` was followed by a repeat hit at `D`.
Ctrl+F7 from `3` selected `4` while the Search dialog showed Backward.
The licensed build followed the selected direction in the controlled replay
below.

On `!AQA--AAAB--AZA`, Alt+? between two `41` bytes produced Hex `41 ?? 41`
and the character preview `A?A`. Tab retained the wildcard in the character
field and confirmation found offsets `1` and `6` in succession. Plain `?`
in Hex left the field unchanged. After the three-byte match at `1`, the
settled Hex frame used the ordinary selected-byte attributes on the single
byte at `1` in each column. The registered replay confirmed the wildcard result
offsets. A successful four-byte Hex search in the registered run also
highlighted only the selected byte, with DOS attribute 71h.

The [hiewbie regression](../../crates/hiewbie/src/terminal/tests.rs)
`hex_search_marks_only_the_selected_byte_but_repeats_the_entire_match`
checks two Hex digits and the corresponding character against the ordinary
selection at offsets 1, 6 and 12. It also checks a four-byte match across
the row boundary and forward repeat on overlapping pairs of `41`.
The earlier implementation painted the full range in
Hex. Text still highlights the matching glyphs. The ordinary Decode
search and the separate Ctrl+F3 question have their own tests. Hiewbie
preserves a whole-byte wildcard when converting between Hex and a compatible
character encoding.

A separate public demo replay used generated CRLF Text at 80 by 25. An
on-screen match on body row 7 kept the first row in place. Repeats beyond
the viewport placed the match on row 12 with 11 preceding lines, and the
six matching cells had DOS color attribute 71h. This agrees with the
supplied HIEW Text screenshot. The Text Search footer showed F6 Even and
F7 Asm. F6 was muted for single-byte Text. F7 opened a registered-version
notice in the public demo. The full assembler panel was unavailable there.


#### Registered Windows Search replay

A registered HIEW 8.63 replay at 80 by 25 used generated Hex fixtures and
direct Windows console input. In `A--A--A--A---ABABA`, searching for `41`
and repeating reached `09`. F5 Goto to `02` left continuation unchanged,
and Shift+F7 selected `0D`. After exhaustion, Goto to `00` and Shift+F7
still reported `Target not found`. Ctrl+Home and Ctrl+End both restarted
forward repeat at `00` and backward repeat at `11`, regardless of where
the navigation chord placed the cursor.

On a short generated CRLF file, Text Ctrl+End kept the visible origin at
`00h`. A new backward F7 query found the last `A` at `13h`. A new
forward F7 query found the first `A` at `00h`. In Hex, Ctrl+End moved
to the blank cell at `1Bh`. From there a new backward query found
`13h`, and a new forward query reached the no-match alert. After a
backward hit at `13h`, Goto to `00h` and Shift+F7 found `12h`
in both views. The reset keys restarted repeat from the query's saved
direction in both views. In the [follow-up replay](../evidence/hiew-8.63-windows-search-origin.json),
Up after the Text hit at `0Bh` returned to the first visible row at
`00h` in both editors, and the next repeat reached `0Eh`. The earlier
hiewbie revision moved to `09h` on Up.

Replacing the query with `2` and pressing Escape kept the earlier pattern
in both editors. Shift+F7 reached the next forward hit at `12h` in Text
and Hex. Editing the replacement pattern and pressing F2 before Escape
also kept the earlier pattern. HIEW applied the new direction. From
a prior backward hit at `12h`, HIEW then repeated forward to `13h`.
The earlier hiewbie build kept the accepted direction and repeated
backward to `0Eh`. [FK-42](../ux-deviations.md#fk-42) now follows HIEW
for this direction change. [FK-54](../ux-deviations.md#fk-54) covers a
change of area before Escape.
After either canceled prompt, HIEW's Text title returned to the first
visible row at `00h`. Hiewbie retained the selected match offset in the
title. The first visible row stayed fixed in both editors, and the
fixture bytes and modification time stayed unchanged.

On a 70-line CRLF fixture at 80×25, HIEW scrolled from the first displayed
row after a Text hit. An on-page result on line 6 kept line 0 at the top.
Down displayed line 1, and Up from the original page kept line 0. An
off-page repeat on line 35 centered the result with line 24 at the top.
Up and Down then displayed lines 23 and 25. Ctrl+End displayed the final
page starting with line 47. A new backward search for a hit on line 65
centered it with line 54 at the top, then Page Up displayed line 31.
All these motions retained the saved continuation. Backward repeat from
line 31 centered its already visible match on line 35, with line 24 at
the top. [The paired Windows replay](../evidence/hiew-8.63-windows-search-text-scroll.json)
records matching title offsets and first displayed rows for all six cases.

With a completed block from `03` through `06`, backward repeat after either
chord found `06`. The forward run found `00` outside the mark after a reset
while the title still indicated Block. Hiewbie keeps the captured block
scope in both directions as required by
[#50](https://github.com/stokaro/hiewbie/issues/50). Forward repeat at
`03` after Ctrl+Home or Ctrl+End is [approved](../ux-deviations.md#h07-03).

In `AAAABAAACCCAAA`, a registered Hex search for `41 41` found `00`, `02`,
`05`, and `0B` going forward. A registered Text search for `AA` found the
same offsets. Backward Hex search from the end found `0C`, `0B`, `06`,
and `05`. Switching from backward to forward at `0B` exhausted the query.
Hiewbie's terminal uses the same restart rule: forward repeat starts after
the full match, and backward repeat starts one byte before the match's first
byte. With a block from `01` through `03`, registered forward Hex search
found only `01`. On a completed miss, the title in both editors displays the
last byte of the file or block for a forward scan and its first byte for a
backward scan. At 80×25 the title has 18 filled cells forward and 18 empty
cells backward. Text, Hex, and Decode keep their displayed rows under the
alert. For the generated PE32+ image, both Hex and Decode display the mapped
boundary `` .00000001`400011FF ``. F10 dismisses the alert and restores the
earlier position in the title. In a separate
Hex replay, repeating from a hit on the last byte went directly to the alert
with the ordinary title and without a progress bar.

Ctrl+F7 Other scans the file in the current direction. On `AAAABAAACCCAAA`
with `05` through `07` marked, Other moved from `06` to `08` forward and
to `04` backward. After a scoped `41` query hit at `05`, Other still found
`08`, and Shift+F7 then found `06` in the block. When the saved search hit
at `01` and Other moved to `04`, F5 GoLast returned to `01`. Without a
prior pattern hit, F5 remained inactive in the Search prompt.

Registered HIEW and hiewbie searched the same generated input with Alt+?
between two literal bytes in both the Hex and character fields. Each editor
found the first hit at `00` and the repeat at `04`, including a Hex run
that switched fields twice with Tab. A literal `3F` in Hex found `00`.
The isolated input of one Hex digit followed by `?` or Alt+? did not find
a match in either editor in this fixture.

A [paired Windows replay](../evidence/hiew-8.63-windows-search-spans.json)
verified forward and backward repeat on overlapping exact Hex hits and on
masked hits straddling 64 KiB boundaries. Both editors required the entire
match to fit in the marked block. Unicode OEM found separate even and odd
UTF-16 hits at the expected file offsets. When the mark changed after a
scoped hit, HIEW used the new mark on repeat. The historical candidate
retained the original block and found 10020h. The owner chose
[the HIEW rule](../ux-deviations.md#h07-04). The
[PTY replay](../../scripts/pty_smoke.py) now checks the new hit at
1FFFFh and the next miss at 20002h.

Both editors displayed a cancellation notice after Escape during a backward
scan of 256 MiB. The earlier hiewbie candidate restored the accepted forward
search and found the next hit at 03h. HIEW retried backward and missed at 00h.
All generated inputs kept their original bytes and timestamps. The
[current native tests](../../crates/hiewbie/src/terminal/search_scope_tests.rs)
require the [interrupted backward request](../ux-deviations.md#h07-05)
to restart from its original offset.

In a file of 1,100 equal bytes, forward Other moved Hex from `100h` to
`44Bh`, with the first row at `390h`, and Text to logical EOF at `44Ch`.
Other at the last Hex byte left the position in place. Backward exhaustion
opened `None` at both `100h` and `00h`. Dismissing it kept the cursor in
place. Backward Other from the blank EOF position skips zero bytes. In Hex it
found the first nonzero byte before a run of zeros, or showed `None` when the
whole file was zero. In Text it found the last nonzero byte at the end of a
file. Backspace returned from both a successful Other move and the forward
move to EOF. Text moved its origin at a hit with the regular body style.
On a 1,800-byte file at 80×25, both Other and pattern search displayed an
offscreen hit at `5D1h` with the Hex viewport starting at `510h`.
The registered replay also centered hits that were already visible. At
80×25, a hit at `12Ch` moved the first row from zero to `70h`. From a
viewport beginning at `400h`, a hit at `405h` from Search or Other moved
the first row back to `340h`. At 100×35, the already visible hit at
`1C0h` put the first row at `B0h`. A hit near the start keeps the first
row at zero. Hiewbie uses the same placement.

A registered Windows replay captured a separate forward Other miss when the
selected byte was zero. In Hex, Text, and Decode on a generated 1,800-byte
zero-filled file, HIEW displayed `None` and the logical EOF `708h` in the
editor title without the filled progress bar. Dismissing it restored the
previous position without executing the key. In Hex and Text this also
happened after Other moved from `41` to the first zero in a `41 00…` file.
A last byte of zero, the blank EOF position, and an empty file also showed
`None`. An empty Decode window showed the address row with no instruction.
A nonzero last Hex byte kept the cursor at `707h` without an alert and
centered the view at `640h`. Backspace returned the window to `700h` at
the same byte. Hiewbie uses a temporary title coordinate for the alert
and leaves the cursor, displayed rows, and retained pattern in place.
Across 16 paired scenarios, the editors matched in all 119 comparable
samples for the title position, first row address, alert visibility, and
progress shading. All 32 files retained their original bytes and timestamps.

F4 switched to Block before any mark existed and confirmation produced
`Block not marked`. Dismissing a replacement prompt left the previous pattern
and continuation active. HIEW reopened Search with the last completed query
and its active field. A completed miss also prefilled the next prompt. The
first typed digit replaced a carried Hex query, while moving the caret first
allowed editing in place. Page Up cleared the draft. Hiewbie prefills
compatible queries using the same rules. A scoped prefill requires the
same live marked range. A registered one-digit Hex query `4` previewed `40`,
and Enter selected the exact byte `40` at offset three in `41 04 42 40`.
The native dialog projects that zero until the user types a second digit.
Confirming it records `40` for repeat and reopening.

Registered HIEW 8.63 displayed one 20-cell `Unic:` field in a 75×5 panel
in Text with Unicode OEM selected. The upper-left cells at 80×25, 100×30,
and 140×35 were `(2,10)`, `(12,13)`, and `(32,15)`. The patterned field used
DOS attribute 3Fh and the shadow preserved the underlying glyphs with 03h.
Tab, Up, and Down toggled case comparison while keeping the field and caret
in place. F3 had no assignment. F6 still offered the opposite alignment
and updated the heading. F7 Asm was visible and disabled.

With the same generated input and direct Windows console key replay, all 25
paired panels matched their glyphs, attributes, and caret cells. The shadow
attributes, footer labels and colors, and all 17 complete 80-column footers
also matched. At wider sizes hiewbie distributes function-key slots across
the window.

On generated bytes `FF FE 41 00 BB 41 00 BB 61 00 BB 61 00`, searching for
`a` and pressing Shift+F7 found offsets `2`, `8` in Even and `5`, `B` in Odd
under case-insensitive comparison. Switching to exact comparison in Odd
skipped the uppercase character at `5`. Hiewbie uses the compact Unicode OEM
prompt and keeps the accepted alignment and case policy for repeat. Canceling
the draft preserves the current view and accepted query in hiewbie. The
separate UTF-16LE and UTF-16BE profiles provide a paired byte field.

The registered HIEW 8.63 console ran at 80 by 25 and 140 by 35 with generated
CRLF and UTF-16 samples. A visible Text hit kept the first row in place.
An offscreen hit at 140 by 35 appeared on row 17 with 16 preceding lines.
The match cells used DOS attribute 71h. Reopening Search left the match
highlighted behind the dialog. The initial dialog was centered at 140
columns. The supplied registered screenshots also show it at an offset,
but the path that positions it there has not been measured.

The Search bar shows F6 Even muted for single-byte Text. With Unicode OEM
selected, F6 changes the title alignment and labels the next action. In the
two-field prompt, F7 Asm opens a 72-by-5 gray panel below Search with an
inset double border and `CodeSize` and `CommandSelect` on its lower rule. F2 cycles x86 bitness and
F4 toggles encoding selection. Enter appends an instruction's bytes to the
Hex draft, clears the assembler field, and leaves it open. Escape returns
to Search with the appended bytes. The generated examples confirmed
`nop` as `90` and appending it to an existing `58` query. With selection
enabled in 64-bit mode, both Windows builds opened the encoding list and
appended `90` when the first row was confirmed. The paired Text run also
matched the first visible line and match color and row before and after a
repeat at 140 by 35. The [cross-mode replay](../evidence/search-cross-mode.md)
compares both encodings of a register move, selection, the Hex prefill,
scope and continuation in all three modes.

A registered HIEW 8.63 Windows console at 100×30 used x86-32 Decode and
three generated comparison rows. F7 Asm assembled `vcmpge_oqps xmm1,xmm2,xmm3`
into the Hex draft `C5 E8 C2 CB 1D`. Search selected file offset `20h`
and Shift+F7 reported no further match. The instruction at `10h` had the
same registers and predicate with stored immediate `3D`, while `30h` had
the signaling predicate with immediate `2D`. The original bytes remained
unchanged. Hiewbie's instruction search by name matches the architectural
predicate at `10h` and `20h`. Its Hex search and numeric predicate input
use the full immediate byte and reproduce the reference's exact match.

At 80×25 and 100×35 on Windows Server Core 2022 x64, registered HIEW 8.63
and hiewbie `ff82534c` accepted `nop` in F7 Asm from Hex at physical offset
zero. The generated ELF64 x86-64 image has one executable load segment at
physical `100h`, virtual `10000h`, with `40h` stored bytes. It stores `90`
in the unmapped gap at `F0h` and again in the segment at `120h`. Both
programs showed `90` in the preview and kept offset zero until submission.
HIEW's byte query stopped at `F0h`. Hiewbie's instruction search selected
`120h`, the first checked executable match. The mixed and exact Hex paths
use the stored bytes. Native macOS PTY verified the same instruction search
and preserved the source bytes and modification time.

#### Decode mask input

On December 21, 2026, registered HIEW 8.63 ran on Windows Server Core
2022 x64 in a Hyper-V container. Each case used a fresh console, file,
INI copy and visit history. The [generated bytes](../../tests/fixtures/h19-instruction-masks.json)
are `90 C3 90 C2 03 00 90 CB 90 CA 04 00 90 CF 90 C3`. Start in
Decode at offset zero. Send F7 twice and type each character separately.
The asterisk used the keypad Multiply key. Confirm the full input on
screen before sending Enter. A trial that sent all five characters in one
burst dropped input and was excluded. The results below require a normal
exit and unchanged file bytes and modification time.

| Input or control | Observed selection or response |
| --- | --- |
| `*ret*`, Enter at 80×25 and 100×35 | The Search and Asm windows closed and the title selected 01h. Five Shift+F7 presses selected 03h, 07h, 09h, 0Dh and 0Fh. |
| `*RET*`, Enter at 80×25 | The same six positions. The case of the letters made no difference. |
| `ret?*`, `re{tu}*` or `retn*;*` | 01h then 03h. The semicolon matched the procedure separator. |
| `ret?` or `*retn` | Target not found. Both patterns end before the separator. |
| `retn 3*` | 03h. A repeat reported no further match. |
| `!ret*` | 00h then 02h. Plain `!nop` went to the assembler. |
| `nop/ret*` | 00h then 02h. A slash without a wildcard in `nop/retn` produced an assembly error in HIEW. |
| A prior Hex draft of `CB`, then `*ret*` | 01h. The pending Hex byte did not constrain the mask. |
| Reopen F7, F7 at 01h | The outer draft was blank. Asm restored `*ret*`. Typing `nop` replaced the mask and Enter appended the encoded byte. |
| Enter the same mask from Hex | Illegal instruction at offset zero. |
| Enter the same mask from Decode with Ctrl+Enter | A control key record carrying LF (10) forced assembly and showed Illegal instruction. A record carrying CR (13) with the same modifier ran the mask and selected 01h. |

Start the same fixture at 08h. F7, F2, F7 left `Backward` visible.
After `*ret*`, Enter selected 09h and Shift+F7 selected 0Dh. Omitting
F2 gave the same pair. This held at 80×25 and 100×35. Delivering each
asterisk separately as a character instead of keypad Multiply also gave
09h and 0Dh. [H19-01](../ux-deviations.md#h19-01) records the approved
hiewbie behavior.

The placement of wildcards affects slash handling. On the same input,
`*/*`, `*/ret*`, `*op/re*` and `*nop/ret*` all missed. Each has only two
wildcards at the outer edges. With a further pattern character,
`*/*ret*`, `*/ret?*`, `*op/re?*` and `*{no}op/ret*` all selected 00h.
Terminating the sequence explicitly with `*/ret*/` also selected 00h.

| Additional generated bytes in x86-16 | Search and repeat observations |
| --- | --- |
| `40 41 42 43 44 C3` | `inc*/inc*` selected 00h, 01h and 02h. The matches overlapped. |
| `C2 03 00 C3 C3 C3 90` | `ret*/ret*` selected 00h, 03h and 04h. Repeat advanced by the first row of each pair. |
| 36 copies of `90`, then `C3` | `*` selected 00h, 0Fh, 1Eh and 24h. Another repeat stayed at 24h. |
| `CC CC CC 90 C3` | `*` selected 00h, 03h and 04h. |
| `90 C2 03 00` | `*ret*` selected 01h. Repeat stayed there without an alert. Appending a `90` made repeat report a miss at 04h. |
| `90 C3` | `nop/ret*` selected 00h. Repeat displayed a miss at 01h. A single `*ret*` at 01h repeated silently. |

In x86-32 on `90 8B 04 48 90 C3`, typing `mov eax,[eax+ecx*2]` and
pressing Enter ran a mask and missed at 05h. Ctrl+Enter with LF instead
appended `8B 04 48` to the Hex field. Escape then Enter found 01h.
The address expression and asterisk were visible before either submission.

The separate operand fixture was
`90 B8 03 00 90 B8 44 12 90 8B C3 90 89 D8 90 50 90 58 90 40 90 C3`.
In x86-16 Decode, `mov ax,*` selected 01h, 05h, 09h and 0Ch.
`*ax,bx` matched both register encodings at 09h and 0Ch.
`mov ax,01244*` matched 05h. Dropping the leading zero or inserting a
space after the comma produced no match in the corresponding controls.

For `90 EB 04 90 90 90 90 C3 90 74 01 90 C3 90`, `jmps 000000007*`
matched 01h and `j*000000007` missed. `*--?1` and `*--?2` matched
01h and 09h respectively. The same destination in two rows of
`90 EB 05 90 EB 02 90 90 CC` used key 1 twice. The first jump in
`90 EB 40 90 EB FA 90 C3` matched `*--X`. For the first branch fixture,
`ret*/nop` matched 07h and 0Ch. Adding a space on either side of the
slash missed.

The [hiewbie regressions](../evidence/code-assembly-search-acceptance.md#decode-instruction-masks)
record the implementation and the forced-assembly control separately.

#### Replace window

A registered HIEW 8.63 capture for [#920](https://github.com/stokaro/hiewbie/issues/920)
used the generated 32-line text file in Hex, Decode and Text at 80×25 and
100×35. Ctrl+F3 opened the Search window with a replacement part: a 74×11
surface whose double frame is at row 8, column 5 (70×9) at 80×25 and row 13,
column 15 at 100×35. The title is the Search title. Rows hold the ASCII field
(20 cells), the Hex field (60 cells, up to the right frame), a `Replace`
separator, and the same two fields again. Only the field with the caret is
3Fh; the rest of the surface is 70h, the close glyph 78h and the shadow 03h.
The footer is the Search footer. The first frame after the injected Ctrl+F3
showed the held-Ctrl layer, and the plain footer followed with the next key
record. The caret starts in the Hex field in Hex and Decode and in the ASCII
field with `noCase` in Text, after the last query.

Tab, Up and Down switched between ASCII and Hex in the active part only.
Enter with a pattern moved the caret to the same field of the replacement
part, and the search part could not be reached again. Enter with an empty
search part closed the window, and Enter with an empty replacement did
nothing. Esc closed the window from either part. F1 opened the `[FindEdit]`
Help of Search. F7 opened the assembler at the same place for both parts
(surface row 14 at 80×25, 19 at 100×35) and appended `90` for `nop` to the
part with the caret.

The second Enter closed the window, moved the cursor to the first match and
opened a `Replace` question (frame 11,18 44×3 at 80×25, 16,28 at 100×35) for
Y, N or A. Hex and Decode marked only the cursor byte with 71h; Text marked
the whole match. The question started at least two rows below the match row
and ended three rows above it when that would move it more than three rows
below its centered place. A forward run started at the first byte in the view
and a backward run at the last one, not at the cursor. Y replaced the match
and moved to the next one, N skipped it and A replaced the rest without
asking; after Y or N the next match started after the whole match. Esc showed
`Aborted by hacker`, Enter closed the question without a window, and
`Total replaces: N` followed when something was replaced. A run that reached
the end without a replacement showed `Target not found` and then returned to
the view before the run. A replacement overwrote only its own length and
never past the end of the file: replacing `4C 69` with `41` changed one byte,
and a six-byte replacement of a four-byte match also overwrote the next two
bytes. The file length stayed the same. Polling the file from a second
process showed that HIEW wrote the replacements once, when the run ended; F3
Undo in Hex edit did not restore them. Hiewbie follows the run and keeps its
review on F9; see [FK-52](../ux-deviations.md#fk-52).

<a id="replacement-write-times"></a>

**Replacement write times.** On December 20, 2026, eight fresh 80×25 raw
ConPTY sessions per editor on Windows build 20348 compared HIEW 8.63 with
the [hiewbie x64 package](https://github.com/stokaro/hiewbie/actions/runs/50609652396)
from test merge `102f9a02`. Each started with `ababa-aba` dated July 9, 2004
at 10:20:30 UTC and searched forward in Hex for `61 62 61`, replacing with
`58`. The two exit columns give the modification time after dismissing
the result with Esc and leaving the main view. Both editors gave these results.

| Answers | Final bytes | At the result | Exit with Esc | Exit with F10 |
| --- | --- | --- | --- | --- |
| A | `Xbaba-Xba` | Write time | Opening time | Write time |
| Y, N | `Xbaba-aba` | Write time | Opening time | Write time |
| Y, Enter | `Xbaba-aba` | Write time | Opening time | Write time |
| N, N | `ababa-aba` | Opening time | Opening time | Opening time |

The time still matched the opening time at the second question. All sessions
exited normally. The [native PTY replay](../../scripts/pty_smoke.py) checks
the same transitions and N followed by A on Unix.

The next Ctrl+F3 showed the last query and the replacement of the last run,
in the field the replacement was typed in, also after a run stopped at its
first question. With `X` typed in ASCII, the window opened with the caret
after `Line 0` in the ASCII field (column 20, row 9 at 80×25; column 30,
row 14 at 100×35) and `X` and `58` in the replacement part; Enter put the
caret after `X`. With `58 59` typed in Hex, both parts opened in Hex, with the
caret after `30 ` and, after Enter, after `59 `. The first character typed replaced the whole replacement, also after
Tab. A replacement canceled with Esc before its run was not kept, and F7 did
not show or clear it. Hiewbie does the same.

After a run stopped with Esc, Esc in the view asked
`Really quit (Y)es or (N)o ?` only when every window after the abort was
closed with Esc: `Aborted by hacker` and, after a replacement, `Total
replaces: N`. With Enter on `Aborted by hacker`, Down or F7 in between, or
after N at the question, the next Esc quit at once. A run that replaced every
match, stopped with Enter or reached its last match never asked. The
replacements were already written then, and the title read `FUO`. Hiewbie
quits at that Esc (FK-53, approved); see [FK-53](../ux-deviations.md#fk-53).

The question belongs to the run, not to `Aborted by hacker`. In Hex, an F7
Search for `FF` in a 4 GiB zero-filled file stopped with Esc during the scan
showed `Aborted by hacker` and returned the view to the offset before the
search. After Esc or Enter on that message, and also with Down in between,
the next Esc in the view quit at once without a question. A Shift+F7 repeat
stopped the same way also left no question. Text-mode F7 was not measured.
Hiewbie quits in all these cases too.

### Search progress, mode chooser, and cursor

On an 80×25 Windows console, a forward search for hex `FF` in a generated
512 MiB zero-filled sparse file showed a small double-bordered processing
panel. The title row displayed the scan offset and a shaded bar. Escape
opened an abort alert, then dismissing it restored the original offset.
This is separate from continuation and failed-match behavior. Pressing
F4 twice from Hex opened the chooser and then selected Decode while closing
the chooser, even when the highlight had moved to Text. Enter cycled Text,
Hex, and Decode. The Windows console reported a 12% native cursor in Hex
and ASCII editing, search, and Goto. The prior size and visibility returned
on exit. [Sanitized observation and cell bounds](../evidence/hiew-8.63-windows-dialogs.json)

In an edit field the cursor shows the mode: 12% in overwrite and 90% in insert
mode. Insert switches it. Goto, Calculator, both Search fields, the assembler
line, the Crypt instruction, the name and comment prompts, the file mask, the
file prompts for a block and for the state file, and the fill pattern all
opened at 12%. A field that was left in insert mode opened at 12% the next
time. Insert does nothing in Hex and ASCII byte editing, which stays at 12%.

Two settings of `hiew8.ini` change this. With `LineEditMode = Insert`, Goto,
Calculator, Search and the assembler line opened at 90%. With
`CursorShapeInvert = On`, fields had 90% in overwrite and 12% in insert mode,
and byte editing kept 12%.

### Hex viewport

The 80×25 console fits 23 data rows of 16 bytes. The first byte starts at
column 13 and its character at column 62, counting from zero. The frame
uses grouped byte separators, PC display glyphs, paired selection, a left
scrollbar, and a compact title and function bar. The PE32+ title shows the
full dotted virtual address in view, and rows show the low eight digits
until the console reaches 89 columns. Editing a PE switches to file offsets.
A high-digit overwrite retains the previous low digit when the cursor moves.
The [startup replay](#repeatable-reference-capture) verifies explicit Hex
startup. The physical modifier cases are tracked under
[unresolved reference questions](#unresolved-reference-questions).
[Paired Windows observations](../evidence/hiew-8.63-windows-hex.json)

On December 21, 2026, HIEW 8.63 in a Windows console at 80×25 and
100×35 returned from the edit underline directly to two highlighted
digits. The console reported the caret hidden on the first observed
view after Esc or F9, including when a low digit was still pending.
See the [key sequence and sampling limits](../evidence/terminal-acceptance.md#return-from-hex-edit).

A separate Windows x64 check used the same generated pattern at 80×25
and 160×35. HIEW 8.63 kept the second row at `10h` and the character
column at 62 in both. Down then F3 put the editing caret at column 13
on the second data row. Esc preserved the bytes and timestamp.
[WIDE-01](../ux-deviations.md#wide-01) records the hiewbie comparison.
The [35-row replay](../evidence/binary-table-editing.md#wide-hex-rows)
confirmed 16 bytes per HIEW row up to 300 columns. In PE32+ the first
digit moved from column 13 to 22 between widths 88 and 89. After Down
selected `10h`, F3 and Esc kept that byte selected while the address
switched to the file offset and back to the mapped value.

With the supplied HIEW 8.63 Help file present, F1 opened the Hex topic
in view and the HexEdit topic during editing. End and Space left Help
open in both topics. At 80×25, after F3 and the first digit `5` on
byte `41h`, F1, End, Space and Esc returned to the pending low digit
at column 14 of the first data row. The [paired Help check](../evidence/binary-table-editing.md#changing-row-width-during-an-edit)
also covers a pending digit on the second row at two wider sizes.

On a generated 8,960-byte file, Ctrl+Left and Ctrl+Right moved the Hex
viewport by one byte. Ctrl+Page Up and Ctrl+Page Down moved it by one
full row, preserving the column alignment after a byte shift. The cursor
kept its offset while visible and moved with the viewport when it would
otherwise leave the screen. Ctrl+Left moved the cursor back one byte once
the viewport reached byte zero. At a nonaligned origin within the first row,
Ctrl+Page Up stayed put. Ctrl+Page Down stayed put when all remaining bytes
fit. The same chords left the original Hex edit position and viewport
in place.

Ordinary Page Down keeps the byte's column and selects the first row on the
next page. If that row has no byte in the column, the cursor moves to the last
row on the current page containing the column. Page Up moves the viewport
back and keeps the cursor visible in its column. Near the beginning it moves
to the first row. A final page containing just one byte stays in place.
At 80×25, a 369-byte file reached this case, while a 370-byte file paged back.
Up and Down stay in place if the target row has no byte at the active column.

Home after a byte shift realigns the view and keeps the current byte. End in
view uses the end of the aligned file row. In edit, Home uses the displayed
row and Page Up and Page Down leave the edit position in place. Ctrl+End
opens the last page with the last byte visible. F5 aligns and centers its
destination even if the byte was already visible. Esc after entering Hex
edit restores the opening cursor and viewport, including a byte-shifted
origin. A completed save starts a new edit baseline.

In the [row-end replay](../evidence/binary-table-editing.md#end-in-hex-view-and-edit)
on Windows x64, HIEW 8.63 selected the last backed byte with End in view.
F3 followed by End instead reached the blank EOF position on a short byte
row. Both selected the last byte of a full row. F3 on the final byte typed
at EOF removed it and selected its predecessor. Backspace from EOF removed
that byte and stayed at the new EOF.

The Hex scrollbar fills from the top. The measured cell count uses a whole
percent at the end of one row beyond the visible page, then scales it to the
console height. Generated fixtures covered zero, short, full, and partial
pages at 80×25 and 100×35. The empty file retained the address row with blank
selected byte cells.

Registered HIEW 8.63 on Windows x64 also takes a percentage in Goto. The file
had 10007 bytes, at 100×35 and 80×25.

| Entered | Start | Result |
| --- | --- | --- |
| `50%`, `33%`, `1%`, `99%`, `0%` | any | 138Bh, CE6h, 64h, 26B2h, 0: the share of the length, rounded down |
| `100%` | any | 2716h, the last byte |
| `+10%`, `-10%` | 138Bh | 1773h and FA3h |
| `101%` | 0 | `Jump out of file` |

At 80×25 an offset behind the end of the file gave the same red window in Text
and Hex, and so did `-5` at offset 0 and `+FFFFFF` in Hex. A dotted address
without bytes in a PE32 file, `.FFFF0000` or `.401F00` behind the stored bytes of
a section, gave `Offset is out of file` in Hex, and the first one in Decode. Enter, Escape, `1`, F5 and Down each closed
the window together with the field and did nothing else, and the next F5 showed
the entry again. In a file without a known format `.20` went to offset 20h. An
empty field went to offset 0, and `-` alone kept the position. Hiewbie does the
same (`goto_answers_an_address_outside_the_file_like_hiew`,
`goto_reads_a_missing_number_as_zero_like_hiew`), with two differences: the second
window also has the reason, and the field stays open under both windows
([H01-06](../ux-deviations.md#h01-06)).

Hex, Text and Decode place the target as for a Goto address. In Text a signed
share counts from the top of the page, so three times `+10%` at 80×25 leads to
the rows 330h, 660h and 990h. The field ignores
`%` in an empty field and after a letter, so `A%` and `10t%` stay `A` and `10t`.
With a Ctrl+F5 Base the share counts as a displayed address, so `50%` leads to
another byte. Hiewbie counts it from the start of the file
([H01-04](../ux-deviations.md#h01-04)).

`Bar` in the INI file selects the position indicator. `Left`, the default,
draws the bar and its `▲` in the first column, and `Right` in the last one.
`Percent` draws no bar and writes the number right-aligned in the first four
cells of the title row, ` 52%`, in the title color 70h. The number is the same
whole percentage that fills the bar. Hex and Decode rows keep their columns in
all three. Text starts in the first column with `Right` and `Percent`, and a
wrapped line has 99, 99 and 100 cells at 100 columns. Edit keeps the indicator.
Candidate `--bar` replays matched every row and the number in Text, Hex and
Decode, in view and edit, on raw and PE32 files.

Decode showed the string instructions, port input and output, and `xlat`
without operands in 16-bit, 32-bit and 64-bit code. A segment, address-size or
operand-size prefix or REX does not add any, and `67 D7` is `xlatb`. The
[string instruction rows](../../tests/fixtures/x86-string-hiew-8.63.tsv) list
the mnemonics with their prefixes.

A registered Windows run on 2026-12-25 at 100×45 opened Decode at the entry point
of generated PE32 and PE32+ files. The
[prefixed branch rows](../../tests/fixtures/x86-prefixed-branches-hiew-8.63.tsv)
list 26 sequences for each. No row names a prefix: `2E`, `3E`, `64`, `66`, `67`,
`F2` or `F3`, alone or two of them, before a conditional branch, `loop`, `jecxz`,
`jmp`, `call` or `retn`. In PE32 a branch with `66` goes to the target of its 16-bit
form, shown as eight digits without a dot and a key.

The Windows console comparison used a raw 8,960-byte fixture and short
prefixes around page boundaries. Each 16-byte row begins with its
little-endian index followed by 14 successive byte values starting with the
low byte of the index. Text, Hex, and Decode startup state can vary, so each
case selected Hex through F4 before replaying the same input. Offsets,
viewport origins, body glyphs, visible color attributes, and scrollbar cells
matched in 308 of 313 Windows frames. Two differences were at the end of a
one-byte file, where the original let Right move one past the end and hiewbie
kept the selected byte. The other three followed an edit movement where the
original moved by a nibble and hiewbie moved by a byte. Escape restored the
pre-edit state in both programs. The macOS ARM64 and Linux x64 PTY subset
matched in all 88 frames per platform. The comparison covers body cells and
position, while cursor shape, fonts, and physical modifier input have separate
acceptance criteria.

The native caret replay also measured individual Hex edit keys. Left and
Right traverse the two digit cells of a byte before crossing to the next
byte. Tab moves to the character column, where Left and Right move one
byte. Up and Down preserve the active digit on another row. F3 after
moving the caret to the low digit restored that byte and advanced to the
next byte's high digit. Backspace restored the preceding byte and
preserved the active digit.

At EOF, the one-byte view fixture selected blank hexadecimal and character
cells, and repeated Right stayed there. In the five-byte edit fixture, Right
from the final low digit and F3 on the last byte moved the caret to EOF.
Repeated Right kept it there. Backspace selected the final byte's high digit
and Left selected its low digit.

The edit replay compared 88 active frames at 80×25 and 100×35. Hiewbie
ran in a Windows console, a macOS ARM64 PTY, and a Linux x64 PTY. After the
EOF change, each platform matched the Windows HIEW reference in 87 of 88
caret and offset comparisons and in 77 of 88 data-row glyph comparisons.
The five-byte EOF sequence matched all 11 frames. The remaining caret
difference and all 11 data-row differences involved incomplete digits.
That comparison used an earlier hiewbie version that canceled a first digit
on navigation. HIEW updates its edit buffer after each digit.

In the registered 80×25 follow-up, after Right reached EOF, a single Hex
digit `5` appended `50` and selected its low digit. Right moved to the new
EOF. Tab from the low digit kept the appended byte and opened its ASCII
cell. On an empty file selected through F4, entering `FC`, pressing Tab, and
typing `FC` created `FC 46 43`. F9 saved the exact bytes. Typing a high digit
at EOF and pressing Backspace kept the append while restoring the previous
source byte. Escape discarded the append.

F9 kept the EOF position after saving the final existing byte or an appended
byte. The next F3 edit used the saved file as its byte-restore source and kept
the `FUO` access indicator. Hiewbie supports these transitions through its
explicitly staged file edits. A high digit that creates a byte records an
append, and a later change to its low digit records an overwrite. In one
150 ms sample after F9, hiewbie was still completing the save and retained
the edit indicator. The offset and Hex body were already unchanged, and the
next sample and saved file matched the expected result.

The [address and Base comparison](../evidence/base-address-domains.md)
records the Decode byte shown after Escape and the next F3, including
the candidate mismatch and corrected native replay.

The [paired access-token replay](../evidence/hiew-8.63-windows-access-tokens.json)
compares licensed HIEW 8.63 and hiewbie at 80×25 and 100×35. Both start at
`FRO`, show `FRI` for the insertion preference, and show `FWO` on the first
edit. Escape clears edit mode and restores the original byte while leaving
`FWO` for the visit. F9 publishes the edited byte and shows `FUO`. Reopening
resets the token to `FRO` and displays the saved byte. The replay verifies the
physical cursor, first visible row, file bytes, and modification time. The
active Hex-edit caret matches in the measured states. The reported cursor
coordinates differ outside edit mode.

The reference read-only control holds the generated file with write sharing
denied. F3 displays a sharing error and then a read-only notice. Hiewbie also
uses an explicit read-only session for its control, where F3 reports that
restriction directly. Both keep `FRO`, the file bytes, and the modification
time. The harness stops the reference after observing the returned Hex screen.
The hiewbie control exits through Escape. Normal quit and reopen are checked
on the writable fixtures.

#### Incomplete Hex bytes

In the registered 8.63 Windows run, entering only the high digit `F` over
`00` moved the caret to the low nibble. F9 saved `F0`. Right followed by
F9 also saved `F0`. Opening and closing Help kept the low-nibble caret,
and typing `1` before saving produced `F1`. At file offset zero Backspace
left both the `F0` preview and the low-nibble caret in place. Typing `1` and
saving afterward produced `F1`. Hiewbie previews the high digit until the
other digit, caret movement, or a save applies it. F9 preserves the current
low digit if the user enters only the high one. Help and Backspace at offset
zero keep the caret and preview intact in Hex overwrite. In a second
registered replay, changing byte one to `AA` and typing `F` at byte two,
followed by Backspace, restored `01` at byte one and kept `F2` at byte two.
The caret returned to the low digit of byte one. Hiewbie applies both changes
as one undoable command after checking that the preceding source byte can be
restored.

The [native PTY replay](../../scripts/pty_smoke.py) checks a pending digit
at the end of a Hex row. It preserves the preview through Help, crosses the
row boundary, and restores the original byte with F3. F9 refuses to complete
a pending edit after the source path names a replacement. Restoring the
original path reveals the staged bytes and the same low-digit caret. Discard
leaves both files' bytes and timestamps intact.

A registered Windows replay entered a single high digit and then a letter
outside A–F or a space. In Hex and Decode the caret stayed on the low digit,
the byte preview remained visible, and F9 saved `F0` at offset `40h` without
changing any other byte. Hiewbie also keeps the preview and caret when a
source read failure prevents the second digit from being applied. This error
path was tested with an injected read failure in hiewbie.
F3 followed by F9 after a single changed digit restored the complete file in
both editors. HIEW advanced the modification time in that sequence. Hiewbie
kept the original modification time because no changed bytes remained.

An earlier macOS recording showed the editor disappearing while hiewbie
drew the intermediate Save phases. An 80×25 Windows console replay saved
each nibble separately with F9 in Hex and Decode on generated 1,024-byte
files. All 23 address rows stayed visible
in all 30 samples per save for both registered HIEW and hiewbie. No sample
showed a Save dialog. The first byte changed from `93` to `53` for the high
nibble or to `92` for the low nibble, and all other bytes stayed intact. The
first view-mode sample was at 15–16 ms for HIEW and 140–157 ms for hiewbie
in that container. Hiewbie defers progress feedback for 300 ms and uses the
command bar if a save takes longer. The macOS PTY regression checks exact bytes
and incremental terminal output for all four cases. The delayed replacement
replay verifies that progress updates touch only the command bar at a fixed size.

In Decode edit mode, the supplied Windows screenshot shows Tab opening the
assembler with the selected instruction in the input and `CommandSelect: Off`
in the lower border. Hiewbie opens the same seeded assembler through Tab,
Enter, and F2.

Registered Windows runs on 2026-12-24 used generated PE files and a 16-byte raw
file. The assembler field had the text of the row without its comment, for
example `jz           000000212`, `jmps`, or `add          edi,[rcx][-000000010]`.
Enter on these texts kept the bytes. With CommandSelect on, the list for a `7410`
offered `7410` and `0F840C000000`. The six-byte choice overwrote the next four
bytes without a question, and the cursor moved six bytes. At the end of the
raw file, a four-byte choice over the last two bytes and F9 changed the length
from 16 to 18 bytes. The window was 72 columns wide and centered at 80, 100,
160 and 200 columns. A number without a dot was a file offset, and a number
after a dot was a virtual address.

Registered Windows runs on 2026-12-25 entered memory operands in generated PE
files at 80×25, at file offset 200h of a section at 401000h or 140001000h. In
the PE32+ file `mov eax,[230]` gave `8B052A000000` and the row `[000000230]`,
and `mov eax,[.140001040]` gave `8B053A000000`. `mov eax,[140001040]` gave
`A14010004001000000`. With the image at 400000h, `mov ecx,[401040]` in 64-bit
code gave `8B0D3A0E4000`, and `[.401040]` was refused. In the PE32 file
`mov eax,[230]` gave `A130020000` and the row `[000000230]`, and both
`[401030]` and `[.401030]` gave `A130104000`. A branch to a number outside the
file, `jmp 401030`, gave `E92B0E4000` and the row `jmp 000401030`.

Registered Windows runs on 2026-12-25 at 100×35 pressed F3, F2 and Enter on the
unchanged text of the field in raw files. The field shows a sign-extended byte as
it is stored and reads it back as a positive number, so these instructions
changed:

| Mode | Stored bytes | Text of the field | Bytes after Enter |
| --- | --- | --- | --- |
| x86-32 | `83 E4 F0` | `and esp,0F0` | `81 E4 F0 00 00 00` |
| x86-64 | `48 83 E4 F0` | `and rsp,0F0` | `48 81 E4 F0 00 00 00` |
| x86-32 | `6A F0` | `push 0F0` | `68 F0 00 00 00` |
| x86-64 | `66 83 C0 F0` | `add ax,0F0` | `66 05 F0 00` |
| x86-64 | `0F 1F 44 00 00` | `nop [rax][rax][0]` | `0F 19 44 00 00` |
| x86-64 | `F3 0F 1E FA` | `nop edx` | `0F 19 C2`, and `FA` stayed |
| x86-64 | `F2 E8 00 01 00 00` | the call without its prefix | `E8 01 01 00 00`, and one byte stayed |

`CC`, `66 41 BC 01 00` and `48 C7 C0 F0 FF FF FF` stayed as they were. A typed
negative number gave the short form: `push -10` gave `6A F0`, and
`and rbx,-10` gave `48 83 E3 F0`. `and ebx,0F0` gave `81 E3 F0 00 00 00`, and
`cmp rbx,0FFFFF000` gave `48 81 FB 00 F0 FF FF`. `int 3` gave `CC`. HIEW refused
`imul edx,064` with `Incorrect number of arguments` and took `imul edx,edx,064`.
`fisttp [ebp][024]` gave `DF 4D 24`.

<a id="operands-beside-file-offsets"></a>
A registered Windows run on 2026-12-23 at 80×25 opened Decode edit in a generated
PE32+ file. Its code is at file offset 200h and address 140001000h, and its
second section at file offset 400h and address 140002000h. In edit the operands
were the sum of the displacement and the file offset of the next instruction:

| Offset | Bytes | Row in view | Row in edit |
| --- | --- | --- | --- |
| 200h | `FF15CA110000` | ``call q,[00000001`400021D0]`` | `call q,[0000013D0]` |
| 206h | `FF1594120000` | ``call q,[00000001`400022A0]`` | `call q,[0000014A0]` |

An absolute operand of 32-bit code kept the stored address in edit, as in the
PE32 file above: the row `A130104000` at 200h read `mov eax,[000401030]`.

Registered Windows observations at 80×25 showed that ordinary Home, End,
Page Up, and Page Down kept the current edit cell. From the middle byte of a
three-byte instruction, Down selected the beginning of the next row and Up
returned to the beginning of the first row. F3 restored the selected byte
and selected the next byte with the same high or low digit. Closing the
assembler input from Tab or F2 returned to the high digit.
The paired replay matched final length and byte changes in all 15 sequences.
The active offset and caret matched in 32 of 33 sampled edit transitions.
The remaining caret difference came from instruction decoding. HIEW rendered
`F0 91` as one `#UD(lock)` row while that hiewbie build kept two rows.
The subsequent [paired LOCK replay](../x86-decode-coverage.md#lock-prefixes)
confirmed one `#UD(lock)` row in both editors. Changing the first byte
from `90` to `F0` and pressing Down selected offset two, with the low-digit
caret in the same cell. F9 saved that single changed nibble.

### Shift and Alt with a movement key

On 2026-12-22 the licensed 8.63 console build ran at 80×25 on a generated text
file, once per state, with the same keys plain and with a modifier held.

- In Hex, Decode, Text, Hex edit and Decode edit, Shift, Alt and Alt+Shift with
  an arrow, Home, End, Page Up or Page Down do what the plain key does.
  Ctrl+Shift does what Ctrl does. A finished or unfinished block changes nothing
  about this.
- The Goto field, Files, the table chooser, the section list, the header field
  edit and the Mode list treat Shift and Alt the same way.
- `/` has no action in Hex view.

hiewbie follows since [#1182](https://github.com/stokaro/hiewbie/issues/1182).
Patches keeps Shift+Page Up and Shift+Page Down for its signature outcomes, and
an extension window receives the chord as it is.

### Block marking, scoped search, and export

A second 80×25 Windows console run used two independently generated files.
In Hex, starting at offset 5 and moving backward to offset 3 displayed lengths
1, 2, and 3 before the second `*` fixed the mark. The finalized mark kept its
bright yellow on magenta byte colors (DOS attribute `5Eh`) and removed the
live counter. `[` and `]` moved to offsets 3 and
5. The F2 write form accepted the path, offset, and translation-table choice
in sequence. The raw export wrote bytes `00 01`. Appending a reversed mark
of offsets 3–5 produced `00 01 03 04 05`.

The 80×25 recording places the main double frame from column 7 through 72,
on rows 9 through 15 (zero-based). The filename, offset, and table lines are
on rows 12 through 14. Accepting the offset opens a separate centered table
chooser with a double frame, no title, and `As Is`, `Unicode OEM/Even`, and
`Utf-8` when no external XLT file is present.

For exact block search, the fixture contained `A--A--A--A---ABABA`, and the
marked range was 2–9. F4 switched the Search area to Block, and confirming hex
`41` from offset 2 found offset 3. That transport delivered Shift+F7 as an
unmodified key. The later [registered Search replay](#registered-windows-search-replay)
records scoped Shift+F7, exhaustion boundaries, and Ctrl+F7. See also the
[initial block observation](../evidence/hiew-8.63-windows-blocks.json).

The [paired block modifier replay](../evidence/hiew-8.63-windows-block-modifiers.json)
uses a generated 12-byte Hex fixture in Windows ConPTY at 80×25 and 100×35.
Ctrl+Multiply fixes a whole-file selection and preserves the byte cursor.
Alt+Multiply leaves an absent or live mark as it was. With a fixed selection,
the cursor at or before the first byte moves the first endpoint. Otherwise it
moves the last endpoint. Forward and reversed marks follow the same rule.
The replay verifies the live counter, visible selected bytes, caret offset,
source bytes, and source modification time.

Hiewbie retains a completed block when changing views or editing. It uses the
marked range captured on search confirmation and asks for an additional
confirmation before updating an existing export file. Its export offers raw
bytes, user XLT output maps, UTF-16LE converted to OEM, and the active Text
profile converted to UTF-8.
Hiewbie warns before confirming an XLT map that can merge byte values.
The [binary output comparison](../evidence/block-output-rows.md) verifies
the highlighted Utf-8 row in registered Hex and Decode. Both preserved the
marked bytes on the measured inputs. With [PairedXLT active](../evidence/block-output-rows.md#registered-comparison-with-pairedxlt),
the measured Utf-8 and As Is rows exported the same physical bytes. At
both starting offsets the XLT row applied the output map and Unicode
OEM/Even produced four CP437 bytes. The paired measurements resolve
`block-xlt-output` and `block-utf8-output` for H13. The
[`binary_block_output_rows` replay](../../scripts/pty_smoke.py)
checks the generated table, refusal, output and unchanged source.
The previous-file import replay below
records one cross-file block history case.

In the [paired Windows picker replay](../evidence/hiew-8.63-windows-block-output-picker.json),
F9 was labeled **Files** in the Write block form at 80×25 and 100×35.
In each editor, Escape from the picker restored the exact character frame
of its form. Enter on the existing destination filled the path field and
kept the source open. Two further Enter presses reached the table chooser.
The replay canceled before publication, and both files retained their bytes
and modification times.

In the [registered OEM conversion replay](../evidence/hiew-8.63-windows-block-oem-export.json),
**Unicode OEM/Even** interpreted pairs as UTF-16LE starting at the first
selected byte. Under system OEM CP437, `41 00 E9 00 93 03 42 00` produced
`41 82 E2 42`. Starting the selected range at an odd file offset still used
the first selected byte. HIEW omitted a final unpaired byte and produced two
question marks for a supplementary character in the CP437 test. Hiewbie
reports either conversion failure before publication and preserves the
destination intact. See [#380](https://github.com/stokaro/hiewbie/issues/380).

The author documentation assigns Ctrl+F2 to importing a block at the current
position in Hex and Decode. In the [paired Windows Hex replay](../evidence/hiew-8.63-windows-assembly-block-prompts.json),
Ctrl+F2 opened File, Offset, and Table fields in HIEW. The form displayed the
active mark at offsets zero through one while the cursor was at offset one.
Confirming As Is wrote the two imported bytes immediately at offsets zero
through one. Hiewbie showed File, Offset, and Length, then reviewed the source
range before staging the overwrite at cursor offset one. Escape discarded
that staged change and preserved the original file. The replay covers one
marked Hex overwrite and one input format.

### Printed blocks and previous-file imports

The [print-block reference observation](../evidence/hiew-8.63-windows-print-block.json)
used a Windows Server 2022 reference console and generated 64-byte flat inputs
at 80×25 and 100×30. A reversed mark of offsets two through five printed a
single Hex row starting at physical offset zero. The unselected cells were
blank and the selected ASCII column contained `BCDE`. Both console sizes
produced the same 79-byte CRLF output. In Decode, four selected one-byte
instructions printed on separate CRLF rows with offsets, opcode bytes, and
mnemonics. The reference source remained unchanged in both views.

A later run printed blocks of generated PE32, PE32+, ARM and ELF64 files at
80×25. HIEW prints the rows of the view. An address, a colon and a blank come
first, then the opcode bytes in 30 cells and a blank, the mnemonic in 13 cells
and the operands. The rows follow Alt+F1, Alt+F11, Ctrl+F5 and Ctrl+Left. A name
is on a line of its own, and a comment ends its row. A row has its key only when
it is on the screen; the arrow is a blank. A block that ends inside an
instruction prints the whole instruction, and one that starts inside an
instruction starts there. Padding is one row for each 15 bytes. In a 64-bit file
the address takes 18 cells and covers the first bytes. Hex prints the address of
the view, `.40001000:` for a PE32+ image at 1`40000000h, and blanks for the
characters below 20h.

Hiewbie's [print tests](../../crates/hiewbie/src/terminal/print_tests.rs) check
whole rows, and its [block export tests](../../crates/hiewbie/tests/block_export.rs)
check the output file. Its previous-file workflow captures a finished
mark and file identity on a successful file switch. F2 in Read block opens a
review of that capture. In F1 Help, Space on PrevBlk opens the same review.
The [native replay](../../scripts/pty_smoke.py) uses a reversed mark, reuses it
across two generated files, visits review Help, and
asserts exact bytes before and after the explicit save. HIEW's `[BlockRead]`
Help names F2 `PrevBlk` for the previous completed block. An earlier Ctrl+F2
capture at 80×25 and 100×30 reached the GetBlk command layer. In the
[paired replay](../evidence/hiew-8.63-windows-modal-help.json) at 80×25,
Ctrl+F2 in HIEW listed the previous file's range. F2 toggled its path display.
Enter opened the table chooser. Confirming As Is wrote `0BCDE567` to the
generated destination before exit. Hiewbie's Help route reviewed the same
range and staged the same bytes. Discard left the destination unchanged.
Hiewbie reviews source identity and range before staging and rejects a
replaced or changed source.

### Copy and move a marked block

On the 80 by 25 Windows console, Shift+F5 and Shift+F6 read the destination
from the current byte. Insert visibly changed the placement before
confirmation. The original asked for Yes or No in a red dialog. A confirmed
overwrite move removed only the source bytes outside the destination.
An insertion move into the block left the bytes alone. See the [console
observation](../evidence/hiew-8.63-windows-block-transfer.json).

The original wrote on Yes. Hiewbie stages the transfer in one undoable edit
and uses F9 for persistence.

The [Decode transfer reference observation](../evidence/hiew-8.63-windows-decode-block-transfer.json)
used flat x86 at 80×25 and 100×30 on Windows Server 2022.
The 64-byte fixture alternated `90` and `91` with distinct bytes at odd
offsets one through nine. The reversed mark selected raw offsets two through
five. An overlapping overwrite at offset three left 64 bytes and began
`90 91 90 90 93 90 95 97 90 99`. An insertion move to offset nine left
64 bytes and began `90 91 90 97 90 90 93 90 95 99`. An insertion move to
offset three left the fixture unchanged. The original opened a Yes/No
confirmation for each action. After Yes it retained Decode view and the
shown destination offset. The hiewbie Decode replay uses a separately
generated input and independently computed byte outcomes. Its Help round
trip and cancellation preserve the chosen placement and mark, and its
Undo/Redo and save exercise the transaction explicitly. The native Windows
console replay repeats the overlapping Decode copy and the insertion no-op,
including exact saved bytes and terminal restoration.

### H14 Crypt programs

**Documented:** The Crypt section in the HIEW 8.63 English manual describes
byte, word, dword, and qword inputs and outputs through AL, AX, EAX, and RAX.
It describes MOV, XOR, ADD, SUB, ROL, ROR, XCHG, NEG, AND, OR, MUL, DIV,
and the line-addressed LOOP. Binary operands are registers of equal width or a
register and an immediate, except that XCHG requires registers. NEG uses one
register. MUL and DIV accept a register or immediate and operate on full RAX.
DIV also returns a remainder in RDX. The documented language has no memory
operands or general jumps. The [implemented grammar](../crypt.md) lists its
register aliases, forms, input/output rules, and hiewbie limits.

**Observed:** On 2026-12-05, the supplied HIEW 8.63 executable ran in a Windows
Server 2022 console at 80×25 using original, generated 32-byte flat-file inputs
with values 00 through 1F. View Alt+F3 with a completed block mark opened CryBlk.
Edit Ctrl+F7 opened the settings panel. Edit F7 initially opened the editor
when no program was ready. With a configured program, F7 ran at the cursor
and advanced one unit. F2 offered all four sizes and F3 switched traversal
direction. F9 wrote a text program headed `[HiewCrypt 7.40]` with the selected
width and direction followed by source and CRLF line endings. F10 opened Load.

The byte program `XOR AL,55` changed 00 to 55 without an explicit LOOP.
`ADD BL,1`, `MOV AL,BL`, `LOOP 1` wrote 01, 02, and 03 across consecutive
F7 commands at the start of the fixture. With `LOOP 2` the first invocation
wrote 01 and the next kept 01, confirming continuation at the second instruction.
`MOV RAX,1122334455667788`, `MOV EAX,0`, `ROR RAX,20`, `LOOP 1`
wrote 44, confirming preservation of the upper half. The generated unsigned
multiply/divide and exchange vector in the hiewbie tests also produced FF
in the Windows run. These are byte-level observations on synthetic programs.

The [contextual Crypt replay](../evidence/hiew-8.63-windows-crypt-help.json)
observed F2 changing Byte to Word and F3 changing Forward to Backward in
CryBlk. F1 reported that the Help file was unavailable. The original bar
showed F6 GoErr, F7 Exit, F9 Store, and F10 Load. It also checked the
hiewbie Preview and Export paths through Help with generated program and
clipboard input.

The [follow-up GoErr and Exit replay](../evidence/hiew-8.63-windows-crypt-goerr.json)
measured their behavior at 80×25. After accepting `XOR AL,55` in the instruction
field and returning to the program list, CryBlk F7 returned to Hex and rewrote
bytes 2 through 5 without an additional F9. CrySet F7 retained its program and
returned to Hex edit. A second F7 changed the current value in the editor and
advanced the cursor. The disk still held the original bytes after closing
without F9. With `MOV BL,0` and `DIV BL`, CryBlk reported division by zero.
Reopening marked the failing instruction as the execution position. Selecting
the preceding instruction and pressing F6 left that selection in place in this
replay. Hiewbie's GoErr selects the last diagnostic's source line in the
program and keeps the file separate from the preview.

**Window (2026-12-18):** At 80×25 and 100×35, Crypt, CrySet and CryBlk drew the
same window: 64 columns including its margin, from row 2 to the fourth row
from the bottom, with the frame at 3,10 60×19 and 3,20 60×29. The title in the
top border read `[ Byte/Forward ]`, `[Dword/Forward ]` or `[ Byte/Backward]`.
Each row held a right-aligned line number in three cells, an arrow on the line
where the next run starts, 30 cells of instruction, a vertical bar and the
register column `` rax=00000000`00000000 `` in the order RAX, RBX, RCX, RDX, RSI,
RDI, RBP, RSP and R8 to R15. The list always ended with an empty numbered line.
The selected line was white on cyan from the second cell of its number to the
bar. Typing or Enter opened an untitled 30-cell field in a 34×3 frame centered
on the screen with only F1 Help in the footer. Enter stored the line, selected
the next one and kept the field open; Escape closed it; Delete removed the
selected line. The footer read `1Help 2Size 3Direct 4Clear 5ClrReg 6GoErr
7Exit 9Store 10Load`, with `11Trace` added at 100 columns. GoErr was
unavailable without an error; Store was drawn unavailable in most states but
F9 still opened its prompt. After two F7 runs of `ADD BL,1`, `MOV AL,BL`,
`LOOP 1` the window showed RAX and RBX equal to 2 and the arrow on line 1.

**Trace and the start line (2026-12-19):** The
[trace replay](../evidence/hiew-8.63-windows-crypt-trace.json) used the 32-byte
fixture 00 to 1F at 80×25 and 100×35 in Crypt, CrySet and CryBlk. F11 ran the
instruction at the arrow on the registers only. It did not load the unit at
the cursor into AL, wrote nothing and left the cursor; the file was unchanged
on disk after leaving without F9. With `ADD BL,1`, `XOR AL,55`, `LOOP 2` six
presses from line 1 showed RBX 1 with the arrow on line 2, then RAX 55 on line
3, then line 2 for the LOOP, RAX 0 on line 3, line 2 again and RAX 55 on line 3.
After a last instruction that was not a LOOP the arrow stayed on it. F11 worked
at 80 columns, where the bar has no F11 label. At 100 columns `11Trace` was
drawn 37h with an empty program and 30h with one; in the instruction field only
F1 Help was available. With an empty program F11, Plus and Minus changed
nothing.

Plus and Minus, on the gray keypad or typed, moved the arrow to the next or
previous instruction and stopped at the last and the first. They did not move
the selection or open the field; in the field they were typed characters and
F11 did nothing. The arrow kept its line number when a line was edited,
inserted or deleted, and across F2, F3, F5, Escape and reopening, and F9. F4
and F10 Load returned it to line 1 with cleared registers. After the line
under the arrow was deleted, the arrow stood on the empty last line: F11 and
Plus did nothing there, Minus moved to the last instruction, and F7 loaded the
unit, stored it unchanged, advanced the cursor and returned the arrow to line 1.
F7 and CryBlk started at the arrow: CryBlk on bytes 2 to 5 with `ADD BL,1`,
`MOV AL,BL`, `LOOP 1` after one Plus wrote 00 01 02 03.

With `MOV BL,0`, `DIV BL`, `LOOP 1`, the second F11 showed the red alert
`Division by 0` in a 48×5 box, 4Eh with `[x]` 48h, at columns 16–63 and rows
10–14 at 80×25 and columns 26–73 and rows 15–19 at 100×35, with a 00h shadow
two columns right and one row down and a blank bar. The next key closed it and
did nothing else. The arrow stayed on `DIV BL`, the registers were unchanged
and GoErr stayed unavailable. The field rejected `; note`, `add bl,1 ; inc` and
`foo` at Enter with the `Illegal instruction` alert, so HIEW programs hold no
comment lines. That alert had the same box, colors and shadow over the field
and a blank bar; Escape closed it, and the field kept `foo` with the caret
after it.

Insert on line 1 of three added an empty line 2 at once and opened the field
on it; the arrow, on line 2 before, stayed on the empty line, and the register
column showed `Errors: 1` under R15. Typing `mov cl,1` and Enter stored the
line and closed the field with the selection on it. After a typed `+` with
Shift, and after Ctrl+F7 or Alt+F3 opened the window, the bar kept the blank
Shift, Ctrl or Alt layer after the release until the next key.

**Implemented/tested:** hiewbie draws the same window and inserts bounded
preview and explicit Apply ahead of the normal save, and offers cancellation
and separate preview export. F11 Trace, Plus and Minus follow the trace replay
([`crypt_trace_tests.rs`](../../crates/hiewbie/src/terminal/crypt_trace_tests.rs),
[#937](https://github.com/stokaro/hiewbie/issues/937)). The same key plans on
the Windows build matched the window cells and attributes of these replays,
including the alert; the 100-column bar spreads its slots as
[BAR-01](../ux-deviations.md#bar-01) approves. The Enter check, Insert and
the bar layer of the last key follow these replays too. Hiewbie keeps blank and
comment lines with an instruction-number gutter
([CRY-01](../ux-deviations.md#cry-01)): the arrow passes them, `LOOP n` counts
instructions, and an inserted empty line is a valid blank line. The Store and
Load path page and the F7 preview remain.
The required CryBlk/Crypt/CrySet workflows, including parameters, persistence,
and range, are listed in [Crypt programs](../crypt.md).

### Bit and fixed-width integer entry

The [integer and restore replay](../evidence/integer-edit-boundaries.md)
adds intermediate drafts, cursor coordinates, error cases and return positions
for both widths of value entry and all three bit fields.

The Windows Server 2022 native console at 80×25 and 100×30 used a generated
64-byte file containing 40h through 7Fh. In Hex edit, F4/F5/F6 opened byte,
word, and dword bit fields. The active bit initially occupied the highest
position. With F2, the byte at offset 0 changed to C0h, the byte at offset 1
changed to C1h in the word, and the byte at offset 3 changed to C3h in the
dword. The other bytes in each fixture stayed unchanged.

Alt+F3 and Alt+F4 showed the little-endian logical values 43424140h and
4746454443424140h. Entering 80000001 in the dword field wrote 01 00 00 80.
The qword accepted FFFFFFFFFFFFFFFF and wrote eight FF bytes. The dword form
accepted -1t and wrote four FF bytes. Escape without applying preserved the
fixture. The candidate uses these same numeric interpretations and stages an
undoable overwrite until an explicit save. The browser also offers big-endian
entry and validates the whole field through the shared parser.

### Insert and restore a byte in Hex

The Windows console observation opened an eight-byte fixture in Hex and
moved to offset 2. Shift+F3 displayed a count field initialized to 1. Typing
2 and confirming with Enter grew the file to ten bytes immediately.
The two new bytes were zero, and the previous byte at offset 2 moved to
offset 4. In a subsequent Hex edit, Backspace restored the first inserted
byte to zero after an overwrite. A separate Backspace restored the shifted
byte at offset 4 to its saved value. Insert and Shift+F3 inside the tested
overwrite edit did not grow the fixture.

Hiewbie keeps inserted bytes in the undoable transaction until F9. F3 and
Backspace report an absent source value on a pending insertion. Once F9
saves it, the inserted byte becomes part of the source baseline. The
native PTY scenario checks both restore keys before and after reopening.

### Paste and copy through the clipboard

A registered HIEW 8.63 run at 80×25 for [#1789](https://github.com/stokaro/hiewbie/issues/1789)
used a generated file with the bytes 00 to 3F. The clipboard got Unicode text before
each start. F3 opened Hex edit, and Shift+Insert pasted.

| Start | Clipboard | Result |
| --- | --- | --- |
| Hex column, offset 0 | `DE AD zz be-EF 1` | DE AD BE EF at 0, cursor at 4. The digit without a pair is left out |
| Offset 2 after typing `A` | `AABBCC` | AA BB CC at 2. The typed digit does not count |
| Low digit of offset 0 | `AABB` | AA BB at 0 |
| Hex column, offset 0 | `0xDE, 0xAD` | 0D E0 AD at 0 |
| Hex column, offset 0 | `0x1, 0x2` | 01 02 at 0 |
| Hex column, offset 0 | `0x1, 0x23, 0x4` | 01 02 30 at 0 |
| Hex column, offset 0 | `DE AD B` | DE AD at 0 |
| Hex column, offset 0 | `0xDEAD` | 0D EA at 0 |
| Hex column, offset 0 | `00000010: DE AD` | 00 00 00 10 DE AD at 0 |
| Hex column, offset 0 | `xyz` | No change |
| Offset 3Dh of 40h | `0102030405060708` | The bytes go past the end, and the file has 45h bytes |
| Character column, offset 0 | `Hello` | 48 65 6C 6C 6F at 0 |
| View, Code edit, Text | Digits or text | No change |

Esc after a paste restored the file. Ctrl+V did nothing in Hex edit.

In Hex view, Shift+Delete copied a fixed block as text in the OEM code page. The bytes
41 80 E0 0A arrived as U+0041, U+00C7, U+03B1 and U+000A. A block that began with a zero byte
arrived empty. Shift+Delete in Hex edit and Ctrl+Insert in Hex view left the clipboard unchanged.

### XOR a pattern in Hex and Decode Edit

In the licensed Windows 80×25 run, F8 in Hex Edit opened the `XOR string`
prompt. A 2026-12-18 capture placed its frame at 10,5 70×5 on 80×25 and at
15,15 70×5 on 100×35, with the caption centered in the top border, a 20-cell
ASCII field and a 60-cell Hex field that reaches the right border. The footer
showed only `7Asm`; F1 did nothing. ASCII `QZ` and Hex `A5 3C` each produced a two-byte pattern.
Enter accepted the pattern and returned to the same byte. Each subsequent
F8 XORed the two bytes beginning at the cursor and advanced two bytes.
A completed block from offsets 0 through 3 left that range rule unchanged.
Starting on the low nibble applied the pattern to the whole byte and retained
the low nibble at the destination. A two-byte pattern at the final byte left
the cursor and bytes unchanged. Ctrl+F8 reopened the accepted pattern for
editing. F7 in the pattern prompt opened an assembler with 32-bit code size.
Assembling `nop` produced `90`, which changed `80` to `10` on the next F8.
Decode Edit also applied `51 5A` from the exact selected byte inside a decoded
row. The accepted pattern survived F9, another edit, and switching to the next
file argument. Accepting an empty draft made the next F8 open the empty prompt.

F9 saved the staged bytes. Escape discarded the edits. Escape from the
initial pattern prompt restored the cursor and preserved the original bytes
and timestamp. The [Windows replay record](../evidence/hiew-8.63-windows-edit-xor.json)
contains the exact before and after bytes. Hiewbie applies one bounded,
undoable command and keeps the accepted pattern for the native editor session.
The Windows x64 native console and macOS ARM64 PTY replays verified exact
save and discard bytes in both modes.
[#363](https://github.com/stokaro/hiewbie/issues/363) tracks this interaction.

### Structural edit confirmations

The [structural reference observation](../evidence/hiew-8.63-windows-structural-edits.json)
used registered HIEW 8.63 runs with generated 64-byte flat files at 80×25 and
100×30. Shift+F3 in both Hex and Decode opened a centered `Insert 1 byte(s)`
field at the selected raw offset. Escape left the cursor, length, bytes, and
completed mark unchanged. Shift+F2 over a reversed mark of offsets two through
five opened `Delete block` with `(Y)es or (N)o ?`; Escape returned to the same
cursor and mark without changing the file. The same labels and initial values
were present at both terminal sizes.

Edit-mode F10 opened `Truncate file` with the same Yes/No control in Hex at
offset zero, offset two, and the selectable empty position at offset 64, and
in Decode at offset two. A prior overwrite remained visible behind the
confirmation. Escape kept that overwrite in the edit session and left the
disk bytes unchanged. Yes at offset two immediately reduced either original
file to its first two bytes and left the displayed cursor at raw offset two.
The original has no separate staged state or Undo/Redo boundary for these
structural writes. Hiewbie deliberately keeps Insert, DelBlk, and Trunc in one
reversible transaction until F9, while preserving the measured raw offsets,
inclusive mark, confirmation labels, and cancel result. Its native Windows
console replay stages and discards a filled insertion, cancels and then saves a
reversed block deletion, and verifies the exact bytes around Undo and Redo.

The supplied executable opened as `FRO` in the registered read-only control.
It did not offer edit mode, so none of the three structural confirmations was
reachable. Hiewbie likewise refuses the edit transaction before any Insert,
DelBlk, or Trunc draft can be created.

### Calculator

Alt+= opens the same dialog in view and Hex editing. Enter updates signed
decimal, unsigned decimal, binary, split hexadecimal, and the eight display
bytes. Page Up clears the input and retains the last result. Insert toggles
between replacement and insertion. Reopening puts the caret at the end of
the retained expression. F1 opens a green operator and reference panel above
the Calculator and hides the caret until the panel closes.

The observed 8.63 default wraps arithmetic at 64 bits. Division and
comparisons are signed. Right shift fills with zero. On the tested program
`010+100t+10i` evaluated to `76h`. The `o` suffix selected octal explicitly.
A zero divisor replaced the output rows with a caret marker and an error.
The lower- and uppercase typed tags differed in sign extension on bytes
above `7F`. In the generated PE32+ image, `@o` produced `140001000h` at file
offset `200h`, and `@O` produced `200h`.

#### Last result

`$` in an expression is the last successful result. Licensed HIEW 8.63 at
80×25, on a generated 1,024-byte file, gave 0 for `$` before any calculation.
After `5*4` it gave `24h` for `$+10` and `190h` for `$*$`. `1/0` showed an error
and kept the previous result for the next `$`. `2$` and `$$` showed
`Error: Syntax error` with the mark below the second character.

Goto and Base also take the key. The result was `14h`.

| Field | Typed | Entry after `$` |
| --- | --- | --- |
| Goto | `$`, `10$`, `5%$` or `$$` | `0000000000000014h` |
| Goto | `+$` or `+5$` | `+0000000000000014h` |
| Goto | `-5$` | `-0000000000000014h` |
| Goto | `.$` | `.0000000000000014h` |
| Goto | `$` as the first key over the previous entry `+5` | `0000000000000014h` |
| Goto | Home, then `$`, over the previous entry `-5` | `-0000000000000014h` |
| Goto | `$` after the result −1 | `FFFFFFFFFFFFFFFFh` |
| Base | `$` | `00000014h` |
| Base | `+$` | `+00000014h` |

The caret stands after the entry, and Enter goes there: from `20h`, `-5$` led
to `Ch`. Hex, Code and Text, a marked block, and overwrite and insert mode made
no difference. The Hex field of Search ignores the key. The ASCII field and the
assembler line type it.

[Paired Windows observations](../evidence/hiew-8.63-windows-calculator.json)

The [candidate expression contract](../calculator.md) records the implemented
operator precedence and edge cases with an independent known-answer corpus.
Ctrl+E checked arithmetic, its `[checked i64]` result label, and per-read
`:le` / `:be` qualifiers are explicit hiewbie additions. They do not alter bare
tags or Enter's wrapping behavior. These candidate tests extend regression
coverage; they do not extend the original-side observation record above.

### Text is a line-oriented view, with encoding and layout settings

The original Text help describes line wrapping, selectable line endings,
tab expansion and translation tables (`hiew8.hlp`, `[Text]`, lines 211–226 and
`hiew8.ini`, lines 19–44). Generated Windows fixtures confirmed CP437 control
glyphs, eight-column tabs, screen-width wrapping, and the 512-cell limit when
horizontal scrolling is enabled. The Text viewport starts at the byte offset
shown in the title. Up and Down move that offset by a displayed row. Left and
Right scroll horizontally and keep the offset fixed. F2 toggles wrapping and
F6 opens the line-feed selector.

In an 80×25 Windows console, a generated 90-line CR/LF file confirmed that
Ctrl+Left and Ctrl+Right shift 20 columns with wrapping off. The last
horizontal position was 433, leaving 79 of the 512 columns visible. With
wrapping on, Ctrl+Left advances the starting byte and Ctrl+Right moves back
one byte. Ctrl+Page Up and Ctrl+Page Down move by one displayed row in both
layouts. Starting at byte 2 in the first wrapped line, the forward and backward
chords moved to offset `51h` and back to 2.

A paired Windows replay mixed CR/LF, LF, and CR in three generated files,
starting with a different delimiter in each. The first delimiter determined
the active line-feed rule. The editors matched displayed offsets and all Text
body rows in 30 frames spanning startup, Up, Down, paging, and Goto. All files
retained their original bytes and modification times.
A [second paired replay](../evidence/hiew-8.63-windows-mixed-text-delimiters.json)
exercised all six delimiter orders with tabs and variable line lengths at
80×25 and 100×35. F6 showed the first delimiter selected in every file. Across
84 paired frames, both editors produced the same top byte offset, first three
body rows, and complete scrollbar through navigation with wrap off and on.
Both editors retained the original bytes and modification times.

Ordinary Page Down at 80×25 advanced 23 displayed rows only when the
destination still existed. In the 24-line fixture, it moved from offset
zero to the start of line 24 and then stayed there. Ctrl+End showed the last
page starting at line 2. Page Up from line 24 returned to zero. In the
90-line fixture with wrapping on, Ctrl+End counted back 23 rows from EOF
and placed the origin one byte into a physical line at 3393h. Up then moved
to the start of that line at 3392h. An empty file started with wrapping on,
and all the observed paging keys kept the offset at zero.

A separate paging replay compared 55 frames per build across the three
platforms described below. The 80×25 cases used empty, 24-line, and
90-line files. The 100×35 case used 90 CR/LF lines with variable lengths.
The replays matched Text body cells, body colors, and displayed offsets
through single-row movements, ordinary paging, wrapping changes, and
Ctrl+Home/End. That comparison did not include the scrollbar or modifier
function-key labels.

In a registered Windows mode-switch replay, a single-line text fixture
opened at file offset `180h` in Hex or Decode. Switching to Text aligned
its first row and title at zero. Leaving Text without moving recovered the
exact `180h` byte. On a longer CR/LF fixture at `241h`, Text began at the
physical line at `17Ch`, and returning to Hex restored `241h` with its earlier
viewport. With wrapping on, the maximum backward scan distance was 79 bytes
at 80 columns and 99 bytes at 100 columns. With wrapping off, the start of an
unbroken line was recovered from byte 512. Byte 513 stayed as the starting
position. Down and horizontal scrolling cleared the return position. A new
F7 search started at the visible Text position and the subsequent mode
switch kept the hit.

A paired Windows console replay matched the displayed position, Text body,
and first binary row address in 24 transitions across nine generated cases.
These included a numeric Text startup, a PE32+ entry point, wrapping at both
widths, and movement and search before returning to Hex. Both editors
preserved the fixture bytes and modification times.

The follow-up Text replay included the scrollbar, adding short uniform
files and a narrow replay of the variable-length file. It compared 137
frames across 13 generated scenarios at 80×25 and 100×35. Per platform,
Hiewbie matched the body glyphs and offsets in all 137 frames and matched
the exact scrollbar glyphs in 134. In the original 55-frame subset, the
Windows result improved from 22 to 54 matching scrollbars. The remaining
three differences are one filled cell each in the wrapped variable-length
file, at offset 0 in 80 columns and at offset 8Dh in 100 columns.

The same 13 scenarios now match the saved Windows HIEW scrollbar glyphs,
body glyphs, and offsets in all 137 frames on each hiewbie build. The follow-up
used an x64 MSVC build in the Windows Server Core console, an ARM64 macOS PTY,
and an x64 Linux PTY. Those builds used the exact byte ratio through the
last row's content when a physical line wrapped inside the viewport, and
whole-byte steps for unwrapped rows, including short lines with wrapping
enabled. Windows x64 also runs cell regressions at both terminal sizes.

The paired replay used HIEW 8.63 and hiewbie's `x86_64-pc-windows-gnu`
build in an 80×25 Windows Server Core console. The same hiewbie source was
built for `aarch64-apple-darwin` and `x86_64-unknown-linux-gnu` and replayed
in 80×25 PTYs with `TERM=xterm-256color`. The Windows probe read Unicode
cells and console color attributes. The PTY probe decoded the corresponding
ANSI palette roles. The fixtures were a 560-row byte file and 90 ASCII lines
ending in CR/LF. Each byte row starts with its little-endian 16-bit index
followed by 14 successive byte values starting at the low byte of the index.
Each text line uses `row-NNN-00 01 … 47 end-NNN`, where NNN runs from 000
through 089. The first line starts with wrapping off.

After selecting the same view at offset zero, the Hex sequence was
Ctrl+Right, Ctrl+Page Down, Ctrl+Page Up, Ctrl+Left twice, Ctrl+Page Down
twice, and Ctrl+Page Up twice. The Text sequence was Ctrl+Right twice,
Ctrl+Left twice, Ctrl+Page Down, Ctrl+Page Up, F2, Ctrl+Left twice,
Ctrl+Page Down, Ctrl+Page Up twice, and Ctrl+Page Down. Across all three
builds, the displayed offsets, Text column numbers, body cells, and body
colors matched in 10 Hex frames and 14 Text frames, including the initial
frames. The comparison excludes the scrollbar and function-key bar. The
Hex scrollbar glyphs also matched. The Text scrollbar and the function-key
bar after synthetic Ctrl input differed. These console captures leave font
and physical modifier-state rendering unverified.

Hiewbie keeps the paired CP437 behavior, detects UTF-8 Text from a bounded
4 KiB prefix, and identifies UTF-16LE/BE by its BOM. These paths preserve raw
offsets for Goto, Search, and view changes. The packaged HIEW configuration
lists the available delimiters. The paired files above establish which
delimiter wins when CR/LF, CR and LF all occur near the start. Recognition
after a long first line is hiewbie behavior.

The [later comparison](../compatibility-status.md#native-text-and-hex-follow-up-213)
covers 212 long-line frames, 76 PercentBar transitions and the backward
tab cases described below. The five-column rule applies to backward
movement. Rendering uses tab stops. The comparisons leave classification
and scrollbar behavior outside the measured inputs unverified.

#### Supplemental public demo replay

The [public Hiew32 demo](https://www.hiew.ru/) from the April 2025 archive was
replayed separately in a Windows Server Core console. A generated CR/LF file
with varied line lengths exercised 80×25 and 100×35 Text views. Wrapped
Ctrl+Left and Ctrl+Right set the exact starting byte, including both halves
of CR/LF. Up moved to the following row, including from LF with wrapping
disabled. Ctrl+Page Up did the same in the wrapped replay. Page Up spent its
first step completing CR/LF before moving back the remaining rows. Up from
the final LF exposed an empty row at EOF. Native regression tests cover
these positions, literal LF mode, and both UTF-16 byte orders. The macOS
PTY replay matches all 169 offsets and horizontal positions from six demo
scenarios.

A [registered 8.63 replay](../evidence/hiew-8.63-windows-text-delimiters.json)
isolates the CR and LF positions in a generated two-line file. At 80×25 and
100×35, both editors show the same viewport offset and first row at all 23
checkpoints per size. Up consumes the remaining delimiter from either byte,
including from LF with wrapping disabled. Ctrl+Page Up from LF arrives at the
next physical line. Page Up moves past that boundary and returns to the first
line on this fixture. At the final LF, Up shows an empty row at EOF, and a
second Up returns to the second line. Both editors preserve the original bytes
and modification time. The larger demo corpus remains separate evidence.

The demo's Text F5 moves the viewport to show context around the requested
byte. For example, requesting `5000h` produced top offsets `45B6h` with wrapping
disabled and `4CF0h` with wrapping enabled at 80×25 on the varied-line fixture.
These measurements separate row movement from the demo's Goto placement.

A separate 120-line fixture with 40-byte CR/LF rows confirmed the context
on both sides of the target at 80×25 and 100×35. F5 at `500h` placed the top
at `348h` and `280h`, respectively. Switching to Hex used that top offset.
Backspace after a later Goto recovered the preceding context. With wrapping
disabled, the demo split long lines at 296 bytes. The 8.63 observation
recorded a 512-cell unwrapped limit.

Registered 8.63 placed both `500h` and `518h` at the viewport origin `348h`
on the same 40-byte line fixture at 80×25. Switching to Hex used `348h` and
Backspace restored the pre-Goto Text view. At 100×35 with wrapped lines of
varying lengths and tabs, the same reference placed `500h` at `57h` and
`6DAh` at `172h`. Hiewbie computes context from bounded Text reads. In
separate backward row movement replays,
registered HIEW counted five columns per tab. Moving back from the next
physical line in a 240-byte row with zero to three tabs advanced the previous
row start by four bytes per tab at both 80 and 100 columns. Changing the
length of the suffix after the last tab from 32 to 42 bytes preserved that
four-byte adjustment. Hiewbie applies the five-column rule to single-byte
rows and ASCII portions of UTF-8. Rendering still expands tabs to the next
tab stop. Ctrl+Page Up from `1CDh` returns to `16Eh`. In a fixture with two
tabs of varying positions, Up from `2C1h` reaches `260h`. Goto at `8D7h`
places the view at `2CCh`. Goto one byte later at `8D8h` starts at `32Fh`.
Up from `32Fh` returns to `2CCh`, where a tab at the reverse row boundary
includes the preceding byte. Both fixtures retained the source bytes and
modification time.

The [native PTY replay](../../scripts/pty_smoke.py) separately checks Up from
offset `3000h` inside a generated long line. The preceding CRLF lies outside
the backward read window. At 80×25 and after resize to 100×35, the replay
checks the exact raw offset, both leading display rows, the complete
PercentBar track, and unchanged source bytes and timestamp with wrap on
and off. A [paired replay on the same long line](../evidence/native-text-hex-current-qualification.json)
started both Windows editors at `3000h`. After Up, both selected `2E04h`
without wrapping, `2FB5h` at 80 columns with wrapping, and `2FA1h` at
100 columns with wrapping. The first two visible rows matched throughout.
The PercentBar fill differed by one cell in selected layouts. The evidence
records each track count and the unchanged source bytes and timestamp.

The follow-up paired replay covers five console sizes and five generated
input variants. The final candidate matched the title offset, first two
content rows, and complete PercentBar track in all 212 frames. A separate
reference sweep captured adjacent offsets at 55 long-line fill transitions
with wrapping on and off, and adjacent CR/LF row origins at 21 additional
transitions. In those 76 comparisons the whole file percentage is measured
through the end of the displayed rows plus 15 bytes. The evidence records the
fill counts, fixtures, and console geometry for each measurement.

For generated single-byte CR/LF files, a model matched all 119 demo Goto
origins at these two sizes. It first completes CR/LF when the requested byte
is on the delimiter, then steps backward by half the visible body height,
rounded down. It adds one step when the target lies strictly inside the first
display row of a physical line. The model uses the demo's display widths and
its observed backward row boundaries.
[Paired Windows observations](../evidence/hiew-8.63-windows-text.json)

HIEW started with wrapping off on a generated Windows-1251 file with either
`.txt` or `.bin` as its extension. It chose the same default for the generated
one-line variant without CR or LF. In a printable legacy file with mixed
delimiters, it expanded tabs by default. On a generated Windows-1251 sample,
a NUL at byte offset 1023 enabled wrapping at startup, and a NUL at offset
1024 kept it off. The generated PE fixture opened with wrapping on in Text.
Selecting the Windows-1251 translation table kept the current wrapping state.
Hiewbie uses the first 1 KiB for its printable single-byte layout heuristic and
retains its separate UTF-8 detection window. In a 100x35 replay on Windows
x64, macOS ARM64, and Linux x64, all 33 Text body rows matched the Windows
reference after selecting Windows-1251, scrolling one row, and toggling
wrapping with F2. The Windows build also matched the reference wrapping
choices at offsets 1023 and 1024.

The supplied profile selects Text initially and overrides the default decoding
width to 16 bits. These are settings of this distribution, not proof of built-in
defaults. The 8.63 release notes describe one- and two-byte UTF-8 sequences.
Hiewbie supports all valid UTF-8 lengths and UTF-16 surrogate pairs in Text.
The [registered Search replay](#registered-windows-search-replay) records
Unicode OEM alignment. Character edits in hiewbie use the selected encoding.

A [paired Windows replay](../evidence/hiew-8.63-windows-malformed-text-edit.json)
used malformed UTF-8 and UTF-16LE fixtures with combining and wide characters.
The text following the malformed bytes was found at `13h` and `1Eh`,
respectively, in both editors. Both saved the same single-digit repair in Hex
and preserved the original bytes and modification time after discard. In the
UTF-16LE fixture, HIEW displayed `4h` for Goto `5h` while editing the right
physical byte. Hiewbie displays the selected physical offset `5h`.

HIEW remained in Text view on both F3 and Ctrl+E. Hiewbie's Ctrl+E opens the
character editor, which refuses to replace malformed bytes as a character.
Tab enters the raw byte grid, Right selects the low digit at the same offset,
and the next input stages only that digit. Windows cell captures verify the
caret and unchanged file during staging. The native PTY also verifies exact
save and discard through the Text raw grid and the repaired glyph afterward.
Hiewbie keeps malformed source bytes individually visible and preserves valid
UTF-8 combining and wide characters. The measured HIEW screens use placeholder
glyphs in those cases.

### Text column ruler

The same session held Ctrl and Alt in every view at 80×25 and 100×35. In Text the
title row becomes a black on gray ruler, together with the license panel. It
starts with the first visible column and `<`, ends with `>` and the last one, has
`+` at every fifth column, and right-aligns each multiple of ten at its column.
A label that would touch the text at either end is left out whole. Wrapped text
starts at 1. `Bar=Right` starts the ruler at the first cell and leaves the last
one to the bar, and `Bar=Percent` uses the full row. The ruler also appears while
Files, Search, Goto or the table chooser is open. Shift+Ctrl+Alt shows the same
ruler and panel as Ctrl+Alt. Hex, Decode and Hex edit keep their title row.

With wrapping off, End scrolls until column 512, the last one that Text shows,
is at the right edge: the first column is 433 at 80 columns and 413 at 100. Home
returns to the first column.

hiewbie draws the ruler since
[#1181](https://github.com/stokaro/hiewbie/issues/1181).

### What F9 does to the file

On December 26, 2026, a registered session changed the first byte of three files with
F3, `90`, F9 in Hex: 512 bytes at 80×25 and at 100×35, and 40 MiB at 80×25. Each file
had a second hard link. After F9 the path had the same NTFS file ID and creation time,
the second link had the new byte too, and the folder had no other file. So HIEW writes
into the file at any size.

F3 on a copy of `PING.EXE` that was running did not start an edit, at both sizes. A red
window with the title `Hiew` said `Sharing violation` and asked `(R)etry or (A)bort ?`
in its lower border, over a blank function bar. The file kept its bytes. The same
session saved the byte when the program was not running. Windows returned error 32 for
write access to the running program and gave read access.

hiewbie differs in both points: see [H05-05](../ux-deviations.md#h05-05) and
[H05-06](../ux-deviations.md#h05-06).

### Letters for HEM modules

The licensed Windows copy read a generated `hemkeys.ini` on 2027-01-01
([#1793](https://github.com/stokaro/hiewbie/issues/1793)). The author's
[tip](https://eugenys.blogspot.com/2012/10/hem.html) describes the file.

- The file is read from the HEM folder. Beside the program it has no effect.
- The first line is a header such as `[HemKeys 7.45]`. Without it, F11 shows
  `HemKeys.ini (line 1): Invalid header` and then the list without letters.
- `V: GOT` gives the letter V to `GOTO.HEM`. The list shows `•V Goto`, and F11 with V or v runs the
  module. Empty lines and lines that begin with `;` are skipped.
- A letter that is used twice, and a second letter for one module, show
  `HemKeys.ini (line 4): Key collision`. A key closes the window, and the line above wins.
- A line for a file that does not exist was not tested.

### Masks on the command line

The licensed Windows copy was started in a generated folder with masks on 2027-01-01
([#1794](https://github.com/stokaro/hiewbie/issues/1794)). Ctrl+F9 then showed its list. The
author's [tip](https://eugenys.blogspot.com/2011/10/blog-post_22.html) has the example
`hiew32 /s *.exe *.dll`.

- `*.bin` opens the first match, and all matches are in the list, before the names behind
  the mask. The files of a folder come in the order of their names.
- `/s *.bin` adds the files of all subfolders behind those of the folder, as `sub\d.bin`. `/S` is
  the same. The switch counts only for the masks behind it.
- `*.*` also takes names without a dot, names that begin with a dot, and hidden files.
- Only `*` and `?` in the last part of a path are a mask. `s*\d.bin` stays in the list as
  a name.
- A mask without a file is left out without a message when another file opens.

### File listing

In a view, F9 opens the current working directory. If the opened file is in
that directory, the browser highlights its filename. Enter on a directory
shows its contents, and Enter on `..` returns to the parent and highlights
the child. Esc restores the previous view. Reopening F9 restores the
browser's directory and selection. In the observed run, opening a different
regular file started Text at offset zero.

The panel uses an inset cyan double border, a centered directory path,
and a white-on-black highlight. It sizes the name column to the longest
entry with a 12-cell minimum. The other columns show DOS attributes,
size, date, and time. Filename masks appear at the bottom border. F2
shows hidden entries. F8 reverses an active sort. F10 opens a shaded field
with a native caret and filters files while leaving directories visible.

On 2026-12-20, eleven Windows ConPTY runs on generated file and directory
names measured the name limit in registered HIEW 8.63. At widths of 80,
100, 132, 160 and 200 cells, the longest visible prefixes had 32, 52, 84,
112 and 152 cells. The frame left four columns on each side. At 80×25
and 100×35, exact fits kept the `│` separator. A name one character longer
kept the entire prefix and replaced the separator with `►` in the row's
colors. A 41-character name fit at 100×35 in an 81-cell frame starting at
column 9 (zero-based). The [Files regression](../../crates/hiewbie/src/terminal/file_picker/tests.rs)
checks both kinds of row, selection and opening by the full name. Unix
keeps six more cells for the POSIX mode than Windows needs for attributes.

Registered HIEW and hiewbie produced the same ordered file rows for 12
masks on a generated directory. `*.*` excluded extensionless names, `*.`
matched none of the ordinary fixture names, and `a?.txt` matched `ab.txt`
without matching `a.txt`. A question mark also matched a dot inside a
filename. Comma, semicolon, and space did not separate patterns. A
case-insensitive extension wildcard included the uppercase fixture.
The files checked before and after the replay retained their bytes and
modification times.

A [paired Windows Files replay](../evidence/hiew-8.63-windows-filename-masks.json)
matched the visible filenames and kept the directory visible for all ten
mask cases in licensed HIEW and hiewbie. `mask-{ab}.txt`
matched `mask-a.txt` and `mask-b.txt`. A range matched both endpoints.
`mask-{!ab}.txt` included `mask-0.txt`, `mask-c.txt`, and `mask-d.txt`.
A leading `!` inverted the match for the complete mask. An empty set,
an unclosed set, and a descending range returned no matches. With a
leading exclusion, an unclosed set left files visible.

An additional registered replay at 100×35 used five directories and
mixed-case files with controlled sizes and times. Sorted lists kept
directories before files. Case-insensitive name sorting ordered `abc`
before `a_`. The extension sort used the final dot, including the leading
dot in `.ignore`. It also sorted directory extensions. Time started newest
first and size started smallest first. F8 reversed the active sort and
that direction carried over when switching the sort key with F3–F6.
F7 restored filesystem order. F8 kept that order and reversed the direction
used by the next sorted view. The paired replay matched the primary ordering
in all 33 list frames. The full row order matched in 22 frames. The other
frames differed only among equal sort keys. Hiewbie breaks ties by name.

On the same Windows console, HIEW displayed `İ-x.txt` as `I-x.txt` and
`中-x.txt` as `?-x.txt`. Its mask `I*-x.txt` matched the former and
`IX-x.txt`. Hiewbie displays the Unicode names and applies the mask to
that spelling. `?-x.txt` matched both one-character names in both editors,
and `??-x.txt` matched only `IX-x.txt`. The native regression verifies
that selecting the dotted-I filename passes its original path to the
file opener and leaves bytes and modification time intact.
Hiewbie displays a hexadecimal escape for each undecodable Unix filename
byte or unpaired Windows UTF-16 unit. The displayed label never supplies
the path used to open a selected row.

The [historical paired timestamp replay](../evidence/hiew-8.63-windows-files-lifecycle.json)
used controlled NTFS modification times. In the first Windows test zone,
HIEW displayed the standard offset in winter and subtracted the daylight
advance from it in summer. The earlier hiewbie candidate followed that
pattern. HIEW also showed different times for identical NTFS timestamps
near daylight transitions in two directory fixtures. Both editors retained
the source timestamps.

Windows hiewbie uses the host's local offset at the rounded instant.
The DOS field still displays two-second units. An odd second rounds up,
including minute, date, and daylight-saving transitions.
The [Windows system-clock replay](../evidence/windows-files-local-timestamps.json)
matches all 72 Files timestamps at 80×25 and 100×35 in UTC, Central Europe,
US Eastern, and Lord Howe. The merged baseline matched 17 of 36 at 80×25.
Each run preserved the generated bytes and modification times.

The registered function-key sweep on 2026-12-18 held each modifier in Files
at 80×25 and 100×35. The Ctrl layer reads `Store`, `recal0`, `Store`,
`recal1`, `Store`, `recal2`, `Store`, `recal3`, `StaOn` and `Home` on F1 to
F10. A recall label stays gray until its slot is stored. The Alt layer reads
`Drive`, `Drive`, `Device`, `ReRead`, a blank F5, `SizeKb`, and blank F7 to
F10. Shift shows an empty bar, and F11 and F12 are blank at 100 columns.
Store showed no visible change. A recall opened the stored directory at its
first row rather than the stored selection. Ctrl+F10 opened the working
directory at start-up at its first row, not the directory of the program or
of the open file. The slots and the Sta setting survived Esc and F9.
Ctrl+F9 changed the label to `StaOff`. While it was on, a file opened from
Files or with Ctrl+F12 kept the mode, offset and top row of the file it
replaced. A 256-byte file opened at a kept offset of 200h started at offset 0
in the kept mode. With it off, the new file started in Text at offset 0.
History restored each file's own place in both settings.
Alt+F6 switched the size column to units and back, with the label unchanged:
1 byte showed `0,000 K`, 1023 bytes `0,999 K`, 1535 bytes `1,499 K`,
1048575 bytes `1023,999 K`, 1048576 bytes `1,000 M` and 5000000000 bytes
`4,656 G`. In bytes, the column showed `4294967295` and switched to `4,000 G`
at 4294967296 bytes. A caption too long for the 50-cell interior
showed the last 48 characters of the directory name.

[Paired Windows observations](../evidence/hiew-8.63-windows-files.json)

Hiewbie's explicit Open Device workflow adds a native capability review
before adopting a device. The device path and review have their own Help,
and the Write row uses the same validation as F3. The generated-device-path
regression exercises the ordinary-key route and restores the caret without
opening a device. See [#375](https://github.com/stokaro/hiewbie/issues/375)
and the [native device command guide](../commands.md#native-devices).

### History and command-line files

In the recorded Windows runtime, Ctrl+Backspace opens a wide table with mode,
file offset, and path. F9 in Files leads to the same table. F9 in History goes
back to Files. Either dialog closes to the document with Esc. F2 toggles
full paths. F5 places a bullet before the mode, and Tab then cycles the
marked entries. Without marks, Tab walks all visited files and wraps
without reordering the list. Choosing a visited file restores its view and
position. F8 removes the highlighted inactive row and leaves the file intact.
The registered replay confirmed that Ctrl+F5 marks both visited files,
Alt+F5 removes those marks, and Ctrl+F8 then keeps only the active visit.
The 2026-12-18 sweep showed `MrkAll` on Ctrl+F5 and `DelAll` on Ctrl+F8, with
`DelAll` gray for a single entry, and `UnMark` on Alt+F5, available without
marks. History opened by Ctrl+Backspace with Ctrl still held showed the Ctrl
layer. Ctrl+F5 also marked the current file. Ctrl+F8 asked nothing, removed
every other entry regardless of marks and kept the current file's mark.

Ctrl+Enter in the registered Windows replay opened a 70×5 gray alternate-path
field, with the selected visit prefilled, its directory in the lower border,
and Escape returning to History. The physical Enter key carried LF with Ctrl
held. A plain Enter record with CR opened the selected file at its stored
offset. Windows VT converts the LF press to Ctrl+J. Hiewbie accepts it as
Ctrl+Enter in History and also accepts the directly reported chord. Hiewbie
labels its F4 fallback AltPth. History Help runs the same action with Space
on that row.
Pressing F1 in an edited alternate-path field on licensed HIEW 8.63 left
its cells and caret unchanged at 80×25. Hiewbie adds field Help on F1
and Ctrl+G. Returning from Help restores the same draft and caret.

Ctrl+F9 presents a separate compact menu of the names as passed on the
command line. Its footer counts the arguments. Ctrl+F11 and Ctrl+F12
traverse those arguments with wraparound. Esc keeps the current document
and the last highlighted argument becomes the starting point for traversal.
These modified keys were confirmed with Windows console key events.

The [paired argument-list replay](../evidence/hiew-8.63-windows-argument-list.json)
uses three generated files at 80×25 and 100×35. Both editors leave the list
cells unchanged on F1 and leave its Help slot unlabeled. Enter opens the
highlighted second argument. Reopening the list, moving to the third, and
pressing Esc keeps the second file open. Ctrl+F12 then wraps from the retained
third highlight to the first argument. All three files keep their original
bytes and modification times. The macOS PTY also checks that the next command
uses the canceled highlight.

[Paired Windows History observations](../evidence/hiew-8.63-windows-history.json)

### x86 Decode viewport

At 80x25 and 100x30, Code starts on the first row below the title. A scrollbar
occupies column zero. Raw Code shows the address, contiguous opcodes, a target
label column, the mnemonic, and operands. PE32+ moves the opcode and mnemonic
columns nine cells to the right for its full virtual addresses. The selected
file byte has its own two-cell highlight. Adjacent single-byte NOPs share an
opcode row. On the ordinary raw fixtures HIEW chose x86-32 and Ctrl+F1 cycled the
x86 profiles. Page Down advanced by the visible rows, including grouped NOPs.

[Paired Windows observations](../evidence/hiew-8.63-windows-decode.json)

A generated PE32 image at 100×35 showed mapped branch targets with a dot and
nine digits, the same nine digits as a raw target: `jmps .000401030` and
`call .000401034`, with the mnemonic padded to 12 cells. A PE32+ target keeps
its two eight-digit halves, `.00000001`40000031`. Hiewbie printed eight
digits after the dot until
`pe32_decode_writes_mapped_branch_targets_with_nine_digits_like_hiew`.

In registered HIEW 8.63 on Windows x64, generated raw x86-32 rows at 80×25
and 100×35 showed a default 15-byte opcode column. Ctrl+Left removed one
byte of space and Ctrl+Right added one. The width wrapped between zero and
15 bytes. A six-byte LEA retained its mnemonic and operands as its displayed
bytes were clipped, and a following two-byte branch kept its file offset.
At a one-byte view width, F3 opened the full byte column for editing, both
modified arrows left it full, and Escape restored the one-byte view. The
fixture bytes and modification time stayed unchanged in the view replay.
Hiewbie's [native regression](../../crates/hiewbie/src/terminal/tests.rs) and
[Windows console replay](../../scripts/windows_prompt_smoke.ps1) check the same
width transitions. The native regression also checks branch-label placement
and the edit caret on a byte hidden in view.

A follow-up compared registered HIEW 8.63 and candidate `96f0a387` in a
Windows Server Core 2022 x64 console. The generated bytes were
`8D80785634127401CCC3`. At 80×25 and 100×35, the first instruction's row
text matched across all seven captured states, excluding the scrollbar.
Ctrl+Right twice took the column from 15 bytes to zero and then one. F3
restored the full column, Escape returned to one byte, and Ctrl+Left
returned to zero. `lea` began at zero-based columns 43, 13, 15, 43, 15,
13, and 13 as the final frame settled. Hiewbie also kept the selected
opcode byte and visible edit caret when resizing to 23×5 on macOS ARM64.
The compact layout is a hiewbie extension. A separate Windows candidate
run selected the AArch64 member of `fat_objects(true, true)` from the
Mach-O fixture generator. The title and first row moved from physical
offset `1FFCh` to `2000h`, where the row showed the stored bytes
`CFFAEDFE`. This member selection is qualified on hiewbie.
[Native regression and PTY replay](../development-workflow.md#native-terminal-regression-checks)

A registered raw x86-32 replay checked Decode near EOF with 1,800 NOP bytes,
1,800 bytes of repeated `CD 21`, and a 1,799-byte mixture of one-, two-, and
three-byte instructions. At 80×25, `/Oc=END` put the NOP file's last byte
`707h` on the last row, with the first row at `5BDh` and 15 NOP bytes on each
preceding row. Ctrl+End produced the same start. At 100×35 the first row was
`527h`. In the same file, F5 Goto and Ctrl+F7 Other put `707h` halfway down
at 80×25, with the first row at `662h`. Other at 100×35 began at `617h`.
The two-byte and mixed fixtures started at `6DCh` and `6E1h` with `/Oc=END`.
Page Down retained those origins and selected the first byte of the final
instruction at `706h` and `705h`, respectively. On a short file of 16 two-byte
instructions, Page Down retained origin zero and selected `1Eh`. An ordinary
Page Down with more rows beyond the viewport opened the next page.
Goto to `6BFh` and `6C0h` in the mixed file retained the exact byte and placed
the first row at `6ACh` and `6ADh`. Search to `2BCh` in a NOP run interrupted by
`41` began at `217h`, then Other found byte `2BDh` and began at `227h`.
Bytes and modification time stayed unchanged in both programs. The final paired
Windows run matched the cursor and first row in all 22 scenarios, and the
address and opcode rows in 102 of 109 frames. The remaining frames differed
under the Search dialog and at a truncated instruction.

A [follow-up paired capture](../evidence/hiew-8.63-windows-screen-differences.json)
measured both at 80×25 and 100×35. HIEW decodes an instruction cut off by
the end of the file as if zero bytes followed it and keeps only the stored
bytes in the row. After 64 NOPs, `21 90` reads `and [bx][si][0],dx` in
x86-16 and `and [eax][0],edx` in x86-32, and `21 90 90` reads
`and [bx][si][00090],dx` and `and [eax][000000090],edx`. A final `CD` reads
`int 0`, `0F` reads `sldt [bx][si]` or `sldt [eax]`, `66` reads
`add [bx][si],al` or `add [eax],al`, and x86-32 `E8 01 00` reads
`call 000000046 --X`. A final `83 C0` reads `add ax,0` or `add eax,0`, so a
cut-off immediate takes no value from the stored bytes. Ctrl+End selects
the last byte inside that row, and
Up moves to the row before it. Under the Search dialog, all rows outside
the dialog matched except the shadow and the scrollbar. HIEW keeps the
document glyphs under the two-field Search shadow in 03h. Its Decode
scrollbar is the Hex percent bar: on 1,800 NOPs it filled 2 cells at offset
zero at 80×25 and 7 at 100×35, 9 and 16 after the search moved the first
row to `217h` and `1CCh`, and the whole track at the end. Hiewbie had
cleared the shadow and drawn a moving thumb. It now matches these cells; see
`code_scrollbar_fills_from_the_top_like_hex` and
`search_dims_the_document_under_its_shadow_and_grays_inactive_captions`. The cut
instruction is one row with `#TRUNC` instead
([DEC-33](../ux-deviations.md#dec-33)).

A paired Windows replay switched from Hex into Decode at eight positions on
two generated files. If the selected byte fit in Decode's first page from
zero, HIEW retained that page even when the selection was inside an
instruction. Otherwise it decoded from the exact selected byte. At `31h` in
repeated two-byte instructions, the first row was `31h` at 80×25 and zero at
100×35. Hiewbie matched every row's address and opcode bytes and the title
offset in these eight frames. Both editors preserved the files and their
modification times.

On a generated PE32+ image, mapped memory and MOV literal operands had
numbered arrows. Their shortcuts opened Hex at the data byte. A near
indirect jump showed the slot address and followed the file-backed pointer
to Code. A direct jump and data operand to the same address had separate
labels. Zero and Backspace returned from the data view to Decode.

[Paired Windows operand observations](../evidence/hiew-8.63-windows-x86-operands.json)

On a linked PE32+ fixture with one named and one ordinal import, registered
HIEW 8.63 substituted the function name and a DLL stem plus ordinal in mapped
Decode. It also named a memory load from the named slot. Alt+F11 switched the
view to numeric memory operands. Edits and navigation to a runtime-resolved
DLL destination are separate from symbol presentation. Alt+F5 is a separate
ordinal-name display command for New Executable images.

In registered HIEW 8.63 at 120×30, a generated NE file had a 16-bit far call
whose non-additive fixup referred to GDI ordinal 7. Decode initially displayed
`callf GDI.7`. With a generated `hiew7.ord` in the working directory,
four successive Alt+F5 presses alternated between its supplied name and
`GDI.7`. The source bytes and modification time stayed unchanged. Hiewbie
uses the same toggle for checked immediate far operands. No runtime address
is inferred from the ordinal name.

On generated raw x86 files at 100×25, HIEW 8.63 placed the followed branch
destination on the first Decode row, including when it was already visible.
This held for forward branches in x86-16 and x86-64, a backward branch in
x86-32, and a short jump exposed by pressing `/` inside a MOV immediate.
The same behavior applied to a direct jump and a checked indirect jump in
a generated PE32+ image. Pressing `0` restored the previous selected byte
and first row, including when the two differed.

In the 16-bit view, the sampled register-only C4, C5, and 62 forms displayed
`#UD(mod)`. The displayed row consumed the opcode and any legacy prefixes.
The original resumed at the ModR/M byte. An aligned F6 scan found a branch
that began in the resulting decode stream.

[16-bit Windows observations](../evidence/hiew-8.63-windows-x86-16.json)

In 32- and 64-bit Decode, the sampled 128-bit VPXOR, VPADDD, and VPSHUFB
forms decoded with operands. Their 256-bit forms showed `#UD(vex.L)` and
stopped at the opcode. On a generated file, the next byte became a short
jump opcode and F6 found the jump at file offset 3 in both modes.

[32/64-bit Windows observations](../evidence/hiew-8.63-windows-x86-32-64.json)

A paired replay on 2026-12-10 ran generated raw files in registered HIEW
8.63 and hiewbie at 80×25, in x86-16, x86-32, and x86-64: 60 boundary files
and every distinct row of the x86-16 and x86-32/64 corpora at its slot offset.
It found eight differences in Decode rows. A direct branch whose destination
was outside the file showed `X` and had no jump key. HIEW computed that
destination in 32 bits: `77 90` at offset 2 in x86-16 showed `0FFFFFF94`, and
x86-64 dropped the high half. A near 16-bit branch wrapped at 64 KiB. `CB`
and `CA` were `retf`, also after 66 or REX.W, and `F1` was `#ICE1`. Every
`retn`, `retf`, `iret`, and `iretd` row ended with the ` ; -^-^` separator,
with only the mnemonic in the instruction color. In x86-32 and x86-64, an
undecodable VEX prefix and its opcode formed one row: `#UD(64)` or `#UD(32)`
for C4 with an opcode map outside 1 to 3, otherwise `#UD`, over four bytes for
C4 and three for C5. Outside long mode this applied only before a
register-form ModR/M byte. A stated memory size used the short prefix in any
operand and bitness, as in `movzx eax,b,[eax]`, and `bound` stated none. Far
indirect branches were `callf` and `jmpf`. The `enter` comment showed the
frame size at its two-byte width when it was at least 20h, as `' A'` for 41h,
and otherwise the nesting level. With candidate `c08176d2`, row text and cell
colors matched in 501 of 504 Decode frames. The candidate decodes `C5 F8 90`
as `kmovw`, an AVX-512 instruction HIEW does not know, and shows `[eax]` where
HIEW shows `[r8d]` for `C4 C1 7D 58` in x86-32; the owner kept both as
improvements that follow the Intel SDM ([X86-SDM-1](../ux-deviations.md#x86-sdm-1),
[X86-SDM-2](../ux-deviations.md#x86-sdm-2)). In this container HIEW opened
the files in x86-16. The candidate used its hiew-8.63 profile, which does the
same; the classic profile opens raw files in x86-32.

[Windows raw-row observations](../evidence/hiew-8.63-windows-x86-raw-rows.json)

The three x86 views consumed ModR/M before showing `#UD` for the
sampled reserved POP, immediate MOV, INC/DEC, FF-group, and immediate
bit-test selectors. A leading active LOCK stopped at the opcode.
The later REP prefix took precedence in the mixed samples. Bytes of
any displacement or immediate remained available in the next row.
[Windows ModR/M group corpus](../../tests/fixtures/x86-groups-hiew-8.63.tsv)

A sweep of each one-byte and two-byte opcode in x86-32 and x86-64 at 100×120
showed the conditions as `jc`, `jnc`, `jz`, `jnz`, also in `setcc` and `cmovcc`,
and `D6` as `setalc`. An undefined opcode was `#UD` over the prefixes and the
whole opcode. HIEW did not name a prefix without effect, such as `F2` before a
branch or `66` before `enter`. In x86-64 it applied `66` to near branches, and
widened `movsxd` without REX.W and the port registers with it.

A later run covered the segment fields and LOCK. `8C` with the fields 6 and 7
and `8E` with 1, 6 and 7 were `#UD(reg)`, and the row held the whole instruction
with its displacement. The register form of `8C` took its width from the
prefixes: `mov ecx,es`, `mov cx,es` and `mov rcx,es`. LOCK before an undefined
opcode was `#UD(lock)` over the prefix and the opcode. `F2` or `F3` between them
made the row `#UD`, and in front of LOCK it changed nothing. REX.W widened the
register that LAR, LSL and SLDT write: `lar rax,cx`, `lsl rax,cx`, `sldt rcx`. At
the end of a file the missing bytes counted as zeros: `0F 04`, `0F 38 FF` and
`0F BA` were one `#UD` row, and a last `8E` was `mov es,[bx][si]` in x86-16.
[Windows opcode corpus](../../tests/fixtures/x86-opcodes-hiew-8.63.tsv)

The sampled scalar operands showed the encoded immediate field, including
imm8 values sign-extended by the processor. HIEW displayed magnitudes up
to nine in decimal and used field-width hexadecimal otherwise. The
character annotation retained the original bytes, including zero and
high-bit cells. [Windows immediate corpus](../../tests/fixtures/x86-immediates-hiew-8.63.tsv)

The Windows console reference uses eight-digit PE32+ row addresses at 80 and
88 columns, and split addresses at 89 and 100 columns. The compact Code viewport
keeps the complete virtual address in the title and on mapped branch targets.
In edit, the opcode and input caret start at column 12 or 21, respectively
(zero-based). The mapped branch in the sample then showed a file offset
without an outgoing arrow or incoming label. On a generated PE32+ file, the
reference showed `FF FF` on one
`#UD` row, `#UD(64)` for `1F` and `62`, `jc` for a short carry branch, and no
implicit operands for any of `insb` through `outsd` or for `rep outsb`. A
32-bit MOV immediate kept all eight hex digits after the leading `0`.
When the memory width needs to be stated, the sampled x86-64 operands used
`b,`, `w,`, `d,`, or `q,` before the address. The four-byte immediates
on the sampled memory MOV and TEST rows kept eight hex digits. Zero bytes at
the start of the decoded character annotation appeared as spaces.
Both applications were given the same Decode colors: `ColorCodeMemory = 0x1A`
and `ColorCodeNumber = 0x1D`. Earlier captures used the reverse colors.

On the same generated file, Text used the resolved path when it fit and added
`11Hem` and a blank F12 slot at 100 columns. The Search border and Hex-field
caret agreed at 80 and 100 columns. A [later paired capture](../evidence/hiew-8.63-windows-screen-differences.json)
compared the two-field Search footer in Hex, Decode, Text and PE32+ Decode.
The labels matched, except that hiewbie also offers F3 Case in the ASCII
field and F10 Files, which HIEW leaves blank. HIEW draws blank and
inactive captions, such as GoLast before a hit and Even outside UTF-16,
gray on cyan (37h), as it does in every other captured bar. After a scripted
Ctrl chord, HIEW keeps its Ctrl footer until the next key record because the
probe sends no separate Ctrl release, so those footer frames are not compared.

A [later capture](../evidence/hiew-8.63-windows-screen-differences.json)
sent Shift down and up as separate key records on `sections-32.exe`. With
Shift held, the Decode bar reads `DisAsm`, `DelBlk`, `Insert`, `PrtBlk`,
`CpyBlk`, `MovBlk`, `NextSr`, a blank slot 8, `OffTbl` and `GoCurs`. At 100
columns slot 11 is blank and slot 12 reads `AddNam`. Without a block,
DelBlk, PrtBlk, CpyBlk and MovBlk are gray (37h). Hex leaves slot 1 blank
and shows `Jump` in slot 11. Text shows only `NextSr`. Hex and Decode edit
show no captions while Shift is held. Shift+F1 in Hex has no effect.
Hiewbie now shows the same captions and colors in the three views, and the
same empty layer in edit except for `Insert` in slot 3
([SHIFT-01](../ux-deviations.md#shift-01)). A key record sent
while Shift is still down but without the Shift state makes HIEW show its
plain bar, while hiewbie keeps the held layer until the release record.
A physical keyboard reports the state with each key, so that frame is not
compared.

Shift+F1 in Decode keeps the width that the title shows and switches HIEW's
decoder between x86 and ARM at each press, without a list. A
[later replay](../evidence/hiew-8.63-windows-screen-differences.json) on
`sections-32.exe` (`a32`) showed `4D5A0000 andeq r5,r0,sp,asr #20` in
four-byte rows and then `4D dec ebp` again. On the 16-bit raw
`nop-1800.bin` (`a16`) the ARM side is Thumb, `9090 str r0,[sp,#0240]` in
two-byte rows. On `sections-64.exe` (`a64`) it is also Thumb, but each row
advances eight bytes and decodes only its first two: `4D5A000000000000
ldrh r5,[r1,r1]`. Ctrl+F1 selects the next width of the current
instruction set after the one shown, in the order 16, 32, 64, and skips 64
on the ARM side, where 16 is Thumb and 32 is ARM. After each width once,
three presses for x86 and two for ARM, the next press returns to the
automatic width; on `sections-32.exe` the titles read `64`, `16`, `32`,
`a32`, `64`. Shift+F1 keeps the width and starts the count again, and a
chosen x86 64 becomes ARM `32`. HIEW decodes
`machine-1c4.exe` as x86-32 and `machine-aa64.exe` as x86-64, so Shift+F1
gives ARM and Thumb there as on the x86 images. `machine-1c0.exe`, the same
image with machine 1C0h, opens in ARM with the title `a32`, and Shift+F1
gives x86-32. The title
keeps the width in every case. Hiewbie now switches in the same way and
keeps the same title, except that it advances by the Thumb instruction
length on the 64-bit side ([SHIFT-02](../ux-deviations.md#shift-02),
[SHIFT-03](../ux-deviations.md#shift-03)). Its own Thumb and AArch64 for
1C4h and AA64h switch to x86-32 and x86-64. Its 1C0h title read `ARM`
before the first press; it now reads `a32` for automatic ARM, as HIEW's does
([H21-16](../ux-deviations.md#h21-16)); a replay of `shift-f1-1c0` with
candidate `392e6432` matched the title cells of all eight frames. Its
Ctrl+F1 now follows the same cycle: six paired `ctrl-f1-*` replays at 80×25
and 100×35 matched the title cells of every frame.
An exploratory capture of the same image with machine 1C2h (THUMB) showed
HIEW decoding ARM with `a32`, where hiewbie decodes Thumb
([H21-17](../ux-deviations.md#h21-17)).

ARM and Thumb rows were captured on generated inputs with 110 A32 words and
83 Thumb halfwords, in a PE with machine 1C0h and as raw files, at 80×25,
and the A32 rows also at 100×35. HIEW pads the mnemonic to 12 cells, so operands start at column
55 at 80 columns. A `.` branch target starts one cell earlier, as on x86:
`b          .000401138`. Operands are joined by a comma with no space,
immediates start with `#` and shift amounts are decimal: `andeq
r5,r0,sp,asr #20`, `add r2,r1,r3,lsl #5`, `ldr r2,[r1,#-4]`. A value below
ten is one digit, such as `#8`. A larger value is `0` and uppercase hex: the
last immediate of an A32 data-processing instruction or `msr` has eight
digits (`orr r2,r1,#0000000FF`, `msr CPSR_f,#00000000F`), and other values
have as few as needed (`ldc p5,c2,[r1,#010]`, Thumb `mov r0,#012`,
`swi 0123456`). Coprocessor opcodes are decimal without `#`, and a zero
second opcode is left out: `mrc p15,0,r0,c1,c0`. Status registers are
`CPSR`, `SPSR`, `CPSR_cf` and `CPSR_f`. Lists join three or more
consecutive registers, `{r4-r7}` and `{r1-r3}`, but not two, `{r4,r5,lr}`,
and r9 to r12 keep their numbers. A branch target is `0` and eight digits,
after `.` in a mapped image (`.000401138`) and without it in a raw file
(`000000138`). A branch to itself points up, `--↑5`, on ARM and on x86
(`jmps 000000000 --↑1`). Registers use attribute 17h, numbers ColorCodeNumber
(1Dh), a bracketed address ColorCodeMemory (1Ah) as one piece, status
registers ColorCodeName (1Eh), and the mnemonic, commas, braces and shift
names the row color 1Bh.

Hiewbie now prints its ARM and Thumb rows in that form in the native
terminal (`arm_and_thumb_rows_take_hiew_spelling_and_colors`); 121 of the
178 captured rows match HIEW character for character. The other rows differ
in the decoder, not the layout, and are recorded as
[ARM-01](../ux-deviations.md#arm-01) to [ARM-06](../ux-deviations.md#arm-06).
The assembler prompt and the browser keep hiewbie's UAL text. The same
captures showed that HIEW starts the raw `arm-raw.bin` in ARM and
`thumb-raw.bin` in x86-16, where hiewbie then started both in x86-32. The cause is
HIEW's `ArmCodeDetection`, On by default: with it Off, HIEW starts
`arm-raw.bin` in x86-16. 643 generated probes showed that HIEW chose ARM for a
file of more than 64 bytes when at least half of the first sixteen words
carried the AL condition and one of the first 1024 bytes was below 8. The
`hiew-8.63` profile follows the measured rule
([RAW-01](../ux-deviations.md#raw-01)).

A generated PE image with machine 1C0h holds one A32 instance of each
PC-relative form at `.00401000` and the Thumb forms at `.00401080`; the
[Decode cell tests](../../crates/hiewbie/src/terminal/pe_edit_tests.rs)
build the same instructions. At 80×25 and 100×35, HIEW showed the address of every
PC-relative operand that has one, as `0` and eight digits without the `.`
prefix, and gave it a label key. A load from a file-backed address adds
` ;=` and the value it reads, little-endian, at the width of the load:
`ldr r2,[000401018] ;=E58F2010`, `ldrb r2,[000401020] ;=04`,
`ldrh r2,[000401024] ;=2010`, `ldrsb r2,[000401028] ;=04` and
`ldrd r2,[00040102C] ;=E59F2FFCE51FF004`. A negative offset, `ldreq`,
`ldr pc,[000401030] ;=E59F2FFC` and a target in `.data` behave the same.
`str`, `pld` and `ldc` show only the address. ADD and SUB with PC are
`adr r2,00040103C` and `adr r2,00040102C`, with the address in
ColorCodeNumber; a bracketed address is ColorCodeMemory and ` ;=` and the
value use the row color. `ldr r2,[pc,r3]` is unchanged. Thumb `4A04` is
`ldr r2,[000401094] ;=F2AF2010` and `A201` is `adr r2,000401088`; a target
past the stored bytes, such as `ldr r5,[00040120C]` or `adr r0,000401364`,
has neither value nor label. HIEW showed the 32-bit Thumb literal forms as
`#UD`. At 80 columns the opcode column kept its width and the row was cut
at the right edge, label key first. Two operands with the same address
shared the first one's label key: the `adr` to `.0040102C` reused the key of
the `ldrd`, and `ldr pc` reused the key of the `str` for its slot.

Alt+F11 Naked showed the encoded operands without label keys:
`ldr r2,[pc,#010]`, `ldr r2,[pc,#-4]`, `ldr r2,[pc,#0FFC]`,
`add r2,pc,#000000010` and `sub r2,pc,#4` in A32, and
`ldr r2,[pc,#0010]`, `ldr r0,[pc]` and `add r2,pc,#4` in Thumb. Decode
edit kept the resolved form at file offsets without keys,
`ldr r2,[000000418] ;=E58F2010`. For the load at file offset 430h into
`.data`, edit added the PC offset to the file offset and showed
`[000001434]` past the file with no value.

Goto in ARM and Thumb Decode put the target after half the body rows,
rounded down: on screen row 12 at 80×24 and 80×25, row 13 at 80×26 and
80×27, row 15 at 80×30 and row 17 at 100×35. The rows above stepped back
from the target in four-byte words in A32 and halfwords in Thumb, where HIEW
decodes every halfword as one row. Near the file start the first row stayed
at offset 0: Goto 20h put the target on row 9, Goto 2Ch on row 12 and Goto
30h started at `.00400004`. Ctrl+F1 to Thumb kept the top row, and F3 kept
the top and cursor rows. An ASCII search hit took the same row in A32 and
Thumb at 80×25. Plain End left the A32 page unchanged; Ctrl+End put the last
byte, a one-byte row, on the last row with whole words above it. Hiewbie
places these targets the same way (`arm_and_thumb_goto_put_the_target_on_hiews_row`);
its Thumb rows above the target follow 32-bit instructions, so they can start
earlier than HIEW's.

Hiewbie follows these rows in view, Naked and edit
([ARM-03](../ux-deviations.md#arm-03)). Its Naked rows keep their keys
([ARM-07](../ux-deviations.md#arm-07)), edit maps a cross-section address
to its own file offset ([ARM-08](../ux-deviations.md#arm-08)), and a
repeated address reuses its key.

A later capture at 100×35 measured the label keys on generated PE images.
On x86-32, two `mov` operands to one address shared a key, a read and a
write of one address shared a key, and a `call` and a `jmp` to one target
shared a key. A `jmps` and a `mov` operand to the same address took two
keys, and their target row showed `*`; a row reached by one key showed that
key. `jmp d,[000401048]` took its own key, which opened the pointer's target
`.00401036` in Decode, and `mov eax,[000401048]` took the next key, which
opened the slot in Hex. On ARM, `b`, `bl` and `b` to one target shared a
key, `ldr` and `adr` to the same address shared another, and the target row
showed `*`. A literal load whose word is an address in the file got a second
key: `ldr pc,[000401020] ;=00401040 --↓1 --↓2`, and the same for
`ldr r0,[000401020]`. Key 1, shared with `str r3,[000401020]`, opened the
slot in Hex, and key 2 opened `.00401040` in Decode; the slot row showed `1`
and the target row `2`. A load of a word that is not an address, such as
`;=E59F2FFC`, had only the slot key. Hiewbie gives the same keys
(`repeated_addresses_reuse_one_label_key_like_hiew`).

### Names, comments and keys in Decode

Registered HIEW 8.63 opened generated PE32, PE32+ and ARM PE files at 80×25
and 100×35 on 2026-12-22. Hiewbie was replayed with the same keys, and the
rows were compared cell by cell with their colors.

Names, in yellow (1Eh):

- A PE export and a name set with Shift+F12 take the address column of their
  row, with a colon: `ExportedFunc:`. An export without a name shows `#4:`.
  With several names for one export the last one in the name table counts, and
  with several ordinals for one address the first.
- One blank cell follows the colon. A longer name covers the opcode bytes and
  ends with `→` in the last cell before the key of the row. On the cursor row
  and in edit the opcode bytes stay and `→` replaces the colon.
- A near `call`, `jmp` or `jcc` to an export shows the whole name, and the
  right edge cuts it: `call ExportedFunc --↓1`. The columns do not move at 80
  columns. A short branch and an ARM branch keep the number.
- In edit every branch shows at most 24 cells of the name, `→` included. Next
  to file offsets short and ARM branches do the same.
- Memory operands and immediates show only names of the user, in at most 24
  cells: `mov eax,[MyData]`. Exported data names its row and not its operands.
  Hiewbie names them as HIEW does since 8.66
  ([HDR-32](../ux-deviations.md#hdr-32)).
- Shift+F12 at an exported address opened with the export name in the field.
  Enter showed `Error 422`, with and without a change.
- A destination without file bytes keeps its number and has `--X` in place of
  a key.

Comments, set with `;`:

- The text follows the keys, `call ExportedFunc --↓1 ;CallNote`, in the light
  cyan of the row. The right edge cuts it. A comment on the second byte of an
  instruction is on the same row.
- After a return the comment takes the place of the separator:
  `retn ;RetNote`.
- Edit shows the comment after the characters of an immediate, in the same
  white: `push 000401080 ;' @►Ç' ;PushNote`.
- The bottom row stays an instruction row.

Keys:

- `call d,[000402010]` with a pointer to an export shares the key of a direct
  call to it.
- `push`, `mov`, `add`, `sub`, `and`, `cmp`, `test` and the three-operand
  `imul` with an immediate that is an address inside the file have a key. A
  16-bit immediate in 32-bit code has none. `mov d,[000402000],000402008` has
  two, the memory address first.

Alt+F11 Naked hides names and comments. It leaves keys only on direct branches
and shows the characters of immediates.

In Hex the name of an export at the cursor is on the screen like a name of the
user, black on gray four rows below. Name and comment stay in edit. F8 F5
Entry and Enter in the section list put the target on the first row in Hex and
Decode, also when it was visible, and no message appears.

Of several export names of one address HIEW shows the last one in the table,
and for some tables the name of another function. Hiewbie shows the first name
in lexical order, escapes control characters in names and lets the user name an
exported address. The owner's decisions on these and on the keys and addresses
are in [DEC-17](../ux-deviations.md#dec-17).

Symbols of Mach-O files, observed on 2026-12-26 with a generated x86-64 program,
an x86-64 object and an i386 object. The program has the code and the symbols of
[`macho_names.rs`](../../tests/fixtures/macho_names.rs):

- Each symbol with bytes in the file names its row, local symbols too:
  `_start:`. Of two symbols at one address the first one in the table counts. A
  symbol at address 0 of an object has no name.
- A near `call` shows the whole name and has no key: `call _alpha`. A near `jmp`
  or `jcc` and a short branch keep the number and the key.
- A memory operand shows the name without brackets and size, with its key:
  `mov eax,_gCounter --↓3`, `cmp _gCounter,5 --↓3`, `lea rax,_alpha --↓5`. An
  immediate keeps the number.
- A call of a stub shows the imported name: `call _ext_function`. The stub has
  no name of its own and shows `jmp _ext_function --↓A`. The indirect symbol
  table gives these names.
- In edit every branch shows a name, and memory operands show it with brackets
  and size in at most 24 cells. The immediate of `mov rax` with 64 bits shows a
  name, and a call of a stub shows a number.
- In the x86-64 object only the rows have names. In the i386 object calls and
  memory operands have them too, and in edit its memory operands show numbers.
- Alt+F11 Naked shows the numbers of all of them, and Hex shows the name of the
  symbol at the cursor.

ELF files with symbols and PE files with COFF symbols show no names in Decode.
What hiewbie does differently is in [DEC-34](../ux-deviations.md#dec-34).

The same capture as for the exports showed how the title fits a long file name. The name field
has 17 cells at 80 columns and 37 at 100 columns. HIEW shows a name of up to
15 or 35 cells in full and leaves two blank cells before the status. A
longer name keeps 14 or 34 cells and ends with `►`. Hiewbie follows the
same rule in a cell test, `title_cuts_a_long_name_like_hiew`, and in
the native PTY and Windows console replays, which now expect the cut name.
On December 20, 2026 the [Windows x64 package](https://github.com/stokaro/hiewbie/actions/runs/50608077899)
at test merge `37d230d7` matched HIEW's starting column, visible length,
marker position and attributes for all 14 cases. The generated names were
15, 16, 17, 22, 35, 36 and 45 cells long at both widths. The files contained
64 bytes of 90h. Bytes and modification times stayed unchanged.
The Windows reference was exercised in a Windows console. The candidate was also run in native macOS and Linux PTYs.

In a paired replay with explicit mode selection at 80x25 and 100x35, the
Windows x64, macOS ARM64, and Linux x64 builds produced the same PE32+ body
glyphs and visible glyph colors as HIEW 8.63 in Text, Hex, Hex edit, Decode,
and Decode edit. These counts cover 23 and 33 body rows respectively. The
Hex-edit, Decode-edit, and Search caret coordinates agreed. The counts
exclude title, footer, and scrollbar cells. The seven-row Select mode and
Search surfaces center their middle row at integer half the screen height.
Their upper borders sit at row 10 of a 24- or 25-row screen, row 11 of a
26-row screen, row 15 of a 34- or 35-row screen, and row 23 of a 50-row
screen. The Search caret moves with the field. The PTY captures do not
establish font rendering or caret shape.

On the generated PE32+ fixture at 80x25, HIEW draws the overview as a 70x16
border in a 74x18 gray panel from column 3, row 4, with a shadow that keeps the
characters below it in color `03h`. An overlay adds a last row and moves the
panel up one row. The row reads `Overlay` followed by the end of the last
section's stored data, with each stored size rounded up to the file
alignment, and the remaining size, for example
`00001200[00000120/288/0,281 Kb]`. Sizes of 1, 2,047, 1,000,000, 1,048,575,
1,048,576 and 5,243,003 bytes read `0,000 Kb`, `1,999 Kb`, `976,562 Kb`,
`1023,999 Kb`, `1,000 Mb` and `5,000 Mb`, so HIEW truncates to three decimals
and switches to Mb at 1 MiB. Subsystems 1, 2, 3, 5, 7, 9,
10, 11, 12 and 13 read `Native`, `GUI`, `Console`, `OS/2 char`, `Posix char`,
`WindowsCE`, `EFI app`, `EFI boot`, `EFI driver` and `EFI ROM`; other values,
such as 0, 4, 6, 8, 14 and 4660, read in decimal in parentheses. The right column
is one cell narrower than the left one. For PE32, HIEW names machine 14Ch
`Intel386` and shows each stack and heap size pair as one
`reserve/commit` row, so the panel is one row shorter than for PE32+ and
starts one row lower. A [paired capture](../evidence/hiew-8.63-windows-screen-differences.json)
measured these rows, the overlay rounding and the ObjTbl spacing on
generated PE32 and PE32+ files at 80×25 and 100×35. HIEW draws F7 Import and
F9 Export in the inactive gray when the import and export directories are
zero. The [isolated table measurements](#pe-summary-keys) also cover bound,
address-table and delay-load directories. The summary F2 Flags and F3 Edit and the ObjTbl editing actions
are described [below](#pe-header-and-section-editing). The summary names 29 machines in the order of HIEW's machine
list, from `Intel386` (14Ch), `Intel486` and `Pentium` to `AMD64` (8664h)
and `M32R` (9041h), including `IA64` for 200h. Every other measured value
reads in decimal in parentheses, such as `(452)` for 1C4h and `(43620)` for
AA64h. Hiewbie uses the same table. For every measured machine except 14Ch,
8664h, 1C0h and 1C2h, HIEW first shows a 48×5 alert that names the machine
as not supported, and decodes 1C4h as 32-bit x86 and AA64h and 200h as
64-bit x86. Hiewbie opens these files without the alert, decodes Thumb and
AArch64, and shows raw bytes for 200h
([H21-09 to H21-11](../ux-deviations.md#h21-09)). F4 GoHdr, F5 Entry and Enter in ObjTbl
put the target on the first Hex row. F8 OldHdr replaces the summary with the
44-cell DOS panel titled with the stub's offset, including the NewExe offset
row; F8 NewHdr restores the summary and Escape closes to Hex. Hiewbie matches
these cells. The DOS stub cases are described [below](#pe-dos-stub). The Gb unit was not measured;
hiewbie uses it from 1 GiB. [PE panel observations](../evidence/hiew-8.63-windows-pe-panels.json)

<a id="pe-entry-descriptor"></a>

**Entry point of an IA-64 image.** On December 26, 2026 HIEW 8.63 ran on Windows build
20348 in raw ConPTY at 80×25 and 100×35. The two files are
`pe(DATA, &descriptor(CODE + 0x10, false))` and `pe(DATA, &descriptor(DATA, false))` of
the [fixture generator](../../tests/fixtures/descriptor_images.rs): their entry point
402000h names a function descriptor in `.sdata`, which holds the address of code in the
first file and of data in the second one. Escape closed the alert `Machine 0200 is not
support`. The summary of F8 has HIEW's usual rows, with `Entry point 00002000` and
nothing about a descriptor. F5 goes to 402000h in both files and keeps the mode, with the
target on the first row and no message. In Hex it shows the bytes of the descriptor. In
Decode it shows them as x86-64: `1010 adc [rax],dl` in the first file and
`0020 add [rax],ah` in the second one.

<a id="pe-summary-keys"></a>

**PE summary keys.** On December 20, 2026 HIEW 8.63 ran on Windows build
20348 in raw ConPTY with keyboard flushing off. The
[fixture generator](../../tests/fixtures/pe_workflows.rs) reproduces the
[23 tables](../../tests/fixtures/pe_directories.rs) byte for byte for both
PE32 and PE32+. Each session started in Hex, opened the summary with F8,
pressed F7 for imports or F9 for exports, then pressed Esc. A black caption
on cyan (30h) opened the list and Esc restored the summary. A gray caption
on cyan (37h) left the summary in place and Esc closed it.

| Key | Black, opens a list | Gray, stays on the summary |
| --- | --- | --- |
| F7 | `regular`, `regularZeroSize`, `shortdesc`, `iatNoLookup`, `emptyIAT`, `emptyfirst`, `delayalone`, `delayname` | `absent`, `basic`, `rvaonly`, `justsize`, `emptybound`, `boundname`, `onlyiat`, `iatonly`, `regularZeroSlot`, `emptydelay` |
| F9 | `withExport`, `ordinalExport`, `zeroSizeExport` | `emptyexport`, `emptyExportSlot` |

HIEW ran all 46 files at 80×25. At 100×35 both widths of `basic`,
`boundname`, `delayalone`, `emptyexport`, `iatonly`, `regular` and
`withExport` gave the same results. F7 opened 20 lists and F9 opened 8.
The other 32 presses stayed on the summary. Each file kept its bytes and
modification time. The earlier [x64 package](https://github.com/stokaro/hiewbie/actions/runs/50608077899)
differed in caption state or transition on 26 of the 48 shared cases.

The [native cell and dispatch test](../../crates/hiewbie/src/terminal/structure_tests.rs)
checks both keys, the selected page, its contents, Esc, the cursor, bytes
and document revision for all 46 files at both sizes. At 100 columns the
captions start at zero-based columns 54 and 70 in hiewbie and 50 and 66
in HIEW, as approved in [BAR-01](../ux-deviations.md#bar-01). The list
layouts and navigation have their own H21 decisions. The extra 32 cases
at 100×35 test hiewbie against the 80×25 key states.

A separate 160x50 replay on Windows x64, macOS ARM64, and Linux x64 matched
all 48 body rows in Text, Hex edit, Decode, and Decode edit. In Hex view, 34
of 48 rows matched in the initial run. HIEW extended the section's virtual
addresses through 14 rows of on-disk alignment padding. On a marked fixture
HIEW's full dotted Goto selected the matching byte through the last byte of
the declared raw section, and the first address beyond that range left the
selection in place. The file offset was visible in edit. The Text title and
Decode rows used the dotted address in view. Hiewbie maps those backed
bytes to the same file-view addresses and keeps overlays and zero-fill out of
that mapping. After this change the Windows x64, macOS ARM64, and Linux x64
replays matched all 48 Hex rows, including the visible glyph colors and
backgrounds. The marked fixture also matched the view title and edit file
offset on all three platforms. Windows ConPTY confirmed the full dotted Goto
boundary.
The unmodified main baseline matched 0 of 23, 6 of 33, and 6 of 48 Decode
rows on the same fixture at 80x25, 100x35, and 160x50, respectively.

A registered HIEW 8.63 run on Windows used a generated NE file with a single
internal 16:16 far CALL fixup. At 100x25, both editors displayed the stored
bytes `9AFFFF0000` at `.00010004`. Pressing `1` opened `.00020004`, and
Backspace restored `.00010004` to the first row. HIEW printed `callf` with
operand `002:00004` and `retf` with a separator at the destination. Hiewbie
printed `call` with operand `.00020004` and `retn far` at the destination.

### PE data directory editing

Registered HIEW 8.63 runs on Windows recorded F8 F10 on generated PE32 images
at 80×25 and 100×35 for [#1311](https://github.com/stokaro/hiewbie/issues/1311).
The table is 38×20 with 16 row slots, also for a header with six directories.
A header with 20 declared directories shows the first 16, and with none F10
leaves the summary in place. The bar shows F3 Edit, F5 RVA and F7 Clear on
every row. F3 opens a list with the RVA and the size at their file offsets.
F9 there writes both values to the file at once and returns to the table, and
Escape returns without a question. F7 writes zeros at once. F5 and Enter open
the RVA in Hex and do nothing on a row whose RVA is zero.

### PE header and section editing

A [#889 capture](../evidence/hiew-8.63-windows-screen-differences.json) on
`sections-32.exe` and `sections-64.exe` recorded each editing action of the
summary and ObjTbl. Hiewbie's native cells were compared with each frame;
no Windows candidate capture was made. Summary F2 shows a 65×10 panel at
(7,8) at 80×25 with the set Characteristics bits on the left and the
DllCharacteristics bits and loader flags on the right, over a blank bar.
ObjTbl F2 lists the set bits of the selected row the same way. Summary F3
opens a 72-cell list of the header fields in black on magenta with the
selected row in 0Fh, 17 rows at 80×25 and 27 at 100×35. The bar offers
Help, Edit, Undo, Gl/Loc and Update. PgDn moves a page and selects the last
visible row, and F5 shows offsets from the PE signature. F3 or a typed
character opens an 11-cell value field. A value too long for a 32-bit field
is stored as FFFFFFFF, and 1FF on a one-byte field shows `Number too great`.
Flag fields open a bit editor that marks changed bits in 7Fh, and a typed
letter blanks its bar. Machine and Subsystem open a 20-cell name list. F3
on Checksum stores the calculated checksum, 00007B57 for `sections-32.exe`.
Changed rows are yellow until F9 Update.

In ObjTbl, F3 opens the same list for the selected section header. F4 adds
a header after the last one, F5 and F6 shift the RVA or the file offset of
this and later rows by a signed hexadecimal value in a 19×3 box, F7 clears
a row and F8 deletes it. F11 and F12 move the row up and down; their
captions appear at 100 columns.
Update stays gray until an action changes the table, and a move undone by
the opposite move still counts. Escape or Enter on a changed table asks
`Save changes to disk ?` in a 48×5 box in 4Eh. After Enter, Y writes the
table and N discards it, and both move Hex to the selected row of the
working copy. Escape at that question ended the process with exit code 1
in two runs. With 16 rows, F4 asks `Expand the header`, and Y writes the
file grown by one FileAlignment unit at once, with SizeOfHeaders and the
raw offsets of the sections moved by 200h.

Hiewbie matches these cells and bytes. It stages each update as one edit
transaction that F9 in the view saves ([H21-12](../ux-deviations.md#h21-12)),
keeps the inserted header bytes with the table
([H21-13](../ux-deviations.md#h21-13)), words the question as `Keep the
changed section table ?` ([H21-14](../ux-deviations.md#h21-14)) and closes
the Enter question on Escape ([H21-15](../ux-deviations.md#h21-15)). After
F8 Delete, HIEW drops the `Offset out` label from the ObjTbl frame until the
table closes. Add, Clear, moves, shifts and the cursor keys keep it, Escape
then N and F6 show it again, and with the cursor in a section it never shows.
Hiewbie follows the same rule at 80×25 and 100×35. F4 on a full table whose header area cannot grow, and
expansion with certificate or debug data, were not measured; hiewbie
reports `No room for another section header` and moves only the section
raw offsets. The cell tests are in
[`pe_edit_tests.rs`](../../crates/hiewbie/src/terminal/pe_edit_tests.rs).

### PE DOS stub

In #889, 25 DOS stubs were written into `sections-32.exe`, a 0A00h-byte file,
and opened with F8 F8 at 80×25; two were also opened at 100×35. HIEW opened
every variant as PE, also with a header of 1, 2, 3, 40h or FFFFh paragraphs
or a relocation table at 3Ch, and kept F8 OldHdr active in the summary. The
panel lists the stored words. Overlay length is the file length minus the
declared image size in 32 bits: with `e_cblp` 90h and `e_cp` 0 it reads
`00000B70`, and with both FFFFh `FDFF0E01`. Entry point is
`e_cparhdr`×10h + CS×10h + IP without a 20-bit wrap, up to `0020FFDF`. The
NewExe offset row and F6 NewExe appear only when `e_lfarlc` is 0 or at least
40h; for 1, 1Ch, 3Ch and 3Fh the frame is one row shorter and starts one row
lower. F2 GoOvr, F4 Image and F5 Entry move to those offsets, or to the end
of the file when they lie past it.

F3 Edit sets the title to `FWO` and opens the DOS header list in the PE
header list's 76×19 surface: the frame at column 4 and row 4 at 80×25 and at
column 14 and row 9 at 100×35, `[x]` above its right corner. Its 15 rows read
`offset: label value`: `Signature`, `Bytes on last page`, `Pages in file`,
`Relocations count`, `Paragraphs in header`, `Minimum memory`, `Maximum
memory`, `SS`, `SP`, `Checksum`, `IP`, `CS`, `Relocations table address` and
`Overlay number` at 00h to 1Ah as words in `XXXX/decimal`, and `NewExe
offset` at 3Ch as a doubleword. The row attributes, the selected and changed
rows, the footer `1Help 3Edit 4Undo 5Gl/Loc 9Update`, the value editor and
its placement, the 48×5 `Number too great` alert and the doubleword
saturation at `FFFFFFFF` match the PE header list. F3 on `Bytes on last
page` or `Pages in file` opens no editor and sets both words from the file
length: 0000h and 5 for 2560 bytes, 0028h and 6 for 2600 bytes. Alt+F3 opens
the value editor on them. F4 restores the selected row, Enter does nothing,
and Escape returns to the panel without the changes. F9 writes the changed
bytes at once and returns to Hex with `FRO`.

Hiewbie opens the same stubs as PE and matches the Hex view, the summary and
the panel cells of all 25 variants. It grays a jump whose target lies past
the end of the file ([H21-18](../ux-deviations.md#h21-18), approved). Its DOS
header list matches the cells above at 80×25 and 100×35, and F9 stages the
words as one edit for the view's F9 to save
([H21-20](../ux-deviations.md#h21-20), approved). NE, LE and LX stubs that DOS could not
load were not measured and still leave OldHdr gray; their panels use the
same stored-word rows, and the NewExe rule applies only to PE. The
[measurements](../evidence/hiew-8.63-windows-screen-differences.json) are
under `issue_889.pe_dos_stub`.

### MZ window without an executable header

For [#959](https://github.com/stokaro/hiewbie/issues/959), F8 was pressed in Hex on generated files without an executable
header at 80×25 and 100×35: the 5E0h-byte text file of the function-key
sweep, a 400h-byte file with the DOS words set but `XY` instead of `MZ`,
prefixes of 1, 16 and 40 bytes, and 100h zero bytes. HIEW opened the DOS
header window at 5,18 (10,28 at 100×35), 44×16, titled ` at 00000000 `, for
every file. It reads the first 40h bytes as a DOS header without checking
the signature, and bytes past the end as zero: the 1-byte file shows
Signature `004C`. The rows are those of the PE stub panel without NewExe
offset, with the same 32-bit overlay length and entry offset. F2 GoOvr, F4
Image and F5 Entry move to their targets and close the window, or move to
the end of the file when the target lies past it. NewExe and NewHdr are
gray and do nothing, also when 3Ch points into the file. F10 GoHdr moves to
offset 0, and F1 opens the HeaderMZ help. F3 Edit opens a 72×17 field list
from `00000000: Signature` to `0000003C: NewExe offset` with the footer
`1Help 3Edit 4Undo 5Gl/Loc 9Update`, also on the 1-byte and 16-byte files,
where the fields past the end read as zero. Enter in the list changes
nothing, and Escape returns to the window. The console caret stays hidden in
the window and in the list at both sizes, as it does in the Alt+F3 Devices
list of Files.

Hiewbie draws the same window, footer captions and field list, with the row `Decoder` of
[DEC-02](../ux-deviations.md#dec-02) below them. It grays a
jump whose target lies past the end of the file, as the owner decided for
[FK-19](../ux-deviations.md#fk-19). Its field list is the OldHdr list of
[H21-20](../ux-deviations.md#h21-20) at offset 0: F9 stages the words, and a
field past the end of the file cannot be edited. The
[measurements](../evidence/hiew-8.63-windows-raw-mz-window.json) record the
cells and keys.

### Alerts on opening a damaged header

For [#1037](https://github.com/stokaro/hiewbie/issues/1037), HIEW 8.63 opened
72 generated files at 80×25, and the cut file also at 100×35. They were
changed copies of the `pe32` fixture of the PE window tests (620h bytes,
a valid DOS header, `e_lfanew` 80h, 2 sections, an optional header of 60h
bytes, a section table from F8h to 148h, `SizeOfHeaders` 200h,
`FileAlignment` 200h), the same image padded to A1000h bytes, a PE32+
image, and ELF, NE, LE, LX, Mach-O and TE fixtures.

Before its first screen HIEW shows the alert `Sections count strange` for a
PE whose optional header magic is 10Bh or 20Bh when `NumberOfSections` is
not zero and `e_lfanew` + 18h + `SizeOfOptionalHeader` + 28h ×
`NumberOfSections` is greater than `SizeOfHeaders`. A byte past the end of
the file reads as zero: cut after the low byte of `SizeOfHeaders` the alert
shows, and cut after its low word (0200h) it does not. Measured:

- `SizeOfHeaders` 0, 100h, 101h and 147h show it, 148h, 149h and FFFFFFFFh
  do not; a `FileAlignment` of 1000h does not round 101h up. The PE32+
  image behaves the same at the end of its table.
- Counts of 11, 33, 34, 96, 97, 255, 256, 4096 and 65535 show it where the
  table ends past `SizeOfHeaders`. Counts of 97, 4096 and 65535 open without
  it when `SizeOfHeaders` covers the table, also when the table ends past
  the end of the file. A count of 0 never shows it, also with
  `SizeOfHeaders` 0. Counts of 1 and 3 open without it.
- `SizeOfOptionalHeader` 0 and E0h open without it, 5F0h and FFF0h show it.
- The cut at D2h shows it, with or without a valid DOS header and with a
  count of 1, but not with a count of 0. Cuts at F8h, 120h, 130h, 147h,
  148h and 200h, which keep `SizeOfHeaders`, do not.
- `PointerToRawData` of 120h inside the table, or 0 in both rows, does not
  show it.

The alert is 44×3 at column 18 and row 11 at 80×25 (28 and 16 at 100×35)
in yellow on red, inside a 48×5 red surface with `[x]` above its right
corner. Behind it the screen is blank: the title row holds only the file
name, from column 5 in black on gray across the row, and the key bar only
the digits. Escape, Enter, `a`, Space and F8 each close it and do nothing
else; the next F8 opens the PE window, which shows no second alert.

Further captures at 80×25 and 100×35 opened the cut file and a copy of the
fixture with `SizeOfHeaders` 100h, closed the alert and pressed Ctrl+F4 or
Alt+F4. Ctrl+F4 ReRead shows no alert, also in Decode and when pressed
three times. Alt+F4 ReLoad shows the alert again in the same cells. Behind
it the title row keeps its fields and the scroll column stays as it was;
the rest of the view is cleared in the view's colors (cyan on blue), and
the key bar shows only the digits although Alt is still held. Escape
closes it and the view returns. A valid PE shows no alert on either key.

The same captures found other alerts before the first screen. The next
section measures them.

#### Further alerts on opening a damaged file

For [#1059](https://github.com/stokaro/hiewbie/issues/1059), HIEW 8.63 opened
about 490 generated files in 16 rounds at 80×25, some also at 100×35, and
four Windows 10 drivers. They were changed copies of a PE32 and a PE32+
image (800h bytes, one section `.text` at RVA 1000h stored at 200h with a
raw size of 500h, `FileAlignment` 200h, `SizeOfHeaders` 200h), of 32-bit
and 64-bit ELF relocatable objects, of an NE image and of thin and
universal Mach-O images. Each change touched one field or cut the file
at one offset. HIEW reads a byte past the end of the file as zero for all
of these checks.

Each alert takes the cells, colors and blank screen of
`Sections count strange`. HIEW shows them one after another, and any key
closes one. Two of them stand under the progress window that HIEW leaves on
the screen while it reads the table: a surface as wide as the text plus 16
cells, centered (column 22 for `Preparing import...` at 80×25), whose top
row is three rows above the alert's surface (row 7 at 80×25, row 12 at
100×35), in yellow on green with `[x]` in dark gray in its last three
cells and a dim shadow. Its double frame is inset by two cells, and the
text has five spaces on each side; the alert's surface covers the frame's
bottom row. Alt+F4 ReLoad shows the alerts again, with their progress
windows, and Ctrl+F4 ReRead does not; this was measured for the magic,
resource, ELF, NE and Mach-O alerts.

The alerts come in this order: `Sections count strange`, then the import,
resource and TLS alerts. `Unknow header magic` comes alone, and so do
`Invalid phentsize` and `Invalid shentsize`.

- `Unknow header magic: %04X`: an MZ or ZM file of at least 40h bytes whose
  `e_lfanew` points to `PE\0\0` (a missing byte reads as zero, so a file cut
  after `PE` counts) and whose optional header magic is neither 10Bh nor
  20Bh. HIEW then reads the file as MZ and checks nothing else.
- Mapping an RVA, as the next three alerts do: an RVA below
  `SizeOfHeaders` is its own file offset. Otherwise the last section in
  table order whose RVA is not above it holds it when the RVA is below the
  section's RVA plus its raw size rounded up to `FileAlignment`; the
  virtual size plays no part. The file offset is the raw pointer rounded
  down to `FileAlignment` plus the distance; it must be inside the file.
  `FileAlignment` 0 counts as 200h. A section table past the end of the
  file reads as zero and maps nothing. Measured: `.text` maps RVAs up to
  15FFh, a raw size of 80h maps 1058h and 1080h but not 1290h or 15F0h, a
  virtual size of 80h or of 291h changes nothing, a raw pointer of 701h
  reads from 600h, and two sections in either order follow the table order.
- `Import: Invalid data` under `Preparing import...`: a nonzero import RVA
  (its size plays no part) that does not map. Then each descriptor, up to
  one whose name RVA is zero: the thunks come from `OriginalFirstThunk` when
  it maps, else from `FirstThunk`, which must map; an RVA of zero in both
  alerts. Each thunk up to a zero one that is not an ordinal (bit 63, or 31
  in PE32) must name a hint and name RVA that maps. A name RVA that does not
  map, a bound or unmapped `FirstThunk` beside a good lookup table, a hint
  and name that ends past the end of the file, and a thunk or descriptor
  cut by the end of the file (zero from there) do not alert. The four
  drivers open without it.
- `Read error` under `Preparing resource...`: a resource directory with a
  nonzero RVA and size whose root does not map, or the first error of the
  walk. HIEW walks three levels from the root. A directory whose 16-byte
  header or whose entries are not all stored is an error and is skipped. A
  name, or a data entry, that starts at or past the end of the file is an
  error; one that ends past it is not, and the data RVAs are not checked.
- `Read errors: %d`, also under `Preparing resource...`, after the first:
  the number of errors when the walk found two or more.
- `??? Extra level`, also under `Preparing resource...`: a directory that a
  third-level entry points to. HIEW reads it, does not walk into it, and
  shows the alert once however many entries reach a fourth level, in walk
  order with `Read error` (before or after it); it does not count as an
  error for `Read errors: %d`. A fourth-level directory past the end of the
  file is a read error instead. Measured on six files: a level-3 directory
  that names itself, reached once and twice, an extra level before and
  after a data entry past the
  end, before two of them, and a fourth level past the end reached twice
  (`Read error`, then `Read errors: 2`). A fourth-level directory whose
  entries are cut was not measured; hiewbie counts it as a read error.
- `Tls: Read error`: a TLS directory with a nonzero size whose RVA does not
  map. Its contents play no part.
- `Invalid phentsize` for a little-endian ELF whose `e_phentsize` is
  neither 0 nor the class's entry size, 38h (64-bit) or 20h (32-bit),
  whatever the program header count. HIEW then reads the file as raw data.
  Measured: 20h, 37h and 39h on the 64-bit file, also beside an
  `e_shentsize` of 0 or 80h, and 1Fh, 21h and 38h on the 32-bit one; 0
  opens as ELF, also with one program header.
- `Invalid shentsize` for a little-endian ELF whose `e_phentsize` passes and
  whose `e_shentsize` is neither 0 nor the class's entry size, 40h (64-bit)
  or 28h (32-bit), whatever the section count, table offset and file type.
  HIEW then reads the file as raw data and checks no symbol table.
  Measured: 28h, 3Fh, 41h, 80h and FFFFh on the 64-bit file, 80h also with
  no sections, a table offset of 0 or past the end, type EXEC and the file
  cut at 600h; 27h, 29h and 40h on the 32-bit one. 0 opens as ELF. HIEW
  does not read a big-endian ELF as ELF and shows no alert.
- `Symbol section %d load failed` for a little-endian ELF whose
  `e_shentsize` is 0 or the class's entry size; 0 reads the table with the
  class's size (the 64-bit file with 0, cut at 600h, shows it for section
  4). For each
  section in table order of type `SHT_RELA` or `SHT_REL` with a nonzero
  `sh_info`, HIEW loads its symbol table, the section `sh_link` names, or
  section 0 when the relocation section is empty or starts past the end of
  the file, then that table's string table. A table fails when its index is
  not below the section count, its size is zero, or it starts at or past
  the end of the file; one that ends past it loads. The number is the
  symbol table's. Only the first failure shows. Measured: the 64-bit file
  cut at 600h, 620h and 640h shows it for section 4, cuts at 5C0h, 5E0h,
  680h, 700h and 740h do not.
- `SymTbl: not enough memory` and `StrTbl: not enough memory`, before
  `Symbol section %d load failed`: the low 32 bits of the table's size plus
  2 exceed 16 MiB (1000000h), with a 32-bit sum that wraps.
- `Segment table: Read error`: an NE header that declares segments (the
  word at 1Ch) whose last 8-byte row, at the header plus the word at 22h,
  starts at or past the end of the file. HIEW then reads the file as MZ.
- `LoadCommands not enough memory`: a little-endian thin Mach-O whose
  `sizeofcmds` plus 2 exceeds 16 MiB in 32 bits (FFFFFFh shows it, FFFFFEh
  and FFFFFFFEh do not).
- `LC index %d out sizeofcmds`: walking at most `ncmds` commands from the
  end of the header, HIEW stops at a command whose 8-byte header does not
  fit in `sizeofcmds` or whose size is zero, and alerts at the first one
  whose end, in 32 bits, is past `sizeofcmds`. `sizeofcmds` FFFFFFFEh and
  FFFFFFFFh wrap its buffer to a byte or two, so command 0 alerts. HIEW does
  not compare `sizeofcmds` with the file (10000h opens without an alert).
  After index 0 HIEW shows the raw view, after a later index the Mach-O
  window.
- `FatArch: not enough memory`: a file starting with `CAFEBABE` whose member
  count times 20 plus 2 exceeds 16 MiB in 32 bits (CCCCDh, D0000h,
  7FFFFFFFh and FFFFFFFEh show it, CCCCCh does not). HIEW then shows the raw
  view.

On Enter in its member table of a universal file, HIEW reads the member
and alerts in this order:

- `Offset out file` when the member's offset plus 80h reaches the end of the
  file (the 3000h-byte file: 2F80h alerts, 2F7Fh does not); the size plays
  no part. The table stays.
- `Macho magic %08X is not support` when the four bytes there, read as a
  little-endian double word, are not FEEDFACEh or FEEDFACFh: zero, the
  universal magic, a byte off a header, and a big-endian header
  (`CFFAEDFE`). HIEW then shows the raw view.
- `Macho cputype %08X is not support` for any CPU but x86 and x86-64, taken
  from the member's header and not from the table row: ARM (0000000Ch),
  ARM64 (0100000Ch), ARM64_32 (0200000Ch) and PowerPC (00000012h).
- The thin file's load command alerts, for the member.

`nfat_arch out rows` shows on opening a universal file with more members
than the screen has rows minus 8 (17 at 80×25).

Hiewbie shows `Sections count strange` under the same condition, in the same
cells over a blank screen with only the file name on the title row, and
closes it on any key ([HDR-08](../ux-deviations.md#hdr-08), approved). It
shows the alert again after ReLoad over the cleared view and not after
ReRead. It then shows the strict parser's message about a header it
refused on the status row, where HIEW shows nothing. The other alerts
follow the same rule, in HIEW's order and with HIEW's progress windows
([HDR-09](../ux-deviations.md#hdr-09) to
[HDR-23](../ux-deviations.md#hdr-23)); after the last one the status row
gives the strict parser's message, else the parser's message about the
first table an alert names. On Enter in a universal member table hiewbie
shows `Offset out file` and `Macho magic %08X is not support` for a member
without a Mach-O magic, and no alert for a member it reads
([MACHO-04](../ux-deviations.md#macho-04) to
[MACHO-07](../ux-deviations.md#macho-07)). Its alerts on opening matched
HIEW's on all 477 captured files, each up to the first alert that hiewbie
does not show on opening: `nfat_arch out rows`
([MACHO-07](../ux-deviations.md#macho-07)) and the alerts on Enter,
compared next. On Enter they matched on 95 of 109 universal captures. The other 14
are files that HIEW reads as raw data and hiewbie as universal
([MACHO-03](../ux-deviations.md#macho-03)); there hiewbie shows the Enter
alert that HIEW's rule gives for the member.

### Branches without a virtual address

Licensed HIEW 8.63 ran on Windows at 80×25 on 2026-12-23 with generated
relocatable ELF files for x86-32, x86-64 and ARM and with a PE32+ file that had
code after its last section.

- Every direct branch ended with ` --X` and had no key. `1` did nothing.
- The target was a file offset with nine digits, `jmps         000000088 --X`.
  In x86-64 a target above 4 GiB had sixteen, ``jz FFFFFFFF`FFFFFFA4 --X``. In
  the PE file a target in a section showed its virtual address,
  ``jmp         .00000001`800031E9 --X``.
- Edit showed the same address without the mark.
- F6 answered `Target not found`.

Size prefixes and far addresses, in linked ELF files and in a raw file that
HIEW opened as x86-16:

| Mode | Bytes | Row |
| --- | --- | --- |
| x86-16 | `66EBF0` | `jmps  000000014 --↑1` |
| x86-16 | `66E8F0FFFFFF` | `call  00000001A --↑2` |
| x86-16 | `67E2F0` | `loop  000000030 --↑7` |
| x86-16 | `9A34127856` | `callf  05678:01234 --X` |
| x86-16 | `66EA78563412CDAB` | `jmpf  0ABCD:012345678 --X` |
| x86-32 | `66EBF0` | `jmps  000011F4` |
| x86-32 | `660F841000` | `jz  00001221` |
| x86-32 | `67E2F0` | `loop  .00040120A --↑1` |
| x86-32 | `9A800000002300` | `callf  00023:00080` |
| x86-64 | `66EBF0` | `jmps  .0004011F4 --↑1` |
| x86-64 | `66E8F0FF` | `call  .0004011F8 --↑2` |

In x86-32 a target that prefix 66 cuts to 16 bits had eight digits, no mark and
no key. In x86-64 HIEW read a 16-bit displacement after prefix 66. hiewbie
follows the Intel manual, where the prefix is ignored and the displacement has
32 bits.

### COFF object files

Licensed HIEW 8.63 ran on Windows at 80×25 on 2026-12-24 with four generated COFF
object files, for x86-32, x86-64, ARM and ARM64. It recognized none of them. Each
opened as a raw file with eight-digit offsets. Decode started in x86-16, and `1`
and F12 did nothing there. F8 opened the window for a raw MZ header, which showed
the machine number in the row `Signature`, as in `8664`.

### Mach-O object files

Licensed HIEW 8.63 ran on Windows at 80×25 and 100×35 on 2026-12-26 with a
generated Mach-O object file for x86-64. Its code calls a label of the same
section without a relocation, the function `_g` of the file and the function
`_ext` of another file. The bytes of both calls with a relocation were
`E8 00 00 00 00`.

- HIEW recognized the file, and the title showed `M64` with addresses from zero.
- The rows were `call .000000012 --↓1` for the label, `call .00000000A --↓2` for
  `_g` and `call .00000000F --↓3` for `_ext`. The last two targets are the next
  instructions. HIEW did not use the relocations.
- `2` and `3` went to these next instructions.
- The row of `_g` had the name in place of its address.
- F6 at the label found the first call. F6 at `_g` answered `Target not found`.
- Edit showed file offsets without marks, `call 000000142`.

HIEW 8.63 does not read Mach-O files for ARM64.

### Branches in 16-bit code behind 64 KiB

On December 26, 2026, a registered session opened a generated raw file of 128 KiB in
Decode with the 16-bit decoder, at 80×25 and at 100×35. HIEW keeps a 16-bit displacement
inside the 64 KiB of the file that the instruction is in. It counts a displacement of 8
bits, and one of 32 bits after the prefix 66, from the next instruction:

| Offset and bytes | View | Edit |
| --- | --- | --- |
| `1F000` `E9 10 00` | `jmp 00001F013 --↓1` | `jmp 00001F013` |
| `1F003` `75 10` | `jnz 00001F015 --↓2` | `jnz 00001F015` |
| `1F005` `E8 00 10` | `call 000010008 --↑3` | `call 000020008` |
| `1F008` `E8 00 30` | `call 00001200B --↑4` | `call 00002200B` |
| `1F00B` `E2 F0` | `loop 00001EFFD --↑5` | `loop 00001EFFD` |
| `1F00D` `66 E9 10 00 00 00` | `jmp 00001F023 --↓6` | `jmp 00001F023` |
| `1F013` `E9 00 80` | `jmp 000017016 --↑7` | `jmp 000017016` |
| `FFFA` `E9 10 00` | `jmp 00000000D --↑1` | `jmp 00001000D` |
| `FFFD` `EB 10` | `jmps 00001000F --↓2` | `jmps 00001000F` |
| `FFFF` `74 05` | `jz 000010006 --↓3` | `jz 000010006` |
| `10001` `E8 F0 FF` | `call 00001FFF4 --↓4` | `call 00000FFF4` |

Edit counts each displacement from the next instruction, so three of its numbers differ
from the ones of the view. hiewbie has the numbers of the view in both, see
[DEC-37](../ux-deviations.md#dec-37).

### Highlighted text in Decode

The licensed Windows copy replayed Alt+L on a generated PE32 file at 80×25 on
2027-01-01 ([#1791](https://github.com/stokaro/hiewbie/issues/1791)). The author's
[tip](https://eugenys.blogspot.com/2011/05/code-highlight.html) names the key for a stack
variable such as `[ebp][8]`.

- In Decode, Alt+L opens the window ` Enter highlight code ` with one field of 20
  characters. In Hex the key does nothing.
- After Enter, each place on the screen with this text has the background 8 (gray). The
  color of the letters stays.
- The text is found in mnemonics, operands and comments, also inside a word and
  without regard to letter case. `eb` marks a part of `ebp`. Addresses and instruction
  bytes are never marked.
- The highlight stays after a movement, through Text and Hex, and in Edit.
- Alt+L again shows the old text. The first typed letter replaces it. Esc keeps the
  highlight, and Enter with an empty field removes it.

### Scrolling up in x86 Decode

For [#1147](https://github.com/stokaro/hiewbie/issues/1147), the Windows
comparison opened a 21,602,816-byte x64 hiewbie executable with the
reported INI settings. Its size, mapped addresses, and sampled bytes
matched the recording. Decode showed up to 15 opcode bytes.
After Ctrl+End at 120×30, 26 presses of Up reached the first row.
The next press revealed the following addresses. Each column lists the
first three rows in order.

| Before scrolling | HIEW 8.63 | hiewbie at `d97b68de` |
| --- | --- | --- |
| `14149F7CA` | `14149F7C8` | `14149F7C9` |
| `14149F7CC` | `14149F7CA` | `14149F7CB` |
| `14149F7CE` | `14149F7CC` | `14149F7CD` |

With 415 Up key-down events, the previous top row became the second row
on all 389 scrolls in the original and on 88 in hiewbie at `d97b68de`.
A second comparison used the 21,847,040-byte x64 build of `d97b68de` as
the input. HIEW kept the row on all 389 scrolls and hiewbie on six.
Separate key-down and key-up pairs 120 ms apart gave the same first
transition. These are console buffer measurements on Windows Server Core
under Hyper-V. They establish the row changes, without measuring pixel
flicker in the Windows 10 terminal used for the report.

The original can also change alignment. For a reproducible control, use
raw x86-16, Ctrl+End and Up until the first displayed row moves. The table
gives hexadecimal offsets. Each pair is the new first and second row.

| Generated bytes | Window | Old top | After Up in HIEW 8.63 |
| --- | --- | --- | --- |
| 900 copies of `CD 21` | 80×25 | 6DC | 6DB, 6DD |
| Same | 100×35 | 6C8 | 6C7, 6C9 |
| Same | 120×30 | 6D1 | 6CF, 6D1 |
| 600 copies of `83 C0 01` | 80×25 | 6C6 | 6C3, 6C6 |
| Same | 100×35 | 6A8 | 6A5, 6A8 |
| Same | 120×30 | 6B7 | 6B4, 6B7 |
| 1,800 NOPs | 80×25 | 5BD | 5AE, 5BD |

Hiewbie uses the same bounded forward pass as for [x86 viewport
placement](../architecture.md#6-frontend-behavior). The corrected core
matched the first two addresses in all 3,483 measured transitions.

- The first executable accounted for 1,684 scrolls at 120×30 in a single
  run. Seven shorter runs at 80×25, 100×35 and 120 columns with 25, 26,
  29, 30 and 31 lines contributed another 912. The second executable
  contributed 389 at 120×30.
- The eight generated files at three sizes accounted for 498. The other
  raw inputs were 1,800 zeros, the same bytes after a single `93`, 360
  copies of `B8 12 34 56 78`, 201 copies of `41 33 C0 83 C0 01 C3 CD 21`
  and `B8 01 00 00 00` followed by one `C3` per body row.

The counts include repeated sequences and exclude movement within the
page. A macOS ARM64 PTY replay also checked 389 shifts of all 27 retained
addresses for each executable and unchanged bytes and modification time.
The [native tests](../../crates/hiewbie/src/terminal/tests.rs) reproduce
the PE32+ tail and raw rows with generated data. The [core tests](../../crates/hiewbie-core/src/analysis_tests.rs)
also count source reads during Up. A page of 28 rows can require decoding
420 single-byte instructions. One read supplies the lookbehind on a
contiguous source. At most 14 final instruction starts can need additional
bytes beyond it. The tests repeat the walk with an overwrite, Undo and
Redo to check that each command sees the current document.
The [PTY test](../../scripts/pty_smoke.py)
replays the three-byte case in `decode_eof_context`. The [web session
test](../../crates/hiewbie-web/src/session.rs) checks the selected byte
and two visible rows. A different start in a repeated pattern can give
a different valid instruction stream. Use `/` to resynchronize at a chosen
byte.

### Pages in Decode

For [#1554](https://github.com/stokaro/hiewbie/issues/1554), registered HIEW
8.63 paged through two raw files in x86-16 at 80×25, which shows 23 rows. The
first file holds 400 copies of `55 8B EC B8 01 02 03 04 5D C3`. The second
holds 4,096 bytes of Python's `random.Random(1479).randrange(256)`. F5 with
`50A` opened the first row of each table. Offsets are hexadecimal.

| File | Top | Page Up | Page Up | Page Up | Page Down |
| --- | --- | --- | --- | --- | --- |
| Copies | 4F7 | 4D1, cursor 4F6 | 4AC, cursor 4CF | 486, cursor 4A9 | 4AC, cursor 4AC |
| Random | 4EF | 4B8, cursor 4EC | 480, cursor 4B4 | 450, cursor 47E | 480, cursor 480 |

Page Up shows the 23 whole rows that end right before the old first row and
selects the last of them. The row of the cursor makes no difference. With less
than a page above, the first page of the file appears with the cursor on its
last row: 26 and 38 from the tops 1D and 16. From the first page, Page Up
selects offset 0.

Page Down starts with the row after the screen and selects it. When the last
page is on the screen, the top stays and the cursor goes to the last row, F9F
and FFF.

The [native test](../../crates/hiewbie/src/terminal/macros_tests.rs)
`page_up_in_decode_shows_the_page_above_the_window_like_hiew` and the core test
`a_page_of_decode_ends_before_the_window_like_hiew` repeat both tables.

### DOS MZ Decode assembly

In licensed HIEW 8.63 at 80×25, a generated MZ file starts in Decode at file
offset `74h` with a far CALL and one relocation on its segment word. The
operand reads `callf 00001:00004` and has a numbered destination. F6 at that
instruction reports `Target not found` for the caller address. F3 then Tab
opens the assembly input. The matching generated MZ with a near jump and no
relocations also opens it, with the displayed branch destination `7Ah`.
The sampled Decode and Help commands offer no direct jump to the CALL's
relocation record.

On that CALL, the first `n`, `5`, period or space replaced the entire
instruction in a fresh input. Right at the end followed by `x` appended
`x`. Left followed by `x` replaced the last character. Home then Del
removed just the first character. Del alone at the initial caret position
kept the input intact, and the next character went at the end.

On the same generated far CALL, typing `n`, `o`, `p` and pressing Enter
in the assembly input wrote `90` at `74h` and advanced to `75h` without
a relocation prompt. The trailing bytes `04 00 01 00` remained visible.

In a second generated MZ file with a 64-byte header and initial CS of
`0003h`, the relocated far CALL at file offset `10074h` lies beyond the
initial code segment. HIEW 8.63 opened the assembly input there. In two
separate edits, `nop` produced `90` and `jmp 1007A` produced `E9 03 00`.

### Relocated digits in Hex and Decode

On Windows at 80×25, the licensed HIEW 8.63 console used attribute `1Bh`
for ordinary hex digits and `13h` for relocated digits. A selected byte
in view mode used `71h`. F3 retained the relocation colors in edit mode.
For the generated MZ far CALL at `74h`, Hex and Decode showed the final
two bytes of `9A 04 00 01 00` in dark cyan. In Decode the PE32 sample
`B8 B0 10 40 00` used that color on the four address bytes. The PE32+
sample `48 B8 B0 10 40 00 00 00 00 00` used it on all eight address bytes.

### x86 reference search

On a generated raw x86-32 file, F6 searched from the beginning for the address
at the cursor and selected the first referring instruction. From Hex it opened
Decode on a hit. Ctrl+F6 advanced to subsequent hits in file order. By default
it ignored a branch encoding inside a MOV immediate. After Alt+F9 it also found
that bytewise candidate. The PE32+ fixture returned near branches, RIP-relative
memory operands, and a literal virtual address. After a miss, the dialog
showed `Target not found`. Dismissing it restored the preceding address.

After three raw hits, repeated Backspace and 0 started with the current hit and
cycled backwards through the two earlier hits. The cycle returned to the
latest hit without stopping at the original target.

On a generated raw file with short jumps at `20h` and `58h` to `80h`,
both the registered HIEW 8.63 and hiewbie Windows consoles showed the
referring row after F6 and Ctrl+F6. The first `0` stayed on the latest
result at `58h`. The next `0` returned to the visible jump at `20h`.

On the generated NE far CALL fixture, registered HIEW 8.63 at 100x25 found
`.00010004` with F6 from `.00020004`. Ctrl+F6 showed `Target not found`.
Hiewbie also finds `.00010004` with F6 and offers the stored 16:16 operand
as a separate Hex result on continuation. The two results have distinct
source offsets and the same NE destination.

On a generated NE near-pointer fixture, registered HIEW 8.63 at 100x25
decoded the CS-relative word CALL at `.00010004` and dword JMP at
`.00010010` without branch labels. F6 reported no match from either stored
slot or either code destination. Hiewbie on the same Windows console
showed both labels and selected the referring instruction for all four
queries. Ctrl+F6 from the JMP destination continued to the stored offset32
slot at `.0001001A` in Hex and identified the physical fixup record.

On generated DOS MZ files, HIEW 8.63 showed physical offsets. With the
16-bit decoder selected, it displayed the CS-relative near call without a
jump label. F6 reported no match when queried from the stored pointer slot
or the code destination in the sampled fixtures. Hiewbie uses the DOS
load-module mapping and can search either address when the corresponding
bytes and active CS are known.

Generated NE, LE, LX and DOS MZ fixtures at 80×25, after Enter, F8 and F5
Entry, showed HIEW's Decode titles `a16  NE.00010004`, `a32  LE.00010010` and
`a32  LX.00010010`, with the decoder and the position each right-aligned in
13 cells. The DOS Decode title read `a16     00000074`, and the DOS Hex title
showed only the offset, with no format tag. HIEW wrote nothing on the bottom
row after F5 Entry. Hiewbie wrote `a16  NE         .00010004` and reported
the move on the bottom row of Decode until
`dos_ne_le_and_lx_titles_and_entry_match_hiew`. It keeps `MZ` and the
load-module address in the DOS titles ([DOS-02](../ux-deviations.md#dos-02)), and the owner approved the other differences there as [ARM-10](../ux-deviations.md#arm-10) to [LX-01](../ux-deviations.md#lx-01).

[Windows reference observations](../evidence/hiew-8.63-windows-references.json)

### Display base

For H17, the supplied English and Russian manuals describe a constant added to
displayed addresses and jumps. The current-position form takes a target after
`*`. Two Ctrl+F5 presses target zero. The Russian manual points to the feature
for presenting a COM file at 0100h. The contextual `[Base]` help describes
confirming and canceling the input.

At 80 by 25, Ctrl+F5 opened an 18-by-12 cyan panel with an inset double
black frame and eight preset rows. The
registered HIEW 8.63 panel included `[x]` in its top-right corner. Enter
applied the selected value. Typing replaced the selected preset, and
accepting it moved the next selection down one row. Escape first discarded
the draft and then closed the list. At raw offset 10h, typing `*95` shifted
the first row to 85h and kept the cursor on the same byte. In the registered
run the displacement survived Hex and Decode transitions. Switching to
another argument and returning reset the displacement and all eight presets.

The [paired Base replay](../evidence/hiew-8.63-windows-modal-help.json)
selected physical offset 6h. HIEW's second Ctrl+F5 or typed `*0` gave that
byte display address zero and put `-00000006` on the first row. Pressing plain
F5 inside Base left the preset list open in this run. Hiewbie's This action
gave the same zero address through F1, Space, and the known physical
bindings. Dismissing Help restored the prior preset draft and caret.

A [registered Base footer replay](../evidence/hiew-8.63-windows-base-footer.json)
at 80×25 held and released Ctrl separately. The preset list showed F1 Help
with no modifier and F5 This with Ctrl held. F1 on the list reported that
the Help companion was unavailable. The preset input showed no plain Help label and no
This label with or without Ctrl. F1 left the draft and caret unchanged.
Hiewbie exposes its own Help in both states. The list retains plain F5 This,
and the Ctrl layer and Help show Ctrl+F5 This in both states.

The registered and demo builds interpreted Goto in displayed addresses
with Base active. At displacement 85h, Goto 85h selected raw offset zero
and Goto 95h selected raw offset 10h. `+5` and `-5` moved relative to the
cursor. A negative displacement of 8h made Goto `0` select file offset 8h.
In a generated PE32+ image, `*95` at physical offset 200h showed address 95h,
and Goto `A5` selected physical offset 210h. With displacement `100`, Goto
`310` selected the same offset, while dotted `.140001110` still selected
physical offset 310h through the PE mapping. The title marked Base with a
signed address and the Hex rows switched from dotted VAs to displaced file
offsets.

With a registered PE32+ image in Hex and Decode, applying Base selected
file-offset display. Alt+F1 switched to virtual addresses and hid Base.
Another Alt+F1 restored the same displacement. While it was hidden,
unsigned Goto still applied the saved displacement. With Base `100h`,
Goto `210h` selected header byte `110h`, displayed as `.140000110`.
Applying a preset again, including zero, selected file-offset display.
Alt+F1 had no effect on a flat file with no mapped addresses.
Across the paired Base, Global, Backspace, and Hex Search runs, the title
address and first data row matched in all 124 compared frames over 19
scenarios. Both editors preserved the fixture bytes and modification times.

Candidate tests exercise the interactive projection in raw files and PE,
including rejection before moving the cursor and preservation of the decoder
and actual branch targets. Preset recall reapplies the resolved displacement
at any cursor position. The [native Base recording](../evidence/native-display-base.cast)
shows the earlier preset and anchoring workflow. On Windows Server Core
10.0.20348.5499, a native x64 console run of candidate `87dc62e` reproduced
the raw and PE32+ title addresses after unsigned, relative, and dotted Goto
at 80×25. It verified that the file bytes and modification time were unchanged
and that exiting restored the primary console. A paired 80×25 replay compared
all glyphs and DOS attributes inside the compact 18×12 Base panel and the
PE32+ 27×12 panel, including the selected preset and the close control. All
216 compact cells and 324 wide cells matched. The wide panel starts with
split 64-bit zero presets. The shadow preserves the underlying glyphs.
A [paired replay with the Help companion](../evidence/hiew-8.63-windows-base-caret.json)
measured the compact and PE32+ layouts at 80×25 and 100×35. At raw offset 06h
and mapped PE32+ file offset 240h, both editors opened list Help and restored
the list on Escape. The top border and draft caret coordinates matched in
all four cases. The ConPTY stream showed a visible caret inside the draft
and a hidden caret on the list and after cancellation. HIEW kept the draft
unchanged on F1. Hiewbie opened contextual Help through F1 and Ctrl+G, hid
the caret while Help was open, and restored the exact draft and caret on
Escape. Discarding the draft and closing Base recovered the original cursor
and top row in both editors. File bytes and modification times were unchanged.

### Navigation state is richer than a single cursor

HIEW keeps up to eight screen bookmarks per Text, Hex, and Decode view. A
diamond marks the active slot in the title, and digits mark the other occupied
slots. `+` uses the first vacant slot and leaves all slots alone when full.
Repeated saves at the same address can fill distinct slots. `-` restores the
active slot, Alt+1 through Alt+8 select an occupied slot, and Alt+Minus removes
the current slot without renumbering. Alt+0 empties all three views.

The observed Hex restore recovers the saved position and viewport. Text restores
the horizontal scroll while keeping the current wrapping choice. Decode restores
saved bitness as an explicit selection. In the observed argument-switching
sequence, returning to a previously open file started with empty bookmark slots.

[Paired Windows observations](../evidence/hiew-8.63-windows-bookmarks.json)

HIEW documents view Backspace after Goto, find, and code reference
(`hiew8.hlp`, `[Bookmark]`, line 144). Edit Backspace is documented
separately at line 337. The numbered screen slots in `hiew_en.txt` lines
211–217 have their own keys.

In the registered Windows build, Backspace cycles through saved Goto origins
and Search hits. After Goto `10`, `100`, and `280`, Backspace returns to `100`,
`10`, and `0`, then starts at `100` again. Following a branch participates in
the same cycle. A new search and a repeat remember their hits. The first
Backspace after a hit can therefore leave the cursor in place before cycling
to earlier positions. Repeated positions are coalesced in the observed Hex
scenarios. A rejected or canceled Goto leaves the cycle intact. The saved Hex
position includes the first visible row.
[Registered navigation history observations](../evidence/hiew-8.63-windows-navigation-history.json)

In additional registered console runs at 80×25 and 100×35, the first
Goto after `/Oh=40` saved `40h` as its sole origin. Repeated Backspace
never added an earlier visit at zero. Changing Base to `200h` before
returning displayed that same file offset as `+00000240`. With a generated
PE32+ image, changing Global with Alt+F1 after a Goto kept the latest
address display on Backspace in either direction. A nonzero Base and
Global change the display of the returned physical position.

Hiewbie restores the cursor, viewport, mode, and interpretation from its
cycle of successful Goto origins, literal search hits, branch origins, and
executable metadata jumps. It retains up to 256 positions per document and
invalidates them after byte or image changes. The [Windows reference replay](../evidence/hiew-8.63-windows-references.json)
observed both Backspace and `0` cycling among references in Decode. Hiewbie
preserves that cycle and also lets Backspace recover the original reference
target and viewport after switching back to Hex. The native regression
checks both paths together with Goto and Search. Core regressions cover
wrapping, duplicate coalescing, inserting an origin inside the cycle, and
search continuation after mixed Goto and Search returns. A native x64 Windows
console replay matched the registered Goto and Goto/Search cycles, the Code
branch sequence, the custom JumpTable returns, and the restored first Hex row
at `450h`. The macOS PTY replay checks cross-mode viewports and preserves the
source bytes and timestamp. Generated ELF and Mach-O files also verify
return from symbol and entry jumps and invalidation on a member change.
The Mach-O PTY verifies that physical byte search still resumes from its
previous hit across a member change, with hits on both sides of that boundary.

A paired Windows console replay at 80×25 used a generated second Mach-O32
member starting at `200h`. HIEW 8.63 offered the two members at startup.
After choosing the second, both editors found the first byte pattern at
`260h`, saved Hex slot one, opened the other argument with Ctrl+F12, and
returned to `260h` through Tab. Shift+F7 resumed at `290h`, and Alt+1 restored
`260h`. In HIEW, Header → GoHdr then reached the second member's header at
`200h`. Hiewbie confirmed member index 1 in the header after Tab. Both runs
preserved the generated files and their modification times. The independent
hiewbie macOS PTY replay covers the same return, and the mapped fixture test
asserts the Decode viewport, virtual address, and separate Hex and Decode slots.

A [paired mapped PE replay](../evidence/hiew-8.63-windows-mixed-navigation.json)
at 80×25 combines Goto, a branch, F6, Ctrl+F6, Hex byte search, bookmarks,
and a file switch. Both editors show the reference hit on row 12 in all ten
measured frames. Hiewbie restores each first visible row through the cycle.
The initial candidate began one byte later for the second hit in the header.
Both editors resume the Hex query from the previous hit after moving the
cursor with Goto. After returning to the first file through Tab, HIEW restores
the Hex bookmark and resumes the accepted query. In the [follow-up paired
replay](../evidence/hiew-8.63-windows-file-visits.json), hiewbie restores the
same bookmark, resumes at the same third search hit, and recalls the same
bookmark viewport with both JumpTable settings. If a replacement has the
same bytes and last-write time at the old path, hiewbie detects the different
file identity and opens it with fresh transient slots and no accepted query.

The [paired Hex placement replay](../evidence/hiew-8.63-windows-hex-reference-placement.json)
checks the first row and selected address after switching to Hex from a
Decode reference. Both editors center the reference on the Hex page,
including after a subsequent reference or an immediate visit to Text. Goto
to the same byte, movement away and back, and canceling F4 restore ordinary
mode placement. The candidate matched all eight final Hex frames.

A [follow-up paired Decode replay](../evidence/hiew-8.63-windows-decode-context.json)
checks the earlier header boundary at the second hit and padding before the
late reference. Both editors agree on the reference row and first Decode
row, including when the search starts in Hex. At 80×25 and 100×35, the
generated padding runs exercise Goto with the start of the run inside and
outside the lookbehind. For all 56 Goto frames, both editors put the selected
byte and first displayed row at the same addresses. The eight transitions
to Hex keep their measured placement.

[Native navigation return recording](../evidence/native-navigation-return.cast)

HIEW documents an INI JumpTable whose first key returns and whose remaining
keys label Decode destinations in order. The supplied example uses 0, followed
by 1–9 and A–Z. The Russian manual also describes matching Cyrillic keys to their
QWERTY equivalents (`hiew_en.txt` lines 220–227, `hiew_ru.txt` lines 224–238,
and `hiew8.ini` lines 35–37). The bundled INI documentation specifies
`/INI=PATH` and describes probing the working directory first.

In the registered Windows build, the generated fixture and `ZQS` table label
the first two branches Q and S. Q followed the first branch. Both Z and
Backspace returned to its origin. Hiewbie also accepts Ы for the configured
S label. The native PTY also rejects a duplicate-key table, displays the
configuration error, and follows and returns from a mapped PE branch using
the default labels. With the duplicate `ZQQ` table, registered HIEW accepts
`Q` for the first branch and returns on `Z`. Hiewbie keeps the validated
fallback to avoid ambiguous key dispatch.
[Native JumpTable recording](../evidence/native-jump-table.cast)

Windows console observations at 80x25 confirmed OffTbl, GoCurs, and Jump
using generated raw and PE32+ files. OffTbl opened a 41-column double border
with 17 visible rows. It read dwords in the raw fixture and qwords in PE32+.
At EOF it displayed the last complete values at the cursor's stride. Enter
navigated to the selected row's stored value in the current Hex or Code view.
GoCurs showed paired Hex and Code destinations for each width in a 29-column
double frame. The PE32+ word value 1040h was interpreted as an RVA and the
qword 140001040h as a full VA. The dword 40001040h and the word 0240h both
raised an out-of-file message. The latter was a valid file offset on the
fixture. In Hex, Jump showed five choices in a 14-column double frame. Its
unsigned byte F0h at file offset 80h reached 170h. Choosing the wider FFF0h
left the cursor at 80h and showed an out-of-file message.

The Windows replay checks the candidate process identity before capturing
the raw OffTbl, raw and PE32+ GoCurs, and raw Jump frames. The paired cells
cover borders, row text, and color attributes. In OffTbl, Backspace
at a different row moved to that row's source offset, while Escape kept the
original cursor. Hiewbie uses its bounded return history for successful
selections and rejects partial reads.

The [offset picker pointer replay](../evidence/hiew-8.63-windows-offset-pointer.json)
checks selected and adjacent rows on generated PE32 and PE32+ in Windows
ConPTY at 80×25 and 100×35. Click selects the row. Double-click follows the
checked destination in GoCurs and Jump. OffTbl keeps the selected row for
Enter or Backspace. OffTbl keeps the final complete pointer available when
the source ends with a partial value. Escape and Backspace restore the
earlier cursor and first document row in the measured workflows.

The [OffTbl Help replay](../evidence/hiew-8.63-windows-offset-help.json)
compares both editors on generated raw pointers at 80×25. Each shows Help
as the only labeled function key and restores its selected table after F1
and Escape. Backspace then opens the selected pointer's source at 04h,
preserving the bytes and modification time. Ctrl+G reproduces F1 and Escape
in hiewbie. The candidate inventory also covers GoCurs and Jump. Mouse
interactions and pointer widths for additional formats remain unverified.
See [#373](https://github.com/stokaro/hiewbie/issues/373).

### H16 Goto address forms

The Windows PE32 and PE32+ replays resolved `.20` to header byte 20h,
even with the cursor in a section, and `.1040` to section byte 240h.
The full dotted VA reached the same byte. PE32+ rejected the low 32 bits
of its full VA. Alt+F1 switched the Hex and Decode addresses to file
offsets, including the checked direct branch destination in Decode.
It kept that presentation when entering Text, where pressing Alt+F1
had no effect. Both dotted Goto forms worked in file-offset display.
GoCurs in file-offset display followed the word 0240h directly as an offset.

The manual also describes a current-section interpretation based on object
alignment. The [paired alignment replay](../evidence/hiew-8.63-windows-pe-goto-alignment.json)
used generated PE32 and PE32+ images with `1000h` section alignment and two
sections large enough to contain offset `400h`. In registered 8.63, `.400`
was out of file from both sections, including in Decode with virtual addresses
shown. `.20` reached the header. `.1040` and `.2040` reached their mapped
sections, and full VAs reached the same bytes. Hiewbie matches those results.

The explicit hiewbie form `..400` reached file offset `600h` from `.text`
and `E00h` from `.data`. HIEW rejected that syntax in the measured contexts.
After dismissing each rejection, both editors showed the prior selected address
and all 23 prior body rows. The replay stayed in view mode and preserved the
fixture bytes and modification times. In the PE32+ Decode `.2040` case, the
cursor address matched and hiewbie's first visible address was one byte earlier.
The native PTY regression also checks refusal past a section boundary, in
zero-fill memory, and from the file overlay.

[Native PE Goto recording](../evidence/native-pe-goto.cast)

### Preserve contextual and version-specific scope

F8 in Text selects a display table. In Hex and Decode, F8 opens executable
information. The documented XLT 5.40 format has separate output, input, and
case maps. A registered 8.63 Windows console replay at 80×25 and 100×25
used two generated records whose three maps differed. Both editors displayed
the selected output glyphs, encoded typed characters through the input map,
applied the case map from ASCII, and compared exact bytes from Hex. Tab
retained the original byte even for glyphs shared by two source bytes.
F3 had no binding in the registered XLT prompt. The Hex field provided
exact matching.

After confirming a new table in HIEW, F7 displayed the previous raw byte
`80` as `Z` under the new table and as `Ç` under As Is on CP437. The input
map of the new table still applied to newly typed characters. Hiewbie
follows this prefill behavior for XLT and losslessly representable As Is
queries. Explicit Page Down history recall in hiewbie checks the recorded
translation table. HIEW moved the selected offset to the start of the visible
Text data. The [controlled repeat](../evidence/binary-table-editing.md#text-search-across-a-table-change)
distinguishes changing the glyphs from changing the comparison map.
With two bytes equivalent under the first map, HIEW found the second
byte after a glyph-only switch and missed when the new map distinguished
them. Hiewbie keeps the [selected offset](../ux-deviations.md#h07-06)
and [repeats with the original case map](../ux-deviations.md#h07-07).

Windows Console captures at 80×25 and 100×30 with zero, two, and fifteen
generated XLT records establish the F8 picker cells. The centered 26-column
cyan panel uses a double frame, a shadow offset two columns right and one row
down, and an 18-cell selection stripe. As Is appears first, followed by the
XLT records in file order, Unicode, and Utf-8. Unavailable function labels
stay visible in gray. Home, End, Page Up, and Page Down move to the
corresponding endpoint. With fifteen XLT records and 25 console rows,
seventeen entries are visible and the unused frame row remains blank.
At 24 console rows, sixteen entries are centered between one blank row
above and one below. All eighteen entries fit at 26 console rows.
F8 Next applies the table following the confirmed table, even if the
highlight has moved. It closes the chooser and wraps from Utf-8 to As Is.
F1 opens the table-specific Help panel. Hiewbie exposes Auto, CP866, and
direct UTF-16LE/BE through Ctrl+F8.

A Windows Console observation at 80×25 with generated XLT records confirmed
the original F9 byte chart. Its 58×21 gray panel has a double frame, a table
name at the top, a 16×16 byte grid labeled in hexadecimal, and a color sample
in the lower border. Left and Right cycle the foreground nibble. Up and Down
cycle the background nibble. The sample keeps its value across openings.
Page Up and Page Down preview adjacent byte tables and stop at the ends.
Closing the chart with Enter or Esc restores the chooser's previous highlight.
F1 opens chart Help over the preview. CP866 also has a chart in Hiewbie's
separate encoding list.

The original F8 selector displays a Unicode OEM table and enables F4 CodePg
and F6 alignment when that entry is highlighted. Windows Console
observations confirmed a five-digit decimal field with a native caret.
Enter applies the number to the staged row, and a second Enter commits the
chooser. Invalid 99999 opens an error and Enter returns to the field.
On the same UTF-16LE input, pages 1251 and 866 emitted distinct best-fit PC
glyphs. Page 65001 displayed the UTF-8 output bytes through the PC console
glyph map, including all three bytes of the source BOM. The captured
65001 frame left the last fixture line blank. Hiewbie lays out all three
source lines. The odd profile advanced the origin to byte 1 of a generated
file with a single-byte prefix.

A Windows ConPTY CodePg run used the generated UTF-16LE fixture and a
clipboard containing `1251`. Shift+Insert populated the field. The Ctrl+V
key record cleared the initial digit without inserting the clipboard text.
Page Down over a typed value opened a separate overlay. Enter returned to the
field, and the next Enter staged `1251` in the table picker. Reopening
the field before and after applying the table showed `1251`. Source bytes
and modification time were unchanged when checked in the session.

Direct console capture at 80×25 and 100×30 identified the overlay as a
48×5 red notice that reads `No history exists`. HIEW showed it both before
applying the draft and after reopening the field with `1251` applied. Enter,
Esc, and Down dismissed the notice and left the draft unchanged. Hiewbie
uses the same alert and retains the applied value as the next preset. All 13
paired input frames and four notice frames matched panel glyphs, attributes,
and shadow attributes. The active input caret cells also matched.

The [paired ANSI and OEM replay](../evidence/hiew-8.63-windows-unicode-codepg-aliases.json)
measured Windows system OEM/ANSI pairs 437/1252 and 866/1251, each with
console input and output pages 437 and 866. CodePg `0` staged `ANSI` and
matched the corresponding explicit ANSI conversion. CodePg `1` staged `OEM`
and matched the corresponding explicit OEM conversion and the initial
Unicode OEM selection. Both editors projected converted output bytes through
the system OEM glyph map in every configuration. All 32 measured body rows
and 28 chooser labels or rejection notices matched in the verified build.

Hiewbie uses bundled ICU conversions and portable CP437/CP1252 aliases off
Windows or when a system page has no bundled conversion. CP437 glyphs provide
the fallback when the system has no supported single-byte OEM glyph map. The
direct UTF-16LE and UTF-16BE profiles retain Unicode display and raw
malformed-byte fallback. The [Text width corpus](../evidence/text-width-corpus.md)
records the [additional 852/1250 comparison](../evidence/hiew-8.63-windows-unicode-codepg-852.json).
The two editors agreed on the converted rows, staged labels and invalid
page response. Hiewbie scrolls the full chooser when the window is short. The
original rejects the tested 60×14 video mode.
F9 in view opens the file list. The H05 runtime probe used HIEW 8.63 on
Windows Server Core, an eight-byte generated NTFS fixture, and seeded
creation, modification, and access times. F9 in Hex edit wrote the one-byte
change, advanced mtime, and returned directly to view. View Esc restored the
opening mtime and retained the saved byte. View F10 retained the new mtime.
A clean view exit and an edit discarded before exit both retained the
opening mtime with either key. The observed access time varied by the
open/edit/exit path. Creation time stayed fixed.

Hex edit F10 opened a confirmation at offset 3. Confirming with Y wrote the
first three bytes and returned to view. N kept all eight bytes and returned
to edit. Hiewbie stages the confirmed truncation as an undoable transaction
and writes it on F9. The probe measured a single file visit and did not
exercise timestamp effects of switching files.

The bundled `hiew8.hlp` `[HexEdit]` section documents byte/word/dword bit
editing on F4–F6 and dword/qword value editing on Alt+F3/Alt+F4. Its
`[BitsEdit]` section documents F2 inversion, F3 current-bit restore, Backspace
previous-bit restore, and F9 Update. These bindings are author documentation
evidence. Hiewbie's [integer editor contract](../commands.md#bits-and-fixed-width-values)
records the implemented numeric parsing, draft baseline, and separate file save.
The [Windows bit and integer observation](#bit-and-fixed-width-integer-entry)
records the initial active bit, selected numeric syntax, resulting bytes,
and the cancel outcome. [#49](https://github.com/stokaro/hiewbie/issues/49)
records the implemented editors. The remaining paired panel and caret
comparisons belong to `UX-FRM-09` in the qualification table below.

Hiewbie now provides bounded header-context F7 imports and F9 exports for its
implemented PE/ELF/Mach-O tables. N (all parsed symbols) and R (metadata record)
are additive controls. The H21 generated scenarios cover table failures and
file-byte navigation, including import pointer slots and unresolved forwarders.
The paired PE table replay below measures part of the Windows workflow.
Remaining format-specific scope is recorded in
[ADR 0005](../adr/0005-symbol-navigation.md).

Header T now adds a shared [ELF/Mach-O/TE structure list](../format-records.md):
Enter follows a checked target and R follows exact metadata bytes, including
unsupported records. Generated H21 scenarios cover old-thread entry metadata,
high-VM backing, relocation records, stripped TE addresses and raw save/reopen.
[ELF scenarios](../elf-structures.md#verification) add extended indices,
ET_REL versus mapped targets, raw symbol dependencies, RELR bitmap provenance,
and explicit compressed-data limitations in both classes and byte orders.
The [native dialog inventory](native-dialog-functions.md) records hiewbie's
ELF, Mach-O, and TE footer commands and their contextual Help route. The
[TE native replay](../../scripts/pty_smoke.py) executes Entry through Help and
checks the exact saved byte. Closing Help retains the selected relocation.
[#222](https://github.com/stokaro/hiewbie/issues/222) tracks the remaining paired
observations. The shared T control and TE/TE64 labels are hiewbie behavior.

The distribution's `file_id.diz` predates documented Mach-O support (8.51) and
TE support (8.60). Use the manuals, contextual help and release notes together.
Retain older formats, indirect references, instruction-pattern search, assembly
variants, blocks, macros, transforms and extensions in the existing epic.

### Translation table Help on wide consoles

We ran registered HIEW 8.63 in an isolated Windows x64 console (build
20348, Hyper-V, ConPTY) with `KbdFlush=Off`. The generated file contained
80 identical ASCII lines, each ending in CRLF. Starting at offset zero
in Text, we pressed F8, F1, End, Home, Esc, Esc and F10 separately.

The double frame enclosed four Help rows for F4, F6, F8 and F9. The
first row had focus. The coordinates start at zero and the frame sizes
exclude the outer margin and shadow.

| Console | Left | Top | Frame | Selected cells |
| --- | ---: | ---: | ---: | ---: |
| 80×25 | 6 | 10 | 68×6 | 64 |
| 100×35 | 6 | 15 | 88×6 | 84 |
| 160×35 | 6 | 15 | 148×6 | 144 |
| 240×35 | 6 | 15 | 228×6 | 224 |
| 300×35 | 6 | 15 | 288×6 | 284 |

The first Esc returned to the table chooser. The second returned to the
document. The file stayed unchanged. We recorded dimensions and state
transitions only.

In separate Windows x64 runs, the published hiewbie v0.1.0 and the
post-release build with `--hiew-layout` matched those measurements. The
[WIDE-03](../ux-deviations.md#wide-03) frame stops growing at 88 columns.
We also checked hiewbie at 101 and 335 columns. The respective frame
widths changed from 89 and 323 to 88 in the wide layout. These two sizes
have no corresponding HIEW observation here.

For each of those seven sizes, the three hiewbie runs switched the Hex
row limit before entering Text. With [WIDE-04](../ux-deviations.md#wide-04)
at 101, 160, 240, 300 and 335 columns by 35 rows, the default frame was
88×8 with six commands. F2 Native and F7 Detect were visible immediately.
The published editor and the classic layout showed four commands first.
In all 21 cases End showed Native and Detect, Home returned to the first row
and two Esc presses restored the document. The terminal stream kept
its cursor hidden while Help was open. The file stayed unchanged.

### Process exit before F9

On December 21, 2026, we compared HIEW 8.63 and the
[hiewbie Windows x64 package](https://github.com/stokaro/hiewbie/actions/runs/50727446149/job/156533473349)
from [8649255a](https://github.com/stokaro/hiewbie/commit/8649255a6396ad2ac30e40d40b5cb332a2bcdf40).
The Windows Server 2022 ConPTY runs used fresh four-byte `ABCD` files
at 80×25, 100×35 and 160×35. Each file opened in Hex at zero. Hiewbie
used the `hiew-8.63` profile with keyboard flushing off. Each program
had its own local state path. We checked the following five launches
per program and size. The ordinary save had a separate file.

| Action | HIEW 8.63 | hiewbie |
| --- | --- | --- |
| F3, 5, 8, F9 | Left edit mode with `XBCD` on disk | Same |
| F3, 5, 8, terminate the process before F9 | Previewed `XBCD`, file stayed `ABCD` | Same |
| Reopen and press Esc | Hex showed `ABCD` without a recovery prompt | A four-byte draft was offered. Esc kept it for another visit. |
| Reopen again | F3 still showed `ABCD`. Esc discarded the empty edit. | Y opened `XBCD` as a pending edit. F9 saved it. |
| Reopen, F3, Esc | `ABCD` | `XBCD` |

During the initial edit both carets moved from column 13 to 14 to 16
on the first data row. We waited for the changed byte on screen before
terminating only the editor process. The source bytes and modification
time were unchanged immediately afterward. These observations cover
one completed overwrite in memory. Hiewbie tests also cover recovery
of edits on disk. They make no claim about power loss or a two-copy
storage fault in HIEW. See [SPILL-02](../ux-deviations.md#spill-02).

## Differential scenario inventory

The author sources identify the documented HIEW 8.63 behavior. The UX rows
link each scenario to requirement IDs in the [acceptance matrix](../../.agents/skills/hiew-ux/references/acceptance-matrix.md).
Issue links identify where implementation and follow-up work are tracked.
A Windows link records the measured reference cases. A Candidate link records
hiewbie behavior or a repeatable hiewbie scenario. The notes describe each
measurement's scope and any open reference cases.

Abbreviations: H = `hiew8.hlp`; E = `hiew_en.txt`; R = `hiew_ru.txt`;
I = `hiew8.ini`.

| ID | Controlled scenario / assertion | Original source | UX rows | Implementation issues | Evidence |
| --- | --- | --- | --- | --- | --- |
| H01 | Start in explicit Text/Hex/Code; distinguish Enter's cycle from F4 selection; record cursor/scroll and selector UI. | H `[Text]`, `[Hex]`, `[Code]`; E 528-558 | UX-NAV-01, UX-OPS-01 | [#213](https://github.com/stokaro/hiewbie/issues/213) | [Windows: modes and initial controls](../evidence/hiew-8.63-windows-observation.json), [Candidate: argument startup](../evidence/native-argument-startup.cast), [Windows: local paired replay](../evidence/hiew-8.63-windows-local-reference-replay.json), [Windows: screen differences](../evidence/hiew-8.63-windows-screen-differences.json) |
| H02 | Change a byte, cancel editing, compare every byte and record resulting mode/cursor. | H `[HexEdit]` | UX-EDIT-02 | [#215](https://github.com/stokaro/hiewbie/issues/215) | [Windows: Hex edit and discard](../evidence/hiew-8.63-windows-hex.json), [Windows: local paired replay](../evidence/hiew-8.63-windows-local-reference-replay.json) |
| H03 | Repeatedly edit a byte and a second byte; F3 restores the selected original byte, Backspace the preceding one; save and compare exact bytes. Observe partial-nibble and offset-zero cases. | H 323, 328, 337 | UX-EDIT-01 | [#213](https://github.com/stokaro/hiewbie/issues/213), [#215](https://github.com/stokaro/hiewbie/issues/215) | [Windows: incomplete Hex bytes](#incomplete-hex-bytes), [Candidate: editing and restore](../evidence/native-editor.cast), [Windows: XLT selection during edit](../evidence/binary-table-editing.md#xlt-selection-in-editmode) |
| H04 | Tab switches edit entry field; view Tab selects a historical file. Record cursor/nibble position. | H 253, 320 | UX-EDIT-01, UX-NAV-05 | [#213](https://github.com/stokaro/hiewbie/issues/213) | [Windows: editing fields](../evidence/hiew-8.63-windows-hex.json), [Windows: file visits](../evidence/hiew-8.63-windows-file-visits.json) |
| H05 | Exercise view/edit F9 and F10 separately; record save transition, truncation confirmation and timestamps. | H 252, 268-269, 328-329; I 102-103 | UX-EDIT-03, UX-EDIT-05, UX-EDIT-06, UX-EDIT-07 | [#213](https://github.com/stokaro/hiewbie/issues/213), [#215](https://github.com/stokaro/hiewbie/issues/215) | [Windows: truncate and exit](../evidence/hiew-8.63-windows-structural-edits.json), [Candidate: save timestamps](../evidence/native-save-timestamp.cast), [Windows: local paired replay](../evidence/hiew-8.63-windows-local-reference-replay.json) |
| H06 | Search mixed-case ASCII/Russian data from character and hex fields; capture active encoding and hit offsets. | E 255-258, 516-521; R 265-267 | UX-SRCH-01, UX-SRCH-02 | [#212](https://github.com/stokaro/hiewbie/issues/212), [#213](https://github.com/stokaro/hiewbie/issues/213) | [Windows: search encodings](#registered-windows-search-replay), [Candidate: encoded search](../evidence/native-encoded-search.cast) |
| H07 | Move the cursor after a search hit and repeat. Compare F5 with continuation resets from Ctrl+Home/End and a new F7 request. | R 271-274 | UX-SRCH-03, UX-NAV-04 | [#213](https://github.com/stokaro/hiewbie/issues/213) | [Windows: repeat origin and offsets](../evidence/hiew-8.63-windows-search-origin.json), [Candidate: logical repeat](../evidence/search-repeat.cast), [Windows: Text XLT repeat](../evidence/binary-table-editing.md#text-search-across-a-table-change) |
| H08 | Exercise search direction, selection scope and multiple input files; discover end-of-search behavior. | H 21-29, 277; E 262-263, 294-300 | UX-SRCH-04, UX-SRCH-05 | [#52](https://github.com/stokaro/hiewbie/issues/52), [#213](https://github.com/stokaro/hiewbie/issues/213), [#314](https://github.com/stokaro/hiewbie/issues/314) | [Windows: block and boundary cases](../evidence/hiew-8.63-windows-search-spans.json), [Candidate: packaged file-set acceptance](../evidence/browser-file-set-parity-acceptance.md) |
| H09 | Search an arbitrary-byte wildcard between exact bytes; record insertion and matching semantics. | H 28; E 298-300 | UX-SRCH-01, UX-SRCH-04 | [#50](https://github.com/stokaro/hiewbie/issues/50), [#213](https://github.com/stokaro/hiewbie/issues/213) | [Windows: Alt+? and literal input](#registered-windows-search-replay), [Candidate: wildcard fields](../evidence/native-search-wildcard-fields.cast) |
| H10 | Input dialog clearing/history/insertion/cancel; record whether representation switches preserve one query. | H `[StringEdit]`, `[FindEdit]` | UX-FRM-02, UX-FRM-06, UX-SRCH-01, UX-NAV-05 | [#212](https://github.com/stokaro/hiewbie/issues/212) | [Windows: overwrite and caret](../evidence/hiew-8.63-windows-search-overwrite.json), [Windows: prompt history](../evidence/hiew-8.63-windows-prompt-history.json), [Windows: PE symbol masks](../evidence/hiew-8.63-windows-symbol-mask-help.json), [Windows: numeric prompts](../evidence/hiew-8.63-windows-numeric-prompts.json), [Windows: fill prompts](../evidence/hiew-8.63-windows-fill-prompts.json), [Candidate: History alternate path](../evidence/history-alternate-acceptance.json), [Candidate: data-only Fill paste](../evidence/fill-paste-acceptance.json), [Candidate: Files and filename-mask Help](../evidence/files-filter-help-acceptance.json), [Candidate: History Search and Strings Help](../evidence/legacy-modal-help-acceptance.json), [Windows: Strings Store prompt](../evidence/hiew-8.63-windows-strings-store-prompt.json), [Windows: screen differences](../evidence/hiew-8.63-windows-screen-differences.json) |
| H11 | Store/restore/delete eight screen bookmarks per mode; test navigation return and slot rollover. | E 211-217; H `[Bookmark]` | UX-NAV-03, UX-NAV-04 | [#54](https://github.com/stokaro/hiewbie/issues/54), [#213](https://github.com/stokaro/hiewbie/issues/213) | [Windows: saved screen positions](../evidence/hiew-8.63-windows-bookmarks.json), [Candidate: bookmark and return replay](../evidence/bookmarks.cast) |
| H12 | Select/resize/all-select a block; measure endpoint inclusion and reversed ranges. | H `[Block]` | UX-BLK-01 | [#43](https://github.com/stokaro/hiewbie/issues/43), [#132](https://github.com/stokaro/hiewbie/issues/132), [#383](https://github.com/stokaro/hiewbie/issues/383) | [Windows: marked range endpoints](../evidence/hiew-8.63-windows-blocks.json), [Candidate: block workflow](../evidence/block-workflow.cast), [Windows: block modifiers](../evidence/hiew-8.63-windows-block-modifiers.json), [Windows: resize inside blocks and jumps while marking](../evidence/hiew-8.63-windows-block-resize-and-jumps.json) |
| H13 | Export/append/import a block; test the previous-file block source and destination mode. | E 150-161; I 94-97, 113-116 | UX-BLK-03, UX-FRM-06 | [#43](https://github.com/stokaro/hiewbie/issues/43), [#212](https://github.com/stokaro/hiewbie/issues/212), [#378](https://github.com/stokaro/hiewbie/issues/378), [#380](https://github.com/stokaro/hiewbie/issues/380) | [Windows: previous block review](../evidence/hiew-8.63-windows-modal-help.json), [Windows: block path input](../evidence/hiew-8.63-windows-assembly-block-prompts.json), [Windows: output picker](../evidence/hiew-8.63-windows-block-output-picker.json), [Windows: OEM conversion](../evidence/hiew-8.63-windows-block-oem-export.json) |
| H14 | Copy/move/delete/fill/insert blocks and exercise Crypt; compare bytes, ranges, and cancellation. | H 273, 290–342 | UX-BLK-02, UX-BLK-04 | [#42](https://github.com/stokaro/hiewbie/issues/42), [#43](https://github.com/stokaro/hiewbie/issues/43), [#57](https://github.com/stokaro/hiewbie/issues/57), [#361](https://github.com/stokaro/hiewbie/issues/361), [#363](https://github.com/stokaro/hiewbie/issues/363) | [Windows: block transfer](../evidence/hiew-8.63-windows-block-transfer.json), [Windows: Crypt Exit and GoErr](../evidence/hiew-8.63-windows-crypt-goerr.json), [Windows: edit-mode XOR](../evidence/hiew-8.63-windows-edit-xor.json), [Candidate: block fill](../evidence/block-fill.cast) |
| H15 | Distinguish argv file navigation from history navigation, including offset/state preservation settings. Exercise drive selection and all four directory slots. | H 253, 286-289, 803-814, 827-835; E 663; I 77-78 | UX-NAV-05, UX-OPS-01 | [#33](https://github.com/stokaro/hiewbie/issues/33), [#213](https://github.com/stokaro/hiewbie/issues/213) | [Windows: argv and History visits](../evidence/hiew-8.63-windows-file-visits.json), [Windows: argument-list controls](../evidence/hiew-8.63-windows-argument-list.json), [Windows: Files lifecycle](../evidence/hiew-8.63-windows-files-lifecycle.json), [Candidate: Windows Files time-zone conversion](../evidence/windows-files-local-timestamps.json) |
| H16 | Translate raw, VA and current-section-relative dotted addresses in generated executable fixtures. | E 345-379 | UX-NAV-02, UX-FMT-01 | [#32](https://github.com/stokaro/hiewbie/issues/32), [#213](https://github.com/stokaro/hiewbie/issues/213) | [Windows: address observations](#h16-goto-address-forms), [Windows: PE alignment and address forms](../evidence/hiew-8.63-windows-pe-goto-alignment.json), [Candidate: PE Goto](../evidence/native-pe-goto.cast) |
| H17 | Change display base, including a current-position-relative base; verify bytes stay unchanged. | E 143-147; R 144-152 | UX-NAV-06 | [#40](https://github.com/stokaro/hiewbie/issues/40), [#212](https://github.com/stokaro/hiewbie/issues/212), [#213](https://github.com/stokaro/hiewbie/issues/213) | [Windows: Base controls](../evidence/hiew-8.63-windows-modal-help.json), [Windows: Base footer and field](../evidence/hiew-8.63-windows-base-footer.json), [Windows: Base Help and caret](../evidence/hiew-8.63-windows-base-caret.json), [Candidate: Base display](../evidence/native-display-base.cast) |
| H18 | Follow labelled direct/indirect branches and return, including nested targets and configured jump tables. | E 25-29, 220-227; R 224-238; H 426-428 | UX-CODE-01, UX-NAV-04 | [#75](https://github.com/stokaro/hiewbie/issues/75), [#210](https://github.com/stokaro/hiewbie/issues/210), [#213](https://github.com/stokaro/hiewbie/issues/213), [#384](https://github.com/stokaro/hiewbie/issues/384) | [Windows: bounded reference navigation](../evidence/hiew-8.63-windows-references.json), [Windows: OffTbl Help](../evidence/hiew-8.63-windows-offset-help.json), [Candidate: configured JumpTable](../evidence/native-jump-table.cast), [Windows: offset picker pointer gestures](../evidence/hiew-8.63-windows-offset-pointer.json) |
| H19 | Search instruction patterns and slash-separated sequences; distinguish forced assembly and command/byte stepping. | E 265-285; H 57-62, 388 | UX-CODE-02 | [#79](https://github.com/stokaro/hiewbie/issues/79), [#210](https://github.com/stokaro/hiewbie/issues/210) | [Windows: instruction search](#registered-windows-search-replay), [Windows: Decode masks](#decode-mask-input), [Candidate: instruction-search acceptance](../evidence/code-assembly-search-acceptance.md) |
| H20 | Assemble an instruction, choose an encoding variant, NOP the current instruction and save/cancel; inspect lengths and bytes. | E 121-140; H `[CodeEdit]` | UX-EDIT-04 | [#210](https://github.com/stokaro/hiewbie/issues/210) | [Windows: assembly controls and bytes](../evidence/hiew-8.63-windows-x86-assembly.json), [Windows: grammar and candidate order](../evidence/x86-8.63-family-matrix.md), [Candidate: assembler replay](../evidence/native-assembly.cast) |
| H21 | Browse generated PE/ELF/Mach-O and legacy headers, tables and byte ranges; include malformed input. | H header sections `[HeaderMZ]`, `[HeaderNE]`, `[HeaderLX]`, `[HeaderPE]`, `[HeaderELF]`, `[HeaderMacho]`, `[HeaderNLM]` | UX-FMT-01, UX-FMT-02, UX-FMT-03, UX-FMT-04 | [#24](https://github.com/stokaro/hiewbie/issues/24), [#66](https://github.com/stokaro/hiewbie/issues/66), [#67](https://github.com/stokaro/hiewbie/issues/67), [#68](https://github.com/stokaro/hiewbie/issues/68), [#70](https://github.com/stokaro/hiewbie/issues/70), [#218](https://github.com/stokaro/hiewbie/issues/218), [#219](https://github.com/stokaro/hiewbie/issues/219), [#222](https://github.com/stokaro/hiewbie/issues/222), [#379](https://github.com/stokaro/hiewbie/issues/379), [#381](https://github.com/stokaro/hiewbie/issues/381), [#382](https://github.com/stokaro/hiewbie/issues/382) | [Windows: PE header workflows](../evidence/hiew-8.63-windows-pe-workflows.json), [Windows: PE summary and section return](../evidence/hiew-8.63-windows-pe-summary.json), [Candidate: format structures](../evidence/format-structures.cast), [Windows: DOS overlays](../evidence/hiew-8.63-windows-dos-mz.json), [Windows: structured legacy header edits](../evidence/hiew-8.63-windows-header-editing.json), [Windows: NE headers and callbacks](../evidence/hiew-8.63-windows-ne-headers.json), [Windows: LE/LX header workflows](../evidence/hiew-8.63-windows-linear-headers.json), [Windows: NetWare header workflows](../evidence/hiew-8.63-windows-netware-headers.json), [Windows: resource string Help](../evidence/hiew-8.63-windows-pe-resource-string-help.json), [Candidate: legacy header Help](../evidence/legacy-header-help-acceptance.json), [Windows: TE/ELF/Mach-O headers](../evidence/hiew-8.63-windows-header-workflows.json), [Windows: screen differences](../evidence/hiew-8.63-windows-screen-differences.json) |
| H22 | Extract strings by encoding/length/scope; distinguish string goto from reference search; persist annotations separately. | E 432-470; H 881-906 | UX-SRCH-06, UX-ADV-01, UX-NAV-04 | [#24](https://github.com/stokaro/hiewbie/issues/24), [#51](https://github.com/stokaro/hiewbie/issues/51), [#54](https://github.com/stokaro/hiewbie/issues/54), [#362](https://github.com/stokaro/hiewbie/issues/362) | [Candidate: extracted strings](../evidence/native-strings.cast), [Candidate: encoded strings](../evidence/native-encoded-strings.cast), [Windows: mixed types and Store](../evidence/hiew-8.63-windows-strings.json), [Windows: Strings Store prompt](../evidence/hiew-8.63-windows-strings-store-prompt.json) |
| H23 | Evaluate 64-bit expressions and typed dereferences; measure overflow, division and invalid-address handling. | H `[Calculator]` | UX-ADV-02 | [#56](https://github.com/stokaro/hiewbie/issues/56), [#212](https://github.com/stokaro/hiewbie/issues/212) | [Windows: Calculator cases](../evidence/hiew-8.63-windows-calculator.json), [Candidate: Calculator and pending edit](../evidence/calculator.cast) |
| H24 | Record/save/replay a macro, use startup macro/config/state options, capture the screen and compare fixture bytes. | E 391-429, 500-504, 528-558; H 205, 254, 361 | UX-ADV-03, UX-OPS-01, UX-OPS-04 | [#58](https://github.com/stokaro/hiewbie/issues/58), [#216](https://github.com/stokaro/hiewbie/issues/216), [#1097](https://github.com/stokaro/hiewbie/issues/1097) | [Windows: macro files](#h24-macro-files), [Windows: screen export code pages](../evidence/hiew-8.63-windows-screen-export-code-pages.json), [Candidate: screen export](../evidence/native-screen.cast), [Candidate: browser frame export](../evidence/browser-screen-frame.json), [Candidate: Windows publication recovery](../evidence/windows-screen-publication-recovery.json), [Candidate: Kitty publication recovery](../evidence/kitty-screen-publication-recovery.json), [Candidate: terminal applications](../evidence/terminal-acceptance.md), [Candidate: shared P0 vectors](../evidence/shared-p0.md#p0-coverage) |
| H25 | Empty/truncated/large files, odd Unicode offsets, line endings/tabs/wrapping and resizing; measure resource bounds. | E 382-388, 659; H 25, 871-875; I 19-44 | UX-FRM-03, UX-OPS-03, UX-TEXT-01 | [#40](https://github.com/stokaro/hiewbie/issues/40), [#47](https://github.com/stokaro/hiewbie/issues/47), [#213](https://github.com/stokaro/hiewbie/issues/213), [#674](https://github.com/stokaro/hiewbie/issues/674), [#1105](https://github.com/stokaro/hiewbie/issues/1105) | [Windows: Text viewport and reflow](../evidence/hiew-8.63-windows-text.json), [Windows: CRLF row and page navigation](../evidence/hiew-8.63-windows-text-delimiters.json), [Windows: mixed line endings](../evidence/hiew-8.63-windows-mixed-text-delimiters.json), [Windows: long tabbed rows](../evidence/native-text-hex-current-qualification.json), [Candidate: native encodings](../evidence/encodings/native-encodings.cast), [Candidate: Kitty resize](../evidence/kitty-native-terminal-modes.json), [Candidate: terminal applications](../evidence/terminal-acceptance.md), [Windows: CodePg 852/1250](../evidence/hiew-8.63-windows-unicode-codepg-852.json), [Candidate: Text widths and code pages](../evidence/text-width-corpus.md), [Windows: screen differences](../evidence/hiew-8.63-windows-screen-differences.json), [Candidate: all dialog sizes](../evidence/terminal-acceptance.md#dialog-resize-and-palettes), [Windows: Byte alignment and Unicode OEM edits](../evidence/binary-table-editing.md#unicode-oem-byte-order) |

### Additional reference and qualification cases

These cases track requirements that extend across the reference scenarios or
apply to hiewbie specifically. Windows reference observations and candidate
qualification show the scope named in each row. Issue links identify existing
work and the owners of the remaining verification.

| UX scenario | Verified scope and remaining work | Issues | Evidence |
| --- | --- | --- | --- |
| UX-ADV-04 | Portable WASM is a hiewbie extension boundary. The research record covers the proposed host interface. The device ledger tracks native platform-specific access, and extension admission and Windows HEM compatibility have separate acceptance criteria. Registered Windows runs replay 37 scenarios of the Windows HEM helper record in HIEW 8.63 with the same modules, inputs and answers. Inputs afterward, written files, cursor offsets and module texts agree in 36, after the helper reports SDK 0.52 as HIEW does. HIEW has no read-only session to compare with `--read-only` ([ADR 0012](../adr/0012-windows-hem-helper.md#comparison-with-hiew-863)). | [#82](https://github.com/stokaro/hiewbie/issues/82), [#83](https://github.com/stokaro/hiewbie/issues/83), [#85](https://github.com/stokaro/hiewbie/issues/85), [#159](https://github.com/stokaro/hiewbie/issues/159), [#570](https://github.com/stokaro/hiewbie/issues/570) | [Candidate: extension research](../evidence/wasm-plugin-research.json), [Windows: HEM modules in HIEW and the helper](../evidence/hem/windows-hiew-comparison.json), [Open oracle: contextual and version-specific boundaries](#preserve-contextual-and-version-specific-scope) |
| UX-FRM-01 | The paired Windows runs verify FRO, FRI, FWO, and FUO across view, edit, discard, save, reopen, and edit refusal. The native PTY also asserts the overwrite title transitions, exact saved bytes, and explicit read-only refusal. | [#24](https://github.com/stokaro/hiewbie/issues/24) | [Windows: access tokens and read-only controls](../evidence/hiew-8.63-windows-access-tokens.json), [Candidate: native editing](../evidence/native-editor.cast) |
| UX-FRM-04 | Windows records representative Classic color roles. [Candidate palette tests](../settings.md#verification) measure semantic color pairs, glyphs, and emphasis. The native PTY repeats marking, byte edits, rejected Goto, and read-only refusal with Classic, High Contrast, and Monochrome. | [#24](https://github.com/stokaro/hiewbie/issues/24), [#34](https://github.com/stokaro/hiewbie/issues/34), [#1105](https://github.com/stokaro/hiewbie/issues/1105) | [Windows: representative Classic cells](../evidence/hiew-8.63-windows-observation.json), [Candidate: editing styles](../evidence/native-editor.cast), [Candidate: dialog palette checks](../evidence/terminal-acceptance.md#dialog-resize-and-palettes) |
| UX-FRM-05 | Paired Windows ConPTY cases cover held modifiers and release in Text, Hex, and Decode. The candidate replays cover long function bars and Kitty transport, and the [document function inventory](native-document-functions.md) runs every modifier layer in Text, Hex, and Code. Physical chords and terminal interception are recorded in Terminal.app, iTerm2 and Windows Terminal; focus loss with a modifier held was observed in iTerm2 only. | [#40](https://github.com/stokaro/hiewbie/issues/40), [#216](https://github.com/stokaro/hiewbie/issues/216) | [Windows: document modifier layers](../evidence/hiew-8.63-windows-document-modifiers.json), [Candidate: function bar](../evidence/native-function-bar.cast), [Candidate: Kitty keyboard modes](../evidence/kitty-native-terminal-modes.json), [Candidate: physical keys on macOS](../evidence/macos-physical-keys-665.json), [Candidate: physical keys in Windows Terminal](../evidence/windows-terminal-keys-885.json) |
| UX-FRM-07 | Unix PTY and Windows console tests exercise render and save failures with terminal modes active. Windows and macOS also exercise input failure. The linked procedures distinguish inherited modes, restoration and the subsequent shell command. | [#40](https://github.com/stokaro/hiewbie/issues/40), [#216](https://github.com/stokaro/hiewbie/issues/216), [#38](https://github.com/stokaro/hiewbie/issues/38), [#39](https://github.com/stokaro/hiewbie/issues/39) | [Candidate: Kitty suspend and resume](../evidence/kitty-native-suspend-resume.json), [Candidate: Kitty publication recovery](../evidence/kitty-screen-publication-recovery.json), [Candidate: Windows ConPTY lifecycle](../evidence/windows-x64-conpty-1809.json), [Candidate: terminal failure tests](../evidence/terminal-acceptance.md#recovery-with-terminal-modes-active) |
| UX-FRM-08 | The P0 vector set runs in Terminal.app, iTerm2, Kitty, Windows Terminal, tmux, SSH and SSH to tmux on both architectures. The transport tests also cover active-dialog resize, pending Hex input after a failed export and restoration of nondefault terminal settings. | [#40](https://github.com/stokaro/hiewbie/issues/40), [#216](https://github.com/stokaro/hiewbie/issues/216), [#1103](https://github.com/stokaro/hiewbie/issues/1103), [#1107](https://github.com/stokaro/hiewbie/issues/1107) | [Candidate: Linux SSH and tmux](../evidence/linux-ssh-tmux-transport.json), [Candidate: Windows ConPTY](../evidence/windows-x64-conpty-1809.json), [Candidate: shared P0 in terminal applications](../evidence/terminal-acceptance.md#p0-in-terminal-applications-and-transports) |
| UX-FRM-09 | Reference comparisons cover representative windows and caret coordinates. The native caret shape is recorded in Windows Terminal, conhost, Terminal.app, iTerm2 and XTerm under Xvfb: a steady thin underline in the console-reported cell in Hex edit, Decode edit, Search and Goto, none under Help, and the same cell after it closes. A native Linux desktop stays unmeasured, a limit the owner accepted on 2026-12-19. The remaining screen states require their own platform capture. | [#24](https://github.com/stokaro/hiewbie/issues/24), [#40](https://github.com/stokaro/hiewbie/issues/40), [#889](https://github.com/stokaro/hiewbie/issues/889) | [Windows: dialog geometry](../evidence/hiew-8.63-windows-dialogs.json), [Windows: Help](../evidence/hiew-8.63-windows-help.json), [Windows: PE tables](../evidence/hiew-8.63-windows-pe-workflows.json), [Windows: console caret and dialog bounds](../evidence/hiew-8.63-windows-dialogs.json), [Windows: console caret around Help](../evidence/hiew-8.63-windows-screen-differences.json), [Candidate: caret in Windows Terminal and conhost](../evidence/terminal-acceptance.md#caret-in-windows-terminal-and-conhost), [Candidate: caret in Terminal.app and iTerm2](../evidence/terminal-acceptance.md#caret-in-terminalapp-and-iterm2), [Candidate: Help and blinking in a macOS virtual machine](../evidence/terminal-acceptance.md#help-and-blinking-in-a-macos-virtual-machine), [Candidate: caret in xterm under Xvfb](../evidence/terminal-acceptance.md#caret-in-xterm-under-xvfb) |
| UX-OPS-02 | The reference procedure and startup replay cover selected controls. Settings precedence, invalid values, and format round-tripping have separate hiewbie acceptance checks. | [#24](https://github.com/stokaro/hiewbie/issues/24), [#34](https://github.com/stokaro/hiewbie/issues/34) | [Open oracle: reference startup procedure](#repeatable-reference-capture), [Candidate: argument startup](../evidence/native-argument-startup.cast) |
| UX-OPS-05 | The main candidate passed the packaged edit and reopen checks on all ten targets and both universal macOS slices. The reports distinguish the native, VM, emulated and browser runs. The published v0.1.0 archives passed a separate download check. | [#98](https://github.com/stokaro/hiewbie/issues/98) | [Candidate: packaged edits](../evidence/main-candidate.md#open-edit-save-and-reopen), [Candidate: release download](../evidence/main-candidate.md#published-files), [Candidate: Linux GNU minimum](../evidence/linux-gnu-minimum.md), [Candidate: browser minimums](../evidence/browser-version-qualification.md) |
| UX-TEXT-02 | The Windows record covers malformed bytes and the candidate covers character editing. The width corpus covers native and browser viewports. The paired CodePg checks cover 437/1252, 866/1251 and 852/1250. | [#24](https://github.com/stokaro/hiewbie/issues/24), [#169](https://github.com/stokaro/hiewbie/issues/169), [#213](https://github.com/stokaro/hiewbie/issues/213), [#674](https://github.com/stokaro/hiewbie/issues/674) | [Windows: malformed Text edit](../evidence/hiew-8.63-windows-malformed-text-edit.json), [Candidate: Text character edit](../evidence/text-character-edit.cast), [Windows: CodePg 852/1250](../evidence/hiew-8.63-windows-unicode-codepg-852.json), [Candidate: Text widths and code pages](../evidence/text-width-corpus.md) |

### Unresolved reference questions

The scenarios here extend the evidence cited in the inventory. Each asks for
an observable result with a bounded fixture or terminal setup. The owner
tracks the unmeasured result until it is recorded or an intentional
difference is accepted. Historical scenario owners remain in the main
inventory after their tested scope ships.

| Question | Scenario | Procedure and result to record | Open owners | Evidence boundary |
| --- | --- | --- | --- | --- |

### Binary table observations

The [original paired replay](../evidence/hiew-8.63-windows-binary-tables.json)
and the [follow-up with independent input controls](../evidence/binary-table-editing.md)
establish four approved Hex differences. The registered Windows reference
and hiewbie kept the same Hex digits for the Utf-8 sample. The final accent
began in the last cell of row one and continued with a dot on row two.
The [Utf-8 decision](../ux-deviations.md#h25-02) preserves readable Unicode
at each lead byte in hiewbie.

Unicode OEM showed little-endian words in groups of four. F6 changed the
alignment to an odd starting offset. With even alignment, F3 on the first
byte of `41 00` and input `52` produced `41 52` in HIEW. Hiewbie edits
[the selected byte](../ux-deviations.md#h25-01) and writes `52 00`. Esc
restored the full file in both editors. HIEW rendered an unpaired `46` as
`0046`. The two blanks at `448375dc` are fixed. HIEW appended `5A` when
the operator edited the partial word with those digits. Hiewbie
[overwrites only the existing byte](../ux-deviations.md#h25-03).

After Tab the unit in the [Unicode OEM character column](../evidence/binary-table-editing.md#unicode-oem-character-input)
was a word. Typing `X`, `Y` over `41 04 41 04` wrote `58 00 59 00` and
advanced one cell per character. F3 restored the word under the caret.
Backspace from the position following `Y` also restored it, keeping the
caret on the restored character.

Both editors used the XLT input map when selected before F3. Inside
EDITMODE, Enter via Win32 records or the ConPTY input pipe left the
highlighted list open in HIEW. Macro playback and mouse selection in
HIEW reproduced the same difference between view and edit. Hiewbie
[confirms the XLT immediately](../ux-deviations.md#h03-01). The
[native regressions](../../crates/hiewbie/src/terminal/binary_table_tests.rs)
and [PTY replay](../../scripts/pty_smoke.py) cover these decisions.

The [table shortcut replay](../evidence/hiew-8.63-windows-table-shortcut.json)
records Alt+F8 in Hex, Decode and Text view, plus F8 in Text. Without an
installed XLT, the untitled Hex and Decode edit lists offer only As Is.
A Utf-8 selection in any view carries over to Text.

### Contextual Help audit

Current contextual Help uses availability reasons from command bindings. The
table accounts for all 87 generic `(planned)` labels in the
[initial Help baseline](https://github.com/stokaro/hiewbie/blob/a751e09a283d6069f51b0ba205d01421378e1d98/crates/hiewbie/src/terminal/help.rs)
and all 27 in the
[later Help baseline](https://github.com/stokaro/hiewbie/blob/fe41b6e4b278f6060cb8f435a4e0d3756e7b5c3c/crates/hiewbie/src/terminal/help.rs).
Each number is a source line in the linked revision. A dash means the group
had no matching label in that revision. Scenarios identify the HIEW evidence
or qualification scope. The dispositions describe hiewbie and the issue
links identify the work that owns each command or remaining gap.

| Context and command | Initial lines | Later lines | Scenarios | Owners | Current disposition |
| --- | --- | --- | --- | --- | --- |
| Screen export | 224 | — | H24 | [#216](https://github.com/stokaro/hiewbie/issues/216) | Alt+P or Ctrl+P opens native export. H24 tracks file formats, terminal restoration, and the independent browser frame path. |
| Modifier information | 226 | — | H01, H15 | [#213](https://github.com/stokaro/hiewbie/issues/213), [#216](https://github.com/stokaro/hiewbie/issues/216) | Holding Ctrl+Alt shows the license panel only while both keys are held, as in HIEW ([FK-47](../ux-deviations.md)). I in Help opens the same panel until the next key; F2 or I there opens File Information. |
| Comments, names, and color ranges | 228, 244, 252, 331, 332, 333 | 693, 705, 725, 836, 837, 838 | H22 | [#54](https://github.com/stokaro/hiewbie/issues/54) | Semicolon edits a comment, Names lists annotations, AddNam labels the address, and Hex has mark and next-mark actions. Entries are stored by document revision. |
| Quit and timestamps | 241 | — | H05 | [#213](https://github.com/stokaro/hiewbie/issues/213), [#215](https://github.com/stokaro/hiewbie/issues/215) | View F10 keeps the current modification time. The documented Escape exit route attempts to restore the opening time where supported. |
| Extensions | 243 | — | UX-ADV-04 | [#84](https://github.com/stokaro/hiewbie/issues/84), [#253](https://github.com/stokaro/hiewbie/issues/253) | Native F11 or Ctrl+N opens [portable extensions](../commands.md#portable-extensions). The original HEM ABI and compatible rebuilding remain separate compatibility work under #253. |
| Address presentation | 245, 256 | — | H16, H17 | [#32](https://github.com/stokaro/hiewbie/issues/32), [#212](https://github.com/stokaro/hiewbie/issues/212), [#213](https://github.com/stokaro/hiewbie/issues/213) | Global switches virtual and file addresses where available. Base changes the displayed origin and has its own field and Help. |
| Block mutations | 246, 315, 316, 325, 326 | — | H14 | [#42](https://github.com/stokaro/hiewbie/issues/42), [#43](https://github.com/stokaro/hiewbie/issues/43) | Fill, delete, insert, copy, and move use context-specific bindings and staged operations. The linked scenarios check range endpoints, destination bytes, and cancellation. |
| Reload, reread, and leave | 247, 251, 255 | — | H15 | [#213](https://github.com/stokaro/hiewbie/issues/213) | ReLoad reopens the current path, ReRead refreshes the same file, and Leave returns to the previous valid visit. The actions observe the active transaction and visit state. |
| String extraction and export | 248 | — | H22 | [#51](https://github.com/stokaro/hiewbie/issues/51), [#362](https://github.com/stokaro/hiewbie/issues/362), [#376](https://github.com/stokaro/hiewbie/issues/376) | String opens the filtered list. F10 Store writes the complete filtered result and the path prompt can be retried after refusal. |
| Search direction and different byte | 249, 257 | — | H07, H08 | [#50](https://github.com/stokaro/hiewbie/issues/50), [#213](https://github.com/stokaro/hiewbie/issues/213) | Direct reverses the search direction. Other searches for a byte differing from the cursor byte. |
| Text and binary display tables | 250, 363 | 719 | H25 | [#169](https://github.com/stokaro/hiewbie/issues/169), [#213](https://github.com/stokaro/hiewbie/issues/213) | Native Text, Hex, and Decode route Table through the active functions. Binary edits offer single-byte mappings. [Binary table observations](#binary-table-observations) record the display and write differences. |
| Block import and text export | 253, 320 | 807 | H13 | [#43](https://github.com/stokaro/hiewbie/issues/43), [#212](https://github.com/stokaro/hiewbie/issues/212) | GetBlk stages bytes from a reviewed file. PrtBlk exports a text dump through the native destination prompt. |
| Reviewed replacement | 254 | 731 | H08, H10 | [#53](https://github.com/stokaro/hiewbie/issues/53), [#212](https://github.com/stokaro/hiewbie/issues/212), [#920](https://github.com/stokaro/hiewbie/issues/920) | Ctrl+F3 opens the Search window with a replacement part, as [observed](#replace-window). The workflow after the second Enter reviews changes before writing ([FK-52](../ux-deviations.md#fk-52)). |
| Session state | 259 | 736 | H24 | [#34](https://github.com/stokaro/hiewbie/issues/34), [#216](https://github.com/stokaro/hiewbie/issues/216) | SavSta stores staged annotations and configured session positions. Persistence follows the user's settings. |
| Argument navigation | 263, 268 | 740, 745 | H15 | [#213](https://github.com/stokaro/hiewbie/issues/213) | Ctrl+F11 and Ctrl+F12 use command-line order. The same actions are available from the modifier menu and Help. |
| Data and code references | 290, 417, 435, 445 | — | H18, H19 | [#75](https://github.com/stokaro/hiewbie/issues/75), [#210](https://github.com/stokaro/hiewbie/issues/210) | Refer inspects bounded references, Alt+F9 (1byte or Comand) changes the scan stride, and NextRf continues the scan. Availability follows the file, mode, and scan state. |
| Crypt transforms | 299, 480, 486 | 786, 994, 1001 | H14 | [#57](https://github.com/stokaro/hiewbie/issues/57), [#212](https://github.com/stokaro/hiewbie/issues/212) | Crypt previews an operation over the applicable range. CrySet configures the program and parameters. The preview governs application to pending bytes. |
| Saved and relative offsets | 328, 329, 330 | — | H18 | [#213](https://github.com/stokaro/hiewbie/issues/213), [#384](https://github.com/stokaro/hiewbie/issues/384) | OffTbl browses pointers, GoCurs checks the destination under the cursor, and Jump recalls a relative offset. The paired pointer replay includes dismiss and return. |
| Hex viewport | 335, 336, 339, 340 | — | H25 | [#213](https://github.com/stokaro/hiewbie/issues/213) | The Hex horizontal and row actions change the visible origin. Tests distinguish a row step from byte-cursor movement. |
| Text viewport | 384, 385, 386, 387, 390, 391 | — | H25 | [#213](https://github.com/stokaro/hiewbie/issues/213) | Ctrl+Left and Ctrl+Right scroll 20 columns with wrapping off and shift the byte origin with wrapping on. Ctrl+PgUp and Ctrl+PgDn scroll by one row. |
| Text mouse return | 393 | 900 | H18 | [#132](https://github.com/stokaro/hiewbie/issues/132), [#213](https://github.com/stokaro/hiewbie/issues/213) | A middle click uses the same return command as Backspace. See the [paired mouse replay](../evidence/hiew-8.63-windows-mouse.json). |
| Decode opcode width | 404, 405 | 911, 912 | H18, H25 | [#210](https://github.com/stokaro/hiewbie/issues/210) | Ctrl+Left and Ctrl+Right adjust the displayed opcode column one byte at a time in Decode view. Edit uses its full byte column. |
| Decode ordinal and import labels | 428, 438 | 931, 937 | H21 | [#67](https://github.com/stokaro/hiewbie/issues/67), [#210](https://github.com/stokaro/hiewbie/issues/210) | Ord loads or shows NE ordinal names. Naked controls [mapped PE import labels](../commands.md#show-names-and-comments-in-decode). |
| Truncation | 482 | — | H05 | [#215](https://github.com/stokaro/hiewbie/issues/215) | F10 in binary edit stages truncation at the cursor with a review and can be canceled before Update. |
| Bit and fixed-width edits | 495, 496, 497, 502, 503 | — | H03, H14 | [#49](https://github.com/stokaro/hiewbie/issues/49), [#212](https://github.com/stokaro/hiewbie/issues/212) | Hex Edit offers F4–F6 for bit fields and Alt+F3/Alt+F4 for dword and qword values. Help follows the available edit actions. |
| Edit assembler | 513, 515, 524 | — | H20 | [#210](https://github.com/stokaro/hiewbie/issues/210) | The Decode editor opens assembly with Enter or F2 and offers Alt+F2 NOPs for an eligible current instruction. |
| History clear and alternate visit | 539, 543 | — | H15 | [#213](https://github.com/stokaro/hiewbie/issues/213) | History clear retains the active visit. Ctrl+Enter edits an alternate path and Escape returns to the selected visit. |
| Drive, device, and path slots | 556, 557, 558, 560, 561, 562, 563 | 1150 | H15 | [#213](https://github.com/stokaro/hiewbie/issues/213), [#375](https://github.com/stokaro/hiewbie/issues/375) | Files keeps its drive chooser and directory-slot actions. Native device access opens a separate path and capability review. |
| File masks | 575, 578, 582, 583, 584, 585 | 1340, 1341, 1342, 1343 | H10, H15 | [#212](https://github.com/stokaro/hiewbie/issues/212), [#213](https://github.com/stokaro/hiewbie/issues/213) | The filename field supports history and clipboard input. [File listing](#file-listing) documents set, range, excluded set, and negation. |
| Search alignment and field controls | 592, 599, 604, 605, 606 | — | H06, H09, H10 | [#50](https://github.com/stokaro/hiewbie/issues/50), [#212](https://github.com/stokaro/hiewbie/issues/212), [#213](https://github.com/stokaro/hiewbie/issues/213) | Search offers Unicode alignment where applicable, a Hex wildcard, pattern history, insert mode, and trim from the caret. |
| Search assembler | 593, 597 | 1352, 1356 | H19 | [#210](https://github.com/stokaro/hiewbie/issues/210), [#212](https://github.com/stokaro/hiewbie/issues/212) | F7 Asm opens the search assembler where available. Its F2 OpSize binding changes the instruction width and appears in Help. |

The [dialog inventory](native-dialog-functions.md) records current disabled
bindings on the covered fixtures. In Hex and Decode Edit, F8 Xor opens the
pattern prompt on first use and applies the accepted pattern on later
presses. Ctrl+F8 XorSet reopens that prompt. Both actions are callable from
Edit Help and share the corresponding function-key bindings and range
checks. See [the H14 observation](#xor-a-pattern-in-hex-and-decode-edit),
[#363](https://github.com/stokaro/hiewbie/issues/363) for the initial XOR workflow,
and [#192](https://github.com/stokaro/hiewbie/issues/192) for the later XOR
Get/Put behavior.

H10 was observed on a generated byte fixture at 80×25 using Win32 key
records. In Hex Goto, typing `1234`, moving two cells left, pressing Insert,
and typing `A` produced `12A34`. Ctrl+End then removed `34` at the
caret. Esc discarded the draft. After accepting `8`, reopening Goto
restored `8`. Page Down opened a History list. Esc closed that list and
returned to the same Goto text and caret. A second run showed that typing
`9` immediately after reopening with `8` replaced it. Typing `B` in the
middle of a fresh `1234` draft without toggling Insert produced `12B4`.

At 80×25, Goto and Insert in licensed HIEW displayed unlabeled function slots.
F1 left the draft and caret unchanged in both fields. Hiewbie shows the active
field's Help entry and also opens it with Ctrl+G on a legacy transport. Enter
in Help returns to the preserved field. The [numeric prompt replay](../evidence/hiew-8.63-windows-numeric-prompts.json)
records the footer, caret, and source checks.

Hiewbie's [native PTY replay](../../scripts/pty_smoke.py) checks that Ctrl+/
opens document Help through both legacy VT and Kitty input. Tab reaches the
modifier menu and Enter runs the selected command. It also checks that
encoded Alt+Escape and Shift+Escape preserve the Goto draft and caret and
the mode-chooser selection, respectively. Plain Escape cancels the dialogs
and leaves the source bytes and modification time intact.
The paired [Windows ConPTY replay](../evidence/hiew-8.63-windows-document-modifiers.json)
checks the Goto draft, caret, and return to the original offset at 80×25 and
100×35. Hiewbie also opens document Help with Ctrl+/ at both sizes.

Hex Search initially focused the hex field. In the 100×25 licensed Windows
console, typing `414243` displayed `41 42 43` with one space after each byte.
The caret moved to the first cell of the next byte after the second digit.
Left and Right skipped the separator. An unset low digit appeared as `0`.
Tab moved to ASCII. Typing `ABCDEF` populated both representations. Moving two cells left, pressing
Insert, and typing `Z` produced `ABCDZEF` with matching hex bytes.
Alt+X truncated the suffix at the caret in both representations. These
captures establish the selected insertion and trim actions. Clipboard
delivery and history selection in other prompts remain separate scenarios.

At 80×25, the [paired Windows overwrite replay](../evidence/hiew-8.63-windows-search-overwrite.json)
compared the default edit mode in both Search fields. Replacing `E` in
`ABCDEF` produced `ABCDZF` and `41 42 43 44 5A 46` and matched at `08h`.
Replacing the high digit of `43` with `5` produced `41 42 53` and `ABS` and
matched at `19h`. Draft, edited cells, caret, match offsets, and unchanged
source bytes agreed in both applications. F1 in HIEW reported the absent
Help companion. F1 in hiewbie opened Search Help. Escape restored the edited
query and caret in both cases. The [native PTY replay](../../scripts/pty_smoke.py)
also checks hiewbie's contextual Help in both fields.

The [paired Calculator and filename-mask replay](../evidence/hiew-8.63-windows-prompt-history.json)
compared licensed HIEW and hiewbie in Windows ConPTY, then replayed hiewbie
in a macOS PTY at the same 80×25 size.
Page Down listed the two accepted values with the newest first. Esc returned
to the unsubmitted draft and its interior caret in both prompts. Enter on
the older expression recalled it while retaining the last result until the
next Enter. In Files, recalling the older mask left the previous filter
active, and Esc retained that filter and its file list. The candidate PTY
replay also checks that rejected paste leaves the draft, caret, and previous
result or filter intact. The original clipboard behavior was outside this
comparison.

The [Files Help replay](../evidence/files-filter-help-acceptance.json) verifies
hiewbie's Ctrl+G fallback in Files and its mask field. The Filter row in
Files Help opens the same mask prompt as F10. A paste while Help is open
leaves the draft and caret intact. Mask History owns its keys and shows no
F1 action. Canceling the draft preserves the applied mask and the file list.
These are candidate checks for hiewbie's Help and input handling.
The [legacy modal Help replay](../evidence/legacy-modal-help-acceptance.json)
verifies the corresponding Ctrl+G routes in History, Search, and Strings.
Space runs the alternate-path, Asm, Filter, and Store commands from their
contextual Help. The nested search assembler and Strings fields have their
own Help. The replays check exact search offsets and Store bytes after
leaving Help, along with draft preservation and explicit submission. The
follow-up replay verifies the shared Help shortcut in Calculator, Save Copy
As, Read block, and CodePg. In the licensed Calculator, pressing Ctrl+G with
the caret on the `2` in `9+2` replaced it with a bullet glyph and moved the
caret right. Hiewbie opens Help and preserves the draft and caret on return.

The [paired assembly and block prompt replay](../evidence/hiew-8.63-windows-assembly-block-prompts.json)
compared the Code assembler and the Write block and Read block filenames at
80×25 on Windows ConPTY. Alt+X and Ctrl+End trimmed the assembler and Write
block fields at the caret. Shift+Insert
inserted clipboard text in both editors. Ctrl+V left a cleared field empty
in HIEW and inserted the clipboard text in hiewbie. Page Down in the original
assembler showed `No history exists` after staging two instructions.
Hiewbie keeps successfully staged instructions in session history. In Write
block, both editors recalled the published filename into the draft without
writing a file. Esc from history restored the prior draft and caret, and
canceling the export left the source and the published file's bytes and
modification time intact.

In Read block, Alt+X trimmed the draft filename and Shift+Insert pasted a
filename in both editors. Ctrl+V left a cleared filename empty in HIEW and
inserted the clipboard text in hiewbie. Before any import, HIEW's Read block
history already contained the filename published by Write block. After an
import, it listed the new input filename first. Hiewbie's separate Read block
history started empty. Canceling the input prompt preserved the source bytes
in both editors.

The [paired fill prompt replay](../evidence/hiew-8.63-windows-fill-prompts.json)
used a generated three-byte mark in a 16-byte file at 80×25 in Windows
ConPTY. Alt+X trimmed the ASCII pattern `BDZZ` to `BD` at the caret.
Page Down opened an empty history. Esc returned to the draft at the same
caret, and Enter cleared the draft without filling. After accepting and
reopening a fill with `7E`, both editors showed `7E`. Typing `A2` replaced
that draft, Esc from history restored `A2`, and Enter recalled `7E`.

F7 opened the nested assembler. Both editors appended `F8` for `clc`.
Ctrl+End trimmed `stcZZ` to `stc`. Page Down listed `clc`, and Esc left `stc`
and its interior position intact. Shift+Insert pasted into both prompts.
In the cleared fields, Ctrl+V inserted into hiewbie and left HIEW's fields
empty. Esc from the nested assembler retained the appended `F8` in the fill
form. Canceling preserved the source bytes and timestamp. HIEW applied the
three `7E` bytes on Enter. Hiewbie staged them on Enter and published them
on F9. The [macOS PTY replay](../../scripts/pty_smoke.py) also checks rejected
control, oversized, and unrepresentable input, restores the draft caret
after Help and history, and checks the exact file bytes before and after F9.

The [Fill block paste replay](../evidence/fill-paste-acceptance.json) checks
the hiewbie prompts with the Windows clipboard. Malformed Hex text and a
character outside CP437 leave the entire fill pattern intact. The nested
assembler rejects control characters, non-ASCII source, and input over
256 bytes while keeping its draft and caret. Enter appends the assembled
byte, a separate Enter stages the fill, and F9 writes the exact marked bytes.

The [packaged Chromium paste record](../evidence/browser-prompt-paste-acceptance.json)
checks Write character and Assembler. It replaces a selected draft with a three-byte
UTF-8 character and then a four-byte character, compares the caret and draft
before and after Help, and verifies the exact edited Text download. Rejected
pastes preserve the instruction draft and selection. Pasting valid assembly
source leaves the file unchanged until the user separately reviews and applies
it. See [#368](https://github.com/stokaro/hiewbie/issues/368).

The [document paste replay](../evidence/native-document-paste-acceptance.json)
checks hiewbie's rejection of bracketed paste with a pending high digit.
The macOS PTY covers Hex and Decode; Windows x64 raw ConPTY covers Hex.
Both check the preview and caret, the bytes and timestamp before F9, and
the single changed byte after F9. See
[#371](https://github.com/stokaro/hiewbie/issues/371).

Save Copy As and Export patch also use hiewbie's field editing and history.
Recovery copies and patch exports are hiewbie workflows.

CodePg, the extracted-strings filter, the extension manifest path, and typed
integer values also use the shared native field editor. The CodePg observation
covers clipboard insertion and the nested Page Down notice. Further original prompt
observations belong to the reference inventory in
[#24](https://github.com/stokaro/hiewbie/issues/24).

| Field | Input and initial edit mode | When history records a value |
| --- | --- | --- |
| CodePg | Decimal digits, up to five. The first edit by typing or paste replaces the preset. | Page Down shows the empty history notice. The applied code page becomes the next preset. |
| String filter | Unicode scalar values up to the filter limit. The caret starts at the end and inserts by default. | After a valid filter starts a collection |
| Manifest path | UTF-8, up to 4096 bytes. The field starts empty in overwrite mode. | After the local manifest is loaded and accepted |
| Dword or Qword value | ASCII, up to 32 bytes. The first edit by typing or paste replaces the preset. | After a checked integer is accepted, with separate histories by width |

These fields support caret motion, clear, trim to end, and Insert. Page Down
opens field history or the CodePg notice. Histories hold up to 32 accepted
entries per field for the session.
Enter in history recalls an entry without confirming it. Esc closes nested
Help, history, or the CodePg error notice before canceling the field. Paste is
bounded field data and validates before it changes the draft. F1 opens field
Help while the prompt is active.

H21 candidate verification also covers PE directory descriptors, resource paths,
relocations, file-only certificates, and checked metadata/data navigation in
the shared T browser. Bundled `[HeaderPE]` lines 601–605 document F10 Dir,
F11 TLS navigation, F12 Resour and Alt+F6 resource strings. The candidate
implements F10, F11, and F12 with the shared record model. F11 follows the
first stored file-backed callback. The registered Alt+F6 list on the
generated PE string-table fixture uses a cyan panel with decimal ID and
hexadecimal Lang columns at 80×25 and 100×35. Up and Down move the selected
row. Enter leaves the selection and panel in place. Esc returns to the PE
header. F9 opens a nested filter without changing the selected row. The
first list frame has a blank F9 slot, and the Filter label appears after the
first list action. Enter applies a case-insensitive, full-value UTF-16 mask
and displays it in the bottom border. Esc leaves the previous mask in place.
Registered HIEW matched `b*` to Beta and required two question marks for the
fixture's supplementary character. The paired comparison covers the list
and filter panes, including caret positions, at both sizes. All 45 paired
frames matched. At 80 columns, independent Shift press and release records
also confirmed the filter's Help label behavior.

A separate [registered Windows observation](../evidence/hiew-8.63-windows-pe-resource-string-help.json)
checks the first F1 in the list. At 80×25, F1 reveals the F9 Filter caption
without changing the resource panel. F9 opens the mask field with its F1
Help label. Escape restores the original list body. Hiewbie adds contextual
Help to the list through F1 and Ctrl+G. Space on Filter opens the same draft
as F9 and retains the selected resource.

On 2027-01-01 the licensed Windows copy replayed three actions from the author's
tips on generated PE32 and PE32+ files at 80×25:

| List | Key | HIEW 8.63 |
| --- | --- | --- |
| Resources | Tab | Adds the column `Offset` between type and size, with the address of the payload relative to the image base, and not its offset in the file. Tab again removes it. |
| Resources | `*` | Marks exactly the payload as a block. The list stays open and there is no message. |
| Strings | Ctrl+Enter | Closes the lists and goes in Decode to the first `push` of the string's ID. ID 2 found `push 2`, ID 1001 found `push 3E9`. In the PE32+ file, where the code loads the ID with `mov edx`, it stopped with `Target not found`. |

Empty slots are hidden, and the Western Windows preview substitutes question
marks for fixture characters outside its repertoire. Hiewbie adds J and R
for checked value and source navigation.
[Paired Windows list and filter evidence](../evidence/hiew-8.63-windows-pe-resource-strings.json).
[#164](https://github.com/stokaro/hiewbie/issues/164),
[#379](https://github.com/stokaro/hiewbie/issues/379).

#### Paired PE directory, import, export, and resource tables

For a generated PE32+ with a COFF file symbol, N and A in the registered
HIEW 8.63 summary leave the screen unchanged at 80×25 and 100×35. Hiewbie
exposes the symbol list through N and the selected auxiliary records through A.
F1 or Ctrl+G opens Help for each panel. The paired replay checks the shared
F6 route from metadata Help and the exact file position reached by Enter in
the auxiliary panel. [PE metadata and COFF Help evidence](../evidence/pe-metadata-help-acceptance.json)

Registered HIEW 8.63 and hiewbie opened the same generated PE32 and PE32+
fixtures in Decode at 80×25 and 100×35. The following table records the
historical differences in that run. The [H21 navigation replay](../evidence/header-navigation-acceptance.md)
tracks the later fixes and the remaining presentation differences.

| Header key | HIEW 8.63 | hiewbie at the measured revision |
| --- | --- | --- |
| F10 | Starts at Export and shows each directory's stored address and length. After three Down keys, Enter on the absent Exception row leaves the panel and address in place. Esc returns to the header. | Starts at the COFF symbol table. The same Down sequence selects Resource and Enter follows its directory bytes at file offset `C00h`. |
| F7 | Enter on the named delayed import goes to file offset `240h` in Decode. | Enter on the same import goes to the checked pointer slot at file offset `450h`. The bound dependencies also appear in the parsed list. |
| F9 | Enter on forwarded export ordinal 2 opens the stored forwarder string in Hex at file offset `B90h`. | Enter keeps the exported symbol selected. The details show the forwarder and the export table entry at file offset `B44h`. |
| F12 | After Down, Enter follows the second resource payload at file offset `D04h` in Decode. | The same sequence reaches `D04h` through the shared structure list. |

An additional registered run at 80×25 on each fixture observed F5 and Enter
opening the selected Export directory in Hex at file offset `B00h`. F5 on
the absent Exception directory kept the table open. F5 on Security opened
the file-only certificate table at `1300h`. Within Imports, F7 opened a
separate ordinary DLL list and F8 opened the delay DLL list.

A Windows Server Core x64 follow-up checked F10 and F5 on directory 11
in both PE32 and PE32+ at 80×25 and 100×35. HIEW labeled the row
`Bound Import` and hiewbie labeled it `BoundImport`. The two programs
displayed RVA `1350h` and size `60h`, then opened Hex at VA `401350h`
with the same first bytes from file offset `550h`. The dependency and
forwarder fields were still stored metadata.
[Coverage fixture](../../tests/fixtures/pe_workflows.rs)

Hiewbie's F10 now starts with the stored data-directory entries and uses F5
or Enter to open checked payloads in Hex. F9 opens the checked forwarder
string in Hex and keeps the table entry available through R. Both jumps place
the destination on the first byte row. The
[navigation replay](../evidence/hiew-8.63-windows-pe-hex-navigation.json)
checks these transitions on both PE classes at both window sizes.

A registered HIEW 8.63 follow-up selected MIPS GP, directory index 8, after
eight Down keys in F10. In generated PE32 and PE32+ files at 80×25 and 100×35, Enter
opened the GlobalPtr RVA `1040h` in Hex at file offset `240h` with a declared
size of zero. At 100×35 a zero-fill RVA `2010h` closed the dialogs and left
the underlying position in Decode. The original followed `1040h` when the
size was changed to four. Hiewbie leaves zero-fill and nonzero-size rows
selected for raw descriptor inspection and follows uniquely backed pointers
with the required size of zero.
[Microsoft PE directory definitions](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#optional-header-data-directories-image-only).

A registered follow-up at 80×25 and 100×35 on both PE fixtures exercised
Enter in the ordinary and delay pickers. Enter replaced the Imports rows
with the selected descriptor's imports and kept the underlying editor
position. Esc from the picker kept the previous list and selection. Esc
after applying a filter returned to the PE header. Hiewbie implements the
same selection flow in its checked-record view and adds Alt+F6 to restore all
imports and R to open the DLL descriptor's file bytes. The contemporary
candidate used Enter to open the checked slot from the Imports list. The
[DLL picker replay](../evidence/hiew-8.63-windows-pe-dll-pickers.json)
checks the three transitions on both PE classes at both window sizes.
A [paired DLL Help replay](../evidence/hiew-8.63-windows-pe-dll-picker-help.json)
with the Help companion installed found that F1 left both HIEW pickers
unchanged at 80×25 and 100×35 on PE32 and PE32+. Hiewbie offers
picker-specific Help on F1 and Ctrl+G. It documents descriptor selection and
raw navigation. Escape returns to the selected DLL before Enter applies the
filter.
The [PE table acceptance replay](../evidence/pe-elf-loader-acceptance.md#windows-h21-workflows)
records a current comparison of F10 Dir, F7 Imports, F9 Exports, and F12 Resources.

<a id="pe-import-and-export-lists"></a>

**PE import and export lists.** On 2026-12-22 HIEW 8.63 ran in raw ConPTY on
Windows build 20348 with keyboard flushing off. Generated PE32 and PE32+ files
at 80×25 and 100×35 had 33 to 109 imports from three ordinary and two delay
DLLs, long names, ordinals, 34 exports, an alias, an unnamed export and a
forwarder. F7 and F9 on the summary open the lists
([#1173](https://github.com/stokaro/hiewbie/issues/1173)).

- The frame is 12 columns narrower and 6 rows lower than the screen, so it is
  68×19 at 80×25 with 17 rows and 88×29 at 100×35 with 27 rows. It has no title
  and no text besides the rows. The frame is 30h, `[x]` 38h, a row 31h and the
  selected row 0Fh, with one free cell at each side of a row. The summary stays
  visible, dimmed, under the shadow.
- An import row has a five-digit number, a blank, the name, `│` and the DLL
  aligned to the right. The number is the hint, or the ordinal of an import
  named `<n/a>`. The DLL column is as wide as the longest DLL name, up to 24
  cells; a longer DLL name is cut without a mark. A longer function name ends in
  `→`. Delay imports follow with `║` instead of `│`. They show 0 instead of
  their stored hint, and an ordinal has no name. MSVC names are undecorated in
  this list, so `?Make@@YAXH@Z` reads `Make`. The export list keeps them as
  stored.
- The top border has the DLL mask in its center and the bottom border the name
  mask, both `*` at first. F9 and F10 open the same `Enter filter` field with the
  current mask. No match leaves an empty frame.
- F7 opens ` Import DLLs ` and F8 ` Delay DLLs ` over the list, as high as the
  list and 8 columns wider than the longest name, at least 20. The names are
  sorted without regard to case. Enter puts the chosen name in the top border and
  resets the name mask to `*`. F10 then starts with that name, and a new DLL mask
  replaces the choice. F8 does nothing without delay imports.
- F3 sorts by the number, F4 by name, F5 by DLL. Rows with equal keys have no
  stable order.
- An export row has the ordinal, a blank or `=` for a forwarder, a blank, the
  address with a dot, a blank and the name. A forwarder reads
  `   37= .00403C32 Forward = KERNEL32.Beep`. An unnamed export has an empty
  name, unused ordinals have no row, and of two names of one ordinal HIEW shows
  the last. The bottom border has the name mask, which also matches the
  forwarder's target.
- Both lists scroll only when the selection leaves the frame. PgDn turns a page
  and selects its last row, PgUp its first.

**Damaged and long rows.** On 2026-12-22 the same setup opened generated files
with one damaged row, long names and 20,000 rows
([#1188](https://github.com/stokaro/hiewbie/issues/1188),
[#1189](https://github.com/stokaro/hiewbie/issues/1189)).

- An export whose name pointer does not map, points to an empty string or to one
  without an end has a blank name. The other rows stay.
- An export without bytes in the file, after the image or in the zero-filled tail
  of a section, has the address `.FFFFFFFF`, or `.FFFFFFFF`FFFFFFFF` in a PE32+
  file. An address in the headers is shown as it is. Hiewbie keeps the stored
  address in `Info`.
- An import whose name does not map gives the alert `Import: Invalid data` when
  the file opens. The list shows it as `0 <n/a>│a.dll` with the other rows, and
  Enter goes to its slot.
- When the lookup table does not map, HIEW takes the names from the import
  address table. A descriptor whose DLL name does not map ends the list.
  Hiewbie keeps the DLLs after it and marks the damaged one with
  `<names unavailable>`.
- SymTbl of an ELF file shows `*BADPTR*` for an entry whose name index is out of
  range, and cuts a long name at 24 columns without a mark. SymTbl of a Mach-O
  file shows `nstrx_0F00000` for string index 0F00000h and a section ordinal of
  9 as stored, and a name that does not fit ends in `>` one column before the
  border. Enter does nothing in it. The 32-bit table has the title and columns
  of the 64-bit one.
- All these lists show 20,000 rows. Hiewbie cuts one stored name at 4,096 bytes
  and lists up to 524,288 rows.

Hiewbie shows the same rows. The
[export and import tests](../../crates/hiewbie-core/src/symbols/pe_tests.rs), the
[ELF tests](../../crates/hiewbie-core/src/symbols/elf_tests.rs), the
[Mach-O tests](../../crates/hiewbie-core/src/symbols/macho_tests.rs) and the
[symbol table screens](../../crates/hiewbie/src/terminal/header_reference_tests.rs)
keep them.

A cell comparison of 15 replays of these keys, on files without MSVC names and
aliases, found the same lists and DLL windows in hiewbie. Only two rows with
equal numbers changed places after F3. The status row keeps the bytes of the
view in both. `Info`, `Raw` and the alias rows are hiewbie's own
([HDR-26](../ux-deviations.md#hdr-26), [HDR-28](../ux-deviations.md#hdr-28),
[HDR-29](../ux-deviations.md#hdr-29)). HIEW 8.63 shows decorated C++ names as
stored, and F5 does nothing in the export list. The
[list tests](../../crates/hiewbie/src/terminal/pe_lists_tests.rs) keep the
frame, columns, colors, masks and paging.

A registered Windows x64 follow-up at 80×25 and 100×35 used generated PE32
and PE32+ files with three ordinary DLL descriptors and an independent delay
import. HIEW kept the neighboring DLLs visible when the middle descriptor
had an empty name or its IAT lacked the required matching terminator. The
empty name appeared blank in the picker. With the mismatched IAT, HIEW
listed the middle import and reported that its target was unavailable when
asked to follow it. Hiewbie keeps the checked neighbors and delay imports
and represents the damaged group by its descriptor. The picker labels an
empty name by descriptor ordinal, and R opens the descriptor at file offset
`714h`.
[Generated fixtures](../../tests/fixtures/pe_loader.rs).

Registered F12 runs on both PE classes at 80×25 and 100×35 covered
resources with shared data entries and resources with distinct types,
payload sizes, and offsets. On the distinct fixture, F2 sorted by numeric
type, F3 by ascending payload offset, and F4 by descending payload size.
Repeated presses kept that order, and sorting kept the selected payload.
On the shared-entry fixture, sorting could switch the selected name to an
alias of the same payload. Hiewbie keeps the exact selected record and
uses source order for ties.

F9 Store seeds the filename with the resource type and name joined by an
underscore. Esc returns to the resource list. Enter wrote the three
expected bytes on the distinct fixture. In a separate run, the same action
replaced a longer existing destination with exactly those bytes. Hiewbie
requires an extra confirmation when replacing an existing file and uses
the native staged export path. The
[paired resource replays](../evidence/hiew-8.63-windows-pe-resource-store.json)
record sort order, selection, and the exact exported bytes. The two
applications retain their own panel layouts.

Eight registered Exports runs used the generated distinct-name fixture
on both PE classes at 80×25 and 100×35. F2 restored ordinal order
`1, 2, 3, 4`. F3 used the ascending stored target addresses, including
the address of the forwarded export's string, giving `3, 1, 4, 2`.
F4 put the unnamed forwarder first, then the named rows in alphabetical
order `2, 3, 4, 1`. Repeating a sort kept the order and retained the
selected ordinal 2. F9 opened the name mask field. Applying `a*` left
only ordinal 3, `alpha`. Reopening and canceling the field retained the
filter and selected row. At 80 columns, `A*` also matched `alpha`, while
`#2` returned an empty list. `*forward*` matched the local forwarder string
for the unnamed entry and for the named export `route`. The latter also
matched `r*`. Hiewbie uses the same keys, matches names and strings from the
shared symbol table, and keeps raw table and forwarder-string navigation
available after sorting or filtering. The
[paired export replays](../evidence/hiew-8.63-windows-pe-export-sort.json)
record the checked ordering, selection, and mask results.

The registered Imports runs used PE32 and PE32+ files containing two
ordinary descriptors and one delay descriptor. F3 grouped the named entries
with displayed ordinal zero before ordinal 17, and equal-ordinal row order
varied after other sorts. F4 put the ordinal-only row first, then the named
rows in alphabetical order. F5 grouped the rows by DLL name. Each sort
selected its first row. F9 applied the
name mask `a*` and F10 applied the same mask to DLL names. Both retained only
the `alp.dll` import `aardvark`. Reopening and canceling either field preserved
its mask. Applying name `a*` and DLL `p*` together left the original list empty.

F11 Refer on `probe.dll!named_symbol` left Imports and selected the first
instruction referencing its slot at file offset `240h`. Refer on
`demo.dll!external` showed a miss and left the reference editor at file
offset `80h` after dismissal. Hiewbie preserves the editor position on a miss.
The bundled Help describes RefAny in connection with the name filter.
Follow-up Windows runs used separate calls through ordinary and delay-load
slots. F12 was inactive with the default mask, a single name match, or no
name matches. A name mask matching multiple imports enabled F12. With name mask `*a*`
and DLL mask `d*`, F12 found the earlier call through the hidden `alp.dll`
slot. With `*l*`, it skipped the earlier ordinary load from that slot, and
Ctrl+Enter found the next call through a different slot. A separate `*n*`
run stopped at file offsets `200h` and `20Fh`, where the fixture has no
import call. Hiewbie requires a checked indirect call or jump and selects
`224h` and `240h` in that run.

Hiewbie uses the same measured sorting and filtering keys and F11 slot
reference lookup. Equal sort keys retain stored table order. Its checked
record panel also retains bound dependencies and raw metadata traversal. The
[paired import replays](../evidence/hiew-8.63-windows-pe-import-sort.json)
record the checked outcomes for the selected slot. Hiewbie also supports
F12 using a single checked x86 scan and both Ctrl+Enter and Ctrl+F6 for
continuation. The [paired RefAny runs](../evidence/hiew-8.63-windows-pe-refany.json)
record the checked outcomes and the navigation difference.

Additional registered Enter runs covered PE32 and PE32+ at 80×25 and 100×35.
Enter on the ordinary import selected its `mov` at file offset `210h`,
before the call at `224h`. Enter on the delay-load import selected its first
call at `240h`. A missing reference produced a notice, and dismissal left
the original at file offset `80h` on these inputs. Hiewbie routes Enter
and F11 through the same bounded reference scan and keeps the original
document position on a miss. J opens the checked slot and R opens the
storage record. Runtime destinations remain unresolved.
[Windows comparison](../evidence/hiew-8.63-windows-pe-import-enter.json) ·
[Native PTY recording](../evidence/pe-import-reference.cast).

A generated PE32 and PE32+ follow-up placed the named forwarder for ordinal
2 at the final byte of the export directory without a terminator inside
that directory. Registered HIEW 8.63 displayed the single character and
followed its file position `7FFh` into Hex at 80×25 and 100×35. Hiewbie
keeps that forwarder selected with an unavailable target and leaves the
underlying editor address in place. R follows its four-byte address-table
record at `744h`. The valid exports remain selectable. This is a deliberate
bound on the interpretation of the forwarder.
[Generated fixture and navigation checks](../../tests/fixtures/pe_export_recovery.rs).

Generate these fixtures with `rustc --edition 2024 tests/fixtures/pe_workflows.rs -o pe_workflows`
and `./pe_workflows OUTPUT_DIRECTORY`. The
[paired PE table record](../evidence/hiew-8.63-windows-pe-workflows.json)
identifies the measured revision and fixture offsets. The remaining directory,
symbol, and resource interactions are tracked in
[#218](https://github.com/stokaro/hiewbie/issues/218).

The registered HIEW 8.63 run opened a generated MZ in Hex and displayed
the 14-field DOS summary in a centered gray 48×18 panel. F2 GoOvr, F4 Image,
F5 Entry, and F10 GoHdr selected the overlay, load module, entry, and header
bytes respectively. F6 NewExe left the summary in place on the fixture with
no newer header. Hiewbie uses checked file ranges for these jumps and
preserves diagnostics for rejected chains. On the generated contiguous
overlay chain, F12 Next and F11 Prev move between DOS headers while preserving
the Hex cursor. The commands stop at the chain ends. F8 selects the last
checked header at or before the cursor, including inside the first overlay
and in the tail after the third image. The entry field is header-relative.
F5 and F4 both follow absolute file offset 180h on the first overlay of
this fixture. Padding at the root overlay boundary disables Next, while
GoOvr still selects the first padding byte. Hiewbie uses checked boundaries
for the same overlay navigation. A later licensed run measured F3 Edit on the
root and first overlay. HIEW lists exact two-byte fields, uses a hexadecimal
value prompt, stages Enter in the list, and writes on F9 Update. Escape from
the value prompt and field list preserves the bytes. Since #957 hiewbie opens
the same list on F3 and stages it on F9; its reviewed prompt with an explicit
preview plus stale and read-only rejection is F3 in the H field list.
The macOS PTY revalidation verifies review cancellation, one-step Undo and
Redo, and an exact F9 save for the generated root and overlay at both sizes.
[Paired Windows MZ evidence](../evidence/hiew-8.63-windows-dos-mz.json) ·
[Structured editing evidence](../evidence/hiew-8.63-windows-header-editing.json).

On the registered Windows build, opening the same generated bytes under
`.com` and `.bin` names started in Text at zero. Enter opened Hex and then
Decode in `a32`, with the short branch displayed as a jump to 0004h. F8
left the Decode viewport in place. In a separate Hex run, Base `100` showed
the first byte at 0100h, Goto `104` selected file byte 4, and Goto `FF`
reported a range error. Enter still selected `a32` and displayed the short
branch to 0104h. The explicit checked DOS COM mapping is a hiewbie extension.
[Registered Windows observations](../evidence/hiew-8.63-windows-com.json)

On the registered Windows build, HIEW identified both generated MZ-chained
LE and LX files. In Hex, F8 opened the linear executable summary and F6
opened the object table with two rows. F5 attempted to prepare fixups and
reported an error on these fixtures. Dismissing it exposed the entry at
linear address `00010010`. The follow-up fixtures with encoded fixup
records produced the same error. After dismissal, the first displayed byte
at that address was `90` in the LE run and `C3` in the LX run. Hiewbie uses
the checked page map and exposes the fixup records separately. In a third
run with two Open Watcom-linked fixtures, F5 reached `00010000` in both
formats without a persistent error dialog. Hiewbie's CLI showed the same
entry bytes and agreed with `wdump` on both fixup records. The paired Windows
console run at 80×25 and 100×35 matched 37,184 glyph and color cells across 28
summary and object-table panel states. Escape restores the summary. Enter
follows the selected object. Reopening from a mapped byte selects its object.
That candidate differed in the title address domain and wide function-key bar.
Further Windows observations at both sizes show F2 Flags opening a gray
64×16 panel with empty function labels. Enter or Escape restores the linear
summary. F8 OldHdr replaces the summary with the 44×16 DOS panel. F8 NewHdr
restores the newer header, and Escape from OldHdr returns to Hex. The DOS
panel shows the entry offset and offers NewExe as a separate jump.
F10 EntDDB leaves the screen unchanged on the tested ordinary LE and LX
fixtures.

A Windows x64 ConPTY comparison against hiewbie `b3c5431` matched all
29,152 panel glyph and color cells in 26 states. This includes four
nonzero flag variants, the DOS stub, and returns to the summary. Padding
and shadows matched in the eight baseline Flags and OldHdr frames.
The compact footer glyphs matched in those panels. Slot-number colors
and the inactive Edit styling differ, and the wide footer distributes its
slots differently. Two native macOS ARM64 PTY cases verified the panel
transitions, NewExe's checked jump, original bytes and modification time,
and terminal cleanup. A second Windows x64 comparison against `2f2d8b0`
matched 13,920 panel cells in 12 states on synthetic LE and LX files with
device flags and optional exports. F10 left the entire screen unchanged in
both programs for all six inputs.

Two independently assembled Open Watcom VxDs exposed export ordinal 1 at
file offset `11B4h`. Hiewbie also found the control procedure's fixup from
`11CCh` to `1A8h`. In registered HIEW, EntDDB left the summary unchanged on
both linker-produced files at both sizes. F9 Export on the dynamic driver
showed the nonresident name `PROBE_DDB`. Enter opened Decode at the
descriptor. On the synthetic LE/LX images, the export list showed the
resident name for ordinal 1 and a separate unnamed forwarded entry.
The Windows comparison against `4063327` covered 30 export and filter
states. Of 42,840 cells examined, 42,830 matched. The remaining ten glyph
differences come from the checked file offset `1410h` on the reordered LE
fixture, where HIEW displays `410h`. Both programs leave the summary
unchanged for an empty export table. The linked VxD opened Decode at
`0001100Ch` in both programs. That hiewbie build showed the checked address
in the row where HIEW showed the export name. Hiewbie also lets R inspect the exact
entry record and opens packed targets read-only. Its unresolved
forwarders leave the selection and file cursor in place.

In six paired Windows runs at 80×25 and 100×30, both programs showed the
resident name `Run` in the first Decode row on the synthetic LE and LX files
and the nonresident name `PROBE_DDB` on the linked VxD. The titles retained
the numeric linear address. Hiewbie presented the decoded name with a plain
colon and kept the opcode column aligned. Its checked LE jump reached
`1410h` and displayed `C3`, which is the export byte in the generated image.
The reference displayed `90` from the nominal slot at `410h`.
[Paired export landing observations](../evidence/hiew-8.63-windows-linear-headers.json)

Twelve further paired runs at 80×25 and 100×35 cover the F9 list, the
three sort keys, filter cancellation and clearing, and Enter on zero-filled
and externally forwarded entries. Both programs keep the active mask after
Escape. With an empty mask, HIEW lists unnamed entries and hiewbie restores
the full list. Hiewbie sorts by checked stored offsets and leaves the address
blank for a zero-filled entry. HIEW sorts by its displayed nominal offsets.
On the measured LE zero-filled entry, HIEW opens a modal at the original
position. For the LE ordinal forwarder and both LX cases it opens Decode at
the end of the fixture. Hiewbie preserves the selection and file cursor in
all four cases. R follows the exact entry record and Backspace restores the
origin. [Export list and refusal evidence](../evidence/hiew-8.63-windows-linear-headers.json)

F7 Import opens a centered cyan list above the summary. Down moves the
selection and Enter or Escape restores the summary. Files with no module
imports retain the summary after F7. On separately linked LE and LX fixtures,
paired Windows runs from Hex and Decode confirmed the object selection, import
list, OldHdr and NewHdr returns, and F5 Entry at linear address `10000h`.
Selecting the second object reached `20000h`. Decode started at the object,
including when its bytes were already visible. A separate set of paired
Windows runs followed 72 file positions in Decode. Both programs use automatic
16-bit Decode through the DOS prefix, including a gap after the declared DOS
load, and switch to automatic 32-bit Decode at the LE or LX signature.
[Linked header navigation and DOS prefix replays](../evidence/hiew-8.63-windows-linear-headers.json)

The Windows comparison against `2b42481` matched all 9,984 glyph and color
cells in 16 panel states across both sizes. Two native macOS ARM64 PTY cases checked module selection,
return, raw record navigation, and unchanged file bytes and modification time.

On the Open Watcom-linked LE page-kind probes, all eleven Entry and object
routes showed the same physical bytes. Kind 4 did so even when its first
descriptor had ordinal zero. The linked LX controls and mutations expose
a different pattern. Kind 4 and EXEPACK:2 again display the original
physical page, the iterated variant shows the DOS header, and the invalid
and zero-filled entries remain at raw offset zero. These observations
describe reference navigation on the measured files. Hiewbie preserves the
raw descriptors, does not resolve an unavailable absolute or logical page,
and opens checked packed bytes through an explicit read-only action.
[Windows LE/LX observations](../evidence/hiew-8.63-windows-linear-headers.json).

H21's NE header Help identifies F4 GoHdr, F5 Entry, F6 SegTbl and Ctrl+F2
for the raw segment-table position. H16's Goto documentation describes
NE packed and current-segment dotted offsets. Generated tests exercise these
controls in hiewbie. The registered Windows comparison measured the original
NE summary and segment table on linked Win16 and OS/2 images at 80×25 and
100×35. The original uses a 72×15 summary frame and a 68×13 cyan segment
frame. Enter from the segment table closes both dialogs and follows the
selected segment. Escape returns to the summary. Hiewbie renders the
measured F8 and F6 frames and follows checked targets. Its F6 area column
shows declared placement, including allocation-only and iterated rows. An
unbacked row keeps the cursor in place on Enter and retains the exact raw
record on R. F2 Flags opens a read-only explanation of the three flag bytes.
F7 ModRef opens the cyan module list when references exist. Enter and Escape
return to the header. F8 OldHdr replaces the NE summary with the DOS stub,
and Escape returns to the document. F9 Export opens a cyan list of names
with ordinal, file-offset, and name sorts. Sorting preserves the selected
export. Its nested filter treats `Z*` and `z*` equivalently and Escape
keeps the active mask. Enter follows the selected export and switches to
Decode. Reopening from Decode shows packed NE addresses. Hiewbie uses the
loader records and checks target availability and document generation before
changing the cursor and view.

A paired Windows run on Win16 and OS/2 files linked with two stored segments
verified F6 selection before and after a segment jump, GoHdr and Ctrl+F2 raw
positions, F5 Entry, and the inactive SelfLd action. In the export list opened
from GoHdr, HIEW showed the packed address and hiewbie showed the physical
file offset. Both followed `Probe` to `NE.00010000`. Backspace returned
hiewbie to the Hex origin at `70h`. HIEW remained at the export in Decode.
[Linked NE navigation measurements](../evidence/hiew-8.63-windows-ne-headers.json)
A native regression damages one counted module name and checks that F7 still
shows the other module and F5 still reaches the entry. The damaged module
remains available as a raw ordinal record through T and R.
[NE damaged module regression](../../crates/hiewbie/src/terminal/structure_tests.rs)

On the generated iterated-segment fixtures, Enter in SegTbl opened the
packed stream at `NE.00040000`. F5 Entry from Hex selected the stored byte
at `NE.00040006` while keeping the aligned row at `.00040000`. A separate
paired Windows replay matched the five measured segment-table states and
those two Hex jumps for both Win16 and OS/2 at 80×25 and 100×35.

The NE header labels F10 `SelfLd`. It left the registered HIEW summary
unchanged on fixtures with numeric marker 00A0h, that fixture with the
self-loading bit clear, and the numeric 00A1h fixture. The candidate replay
matched the label cells and 32 measured inner frames at both sizes.
F5 Entry and Enter from SegTbl showed the same packed addresses in the
title and first Hex row.

On the ASCII A0 fixture, SelfLd opens a nested gray panel with marker
value 3041h, the reserved words, and six procedure slots. Escape restores
the NE summary. F2 ReLoad, F5 Start, and F6 Exit follow the checked
non-additive relocations. On the mixed fixture only Start is active.
Hiewbie also exposes the exact pointer slots and checked zero-addend
destinations through the shared structure list.

Hiewbie also opens local Help with F1 or Ctrl+G in SelfLd. Space follows
the selected checked procedure, and Escape restores the self-loader panel.
The [candidate replay](../evidence/legacy-header-help-acceptance.json)
covers these routes in a macOS PTY at 80×25 and 100×35, alongside navigation
and return in NE, LE/LX, and NetWare flags and module panels.

On generated LINK 4 NE files with the segment table at relative `34h` or
`36h`, HIEW displayed a target OS value of `20h` from the segment
descriptor. At `40h` the recorded zero OS value appeared in hexadecimal
and decimal. All three fixtures opened SegTbl and reached
`NE.00010004` via F5 Entry. In the paired 100×35 comparison, all three
segment lists and the full header's summary and flags panels matched.
Hiewbie marks the unavailable OS, resource count, and extra flags fields
in the compact layouts. The remaining panel differences follow from those
fields.
The LINK 3 fixtures exercise layouts with and without a recorded alignment
word. F5 in both programs reaches `NE.00010004` when the word is present.
For segment tables beginning at `30h` and `32h`, HIEW instead shows shift
32 or 1 from the table and F5 follows raw offset `5h` or `6h`. Hiewbie
uses the conventional default and reaches the checked entry for both of
those files.
The follow-up with changed program and application flags and a stored data
segment confirmed the alignment difference below the `34h` boundary. With a
recorded word, both programs reached the same entry and data-segment
positions. When the third segment had a declared allocation and no stored
bytes, HIEW followed file offset zero. Hiewbie left the segment list open
and explained that the selected row had no file-backed target.
[Paired NE measurements](../evidence/hiew-8.63-windows-ne-headers.json)

The bundled H21 NetWare header Help identifies F5 Entry, F6 Exit, and
Ctrl+F2, Ctrl+F9 and Ctrl+F10 for the custom, code and data file offsets.
Registered HIEW also shows module flags with F2, follows the unload procedure
with F4, and opens the autoload library list with F7. In that list, Enter
returns to the summary without changing the file position. F4, F5, F6, and
Ctrl+F9 enter code-relative Hex addresses. Ctrl+F10 enters initialized data at
data-relative zero. Ctrl+F2 enters custom data at its physical file offset.
The current payload is marked with `*` when the summary is reopened.

The [paired Windows NetWare measurements](../evidence/hiew-8.63-windows-netware-headers.json)
compare the summary, flags and autoload frames at 80×25 and 100×35 using generated
NLM, LAN and DSK fixtures. All 10,558 measured glyph and color cells and all 17
checked title and first-row address pairs matched. The evidence records the
candidate revision and the comparison scope.

On linked modules with modified fixed header versions, HIEW opened the
NetWare summary only for the measured version 4 control. On the linked
`SHARELIB` host, the measured summary showed the regular host fields and
F5 followed the host entry. The shared code, data, and fixup offsets are
available through hiewbie's numeric extended header fields.

A separate registered run inserted an optional NetWare version record after
the variable header. F8 added a Version row below Thread name while leaving
the fixed Module version at 4. The observed revision characters for 0, 1,
2, and 56 were `0`, `c`, `d`, and `Ü`. The displayed day was zero in the
measured fixtures. Hiewbie preserves the actual day in its checked numeric
field view.

The candidate replay uses the same five generated fixtures in Windows at
80×25 and 100×35. Across 30 summary and Flags frames, every measured glyph
and visible color matched. On blank cells to the right of the Flags close
indicator, only the foreground attribute differed. The Enter-to-Hex and
F8 → F2 → Escape → F5 workflow also passed on the native Apple Silicon PTY.

A later licensed run opened F3 Edit on generated NLM, LAN, and DSK controls at
80×25 and 100×35. HIEW listed the numeric fields with exact offsets and used
the same staged Enter plus F9 Update workflow as DOS. The #957 run measured
the list: the same 23 fixed fields, also for modules with a product version
or auxiliary records. Since #957 hiewbie opens that list on F3. F3 in the H
field list opens its reviewed prompt for every parsed numeric field, optional
ones included, refreshes the summary and procedure targets after
confirmation, and withholds absent, clipped, unsupported, or packed fields. The reference process also wrote a
generated file carrying the Windows ReadOnly attribute; hiewbie deliberately
keeps explicit read-only mode immutable.
On the macOS ARM64 PTY, each NetWare type saved only the entry field's four
bytes. View mode labeled code rows by their mapped addresses. Edit mode
showed the corresponding physical addresses and kept the selected byte.
[Structured editing evidence](../evidence/hiew-8.63-windows-header-editing.json)

With longer variable header fields, the last byte used for the summary's
version row is at `C1h`. The row is absent when the marker extends beyond
that byte. When the marker fits, numeric bytes past `C1h` appear as zero.
For example, the stored year 2025 displays as 233 when only its low byte
fits. The linked Open Watcom NLM, LAN, and DSK have their marker at `C1h`,
so all three summaries omit the row. The paired replay matches the six
boundary summaries and all 12 entry and exit jumps. Only blank foreground
attributes differ in the measured linked Flags panels.
[NetWare optional version replay](../evidence/hiew-8.63-windows-netware-headers.json)

A registered Windows console replay at 100×30 used NLM, LAN, and DSK
modules generated by Open Watcom. In Decode at host code offset `0Fh`,
F6 followed the call at code offset zero in all three modules. Ctrl+F6
reported an exhausted search. The same fixtures contain one local
code-base fixup in a code operand and one in initialized data.
Hiewbie exposes both stored sites in Hex after the call.
[NetWare reference measurements and fixture details](../format-records.md#netwarex86-nlm-lan-and-dsk)

The Windows H21 observation and supplied PE32+ header screenshot show an inset
double frame, gray fill, black shadow, and two columns separated by a single
line. The PE summary uses the checked COFF and optional-header fields. The
section table follows the observed columns and inverse selection. F4 GoHdr
follows the PE signature. Escape from a child view returns to the summary.
The [paired PE summary replay](../evidence/hiew-8.63-windows-pe-summary.json)
covers eight combinations of PE32 or PE32+, 80×25 or 100×35, and UTC or
Hawaiian Standard Time. A fixed COFF timestamp checks both the date and time
across a day boundary. Alt+F9 marks UTC explicitly in both editors, including
on the UTC host where the displayed time is identical in either mode.
Hiewbie's Help action toggles the same setting. The F6 section table in that run used
different header columns in the two editors and showed the same section ordinal,
name, address, size, offset, and flags. The [new cell tests](../evidence/header-navigation-acceptance.md#f6-objtbl)
match the measured headings and selection span in both geometries. Opening
the table now selects the section containing the cursor. F11 with no stored TLS callback keeps
the summary open in both editors. Hiewbie also reports why the action is
unavailable. The two Escape presses restore the exact Hex character frame
with byte 2 selected. The source bytes and modification time stay unchanged.

#### Paired TE, ELF, and Mach-O headers

Registered HIEW 8.63 and hiewbie opened the same 18 generated files from the
[non-PE header generator](../../tests/fixtures/non_pe_header_workflows.rs) at
80×25 and 100×35. Each run started in Text, switched to Hex, and opened the
header with F8. The [paired replay](../evidence/hiew-8.63-windows-header-workflows.json)
keeps only titles, footer labels, panel row counts, the highlighted row, and
the position, size, and bottom border status of the front panel.

HIEW labels ELF32 `ELF`, ELF64 `E64`, 32-bit Mach-O `MCH`, 64-bit Mach-O `M64`,
and TE `TE`, directly before the title address. In Decode the mode comes
first, as in ``a64 M64.00000000`00001500``. Linked images show virtual
addresses in Text and Hex; relocatable objects and unbacked positions show file
offsets. A 64-bit title always shows 16 digits. Hiewbie now uses the same
labels and addresses. It shows `TE64` and `TE?` for TE machines that HIEW does
not recognize.

HIEW recognizes TE only for the i386 machine. With x86-64, ARM, AArch64, or an
unknown machine the title has no label, and F8 reads the `VZ` header as DOS MZ
fields; F5 in that panel lands at the end of the file. A 39-byte truncated TE
header still gets the TE label, and F5 also lands at the end of the file
(`.00400027`). A TE image with
a malformed section extent keeps the TE header and lands F5 on the entry's file
offset `F18h` without a mapped address. Hiewbie recognizes TE64, ARM, AArch64,
and unknown machines from the shared 40-byte header, and treats the truncated
and malformed files as raw data with an explanation instead of offering header
actions.

HIEW maps the TE header at the image base (`.00400000` at offset zero) while
its sections apply the stripped-header bias. Hiewbie maps the header at
`ImageBase + bias` (`.004000F8`), where the retained header loads. Both
editors show the entry at `.00401010`, file offset `F18h`.

| Format | HIEW 8.63 header footer | hiewbie footer at the measured revision |
| --- | --- | --- |
| TE (i386) | F5 Entry, F6 ObjTbl. The table lists number, name, virtual size, RVA, physical size, file offset, and flags, and adds F2 Flags. | Since [#957](https://github.com/stokaro/hiewbie/issues/957) HIEW's window, F5 Entry and F6 ObjTbl, plus F1 Help and F9 Export. Alt+F4 and Alt+F7 open Fields and Import. |
| ELF | F1 Help, F3 Edit, F4 PrgTbl, F5 Entry, F6 SecTbl, F7 Librar, F8 SymTbl. SecTbl adds F6 GoLink and F7 GoInfo. | The HIEW keys since [#388](https://github.com/stokaro/hiewbie/issues/388), plus F9 Export. Alt+F4, Alt+F6 and Alt+F7 open Fields, Region and Import. |
| Mach-O | F1 Help, F2 Flags, F3 Edit, F4 GoHdr, F5 Entry, F6 SecTbl, F7 SymTbl, F8 Header, F10 LdCmd, and F11 SegTbl at 100 columns. SecTbl and SegTbl add F2 Flags and switch to each other with F11 and F6. | The HIEW keys since #388, plus F9 Export and S slices, with the same Alt keys as ELF. |

Destinations agree where both editors offer the action. ELF linked F5 goes
to `.00400200`, file offset `200h`, in both widths. Mach-O `LC_MAIN` and
`LC_UNIXTHREAD` go to `.00001500`, file offset `500h`, in both widths. HIEW
shows a Mach-O entry in Decode (`a32` or `a64` in the title) and keeps ELF and
TE entries in Hex; hiewbie now does the same. F5 does nothing for ELF and
Mach-O relocatable objects in either editor, and the header stays open. Enter in TE ObjTbl goes to the
selected section's first byte in both editors. In ELF SecTbl, Enter on `.text` goes to file
offset `200h` in the relocatable object as well. For a segment with
`SG_HIGHVM`, HIEW ignores the flag and
lands at `608h`, past the segment's file bytes; hiewbie places the file bytes
at the top of the segment and lands at `408h`.

HIEW opens ObjTbl and SecTbl on the section that contains the cursor. After F5
moved to TE `.data` (`1F08h`) or ELF `.data` (`280h`), the table opened on
that row. A row that was only highlighted is not remembered: after Down and
two Esc presses at offset zero, the table opened on its first row again.
Hiewbie now opens its Region list the same way, as it already did for NE and
LE object tables.

For the universal file, HIEW first lists the members with offset, size,
alignment, CPU type, and subtype. Enter on the x86-64 member opens it with the
`M64` label and member-relative file offsets; the member is an object without
an entry, so F5 leaves the header open. Choosing the AArch64 member shows
"Macho cputype 0100000C is not supported" and opens the whole file raw, and so
does Esc in the member list. F8 in the raw file shows the member list again.
HIEW offers no way to change members after opening. Hiewbie selects the first
inspectable member, shows the same `M64` label, and changes members from S
slices in the header; the title then shows the file-global offset `2000h` of
the AArch64 member.

Esc in an ELF, Mach-O, or TE table returns to the header in HIEW; hiewbie now
does the same. Backspace after a header jump keeps HIEW at the destination,
while hiewbie returns to the previous position as required by `KEY-004`.

#### Universal Mach-O and Java class files

For [#1037](https://github.com/stokaro/hiewbie/issues/1037), HIEW 8.63 opened
generated big-endian universal files at 80×25 whose member count or rows
were changed. It lists the members before its first screen without checking
them; it checks a member only when Enter chooses it, with the alerts
`Offset out file`, `Macho magic … is not support` or `Macho cputype … is not
support`. It does not list them, and opens the raw view, in two cases:

- A member count of zero shows `Macho magic BEBAFECA is not support`.
- A count of nine or more whose first member ends past the end of the file
  opens without an alert. F8 there opens the MZ window over the raw bytes,
  as for a Java class file, which shares the magic and whose major version
  (45 or more) lies in the low half of the count.

A count over the screen rows less eight shows `nfat_arch out rows`, and the
counts 7FFFFFFFh and FFFFFFFEh show `FatArch: not enough memory` and then an
empty list. A file of only the eight header bytes closed HIEW at once.

The ELF and Mach-O header tables of [#388](https://github.com/stokaro/hiewbie/issues/388)
were replayed in 244 paired runs, 100 of them new journeys for GoLink and
GoInfo, Mach-O Flags, GoHdr, LdCmd, SegTbl, and the section and segment flag
views. HIEW draws the ELF PrgTbl and SecTbl in a centered 72×16 frame, the
Mach-O SecTbl and SegTbl 70 columns wide and as tall as their rows, and the
flag views 69 columns wide with user attributes on the left and system
attributes and the section type on the right. A table opens on the row that
contains the cursor; otherwise `Offset out` appears in its bottom border. On
an ELF object, F4 PrgTbl does nothing. Enter follows a row to its stored file
offset even when the row stores no bytes, so the TLS program header goes to
offset zero. Hiewbie matched all 124 table frames drawn before the first
Backspace in their frame, rows, highlighted row, and function keys, apart from
the F1 Help it adds. After a Backspace the tables open on different rows, because hiewbie has
returned to the earlier position. Leaving a table reached the same title in
168 of 170 cases; the other two are the `SG_HIGHVM` segment above, where both
editors stop at the segment's file offset and show different mapped addresses.

HIEW's SymTbl is a separate table of the stored symbol entries: ELF32 shows
section, number, name, value, size, binding, type, and section index, ELF64
omits value and size, and Mach-O lists `nlist` entries. The ELF32 table is 72
columns wide and centered; the ELF64 and Mach-O tables leave six columns on
each side. Enter in the ELF table goes to the symbol value; in the Mach-O
table it does nothing. Without `LC_SYMTAB`, Mach-O F7 does nothing. Since
[#391](https://github.com/stokaro/hiewbie/issues/391) hiewbie draws the same
tables. HIEW reaches the ELF table through a relocation section: on a generated
ELF32 file with `.symtab` F8 did nothing until a `SHT_REL` section linked to that
table. The same file with `SHT_DYNSYM` and no relocation section kept the header
too. Hiewbie opens every stored table. In the replay all 28 SymTbl frames match HIEW's frame, rows, and
highlighted row; hiewbie adds F1 Help. Mach-O F7 without `LC_SYMTAB` keeps the
header open in both editors. Enter reached the same position in 26 of 32
runs. In the other six, HIEW does nothing in the Mach-O table, and in the ELF
objects HIEW goes to `0x208`, the symbol value added to the `.text` offset.
The symbol is defined in `.data`, section 2, so hiewbie goes to `0x288`.

For [#957](https://github.com/stokaro/hiewbie/issues/957) HIEW drew the
Mach-O header window, F2 Flags and F10 LdCmd for the corpus and for
variants with one header word or the load command types changed
([measurements](../evidence/hiew-8.63-windows-macho-header.json)). The header
is one column of eight labels (seven in a 32-bit header) in a 42-column frame
with no title, values from frame column 23. HIEW names only cputypes 7 and
01000007h, the x86 `ALL` subtype with or without `LIB64`, and file types 1 to
0Bh; other subtypes and file types appear in hex, and any other cputype is
refused before the first screen. F2 lists the set flag bits over the header,
the upper half of the word on the left and the lower half on the right, each
from the highest bit; bits 25 to 31 have no name. F10 lists the command names
over the header in a frame six rows shorter than the screen and as wide as the
longest name plus four, at least 20; types without a name appear in hex after
`LC_REQ_DYLD` is cleared. SecTbl and SegTbl also open over the header, which
stays visible above and below them. Since #957 hiewbie draws the same windows. It
also opens Mach-O files for other CPUs and names them
([MACHO-01](../ux-deviations.md#macho-01)).

HIEW drew the ELF header window for the corpus and for variants with the
machine, type, identification version, header version or flags changed, and
for both classes in big-endian byte order
([measurements](../evidence/hiew-8.63-windows-elf-header.json)). The window
is sixteen rows in a 54-column frame with no title, values from frame column
38; a 64-bit address or offset starts at column 29, so its low half lines up.
Types 0 to 4 have names and other types appear in decimal in parentheses.
HIEW names only machines 3, 3Eh and 28h. Any other machine shows
`Machine %04X is not support` before the first screen; after a key dismisses
it, F8 opens the window with the machine in decimal in parentheses, such as
`(183)`. An earlier run pressed F8 while the message was open and recorded no
window. A big-endian file opens as an MZ file. PrgTbl, SecTbl, Librar and
SymTbl open over the header. Since #957 hiewbie draws the same header window;
it also opens the other machines ([ELF-01](../ux-deviations.md#elf-01)) and
big-endian files ([ELF-02](../ux-deviations.md#elf-02)). HIEW and hiewbie
both show the stored versions, including `07` in File version and
`01020304` in Module version. Hiewbie reports each unusual version as a
[coverage note](../elf-structures.md#header-and-section-interpretation)
and keeps the checked tables and address mappings when their layout is
valid ([#998](https://github.com/stokaro/hiewbie/issues/998)).

On 2026-12-20 the licensed HIEW 8.63 Windows console build ran in ConPTY
at 80×25 and 100×35 with [generated ELF64 files](../../tests/fixtures/elf_structures.rs)
and variants of their program headers, sections, and dynamic tags
([#999](https://github.com/stokaro/hiewbie/issues/999)). F8 then F7 opened
**Need library** over the ELF header. The minimum frame was 20×19 at
(30, 3) and 20×29 at (40, 3), respectively. The frame grew to the longest
row plus four columns, up to 68 or 88, with **►** after a clipped name.
The first row showed the `PT_INTERP` path or `[No interpreter]`. The
remaining rows followed `DT_NEEDED` order. Without a usable `DT_SYMTAB`,
`DT_STRTAB` or `DT_STRSZ`, HIEW displayed a decimal string offset such
as `Idx0_1`. Removing only `DT_SYMENT` kept the names. An out-of-range
index in an otherwise usable table showed `*BADPTR*` and left the next
name readable. With only the dynamic section left, F7 still listed the
names. Enter on either the interpreter or a library returned to the header,
as did Escape. Reopening the list selected the interpreter. All tested
files were unchanged. The [cell tests](../../crates/hiewbie/src/terminal/elf_header_tests.rs)
exercise the corresponding hiewbie commands.

F3 in the ELF, Mach-O, NE, LE, LX and NetWare windows opens HIEW's header
list, the 72-column magenta editor of the PE header
([measurements](../evidence/hiew-8.63-windows-header-lists.json)). ELF lists
17 fields from the signature, with the 8-byte addresses of ELF64 as
``00000000`00400200``. Mach-O lists the words after the magic, six in a
32-bit header and seven with `(reserved)` in a 64-bit one. NE lists 34 fields
from its signature, LE and LX 47, and NetWare the 23 fixed fields from the
module version to the module flags, also when the module has optional
records. File class, Data encoding, Type and Machine in ELF, CPU type and OS
type in LE and LX, OS type in NE and Type in NetWare open name lists 20 cells
wide, 24 for the NetWare types; Mach-O CPU type and Type are plain numbers.
An unknown value shows its decimal code in parentheses, as `05/(5)`. The list
shows screen rows minus 8 rows, 17 at 80×25 and 27 at 100×35, and keeps the
last cell of a row blank, so `Name space support` shows as `Name space supp`.
In a DOS program's MZ window and in OldHdr of NE, LE and LX, F3 opens the
15-row DOS header list at the header shown, an overlay's at its own offset.
Since #957 hiewbie opens the same lists; F9 stages them as for the PE list.

HIEW drew the TE header window for `te-x86` and for variants with the
subsystem changed, and ObjTbl with its F2 flag view and Enter
([measurements](../evidence/hiew-8.63-windows-te-header.json)). The window
is nine rows in a 49-column frame with no title, values right-aligned to
frame column 45 and the two directory rows, `RVA[size]`, one column further.
HIEW names the i386 machine `Intel386` and subsystems 1 to 3 and 0Ah to 0Dh;
other subsystems appear in decimal in parentheses. A TE image for any other
machine opens as an MZ file. ObjTbl is the PE section table and covers the
header. Its Offset column is the raw pointer less the stripped bytes, and F2
lists the selected section's characteristics as in PE. The footer shows only
F5 Entry and F6 ObjTbl, and F2 Flags in ObjTbl. Since #957 hiewbie draws the
same windows. It also opens TE images for other machines
([TE-01](../ux-deviations.md#te-01), [TE-02](../ux-deviations.md#te-02)) and
names AA64h `ARM64` ([H21-19](../ux-deviations.md#h21-19)).

### H22 Mixed string lists

The bundled H22 documentation identifies Alt+F6 and distinguishes following
a string in Text and Hex from searching for references to it in Decode.
It describes the marked-block default, a minimum-length control, and wildcard
filtering over the first 1,000 characters.

The [paired Windows replay](../evidence/hiew-8.63-windows-strings.json) used
an independent 128-byte fixture at 80×25. Text, Hex, and Decode opened all six
results in `A01`. In Hex, F6 cycled `A--`, `-0-`, `--1`, `-01`, and `A01`.
The even and odd UTF-16LE results appeared at absolute offsets `50h` and `61h`
respectively. The Hex mark limited collection to `00h` through `70h`. `AL*`
left just `ALPHA123`, and Enter followed it to `18h` in both applications.
Backspace returned to byte zero in the HIEW Hex view and to the filtered
Strings list in hiewbie. Escape from the original's Text and Decode lists
kept their previous offsets. Hiewbie initially collected ASCII on this Hex
fixture and opened an explicit encoding picker with F6.

A second generated fixture isolated the minimum. At `minlen=4`, HIEW included
three characters followed by NUL for ASCII and for both UTF-16LE alignments.
It omitted `XYZ` before a non-NUL delimiter and included `RUN4` before that
same delimiter. F10 opened a filename prompt, and Escape returned to the
unchanged list. Store wrote CRLF rows with eight hexadecimal offset digits,
including when the offset display was off. Both inputs kept their original
bytes and modification times.

The [Windows Store prompt replay](../evidence/hiew-8.63-windows-strings-store-prompt.json)
used a separate nine-byte fixture at 80×25. In registered HIEW, the successful
path prefilled the next Store. Page Down referred to history without listing
that path in the observed result. Shift+Insert populated the path field.
After submitting a path whose parent directory was missing, the examined
frame no longer showed that draft, and there was no output. Hiewbie prefills
the last successful destination, keeps the path and caret editable after a
failed export, and lists completed paths in its session history.

A separate Windows run tested every byte in ASCII and the corresponding
CP437 scalar in UTF-16LE, each between printable three-character prefixes
and suffixes. The accepted ASCII byte ranges were `20h–5Dh`, `5Fh`, and
`61h–7Dh`. In UTF-16LE, the projected OEM bytes also included `80h–AFh` and
`E0h–F1h`, with `3Fh` acting as a delimiter. Best-fit conversion emitted
`82h` for `é`, `EAh` for `Ω`, and `41h` for `Ā`. Store recorded at most
1,024 payload bytes per row in both ASCII and even UTF-16LE. The `07h` marker
followed a NUL-terminated run when it fit in that limit. The row prefix and
CRLF were outside the payload limit. A completed Store with the filter
`FILTER*` exported all 520 matching rows. One separate fixture placed a run at
`10000h` after a NUL gap. The original put an extra `07h` before that row.
The shared hiewbie formatter ties the marker to the end of the row and its
captured terminator.

The [qualification replay](../evidence/hiew-8.63-windows-strings.json) ran
candidate `854c2236` and licensed HIEW on the same Windows x64 console.
Both returned all six initial results at the same offsets, produced the same
five F6 steps, and followed the `AL*` match to `18h`. Both wrote the same
104-byte Store output with the offsets shown and hidden. The Chrome package
from `97a3e0ce` verified mixed results with absolute UTF-16LE offsets and
retained the list on navigation return. The shared Store writer stages all
results independently of the visible page and requires confirmation for an
existing output. The original Hex Backspace behavior remains documented
above. Hiewbie retains its filtered list on Backspace. The
[boundary and return replay](../evidence/strings-boundaries.md)
separates the earlier Goto from following a string, measures the two list
layouts and gives exact Store rows around 10000h. [#672](https://github.com/stokaro/hiewbie/issues/672)
records the owner decisions to retain the selected filtered row on return
and keep Store payloads contiguous at 10000h. In
[#667](https://github.com/stokaro/hiewbie/issues/667) the owner kept the Store
prompt behavior and approved a hybrid list layout; see the
[separate decisions](../ux-deviations.md#h22-strings).

[#362](https://github.com/stokaro/hiewbie/issues/362) owns the combined scan,
minimum-length semantics, native F6 cycle, and Store. [#51](https://github.com/stokaro/hiewbie/issues/51)
remains the implementation record for the existing bounded scanner and
navigation. [#54](https://github.com/stokaro/hiewbie/issues/54) owns Names and
comments, including their separate persistence.

### H22 Names list

The FK-39 capture of 2026-12-18 used registered HIEW 8.63 in a Windows
console with a generated 32-line text file and a generated PE32 image at
80×25 and 100×35. Positions are zero-based column and row.

F12 in a view opened a double frame at 6,3, 68×19 at 80×25 and 88×29 at
100×35, on a 30h surface from column 4 and row 2 to four columns and two rows
inside the screen edge, with `[x]` (38h) above the right corner and a
two-column 03h shadow. The caret was hidden. The top border carried `+;` at
columns 8 and 9 and no other title. Each row started at column 8 with a dot
for a local address or a space, then eight hexadecimal digits from column 9,
a space, a semicolon for a comment or a space at column 18, and the text from
column 19. Rows were 31h from
column 8 to eight columns inside the right edge, the selected row 0Fh and
empty rows 30h. Names and comments were sorted together by text. The list
opened on the entry at the cursor, otherwise on the first row.

F2 cycled the title through `-;` (names only), `;;` (comments only) and
`+;`. F4 sorted by file offset and F5 by name; on the PE image F3 sorted by
local address. After a sort the selection kept its row number. With no
entries F1, F2, F9, F10 and F12 were available and F3 to F6, F8 and F11 gray;
with entries on the raw file only F3 was gray, on the PE image only F4. Slot
7 was blank. Held Shift showed only slot 12, Export, which has no room at 80
columns; held Ctrl and Alt showed a blank bar. At 100 columns slots 11 and 12
read Store and Import.

F6 opened a 19×3 frame at 30,11 titled ` Shift globals `, or ` Shift locals `
on the PE image, with a 15-cell 3Fh field holding `+0` and a blank footer.
The first character replaced the text. Enter with `2` moved all four entries,
the comment included, two bytes forward and reported the count in a red 4Eh
48×5 box; any key closed it. F8 with unsaved names asked in the same red box
whether to save them first. N and Escape both cleared the list; on an empty
list F8 did nothing. F9 opened a 48×5 70h window titled `Enter filter` with a
40-cell field holding the current filter and only F1 on the footer. Escape
kept the previous filter. The filter matched the whole text: `*eta` kept
`beta` and `zeta`, and `b` kept nothing. The bottom border showed the filter.
F10 Load, F11 Store, F12 Import and Shift+F12 Export opened a one-line path
prompt 66 cells wide at column 7 holding the document path with `.names` or
`.namet`, with the current directory in the bottom border.

Typed letters appeared in a 32-cell 30h field under the frame, at column 8 of
the row below it, shaded after the text, and selected the first entry that
starts with them. A letter that matched nothing cleared the field, Backspace
with an empty field selected the first row and the arrows cleared it. Enter
went to the selected entry and closed the list. Delete and Insert did
nothing, and Escape closed the list. The capture could not create a color
mark, so it did not show whether Names lists one; Y at the F8 question, the
letter case of sorting, search and filter, and the number base of the F6
distance were not measured.

The [#942](https://github.com/stokaro/hiewbie/issues/942) capture of
2026-12-19 and 2026-12-20 used the same console, the generated text file and
PE32 image, and generated `.names` and NAMET inputs at 80×25 and 100×35.

The four keys opened the same path prompt: a 70h surface 70×5 in the middle
of the screen (5,10 at 80×25, 15,15 at 100×35) with `[x]` (78h) above the
right corner, a double frame inset two columns without a top title, and a
62-cell 3Fh field shaded with `░` from the third column inside the frame.
The field held the full document path with `.names` for F10 and F11 and
`.namet` for F12 and Shift+F12, the caret after it. The lower border showed
the current directory centered, cut on the right when too long. The shadow,
two columns right and one row down, kept the characters and dimmed them. A
path longer than the field showed its last 61 characters, the caret cell and
`<` (70h) in the blank cell before the field. The footer showed `9Files` at
once for F10, F11 and F12. Shift+F12 opened with a blank footer and showed
`9Files` after the first key, and F9 listed the directory there too. The
list started on the document when the file in the field did not exist.
Enter on a file in that list put its full path into the field, Escape kept
the field. The first typed character replaced the path,
Backspace as the first key removed its last character, and a character typed
after F9, Escape from the list or an unused function key extended the path.
Escape closed the prompt. A relative path started in the current directory.
F10 and F11 offered the path entered last with either of them, F12 and
Shift+F12 another one; an escaped prompt changed neither.

F10 replaced every name and comment with the records of the file and showed
no message; F8 then cleared the list without a question. A missing file
showed `Couldn't open file` and a file in another format `Invalid data`, each
in the red 48×5 box over a 2Eh box sixteen columns wider than the typed path,
three rows higher, with `[x]` (28h) and the path centered on its middle row.
Any key closed both. F11 wrote a binary `.names` file, replaced an existing
one without a question and showed no message; F8 then cleared without a
question. A folder that did not exist showed `Couldn't create/open file` over
the same green box. Color marks were not written, not listed in Names and not
cleared by F8.

F12 read NAMET text, also from a binary `.names` file, and asked for the
distance in a 23×5 window titled ` Shift offsets ` with `+0`; Escape imported
nothing. The distance was added to file offsets and to virtual addresses:
`10` moved `.00401000` to `.00401010` and `00000200` to `00000210`. HIEW then
listed the lines it skipped in a 70h window eight columns narrower than the
screen, centered, one row per line with a blank cell before the text:
`Syntax on line N: ` or `Collision on line N: ` and the line without its
leading blanks. A collision was a record at the address of a name or comment
of the same kind; the existing entry stayed. A binary file gave
`Syntax on line 1: HiewNames`. The window grew to four rows less than the
screen; with 30 collisions it showed 16 lines at 80×25 and 26 at 100×35, then
`...and more (13)...` and `...and more (3)...`. With an odd number of spare
rows the extra one was above the window. The footer was blank. F8 left the
window open; Enter, Space, Y and Escape closed it. When records were added, the red box then showed
`N names are imported`, counting comments, and the list behind it showed the
new entries only after a key closed the box. The selection stayed on the
entry selected before. On the PE image a record with a file offset was
listed as a file offset, `00000210`, beside local addresses such as
`.00401010`. A missing file showed
`Couldn't open file` and the typed path in the red box.

For the HIEW gap and wrap cases, see the owner's
[H22-14 decision](../ux-deviations.md#h22-14). Hiewbie accepts a local
name in one declared zero-fill range, including BSS, and marks it
`[virtual]` in Names and Decode. It cannot be followed to a file byte.
An address in a gap, an ambiguous mapping or overflow in either direction
cancels the whole operation.

Shift+F12 wrote NAMET text sorted by address with CRLF line ends, such as
` 00000004  alpha`, ` 00000008 *note`. An existing file brought a 30h menu
31×6 titled ` File already exists... ` from the top left corner with
`Overwrite` (0Fh, selected) and `Cancel` (31h) centered in 23-cell rows and
`[x]` (38h). Enter on Overwrite replaced the file; Cancel and Escape kept it.
A folder that did not exist showed `Couldn't open file`. After an export F8
still asked to save the names.

At the F8 question, Y opened the F11 prompt with the document's `.names`
path. Enter stored the names and cleared the list; Escape cleared the list
without storing. Sorting by name ignored the letter case (`1num`, `_under`,
`adam`, `Alice`, `Bert`, `bob`, `Zed`), and typed letters and the F9 filter
matched either case. F6 read the distance as hexadecimal, or decimal with `t`
after the digits (`10t` moved ten bytes), and moved the selected entry and
every entry at a higher offset or local address; the others stayed. The
list behind the count showed the old addresses until the box closed. A file
shift could move a name before offset 0 (it showed `FFFFFFF4`) or past the
end of the file, and a local shift could move one into the gap between
sections or into another section. With 40 entries Page Down moved the first
shown row one page (17 rows at 80×25), at most to the last full page, and
selected the last shown row; Page Up moved it one page back, at most to the
first row, and selected the first shown row. Up on the first shown row
scrolled by one. HIEW loaded `<document>.names` when it opened a file. Esc
in the view with imported names asked `Names are changed. Save to file ?`
in the red box, and N and Escape quit; after Escape had closed an import
report it asked `Really quit (Y)es or (N)o ?` instead. After F10 or F11
followed by F8 it quit without a question.

#### External Names file and SavSta

The registered 32-bit HIEW 8.63 ran on Windows at 80×25 on 2026-12-22 with a
generated PE32 DLL ([#193](https://github.com/stokaro/hiewbie/issues/193)).
F12, F10 loaded `ext\outer.names` from another folder, and Ctrl+F10 wrote the
state file. HIEW was then started with `/SAV=` and no file name. It opened the
DLL from the state file, F12 showed an empty list, and F10 proposed
`names-32.names` beside the DLL. The same happened with the file name on the
command line. The state file contains a part of the external path in its
compressed data, but 8.63 used it in neither place. Keeping the path is
therefore an addition of 8.68.

### Follow-up ownership for edit, search, and navigation

| Scenario | Recorded behavior | Acceptance and ownership |
| --- | --- | --- |
| `H03` and `H25` | Incomplete nibbles, offset-zero Backspace, source-byte restore, and a rejected second digit have dedicated observations or candidate regressions. The [native PTY qualification](../evidence/native-text-hex-current-qualification.json) verifies the selected digit, visible replacement, and exact file bytes after refusing a save across a Hex row boundary. It also checks wrapped and unwrapped Text across the read window. | [#213](https://github.com/stokaro/hiewbie/issues/213) owns these viewport and edit-boundary cases. |
| `H05` | The [paired Windows replay](../evidence/hiew-8.63-windows-local-reference-replay.json) verifies exact save and exit timestamps. The [paired file lifecycle replay](../evidence/hiew-8.63-windows-files-lifecycle.json) covers multiple time zones and changed or missing paths during file visits. Hiewbie stages a confirmed truncation until F9. | [#213](https://github.com/stokaro/hiewbie/issues/213) owns file visits and timestamp continuity. [#215](https://github.com/stokaro/hiewbie/issues/215) owns native persistence, cancellation, and recovery after the confirmed write. |
| `H07` | The [paired replay](../evidence/hiew-8.63-windows-search-origin.json) records Text and Hex offsets after movement, Goto, Ctrl+Home/End, and canceling a replacement query. The [native PTY](../../scripts/pty_smoke.py) verifies the visible Text rows and retained query through those transitions. | [#213](https://github.com/stokaro/hiewbie/issues/213) owns the [scoped search, overlap, encoding, and cancellation cases](../compatibility-status.md#native-text-and-hex-follow-up-213). Esc in the prompt keeps the selected hit and the draft's direction and area. [Active interruption](../ux-deviations.md#h07-05) keeps the running byte query for repeat. |
| `H16` | The [paired alignment replay](../evidence/hiew-8.63-windows-pe-goto-alignment.json) covers header RVA, section RVA, full VA, and a short unmapped RVA from two backed sections. Both editors reject that RVA and keep the original position. Hiewbie adds the explicit `..` form. | The measured behavior is linked to [#213](https://github.com/stokaro/hiewbie/issues/213). The replay covers PE32 and PE32+ at `1000h` section alignment. |

## Repeatable reference capture

Run the original locally on Windows or another environment that actually starts
it. Record the reported version/edition, sanitized OS and terminal class,
configuration settings relevant to behavior, generated fixture recipe, actions,
resulting cells/bytes, and pass/fail/open status. Do not publish proprietary-file
fingerprints or local environment identifiers. Keep failures and timeouts
distinct from observed results.

The [local Windows replay](../../scripts/windows_reference_replay.ps1) runs
selected H01, H02, and H05 cases on two executables supplied by the operator.
Build hiewbie from the revision passed as `CandidateCommit`. Use a local HIEW
8.63 installation with its existing license files. The replay writes a separate
INI, state path, and generated eight-byte file for each run. It records
selected Hex cells, the physical offset, caret, edit state, exact fixture
bytes, and whether Escape and F10 retain the opening modification time.

```powershell
$reference = (Resolve-Path 'C:\local-tools\hiew32.exe').Path
$candidate = (Resolve-Path 'target\release\hiewbie.exe').Path
$commit = git rev-parse HEAD
$script = (Resolve-Path 'scripts\windows_reference_replay.ps1').Path
$ps = Join-Path ([Environment]::SystemDirectory) 'WindowsPowerShell\v1.0\powershell.exe'
$report = Join-Path $env:TEMP 'hiewbie-reference-report.json'
$trace = Join-Path $env:TEMP 'hiewbie-reference-private.vt'
$child = @('-NoProfile', '-File', $script, '-Reference', $reference,
    '-Candidate', $candidate, '-CandidateCommit', $commit,
    '-CandidateTarget', 'x86_64-pc-windows-msvc', '-Report', $report,
    '-IsolatedConsole')
./scripts/run_conpty.ps1 -Executable $ps -Arguments $child -Columns 80 -Rows 25 `
    -TimeoutSeconds 60 -Trace $trace -RequireText 'WINDOWS REFERENCE REPLAY PASSED'
```

Keep the VT trace private. The JSON report contains generated bytes and
normalized observations. The [paired result](../evidence/hiew-8.63-windows-local-reference-replay.json)
matches the offsets, selected bytes, and edit state in all 28 frames at
80×25 and 100×35. The caret matches in the 14 editing frames. Both editors
keep the opening modification time after discarding or exiting by Escape.
F10 after saving retains the exact F9 modification time. The report retains
the different view-mode cursor coordinates; the replay does not measure
cursor visibility. Ordinary CI runs the candidate-only suites with
redistributable fixtures.

For H12, run [the block modifier replay](../../scripts/windows_block_modifier_replay.ps1)
twice at each geometry, once with `-Editor Reference` and once with
`-Editor Candidate`. Pass the selected executable as `-Executable`, the
normalized output path as `-Report`, and `-IsolatedConsole`. Supply the
full build revision as `-CandidateCommit` for hiewbie. The driver prints
`BLOCK MODIFIER PROBE PASSED` after checking the generated fixture and
all observed selection states.

For UX-FRM-05, use [the document modifier replay](../../scripts/windows_document_modifier_replay.ps1)
with the same `-Editor`, `-Executable`, `-Report`, `-CandidateCommit`, and
`-IsolatedConsole` arguments. Run each editor at 80×25 and 100×35 and require
`DOCUMENT MODIFIER REPLAY PASSED` in the ConPTY wrapper. The generated fixture
and temporary settings check the plain and held footers, picker dispatch and
cancellation, and the two exact search hits in Text, Hex, and Decode. The JSON
contains semantic results and Win32 caret coordinates. Native caret visibility
is a separate observation from the private VT trace. The trace marks the
initial frame and both search hits with `HIEWBIE-MOD` title markers.

For the H25 Text delimiter case, append `-TextDelimitersOnly` to `$child`.
Run the same wrapper at 80×25 and 100×35. This case generates two CRLF lines
and checks the viewport offsets and first body rows against fixed expectations
through horizontal movement, backward row and page navigation, and EOF.

For the H15 argument list, append `-ArgumentsOnly` instead. Use 80×25 and
100×35 to exercise F1, Enter, Escape, and wrapping from the retained highlight
through Ctrl+F12. The replay creates all three argument files in its temporary
workspace and checks the exact content and timestamp of each after exit.

For the H13 Write block picker, use `-BlockPickerOnly`. At 80×25 and 100×35,
the replay marks bytes zero through one, cancels and then selects an existing
destination through F9, and advances to the table chooser. It compares each
editor's own form before and after cancellation and checks the bytes and
timestamps of both generated files.

For the H21 PE summary, compile [the fixture generator](../../tests/fixtures/pe_workflows.rs)
with `rustc --edition 2024`, run it with an output directory, and append
`-PeSummaryFixtures` and that directory to `$child`. Run at 80×25 and 100×35
in a dedicated Windows environment with UTC and a nonzero local offset.
The replay seeds the COFF timestamp in its private copies of `coverage-32.exe`
and `coverage-64.exe`. It checks the numeric time independently of both
editors, the explicit UTC label, the absent TLS action, section values, and
the restored Hex frame before confirming identical source bytes and mtime.

For the issue #667 screen comparison, compile the PE fixture generator as
above and run [the paired capture](../../scripts/windows_screen_comparison.ps1)
with `-Reference`, `-Candidate`, `-PeFixtures` and a private `-Output`
directory. It generates the raw inputs, starts each scenario for both
programs at 80×25 and 100×35 in its own ConPTY with a private INI or the
`hiew-8.63` profile, and fails if a fixture changes. Then run
`python scripts/compare_probe_reports.py OUTPUT` for the differing cells,
attribute codes and console caret reports. Its default output contains no
screen text; `--text` adds rows for private review only.

For issue #907, run [the function-key sweep](../../scripts/windows_function_key_sweep.ps1)
with `-Editor`, `-Executable`, `-Report`, `-CandidateCommit`, `-State`
and `-IsolatedConsole` in the ConPTY wrapper at
80×25 and 100×35. Pass `-DiscardTrace -RequireText 'FUNCTION KEY SWEEP PASSED'`
to [the wrapper](../../scripts/run_conpty.ps1) to check completion in memory.
`-Keys` limits a
run to some of the 48 chords: F1 to F12 alone and with Shift, Ctrl or Alt.
Each chord starts the editor again in a new directory with a 32-line CRLF
text file, a 256-byte file, a local INI with `KbdFlush=Off` and an empty
hiewbie settings file. The states are Text, Hex and Decode view, Hex and Decode
edit, both views with a completed block, Search, Goto, Files and History, plus
two toggles: Text tabs and the Decode scan step. For #920 it also reaches the
Text table chooser (`tables`), its byte chart (`chart`), the Hex bit editor
(`bits`), the macro slot list (`macros`) and Search pattern history
(`searchhistory`). Each workspace gets a generated `hiew.xlt`; copy it next
to the HIEW executable so both editors list the same tables. For each chord
the report records exit, the changed rows and columns, the first new window
rectangle, closure of the last window, whether a document row replaced a
status line, the caret and whether the file bytes stayed the same. The
probe computes these facts in memory and writes no screen images, titles
or changed text. Before the chords, a
separate session holds Shift, Ctrl and Alt and the pairs Ctrl+Alt,
Ctrl+Shift and Alt+Shift, records each footer, whether the body changed and
whether releasing the keys restored the frame, and starts the editor again
when it did not. `-LayersOnly` records only these. Then run
`python3 scripts/normalize_function_key_sweep.py --reference DIR --candidate DIR --rows 25 --state STATE`.
It keeps the footer labels, the unavailable slots, and for each chord whether
nothing changed, the editor exited, a notice appeared, or a window opened,
with the window's position and size. The normalizer can still read older
reports with separate frames. Its [tests](../../scripts/test_normalize_function_key_sweep.py)
compare classification on synthetic frames and the same facts without frames.

On `767983d8` the first run had the same effect for 309 of 528 chords at
80×25 and 307 at 100×35. In 111 chords at each size HIEW changed nothing and
hiewbie explained a refusal on the row above the footer. The next
run on `e46a1ad0`, after #913, covered eighteen states and the held
pairs: 608 of 864 chords had the same effect at 80×25 and 606 at 100×35, and
in 160 at each size hiewbie wrote a notice where HIEW changed nothing. The
candidate side was repeated on `5bf9f907` after the FK follow-up changes,
against the same reference results: 653 chords had the same effect at 80×25
and 652 at 100×35, and hiewbie wrote a notice where HIEW changed nothing in
196 at each size, now also for Ctrl+F11, Ctrl+F12 and Alt+F10 with one file
([FK-01](../ux-deviations.md#fk-01)). With a marked block, HIEW's held Ctrl+Alt
panel adds `Block` and `BlkLen` rows and grows to 7,9 62×12; hiewbie
follows ([FK-56](../ux-deviations.md#fk-56)). In
every state HIEW treats held Ctrl+Shift as Ctrl and Alt+Shift as Alt, and
held Ctrl+Alt shows its license panel. HIEW names toggles by the state they select: Text
Ctrl+F6 reads `TabOff`, then `TabOn`, and Decode Alt+F9 reads `1byte`, then
`Comand`. While Search is open, F2 and F4 change the direction arrow and the
area letter in its title at once. Shift+F7 with no earlier query opens
Search. Global is unavailable on a file without virtual addresses. Under a
window shadow HIEW dims the document glyphs instead of clearing them. In
32-bit Decode 72h reads `jc`. Hiewbie matches these
after [#913](https://github.com/stokaro/hiewbie/pull/913); the other
differences are [FK entries](../ux-deviations.md#fk-function-key-sweep).

The [current results](../evidence/hiew-8.63-windows-function-key-sweep.json)
pair the December 18 reference with the December 20 Windows x64
[package](https://github.com/stokaro/hiewbie/actions/runs/50609652396)
from `102f9a02`. The test merge and `a9ad1da1` have identical source trees.
Raw ConPTY on Windows build 20348 ran each candidate chord in a fresh
workspace. The generated inputs kept their bytes in all 1,728 runs.

| Screen | Same effect | Refusal notice only | Other differences | Same footer and held window |
| --- | ---: | ---: | ---: | ---: |
| 80×25 | 656/864 | 196 | 12 | 116/126 |
| 100×35 | 655/864 | 196 | 13 | 116/126 |

The three changed effects since `5bf9f907` at each size brought macro
Help, Loop and FailSr into agreement. Thirteen bars or held windows per
size changed, including the block panel, the Search Ctrl layers, the
modifier pairs in Files and History and the macro list. The report maps
the other effects and bars to individual decisions. Its 100×35 count
retains the single Alt+F4 observation discussed below. An effect is the
class of the change and any new frame's position and size. Equal effects
alone say nothing about the text inside a frame.

Paired captures for #920 on 2026-12-19 followed up five differences of the
`5bf9f907` rerun at 80×25. In Files, HIEW switched `SizeKb` on Alt+Shift+F6
with both keys held, as on Alt+F6. In the macro list on an empty slot 0, the
blank F3 slot and Delay used the available color, and Alt+F1 and Alt+F2
switched the `L` and `S` columns; Esc then closed the list without a question.
On an empty slot 1, F3, Delay, `Loop` and `FailSr` were unavailable and
Alt+F1 changed nothing. Hiewbie follows these
([FK-30](../ux-deviations.md#fk-30), [FK-48](../ux-deviations.md#fk-48)), and
also draws its panel over Files and History, slot 1 of the held Ctrl layer in
Search, and the macro list Help in HIEW's frame
([FK-35](../ux-deviations.md#fk-35), [FK-37](../ux-deviations.md#fk-37),
[FK-47](../ux-deviations.md#fk-47)).
Two older differences were measured again the same day. F1 in the bit editor
opened HIEW's Help at 8,6 68×9 with seven rows, where hiewbie uses 68×10 with
eight ([FK-57](../ux-deviations.md#fk-57)). With Ctrl held, F4 ReRead kept the
Ctrl layer on HIEW's bar until Ctrl was released, and Alt+F4 ReLoad kept the
Alt layer; hiewbie now does the same ([FK-58](../ux-deviations.md#fk-58)). The
view change that the sweep recorded after Alt+F4 in Hex at 100×35 did not
repeat in four HIEW runs, which left the rows unchanged.

For #920 the screen comparison adds paired scenarios for the panels the sweep
only located: Search typing, pattern history and cancellation, the bit editor
and value fields, the table chooser and byte chart, held Ctrl+Alt, the macro
slot list and recording, Tab in History and 72h in 16-bit Decode. The probe
can hold two modifiers at once (`Press=Ctrl,Press=Alt`) and press Minus and
Period. The [measured cells](../evidence/hiew-8.63-windows-paired-dialogs.json)
at 80×25 and 100×35 show that the bit editor and value fields put their
input cells and caret where hiewbie does, that F2, F3 and F9 in the bit
editor and F3 and F9 in the table chooser act the same, and that the byte
chart and 16-bit `jc` rows match cell for cell. HIEW dims the document under
the byte chart and History shadows and marks a History path that does not fit
with `→` in the last cell of its row; hiewbie matches these
after [#930](https://github.com/stokaro/hiewbie/pull/930). HIEW shows its
license panel only while Ctrl and Alt are held, with or without Shift. After Esc, the Search title
keeps the canceled direction and area. In the Search Hex field HIEW shows hex
digits and `?` as nibbles and counts every other character without showing
it; the third one since the field was last empty moves everything typed to
the ASCII field and turns case comparison off. Backspace there deletes the
byte before the caret's byte. The ASCII field previews any byte as a console
glyph. Page Down opens a 64-cell History frame centered on the screen, also
when it is empty, and lists the patterns newest first, as bytes from the Hex
field and as text from the ASCII field. After F7 recalls a query, Tab keeps
it replaceable. The macro slot list holds nine slots with Loop and FailSr
flags, a key count, a delay and a name; its function keys copy slot 0, set
the delay, rename, unload, and store or load a slot through a file prompt.
These and the other differences are FK-42 to FK-51 in the
[register](../ux-deviations.md#fk-42).

Two Search behaviors the sweep left open were measured on 2026-12-19 in the
same ConPTY at 80×25, and History also at 100×35, against hiewbie built from
`5bf9f907`. After an accepted File query for `ne 0` at offset 2 and a block
over 2..5, F7, F4 and Esc keep `B` in the title and Shift+F7 reports
`Target not found`, as F7, F4 and Enter do; without F4, Shift+F7 finds the
match at 31h. After a Block query over 0..10h, F7, F4 and Esc keep `F` and
Shift+F7 finds 31h. HIEW therefore repeats in the canceled direction and area
([FK-54](../ux-deviations.md#fk-54)). After 93 accepted queries of five and six
characters, Search history listed the newest 32, newest first; after 39
queries of 20 characters, again 32. It shows up to the screen height minus 8
rows, 17 at 80×25 and 27 at 100×35, in a frame from row 3. Page Down from
the first of 32 patterns showed the last page and selected the last pattern,
Page Up from inside it showed the first page and selected the first pattern,
and Down past the page scrolled one row ([FK-55](../ux-deviations.md#fk-55)).

For Windows Files timestamps, use a Windows guest with the desired host time
zone. Run the independent comparison in UTC, Central Europe Standard Time,
Eastern Standard Time, and Lord Howe Standard Time at 80×25 and 100×35.
The runner seeds its own files and computes expected columns from the
Windows time-zone rules and the DOS rounding policy.

```powershell
$clock = (Resolve-Path 'scripts\windows_files_timestamp_replay.ps1').Path
$child = @('-NoProfile', '-File', $clock, '-Candidate', $candidate,
    '-CandidateCommit', $commit, '-CandidateTarget', 'x86_64-pc-windows-msvc',
    '-Report', $report, '-IsolatedConsole')
./scripts/run_conpty.ps1 -Executable $ps -Arguments $child -Columns 80 -Rows 25 `
    -TimeoutSeconds 60 -Trace $trace -RequireText 'FILES TIMESTAMP REPLAY PASSED'
```

For the H21 legacy header edit revalidation, build the selected hiewbie
revision on a Unix host. Generate the same DOS and NetWare fixtures used in
the native Rust tests and run only the structured-edit PTY scenarios.

```sh
fixture_work=$(mktemp -d)
rustc --edition 2024 tests/fixtures/legacy_header_edits.rs -o "$fixture_work/generate"
"$fixture_work/generate" "$fixture_work/fixtures"
python3 scripts/pty_smoke.py --binary target/debug/hiewbie \
    --legacy-header-edit-fixtures "$fixture_work/fixtures"
```

The runner edits private copies and checks the exact staged and saved state at
80×25 and 100×35. The licensed Windows observation and the candidate PTY
results are recorded with separate provenance.

For the H21 TE, ELF, and Mach-O headers, compile the
[non-PE header generator](../../tests/fixtures/non_pe_header_workflows.rs)
with `rustc --edition 2024` and run it with an output directory. Then run the
[header replay](../../scripts/windows_header_workflow_replay.ps1) with
`-Reference`, `-Candidate`, `-Fixtures`, and `-Output`. It starts each journey
in its own ConPTY at 80×25 and 100×35; `-Sides candidate` repeats only the
candidate runs. The raw screens and traces stay private.
[`summarize_header_replay.py`](../../scripts/summarize_header_replay.py) keeps
only the title, footer labels, and panel row counts for the published record.

The author documents `/Oh=0` (Hex at offset zero), `/Ot=END`, `/Oc=OEP`, separate
`/INI=` and `/SAV=` paths, `/MACRO0=` startup playback and Alt-P screen export.
The supplied profile has `KbdFlush=On`, which discards buffered typeahead before
reads. A keyboard-injection runner should use a separate documented test profile
with `KbdFlush=Off`, bounded waits for screen states and isolated fixture copies.

The supplied INI's Text startup, 16-bit decoder preference, automatic Text
layout, and keyboard flushing are documented as distribution settings. The
native `hiew-8.63` profile reproduces this selected behavior while retaining
file-detected architecture. Classic hiewbie uses its existing automatic
decoder policy and preserves typeahead. The [settings contract](../settings.md)
defines the supported INI fields, accessible palettes, and the native state
format accepted by `/SAV=`.


In an 80×25 Windows replay, starting with only a file path opened Text at byte
zero for a generated CRLF text file, a raw binary file, and a PE32+ image.
Explicit `/Oh=0` opened Hex. Hiewbie matched the displayed address, mode, and
all 23 body rows in all four cases. Both editors preserved the saved bytes
and modification times. The native PTY and Windows ConPTY suites check the
default startup view as well.

The registered 80×25 Windows replay opened Hex at zero with `/Oh=0` and
the PE32+ entry point with `/Oc=OEP`. On 41 generated CRLF lines,
`/Ot=END` opened on line 18 at byte `98` hexadecimal and displayed through
line 40. Changing to Hex kept byte `98` selected. Hiewbie uses the same
last-page layout and checks its first argument activation through Files and
the argument list in the native PTY. A registered launch with `/Ot=27` on
40-byte CRLF lines started on the following line at `28h`. `/Ot=6DA` on the
varied tabbed fixture started at the physical line origin `5C4h`. Hiewbie
uses the same line alignment when applying a legacy startup option.

On a generated 1,800-byte file at 80×25, `/Oh=16F` selected the last visible
byte of the first page. `/Oh=170` and `/Oh=241` began the viewport at `170h`
and `240h` while retaining the exact selected byte. At 100×40, `241h` fit on
the first page, so the viewport began at zero. Numeric `/Oh=707` showed the
last row at `700h`. On the same file `/Oh=END` selected the final byte and
showed a full page from `5A0h`.

In registered Windows replays, Ctrl+F11/F12 reopened each argument at its
startup position with `/Oh=0`, `/Oh=241`, `/Oh=END`, `/Ot=27`, `/Ot=END`,
and `/Oc=241`. Selecting either the other argument or the current argument
from Ctrl+F9 reapplied `/Oh=241`. Hiewbie reapplies the legacy `/O` option
on these routes. Hiewbie keeps the saved view when revisiting files through
History or reopening arguments with native flags. With no startup options,
the registered Ctrl+F9 and Ctrl+F11/F12 routes reopened the selected file in
Text at zero, including the current file. A History visit instead restored
the saved Hex mode and byte. Both editors matched the title and first body row
in six paired transitions through these routes. The
[paired x86 Decode replay](#x86-decode-viewport) records the first row for
`/Oc=END` at both tested window sizes.

With multiple legacy `/O` options, registered HIEW used the last option
for both mode and position. This held in both orders of Hex and Text, both
orders of Hex and Decode, and with same-mode repeats. `/Oh=ZZ /Oh=21`
started in Hex at `21h`, and `/Oh= /Ot=38` started in Text at `38h`.
The editors matched mode, offset, and exit status in all eight runs
with a valid final option. A final `/Oh=ZZ` or `/Oh=` opened Hex at
zero in HIEW. Hiewbie reports an error before entering the terminal
when the effective startup address is invalid. The fixture's bytes and
modification time remained unchanged in all 20 runs.

Alt+F4 ReLoad, Ctrl+F4 ReRead, and Alt+F10 Leave were replayed on two
generated Hex files. ReRead and ReLoad each adopted an in-place byte change
and kept the position at offset two. Leave returned from the second file at
offset four to the previous file at offset two. A second Leave kept that
last file open. Hiewbie additionally distinguishes replacement identity from
in-place edits and guards all three commands during edit transactions.
When a separate writer changed a source byte in place during Hex edit, the
registered editor ignored ReLoad, ReRead, and Leave and retained its pending
digit. Hiewbie also kept the transaction and reported that the stale source
could no longer supply bytes. Discard left the external write intact in
both editors.

A [paired Files and History replay](../evidence/hiew-8.63-windows-files-lifecycle.json)
removed a selected file before Enter. From Files, HIEW showed `File not
found` with a create prompt and released the prior file. Hiewbie kept the
prior document and selected directory row available for retry. From History,
both editors kept the active document and displayed `File not found`, then
opened the current bytes when a replacement existed at the selected path.
In-place changes to an inactive file were visible on the next Files open.
During a pending Hex edit, Windows denied replacing the file held by HIEW
with a sharing violation. It allowed replacing the path held by hiewbie.
Hiewbie retained the pending transaction. Explicit discard followed by
ReLoad opened the replacement. The editor did not change the original,
replacement, or unrelated file bytes or modification times.

The original `[FileList]` Help assigns Alt+F1 and Alt+F2 to drive selection
and documents four pairs of Ctrl function keys for directory slots. In the
registered 80×25 Windows replay, Alt+F1 opened a titleless gray 72×5 popup.
The three assigned letters C, N, and X occupied one row. Left and Right
moved the highlight without wrapping. Enter opened the selected root, and
typing N opened that root immediately. The lower margin showed the native
device target or mapped directory. In six paired frames, hiewbie matched
all 1,728 cells covering the frame and active letter. Both programs opened
the assigned directory through a direct letter and through Enter. Hiewbie
exposes the Unix filesystem root on Unix. Both editors restored the saved
directory within the same process. After a restart, Ctrl+F2 stayed in the
working directory in both editors. The Unix PTY also verifies that closing
and reopening Files preserves both stored slots within a process and that
neither slot survives exit.

The [registered History replay](#history-and-command-line-files) confirms
the Ctrl+Enter path field and cancellation. Typing a valid first character
replaced the prefilled path. A missing target left the active file open and
raised `File not found`. Dismissing it returned to History with the failed
path in the selected row. Hiewbie matches the alert's border, message, and
text attributes at 80×25. Dismissing it restores the editable draft, and the
original History entry remains available for another open. Holding Ctrl+Alt
shows the license panel. F1 → I → F2 opens hiewbie's file information.

### H24 macro files

In Windows ConPTY at 80×25, HIEW 8.63 recorded cursor moves with Ctrl+Period.
Ctrl+Minus opened a slot list with the recorded key count and a delay column.
Exiting with an unsaved recording prompted for confirmation and then for an
output filename. A generated 1,024-byte fixture was used for four recordings
containing Right, Down, Right then Down, and Down then Right.

The saved files started with the ASCII signature `HiewMacro` followed by
NUL. The single-key samples were 74 bytes and the two-key samples were 79 bytes.
In these samples byte 16 matched the key count, and the bytes `90 01 00 00`
at offset 18 represented the displayed delay of 400 ms. The NUL-terminated
filename started at byte 32. The key records started at byte 69. Right used
`00 4D FF 00 00` and Down used `00 50 FF 00 00`. Reversing the input reversed
the two records.
Other header fields and key encodings remain unmapped.

Launching HIEW with `/MACRO0=` pointing to the saved Right-then-Down file
selected Hex offset `11` before any injected input. The same fixture and
configuration without that option opened at offset zero.

The slot list was measured again on 2026-12-19 in a Windows Server 2022
ConPTY at 80×25 against hiewbie built from `5bf9f907`, with the 32-line
fixture of the function-key sweep. The probe names digit keys `Digit0` to
`Digit9`, so `Ctrl+Digit1` is a chord. A recording of Right copied with F2
into slots 1 to 8 moved one byte on each of Ctrl+1 to Ctrl+8 and Ctrl+0,
from the current cursor; Ctrl+9 did nothing. Enter on slot 0 at 21h moved to
22h ([MAC-05](../ux-deviations.md#mac-05)). Ctrl+1 on an empty slot showed
`Macro 1: not loaded` in a 44×3 window at 11,18 over a blank footer, which
the next key closed without acting on it
([MAC-06](../ux-deviations.md#mac-06)); Enter on the empty slot in the list
showed the same text ([MAC-07](../ux-deviations.md#mac-07)). F2 From 0
copied the keys, flags and the 400 ms delay. Esc in the view with a changed
slot asked `Save macro #0 "" changes` ([MAC-08](../ux-deviations.md#mac-08)).
Macros in an edit were measured on 2026-12-24 in the same setup, in Hex at
100h of a 1,024-byte fixture. A recording of Down played at 111h moved to 121h
and then 131h; End played to the end of the row at the cursor, and Page Down
from 181h to 2E1h. Ctrl+Period also starts and stops a recording in an edit, and
Ctrl+0 plays there with the cursor on the same digit of the byte. F3, `4`, `1`,
Down and Left, recorded from the view and played twice, wrote 41h at 100h, 111h
and 122h. The played F3 was Undo, as F3 is in an edit: it restored the byte and
moved by one. Hiewbie records the command that starts an edit, which does
nothing in one, so there the bytes are at 100h, 110h and 120h
([MAC-10](../ux-deviations.md#mac-10)). Ctrl+Minus did not open the list in an edit; hiewbie opens it.

The raw ConPTY host has no win32-input-mode, so it delivers Ctrl+digits to
hiewbie as control characters, and Ctrl+3 arrives as Esc there; the hiewbie
side of these keys rests on its regressions.

### H24 screen export

A Windows Server Core ConPTY run observed Alt-P in HIEW 8.63 using a generated
file with an ASCII prefix and repeated runs of every byte value. Alt-P opened
a filename prompt with an explicit clipboard destination. Enter on an empty
path dismissed the prompt. A typed filename saved the captured body from before
the prompt, omitting the title, function-key row, and left gutter. This produced
23 rows of 79 bytes in Text and Hex at 80×25, and 27 rows of 99 bytes in Decode
at 100×29. Every row, including the last, ended in CRLF. The rows retained
trailing spaces. They used a single byte per cell. The observed high bytes
matched the CP437 glyphs, the house glyph used byte 0x7f, and DOS glyphs for
bytes 0x01–0x1f became spaces. Applying these rules to the captured viewport
reproduced all three output files byte for byte.

Alt-P also opened the prompt in Hex Edit and over Search. In Hex Edit, typing
the high nibble A over byte 0x41 and saving the screen produced A1 in the
snapshot. Discarding the edit left the source file unchanged. Esc from the
save prompt over Search restored the Search dialog. Choosing an existing file
opened an overwrite dialog, and Esc left the existing bytes intact. A later
[Windows ConPTY replay](../evidence/windows-screen-publication-recovery.json)
observed that Alt+Escape preserved the destination draft and caret and kept the
existing-file review open at 80×25 and 100×35. Hiewbie preserves those states
in the same workflow and in its Save Copy As prompt. Plain Escape cancels.

A [paired Windows replay](../evidence/hiew-8.63-windows-screen-export-code-pages.json)
accepted overwrite in Text, Hex, and Decode at 80×25. HIEW offered Append,
Overwrite, and Cancel. Selecting Overwrite and pressing Enter replaced the
destination. Hiewbie confirmed replacement with Y. In both editors, opening
the confirmation preserved the prior destination bytes and modification time.
The source bytes and modification time were preserved throughout.

The replay crossed console input and output CP437 and CP866 with Windows
system OEM CP437 and CP866, verified by `GetOEMCP`. For each view, all
settings produced the same 1,863-byte exports in both editors, including
trailing spaces and final CRLF. Clipboard export announced `CF_OEMTEXT` first
and returned the same bytes followed by a NUL. In Text and Hex, HIEW's
high-byte glyphs changed with the system OEM page. Hiewbie kept the default
CP437 glyphs. An independent encoding of each pre-prompt viewport reproduced
its exported bytes using the system OEM page for HIEW and CP437 for hiewbie.

A separate Hex replay at console and system OEM CP866 also read the
Windows-provided Unicode clipboard data. Its text matched the CP437
interpretation of the body in both editors. For byte `80h`, the clipboard
returned `Ç` in both cases. HIEW displayed Cyrillic `А` in that cell, and
hiewbie displayed `Ç`.

A Windows Server Core ConPTY observation saved the Search overlay at 80×25
from a generated Text fixture with `CARRY` in the ASCII field. All 1,863
bytes matched the same padded body encoding applied to the console cells
captured before Alt-P. The Hex preview used a blank cell after its last byte
before the field shading. The filename prompt was absent from the export.
The Search cells, source bytes, and source modification time were preserved.
Hiewbie on macOS PTY produced the same 1,863 bytes for the generated Text
fixture at 80×25. The native cell test and screen-export replay check the
preview separator.

A second Windows Server Core ConPTY observation submitted `*` with Enter
on a generated 80×25 Text frame. The first announced format was
`CF_OEMTEXT`. Its 1,863-byte payload matched the file export from the same
frame, followed by a NUL terminator. Win32 also supplied the converted ANSI
and Unicode formats. The converted first row retained 79 characters and
the final CRLF. The reference left the generated file and its modification
time intact.

Hiewbie defaults to the measured body format. A paired Windows ConPTY run
with a generated single-byte x86 NOP file produced identical output bytes
in Hex and Text at 80×25 and Decode at 100×29. Its explicit native full-frame
UTF-8 option retains the former output. Generated Hex, Text, and Decode
exports are also checked by the Unix PTY suite. The browser uses the same
single-byte body encoder. The [Chrome replay](../evidence/browser-screen-frame.json)
queues a worker resize just before the export and verifies that the downloaded
body still contains the previously visible rows and the staged byte. A staged
edit following a combined Big5 Text cell verifies its exact export column.
The independent binary downloads contain the exact edits.
The [earlier terminal replay](../evidence/native-screen.cast)
records the former UTF-8 default.

A native PTY regression captures the pending high nibble A over byte 0x41 as
`A1` and verifies that export leaves the source bytes and timestamp intact.
Refusing a read-only destination and canceling replacement preserve both
outputs. The [Windows publication replay](../evidence/windows-screen-publication-recovery.json)
also verifies that Escape from the overwrite confirmation preserves both
output files, the source, the marked range, and the pending Hex digit.
Replacing the destination from another session after the overwrite
prompt triggers a publication refusal. The refused export leaves both output
files and their timestamps intact and retains the path draft, the last accepted
history entry, the viewport, the marked range, and the edit caret. Entering the low nibble and
saving afterwards writes `A5` at the same source byte. The regression also
confirms that choosing a hard link to the source leaves both paths intact.

The [Kitty application replay](../evidence/kitty-screen-publication-recovery.json)
also replaces a generated destination while the confirmation is open. It
checks both output files and timestamps, the restored path field and caret,
the last successful history entry, the viewport and marked range, and the
pending Hex digit. It verifies terminal mode restoration in separate default
and nondefault sessions.

The [Windows publication recovery replay](../evidence/windows-screen-publication-recovery.json)
opens a generated destination without delete sharing after the overwrite
prompt. Windows refuses the confirmed replacement. At 80×25 and 100×35
hiewbie preserves both outputs and their modification times, removes the
staged output, and keeps the path draft, caret, and successful history. After
releasing the handle, a retry from the same prompt writes the original
captured frame. The Hex viewport, selection, and pending digit survive. F9
publishes the exact completed bytes. The replay also verifies hard-link
refusal and restoration of the primary screen and Win32 input mode.

Run the candidate replay at 80×25 and 100×35 in an isolated Windows ConPTY
using the same executable and commit parameters as the reference replays.

```powershell
$export = (Resolve-Path 'scripts\windows_screen_publication_replay.ps1').Path
$child = @('-NoProfile', '-File', $export, '-Candidate', $candidate,
    '-CandidateCommit', $commit, '-Report', $report, '-IsolatedConsole')
./scripts/run_conpty.ps1 -Executable $ps -Arguments $child -Columns 80 -Rows 25 `
    -TimeoutSeconds 60 -Trace $trace -RequireText 'SCREEN PUBLICATION REPLAY PASSED'
```

Keep the original program and full screen captures local. Public test fixtures
should be generated; publish independently written expectations and sanitized
observations. Repeated hiewbie validation uses its existing core, frontend and
PTY regression suites.
