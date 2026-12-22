# HIEW 8.63 requirement owners

The [regression sample](requirement-replay.md) and [package qualification](main-candidate.md)
use [`8026a710`](https://github.com/stokaro/hiewbie/commit/8026a7105601316471c00008841a01293283a4ad). The [December 20 index](https://github.com/stokaro/hiewbie/blob/8026a7105601316471c00008841a01293283a4ad/docs/evidence/requirement-owners.md)
records the earlier sample at `0f484e99`. The original measurements below
retain their source revisions, platforms and input limits.

Start with the ID in the [compatibility contract](../compatibility.md).
The [ledger](../compatibility-status.md) describes the implementation and
its limits. The replay names one passing test, its input, the frontend
and any outstanding work at that revision. The tables here identify
the stories that supplied the work and the changes that landed it.
An issue can own several requirements, and a single requirement can
depend on several stories. Use all its rows together.

## Contextual commands and screen review

The December 20 review at `0f484e99` includes the changes from
[#1094](https://github.com/stokaro/hiewbie/pull/1094) and
[#1095](https://github.com/stokaro/hiewbie/pull/1095). The following
checks passed on macOS ARM64. The Windows comparisons have their own
inputs, revisions and limits. These three rows meet the ledger's
**Implemented** criterion. This review adds no UX exceptions.

| Requirement | Regression at `0f484e99` | Independent evidence and scope |
| --- | --- | --- |
| [UI-005](../compatibility-status.md#ui-005-contextual-commands) | `plain_commands_route_context_collisions_and_keep_unavailable_rows_visible` checks state-dependent dispatch. `pe_summary_grays_import_and_export_without_their_directories` checks caption colors, actions, return state and unchanged bytes on 46 PE32/PE32+ inputs at both sizes. | The [paired sweep](hiew-8.63-windows-function-key-sweep.json) covers 18 states × 48 chords × two sizes. Its [decision checks](../../scripts/test_normalize_function_key_sweep.py) separate matching effects, extra notices and the individual FK cases. The [terminal report](terminal-acceptance.md#contextual-key-checks-for-665) separates physical keys, injected keys and transfers of console ownership. |
| [UI-008](../compatibility-status.md#ui-008-screen-comparisons) | `assembler_matches_observed_prompt_geometry_caret_and_candidate_rows` checks fields and caret placement. `caret_returns_to_its_cell_after_help_in_edit_search_and_goto` and the [Files tests](../../crates/hiewbie/src/terminal/file_picker/tests.rs) check restoration and clipping. The native PTY replay includes resize and pending edits. | The [screen comparison](hiew-8.63-windows-screen-differences.json), [Files observations](../reference/hiew-8.63.md#file-listing) and [PE follow-up](../reference/hiew-8.63.md#pe-summary-keys) cover the corresponding Windows frames. [BAR-01](../ux-deviations.md#bar-01) applies only to function-key geometry. File attributes, progress during F9 and accessible palettes have separate ledger evidence. |
| [UI-011](../compatibility-status.md#ui-011-visible-differences) | `contextual_help_routes_keep_the_same_prompt_and_pending_edit` covers nested Help. `all_kept_colors_distinguish_marked_bytes_in_every_native_view` covers cyan and the other marks. `native_auto_uses_the_legacy_profile_and_explicit_detection_leaves_manual_selection_untouched` covers Auto and manual encoding. | The [decision register](../ux-deviations.md) records accepted and declined choices individually. The [encoding contract](../adr/0010-bounded-encoding-detection.md) retains Unicode precedence. The [F11 outcome test](../../crates/hiewbie/src/terminal/extensions/catalog.rs) checks text, placement and unchanged state at both sizes. |

The [Windows x64 package](https://github.com/stokaro/hiewbie/actions/runs/50620430541/job/156196669543)
from `c2919e43` (the same tree as `de7a2023`) passed all 92 ConPTY
runs of the PE summary cases on Windows build 20348. In the 60 same-size
comparisons, colors, action and Escape matched the HIEW observations.
The other 32 wide runs used the 80-column behavior and BAR-01 geometry.
In 44 runs the expected list entry appeared. In 48 the inactive key
kept the summary open. Every input retained its bytes and modification time.

For [H09](../reference/hiew-8.63.md#search-fields-direction-and-continuation),
the [older Windows package](https://github.com/stokaro/hiewbie/actions/runs/50639291198)
and the [fixed one](https://github.com/stokaro/hiewbie/actions/runs/50645995070/job/156276661681)
each ran six ConPTY sessions on x64 build 20348. The test merge `4e552600`
has the same tree as `7d1e3eb2` in [#1115](https://github.com/stokaro/hiewbie/pull/1115).
At 80×25 and 100×35 the three hits of `41 ?? 41` stayed at offsets 1, 6
and 12. The number of Hex cells with attribute 71h fell from nine to
three for each hit and from twelve to three for a four-byte hit at 15.
The same six Decode digits and three Text characters stayed selected
after a mode change. The two builds also agreed on offsets, Decode
and Text in a [native PTY](../../scripts/pty_smoke.py) on macOS ARM64,
including repeat on overlapping pairs. Bytes and timestamps survived
every session. The original observation covers the settled Hex selection
and leaves its lifetime after navigation open.

The packaged browser's [Search replay](browser-core-parity-acceptance.md#hex-search-and-repeat)
now covers H06 through H09 and H19. In Chrome 159.0.8154.108 on macOS
ARM64, [#1117](https://github.com/stokaro/hiewbie/pull/1117) at `c7cf5ef3`
marked three Hex cells and retained the entire match in Text. On
`AAAABAAACCCAAA`, Shift+F7 found the pairs at 0, 2, 5 and 11 and
reversal found 6 and 5. At `40592fdf` in
[#1121](https://github.com/stokaro/hiewbie/pull/1121), the title, F7 and
repeat agreed on direction and scope after Esc. In the 70-line Text file,
scrolling after hits on lines 6, 35 and 65 put lines 1, 22 and 29 at the
top of the 24-row viewport. The worker checked the corresponding
[23-row case](browser-core-parity-acceptance.md#text-scrolling-after-a-hit)
independently.

The [character tests](browser-core-parity-acceptance.md#character-case-and-utf-16-alignment)
in [#1124](https://github.com/stokaro/hiewbie/pull/1124) at `562644ca` reached
the CP437 and CP866 capitals at offset zero and their lowercase forms
at 3. F6 selected odd offsets in UTF-16. With both byte orders, the
first two hits were 5Fh and 69h. F5 GoLast restored the original hit at
01 after Other reached 04, and Backspace returned to the prior location.
These were separate local runs of the extracted archives. The [browser CI run](https://github.com/stokaro/hiewbie/actions/runs/50661164924)
on the test merge `f8720175` used the same tree as `562644ca`.
All six named Search checks passed in each of the three editor logs
for that tree. Chrome 159.0.8154.58 exercised the standard and HEM
archives. Chrome 120.0.6099.109 repeated the checks on the identical
HEM archive. The reports matched the package and log digests.

The [prompt replay](browser-core-parity-acceptance.md#help-in-an-active-dialog)
in [#1126](https://github.com/stokaro/hiewbie/pull/1126) checked the
extracted archive at `6d464920` in Chrome 159.0.8154.108 on macOS ARM64.
F1 identified Goto, Calculator and Search. It showed the current search
direction and area, explained the disabled Case and Odd commands in Hex,
and offered GoLast after a hit. For both UTF-16 byte orders, the bar
showed Odd on even offsets and Even on odd offsets. Escape restored
the draft and the active keys. The checks include Shift-JIS exact case,
Strings, and the extension's enabled Fold and disabled Unfold commands.
The [CI replay](https://github.com/stokaro/hiewbie/actions/runs/50665551562)
ran at `a756c58d`, with the same tree as `6d464920`. All three logs
also recorded these prompt checks and the six Search cases. The
standard and HEM builds ran on Chrome 159.0.8154.58. The same HEM
build ran on Chrome 120.0.6099.109.

The [main run at `0f484e99`](https://github.com/stokaro/hiewbie/actions/runs/50670120978)
repeated all seven cases in the three editor logs. Each report matched
the embedded build ID, ZIP digest and replay log digests. Both Chrome
versions used the same HEM package and passed the separate module replay.

The Windows package from #1115 passed the title name checks from the
[screen comparison](hiew-8.63-windows-screen-differences.json) on 14
generated files. Each contained 64 bytes of 90h. On opening and after
Home at both sizes, names of 15, 16, 17, 22, 35, 36 and 45 cells produced
12 full names and 16 shortened names across the 28 frames. Every frame
had the expected name, marker position and two blanks before the status
arrow. The input files retained their bytes and modification times.
This repeats the recorded geometry on hiewbie. The
[earlier comparison](https://github.com/stokaro/hiewbie/blob/7d1e3eb2d9d5cc9d259f2e823bdf1a9180f8a861/docs/reference/hiew-8.63.md?plain=1#L1979-L1989)
covers attributes.

The [caret comparison](terminal-acceptance.md#caret-in-windows-terminal-and-conhost)
covers Windows Terminal, conhost, Terminal.app and iTerm2, including
the separate macOS VM observation. The [xterm run](terminal-acceptance.md#caret-in-xterm-under-xvfb)
used Xvfb. The owner accepted the missing native Linux desktop observation
on December 19. The [versioned reference](../reference/hiew-8.63.md#unresolved-reference-questions)
has no open questions. Historical captures retain their original scope.

### Supplementary mouse input

The [Windows observations](hiew-8.63-windows-mouse.json) belong to
[#132](https://github.com/stokaro/hiewbie/issues/132). At `0f484e99`,
`command_index_runs_the_same_document_controls_as_function_keys`
checked the keyboard path. The [native tests](../../crates/hiewbie/src/terminal/tests.rs)
also checked drag direction, cancellation on resize, modal ownership
and preservation of a pending digit. The [full PTY run](../../scripts/pty_smoke.py)
on macOS ARM64 passed reversed block marking, low-digit editing,
PercentBar navigation, Strings and Files selection, capture cleanup
and operation with `Mouse = Off`.

The [Windows replay](../../scripts/windows_prompt_smoke.ps1) ran
`native-mouse.bin` once in each [final ZIP](https://github.com/stokaro/hiewbie/blob/8026a7105601316471c00008841a01293283a4ad/docs/evidence/main-candidate.md#execution-by-artifact).
The click, wheel and keyboard edits saved `1A` at offset 0 and `D3` at
offset 17. A reverse drag selected offsets 3 through 5. The
[browser replay](../../scripts/web_smoke.mjs) in Chrome 159.0.8154.108
on macOS ARM64 exercised both drag directions, shrinking a block to
one byte, automatic scrolling, cancellation and Unicode paths.

### Device access on disposable media

DEV-001 through DEV-006 combine dialog checks, simulated failures
and exercises of the operating system adapters. At `0f484e99` the
[Files test](../../crates/hiewbie/src/terminal/file_picker/tests.rs)
opened the Devices list with Alt+F3. It checked the border, placement,
hidden caret and selection at both sizes using a generated entry. The
[review test](../../crates/hiewbie/src/terminal/file_picker/device.rs)
required a separate Enter to adopt the device after Help.
The [core capability test](../../crates/hiewbie-core/src/capabilities_tests.rs)
checked that `devices.raw` is unavailable without an adapter. The
[platform results](../compatibility-status.md#dev) include the
following evidence from `0f484e99`.

| Environment | Device exercise | Observed result |
| --- | --- | --- |
| [Linux x64](https://github.com/stokaro/hiewbie/actions/runs/50670120963/job/156352101073) | [Loop image](../../scripts/linux_device_fixture.py) | The Devices list opened read-only. Files selection, confirmed edit, reopen and an extension read passed. |
| macOS [ARM64](https://github.com/stokaro/hiewbie/actions/runs/50670120963/job/156352101118) and [x64](https://github.com/stokaro/hiewbie/actions/runs/50670120963/job/156352101050) VMs | [Disk image](../../scripts/macos_device_fixture.py) | Block and raw reads, read-only selection, exclusive access, cancel, exact patch and reopen passed. An extension read both devices. |
| Windows [x64 build 20348](https://github.com/stokaro/hiewbie/actions/runs/50670120963/job/156352101265) and [ARM64 build 26200](https://github.com/stokaro/hiewbie/actions/runs/50670120963/job/156352101098) VMs | [VHD and logical volume](../../scripts/windows_device_fixture.ps1) | Both full ConPTY reports passed 81 scenarios including `disposable-windows-device-fixtures`. The physical disk test canceled and then confirmed a patch. The volume test checked a busy file, reopened the locked edit and compared surrounding bytes. |
| FreeBSD 14.5 [x64 with KVM](https://github.com/stokaro/hiewbie/actions/runs/50670120964/job/156352028547) and [ARM64 with TCG](https://github.com/stokaro/hiewbie/actions/runs/50670120964/job/156352028829) | [Vnode-backed memory disk](../../build/freebsd/guest.sh) | Both guests checked geometry, advisory access and a denied write. Cancellation preserved the 48h marker. The confirmed edit produced A5h and the entire 1 MiB image matched. |

The editor digests in both Windows reports and both FreeBSD reports
matched the corresponding [candidate](https://github.com/stokaro/hiewbie/blob/8026a7105601316471c00008841a01293283a4ad/docs/evidence/main-candidate.md) executables.
The Windows full ConPTY runs and the extracted ZIP runs cover different
scenarios. Only the latter qualify those final ZIPs. The macOS and Linux
device checks used native test builds. These results concern disposable
media only.

### What a passing repeat test means

The [registered replay](../reference/hiew-8.63.md#registered-windows-search-replay)
and [Windows span results](hiew-8.63-windows-search-spans.json) explain
three decisions for [SEARCH-002](../compatibility.md#7-search-annotations-and-advanced-parity),
[#50](https://github.com/stokaro/hiewbie/issues/50) and
[#213](https://github.com/stokaro/hiewbie/issues/213). The
[native regressions](../../crates/hiewbie/src/terminal/search_scope_tests.rs)
and [worker tests](../../crates/hiewbie-web/src/session/tests/search.rs)
cover the current contract. They followed the December 20 sample.

| Action | HIEW 8.63 on Windows x64 | Current hiewbie rule |
| --- | --- | --- |
| Forward repeat in 03h through 06h after Ctrl+Home or Ctrl+End | Hit at 00h with Block still displayed | [Approved](../ux-deviations.md#h07-03) to stay inside the mark and find 03h. Backward repeat finds 06h in both. |
| Replace the mark after a scoped hit | Masked repeat found 1FFFFh in the new mark | [Follow HIEW](../ux-deviations.md#h07-04). Find 1FFFFh, then miss at 20002h. Clearing alone retains the range. |
| Stop a backward scan with Esc after an earlier forward hit | Repeat missed at the backward boundary of the 256 MiB fixture | [Follow HIEW](../ux-deviations.md#h07-05). Retry the interrupted mask backward without adding a history entry or accepting a provisional hit. |

On December 21, 2026 an independent macOS ARM64 PTY run of the
[optimized build](https://github.com/stokaro/hiewbie/commit/bf1ad60dfe35712dccd51c4e3adc13ad85f5cdc0)
read the generated inputs from the span record. The two boundary resets
returned to 03h. The replacement reached 1FFFFh, exhausted at 20002h
and restored 1FFFFh on dismissal. The interrupted mask restarted from
0FFFFFFFh, missed at 00h and restored 0FFFFFFFh on dismissal. The entire
files and their timestamps matched before and after each run.

Esc **in the prompt** has its own rules. [FK-42](../ux-deviations.md#fk-42)
and [FK-54](../ux-deviations.md#fk-54) apply a change in direction or area
to the next repeat. They do not address cancellation during the scan.

### Display tables and translation during editing

The [Windows controls and native replays](binary-table-editing.md)
extend the [original measurements](hiew-8.63-windows-binary-tables.json).
HIEW and hiewbie now both display `0046` for the final half-word.
The owner approved [physical-byte editing](../ux-deviations.md#h25-01),
[display-only padding](../ux-deviations.md#h25-03),
[Utf-8 lead cells](../ux-deviations.md#h25-02) and
[immediate XLT selection in EDITMODE](../ux-deviations.md#h03-01).
The [native tests](../../crates/hiewbie/src/terminal/binary_table_tests.rs)
and [PTY replay](../../scripts/pty_smoke.py) cover the corresponding
transactions and exact output. The Text control uses separate mappings
to isolate [the selected hit at 01h](../ux-deviations.md#h07-06)
from [repeat with the original case map at 03h](../ux-deviations.md#h07-07).
These are approved differences within the existing requirements.

### Original HEM modules on Windows

The [ARM64 package](../adr/0012-windows-hem-helper.md#packaged-windows-arm64-replay)
in [#834](https://github.com/stokaro/hiewbie/pull/834) closed
[#572](https://github.com/stokaro/hiewbie/issues/572). The
[desktop reports](hem/windows-qualification/README.md) in
[#878](https://github.com/stokaro/hiewbie/pull/878) closed
[#574](https://github.com/stokaro/hiewbie/issues/574). The
[candidate checks](https://github.com/stokaro/hiewbie/blob/8026a7105601316471c00008841a01293283a4ad/docs/evidence/main-candidate.md#notices-and-archive-integrity)
identify the two Windows binaries used for the later ARM64 replay.
The [EXT-005 results](../compatibility-status.md#ext-005-original-hem-workflows)
distinguish these workflows from the macOS corpus and portable traces.

## Reading the ownership tables

[The epic](https://github.com/stokaro/hiewbie/issues/1) assigned
156 requirements, 48 UX cases and all 25 HIEW scenarios. Two additions
bring the current scope to 157 and 49. UI-016 has separate settings
owners. UX-SRCH-06 belongs to Strings under H22. The
[UX table](requirement-replay.md#ux-scenarios-and-reference-evidence)
links each case directly to its priority, requirement group and all
relevant H or additional observations at the measured revision.

The [owner check](../development-workflow.md#checking-the-parity-inventory)
matched all 704 original pairs of an ID and an owner in
[#1](https://github.com/stokaro/hiewbie/issues/1) to the tables below.
Of the 76 implementation and acceptance stories, 75 were completed,
including the mouse and compressed ELF additions. All 25 follow-ups
in [#664](https://github.com/stokaro/hiewbie/issues/664) were completed.
Their 57 requirement assignments also matched. With the two settings
checks in [#626](https://github.com/stokaro/hiewbie/issues/626) and
[#638](https://github.com/stokaro/hiewbie/issues/638), 102 of these
103 stories closed as completed. None closed as a duplicate or as
unplanned. The changes below are in the measured history. An acceptance
link identifies the evidence when there was no single closing merge.
This count records the status before merging the final report for
[#98](https://github.com/stokaro/hiewbie/issues/98).

The change links identify what landed. For example, #1074 needed
both the browser Trace changes in #1084 and the alerts in #1083.
The acceptance comment on #1037 preceded the follow-up in #1066.

### Checks added after the December 20 sample

[PR #1131](https://github.com/stokaro/hiewbie/pull/1131) covers the
universal job budget in [#1128](https://github.com/stokaro/hiewbie/issues/1128),
an extra Mac replay in [#1129](https://github.com/stokaro/hiewbie/issues/1129)
and the HEM helper slice checks in [#1130](https://github.com/stokaro/hiewbie/issues/1130).
The [downloaded packages](https://github.com/stokaro/hiewbie/blob/8026a7105601316471c00008841a01293283a4ad/docs/evidence/main-candidate.md#additional-tests-of-downloaded-packages)
still came from `0f484e99`. The updated Rust verifier also checked all
eleven archives against that clean checkout. Each asset report matched
the original.

The [browser replay](https://github.com/stokaro/hiewbie/issues/1133)
and [archive checks](https://github.com/stokaro/hiewbie/issues/1134)
also followed the December 20 sample. The newer verifier reproduced the
eleven asset reports above and the
[previous candidate](https://github.com/stokaro/hiewbie/actions/runs/50644035550)
at `fff50707`. For each browser archive it rejected 12 changes to copies
of the evidence, including reuse of the minimum report for both browsers,
a missing offline check and a failed editor run under a passing summary.
The [browser contract](../../build/browser-replay.json) lists the required
site files, notices and checks. The new sample includes the verification changes.

## What the status counts cover

The [decision register](../ux-deviations.md) identifies intentional
differences from 8.63. For example, [ARM-06](../ux-deviations.md#arm-06)
retains ARMv7 as the default. The additional profiles requested in
[#946](https://github.com/stokaro/hiewbie/issues/946) have their own scope.
The [later HIEW inventory](../post-8.63-inventory.md) belongs to
[#183](https://github.com/stokaro/hiewbie/issues/183).

The [pending edit store](../adr/0017-pending-edit-spill.md) now supports
Undo and Redo across the memory limit, configurable budgets and structural
edits on disk. Two additional decisions cover [damaged records](../ux-deviations.md#spill-01)
and [crashes before F9](../ux-deviations.md#spill-02).
The [wide Hex setting](../ux-deviations.md#wide-01) and the separate
[Help control](../ux-deviations.md#wide-02) also have owner approval.
These changes keep the existing requirement IDs and reference baseline.

### Tests linked to UX decisions

The [decision register](../ux-deviations.md) names 182 distinct Rust
tests in inline code. Each short name matched one test in the macOS ARM64
workspace test list and one passing result in the [replay](requirement-replay.md),
including the separate runs for ignored tests. The count excludes script
functions, fixtures and settings. A single test can cover several decisions.

For the December 21 decisions, [H07-04](../ux-deviations.md#h07-04) and
[H07-05](../ux-deviations.md#h07-05) follow HIEW after a change of block or
an interrupted scan. The other twelve decisions retain the approved differences
for [forward Block repeat](../ux-deviations.md#h07-03),
[the selected byte](../ux-deviations.md#h07-06) and
[repeat after switching XLT](../ux-deviations.md#h07-07),
[four display and input cases](#display-tables-and-translation-during-editing),
[backward instruction searches](../ux-deviations.md#h19-01), both wide
Hex controls and both pending edit options. The [layout tests](../../crates/hiewbie/src/terminal/wide_layout_tests.rs)
check the selected physical byte when changing the width. The
[recovery tests](../../crates/hiewbie/src/terminal/pending_tests.rs)
exercise the prompt and the journal setting.

## Original stories and their two added children

| Story | Landed change or acceptance | Requirements and scenarios |
| --- | --- | --- |
| [#24](https://github.com/stokaro/hiewbie/issues/24) Versioned 8.63 observations | [Acceptance](https://github.com/stokaro/hiewbie/issues/24#issuecomment-7605375819) · [`61a23724`](https://github.com/stokaro/hiewbie/commit/61a23724fab37521a9e6e98d75b3024ddbcca1cf) | `UI-002`, `UI-008`, `UI-011`, `KEY-005`, `KEY-006`, `TEST-001`, `TEST-011` |
| [#25](https://github.com/stokaro/hiewbie/issues/25) Contextual bindings and Help | [#174](https://github.com/stokaro/hiewbie/pull/174) · [`ff04d23b`](https://github.com/stokaro/hiewbie/commit/ff04d23b46f916ef16a1bce0d4a67cac45681015) | `UI-001`, `UI-002`, `UI-005`, `UI-006`, `UI-007`, `UI-010`, `UI-012`, `KEY-001`, `KEY-002`, `KEY-006`, `KEY-007`, `TERM-008`, `UX-FRM-02`, `UX-FRM-05`, `UX-FRM-06`, `UX-NAV-01`, `UX-SRCH-01`, `H01`, `H04`, `H10` |
| [#26](https://github.com/stokaro/hiewbie/issues/26) Runtime baselines and capability manifest | [#105](https://github.com/stokaro/hiewbie/pull/105) · [`3f240e49`](https://github.com/stokaro/hiewbie/commit/3f240e497ec4b8b49a7d958287b6c3dcd21d4c2a) | `ISA-009`, `TERM-001`, `DEV-006`, `TEST-006` |
| [#27](https://github.com/stokaro/hiewbie/issues/27) Text assembler selection | [#100](https://github.com/stokaro/hiewbie/pull/100) · [`39d7ea34`](https://github.com/stokaro/hiewbie/commit/39d7ea34a8bc2f6e345a6d1d06b5afdd6a941776) | `ISA-001`, `ISA-002`, `ISA-004`, `ASM-001`, `ASM-002`, `ASM-007` |
| [#28](https://github.com/stokaro/hiewbie/issues/28) Fuzz campaigns | [#105](https://github.com/stokaro/hiewbie/pull/105) · [`3f240e49`](https://github.com/stokaro/hiewbie/commit/3f240e497ec4b8b49a7d958287b6c3dcd21d4c2a) | `EDIT-008`, `ADDR-002`, `ADDR-005`, `IO-002`, `ISA-010`, `ISA-011`, `FMT-012`, `FMT-015`, `TEST-010`, `TEST-012`, `UX-FMT-04` |
| [#29](https://github.com/stokaro/hiewbie/issues/29) Code and executable windows | [#209](https://github.com/stokaro/hiewbie/pull/209) · [`fe41b6e4`](https://github.com/stokaro/hiewbie/commit/fe41b6e4b278f6060cb8f435a4e0d3756e7b5c3c) | `UI-003`, `UI-008`, `UI-011`, `UX-FRM-01`, `UX-FRM-03`, `UX-FRM-09`, `UX-FMT-01`, `UX-FMT-02`, `UX-CODE-01`, `H01`, `H18`, `H21`, `H25` |
| [#30](https://github.com/stokaro/hiewbie/issues/30) Hex and Text viewports | [#177](https://github.com/stokaro/hiewbie/pull/177) · [`ddc7a94d`](https://github.com/stokaro/hiewbie/commit/ddc7a94d290582df2ac5c9743e2bb63746b8b8e5) | `UI-003`, `UI-004`, `UI-008`, `KEY-005`, `EDIT-005`, `UX-FRM-01`, `UX-FRM-03`, `UX-FRM-09`, `UX-NAV-01`, `UX-TEXT-01`, `UX-EDIT-01`, `UX-EDIT-02`, `UX-EDIT-03`, `UX-EDIT-06`, `H01`, `H02`, `H03`, `H04`, `H05`, `H25` |
| [#31](https://github.com/stokaro/hiewbie/issues/31) Text encodings and translation tables | [#177](https://github.com/stokaro/hiewbie/pull/177) · [`ddc7a94d`](https://github.com/stokaro/hiewbie/commit/ddc7a94d290582df2ac5c9743e2bb63746b8b8e5) | `UI-008`, `EDIT-022`, `SEARCH-001`, `TERM-010`, `UX-FRM-04`, `UX-SRCH-02`, `UX-TEXT-01`, `UX-TEXT-02`, `H06`, `H10`, `H25` |
| [#32](https://github.com/stokaro/hiewbie/issues/32) Goto and return history | [#177](https://github.com/stokaro/hiewbie/pull/177) · [`ddc7a94d`](https://github.com/stokaro/hiewbie/commit/ddc7a94d290582df2ac5c9743e2bb63746b8b8e5) | `UI-004`, `KEY-003`, `KEY-004`, `ADDR-003`, `UX-NAV-01`, `UX-NAV-02`, `UX-NAV-03`, `UX-NAV-04`, `UX-NAV-06`, `UX-CODE-01`, `H07`, `H11`, `H16`, `H17`, `H18` |
| [#33](https://github.com/stokaro/hiewbie/issues/33) Files and multi-file sessions | [#177](https://github.com/stokaro/hiewbie/pull/177) · [`ddc7a94d`](https://github.com/stokaro/hiewbie/commit/ddc7a94d290582df2ac5c9743e2bb63746b8b8e5) | `UI-004`, `UI-005`, `UI-008`, `KEY-004`, `KEY-006`, `UX-NAV-05`, `UX-OPS-01`, `H04`, `H05`, `H15`, `H24` |
| [#34](https://github.com/stokaro/hiewbie/issues/34) Settings and accessible colors | [#251](https://github.com/stokaro/hiewbie/pull/251) · [`cc8fae80`](https://github.com/stokaro/hiewbie/commit/cc8fae80165da9d34919715513e705fe69e42574) | `UI-009`, `UI-011`, `UI-014`, `UX-FRM-04`, `UX-OPS-01`, `UX-OPS-02`, `H01`, `H05`, `H15`, `H24` |
| [#35](https://github.com/stokaro/hiewbie/issues/35) Alt+P screen export | [#174](https://github.com/stokaro/hiewbie/pull/174) · [`ff04d23b`](https://github.com/stokaro/hiewbie/commit/ff04d23b46f916ef16a1bce0d4a67cac45681015) | `UI-002`, `UI-005`, `UI-010`, `UI-011`, `KEY-001`, `KEY-002`, `UX-OPS-01`, `UX-OPS-04`, `H24` |
| [#36](https://github.com/stokaro/hiewbie/issues/36) Modal fields, history and paste | [#174](https://github.com/stokaro/hiewbie/pull/174) · [`ff04d23b`](https://github.com/stokaro/hiewbie/commit/ff04d23b46f916ef16a1bce0d4a67cac45681015) | `UI-005`, `UI-010`, `UI-012`, `KEY-006`, `KEY-007`, `TERM-009`, `TERM-010`, `UX-FRM-06`, `UX-SRCH-01`, `UX-OPS-04`, `H10` |
| [#37](https://github.com/stokaro/hiewbie/issues/37) Enhanced keys and diagnostics | [#174](https://github.com/stokaro/hiewbie/pull/174) · [`ff04d23b`](https://github.com/stokaro/hiewbie/commit/ff04d23b46f916ef16a1bce0d4a67cac45681015) | `UI-010`, `UI-012`, `TERM-005`, `TERM-006`, `TERM-007`, `TERM-008`, `TERM-009`, `TERM-013`, `UX-FRM-05`, `UX-FRM-06` |
| [#38](https://github.com/stokaro/hiewbie/issues/38) Terminal restoration | [#174](https://github.com/stokaro/hiewbie/pull/174) · [`ff04d23b`](https://github.com/stokaro/hiewbie/commit/ff04d23b46f916ef16a1bce0d4a67cac45681015) | `UI-015`, `TERM-011`, `TERM-012`, `TEST-011`, `UX-FRM-03`, `UX-FRM-07`, `H25` |
| [#39](https://github.com/stokaro/hiewbie/issues/39) ConPTY on both Windows architectures | [#285](https://github.com/stokaro/hiewbie/pull/285) · [`4859175c`](https://github.com/stokaro/hiewbie/commit/4859175c417b37f813d46b6ec5c49c9e974ffd46) | `TERM-001`, `TERM-003`, `TERM-006`, `TERM-010`, `TERM-011`, `TERM-012`, `TEST-001`, `TEST-002`, `TEST-003`, `TEST-006`, `TEST-011`, `UX-FRM-08`, `UX-OPS-04` |
| [#40](https://github.com/stokaro/hiewbie/issues/40) macOS terminals, SSH and tmux | [#487](https://github.com/stokaro/hiewbie/pull/487) · [`a60015f3`](https://github.com/stokaro/hiewbie/commit/a60015f326b746dbc319f30bda83712557f57438) | `TERM-001`, `TERM-002`, `TERM-004`, `TERM-006`, `TERM-007`, `TERM-008`, `TERM-010`, `TERM-011`, `TERM-012`, `TEST-001`, `TEST-006`, `TEST-011`, `UX-FRM-08`, `H25` |
| [#41](https://github.com/stokaro/hiewbie/issues/41) Insert, delete and truncate | [#170](https://github.com/stokaro/hiewbie/pull/170) · [`eeab5a1f`](https://github.com/stokaro/hiewbie/commit/eeab5a1fea0b25ade3fd9172db5f92612e0decc2) | `EDIT-001`, `EDIT-002`, `EDIT-003`, `EDIT-004`, `EDIT-005`, `EDIT-006`, `EDIT-008`, `EDIT-009`, `EDIT-010`, `EDIT-011`, `EDIT-013`, `EDIT-021`, `TEST-009`, `UX-TEXT-02`, `UX-EDIT-05`, `UX-BLK-01`, `UX-BLK-02`, `UX-OPS-03`, `H05`, `H12`, `H14`, `H25` |
| [#42](https://github.com/stokaro/hiewbie/issues/42) Overlapping copy and move | [#152](https://github.com/stokaro/hiewbie/pull/152) · [`a2f937a2`](https://github.com/stokaro/hiewbie/commit/a2f937a23d9651b0fa30c7d64e0bb65dc189e12e) | `EDIT-006`, `EDIT-007`, `EDIT-008`, `EDIT-009`, `EDIT-011`, `TEST-009`, `UX-BLK-01`, `UX-BLK-02`, `H12`, `H14` |
| [#43](https://github.com/stokaro/hiewbie/issues/43) Pattern fill and block transfers | [#265](https://github.com/stokaro/hiewbie/pull/265) · [`01ae370d`](https://github.com/stokaro/hiewbie/commit/01ae370d47bdc0234c27e5ef70acfcd2bb4c5970) | `EDIT-006`, `EDIT-008`, `EDIT-009`, `EDIT-015`, `TEST-009`, `UX-BLK-03`, `UX-BLK-04`, `H13`, `H14` |
| [#44](https://github.com/stokaro/hiewbie/issues/44) Native save conflicts, links and metadata | [#170](https://github.com/stokaro/hiewbie/pull/170) · [`eeab5a1f`](https://github.com/stokaro/hiewbie/commit/eeab5a1fea0b25ade3fd9172db5f92612e0decc2) | `EDIT-009`, `EDIT-012`, `EDIT-015`, `EDIT-016`, `EDIT-018`, `EDIT-019`, `IO-004`, `TEST-013`, `UX-EDIT-03`, `UX-EDIT-06`, `UX-EDIT-07`, `H02`, `H05` |
| [#45](https://github.com/stokaro/hiewbie/issues/45) Recovery | [#170](https://github.com/stokaro/hiewbie/pull/170) · [`eeab5a1f`](https://github.com/stokaro/hiewbie/commit/eeab5a1fea0b25ade3fd9172db5f92612e0decc2) | `EDIT-017`, `TEST-013`, `UX-EDIT-03`, `UX-EDIT-07`, `H05` |
| [#46](https://github.com/stokaro/hiewbie/issues/46) Progress and cancellation | [#170](https://github.com/stokaro/hiewbie/pull/170) · [`eeab5a1f`](https://github.com/stokaro/hiewbie/commit/eeab5a1fea0b25ade3fd9172db5f92612e0decc2) | `IO-002`, `IO-006`, `TEST-008`, `UX-SRCH-05`, `UX-EDIT-07`, `UX-BLK-04`, `UX-OPS-03`, `H08`, `H14`, `H25` |
| [#47](https://github.com/stokaro/hiewbie/issues/47) Large-file budgets | [#349](https://github.com/stokaro/hiewbie/pull/349) · [`f94861ae`](https://github.com/stokaro/hiewbie/commit/f94861ae93c1801d2454839086ff85a59ff59996) | `UI-013`, `UI-014`, `IO-001`, `IO-002`, `IO-003`, `IO-005`, `IO-007`, `TEST-007`, `TEST-008`, `UX-SRCH-05`, `UX-OPS-03`, `H25` |
| [#48](https://github.com/stokaro/hiewbie/issues/48) Patch review and export | [`28dc4bdb`](https://github.com/stokaro/hiewbie/commit/28dc4bdbec9062d02840bdfd5fe67d6e8a5a6eb1) | `EDIT-012`, `EDIT-020`, `UX-EDIT-03`, `UX-BLK-03`, `H03`, `H13` |
| [#49](https://github.com/stokaro/hiewbie/issues/49) Bit and integer editors | [#264](https://github.com/stokaro/hiewbie/pull/264) · [`2cd10d51`](https://github.com/stokaro/hiewbie/commit/2cd10d513d2fbec35a9d57549a2d04d648f75b53) | `UI-005`, `UI-008`, `KEY-005`, `KEY-006`, `EDIT-005`, `EDIT-008`, `EDIT-009`, `EDIT-011`, `EDIT-015`, `UX-FRM-09`, `UX-EDIT-01`, `UX-EDIT-02`, `UX-EDIT-03`, `H03`, `H04`, `H05`, `H10` |
| [#50](https://github.com/stokaro/hiewbie/issues/50) Wildcard, encoded and repeat search | [#177](https://github.com/stokaro/hiewbie/pull/177) · [`ddc7a94d`](https://github.com/stokaro/hiewbie/commit/ddc7a94d290582df2ac5c9743e2bb63746b8b8e5) | `IO-005`, `SEARCH-001`, `SEARCH-002`, `TEST-008`, `UX-SRCH-01`, `UX-SRCH-02`, `UX-SRCH-03`, `UX-SRCH-04`, `UX-SRCH-05`, `H06`, `H07`, `H08`, `H09`, `H10`, `H25` |
| [#51](https://github.com/stokaro/hiewbie/issues/51) Strings browser | [#247](https://github.com/stokaro/hiewbie/pull/247) · [`9a51d8c1`](https://github.com/stokaro/hiewbie/commit/9a51d8c109372ffec801aa9e760ed7da0c78fefc) | `IO-002`, `IO-006`, `SEARCH-003`, `UX-SRCH-05`, `H22`, `UX-SRCH-06` |
| [#52](https://github.com/stokaro/hiewbie/issues/52) Multi-file search | [#301](https://github.com/stokaro/hiewbie/pull/301) · [`ebdc1639`](https://github.com/stokaro/hiewbie/commit/ebdc1639eb0cc3b19e3706f4d2246a81f29fdf3c) | `IO-002`, `IO-006`, `SEARCH-004`, `UX-NAV-05`, `UX-SRCH-04`, `UX-SRCH-05`, `H08`, `H15` |
| [#53](https://github.com/stokaro/hiewbie/issues/53) Multi-file replacement | [#303](https://github.com/stokaro/hiewbie/pull/303) · [`16bf31f8`](https://github.com/stokaro/hiewbie/commit/16bf31f859ed05369e501ac74763629f1d6e6aa9) | `EDIT-009`, `EDIT-015`, `EDIT-016`, `EDIT-017`, `SEARCH-004`, `UX-SRCH-04`, `UX-EDIT-07`, `H08` |
| [#54](https://github.com/stokaro/hiewbie/issues/54) Annotations, color and bookmarks | [#286](https://github.com/stokaro/hiewbie/pull/286) · [`e6471813`](https://github.com/stokaro/hiewbie/commit/e64718136857802b3330bcfe5a49642e6da665b2) | `KEY-004`, `ADDR-003`, `META-001`, `META-002`, `UX-NAV-03`, `UX-ADV-01`, `H11`, `H22` |
| [#55](https://github.com/stokaro/hiewbie/issues/55) Names and MAP exchange | [Acceptance](https://github.com/stokaro/hiewbie/issues/55#issuecomment-7490213905) · [#343](https://github.com/stokaro/hiewbie/pull/343) · [`fc6f286a`](https://github.com/stokaro/hiewbie/commit/fc6f286aa46a3c3223bbd161353f95aad4e711cb) | `META-003`, `UX-ADV-01`, `H22` |
| [#56](https://github.com/stokaro/hiewbie/issues/56) Calculator | [#101](https://github.com/stokaro/hiewbie/pull/101) · [`e2979bd3`](https://github.com/stokaro/hiewbie/commit/e2979bd359368779fc50a85fb27300b4d908130e) | `CALC-001`, `CALC-002`, `UX-ADV-02`, `H23` |
| [#57](https://github.com/stokaro/hiewbie/issues/57) Bounded transforms | [#248](https://github.com/stokaro/hiewbie/pull/248) · [`6940276e`](https://github.com/stokaro/hiewbie/commit/6940276eb3d1333503b57a17cba5ed8171cc0f1f) | `CRYPT-001`, `CRYPT-002`, `CRYPT-003`, `UX-BLK-04`, `H14` |
| [#58](https://github.com/stokaro/hiewbie/issues/58) Semantic macros | [#268](https://github.com/stokaro/hiewbie/pull/268) · [`efc9cb43`](https://github.com/stokaro/hiewbie/commit/efc9cb433525e9dfee67944662ef0180e3abe30b) | `KEY-002`, `KEY-008`, `MACRO-001`, `MACRO-002`, `UX-ADV-03`, `UX-OPS-01`, `H24` |
| [#59](https://github.com/stokaro/hiewbie/issues/59) Image structures and overlays | [#208](https://github.com/stokaro/hiewbie/pull/208) · [`6682c8ce`](https://github.com/stokaro/hiewbie/commit/6682c8ce960d552b334f3677ae690b6b87cab218) | `ADDR-001`, `ADDR-002`, `ADDR-003`, `ADDR-004`, `ADDR-005`, `ADDR-006`, `ADDR-007`, `ADDR-008`, `FMT-003`, `FMT-004`, `FMT-005`, `FMT-006`, `FMT-012`, `FMT-013`, `FMT-014`, `FMT-015`, `FMT-016`, `FMT-018`, `UX-FMT-01`, `UX-FMT-02`, `UX-FMT-04`, `H21` |
| [#60](https://github.com/stokaro/hiewbie/issues/60) PE imports and COFF symbols | [#163](https://github.com/stokaro/hiewbie/pull/163) · [`c381001f`](https://github.com/stokaro/hiewbie/commit/c381001fe1c2aa2816e03a1d79b8e2d6e74ec3de) | `ISA-013`, `FMT-003`, `FMT-013`, `FMT-015`, `UX-FMT-01`, `UX-FMT-04`, `H21` |
| [#61](https://github.com/stokaro/hiewbie/issues/61) PE resources, relocations and directories | [#165](https://github.com/stokaro/hiewbie/pull/165) · [`4b25448d`](https://github.com/stokaro/hiewbie/commit/4b25448d0dbfc7f1320373e7b8439bee54e5310a) | `FMT-003`, `FMT-013`, `FMT-014`, `FMT-015`, `FMT-016`, `FMT-017`, `UX-FMT-01`, `UX-FMT-04`, `H21` |
| [#62](https://github.com/stokaro/hiewbie/issues/62) ELF sections and relocations | [#150](https://github.com/stokaro/hiewbie/pull/150) · [`dc4f8ca2`](https://github.com/stokaro/hiewbie/commit/dc4f8ca2c40015b3506f3563620e108a3a3b3a2e) | `ADDR-001`, `ADDR-002`, `ADDR-004`, `ADDR-005`, `FMT-004`, `FMT-013`, `FMT-014`, `FMT-015`, `UX-FMT-02`, `UX-FMT-04`, `H21` |
| [#63](https://github.com/stokaro/hiewbie/issues/63) ELF dynamics and versions | [#160](https://github.com/stokaro/hiewbie/pull/160) · [`22391692`](https://github.com/stokaro/hiewbie/commit/223916924ce36e36e35110104f61e3ccd551b78e) | `ISA-013`, `FMT-004`, `FMT-013`, `FMT-015`, `UX-FMT-02`, `UX-FMT-04`, `H21` |
| [#64](https://github.com/stokaro/hiewbie/issues/64) Mach-O dyld metadata | [#162](https://github.com/stokaro/hiewbie/pull/162) · [`18bbc190`](https://github.com/stokaro/hiewbie/commit/18bbc1905107a88278c076e133c71a5e308cc5eb) | `ISA-013`, `FMT-005`, `FMT-006`, `FMT-013`, `FMT-015`, `UX-FMT-02`, `UX-FMT-04`, `H21` |
| [#65](https://github.com/stokaro/hiewbie/issues/65) Mach-O commands and relocations | [#110](https://github.com/stokaro/hiewbie/pull/110) · [`72ae38e1`](https://github.com/stokaro/hiewbie/commit/72ae38e12d89396be3969b7876e715f46e371cb7) | `ADDR-005`, `ADDR-006`, `FMT-005`, `FMT-006`, `FMT-013`, `FMT-014`, `FMT-015`, `UX-FMT-02`, `UX-FMT-04`, `H21` |
| [#66](https://github.com/stokaro/hiewbie/issues/66) DOS MZ and COM | [#201](https://github.com/stokaro/hiewbie/pull/201) · [`8cc6fbef`](https://github.com/stokaro/hiewbie/commit/8cc6fbef5165646b901df96df103b19edfdbfdd7) | `ADDR-001`, `ADDR-004`, `ISA-001`, `ISA-012`, `FMT-001`, `FMT-002`, `FMT-011`, `FMT-013`, `FMT-014`, `FMT-015`, `UX-FMT-03`, `UX-FMT-04`, `H21` |
| [#67](https://github.com/stokaro/hiewbie/issues/67) NE | [#201](https://github.com/stokaro/hiewbie/pull/201) · [`8cc6fbef`](https://github.com/stokaro/hiewbie/commit/8cc6fbef5165646b901df96df103b19edfdbfdd7) | `ISA-012`, `FMT-007`, `FMT-011`, `FMT-013`, `FMT-014`, `FMT-015`, `UX-FMT-03`, `UX-FMT-04`, `H21` |
| [#68](https://github.com/stokaro/hiewbie/issues/68) LE and LX | [#201](https://github.com/stokaro/hiewbie/pull/201) · [`8cc6fbef`](https://github.com/stokaro/hiewbie/commit/8cc6fbef5165646b901df96df103b19edfdbfdd7) | `ADDR-001`, `ADDR-004`, `FMT-007`, `FMT-011`, `FMT-013`, `FMT-014`, `FMT-015`, `UX-FMT-03`, `UX-FMT-04`, `H21` |
| [#69](https://github.com/stokaro/hiewbie/issues/69) TE and TE64 | [#110](https://github.com/stokaro/hiewbie/pull/110) · [`72ae38e1`](https://github.com/stokaro/hiewbie/commit/72ae38e12d89396be3969b7876e715f46e371cb7) | `ADDR-001`, `ADDR-004`, `FMT-008`, `FMT-011`, `FMT-013`, `FMT-014`, `FMT-015`, `UX-FMT-03`, `UX-FMT-04`, `H21` |
| [#70](https://github.com/stokaro/hiewbie/issues/70) NetWare | [#201](https://github.com/stokaro/hiewbie/pull/201) · [`8cc6fbef`](https://github.com/stokaro/hiewbie/commit/8cc6fbef5165646b901df96df103b19edfdbfdd7) | `FMT-009`, `FMT-011`, `FMT-013`, `FMT-014`, `FMT-015`, `UX-FMT-03`, `UX-FMT-04`, `H21` |
| [#71](https://github.com/stokaro/hiewbie/issues/71) x86 Decode | [#208](https://github.com/stokaro/hiewbie/pull/208) · [`6682c8ce`](https://github.com/stokaro/hiewbie/commit/6682c8ce960d552b334f3677ae690b6b87cab218) | `ISA-001`, `ISA-002`, `ISA-009`, `ISA-010`, `ISA-011`, `ISA-014`, `ISA-015` |
| [#72](https://github.com/stokaro/hiewbie/issues/72) ARMv6, ARM and Thumb | [#208](https://github.com/stokaro/hiewbie/pull/208) · [`6682c8ce`](https://github.com/stokaro/hiewbie/commit/6682c8ce960d552b334f3677ae690b6b87cab218) | `ISA-003`, `ISA-009`, `ISA-010`, `ISA-011`, `ISA-012`, `ISA-014`, `ISA-015` |
| [#73](https://github.com/stokaro/hiewbie/issues/73) AArch64 Decode | [#208](https://github.com/stokaro/hiewbie/pull/208) · [`6682c8ce`](https://github.com/stokaro/hiewbie/commit/6682c8ce960d552b334f3677ae690b6b87cab218) | `ISA-004`, `ISA-009`, `ISA-010`, `ISA-011`, `ISA-012`, `ISA-014`, `ISA-015` |
| [#74](https://github.com/stokaro/hiewbie/issues/74) Branch targets | [#208](https://github.com/stokaro/hiewbie/pull/208) · [`6682c8ce`](https://github.com/stokaro/hiewbie/commit/6682c8ce960d552b334f3677ae690b6b87cab218) | `ADDR-001`, `ADDR-004`, `ADDR-005`, `ISA-012`, `ISA-013`, `ISA-014`, `UX-NAV-04`, `UX-CODE-01`, `H18` |
| [#75](https://github.com/stokaro/hiewbie/issues/75) Cross-references | [#208](https://github.com/stokaro/hiewbie/pull/208) · [`6682c8ce`](https://github.com/stokaro/hiewbie/commit/6682c8ce960d552b334f3677ae690b6b87cab218) | `KEY-002`, `ADDR-003`, `IO-002`, `IO-006`, `ISA-013`, `ISA-014`, `UX-NAV-04`, `UX-CODE-01`, `H18` |
| [#76](https://github.com/stokaro/hiewbie/issues/76) x86 text assembly | [#209](https://github.com/stokaro/hiewbie/pull/209) · [`fe41b6e4`](https://github.com/stokaro/hiewbie/commit/fe41b6e4b278f6060cb8f435a4e0d3756e7b5c3c) | `ISA-001`, `ISA-002`, `ASM-001`, `ASM-002`, `ASM-006`, `ASM-007`, `ASM-008`, `TEST-005`, `UX-EDIT-04`, `H20` |
| [#77](https://github.com/stokaro/hiewbie/issues/77) AArch64 text assembly | [#209](https://github.com/stokaro/hiewbie/pull/209) · [`fe41b6e4`](https://github.com/stokaro/hiewbie/commit/fe41b6e4b278f6060cb8f435a4e0d3756e7b5c3c) | `ISA-004`, `ASM-001`, `ASM-002`, `ASM-006`, `ASM-007`, `ASM-008`, `TEST-005`, `UX-EDIT-04`, `H20` |
| [#78](https://github.com/stokaro/hiewbie/issues/78) Instruction patch preview and history | [#209](https://github.com/stokaro/hiewbie/pull/209) · [`fe41b6e4`](https://github.com/stokaro/hiewbie/commit/fe41b6e4b278f6060cb8f435a4e0d3756e7b5c3c) | `KEY-005`, `KEY-006`, `EDIT-005`, `EDIT-008`, `EDIT-009`, `EDIT-011`, `ASM-001`, `ASM-002`, `ASM-003`, `ASM-004`, `ASM-005`, `ASM-006`, `ASM-008`, `TEST-004`, `TEST-005`, `UX-EDIT-04`, `H20` |
| [#79](https://github.com/stokaro/hiewbie/issues/79) Instruction search | [#209](https://github.com/stokaro/hiewbie/pull/209) · [`fe41b6e4`](https://github.com/stokaro/hiewbie/commit/fe41b6e4b278f6060cb8f435a4e0d3756e7b5c3c) | `IO-002`, `IO-005`, `IO-006`, `ISA-009`, `ISA-013`, `SEARCH-001`, `SEARCH-002`, `UX-SRCH-01`, `UX-SRCH-04`, `UX-SRCH-05`, `UX-CODE-02`, `H19` |
| [#80](https://github.com/stokaro/hiewbie/issues/80) PE checksum repair | [#170](https://github.com/stokaro/hiewbie/pull/170) · [`eeab5a1f`](https://github.com/stokaro/hiewbie/commit/eeab5a1fea0b25ade3fd9172db5f92612e0decc2) | `EDIT-008`, `EDIT-009`, `EDIT-013`, `EDIT-014`, `EDIT-021`, `FMT-016`, `FMT-017` |
| [#81](https://github.com/stokaro/hiewbie/issues/81) ISA and format evaluation | [#105](https://github.com/stokaro/hiewbie/pull/105) · [`3f240e49`](https://github.com/stokaro/hiewbie/commit/3f240e497ec4b8b49a7d958287b6c3dcd21d4c2a) | `ISA-003`, `ISA-005`, `ISA-006`, `ISA-007`, `ISA-008`, `FMT-010`, `EXT-001` |
| [#82](https://github.com/stokaro/hiewbie/issues/82) Wasm plugin API | [#494](https://github.com/stokaro/hiewbie/pull/494) · [`58d22b0d`](https://github.com/stokaro/hiewbie/commit/58d22b0dffc9925fc0ab6f1aa95d770c8d0509ad) | `KEY-002`, `EDIT-008`, `EDIT-009`, `EDIT-015`, `EXT-001`, `EXT-002`, `EXT-003`, `EXT-006`, `EXT-008`, `UX-ADV-04` |
| [#83](https://github.com/stokaro/hiewbie/issues/83) F11 extensions | [Acceptance](https://github.com/stokaro/hiewbie/issues/83#issuecomment-7631935651) · [Criteria](extension-ui-acceptance.md) | `UI-005`, `UI-010`, `UI-012`, `KEY-002`, `EXT-001`, `EXT-003`, `EXT-004`, `EXT-008`, `UX-ADV-04` |
| [#84](https://github.com/stokaro/hiewbie/issues/84) Windows HEM evaluation | [#153](https://github.com/stokaro/hiewbie/pull/153) · [`f3852f02`](https://github.com/stokaro/hiewbie/commit/f3852f02f7abee12708803771a8b18ffe79c3a5b) | `EXT-005`, `EXT-006`, `EXT-007`, `EXT-008`, `UX-ADV-04` |
| [#85](https://github.com/stokaro/hiewbie/issues/85) Device persistence | [#358](https://github.com/stokaro/hiewbie/pull/358) · [`7901c936`](https://github.com/stokaro/hiewbie/commit/7901c9366269f52637f9bfa27dc5d8160222f1b5) | `EDIT-009`, `EDIT-015`, `EDIT-017`, `DEV-001`, `DEV-002`, `DEV-003`, `DEV-004`, `DEV-005`, `DEV-006`, `UX-ADV-04` |
| [#86](https://github.com/stokaro/hiewbie/issues/86) Linux block devices | [#358](https://github.com/stokaro/hiewbie/pull/358) · [`7901c936`](https://github.com/stokaro/hiewbie/commit/7901c9366269f52637f9bfa27dc5d8160222f1b5) | `DEV-001`, `DEV-002`, `DEV-003`, `DEV-004`, `DEV-005`, `DEV-006`, `UX-ADV-04` |
| [#87](https://github.com/stokaro/hiewbie/issues/87) macOS disks | [#358](https://github.com/stokaro/hiewbie/pull/358) · [`7901c936`](https://github.com/stokaro/hiewbie/commit/7901c9366269f52637f9bfa27dc5d8160222f1b5) | `DEV-001`, `DEV-002`, `DEV-003`, `DEV-004`, `DEV-005`, `DEV-006`, `UX-ADV-04` |
| [#88](https://github.com/stokaro/hiewbie/issues/88) Windows disks and volumes | [#358](https://github.com/stokaro/hiewbie/pull/358) · [`7901c936`](https://github.com/stokaro/hiewbie/commit/7901c9366269f52637f9bfa27dc5d8160222f1b5) | `DEV-001`, `DEV-002`, `DEV-003`, `DEV-004`, `DEV-005`, `DEV-006`, `UX-ADV-04` |
| [#90](https://github.com/stokaro/hiewbie/issues/90) FreeBSD providers | [#358](https://github.com/stokaro/hiewbie/pull/358) · [`7901c936`](https://github.com/stokaro/hiewbie/commit/7901c9366269f52637f9bfa27dc5d8160222f1b5) | `DEV-001`, `DEV-002`, `DEV-003`, `DEV-004`, `DEV-005`, `DEV-006`, `UX-ADV-04` |
| [#91](https://github.com/stokaro/hiewbie/issues/91) FreeBSD ARM64 | [#158](https://github.com/stokaro/hiewbie/pull/158) · [`23f5ba5b`](https://github.com/stokaro/hiewbie/commit/23f5ba5bd5dd9a83122deccc2494e54df96253f6) | `TERM-001`, `TEST-006`, `TEST-014` |
| [#92](https://github.com/stokaro/hiewbie/issues/92) Linux RISC-V | [#156](https://github.com/stokaro/hiewbie/pull/156) · [`9dec8cf7`](https://github.com/stokaro/hiewbie/commit/9dec8cf740c313187eda6c416f2af827e9059c10) | `TERM-001`, `TEST-006`, `TEST-014` |
| [#93](https://github.com/stokaro/hiewbie/issues/93) FreeBSD x64 | [#158](https://github.com/stokaro/hiewbie/pull/158) · [`23f5ba5b`](https://github.com/stokaro/hiewbie/commit/23f5ba5bd5dd9a83122deccc2494e54df96253f6) | `TERM-001`, `TEST-006`, `TEST-014` |
| [#94](https://github.com/stokaro/hiewbie/issues/94) Native and universal archives | [#398](https://github.com/stokaro/hiewbie/pull/398) · [`91a53153`](https://github.com/stokaro/hiewbie/commit/91a5315392289f066d6237a4889dcb1ea61ffdec) | `TEST-014`, `UX-OPS-05` |
| [#95](https://github.com/stokaro/hiewbie/issues/95) Browser storage | [#299](https://github.com/stokaro/hiewbie/pull/299) · [`b44c0f57`](https://github.com/stokaro/hiewbie/commit/b44c0f5718cb162271e56b1864492dd981070506) | `UI-014`, `EDIT-001`, `EDIT-002`, `EDIT-003`, `EDIT-005`, `EDIT-008`, `EDIT-009`, `EDIT-015`, `IO-001`, `IO-002`, `IO-003`, `IO-006`, `UX-OPS-04` |
| [#96](https://github.com/stokaro/hiewbie/issues/96) Browser terminal and ZIP | [Acceptance](https://github.com/stokaro/hiewbie/issues/96#issuecomment-7468146275) · [`0f30633e`](https://github.com/stokaro/hiewbie/commit/0f30633ea7064f1093d369e03d3bc3879007b17d) | `UI-001`, `UI-002`, `UI-005`, `UI-007`, `UI-010`, `UI-014`, `KEY-002`, `DEV-006`, `EXT-008`, `TEST-003`, `TEST-006`, `TEST-014`, `UX-OPS-04`, `UX-OPS-05` |
| [#97](https://github.com/stokaro/hiewbie/issues/97) Notices and provenance | [#396](https://github.com/stokaro/hiewbie/pull/396) · [`673191c1`](https://github.com/stokaro/hiewbie/commit/673191c1d39d9bfcf87ec5c8b2c366eb0deed638) | `FMT-018`, `TEST-014` |
| [#98](https://github.com/stokaro/hiewbie/issues/98) Release qualification | [Separate release gate](../build-and-release.md#10-delivery-phases-and-release-gates) | `TERM-001`, `TEST-001`, `TEST-002`, `TEST-003`, `TEST-004`, `TEST-005`, `TEST-006`, `TEST-007`, `TEST-008`, `TEST-009`, `TEST-010`, `TEST-011`, `TEST-012`, `TEST-013`, `TEST-014`, `UX-OPS-04`, `UX-OPS-05` |
| [#132](https://github.com/stokaro/hiewbie/issues/132) Mouse navigation and selection | [#269](https://github.com/stokaro/hiewbie/pull/269) · [`74bf440c`](https://github.com/stokaro/hiewbie/commit/74bf440cc828691643b0e41d3f1934e2cef28ed3) | `UI-007` |
| [#148](https://github.com/stokaro/hiewbie/issues/148) Compressed ELF sections | [#161](https://github.com/stokaro/hiewbie/pull/161) · [`159f76de`](https://github.com/stokaro/hiewbie/commit/159f76deee03b5a41d1e6a725680d2585a48daf6) | `FMT-004` |

[#81](https://github.com/stokaro/hiewbie/issues/81) and [#84](https://github.com/stokaro/hiewbie/issues/84) cover the finite evaluations in the epic. The
[capability ledger](../compatibility-status.md#isa) and the [extension ledger](../compatibility-status.md#ext)
describe actual decoder, assembler and module availability.

## The 25 follow-ups covering 57 requirements

| Story | Landed change or acceptance | Requirements and scenarios |
| --- | --- | --- |
| [#665](https://github.com/stokaro/hiewbie/issues/665) Contextual keys and terminal restoration | [#886](https://github.com/stokaro/hiewbie/pull/886) · [`44668754`](https://github.com/stokaro/hiewbie/commit/446687541a2965f6a8cc3302224a49f1f26112db) | `UI-002`, `UI-005`, `KEY-006`, `TEST-011` |
| [#666](https://github.com/stokaro/hiewbie/issues/666) Help, menus and command reachability | [#800](https://github.com/stokaro/hiewbie/pull/800) · [`ffa1a408`](https://github.com/stokaro/hiewbie/commit/ffa1a4089fe386ac3cd0f88ced322b4a6e283ca5) | `UI-010`, `UI-012`, `KEY-002` |
| [#667](https://github.com/stokaro/hiewbie/issues/667) Screen comparisons and caret appearance | [#898](https://github.com/stokaro/hiewbie/pull/898) · [`c25e03d1`](https://github.com/stokaro/hiewbie/commit/c25e03d1b32c6f9b459a16f79090a20facd2bd53) | `UI-008`, `UI-011` |
| [#668](https://github.com/stokaro/hiewbie/issues/668) Address display, bitness and dirty state | [#773](https://github.com/stokaro/hiewbie/pull/773) · [`c3b15f3c`](https://github.com/stokaro/hiewbie/commit/c3b15f3c88363aee0938e7f87e1eab18320ccc68) | `UI-003`, `ADDR-003` |
| [#669](https://github.com/stokaro/hiewbie/issues/669) Mode changes, bookmarks and return history | [#763](https://github.com/stokaro/hiewbie/pull/763) · [`5e3c8060`](https://github.com/stokaro/hiewbie/commit/5e3c806041e4d33327b8cfcd34e04c85b559926e) | `UI-004`, `KEY-004` |
| [#670](https://github.com/stokaro/hiewbie/issues/670) Edit keys, integer dialogs and boundaries | [#778](https://github.com/stokaro/hiewbie/pull/778) · [`04e5b0ea`](https://github.com/stokaro/hiewbie/commit/04e5b0eafe23a0e905ab58342901657948601f86) | `KEY-005` |
| [#671](https://github.com/stokaro/hiewbie/issues/671) Search, encoding and repeat | [#825](https://github.com/stokaro/hiewbie/pull/825) · [`ee028ec8`](https://github.com/stokaro/hiewbie/commit/ee028ec8e3dc6aa99957540ea92138b9a681c2ad) | `SEARCH-001`, `SEARCH-002` |
| [#672](https://github.com/stokaro/hiewbie/issues/672) Strings and Store | [#804](https://github.com/stokaro/hiewbie/pull/804) · [`55c5e03a`](https://github.com/stokaro/hiewbie/commit/55c5e03ac9b712497ee22253076596c5778e7fa9) | `SEARCH-003` |
| [#673](https://github.com/stokaro/hiewbie/issues/673) Annotations and Names/MAP interchange | [#791](https://github.com/stokaro/hiewbie/pull/791) · [`eeb80e01`](https://github.com/stokaro/hiewbie/commit/eeb80e01a596210949a9ec7a1e6b3fb411c541fb) | `META-001`, `META-003` |
| [#674](https://github.com/stokaro/hiewbie/issues/674) Text conversion and Unicode cell widths | [`ee028ec8`](https://github.com/stokaro/hiewbie/commit/ee028ec8e3dc6aa99957540ea92138b9a681c2ad) | `TERM-010` |
| [#675](https://github.com/stokaro/hiewbie/issues/675) Block operations and converted exports | [#792](https://github.com/stokaro/hiewbie/pull/792) · [`5bc6961f`](https://github.com/stokaro/hiewbie/commit/5bc6961f5c6664aa7f4ede8bb0294076f17b2187) | `EDIT-006`, `TEST-009` |
| [#676](https://github.com/stokaro/hiewbie/issues/676) Concurrent replacement during save | [#793](https://github.com/stokaro/hiewbie/pull/793) · [`16e573c5`](https://github.com/stokaro/hiewbie/commit/16e573c5d25c4a9c4e18ff0594b6db597d119b3a) | `EDIT-016` |
| [#677](https://github.com/stokaro/hiewbie/issues/677) Hidden file metadata | [#826](https://github.com/stokaro/hiewbie/pull/826) · [`5388947d`](https://github.com/stokaro/hiewbie/commit/5388947ddeb8da6577b681bbdebd41610d8b5ab7) | `EDIT-018` |
| [#678](https://github.com/stokaro/hiewbie/issues/678) Recovery and exact retry | [#882](https://github.com/stokaro/hiewbie/pull/882) · [`86e7634b`](https://github.com/stokaro/hiewbie/commit/86e7634b2af9da549c8f0265655a08f5b46ede28) | `EDIT-009`, `EDIT-017`, `TEST-013` |
| [#679](https://github.com/stokaro/hiewbie/issues/679) Large-file latency and resource limits | [#761](https://github.com/stokaro/hiewbie/pull/761) · [`9c164a62`](https://github.com/stokaro/hiewbie/commit/9c164a626b984726b267817e34247c78dd4729da) | `IO-002`, `IO-006` |
| [#680](https://github.com/stokaro/hiewbie/issues/680) ARMv6 and AArch64 | [#756](https://github.com/stokaro/hiewbie/pull/756) · [`2836959d`](https://github.com/stokaro/hiewbie/commit/2836959d48e3cf993f02f992df7710f646b10c92) | `ISA-003`, `ISA-004` |
| [#681](https://github.com/stokaro/hiewbie/issues/681) x86 modes, syntax and coverage | [#825](https://github.com/stokaro/hiewbie/pull/825) · [`ee028ec8`](https://github.com/stokaro/hiewbie/commit/ee028ec8e3dc6aa99957540ea92138b9a681c2ad) | `ISA-001`, `ISA-002`, `ASM-001`, `ASM-007` |
| [#682](https://github.com/stokaro/hiewbie/issues/682) Assembly review, padding and error handling | [#760](https://github.com/stokaro/hiewbie/pull/760) · [`7fbfd0aa`](https://github.com/stokaro/hiewbie/commit/7fbfd0aa40741bde4f7ca603df7f65cc23cae27f) | `ASM-002`, `ASM-003`, `ASM-005`, `ASM-006`, `ASM-008`, `TEST-005` |
| [#683](https://github.com/stokaro/hiewbie/issues/683) Follow and reference scope | [#757](https://github.com/stokaro/hiewbie/pull/757) · [`ae6ec14c`](https://github.com/stokaro/hiewbie/commit/ae6ec14cc0f6e42b39648990ad9254cdf634a6af) | `ISA-012`, `ISA-013` |
| [#684](https://github.com/stokaro/hiewbie/issues/684) PE32 and PE32+ | [#767](https://github.com/stokaro/hiewbie/pull/767) · [`bce6ea4e`](https://github.com/stokaro/hiewbie/commit/bce6ea4ee6111f58287505a6ed7240a7f6e8997b) | `FMT-003` |
| [#685](https://github.com/stokaro/hiewbie/issues/685) ELF and Mach-O | [`bce6ea4e`](https://github.com/stokaro/hiewbie/commit/bce6ea4ee6111f58287505a6ed7240a7f6e8997b) | `FMT-004`, `FMT-005` |
| [#686](https://github.com/stokaro/hiewbie/issues/686) DOS, NE, LE, LX and NetWare | [`ad2a73ce`](https://github.com/stokaro/hiewbie/commit/ad2a73ce4b5491d655f11fc998eac7ed32f76795) | `FMT-002`, `FMT-007`, `FMT-009`, `FMT-011` |
| [#687](https://github.com/stokaro/hiewbie/issues/687) Zero-fill, overlays and physical ranges | [#759](https://github.com/stokaro/hiewbie/pull/759) · [`5079cecb`](https://github.com/stokaro/hiewbie/commit/5079cecbdcd488baa0838b9812977836b4dd7f48) | `FMT-014` |
| [#688](https://github.com/stokaro/hiewbie/issues/688) HXE and extension-provided formats | [`5bc6961f`](https://github.com/stokaro/hiewbie/commit/5bc6961f5c6664aa7f4ede8bb0294076f17b2187) | `FMT-010`, `EXT-001`, `EXT-002`, `EXT-003` |
| [#689](https://github.com/stokaro/hiewbie/issues/689) F11 and HEM qualification | [#798](https://github.com/stokaro/hiewbie/pull/798) · [`d91d6bef`](https://github.com/stokaro/hiewbie/commit/d91d6bef56a99e57daf4ef94d42ec6244ab2bab5) | `EXT-004`, `EXT-005` |

[#98](https://github.com/stokaro/hiewbie/issues/98) owns TERM-001, TEST-006 and TEST-014 in addition to the 57 above.
Its original test coverage obligations still apply to every other TEST row.

## Settings and subsequent parity fixes

| Story | Landed change or acceptance | Requirements and scenarios |
| --- | --- | --- |
| [#581](https://github.com/stokaro/hiewbie/issues/581) Cyan marks | [`eeb80e01`](https://github.com/stokaro/hiewbie/commit/eeb80e01a596210949a9ec7a1e6b3fb411c541fb) | `UI-008`, `UI-011`, `UI-009`, `META-001` |
| [#626](https://github.com/stokaro/hiewbie/issues/626) Settings and paired comparisons | [Acceptance](https://github.com/stokaro/hiewbie/issues/626#issuecomment-7741939345) · [#639](https://github.com/stokaro/hiewbie/pull/639) · [`8e59dc1f`](https://github.com/stokaro/hiewbie/commit/8e59dc1fe0a22b151a6b34176158f2ed3809be2a), [#641](https://github.com/stokaro/hiewbie/pull/641) · [`4649e81e`](https://github.com/stokaro/hiewbie/commit/4649e81e6c3cae746743ba9981af0ef240456c96), [#692](https://github.com/stokaro/hiewbie/pull/692) · [`3ef59d71`](https://github.com/stokaro/hiewbie/commit/3ef59d71362e89a15a475835b4ea27fcbfcc9623) | `UI-016` |
| [#638](https://github.com/stokaro/hiewbie/issues/638) INI dispositions | [#641](https://github.com/stokaro/hiewbie/pull/641) · [`4649e81e`](https://github.com/stokaro/hiewbie/commit/4649e81e6c3cae746743ba9981af0ef240456c96) | `UI-016` |
| [#876](https://github.com/stokaro/hiewbie/issues/876) F11 outcome at both widths | [#1091](https://github.com/stokaro/hiewbie/pull/1091) · [`52721596`](https://github.com/stokaro/hiewbie/commit/5272159687c3e8ecf342cb81c82376d4e7379a24) | `UI-008`, `UI-011`, `EXT-004` |
| [#909](https://github.com/stokaro/hiewbie/issues/909) First HEM key in Windows Terminal | [#1092](https://github.com/stokaro/hiewbie/pull/1092) · [`5533f59e`](https://github.com/stokaro/hiewbie/commit/5533f59e27bab722a6047447698ee898ba41d923) | `UI-005`, `TERM-003`, `EXT-005` |
| [#920](https://github.com/stokaro/hiewbie/issues/920) Function keys, held layers and replacement time | [#1094](https://github.com/stokaro/hiewbie/pull/1094) · [`0b8c798b`](https://github.com/stokaro/hiewbie/commit/0b8c798b134c3eb9b4912a906e70897b8ad4d7f6) | `UI-002`, `UI-005`, `KEY-006` |
| [#937](https://github.com/stokaro/hiewbie/issues/937) Step and start line in Crypt | [#1068](https://github.com/stokaro/hiewbie/pull/1068) · [`963f2d4e`](https://github.com/stokaro/hiewbie/commit/963f2d4eb326033012aac36dc203a4ac84cabef0) | `UI-005`, `CRYPT-001` |
| [#942](https://github.com/stokaro/hiewbie/issues/942) Names file prompts | [#1070](https://github.com/stokaro/hiewbie/pull/1070) · [`139660be`](https://github.com/stokaro/hiewbie/commit/139660be682f3f45ced8be78762163c3425ba05c) | `UI-005`, `META-003` |
| [#947](https://github.com/stokaro/hiewbie/issues/947) Files clipping and attributes | [#1088](https://github.com/stokaro/hiewbie/pull/1088) · [`e41076a8`](https://github.com/stokaro/hiewbie/commit/e41076a8f70e97655c2b1ba8b6f0d0b4f912b448) | `UI-008` |
| [#998](https://github.com/stokaro/hiewbie/issues/998) ELF versions and header diagnostics | [#1086](https://github.com/stokaro/hiewbie/pull/1086) · [`63c2569f`](https://github.com/stokaro/hiewbie/commit/63c2569ff2953729ac2334b9d1444d0cd5c025c4) | `UI-005`, `UI-008`, `FMT-004` |
| [#999](https://github.com/stokaro/hiewbie/issues/999) ELF interpreter and libraries | [#1086](https://github.com/stokaro/hiewbie/pull/1086) · [`63c2569f`](https://github.com/stokaro/hiewbie/commit/63c2569ff2953729ac2334b9d1444d0cd5c025c4) | `UI-005`, `FMT-004` |
| [#1010](https://github.com/stokaro/hiewbie/issues/1010) Ctrl+F3 replacement and pending storage | [#1069](https://github.com/stokaro/hiewbie/pull/1069) · [`1087555e`](https://github.com/stokaro/hiewbie/commit/1087555ebf1fc1c2295eaec32a844e96be6076b7) | `UI-005`, `SEARCH-001`, `EDIT-017` |
| [#1037](https://github.com/stokaro/hiewbie/issues/1037) Damaged header windows | [Acceptance](https://github.com/stokaro/hiewbie/issues/1037#issuecomment-7877264360) · [#1066](https://github.com/stokaro/hiewbie/pull/1066) · [`4a15e342`](https://github.com/stokaro/hiewbie/commit/4a15e342c581da5303e7d2153a16c460a7782097) | `UI-005`, `UI-008`, `UI-011` |
| [#1071](https://github.com/stokaro/hiewbie/issues/1071) ELF entry sizes | [#1086](https://github.com/stokaro/hiewbie/pull/1086) · [`63c2569f`](https://github.com/stokaro/hiewbie/commit/63c2569ff2953729ac2334b9d1444d0cd5c025c4) | `FMT-004`, `UI-008` |
| [#1073](https://github.com/stokaro/hiewbie/issues/1073) Names at virtual addresses | [#1087](https://github.com/stokaro/hiewbie/pull/1087) · [`34a9a5e5`](https://github.com/stokaro/hiewbie/commit/34a9a5e5021919247d9c74995eb4b6493f04ef2c) | `UI-005`, `META-001` |
| [#1074](https://github.com/stokaro/hiewbie/issues/1074) Browser alerts and Crypt Trace | [#1084](https://github.com/stokaro/hiewbie/pull/1084) · [`218a7e32`](https://github.com/stokaro/hiewbie/commit/218a7e32f2e01ff80852ba20a2babd812b3cc21e), [#1083](https://github.com/stokaro/hiewbie/pull/1083) · [`1c91352f`](https://github.com/stokaro/hiewbie/commit/1c91352f36c4b7b08dab8313187307af0eedbf61) | `UI-005`, `UI-008`, `UI-011` |
| [#1089](https://github.com/stokaro/hiewbie/issues/1089) Identical package inputs | [#1090](https://github.com/stokaro/hiewbie/pull/1090) · [`3a2052d5`](https://github.com/stokaro/hiewbie/commit/3a2052d5cf78d6d5fbd0533622bf204d3d4ead27) | `TEST-006` |
| [#1093](https://github.com/stokaro/hiewbie/issues/1093) PE imports and exports on F8 | [#1095](https://github.com/stokaro/hiewbie/pull/1095) · [`62ab6629`](https://github.com/stokaro/hiewbie/commit/62ab66290ec6b63534874fa5e55e083a455b0baf) | `UI-005`, `UI-008`, `FMT-003` |
| [#1097](https://github.com/stokaro/hiewbie/issues/1097) Shared P0 inputs for the command line, terminal and browser | [#1099](https://github.com/stokaro/hiewbie/pull/1099) · [`4b47e285`](https://github.com/stokaro/hiewbie/commit/4b47e28546fe8170ce3d7b37c6e06afe167fcaca) | `UX-OPS-04`, `KEY-002`, `TEST-001`, `TEST-011`, `H24` |
| [#1098](https://github.com/stokaro/hiewbie/issues/1098) Minimum Windows fixture paths | [#1100](https://github.com/stokaro/hiewbie/pull/1100) · [`1eec61a8`](https://github.com/stokaro/hiewbie/commit/1eec61a88c9e3d93edb9b913482e9efd4cb5250a) | `TERM-001`, `TEST-006`, `TEST-014` |
| [#1101](https://github.com/stokaro/hiewbie/issues/1101) Edit and reopen both final Windows ZIPs | [#1102](https://github.com/stokaro/hiewbie/pull/1102) · [`393a1692`](https://github.com/stokaro/hiewbie/commit/393a1692af599b8165b6afca5ed0d697d9ef7f33) | `TERM-001`, `TEST-006`, `TEST-014`, `UX-OPS-05` |
| [#1103](https://github.com/stokaro/hiewbie/issues/1103) Shared P0 inputs in terminal applications, tmux and SSH | [#1104](https://github.com/stokaro/hiewbie/pull/1104) · [`fff50707`](https://github.com/stokaro/hiewbie/commit/fff50707132a9ddaf4008e878c9a382c49523070) | `TERM-002`, `TERM-003`, `TERM-004`, `TERM-005`, `TERM-006`, `TERM-010`, `UX-FRM-08` |
| [#1105](https://github.com/stokaro/hiewbie/issues/1105) Resize and palette checks in all native dialogs | [#1106](https://github.com/stokaro/hiewbie/pull/1106) · [`45b30586`](https://github.com/stokaro/hiewbie/commit/45b30586cbaf9beb7f358e535755acc1fb54c3e1) | `UI-008`, `UI-009`, `TERM-011`, `TEST-011`, `UX-FRM-03`, `UX-FRM-04`, `H25` |
| [#1107](https://github.com/stokaro/hiewbie/issues/1107) Complete terminal matrix for the candidate commit | [#1111](https://github.com/stokaro/hiewbie/pull/1111) · [`dbbe4c80`](https://github.com/stokaro/hiewbie/commit/dbbe4c804b6bbb4b2401dbe5e88dffa92cffc6cd) | `TERM-002`, `TERM-003`, `TERM-004`, `UX-FRM-07`, `UX-FRM-08` |
| [#1108](https://github.com/stokaro/hiewbie/issues/1108) F11 example files and recorded workflows | [#1109](https://github.com/stokaro/hiewbie/pull/1109) · [`eff77a72`](https://github.com/stokaro/hiewbie/commit/eff77a729f9185cb47b5f82791e9221b21b0ae18) | `EXT-001`, `EXT-004` |
| [#1110](https://github.com/stokaro/hiewbie/issues/1110) Observe the saved view inside tmux after F9 | [#1111](https://github.com/stokaro/hiewbie/pull/1111) · [`dbbe4c80`](https://github.com/stokaro/hiewbie/commit/dbbe4c804b6bbb4b2401dbe5e88dffa92cffc6cd) | `TERM-002`, `TERM-003`, `TERM-004`, `UX-FRM-07`, `UX-FRM-08`, `H05` |
| [#1112](https://github.com/stokaro/hiewbie/issues/1112) Required jobs and checks in every producer | [#1113](https://github.com/stokaro/hiewbie/pull/1113) · [`96088b19`](https://github.com/stokaro/hiewbie/commit/96088b19c6e166fa99e27b19ba771fb29866aa54) | `TERM-001`, `TEST-006`, `TEST-014`, `UX-OPS-05` |
| [#1114](https://github.com/stokaro/hiewbie/issues/1114) Search result in native Hex | [#1115](https://github.com/stokaro/hiewbie/pull/1115) · [`e74aebcf`](https://github.com/stokaro/hiewbie/commit/e74aebcfe86fd31f44abf7175075a7820418e528) | `UI-008`, `UI-011`, `SEARCH-001`, `SEARCH-002`, `H06`, `H09`, `UX-SRCH-01`, `UX-SRCH-02`, `UX-SRCH-04` |
| [#1116](https://github.com/stokaro/hiewbie/issues/1116) Browser Hex selection and repeat | [#1117](https://github.com/stokaro/hiewbie/pull/1117) · [`4fa447fd`](https://github.com/stokaro/hiewbie/commit/4fa447fd9103d503e8167fc0d1d22924af0764bd) | `UI-008`, `UI-011`, `SEARCH-001`, `SEARCH-002`, `H07`, `H08`, `H09`, `UX-SRCH-01`, `UX-SRCH-03`, `UX-SRCH-04` |
| [#1118](https://github.com/stokaro/hiewbie/issues/1118) Browser Search controls after Escape | [#1121](https://github.com/stokaro/hiewbie/pull/1121) · [`7c002dd7`](https://github.com/stokaro/hiewbie/commit/7c002dd7a2c96136cb60a5861e3bcb50d006686a) | `UI-005`, `UI-011`, `SEARCH-002`, `H07`, `H08`, `H19`, `UX-SRCH-01`, `UX-SRCH-03`, `UX-SRCH-04` |
| [#1119](https://github.com/stokaro/hiewbie/issues/1119) Boundary restart and fresh Text queries | [#1121](https://github.com/stokaro/hiewbie/pull/1121) · [`7c002dd7`](https://github.com/stokaro/hiewbie/commit/7c002dd7a2c96136cb60a5861e3bcb50d006686a) | `KEY-004`, `SEARCH-002`, `H07`, `UX-SRCH-03`, `UX-SRCH-04` |
| [#1120](https://github.com/stokaro/hiewbie/issues/1120) Text scrolling from the displayed page | [#1121](https://github.com/stokaro/hiewbie/pull/1121) · [`7c002dd7`](https://github.com/stokaro/hiewbie/commit/7c002dd7a2c96136cb60a5861e3bcb50d006686a) | `UI-001`, `KEY-004`, `SEARCH-002`, `H07`, `UX-SRCH-03` |
| [#1122](https://github.com/stokaro/hiewbie/issues/1122) Browser character case and UTF-16 alignment | [#1124](https://github.com/stokaro/hiewbie/pull/1124) · [`88293c38`](https://github.com/stokaro/hiewbie/commit/88293c382c7d3cbfbffb0deda1887e5fd709e666) | `UI-005`, `SEARCH-001`, `SEARCH-002`, `H06`, `H07`, `H08`, `H19`, `UX-SRCH-01`, `UX-SRCH-02`, `UX-SRCH-03`, `UX-SRCH-04` |
| [#1123](https://github.com/stokaro/hiewbie/issues/1123) Browser GoLast after Other and prompt edits | [#1124](https://github.com/stokaro/hiewbie/pull/1124) · [`88293c38`](https://github.com/stokaro/hiewbie/commit/88293c382c7d3cbfbffb0deda1887e5fd709e666) | `UI-005`, `SEARCH-001`, `SEARCH-002`, `H07`, `H19`, `UX-SRCH-02`, `UX-SRCH-03` |
| [#1125](https://github.com/stokaro/hiewbie/issues/1125) Browser prompt bindings and F1 Help | [#1126](https://github.com/stokaro/hiewbie/pull/1126) · [`0f484e99`](https://github.com/stokaro/hiewbie/commit/0f484e99d9594ddadeaf4b4800e584021334b5ef) | `UI-005`, `UI-006`, `UI-012`, `H01`, `H07`, `H19`, `UX-FRM-02`, `UX-FRM-05`, `UX-SRCH-01` |

### Verification and editing changes since the December 20 replay

| Story | Landed change | Requirements |
| --- | --- | --- |
| [#896](https://github.com/stokaro/hiewbie/issues/896) Wide Hex rows and the 16-byte compatibility setting | [#1138](https://github.com/stokaro/hiewbie/pull/1138) · [`58c90ff4`](https://github.com/stokaro/hiewbie/commit/58c90ff48707f38d5217fae124d43b3cb62a347f) | `UI-003`, `UI-005`, `UI-008`, `UI-016` |
| [#1075](https://github.com/stokaro/hiewbie/issues/1075) Undo and Redo after moving pending edits to disk | [#1135](https://github.com/stokaro/hiewbie/pull/1135) · [`cb8e6263`](https://github.com/stokaro/hiewbie/commit/cb8e626341e4bdc1e2c21f24d141862d194fd8c5) | `EDIT-002`, `IO-002` |
| [#1076](https://github.com/stokaro/hiewbie/issues/1076) Structural edits on disk | [#1138](https://github.com/stokaro/hiewbie/pull/1138) · [`58c90ff4`](https://github.com/stokaro/hiewbie/commit/58c90ff48707f38d5217fae124d43b3cb62a347f) | `EDIT-002`, `EDIT-003`, `EDIT-008`, `EDIT-009`, `EDIT-017`, `IO-002` |
| [#1077](https://github.com/stokaro/hiewbie/issues/1077) Per-document spill limits | [#1135](https://github.com/stokaro/hiewbie/pull/1135) · [`cb8e6263`](https://github.com/stokaro/hiewbie/commit/cb8e626341e4bdc1e2c21f24d141862d194fd8c5) | `UI-016`, `IO-002` |
| [#1079](https://github.com/stokaro/hiewbie/issues/1079) Review damaged edit ranges before saving intact bytes | [#1140](https://github.com/stokaro/hiewbie/pull/1140) · [`0f5e8377`](https://github.com/stokaro/hiewbie/commit/0f5e8377571522dd48a00fe924cf964d4ef1af79) | `UI-005`, `EDIT-017`, `IO-002` |
| [#1080](https://github.com/stokaro/hiewbie/issues/1080) Recover an interrupted edit before F9 | [#1140](https://github.com/stokaro/hiewbie/pull/1140) · [`0f5e8377`](https://github.com/stokaro/hiewbie/commit/0f5e8377571522dd48a00fe924cf964d4ef1af79) | `UI-005`, `EDIT-017`, `IO-002` |
| [#1096](https://github.com/stokaro/hiewbie/issues/1096) Complete requirement and UX inventory in CI | [#1135](https://github.com/stokaro/hiewbie/pull/1135) · [`cb8e6263`](https://github.com/stokaro/hiewbie/commit/cb8e626341e4bdc1e2c21f24d141862d194fd8c5) | `UI-005`, `UI-008`, `UI-011`, `UI-016` |
| [#1127](https://github.com/stokaro/hiewbie/issues/1127) Portable HEM source and notice revisions | [#1135](https://github.com/stokaro/hiewbie/pull/1135) · [`cb8e6263`](https://github.com/stokaro/hiewbie/commit/cb8e626341e4bdc1e2c21f24d141862d194fd8c5) | `TEST-014` |
| [#1128](https://github.com/stokaro/hiewbie/issues/1128) Time budget for both universal slices | [#1131](https://github.com/stokaro/hiewbie/pull/1131) · [`9ba4a346`](https://github.com/stokaro/hiewbie/commit/9ba4a3469fe745ecbd486772986ab8062e2fd276) | `TERM-001`, `TEST-006`, `TEST-014` |
| [#1129](https://github.com/stokaro/hiewbie/issues/1129) Replay the universal package on another macOS version | [#1131](https://github.com/stokaro/hiewbie/pull/1131) · [`9ba4a346`](https://github.com/stokaro/hiewbie/commit/9ba4a3469fe745ecbd486772986ab8062e2fd276) | `TERM-001`, `TEST-006`, `TEST-014` |
| [#1130](https://github.com/stokaro/hiewbie/issues/1130) Check both universal HEM helper slices | [#1131](https://github.com/stokaro/hiewbie/pull/1131) · [`9ba4a346`](https://github.com/stokaro/hiewbie/commit/9ba4a3469fe745ecbd486772986ab8062e2fd276) | `TEST-006`, `TEST-014` |
| [#1132](https://github.com/stokaro/hiewbie/issues/1132) Windows and portable HEM scope | [#1135](https://github.com/stokaro/hiewbie/pull/1135) · [`cb8e6263`](https://github.com/stokaro/hiewbie/commit/cb8e626341e4bdc1e2c21f24d141862d194fd8c5) | `EXT-005`, `EXT-007` |
| [#1133](https://github.com/stokaro/hiewbie/issues/1133) Require both packaged Chrome runs | [#1135](https://github.com/stokaro/hiewbie/pull/1135) · [`cb8e6263`](https://github.com/stokaro/hiewbie/commit/cb8e626341e4bdc1e2c21f24d141862d194fd8c5) | `TEST-006`, `TEST-014` |
| [#1134](https://github.com/stokaro/hiewbie/issues/1134) Check the full browser site and notices | [#1135](https://github.com/stokaro/hiewbie/pull/1135) · [`cb8e6263`](https://github.com/stokaro/hiewbie/commit/cb8e626341e4bdc1e2c21f24d141862d194fd8c5) | `TEST-014` |
| [#210](https://github.com/stokaro/hiewbie/issues/210) Complete H19 acceptance for instruction search | [#1143](https://github.com/stokaro/hiewbie/pull/1143) · [`8942eacd`](https://github.com/stokaro/hiewbie/commit/8942eacd966ebc5b7ea66809330ece9906f355ce) | `ISA-009`, `ISA-013`, `SEARCH-001`, `SEARCH-002`, `UX-CODE-02`, `H19` |
| [#1147](https://github.com/stokaro/hiewbie/issues/1147) Recover the preceding x86 instruction when scrolling up in Decode | [#1148](https://github.com/stokaro/hiewbie/pull/1148) · [`e31796ad`](https://github.com/stokaro/hiewbie/commit/e31796adbf9af194a1c3967863420c78339e91fb) | `UI-004`, `UI-008`, `KEY-004`, `ISA-015` |
| [#1142](https://github.com/stokaro/hiewbie/issues/1142) Submit a Decode mask in F7 Asm and repeat across variable-length hits | [#1143](https://github.com/stokaro/hiewbie/pull/1143) · [`8942eacd`](https://github.com/stokaro/hiewbie/commit/8942eacd966ebc5b7ea66809330ece9906f355ce) | `ISA-013`, `SEARCH-001`, `SEARCH-002`, `UX-CODE-02`, `H19` |

[Issue #1142](https://github.com/stokaro/hiewbie/issues/1142) exposed the missing instruction
mask case in [#79](https://github.com/stokaro/hiewbie/issues/79) and [#210](https://github.com/stokaro/hiewbie/issues/210).
The [H19 trace](code-assembly-search-acceptance.md#decode-instruction-masks)
compares both modes of submission and the six selections under repeat.
The new [Windows scenario](../../scripts/windows_prompt_smoke.ps1) runs
on both archive targets, including the minimum systems.

[PR #1145](https://github.com/stokaro/hiewbie/pull/1145) at [`d97b68de`](https://github.com/stokaro/hiewbie/commit/d97b68de5daedbd9b877ac0144c64ae4cc7c0517) completed the
[Hex edit boundary](https://github.com/stokaro/hiewbie/issues/30) and
[visible caret](https://github.com/stokaro/hiewbie/issues/667) checks after the original viewport
and appearance work. The [transition replay](terminal-acceptance.md#return-from-hex-edit)
tracks the edit underline, the two selected digits and the hidden cursor
in order on Esc and F9. It checks both digit positions, the exact file
and the next edit in the same session.

[PR #1148](https://github.com/stokaro/hiewbie/pull/1148) completed the
[Decode viewport](https://github.com/stokaro/hiewbie/issues/29) regression reported in
[#1147](https://github.com/stokaro/hiewbie/issues/1147). The [reference runs](../reference/hiew-8.63.md#scrolling-up-in-x86-decode)
compare the first two row addresses after each Up at the top of
the screen. The native and web sessions use the same bounded x86
walk. The [package replay](main-candidate.md#scrolling-up-in-decode)
includes ambiguous input where HIEW 8.63 can also realign.

[PR #1149](https://github.com/stokaro/hiewbie/pull/1149) at [`8026a710`](https://github.com/stokaro/hiewbie/commit/8026a7105601316471c00008841a01293283a4ad) updated the website deployment
tool and its npm lockfile. Only `package.json` and `package-lock.json`
changed after [the Decode fix](https://github.com/stokaro/hiewbie/commit/e31796adbf9af194a1c3967863420c78339e91fb). All eight
required workflows ran on [`8026a710`](https://github.com/stokaro/hiewbie/commit/8026a7105601316471c00008841a01293283a4ad), including a manual dispatch of
[the terminal workflow](../../.github/workflows/terminal-applications.yml)
because its push filter excludes those two files.

## Obligations outside the numbered ledger

| Obligation | Owners | Evidence and remaining work |
| --- | --- | --- |
| Versioned inventory, reference provenance, intentional differences and claim gates | [#24](https://github.com/stokaro/hiewbie/issues/24), all feature owners, [#98](https://github.com/stokaro/hiewbie/issues/98) | [Versioned observations](../reference/hiew-8.63.md), [decision register](../ux-deviations.md) and [capture index](../reference/hiew-8.63-capture-index.json) |
| Portable command/document architecture, generation rules and bounded work | [#25](https://github.com/stokaro/hiewbie/issues/25), [#41](https://github.com/stokaro/hiewbie/issues/41), [#46](https://github.com/stokaro/hiewbie/issues/46), [#47](https://github.com/stokaro/hiewbie/issues/47), [#95](https://github.com/stokaro/hiewbie/issues/95), [#82](https://github.com/stokaro/hiewbie/issues/82) | [Architecture](../architecture.md), including document transactions, generation checks and work limits |
| Text-assembler grammar, address correctness, native-engine licensing and target feasibility | [#27](https://github.com/stokaro/hiewbie/issues/27), [#76](https://github.com/stokaro/hiewbie/issues/76), [#77](https://github.com/stokaro/hiewbie/issues/77), [#78](https://github.com/stokaro/hiewbie/issues/78), [#97](https://github.com/stokaro/hiewbie/issues/97) | [x86 grammar](../x86-text-assembly.md), [AArch64 grammar](../aarch64-text-assembly.md), [assembly review](assembly-review-acceptance.md) and [dependencies](../dependencies.md) |
| Ten-target single manifest, pinned toolchains/linkers/sysroots and minimum runtimes | [#26](https://github.com/stokaro/hiewbie/issues/26), [#91](https://github.com/stokaro/hiewbie/issues/91), [#92](https://github.com/stokaro/hiewbie/issues/92), [#93](https://github.com/stokaro/hiewbie/issues/93), [#39](https://github.com/stokaro/hiewbie/issues/39), [#40](https://github.com/stokaro/hiewbie/issues/40) | [Target manifest](../../build/targets.json) and [runtime policy](../build-and-release.md#7-runtime-baselines-and-artifact-evidence) |
| Native archives, macOS universal binary, browser static application and installation instructions | [#94](https://github.com/stokaro/hiewbie/issues/94), [#95](https://github.com/stokaro/hiewbie/issues/95), [#96](https://github.com/stokaro/hiewbie/issues/96) | [Native packages](../build-and-release.md#8-terminal-first-release-artifacts), [browser application](../build-and-release.md#9-webassembly-deliverable) and [instructions](../../README.md) |
| MIT source, actual dependency/native-engine licenses, reused-file provenance and artifact notices | [#97](https://github.com/stokaro/hiewbie/issues/97), [#27](https://github.com/stokaro/hiewbie/issues/27), [#82](https://github.com/stokaro/hiewbie/issues/82), [#84](https://github.com/stokaro/hiewbie/issues/84) | [Source license](../../LICENSE), [reuse audit](../references-and-reuse.md) and [dependency notices](../dependencies.md#transitive-license-distinctions) |
| Property/fuzz/performance/PTY/ConPTY/browser and packaged-artifact acceptance | [#28](https://github.com/stokaro/hiewbie/issues/28), [#47](https://github.com/stokaro/hiewbie/issues/47), [#39](https://github.com/stokaro/hiewbie/issues/39), [#40](https://github.com/stokaro/hiewbie/issues/40), [#96](https://github.com/stokaro/hiewbie/issues/96), [#98](https://github.com/stokaro/hiewbie/issues/98) | [Fuzzing](../fuzzing.md), [resource budgets](native-decode-resource-budgets.json), [terminal replay](terminal-acceptance.md) and [browser versions](browser-version-qualification.md) |
| Release completeness, checksums, exact-commit evidence and post-upload verification | [#94](https://github.com/stokaro/hiewbie/issues/94), [#97](https://github.com/stokaro/hiewbie/issues/97), [#98](https://github.com/stokaro/hiewbie/issues/98) | [Release gates](../build-and-release.md#10-delivery-phases-and-release-gates) and [candidate assembly](../build-and-release.md#release-candidates). [Published files](main-candidate.md#published-files) have a separate download check. |

The [package report](main-candidate.md) records both the candidate and the released archives.
The [release gate](https://github.com/stokaro/hiewbie/issues/98) requires one revision and lockfile, all ten target rows, both macOS slices,
minimum runtimes and packaged edits. Candidate verification and verification
of the downloaded published assets are distinct steps. Only the final
acceptance process may close [#1](https://github.com/stokaro/hiewbie/issues/1).

## Detailed acceptance checks

The numbers below follow the section and checkbox order in
[the detailed specification](https://github.com/stokaro/hiewbie/issues/1).
For example, 2.3 is the third item in section 2. The eight sections
contain 54 checks, including the previously completed mouse requirement
in 4.6. Each points to its tests or to the decision required
by the original scope. The release gate above remains separate.

| Item | Scope | Evidence |
| --- | --- | --- |
| 1.1 | Reference versions | [HIEW 8.63 observations](../reference/hiew-8.63.md) and [sources](../references-and-reuse.md#hiew-behavior-references) separate console behavior from announcements. |
| 1.2 | One document in three modes | [UI-001–004](requirement-replay.md#ui) cover the cursor, mode changes and navigation return. [Shared P0 sessions](shared-p0.md) exercise pending edits. |
| 1.3 | Layout, colors, bars, addresses and edit state | [Screen review](#contextual-commands-and-screen-review) and [address display](base-address-domains.md) cover the two baseline sizes and domain changes. |
| 1.4 | Default keys across documents, dialogs and extensions | [Document bindings](../reference/native-document-functions.md), [dialog bindings](../reference/native-dialog-functions.md), [command routes](../reference/command-routes.md) and the [F11 replay](extension-ui-acceptance.md) identify the active action. |
| 1.5 | Ambiguous chords, exit times and mode transitions | [Paired function keys](hiew-8.63-windows-function-key-sweep.json), [timestamp replay](native-save-timestamp.cast) and [KEY-005–007](requirement-replay.md#key) distinguish restore, discard, save and exit. |
| 1.6 | One record per requirement | The [ledger](../compatibility-status.md), [replay](requirement-replay.md) and [decisions](../ux-deviations.md) link the implementation, tests and intentional differences. |
| 2.1 | Editing and block operations | [EDIT](requirement-replay.md#edit), [copy and move](block-workflow.cast), [repeating fill](block-fill.cast) and [transfer](native-block-transfer.cast) cover selection, pending bytes, import and export. |
| 2.2 | Transactions across frontends | [Shared document model](../architecture.md#2-shared-command-and-document-model), [macro replay](../commands.md#semantic-macros), [extension host](extension-host-acceptance.md) and [P0 sessions](shared-p0.md) link save, discard, undo and redo. |
| 2.3 | Unknown and untouched bytes | [EDIT-011–014](requirement-replay.md#edit) cover mapping invalidation, copy boundaries and [explicit checksum repair](../commands.md#pe-checksum-repair). |
| 2.4 | Offsets, RVAs, VAs and slices | [Address tests](requirement-replay.md#addr) and [domain transitions](base-address-domains.md) cover overflow, gaps, ambiguous mappings and slice selection. |
| 2.5 | Large files and lazy reads | [Resource measurements](large-file-resource-budgets.md) and [IO-001–003](requirement-replay.md#io) bound opening, reading and decoding above 4 GiB. |
| 2.6 | Incremental operations and cancellation | [IO-005–007](requirement-replay.md#io), [reference budgets](large-file-resource-budgets.md#decode-and-reference-work-near-eof) and [transform checks](requirement-replay.md#crypt) cover partial work and cancellation. |
| 2.7 | Persistence and refusal to save | [Save boundaries](save-recovery-boundaries.md), [IO-004](requirement-replay.md#io) and [EDIT-015–019](requirement-replay.md#edit) cover failures, read-only data, concurrent changes and executable permissions. |
| 2.8 | Queries, scope, direction, repeat and boundaries | [Search checks](requirement-replay.md#search), [assembly search](code-assembly-search-acceptance.md) and [TEST-008](requirement-replay.md#test) cover bytes, masks, encodings and instructions. |
| 3.1 | Separate decoder, assembler, reference, symbol and format coverage | [Capability registry](../capabilities.md) and [ISA checks](requirement-replay.md#isa) include explicit refusals for unimplemented architectures. |
| 3.2 | Raw fallback | [Format checks](requirement-replay.md#fmt) and [TEST-010–012](requirement-replay.md#test) preserve access through bad mappings, unknown encodings and truncated input. |
| 3.3 | Address-aware text and byte preview | [x86 grammar](../x86-text-assembly.md), [AArch64 grammar](../aarch64-text-assembly.md) and [review](assembly-review-acceptance.md) cover text input and the resulting bytes. |
| 3.4 | Invalid or oversized patches | [ASM checks](requirement-replay.md#asm) and [review](assembly-review-acceptance.md) cover failed input, unchanged dirty state, widening and explicit padding. |
| 3.5 | Edits invalidate analysis | [EDIT-011](requirement-replay.md#edit) and [ISA-013–014](requirement-replay.md#isa) exercise mapping and decode changes, reference work and undo. |
| 3.6 | Legacy formats | [Format ledger](../compatibility-status.md#fmt) and [structure records](../format-records.md) retain DOS, NE, LE, LX, NetWare and TE coverage. |
| 4.1 | Native macOS binaries | [Signed packages](../build-and-release.md#signed-macos-candidates) and [TERM-001](../compatibility-status.md#term) cover Intel and Apple Silicon, including both universal slices. |
| 4.2 | Terminal applications and transports | [Application results](terminal-acceptance.md), [Kitty](../adr/0002-terminal-input.md#kitty-application-replay), [SSH and tmux](linux-ssh-tmux-transport.json) and [PTY tests](../../scripts/pty_smoke.py) distinguish real applications, injected input and physical keys. |
| 4.3 | Modifier keys, paths, width and resize | [TERM-005–011](requirement-replay.md#term) and [input fallbacks](../adr/0002-terminal-input.md#modifier-input-and-fallback) cover Escape prefixes, Fn, Option and missing Insert. |
| 4.4 | Intercepted bindings | [Contextual Help](terminal-acceptance.md#contextual-key-checks-for-665) and [key reporting](../adr/0002-terminal-input.md#terminal-key-report) document alternatives and observed events. |
| 4.5 | Paste remains data | [Native fields](fill-paste-acceptance.json) and [browser prompts](browser-prompt-paste-acceptance.json) exercise pasted control bytes and field limits. |
| 4.6 | Supplementary mouse navigation and selection | [Mouse observations](../reference/hiew-8.63.md#mouse-command-model), [UI-007 keyboard regression](requirement-replay.md#ui) and [mouse tests](#supplementary-mouse-input) cover #132. |
| 4.7 | Terminal cleanup | [Lifecycle](../adr/0002-terminal-input.md#terminal-lifecycle), [TERM-012](requirement-replay.md#term) and [Windows handoff](terminal-acceptance.md#input-after-exit-in-windows-terminal) cover restoration on exit and failures. |
| 4.8 | Offline inspection and editing | [Local files](../adr/0001-document-storage.md), [browser replay](browser-version-qualification.md) and [extension permissions](../dependencies.md#http-requests-of-extensions) distinguish ordinary use from opt-in network access. |
| 5.1 | Portable build and verification commands | [xtask](../../xtask/src/main.rs) owns checks, builds, packaging and verification. [Orchestration](../build-and-release.md#4-portable-orchestration-and-repository-structure) describes the platform adapters. |
| 5.2 | One matrix, toolchain and dependency graph | [Targets](../../build/targets.json), [Rust toolchain](../../rust-toolchain.toml) and [lockfile](../../Cargo.lock) are inputs to the [gate](../../xtask/src/release.rs). |
| 5.3 | FreeBSD ARM64 feasibility | [Toolchain choice](../build-and-release.md#6-freebsd-arm64-target-toolchain) and [qualification](../build-and-release.md#freebsd-release-candidates) separate the build from the emulated run. |
| 5.4 | Native dependencies and minimum runtimes | [Dependency inventory](../dependencies.md), [target configuration](../../build/targets.json) and [runtime policy](../build-and-release.md#7-runtime-baselines-and-artifact-evidence) identify toolchains, engines and OS floors. |
| 5.5 | Classify each execution | [Runtime classes](../build-and-release.md#5-compilation-and-runtime-validation) and [evidence validation](../../xtask/src/evidence.rs) distinguish a build from a native, VM, emulated or browser run. [Execution by artifact](main-candidate.md#execution-by-artifact). |
| 5.6 | Checksums, notices and mandatory jobs | [Workflow selection](../../build/test_release_candidate.py) rejects incomplete runs. [Package checks](../../xtask/src/release/tests.rs) reject missing files, bad checksums and omitted notices. [Archive audit](main-candidate.md#notices-and-archive-integrity). |
| 5.7 | Usable browser terminal | [Browser acceptance](browser-core-parity-acceptance.md), [file set](browser-file-set-parity-acceptance.md) and [P0 sessions](shared-p0.md) cover local import, editing, export, reopen and platform limits. |
| 6.1 | Storage, persistence and input contracts | [ADR 0001](../adr/0001-document-storage.md), [ADR 0002](../adr/0002-terminal-input.md) and [ADR 0017](../adr/0017-pending-edit-spill.md) define the transaction, keymap and pending storage boundaries. |
| 6.2 | Frontend and analysis backend selection | [Terminal choices](../adr/0002-terminal-input.md), [backend comparison](../adr/0004-analysis-backends.md) and [target decisions](../adr/0003-build-targets.md) cover available hosts and backend limits. |
| 6.3 | Assembler choice and distribution | [ADR 0006](../adr/0006-text-assembler-selection.md) records grammar, encodings, target coverage, browser feasibility, runtime and license considerations. |
| 6.4 | Encoder API and engine license | [Candidate review](../compatibility.md#10-dependency-candidates-and-licensing) and [assembler decision](../adr/0006-text-assembler-selection.md) distinguish an encoding API from a parser and record the Keystone exception. |
| 6.5 | Malformed input and budgets | [Fuzzing](../fuzzing.md), [format probes](requirement-replay.md#fmt) and [resource tests](large-file-resource-budgets.md) cover bounded parsing and recoverable failures. |
| 6.6 | Portable extensions and Windows HEM | [Extension boundary](../adr/0007-extension-boundary.md), [portable runtime](../adr/0011-portable-hem-runtime.md), [Windows helper](../adr/0012-windows-hem-helper.md) and [F11](extension-ui-acceptance.md) distinguish the supported routes and their limits. |
| 6.7 | Device access and ordinary files | [Device replays](../compatibility-status.md#dev) cover disposable storage on four platforms. [DEV-004](requirement-replay.md#dev) checks ordinary access without device privileges. |
| 7.1 | GridCraft structure and packaging | [Reuse audit](../references-and-reuse.md#artcraft-references) records the revision and MIT option. No GridCraft file was copied or adapted. |
| 7.2 | Independent workflow sources | [Workflow provenance](../references-and-reuse.md#artcraft-references) records the absence of a license grant for the shared actions. The [candidate workflow](../../.github/workflows/release-candidate.yml) is local. |
| 7.3 | Native engines, wrappers and notices | [Inspected sources](../dependencies.md#inspected-source-provenance), [transitive terms](../dependencies.md#transitive-license-distinctions) and [package tests](../../xtask/src/release/tests.rs) cover attribution and distribution. The [HEM profile tests](../../scripts/test_check_hem_qualification_trace.py) check the [portable engine and its notices](../dependencies.md#selected-portable-hem-dependency). |
| 7.4 | Independent HIEW observations and fixtures | [Reference policy](../references-and-reuse.md#hiew-behavior-references), [provenance](../references-and-reuse.md#provenance-policy) and [capture index](../reference/hiew-8.63-capture-index.json) keep proprietary inputs outside the project. |
| 8.1 | Open through branch return and save | [TEST-001](requirement-replay.md#test), [Windows prompt replay](../../scripts/windows_prompt_smoke.ps1) and [navigation](navigation-mode-acceptance.md) exercise mode, Goto, follow, return and edit. |
| 8.2 | Discard, time and one-byte save | [TEST-002–003](requirement-replay.md#test), [exit time](native-save-timestamp.cast) and [shared P0](shared-p0.md) check unchanged data, an exact patch and reopen. |
| 8.3 | Branch distances, rejection and NOPs | [TEST-004–005](requirement-replay.md#test) and [assembly review](assembly-review-acceptance.md) cover PC changes, rejected input, wider spans and explicit padding. |
| 8.4 | Identical PE, Mach-O and ELF inputs | [TEST-006](../build-and-release.md#identical-images-on-every-host) compares the generated fixtures against [expected inspection output](../../build/host-inspection.txt). [Host results](main-candidate.md#identical-inputs). |
| 8.5 | Large and boundary cases | [TEST-007–009](requirement-replay.md#test), [structural edits](requirement-replay.md#edit) and [IO limits](requirement-replay.md#io) cover sparse offsets, chunk crossings, cancellation, overlap, EOF and undo. [Measurements](main-candidate.md#large-file-measurements). |
| 8.6 | Failure boundaries | [TEST-010–013](requirement-replay.md#test), [format fallback](requirement-replay.md#fmt), [backend refusals](requirement-replay.md#isa) and [recovery](save-recovery-boundaries.md) cover malformed data, ambiguous addresses and failed writes. |
| 8.7 | Parser, decoder, address, search and edit fuzzing | The [fuzz targets](../fuzzing.md) and [deterministic replay](../../fuzz/replay/src/main.rs) cover the named families. The [test report](requirement-replay.md#reading-the-results) records the run size. |
| 8.8 | Launch and edit each packaged artifact | [Native and universal packages](../build-and-release.md#release-candidates), [browser versions](browser-version-qualification.md) and [TEST-014](../compatibility-status.md#test) cover architecture, version, extracted edits and notices. Published assets require a separate check. [Packaged edits](main-candidate.md#open-edit-save-and-reopen). |
