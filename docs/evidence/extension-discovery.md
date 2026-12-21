# Extension discovery and original HEM qualification

EXT-004, EXT-005 and UX-ADV-04. The [terminal and browser regressions](https://github.com/stokaro/hiewbie/commit/1a55457aacfb0572d61a98a40fcd26c7174749fb)
cover discovery. The separate [packaged HXE exercise](https://github.com/stokaro/hiewbie/pull/785)
covers the 25 example artifacts. Neither requires an original HEM DLL.

## F11 comparison

Use 128 ASCII bytes made by repeating `0123456789ABCDEF` eight times. Open
Hex at offset 4 with keyboard flushing off. Send separate console events.
Windows Server 2022 x64, isolated ConPTY, registered HIEW 8.63 and the
Windows x64 package that pull request CI built at `571fa60b` (the hybrid
catalog of [#667](https://github.com/stokaro/hiewbie/issues/667)). For each
geometry run F11; F11, Down; F11, Down, F6; F11, F5; and F11, Esc in both
programs. F9 and F10 ran on a row each program can unload: Down in the
reference, Down, Down in the candidate, whose first two rows are bundled.

The two catalogs have different contents. The reference had four HEM modules
in its folder and loaded two. The candidate had two bundled entries, one
local extension, and the same four modules beside it, all offered through
the helper. Zero-based coordinates; 100×35 is the 80×25 layout moved ten
columns right with ten more list rows.

| Observation | 80×25 | 100×35 |
| --- | --- | --- |
| Window surface, both programs, 30h | x5–74, y2–22 | x15–84, y2–32 |
| Frame, both programs | x7–72, y3–21 | x17–82, y3–31 |
| `[x]`, 38h | x72–74, y2 | x82–84, y2 |
| Shadow, 03h | x75–76, y3–22 and x7–76, y23 | x85–86, y3–32 and x17–86, y33 |
| Entry rows: selected 0Fh, others 31h, bullet, name | x9–70, bullet x9, name x12 | x19–80, bullet x19, name x22 |
| Candidate footer: divider, description, HEM line | y18–20 | y28–30 |
| Info box, 66 wide, 70h, `[x]` 78h | x7–72 | x17–82 |

Outside the entry rows and the function bar, every cell of the window had
the same attribute in both programs, at both sizes, after F11 and after
Down. The candidate's extra entries are 31h where the reference has empty
30h rows. The candidate footer rows keep 30h, as the reference's empty rows
there. The bottom frame names the extension directory in the candidate and
the module folder in the reference.

The bar differs in three places. hiewbie adds F1 Help, F2 Path, F3 Follow
and F4 Rescan, which HIEW leaves empty. F9 Unload is dimmed on a bundled
row. At 100 columns HIEW shows twelve eight-cell slots: `11Hem` and an
empty `12` in the list, and all twelve empty while Info is open. At
`571fa60b` hiewbie showed ten slots there. It now shows twelve, spread as
[BAR-01](../ux-deviations.md#bar-01) approves, with `11Hem` in the list.
F11 in HIEW's list runs the selected module, as Enter does, and does
nothing on a module that is not loaded; hiewbie's F11 runs the selected
entry as Enter does.

Both Info boxes are centered, as tall as their lines plus four, with the
frame inset by two columns and one row. The reference showed a module with
11 lines (15 rows, y5–19 at 80×25); the candidate showed a bundled
operation with 6 lines (10 rows, y7–16). Both shadows cover two columns to
the right and one row below. The reference keeps the characters there at
00h, so the list frame stays under the bottom shadow row. The candidate at
`571fa60b` cleared them to 07h. From
[#913](https://github.com/stokaro/hiewbie/pull/913) it also keeps them at
00h; see [HEM module Info](#hem-module-info) for the later measurement.

F9 kept the row and removed its bullet in both programs, and F10 restored
the bullet. F5 showed the reference's two modules that did not load; the
candidate had nothing hidden and its divider changed to say that F5 hides
what is not loaded.

F11-06: Esc restored the opening grid in all 2,000 or 3,500 cells,
including attributes, in both programs. The reference kept the console
position at (0,0). The candidate reported (79,24) or (99,34) before F11 and
after Esc, so the one-column shift recorded at `d40d374e` did not reproduce
here or at `8b35b903`. All 28 input files remained byte-identical. Visible
caret appearance is covered by the [caret comparison](../compatibility-status.md#visible-caret)
for [#889](https://github.com/stokaro/hiewbie/issues/889).
The [decision register](../ux-deviations.md#f11-catalog-comparisons)
records the owner's decisions.

The [F11-02 status row test](../../crates/hiewbie/src/terminal/hem_tests.rs)
replays the two messages from [#876](https://github.com/stokaro/hiewbie/issues/876)
at 80×25 and 100×35 with generated module registrations. The current frame
has 62 cells for the message at both sizes. A long module title gives way
to the filename. A refusal keeps both the reason and the fact that the
document did not change. An ellipsis marks a cut. The test compares every
cell outside the message with the same catalog before the note appeared.
It exercises the terminal renderer without loading third-party modules.

### HEM module Info

Same input, Windows Server 2022 x64 and registered HIEW 8.63 at 80×25 and
100×35, on 2026-12-18. The module folder held four public modules: Hashes
2.00 (SDK 0.53), PeEntryPointHere 1.05 (SDK 0.46), XorBlock 1.00 (SDK 0.35)
and the SDK's Sample2 1.01 (SDK 0.46). Without F5 the list showed only
Hashes, with a bullet. F5 added the other three without bullets. F6 opened
Info on all four rows.

The Info title is the short name from the registration. The rows, with
labels padded to 13 columns:

| Row | Content |
| --- | --- |
| 1 | the module path |
| 2–4 | the three about strings of the registration, an empty row for an empty string |
| 5 | `Hem Version: ` major `.` two-digit minor, three spaces, `SDK Version: ` the same form |
| 6 | `Mode(s):` Text, Hex and Code for flags 1h, 2h and 4h, joined by two spaces, then `(Block Only)` for 80000000h |
| 7 | `Type(s):` Disk, File, NE, LE, LX, PE, PE+, NLM, ELF, E64, MCH and M64 for flags 8h, 10h, 40h, 80h, 100h, 200h, 1000h, 400h, 800h, 2000h, 4000h and 8000h, in that order, joined by one space |
| 8 | `Hem2HemGate: ` `none`, or `Present` when the registration has a gate |
| 9 | `Hem address: ` eight hexadecimal digits |
| 10 | `Memory stat: balance +0, reallocs 0` |
| 11 | `Last result: OK` |

Sample2 has no entry point. Its Info kept rows 1 to 8 and ended with
`Load error:  No entrypoint`. Copies of PeEntryPointHere with other flags
fixed the bit mapping: 10006h and 20006h (the TE bits) left `Type(s):`
empty, 0 left both rows empty, and 201h showed `Text` and `PE`. Hashes
registers 3FFDFh. Its `Type(s):` row filled the box and ran through the
right frame; the next label spilled over the left frame of the row below.
The addresses differed between modules and runs. Every module showed
`Last result: OK` before it ran, because HIEW loads its modules at startup.

The Info box geometry follows the rule above: 11 lines, 15 rows, frame
x9–70 and y6–18 at 80×25. The shadow is 00h and keeps the characters below
it in both programs. hiewbie's
[`f11_03_info_is_a_read_only_box_over_the_list_at_80x25_and_100x35`](../../crates/hiewbie/src/terminal/f11_catalog_tests.rs)
checks the attribute and the glyphs at both sizes.

Before the F11-07 to F11-11 decisions, hiewbie loaded a module only when it
ran and showed `Load error:` for Sample2. The portable runtime, measured at
`1b679413` on macOS 26 arm64 in a Tart virtual machine with the same four
modules, showed the file name as the title and only the loader rows before
a run; after a run the registration rows matched HIEW's for Hashes, XorBlock
and PeEntryPointHere at 80×25 and 100×35, with the `Type(s):` row cut at
`M64`. Sample2 showed `Load error:  invalid HEM registration: the module has
no entry point (-6)`, where the native helper said that the module only
serves other modules and appended its data execution prevention note.

Since the decisions, F6 loads a module that has not registered in this
session, after the same grant as a run and through the same helper, and
keeps the registration while the file is unchanged. Info adds
`Preferred base:` from the PE header, `Last load address:` from the native
helper or `Emulator load address:` from the portable runtime, HIEW's
`Memory stat:` and an `SDK memory:` row from the last run, `N/A` where
nothing is known, `Direct execution:` for a Hem2Hem-only module, a `DEP:`
row with the helper's policy, and separate `Discovery:`, `Metadata:` and
`Resident:` rows. Type(s) names the TE bits and shows undefined
bits as values, and long rows continue under their value. The
[decision register](../ux-deviations.md#f11-07) lists the regressions.

## Repeatable candidate checks

- `extension_discovery_routes_restore_the_selected_row_and_return_to_the_same_byte`
  uses the same bytes and dimensions. F11, Ctrl+N and the command index
  `extensions.open` produce equal grids. A click and Down select the same
  description. Up restores the first entry. Help and cancel restore focus,
  the editor grid, byte offset 4, history, generation and all bytes.
- In [the same suite](../../crates/hiewbie/src/terminal/extensions_tests.rs),
  `the_extension_catalog_footer_stays_outside_the_selectable_list`
  checks arrow and pointer boundaries. `the_extension_directory_loads_in_name_order_and_rescans`
  checks a malformed file, the hidden failure row, F9 unload, F10 load and F4
  rescan. The [window cell tests](../../crates/hiewbie/src/terminal/f11_catalog_tests.rs)
  check HIEW's window, the Info box, F5 Hidden and the dimmed keys at 80×25
  and 100×35.
  `empty_results_only_offer_cleanup_for_state_owned_by_the_same_extension`
  and its browser counterpart protect [#498](https://github.com/stokaro/hiewbie/issues/498).
- The `extensions`, `wasm_analysis` and `extension_commands` scenarios in
  [PTY smoke](../../scripts/pty_smoke.py) cover clicking the Hem slot,
  canceling, loading a generated local operation, stopping analysis,
  running the next command and checking saved bytes. The
  [packaged browser check](../../scripts/web_smoke.mjs) compares names,
  descriptions and availability via the menu, Advanced commands and F11.
  Escape keeps offset 7 and the marked block. Three malformed loads leave
  the editor ready for the next valid file, Undo, Redo and export.
  The browser picks a local artifact. F4 directory rescan, F5 Hidden, F6
  Info, F9 unload and F10 load belong to the native catalog.

## Separate qualification claims

The investigation required by [#1](https://github.com/stokaro/hiewbie/issues/1)
ended in [#84](https://github.com/stokaro/hiewbie/issues/84).
[ADR 0011](../adr/0011-portable-hem-runtime.md) and
[ADR 0012](../adr/0012-windows-hem-helper.md) record the subsequent working
adapters. EXT-005 requires accurate admission and the specified module
behavior. It does not imply every DLL works on every host.

| Route | Tested boundary and remaining work |
| --- | --- |
| Original DLL and gateway | The [gateway table](../adr/0011-portable-hem-runtime.md#hem-service-matrix) separates supported operations from omitted services. [Windows helper record](hem/windows-helper-reference.json) at `7700e4a4` contains 53 scenarios. The independent [8.63 comparison](hem/windows-hiew-comparison.json) agrees on 36 of 37 with no read-only equivalent for the last case. |
| Source rebuilds and a native SDK | [#250](https://github.com/stokaro/hiewbie/issues/250) tracks the ecosystem. [#253](https://github.com/stokaro/hiewbie/issues/253) schedules the additional SDK, source-compatible rebuilds and broader original-module support after #1 and evidenced #98 acceptance. The existing binary helpers do not establish source compatibility. |
| Windows x64 terminal and CLI | The 32-bit Windows helper ran 24 of 24 tested variants at `6d5bef92` in a Hyper-V container. The original [matrix](../hem-corpus-results.md) has no Windows results for ten other variants. |
| Windows x64 desktop | [#574](https://github.com/stokaro/hiewbie/issues/574) verified [EntropyAnalyzer](hem/windows-qualification/entropy-analyzer/README.md) and [PInvoker](hem/windows-qualification/pinvoke-viewer/README.md) in a logged-on Windows 10 session. The [desktop ledger](hem/windows-qualification/README.md) records those and the other interactive runs separately. |
| Windows ARM64 | The [archive](../../build/targets.json) includes the x86 helper. The [native ARM64 job at `300c3788`](https://github.com/stokaro/hiewbie/actions/runs/49873009312/job/153688197148) exercised a generated fixture through F11, the CLI and the extracted package. The [packaged replay at `84373d01`](https://github.com/stokaro/hiewbie/actions/runs/49938749785/job/153940669871) ran the unchanged XorBlock and PeEntryPointHere modules through the CLI and F11 on Windows build 26200 and matched the licensed HIEW 8.63 bytes on the same generated inputs. |
| macOS arm64 and x86-64 terminal and CLI | At `b97ac3f0`, 34 of 34 included variants passed on each target, including the original mbytes2csrc, CheckSumAdjust, LibView and ElTorito in the [catalog replay](hem/macos-catalog.md) and the [CURSOR fix](hem/cursor-portable.md). The x86-64 executable ran under Rosetta 2 on Apple silicon. The earlier failed row is linked from the ADR. See the [per-host report](../hem-corpus-results.md) and the separate [trace replay](../adr/0011-portable-hem-runtime.md#host-matrix). |
| GNU/Linux x86-64, arm64, RISC-V and FreeBSD x86-64, arm64 | Packaged child protocol runs cover startup and a generated probe. The public variant matrix has no production per-module run on these hosts. [#609](https://github.com/stokaro/hiewbie/issues/609#issuecomment-7775629971) qualified the macOS corpus. |
| Browser | Packaged HXE execution is available. An opt-in package runs original HEM DLLs in a dedicated restricted worker; PeEntryPointHere and XorBlock have packaged Chromium replays, and other validated artifacts are best effort. Broader browser qualification remains under [#517](https://github.com/stokaro/hiewbie/issues/517). |

[Capabilities](../../crates/hiewbie/src/capability_output.rs) report
`extensions.hem` as limited with the matching helper and unavailable without
it. `hem_answers_need_the_runner_and_the_runner_names_a_missing_helper`
exercises the missing case. On portable hosts,
`unqualified_module_is_offered_as_best_effort_before_any_grant` confirms that
an unknown but valid artifact reaches consent without an automatic grant. The
opt-in `a_byte_distinct_kiewtai_copy_runs_as_best_effort_in_f11` replays the
parser through the production helper after its digest changes. Best effort
confers no qualification or extra authority. A helper's presence alone cannot
promote a row.

The [packaged browser replay](../../scripts/hem_browser_smoke.mjs) checks the
difference between approving a proposal and saving the browser session. For
both original modules, Undo before F9 must clear the pending edit and disable
Download. Redo must restore the exact proposed bytes. Escape discards the XOR
edit. After F9 saves a PE change, Undo of a second proposal must leave the
first saved copy available for download. The selected files stay unchanged.

The [native dialog checks](../../crates/hiewbie/src/terminal/hem.rs)
cover the 8.63 message choices, the later Kiewtai menu width and choice
navigation, and the later Hashes copy actions. The [ABI test](../../crates/hiewbie-hem/src/abi.rs)
`sdk_050_complete_file_mask_covers_newer_te_executables` covers the later
mask rule. Keep the [8.63 message](hem/pe-entry-message-ui-863.md),
[8.69 Kiewtai](hem/kiewtai-public-ui.md), [8.81 mask](hem/all-executable-mask-881.md)
and [8.83 Hashes](hem/hashes-public-ui.md) observations versioned independently.
