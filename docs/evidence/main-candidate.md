# HIEW 8.63 package qualification for hiewbie 0.1.0

The [release candidate](https://github.com/stokaro/hiewbie/actions/runs/50889067572) at [`8026a710`](https://github.com/stokaro/hiewbie/commit/8026a7105601316471c00008841a01293283a4ad) passed
all 17 jobs. On macOS ARM64, a second `cargo xtask verify-release`
in a clean checkout reproduced the complete [verification result](main-candidate.json)
from the downloaded candidate. The [earlier report](https://github.com/stokaro/hiewbie/blob/8026a7105601316471c00008841a01293283a4ad/docs/evidence/main-candidate.md)
covers `0f484e99`. All measurements below use [`8026a710`](https://github.com/stokaro/hiewbie/commit/8026a7105601316471c00008841a01293283a4ad).
The changes to [table Help width](../ux-deviations.md#wide-03) and
[visible commands](../ux-deviations.md#wide-04) followed v0.1.0 and are
outside this package report.

| Input | Value |
| --- | --- |
| Version | `0.1.0` |
| Source commit | `8026a7105601316471c00008841a01293283a4ad` |
| [Verifier output](main-candidate.json) SHA-256 | `f07dbeba0a6fb2f677108d46c84a6a7acf2dd3149dd8e2ed55e403b7a9497779` |
| [Cargo.lock](https://github.com/stokaro/hiewbie/blob/8026a7105601316471c00008841a01293283a4ad/Cargo.lock) SHA-256 | `37a9574035775ba970cc01b44bc858ee2eee9d41864d67f8f362c5210ea14288` |
| [Target manifest](https://github.com/stokaro/hiewbie/blob/8026a7105601316471c00008841a01293283a4ad/build/targets.json) | Nine native targets, the browser editor and universal macOS |
| [Assembly](https://github.com/stokaro/hiewbie/actions/runs/50889067572/job/157121201824) | Eleven archives, `SHA256SUMS` and 16 evidence files |

## Producer runs

The [selector](https://github.com/stokaro/hiewbie/actions/runs/50889067572/job/157080435762) checked
34 required jobs and 156 named steps on this commit. The Rust workflow
skips its optional signing path. The candidate runs its own mandatory
macOS signing, notarization and execution jobs.

| Coverage | Run | Jobs | Steps |
| --- | --- | ---: | ---: |
| Six native targets, cross-compilation, Windows packages and HEM | [Rust](https://github.com/stokaro/hiewbie/actions/runs/50879759824) | 16 | 126 |
| Terminal applications and transports | [Terminal applications](https://github.com/stokaro/hiewbie/actions/runs/50880198795) | 8 | 8 |
| Packaged editor on minimum and current Chrome | [Browser editor](https://github.com/stokaro/hiewbie/actions/runs/50879759485) | 1 | 5 |
| RISC-V guest | [Linux RISC-V release](https://github.com/stokaro/hiewbie/actions/runs/50879759441) | 1 | 1 |
| Two FreeBSD guests | [FreeBSD release](https://github.com/stokaro/hiewbie/actions/runs/50879759557) | 2 | 4 |
| Native and WebAssembly corpus tests | [Fuzz boundaries](https://github.com/stokaro/hiewbie/actions/runs/50879759881) | 2 | 3 |
| Resource budgets | [Large-file resource budgets](https://github.com/stokaro/hiewbie/actions/runs/50879759652) | 1 | 3 |
| Power cuts with ext4, XFS and Btrfs | [Linux restart durability](https://github.com/stokaro/hiewbie/actions/runs/50879759367) | 3 | 6 |

## Execution by artifact

For TERM-001 and TEST-014 the [qualification rules](../build-and-release.md#10-delivery-phases-and-release-gates)
require actual startup, edit, save and reopen checks. Each Windows job
extracted the final ZIP, exercised the editor and its helper and ran
21 [P0 sessions](shared-p0.md) as part of the console count.
The two macOS jobs each executed the signed universal slice for their CPU.

| Package | Execution | Recorded environment or result |
| --- | --- | --- |
| [macOS ARM64](https://github.com/stokaro/hiewbie/actions/runs/50889067572) | VM | macOS 15.8.3 |
| [Windows ARM64](https://github.com/stokaro/hiewbie/actions/runs/50889067572/job/157085279925) | VM | Build 26200, 77 console scenarios and a helper edit |
| [FreeBSD ARM64](https://github.com/stokaro/hiewbie/actions/runs/50879759557) | QEMU TCG | FreeBSD 14.5 on UFS |
| [Linux ARM64](https://github.com/stokaro/hiewbie/actions/runs/50889067572) | QEMU TCG | Ubuntu 22.04, kernel 5.15.0, glibc 2.35 |
| [Linux RISC-V 64](https://github.com/stokaro/hiewbie/actions/runs/50879759441) | QEMU TCG | Ubuntu 24.04, kernel 6.8.0, glibc 2.39 |
| [Browser](https://github.com/stokaro/hiewbie/actions/runs/50879759485) | Chrome on Linux x64 | 120.0.6099.109 and 159.0.8154.58 |
| [macOS x64](https://github.com/stokaro/hiewbie/actions/runs/50889067572) | VM | macOS 15.8.3 |
| [Windows x64](https://github.com/stokaro/hiewbie/actions/runs/50889067572/job/157085280019) | Hyper-V | Build 17763, 71 console scenarios and a helper edit |
| [FreeBSD x64](https://github.com/stokaro/hiewbie/actions/runs/50879759557) | QEMU with KVM | FreeBSD 14.5 on UFS |
| [Linux x64](https://github.com/stokaro/hiewbie/actions/runs/50889067572) | QEMU with KVM | Ubuntu 22.04, kernel 5.15.0, glibc 2.35 |
| [Universal macOS](https://github.com/stokaro/hiewbie/actions/runs/50889067572) | Two VMs | ARM64 on macOS 15.8.3, x64 on macOS 15.8.3 |

The same Linux ARM64 package also ran on a hosted Ubuntu 22.04
ARM64 VM with kernel 6.8.0 and glibc 2.35.
The ARM64 kernel floor used CPU emulation. Linux RISC-V and FreeBSD
ARM64 ran only under emulation. The minimum macOS runs used VMs.
See the [runtime policy](../build-and-release.md#5-compilation-and-runtime-validation)
and [vendor support dates](../build-and-release.md#selected-release-intent).

The [minimum Windows x64 job](https://github.com/stokaro/hiewbie/actions/runs/50889067572/job/157080694361) passed on
GitHub Actions. A second Hyper-V replay on Windows build 17763
passed 50 scenarios and three resizes. Its executable matched the
editor in the release ZIP byte for byte. The ZIP runs below started
from the promoted records.

## Open, edit, save and reopen

[UX-OPS-05](../../.agents/skills/hiew-ux/references/acceptance-matrix.md#startup-configuration-scale-and-product-substitution)
covers the full path from starting the program to returning to the shell.
The native runs checked Help, version, file operations and cleanup.
The table shows how each test recognizes a successful save.

| Package and test | Result after saving | Reopen and exit |
| --- | --- | --- |
| [macOS](../../build/macos/candidate.py) and [Linux](../../scripts/linux_guest_smoke.py), including the universal slices and RISC-V | The [PTY test](../../scripts/pty_smoke.py) changes the byte at 10h to `7F` and restores the next two bytes. | Reopening with `FRO` shows `7F 11 12` and preserves the file and modification time. The terminal settings return to their starting values. |
| [FreeBSD](../../build/freebsd/guest.sh) | Both the file and the copy contain `7F 01 02 03 10 11 12 13`. | The dump starts with 7Fh. Canceling a new edit leaves all eight bytes intact. The slave reports the same `stty -g` before and after the run. |
| [Windows](../../scripts/windows_p0_replay.ps1) | F9 in the first shared input changes `ABCDEFGHIJKLMNOP` to `XBCDEFGHIJKLMNOP`. | A second launch preserves that result. The [console checks](../../scripts/windows_prompt_smoke.ps1) cover input mode, screen restoration and clean exit. |
| [Web](../../scripts/web_smoke.mjs) | The same edit produces a download containing `XBCDEFGHIJKLMNOP`. | The editor reopens the download with no pending edits. The input still contains `ABCDEFGHIJKLMNOP`. |

## Identical inputs

The [generator](../../build/host_inspection.py) fixes the three images
for TEST-006. Each environment checked the structures and entry bytes
against the [expected values](../../build/host-inspection.txt).
The 16 results cover nine native packages, both universal slices, a
second ARM64 Linux run, both Chrome versions and both Windows ZIPs.

| Image | Entry file offset | Virtual address |
| --- | ---: | ---: |
| x86 PE32 | 3F0h | 4011F0h |
| ARM64 Mach-O | 100h | 100000100h |
| x86-64 ELF | 80h | 400080h |

The [application and transport replay](https://github.com/stokaro/hiewbie/actions/runs/50880198795) exercised
[13 shared scenarios](terminal-acceptance.md#p0-in-terminal-applications-and-transports)
in 21 launches on each of 14 profiles, for 294 launches. Both Windows
Terminal profiles ran 75 console scenarios apiece including these launches.
The [native ConPTY jobs](https://github.com/stokaro/hiewbie/actions/runs/50879759824) each ran 82. The extracted ZIPs
have separate minimum-system counts in the execution table.
All six Windows runs required `asm-mask.bin` for [H19](code-assembly-search-acceptance.md#decode-instruction-masks).
The current and minimum browser package logs also recorded the
individual return hits and the repeated slash sequence.

All 406 module digests matched the 29 [example extensions](../plugin-demos.md)
at [`8026a710`](https://github.com/stokaro/hiewbie/commit/8026a7105601316471c00008841a01293283a4ad). The comparison used the six native job logs,
five Linux and FreeBSD guest logs, the ARM64 Linux hardware replay
and both browser logs. Each log had to account for every module once.

## Additional tests of downloaded packages

These checks started with the candidate archives. The inspection step
compared the executable and helper bytes to the package manifest before
running them with generated inputs.

| Package | Additional environment | Results |
| --- | --- | --- |
| macOS ARM64 | Physical Apple Silicon Mac running macOS 27.3 | Verified the editor and helper signatures. Ran the version, Help, capability and host inspection checks, 143 PTY checks and 29 extension samples. |
| Universal macOS | ARM64 slice on the same Mac | The [universal replay](../../build/macos/replay_release.py) checked both signed slices of the editor and helper and ran the same 143 PTY checks on ARM64. The additional 29 extension samples passed. |
| GNU/Linux x64 | Debian container sharing its host kernel | The [guest script](../../scripts/linux_guest_smoke.py), all 142 Linux PTY checks and the checks below passed. Only the macOS suite exercises Command+Up and Command+Down. |
| Windows x64 | Windows Server Core in Hyper-V, build 20348 | Both layouts at 160×35, interrupted edits before F9 and all 24 [table cases](../../scripts/windows_tables_replay.ps1) passed at 80×25, 100×35 and 160×35. |

On the first local universal run, the key map saved `Привет` correctly.
An installed extension changed the order of the F11 menu. The test
selected a different entry when it tried to turn the map off.
The same archive passed all 143 checks in a clean profile. Adding
the `block-sum` extension to a temporary profile reproduced
the menu change. The [updated harness](../development-workflow.md)
isolates the extension catalog. With that extension still installed in
the test profile, the key map replay passed and left the extension
and saved text unchanged.

On both macOS packages and the Linux package, 31 named
[requirement probes](requirement-replay.md), the 13 P0 cases and 48
layout checks per package passed. The layout checks covered short and long
addresses, automatic row widths and the 16-byte compatibility setting.
The [table checks](binary-table-editing.md) included a UTF-8 character
split between rows, changing XLT during an edit and repeating a Text
search after changing XLT.

The [Hex caret replay](terminal-acceptance.md#return-from-hex-edit)
checked the order of the cursor and highlighting commands. A second
test repeated 84 transitions per package with both traditional and
enhanced Escape input. It used widths of 80, 100, 142, 160 and 240
columns, including a second run at 160 with `--hiew-layout`.
The test canceled edits at 60h and 81h, changed the byte at 82h from
09h to 0Ah with F9, canceled an edit at 83h, then replaced the high
digit at 82h and saved 2Ah. Each return preserved the expected 4,096
bytes and highlighted both digits before restoring the block shape.
It checked the modification time on every cancellation.

The Windows x64 probe repeated the four exits at 80×25, 100×35 and
160×35. Both digit attributes agreed on selection in every sample.
All 39 disk comparisons and the three files on exit matched the
expected 128 bytes. Both cancellations preserved the modification
time. These are console observations. The cursor information reported
by ConPTY does not establish how the terminal painted the cursor.

The [search controls](requirement-owners.md#what-a-passing-repeat-test-means)
also passed on all three packages. A forward repeat after Ctrl+Home
or Ctrl+End kept the original block and selected 03h. A replacement
block moved the hit to 1FFFFh. After Escape interrupted a backward
scan, Shift+F7 repeated that backward query. Each run checked the
length, contents and modification time.

For H19, F7 Asm with `*ret*` selected 01h, 03h, 07h, 09h, 0Dh and
0Fh in order. With 32-bit operands, plain Enter treated
`mov eax,[eax+ecx*2]` as a mask and found no match in
`90 8B 04 48 90 C3`. Sending LF to force assembly, then Escape and
Enter, selected the encoded `8B 04 48` at 01h. The same outcomes were
observed under HIEW 8.63 in Windows Hyper-V at 80×25 and 100×35.
The probe entered one character at a time and verified the input
before submission. Only normal exits with unchanged input counted.

Both macOS packages on ARM64 and the x64 GNU/Linux archive also ran
the [H19-01 direction check](../ux-deviations.md#h19-01). From 08h,
the forward search selected 09h then 0Dh. Backward selected 07h then
03h, preserving the approved difference.

The [forward mask replay](../../scripts/replay_h19_masks.py) checked
[23 inputs](../../tests/fixtures/h19-forward-masks.json) on both downloaded
macOS variants on ARM64 and the x64 GNU/Linux package. Each run reproduced
141 selected offsets and 48 misses across 113 searches and checked three
cases ending at the last row. For each of these three archives the
Unix PTY replay checked the same 113 masks at 80×25 and 100×35, including
the visible Asm draft, missing-target alerts, title offsets, an unchanged
file and terminal restoration.

On Windows x64 in Hyper-V, the editor from the ZIP reproduced the
[HIEW 8.63 observations](code-assembly-search-acceptance.md#forward-mask-observations)
at 80×25 and 100×35. Each of the 226 completed searches showed the
requested mask, then the expected offsets and alerts. At 160×35 the
same editor repeated all 113 searches without a startup retry and
returned the same 141 offsets, 48 misses and three last-row results.
The wide run uses the expected results from the two reference sizes.
The two Windows archives from the packaging job matched the full
candidate byte for byte.

The [direction comparison](../ux-deviations.md#h19-01)
is separate. In a terminal, Backward from 08h finds 07h and then 03h.
HIEW returned the same pair as the forward control, 09h and 0Dh.

## Scrolling up in Decode

[Issue #1147](https://github.com/stokaro/hiewbie/issues/1147) reported a jump during repeated Up
after Ctrl+End. In an isolated Windows x64 console on build 20348,
the editor from the ZIP matched the [HIEW 8.63 address sequence](../reference/hiew-8.63.md#scrolling-up-in-x86-decode)
on two PE32+ inputs at 120×30. Each trial compared the former top
address, the new first and second rows and the number of retained
rows after each shift. The console records capture addresses and
byte cells. They cannot establish how a desktop compositor painted
individual frames on the reporter's computer.

| Input | Up interval | Matching shifts | Result |
| --- | ---: | ---: | --- |
| First x64 executable | 33 ms | 389/389 | The first shift shows `14149F7C8h`, then `14149F7CAh`. |
| Second x64 executable | 33 ms | 389/389 | Each shift kept all 27 overlapping rows. |
| Eight generated raw inputs at 80×25, 100×35 and 120×30 | 65 ms | 498/498 | Ambiguous instructions can realign in both editors. |

All 26 runs kept file bytes, modification times and settings unchanged.
The two macOS editors on Apple Silicon each matched the same 778
shifts on the PE inputs in a PTY. The driver read each complete frame
before sending the next Up with keyboard flushing enabled.
The [automated regression](../../scripts/pty_smoke.py) uses generated
inputs so it can run without the reference executable or the reported file.

A separate replay ran the reported command `hiewbie.exe hiewbie.exe`.
It used the editor in the release ZIP as its own input, with the
reported INI settings. HIEW 8.63 also opened that same file as a
control. At 120×30, Ctrl+End followed by 415 Up events
with a 33 ms repeat interval produced 388 shifts in
each editor. The first two addresses matched at each step.
On the first shift both editors changed alignment. The top address
moved from `1414DB9C9h` to `1414DB9C8h` and the next row began at
`1414DB9CAh`. Each of the next 387 shifts retained
all 27 overlapping rows.

A second run with 99 individual key-down and key-up
pairs 120 ms apart reproduced the first 72
shifts. The executable, its modification time and the INI contents
stayed unchanged.

## Browser module inspection

The [module inspector](../../crates/hiewbie-core/examples/inspect_web_modules.rs)
checked the two complete Wasm binaries in this ZIP. It accepted only
the [selected features](../build-and-release.md#browser-module-inspection)
and the workers' exact function imports, including namespace, parameter
types and result types. This check reads the binaries without running
them. The two Chrome runs supplied the execution evidence.

| File | Imported functions | SHA-256 |
| --- | --- | --- |
| `hiewbie_web.wasm` | 4 | `a8b5c0671eaf3fa873e09fa27692354afe84f1da044141ab8383d8d49d2b0610` |
| `hiewbie_hem_browser.wasm` | 2 | `8b273cd537c0e1669f24fbef6c5539f9b450da4521933a64f85e4cbae5524f8f` |

## Notices and archive integrity

The [verifier](https://github.com/stokaro/hiewbie/tree/8026a7105601316471c00008841a01293283a4ad/xtask/src/release) checked the expected
version, source revision, target, manifests, executables, notices and
checksums. An independent pass read 4,038 files in the eleven
archives. It compared the MIT license to the source file, required
third-party notices and checked every file named in each native
manifest against its size and SHA-256. The ten native downloads carried
the same lockfile. The web build identified the same source revision.

The 12 dependency inventories, including one for each universal
slice, identified 222 distinct locked dependencies. The check compared
270 license pairs to the [pinned sources](../dependencies.md).
No original HIEW executable, Help file or HEM module was included.

Both Windows editors and their i686 helpers matched the files in the
producer packages byte for byte. The release step promotes the evidence
and repacks each ZIP. The [ARM64 HEM job](https://github.com/stokaro/hiewbie/actions/runs/50879759824/job/157077702732)
tested the producer files on Windows build 26200. Its [six command-line
cases](https://github.com/stokaro/hiewbie/blob/8026a7105601316471c00008841a01293283a4ad/scripts/qualify_windows_hem.py) included an isolated
helper failure and successful recovery. The result matched the producer
ZIP, editor, 32-bit helper and test DLL. All five completed edits or
cancellations matched the expected input and output digests, including
the two cases with no changes. The ten F11 results cover Undo, Redo,
denying a change and canceling an edit. The [minimum checks](#execution-by-artifact)
opened the repacked ZIPs and checked a helper edit. These runs cover
the [documented HEM scope](../adr/0012-windows-hem-helper.md#packaged-windows-arm64-replay).

On macOS ARM64, a second `validate-evidence` and `verify-package`
check used the editor and helper extracted from each Linux and FreeBSD
archive. All five package reports matched the producer output byte for
byte. The additional ARM64 Linux replay identified the same archive
and executable as the emulated run.

A second assembly took 17 independently downloaded inputs from
the producer and candidate jobs. Each download matched its GitHub
artifact digest. The [assembly script](https://github.com/stokaro/hiewbie/blob/8026a7105601316471c00008841a01293283a4ad/build/release_candidate.py)
reproduced all 12 release files and all 16 evidence files byte for byte.

## Archive checksums

The following block preserves the order and final newline of
[`SHA256SUMS`](https://github.com/stokaro/hiewbie/releases/download/v0.1.0/SHA256SUMS).

```text
267ba792bd6329109ca5a3ed4a48062a29ffe2096023be24b36330d398b9b9bd  hiewbie-0.1.0-aarch64-apple-darwin.tar.gz
e08e2bb3705b9755a4ef3e5df737126d963710bed168bc1eea3ac6b164da922e  hiewbie-0.1.0-aarch64-pc-windows-msvc.zip
29db47e747ff087557297c9f00129fc98ecdfd139d7d9817fed4ab36fee2244e  hiewbie-0.1.0-aarch64-unknown-freebsd.tar.gz
c407102940f4059b4c9d1afe720e7d9b8f2d3b7feb50973324d9a472eb999e1d  hiewbie-0.1.0-aarch64-unknown-linux-gnu.tar.gz
5036f3c4e5fdce0c630dd663491d844dd8d9f18ef0d45c6dd880ba0af136d766  hiewbie-0.1.0-riscv64gc-unknown-linux-gnu.tar.gz
b5fb1b2ad59b281983c5d63fd582ca57680a23c5289f4ae07d26deec2a285ad7  hiewbie-0.1.0-universal-apple-darwin.tar.gz
013e065ff1c37775f77f0032f114f02a887f11ceb5a750ec446192da257f4b9e  hiewbie-0.1.0-web.zip
0c3ffa6bfad5e1034cb29ea12e18cadf9f04c75c480e68905f398cadef869151  hiewbie-0.1.0-x86_64-apple-darwin.tar.gz
530938fcdfac0ff7152e83ecf6b027b3c6c0b891e2383f1cc5bd6d5980d7dbfe  hiewbie-0.1.0-x86_64-pc-windows-msvc.zip
699abefde03458b30935d73b2c778e5cf21fbe8477e3b74be7bc25c699e5635b  hiewbie-0.1.0-x86_64-unknown-freebsd.tar.gz
a36801e03abcfedb4b5d17b5304798b5696746e7a8bfc69107c4a40e241dae69  hiewbie-0.1.0-x86_64-unknown-linux-gnu.tar.gz
```

## Failure cases

The [verifier tests](https://github.com/stokaro/hiewbie/blob/8026a7105601316471c00008841a01293283a4ad/xtask/src/release/tests.rs)
passed all 27 cases on macOS ARM64. The [workflow tests](https://github.com/stokaro/hiewbie/tree/8026a7105601316471c00008841a01293283a4ad/build)
passed 32 cases, including missing and repeated producer steps. The
53 macOS tests covered packaging, simulated signing and service responses.
The [candidate](https://github.com/stokaro/hiewbie/actions/runs/50889067572) performed the actual signing and notarization.

A local copy of the complete download passed verification before and
after 26 changes, each applied in isolation. All 26 changes were rejected.
The original tree and restored copy had identical file inventories and
digests after the tests.

| Changed input | Cases |
| --- | ---: |
| Missing web ZIP, unknown asset or wrong checksum | 3 |
| Wrong macOS commit or missing host inspection | 2 |
| Repeated Windows scenario, mismatched ZIP digest or replacing the H19 scenario with another run of `asm-search.bin` on either architecture | 4 |
| Stale ARM64 Linux hardware replay | 1 |
| Failed browser inspection or P0, duplicated minimum browser result or shortened offline checklist | 4 |
| Browser fixture change, missing module fixture, missing module result, editor failure or helper timeout on each Chrome version | 10 |
| Failed universal inspection or stale slice commit | 2 |

The [inventory tests](../../scripts/test_check_parity_inventory.py)
also reject a different tag commit, draft, prerelease, duplicate,
missing or unexpected asset, changed size or digest, and a reordered
checksum file. Tests of the verifier also cover the target CPU,
version and missing notices.

## Large-file measurements

The [scheduled tier](large-file-resource-budgets.md#enforced-tiers)
passed on a local release build of [`8026a710`](https://github.com/stokaro/hiewbie/commit/8026a7105601316471c00008841a01293283a4ad) on macOS ARM64,
Darwin 27.3.0, with APFS. The two inputs were a 16 GiB plus
64 MiB sparse file and a 512 MiB dense file. The memory sampler sums
the resident sizes of the child processes at each observation.

| Check | Samples | Maximum | Limit |
| --- | ---: | ---: | ---: |
| First screen | 2 | 332.84 ms | 20 s |
| Hex Goto | 2 | 171.67 ms | 3 s |
| Hex page step | 16 | 177.38 ms | 1.5 s |
| Decode Goto | 2 | 184.05 ms | 3 s |
| Other Decode actions | 26 | 179.97 ms | 1.5 s |
| Search progress | 14 | 3.04 ms | 3 s |
| Search cancellation | 14 | 176.71 ms | 1 s |
| Total sampled resident memory | 328 | 90.2 MiB | 512 MiB |
| 16 MiB block copy | 1 | 10.543 s | 300 s |
| 16 MiB block move | 1 | 10.113 s | 300 s |

Twelve of the fourteen search measurements used repetitive input.
Three masked Hex searches and three UTF-16LE searches were interrupted
and retried. After cancellation, reopening and submitting the earlier
short query found 02h. Shift+F7 found 0Ah. The files stayed unchanged.
The block transfers crossed 4 GiB and included Undo, Redo, save
and a check of every transferred byte after reopening the file.

The [instrumented source](https://github.com/stokaro/hiewbie/blob/8026a7105601316471c00008841a01293283a4ad/crates/hiewbie-core/examples/large_file_resources.rs)
measured the same read counts on 64 MiB and 8 GiB logical inputs.
Open read zero bytes. The first and last viewports together read 128 KiB.
One search step and one reference scan step each read 64 KiB.

## Published files

[Release v0.1.0](https://github.com/stokaro/hiewbie/releases/tag/v0.1.0) was published on 2026-12-21 22:01:52 UTC. The
[signed tag](https://github.com/stokaro/hiewbie/tree/v0.1.0) resolves to [`8026a710`](https://github.com/stokaro/hiewbie/commit/8026a7105601316471c00008841a01293283a4ad). The approved main candidate had passed all 17 jobs before publication.
The separate [tag run](https://github.com/stokaro/hiewbie/actions/runs/50903314504) was still
in progress when the release became public. It subsequently passed all
17 jobs on the same commit, including the retry below. Its candidate
passed an independent download and `verify-release` check.

In the [first Windows x64 ZIP job](https://github.com/stokaro/hiewbie/actions/runs/50903314504/job/157133280259), the runner
could not connect to the Docker engine to create the Windows build 17763
container. The editor never started. The [successful retry](https://github.com/stokaro/hiewbie/actions/runs/50903314504/job/157167757459)
ran the same ZIP through the complete test. Only the successful job
supplied the runtime evidence for the tag.

Both candidates contained the same file names and permissions.
8 of the eleven archives matched byte for byte. Across the two
sets of unpacked files, 4,027 of 4,038 files matched byte for
byte.
Only the three macOS archives differed. Both runs signed and notarized
the editor and the HEM helper separately. All eight Mach-O slices
across the thin and universal packages matched up to the start of
each embedded code signature. The other changes were the corresponding
signing records and hashes in the three `package.json` files and the
two `inputs/` records in the universal archive. Each input record matched
the inspection stage of the same run's verified thin package. The files distributed on GitHub are the original
[main candidate](https://github.com/stokaro/hiewbie/actions/runs/50889067572) that underwent the tests above.

A second download from the public release returned exactly the eleven
archives listed above and [`SHA256SUMS`](https://github.com/stokaro/hiewbie/releases/download/v0.1.0/SHA256SUMS).
The check read **133,716,794 bytes** and matched every file byte for
byte with the main candidate. It also checked the published names, sizes,
upload states and SHA-256 digests, including the checksum file itself.
The checksum file's SHA-256 is `581d476dabfcc8db275f528fca6471de9c4329424f276ae3afbd07552b42f8ac`.

In a clean checkout of the tagged commit, [the verification command](../build-and-release.md#checking-the-published-release)
ran on those downloaded files with the original runtime records. Its
output matched [the saved report](main-candidate.json) byte for byte.
The public release lists the product archives and the checksum file.
Both [Wasm module digests](#browser-module-inspection) and the six worker
imports matched across the approved candidate, tag run and release download.

The evidence records are part of the [candidate run](https://github.com/stokaro/hiewbie/actions/runs/50889067572).
