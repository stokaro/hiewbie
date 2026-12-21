# HIEW 8.63 package qualification on main

All eleven archives of hiewbie 0.1.0 passed [assembly and verification](https://github.com/stokaro/hiewbie/actions/runs/50674727236)
at [`0f484e99`](https://github.com/stokaro/hiewbie/commit/0f484e99d9594ddadeaf4b4800e584021334b5ef). A second
`cargo xtask verify-release` on a clean macOS ARM64 checkout of this
revision reproduced the job's [verification output](main-candidate.json)
after download.
All eleven SHA-256 checks passed. This is a candidate for
[#98](https://github.com/stokaro/hiewbie/issues/98). Verification of published
assets is a separate step.

| Input | Value |
| --- | --- |
| Version | `0.1.0` |
| Source commit | `0f484e99d9594ddadeaf4b4800e584021334b5ef` |
| [Verifier output](main-candidate.json) SHA-256 | `af1bd0022616f3430360e82005a8cdf6dc549220ac20a1a808048b6c1e5b2e91` |
| [Cargo.lock](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/Cargo.lock) SHA-256 | `37a9574035775ba970cc01b44bc858ee2eee9d41864d67f8f362c5210ea14288` |
| [Target manifest](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/build/targets.json) | Nine native targets, one browser editor and one universal macOS archive |
| Candidate workflow | 17 successful jobs, including [assembly and verification](https://github.com/stokaro/hiewbie/actions/runs/50674727236/job/156383673343) |

## Producer runs

The candidate [selected](https://github.com/stokaro/hiewbie/actions/runs/50674727236/job/156366628577) the following runs for this commit.
The [selection check](../../build/release_candidate.py) requires each
job and its qualifying steps. The optional signing job in the Rust run
is separate from the mandatory macOS jobs in this candidate.

| Evidence | Run |
| --- | --- |
| Six native builds and tests, cross-compilation, Windows packages and HEM | [Rust](https://github.com/stokaro/hiewbie/actions/runs/50670120963) |
| Applications and transports | [Terminal applications](https://github.com/stokaro/hiewbie/actions/runs/50670193071) |
| Packaged editor in minimum and current Chrome | [Browser](https://github.com/stokaro/hiewbie/actions/runs/50670120978) |
| Linux RISC-V guest | [Linux RISC-V](https://github.com/stokaro/hiewbie/actions/runs/50670120883) |
| Two FreeBSD guests | [FreeBSD](https://github.com/stokaro/hiewbie/actions/runs/50670120964) |
| Native and WebAssembly corpus tests | [Fuzzing](https://github.com/stokaro/hiewbie/actions/runs/50670120923) |
| Resource budgets | [Large files](https://github.com/stokaro/hiewbie/actions/runs/50670120894) |
| Power cuts on ext4, XFS and Btrfs | [Linux restart](https://github.com/stokaro/hiewbie/actions/runs/50670120956) |

## Execution by artifact

For TERM-001 and TEST-014 the [qualification rules](../build-and-release.md#10-delivery-phases-and-release-gates)
require actual startup, edit, save and reopen checks. The native
packages also check terminal restoration. The browser uses file input,
export and reopen. Both macOS slices of the signed universal package
ran on their corresponding CPU. The Windows jobs launched the editor
and its sibling helper from the final ZIPs and exercised the generated
i686 fixture. The console counts include 21 [shared P0 launches](shared-p0.md)
per Windows package.

| Archive | Execution | Recorded environment or result |
| --- | --- | --- |
| [macOS ARM64](https://github.com/stokaro/hiewbie/actions/runs/50674727236/job/156366838308) | VM | macOS 15.8.3 |
| [Windows ARM64](https://github.com/stokaro/hiewbie/actions/runs/50674727236/job/156368787567) | VM | Build 26200, 76 console scenarios and a helper edit |
| [FreeBSD ARM64](https://github.com/stokaro/hiewbie/actions/runs/50670120964) | QEMU TCG | FreeBSD 14.5 on UFS |
| [Linux ARM64](https://github.com/stokaro/hiewbie/actions/runs/50674727236/job/156366741811) | QEMU TCG | Ubuntu 22.04, kernel 5.15.0, glibc 2.35 |
| [Linux RISC-V 64](https://github.com/stokaro/hiewbie/actions/runs/50670120883) | QEMU TCG | Ubuntu 24.04, kernel 6.8.0, glibc 2.39 |
| [Browser](https://github.com/stokaro/hiewbie/actions/runs/50670120978) | Google Chrome | 120.0.6099.109 and 159.0.8154.58, on Linux x64 |
| [macOS x64](https://github.com/stokaro/hiewbie/actions/runs/50674727236/job/156366838319) | VM | macOS 15.8.3 |
| [Windows x64](https://github.com/stokaro/hiewbie/actions/runs/50674727236/job/156368787581) | Hyper-V | Build 17763, 70 console scenarios and a helper edit |
| [FreeBSD x64](https://github.com/stokaro/hiewbie/actions/runs/50670120964) | QEMU with KVM | FreeBSD 14.5 on UFS |
| [Linux x64](https://github.com/stokaro/hiewbie/actions/runs/50674727236/job/156366741768) | QEMU with KVM | Ubuntu 22.04, kernel 5.15.0, glibc 2.35 |
| [Universal macOS](https://github.com/stokaro/hiewbie/actions/runs/50674727236/job/156376708634) | Two VMs | [x64](https://github.com/stokaro/hiewbie/actions/runs/50674727236/job/156377342753) on macOS 15.8.3, [ARM64](https://github.com/stokaro/hiewbie/actions/runs/50674727236/job/156377342723) on macOS 15.8.3 |

The [same ARM64 Linux archive](https://github.com/stokaro/hiewbie/actions/runs/50674727236/job/156368707133) passed again on the hosted Ubuntu 22.04 ARM64 VM
with kernel 6.8.0 and glibc 2.35. Its kernel 5.15 minimum was
tested under CPU emulation. Linux RISC-V and FreeBSD ARM64 used
emulation only. The macOS jobs ran on VMs. These are the
[accepted runtime limits](../build-and-release.md#5-compilation-and-runtime-validation)
from December 19, 2026. A compilation result alone supplies no
runtime evidence.

## Open, edit, save and reopen

For [UX-OPS-05](../../.agents/skills/hiew-ux/references/acceptance-matrix.md#startup-configuration-scale-and-product-substitution)
the command-line checks include the packaged version and Help. Each
native run also checks a normal terminal exit. These are sample outputs
from the successful package checks above. The save checks compare the complete
generated files. Reopening checks the expected saved data.

| Package | Edit and reopen | Exit or input check |
| --- | --- | --- |
| [macOS](../../build/macos/candidate.py), including each universal slice, and [Linux](../../scripts/linux_guest_smoke.py), including RISC-V | The [PTY test](../../scripts/pty_smoke.py) replaces byte 10h with 7Fh, restores two more edits, saves and reopens with `FRO`. The three bytes at 10h are `7F 11 12`. | The PTY's original termios settings return. Opening the saved file preserves its bytes and timestamp. |
| [FreeBSD](../../build/freebsd/guest.sh) | The saved eight bytes and the copy both equal `7F 01 02 03 10 11 12 13`. The dump shows the new first byte. Canceling a second edit preserves the file. | The guest compares `stty -g` on the same slave before and after each run. |
| [Windows](../../scripts/windows_p0_replay.ps1) | In the shared `one` case, the first byte changes from 41h to 58h. The file after F9 and on exit from a fresh process equals `XBCDEFGHIJKLMNOP`. | The [console test](../../scripts/windows_prompt_smoke.ps1) checks the exit code, input mode, primary buffer and absence of stray shell input. |
| [Browser](../../scripts/web_smoke.mjs) | The same `one` case downloads `XBCDEFGHIJKLMNOP` and reopens it as a clean document. | The original local file retains `ABCDEFGHIJKLMNOP`. No browser-side write to the source file occurs. |

## Identical inputs

For TEST-006 all nine native packages, both universal slices, the
second Linux ARM64 run, both Chrome versions and both extracted
Windows ZIP checks reported success. These 16 results include repeated
checks on the same packages. The [fixture generator](../../build/host_inspection.py)
and [expected output](../../build/host-inspection.txt) fix the headers,
structures, entry mapping and entry bytes for all three files.

| Input | File offset | Virtual address |
| --- | ---: | ---: |
| x86 PE32 | 3F0h | 4011F0h |
| ARM64 Mach-O | 100h | 100000100h |
| x86-64 ELF | 80h | 400080h |

The [application and transport replay](terminal-acceptance.md#p0-in-terminal-applications-and-transports)
passed 21 launches across 14 combinations for 294 launches at this
revision. It checks input and session restoration. The package checks
above identify the actual archive bytes. A separate comparison of
the 29 [example extensions](../plugin-demos.md) matched all 406 module
digests across six native jobs, five guest reports, the second Linux
ARM64 run and both browsers.

## Additional tests of downloaded packages

These checks used the archives listed below. They supplement the
minimum-runtime jobs above. Each run checked the archive and
executable digests against the corresponding build.

| Package | Additional environment | Result |
| --- | --- | --- |
| macOS ARM64 | Physical Apple Silicon Mac, macOS 27.2.1 | Both signatures, architecture, Help, version, capabilities, three TEST-006 images, 142 PTY checks and 29 example extensions passed. |
| Universal macOS | ARM64 slice on the same Mac | The editor and helper matched their signed slices. The same 142 checks, three images and 29 extensions passed. |
| Linux x64 | Debian 13 container, glibc 2.41, Linux 7.0.0 | The extracted editor and helper passed the [guest tests](../../scripts/linux_guest_smoke.py), including the images, extensions and navigation beyond 4 GiB. All 141 PTY checks shared with macOS passed. |
| Windows x64 | Hyper-V, Windows Server 2022 build 20348 | The ConPTY checks below covered 112 sessions across 80×25 and 100×35. |
| Browser | Chrome 159.0.8154.108 on macOS 27.2.1 ARM64 | All nine checks passed. The two logs contained 223 editor results and two HEM results. The ZIP, fixtures and HEM inputs matched both Chrome runs in CI. |

The [macOS verifier](../../build/macos/candidate.py) ran with
`verify --target aarch64-apple-darwin` on the thin package. Its
extra run on the universal package stopped before execution. Removing
the signature from an ARM64 slice on this newer OS gave a different
digest than on the signing host. The original signed digests matched.
Both minimum-runtime jobs had already passed on macOS 15.

The [additional replay](../build-and-release.md#additional-replay-on-a-second-mac)
from [#1129](https://github.com/stokaro/hiewbie/issues/1129) used
the candidate's clean source checkout and the same downloaded archives.
The replay driver was added later. It verified the complete release,
checked the signed editor and helper, then matched both signed slices
and compared the full copies of each pair after removing signatures
on this Mac. All comparisons passed before the CLI ran. Both local
reports identified a native host and excluded minimum-runtime credit.

The two local runs and four macOS 15 VM runs had the same
142 passing PTY cases in order. Only the elapsed times in nine
cancellation messages were excluded from that comparison. The
additional Mac ran neither Rosetta nor the Intel slice. The macOS 15
minimum and both Intel executions still have VM evidence only.

On each of the two Mac packages and on Linux x64, the extracted
editor passed the 31 named [requirement probes](requirement-replay.md)
and [P0 replay](shared-p0.md) in separate invocations. The latter
covered ten headless recordings and 21 PTY launches for 13 P0 cases.
These checks overlap the full PTY suite. They are excluded from the
294 application and transport launches.

Four additional Hex sessions on each Mac package repeated the
[SEARCH-002 cases](requirement-owners.md#what-a-passing-repeat-test-means).
After hits at 03h and 06h in the marked block, Ctrl+Home and Ctrl+End
both restarted Shift+F7 at 03h. With the [masked input](hiew-8.63-windows-search-spans.json),
replacing the mark after FFFEh kept the repeat at 10020h. A second
repeat missed. On the 256 MiB input, Escape during the backward scan
kept the cursor at FFFFFFFh. Repeating the previous forward query
then found 03h. File sizes, bytes and modification times were unchanged.

The [PE generator](../../tests/fixtures/pe_workflows.rs) supplied 46
inputs for F8. Across 92 sessions, the candidate opened the selected
table 44 times and kept the header open for the 48 disabled actions.
The 60 [same-size comparisons](requirement-owners.md#contextual-commands-and-screen-review)
matched the original observations. For the other 32 wide sessions,
the expected actions came from the corresponding 80-column results
and the owner-approved [wide bar](../ux-deviations.md#bar-01).
Six search sessions checked the selected Hex byte, repeats and mode
changes. Fourteen sessions checked the title before and after Home.
All 112 retained the input bytes and modification time. These runs
used existing observations and generated data. They add no new
observations of the original program.

The [browser verifier](../../scripts/qualify_browser_archive.py) used
the two original modules and generated inputs from the
[browser workflow](../../.github/workflows/web.yml). The editor
replayed the [active dialog Help checks](browser-core-parity-acceptance.md#help-in-an-active-dialog)
and the six Search checks on the same bytes. The local screenshot
was discarded after validation.

## Notices and archive integrity

The archives contained 4,038 files in total, counting each copy in each archive.
All contained the MIT license and third-party notices. The inventories
identified 222 distinct locked dependencies across the set. Every listed
package version and source matched the lockfile. Each listed notice,
standard library notice, encoding data notice and helper notice was
present. Both universal inventories were checked independently.
Each native package manifest matched the sizes and digests of the files
inside its archive.

For [#1127](https://github.com/stokaro/hiewbie/issues/1127), the
[portable interpreter](../dependencies.md#selected-portable-hem-dependency)
used revision `5e63ef66` in the lockfile and the qualification traces.
The [Intel](https://github.com/stokaro/hiewbie/actions/runs/50670120963/job/156352101025) and
[ARM64](https://github.com/stokaro/hiewbie/actions/runs/50670120963/job/156352101083) Mac jobs
replayed all 70 [profiles](hem/portable-qualified-traces.json), covering
37 distinct input artifacts.
All 27 fork packages had the exact upstream license and fork change
notice from this revision in each of ten inventories. These include
seven native targets, the browser and both universal slices. All 270
pairs matched byte for byte. The two Windows inventories excluded the
fork and used the native helper. No archive contained an original HEM
module.

For [#1132](https://github.com/stokaro/hiewbie/issues/1132), the
[Windows ARM64 job](https://github.com/stokaro/hiewbie/actions/runs/50670120963/job/156365332220)
on build 26200 used the producer ZIP from `0f484e99`. The final ZIP has
different archive bytes. Its ARM64 editor and i686 helper each matched
the corresponding producer file byte for byte. The job checked a fixture
crash and recovery, XorBlock cancellation and a 16-byte change, and
PeEntryPointHere refusal and a one-byte change. The ten F11 outcomes
covered denied grants, cancellation, Undo and Redo. See the
[test protocol](../adr/0012-windows-hem-helper.md#packaged-windows-arm64-replay)
for the comparison with the recorded HIEW outputs. The interactive desktop
reports and the [generated Windows interpreter tests](../adr/0011-portable-hem-runtime.md#host-matrix)
cover separate workflows.

A second assembly used 17 input artifacts fetched directly from the
producer and candidate jobs. Each download matched its GitHub digest.
Running `python3 build/release_candidate.py assemble` on those inputs
reproduced all eleven archives, `SHA256SUMS` and the 16 files in
`evidence` byte for byte. The two Windows runtime records also matched
the copies retained with their final ZIPs.

### Archive checksums

The following entries match the candidate's `SHA256SUMS`. Use the
[documented command](../build-and-release.md#10-delivery-phases-and-release-gates)
with the candidate's `assets` and `evidence` directories from the same
run and a clean checkout of the source commit. A different commit or a
different archive needs its own qualification.

```text
a5388b84646ebade45eb829bf897cb9a40869732117309b7c9e6488b5d391bc9  hiewbie-0.1.0-aarch64-apple-darwin.tar.gz
6174f26909e278ff4e4ef58c46fd1c9346294a47d188863a5dfd6863a3740858  hiewbie-0.1.0-aarch64-pc-windows-msvc.zip
b3aa20e53a71db699cf447b1a2fb8f8acb79ac96c4e905f4cce68c9846a96a62  hiewbie-0.1.0-aarch64-unknown-freebsd.tar.gz
1df102e9e62ef3c722963b758e24df2b7da073c4c1d4a5a161bd70cd0bf8d9c6  hiewbie-0.1.0-aarch64-unknown-linux-gnu.tar.gz
8ef78304678d4159b63b7e818dcc123d797d96932f2abb413cfcffeddfce11b5  hiewbie-0.1.0-riscv64gc-unknown-linux-gnu.tar.gz
5bdcc9e8bb2563ea2e49e2f00cea017c4939fd75df6d4bef6734bb8701672840  hiewbie-0.1.0-universal-apple-darwin.tar.gz
2c186d1d48fbf71c57f64166cf35d5f6543eb4cf7e314c72ac1e143e348f63c4  hiewbie-0.1.0-web.zip
aa045cd3d1f9da54c4ee05f8bcdfd9660a28910a93441f503fc56520cbd8a74d  hiewbie-0.1.0-x86_64-apple-darwin.tar.gz
f74e94ece5b0af92f2abdfbe51c810191694a9232b0b25f3a58d271f8a055897  hiewbie-0.1.0-x86_64-pc-windows-msvc.zip
582e3d0e95ec7fcc4431a33be6a8532324ba51033381e2258d183c0f9d2e3140  hiewbie-0.1.0-x86_64-unknown-freebsd.tar.gz
19428089c7da4d4c214e92831f6cdea7aba62bc4e69590332e8d6c98a08a5594  hiewbie-0.1.0-x86_64-unknown-linux-gnu.tar.gz
```

## Failure cases

The [verifier tests at `0f484e99`](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/xtask/src/release/tests.rs)
passed all 17 cases on macOS ARM64. They build temporary packages and exercise the
failure paths independently of the downloaded candidate. The
[workflow and assembly tests](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/build/test_release_candidate.py)
passed all 27 cases, including missing, repeated and skipped steps.

| Input change | Expected rejection |
| --- | --- |
| Missing or unexpected asset, incorrect SHA-256, missing notice | The inventory, checksum or package check fails. |
| Different CPU, version or commit | The identification checks fail, even after rebuilding a package. |
| Missing host inspection, failed shared P0 or stale commit | The corresponding runtime or browser report fails. |
| Repacked Windows ZIP or repeated prompt in place of another | The extracted replay must match the exact archive and include each required scenario. |

A separate local replay started from a copy of the downloaded candidate.
It passed before and after the following 12 changes were tested one
at a time. Each change failed for the expected reason. The files in
the original download retained their digests.

- Remove the web ZIP, add an unlisted asset or change one checksum.
- Change the ARM64 macOS evidence commit or omit its host inspection.
- Duplicate a Windows ARM64 scenario in place of another, or change
  the Windows x64 archive digest in the extracted replay.
- Supply a stale commit in the Linux ARM64 hardware record.
- Mark shared P0 as failed in current Chrome or host inspection as
  failed in minimum Chrome.
- Fail host inspection on the Intel universal slice or supply a stale
  commit for the Apple Silicon slice.

The two Chrome runs used different versions. A later test showed that
the verifier at this revision also accepted two copies of the minimum
report. It likewise accepted a missing offline check if the report dropped
it from both the checklist and the results. The [subsequent checks](requirement-owners.md#additional-package-checks-after-the-measurement)
cover these and ten other changes. The counts above describe the original
verification.

To run the automated fixtures in a clean checkout of the source commit, use

```sh
cargo test --locked -p xtask release::tests::
python3 -m unittest discover -s build -p 'test_release_candidate.py'
```

## Large-file measurements

The [scheduled tier](large-file-resource-budgets.md#enforced-tiers)
also passed on a native ARM64 macOS machine with APFS, Darwin 27.2.0
and 11 logical CPUs. This was a local release build of `0f484e99`.
The viewport checks opened a 16 GiB plus 64 MiB sparse file and a
512 MiB dense file. The memory figure is the peak sampled resident
size across the subprocesses.

| Check | Measured | Limit |
| --- | ---: | ---: |
| Slower first screen | 621.8 ms | 20 s |
| Slower Hex Goto | 166.2 ms | 3 s |
| Slowest Hex page step | 179.2 ms | 1.5 s |
| Slower Decode Goto | 202.8 ms | 3 s |
| Slowest of 26 other Decode steps | 182.0 ms | 1.5 s |
| Slowest of eight waits for search progress | 1.1 ms | 3 s |
| Slowest of eight search cancellations | 175.8 ms | 1 s |
| Peak sampled RSS | 87.5 MiB | 512.0 MiB |
| 16 MiB block copy | 8.173 s | 300 s |
| 16 MiB block move | 8.051 s | 300 s |

Six cancellation measurements used repetitive input. The saved match
at 2 repeated to 10 after cancellation. Both transfers crossed the 4 GiB
boundary and included Undo, Redo, save and a check of the reopened file.
All read-only inputs stayed unchanged.

The separate core test counted source reads on 64 MiB and 8 GiB
logical inputs. Both required zero bytes at open, 128 KiB for the first
and last viewports together, and 64 KiB each for one search step and
one reference scan step.
