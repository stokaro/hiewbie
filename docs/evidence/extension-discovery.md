# Extension discovery and original HEM qualification

EXT-004, EXT-005 and UX-ADV-04. The [terminal and browser regressions](https://github.com/stokaro/hiewbie/commit/1a55457aacfb0572d61a98a40fcd26c7174749fb)
cover discovery. The separate [packaged HXE exercise](https://github.com/stokaro/hiewbie/pull/785)
covers the 25 example artifacts. Neither requires an original HEM DLL.

## F11 comparison

Use 128 ASCII bytes made by repeating `0123456789ABCDEF` eight times. Open
Hex at offset 4 with keyboard flushing off. Send separate console events.
For each geometry, run F11, Down, Up, Esc in registered HIEW 8.63 and the
Windows x64 candidate at `d40d374e`. Repeat with F11, Down, F6, Esc, Esc
in the reference and Ctrl+N, Down, F1, Esc, Esc in the candidate. This second
pass tests each program's own information or Help route. F1 Help and F6 Info
have different contents. The same-key [paired catalog replay](hem/paired-hiew-863.json)
also records the F6/F9/F10 differences with a single public module.

Windows Server 2022 x64, isolated ConPTY. Zero-based coordinates. The two
catalogs have different contents. The reference used its installed modules
and the candidate had two bundled entries without a helper. Ranges give
changed cells, including the shadow where present. They describe this
fixture only.

| Observation | 80×25 | 100×35 |
| --- | --- | --- |
| First line of the reference catalog | x5–74, y2 | x15–84, y2 |
| First line of the candidate catalog | x7–72, y7 | x17–82, y12 |
| Down in the reference | x9–70, y4 and y5 | x19–80, y4 and y5 |
| Down in the candidate | x11–68, y9 and y10, detail changes on y12 | x21–78, y14 and y15, detail changes on y17 |
| First line changed by reference Info | x7–72, y5 | x17–82, y10 |
| First line changed by candidate Help | x4–75, y4 | x4–95, y9 |

The first Esc from Info or Help returned to the selected second row with
all characters and attributes restored. On both routes each program's
final editor grid matched its opening grid in all 2,000 or 3,500 cells,
including attributes. All eight input files remained byte-identical.
The console cursor stayed at (0,0) in the reference. In the 80-column
candidate the recorded position went from (79,24) to (78,24) on return.
At 100 columns it returned to (99,34). This measures the console write
position. Visible caret appearance remains open in [#889](https://github.com/stokaro/hiewbie/issues/889).
The [decision register](../ux-deviations.md#f11-catalog-comparisons)
keeps the existing differences pending.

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
| Windows x64 terminal and CLI | The 32-bit Windows helper ran 24 of 24 tested variants at `6d5bef92` in a Hyper-V container. Ten more variants have no Windows run in the [matrix](../hem-corpus-results.md). [#574](https://github.com/stokaro/hiewbie/issues/574) retains the interactive desktop cases. |
| Windows ARM64 | The [archive](../../build/targets.json) includes the x86 helper. The [native ARM64 job at `300c3788`](https://github.com/stokaro/hiewbie/actions/runs/49873009312/job/153688197148) exercised a generated fixture through F11, the CLI and the extracted package. The [packaged replay at `84373d01`](https://github.com/stokaro/hiewbie/actions/runs/49938749785/job/153940669871) ran the unchanged XorBlock and PeEntryPointHere modules through the CLI and F11 on Windows build 26200 and matched the licensed HIEW 8.63 bytes on the same generated inputs. |
| macOS arm64 and x86-64 terminal and CLI | At `b97ac3f0`, 34 of 34 included variants passed on each target, including the original mbytes2csrc, CheckSumAdjust, LibView and ElTorito in the [catalog replay](hem/macos-catalog.md) and the [CURSOR fix](hem/cursor-portable.md). The x86-64 executable ran under Rosetta 2 on Apple silicon. The earlier failed row is linked from the ADR. See the [per-host report](../hem-corpus-results.md) and the separate [trace replay](../adr/0011-portable-hem-runtime.md#host-matrix). |
| GNU/Linux x86-64, arm64, RISC-V and FreeBSD x86-64, arm64 | Packaged child protocol runs cover startup and a generated probe. The public variant matrix has no production per-module run on these hosts. [#609](https://github.com/stokaro/hiewbie/issues/609) retains host and corpus qualification. |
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
