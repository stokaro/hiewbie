# Build and release specification

The [release report](evidence/main-candidate.md) identifies the ten targets,
both universal macOS slices, runtime classes and execution limits for
[v0.1.0](https://github.com/stokaro/hiewbie/releases/tag/v0.1.0) at `8026a710`. The [target manifest](../build/targets.json)
defines the build strategies. A manual run retains a candidate as an
Actions artifact. [A new version tag](#automatic-publication-on-a-version-tag)
publishes the verified archives to GitHub Releases and starts the
[download check](#checking-the-published-release).

## 1. Objective and reference baseline

hiewbie must provide a native terminal application across the operating systems and
CPU architectures shipped by the ArtCraft Crafting Apps, with macOS as a primary
development and usability target. Platform coverage is an explicit deliverable.

The inspected reference is GridCraft, an independent Rust application in ArtCraft's
`storytold` organization. Its release workflow delegates to `craft-common-actions`.
The matrix below is supported by both workflow source and published release assets.

Reference snapshot inspected on **2026-11-27**:

- GridCraft commit: `97f2754c1ddf4caddff865015563d7f342b34c52`.
- Shared workflows commit: `3fe7aa009c15e57932497b5e6d00bf20f781e5ec`.
- Published release evidence: GridCraft `v0.19.1`, published 2026-11-12.
- GridCraft's caller inherits the Web, RISC-V and FreeBSD release targets.
- macOS universal CLI archives are already a reference-suite artifact.

These references define the initial coverage baseline, not a dependency on ArtCraft's
services or a promise that changes to upstream `main` are automatically adopted.

## 2. Host platforms and binary-analysis architectures

Keep two separate compatibility matrices:

1. **Host/build target:** where the hiewbie executable or WebAssembly application runs.
2. **Analysis target:** the architecture, instruction mode and executable format of
   the file being inspected, disassembled, assembled or edited.

An ARM64 Mac must be able to inspect an x86 Windows executable. An x86 Linux build
must be able to inspect ARM64 Mach-O data. Do not infer analysis support from the host,
or claim an assembler backend supports every architecture handled by its disassembler.
Backend capabilities must be reported and tested independently for each build target.

## 3. Required build matrix

All rows remain required. ArtCraft arrangements describe the reference;
hiewbie uses its own runners while preserving the complete target contract.
The state column records configured checks, not successful releases.

| Host platform | Rust target | Reference build arrangement | hiewbie state |
| --- | --- | --- | --- |
| macOS, Apple Silicon | `aarch64-apple-darwin` | macOS build; combined into universal binary | Native tests and Unix PTY configured |
| macOS, Intel | `x86_64-apple-darwin` | macOS build; combined into universal binary | Native tests and Unix PTY configured |
| Windows, x64 | `x86_64-pc-windows-msvc` | Native Windows x64 runner | Native tests, CLI, and ConPTY configured |
| Windows, ARM64 | `aarch64-pc-windows-msvc` | Native Windows ARM64 release runner | Native tests, CLI, and ConPTY configured |
| Linux, x86_64 | `x86_64-unknown-linux-gnu` | Native Ubuntu 22.04 runner | Native tests and Unix PTY configured |
| Linux, ARM64 | `aarch64-unknown-linux-gnu` | Native Ubuntu 22.04 ARM runner | Native tests and Unix PTY configured |
| Linux, RISC-V 64 | `riscv64gc-unknown-linux-gnu` | Cross-build on Ubuntu 24.04 | Linked archive and emulated minimum-runtime qualification configured |
| FreeBSD, x86_64 | `x86_64-unknown-freebsd` | FreeBSD VM on a Linux runner | Linked archive and minimum runtime in a KVM virtual machine |
| FreeBSD, ARM64 | `aarch64-unknown-freebsd` | Cross-build inside an x86_64 FreeBSD VM | Linked archive and emulated minimum-runtime qualification configured |
| Browser/WebAssembly | `wasm32-unknown-unknown` | Web build and static-site ZIP archive | CI checks core compilation and qualifies the exact packaged editor in current Google Chrome and the declared Chrome 120 minimum. |

The GNU Linux triples describe the native reference runners; their native packaging
commands do not explicitly pass `--target`. hiewbie must record target triples
explicitly in its own build manifest and artifact metadata.

Provide both macOS architecture artifacts and a universal CLI artifact. Universal
packaging combines the two native binaries; it is not a separate Rust target.
Additional targets such as Linux musl may be added without substituting for this matrix.

## 4. Portable orchestration and repository structure

Use a Cargo workspace with independently testable document/editor, format and machine-
code components, thin terminal/platform adapters, and a Rust `xtask` command package.
Keep build orchestration portable across Windows, macOS and Unix environments.

- Put filesystem operations, manifests, archive assembly and checksums in Rust tooling.
- Use small platform scripts only where an external platform tool requires them.
- Provide a single documented entry point for checks, target builds and packaging.
- Commit the application lockfile and use locked dependency resolution in CI/releases.
- Pin the Rust toolchain and document the minimum supported Rust version.
- Record native library/toolchain requirements per backend and per target.
- Select dependencies with the complete host matrix and WebAssembly boundary in mind.
- Separate compilation, packaging, signing, validation and publication steps.
- Do not make ordinary local builds depend on signing credentials or hosted services.

Implemented command surface:

```text
cargo xtask check
cargo xtask build --target <rust-triple>
cargo xtask targets
cargo xtask inspect --target <triple> --artifact <path> --commit <full-sha>
cargo xtask validate-evidence --target <triple> --artifact <path> --commit <full-sha> --evidence <json>
cargo xtask package --target <triple> --artifact <path> --commit <full-sha> --evidence <json> --archive <tar.gz>
cargo xtask verify-package --target <triple> --artifact <path> --commit <full-sha> --evidence <json> --archive <tar.gz>
```

The Cargo alias itself uses locked resolution. `check` validates the manifest,
formatting, workspace Clippy with denied warnings, workspace tests, and the offline
fuzz corpus replay. `build` selects the declared package, release profile, lockfile,
explicit target, and reviewed `build.environment` values. The macOS rows apply
`MACOSX_DEPLOYMENT_TARGET=15.0`; arbitrary environment injection is rejected.
The WebAssembly target selects `hiewbie-core` only and emits a limitation notice.
Rust 1.101.0 is the pinned development and release toolchain for every target.
The workspace MSRV is 1.101. [ADR 0003](adr/0003-build-targets.md).

The native packager writes a tar.gz archive for Unix targets and a ZIP archive
for Windows, as the manifest's artifact names declare. It requires matching
successful inspection for the exact binary and commit. It writes the inspected
executable, installation notes, locked sources, dependency notices and a
per-file SHA-256 manifest. Both formats sort their entries, fix timestamps at
1980-01-01, and record mode 755 for the executable and 644 for other files. Archive
verification requires matching minimum-runtime evidence and compares the entire
tarball with the deterministic package regenerated from those inputs.

Native packages and the browser archive take their dependency notices from one
collector, `cargo xtask notices --package <name> --target <triple> --output
<directory>`. It resolves the locked graph offline, so run `cargo fetch
--locked` first; `scripts/build_web.py` does this itself. It walks the locked, target-filtered graph of `hiewbie` or
`hiewbie-web`, including build edges and excluding dev edges.
`notices/inventory.json` records each package's license expression, locked
source, upstream source revision, and retained notice files. A vendored path
package outside the workspace, currently Crossterm, records `path+vendor/...`
as its source and the revision from its `UPSTREAM.md`, and the package carries
that statement with the license. Packaging fails when a package has no notice
file, a vendored package names no single upstream revision, or a notice file is
missing, empty, or absent from the inventory. The Rust standard-library and
native code-page notices are required in every package.

Packages carry one executable or WebAssembly module, the bundled fonts in the
browser archive, and text. A manifest row may also name helpers in
`build.helpers`. Both Windows x64 and ARM64 archives carry `hiewbie-hem-host.exe`, the
32-bit process that runs original HEM modules
([ADR 0012](adr/0012-windows-hem-helper.md)). Packaging requires it as
`--helper`, checks that it is a 32-bit x86 executable that imports no Visual C++
redistributable DLL, adds its locked `i686-pc-windows-msvc` dependency graph to
the notice inventory, and records its size and digest in `package.json`. Any
other binary member, and any file named like a
HIEW distribution file (`hiew*.exe`, `.hlp`, `.ini`, `.xlt`, `.ord`, `.chm`,
`.key`, or `*.hem`), fails packaging. `cargo xtask check` applies the same name
check to every tracked file.

The macOS, GNU/Linux, and FreeBSD rows also carry
`hiewbie-hem-portable-host`, built for the same target as the editor. Packaging
requires it as `--helper`, verifies that its executable header matches the
package target, includes the helper's complete locked dependency graph and
retained Apache-2.0 notices, and records its size and digest in `package.json`.
The signed macOS flow signs and notarizes the editor and helper separately;
the universal candidate must preserve the tested arm64 and x86_64 slices of
both executables. Runtime verification extracts them together and requires the
editor to report the restricted portable backend as `limited`. The GNU/Linux
and FreeBSD minimum-runtime guests also start the helper through the editor's
typed protocol and require a stable rejection of an unqualified generated
module. These guests have no per-module results for the public corpus
from #609. The Windows ARM64 job replays XorBlock and PeEntryPointHere
through the packaged editor and native helper (ADR 0012). The
[browser candidate](#9-webassembly-deliverable) uses a separate worker.
The host supplies the original modules for each test. The archives
exclude the original files. See #517 for the wider frontend work.

`cargo xtask verify-release` checks one assembled release candidate against
the manifest; [section 10](#10-delivery-phases-and-release-gates) describes it.

The manifest should be the shared source of truth for target names, artifact names,
build expectations and release completeness checks. Do not duplicate divergent lists
across workflows, packaging scripts and download documentation.

## 5. Compilation and runtime validation

A successful cross-compilation proves that an artifact builds, not that it runs.
Each target must separately record compilation and runtime-validation results.

| Validation class | Required evidence |
| --- | --- |
| Native | Run the executable and applicable tests on the named OS/CPU |
| Virtual machine | Run inside the stated guest OS; record guest architecture/version |
| Emulated | Run under a named emulator; retain that distinction in results |
| Cross-built only | Inspect executable format/architecture; mark runtime unverified |
| Browser | Exercise the shipped WASM application in a real browser test harness |

Each target in [build/targets.json](../build/targets.json) selects
`runtime.minimum_class`, the weakest class its minimum-runtime record may have.
`validate-evidence`, `package` and `verify-release` reject a weaker record.

| Targets | Selected class | How the minimum runs |
| --- | --- | --- |
| Both macOS architectures | virtual-machine | Signed packages on GitHub's macOS 15 runners, which are virtual machines |
| Both Windows architectures | virtual-machine | Hyper-V isolated build 17763 for x64; the hosted ARM64 runner, a VM, for build 26200 |
| Linux x64, FreeBSD x64 | virtual-machine | QEMU with KVM on the CPU of GitHub's x64 runner |
| Linux ARM64 | emulated, plus a hardware replay | QEMU TCG for the 5.15 kernel floor; the same archive also runs on an `ubuntu-22.04-arm` runner, a VM with kernel 6.8 |
| Linux RISC-V, FreeBSD ARM64 | emulated | QEMU TCG |
| Browser | browser | Chrome |

The owner decided on 2026-12-19 that the release runs natively wherever
possible. GitHub's x64 Linux runners expose `/dev/kvm`; its ARM64 runners do
not. A probe on 2026-12-19 found no `/dev/kvm` and "kvm: HYP mode not
available" on both `ubuntu-22.04-arm` and `ubuntu-24.04-arm`. A guest of an
ARM64 floor therefore cannot run on hardware there, and no hosted runner exists
for RISC-V or FreeBSD ARM64. Linux ARM64 has a hosted runner of its selected
release but not of its kernel floor: `runtime.hardware_replay` requires a second
run of the exact archive on `ubuntu-22.04-arm`, at least as a virtual machine,
with Ubuntu 22.04 and glibc 2.35. That runner's kernel is 6.8, so only the
emulated guest covers the 5.15 floor.

The macOS replays record the class from `kern.hv_vmm_present` and log the CPU
name in `host.txt`. GitHub's hosted macOS runners report a hypervisor, so they
record `virtual-machine`, as the hosted Windows runners do. A bare-metal Mac
would record `native`, which the gate also accepts.

The owner accepted these limits of TERM-001 and TEST-006 on 2026-12-19, until
hardware exists:

- RISC-V and FreeBSD ARM64 run only under QEMU emulation.
- The Linux ARM64 5.15 kernel floor runs only under QEMU emulation. On
  hardware, the archive runs only on the hosted VM with kernel 6.8.
- The macOS 15 minimum and Intel runs use GitHub's hosted VMs. The
  ARM64 editor and the ARM64 slice of the universal archive also passed
  [on a physical Mac with macOS 27.2.1](evidence/main-candidate.md#additional-tests-of-downloaded-packages)
  on 2026-12-20. There is no self-hosted Mac runner.

Native desktop coverage must include startup, version/help, terminal setup and cleanup,
opening a fixture, navigation, editing a copy, saving and reopening the saved result.
Automate terminal interactions using PTYs on Unix and appropriate Windows console
support. Test resize, Unicode paths, keyboard modifiers and restoration after errors.
Test both macOS architectures, rather than treating `lipo -info` as a runtime test.
The native CI jobs have a 45-minute limit for the build and PTY or ConPTY suite,
the Intel macOS job has 80 minutes, and the Windows jobs have 60. The x86_64 Linux job took 23 to 30
minutes in eleven runs up to December 22, 2026, and ran out of the previous
30-minute limit twice, the second time without a failed check. In 22 runs before
December 20, 2026, the x64 and ARM64 Windows jobs took up to 29 and 30 minutes
and ran out of the previous 30-minute limit 3 and 5 times, once after every test
had passed. On December 26, 2026, an ARM64 Windows job ran out of the next limit, 45
minutes, after its checks had passed, and other runs took 29 to 44 minutes. An Intel macOS job used 29 minutes 43 seconds of the previous
30-minute limit on December 8, 2026, and ran out of time two days later: its
workspace tests took 15 minutes and the PTY step was still running 14 minutes
later. Apple Silicon ran the same PTY step in 13 minutes. An x86_64 Linux run reached the
previous 15-minute job limit while the complete PTY replay was still running,
after every preceding qualification step had passed. On December 23, 2026, the
Intel macOS job took 51 to 56 minutes in three runs and ran out of the previous 60 minutes
in the next one, a few seconds before the end of its last check: 33 minutes for
the workspace checks and 23 for the PTY step. The PTY step now runs in two
processes (`--jobs 2`). Three days later the workspace checks took 44 minutes: the job
needed 49 to 58 minutes in four runs and ran out of the 60 minutes in the PTY step of
another one. CI prints the name and the time of each Unix PTY scenario
as it finishes.
An x86_64 Windows job reached the previous 15-minute limit during ConPTY after
the preceding tests and build passed. Its per-scenario deadline remains 90 seconds.
On December 10, 2026, an ARM64 Linux job finished in 14 minutes 53 seconds of
its previous 15-minute limit, with 9 minutes 21 seconds in the PTY step, and the
next run ran out of time in that step. The FreeBSD qualification jobs build the
release editor and its test programs for 10 minutes before the guest boots;
one finished in 17 minutes of the previous 20-minute limit and the next ran
out of time while the guest was booting. On December 22, 2026, an AArch64 job
ran out of the next limit, 35 minutes, after slow downloads for its toolchain
image. On December 29, an ARM64 job reached the 50-minute limit at guest
boot. The ARM64 job has 75 minutes, and the x64 job has 50 minutes.
[FreeBSD ARM64 run](https://github.com/stokaro/hiewbie/actions/runs/52557659957/job/162616279846).
Startup assertions wait for their observable editor frame when cooperative
metadata analysis outlives the first quiet terminal interval; silence alone is
not evidence that startup analysis has finished.
[Measured Intel macOS run](https://github.com/stokaro/hiewbie/actions/runs/48545630465/job/149149163536).
[Measured x86_64 Linux run](https://github.com/stokaro/hiewbie/actions/runs/47846712566/job/146724670552).

Cross-built RISC-V and FreeBSD artifacts need explicit runtime validation
on suitable hardware, VMs, or emulators. Each job records its actual runtime
class and leaves missing execution evidence incomplete.
Format/architecture inspection must reject a host binary packaged under a target name.

Both qualification builders carry the original Ubuntu-signed `InRelease`
files for `noble` and `noble-updates` in the
[build context](../build/ubuntu-snapshot/dists). They came from [Ubuntu Snapshot
20261129T100000Z](https://snapshot.ubuntu.com/ubuntu/20261129T100000Z/) and are
unchanged copies of the files already pinned by SHA-256. Before configuring
APT, the builder verifies each file against the pinned digest and the Ubuntu
archive keyring. The build context also carries the two compressed amd64
`noble-updates` package indexes under their published SHA-256 paths. The
`main` index was reconstructed from a verified build cache and matches the
compressed hash in `InRelease`. The `universe` index came from the snapshot.
APT checks the indexes against the signed metadata and verifies packages
against those indexes. The first APT invocation uses HTTPS with the CA bundle
mounted from a digest-pinned Alpine 3.25.0 build stage.
The same installation step installs Ubuntu's `ca-certificates` package for
subsequent connections. The Ubuntu archive, Ubuntu Snapshot, and the MIT mirror
can each supply verified indexes and packages. The archive is tried first;
Snapshot supplies a pinned package that `noble-updates` has since replaced,
and the MIT mirror is the last fallback. The MIT mirror stalled the FreeBSD
and RISC-V builder jobs on 2026-12-15. Each fallback to the next mirror uses
one APT retry, so the package installation allows eight retries. A transfer
that stalls mid-file does not trip APT's timeout,
so each package download pass is limited to five minutes, and up to two
more passes resume partial files. Ubuntu Ports supplies the RISC-V guest
packages. The build stops
if the expected release metadata, index, or exact package cannot be verified. Snapshot refreshes replace the release
metadata and the corresponding by-hash indexes together.

Each Dockerfile names its Ubuntu release and the image digest. A digest without
a tag made [Renovate](../renovate.json) propose the newest release, 26.04, whose
glibc is newer than the minimum of the archives. Renovate now updates only the
digest of the 22.04 image. The 24.04 images have to change together with the
snapshot: a newer base image contains packages that an older snapshot cannot
extend.

The builder context is the shared directory `build`. Use
`--file build/freebsd/Dockerfile build` or `--file build/riscv/Dockerfile build`
when invoking Docker.

### Identical images on every host

TEST-006 uses three [generated files](../build/host_inspection.py) with
[fixed input digests and entry bytes](../build/test_release_host_inspection.py).
The table gives the virtual address and corresponding file offset in hex.

| File | Entry VA | File offset | First eight bytes |
| --- | --- | --- | --- |
| PE32, x86 | 4011F0 | 3F0 | `B8 2A 00 00 00 C3 90 90` |
| Thin Mach-O, ARM64 | 100000100 | 100 | `40 05 80 52 C0 03 5F D6` |
| ELF64, x86-64 | 400080 | 80 | `B8 35 00 00 00 C3 90 90` |

The [Unix](../build/host-inspection.sh) and
[Windows](../scripts/windows_host_inspection.ps1) checks run `--headers`,
`--structures` and `--entry --dump` with the editor under test. They compare
every output line with the [expected report](../build/host-inspection.txt)
and verify that inspection leaves the inputs intact. The browser replay
compares all 100 header fields, the four records' locations, names, kinds
and status, and each entry address. It uses Goto to follow each VA and
checks the file offset and first eight bytes in Hex.

Every manifest target requires `host-inspection`. The two Chrome reports
must both list and pass it and the [shared P0 replay](evidence/shared-p0.md)
(`shared-p0`). Each universal macOS slice has its own
`host_inspection` result. The Windows promoter checks the result in the
matching prompt report. The Linux ARM64 hardware replay must include the
same check as the minimum guest. A run for a different build cannot supply
this evidence.

### Linux RISC-V release candidate

[The RISC-V workflow](../.github/workflows/riscv-release.yml) builds and tests an
exact Git checkout. The [builder image recipe](../build/riscv/Dockerfile) pins
Ubuntu x86_64, an Ubuntu snapshot, Rust 1.101.0, GCC 13.3, Binutils 2.42 and the
glibc 2.39 cross sysroot. A signed Ubuntu Noble ports index and
[guest input hashes](../build/riscv/guest-packages.sha256) identify the guest
kernel and guest test tools. The Ubuntu Base 24.04.5 image is also checksum
pinned. The workflow records the builder package inventory and exact versions
with each artifact. [Ubuntu Snapshot](https://snapshot.ubuntu.com/),
[Ubuntu Base 24.04](https://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/).

The qualifier checks the RISC-V ELF64 machine, LP64D ABI, dynamic loader and
required GLIBC symbols, then extracts the executable from the archive and runs
it in QEMU 8.2.2 full-system TCG with Ubuntu 24.04, Linux 6.8.0-31 and glibc 2.39.
Generated scenarios exercise help/version, x86 Code navigation, Hex and ASCII
saves, exact bytes after reopen and cancellation, PTY restoration, and reads
beyond 4 GiB in a sparse file. The test records the guest executable digest and
observed runtime versions. The workflow retains the tarball, its checksum, and
ABI and runtime evidence for the tested commit. Native hardware and the wider
large-file benchmark matrix remain unqualified. [QEMU virt machine](https://www.qemu.org/docs/master/system/riscv/virt.html).

### FreeBSD release candidates

The [FreeBSD workflow](../.github/workflows/freebsd-release.yml) links the editor
from a locked checkout with Clang/lld 18.1.3 and the compiler declared for
each target in the manifest. The official architecture-specific FreeBSD
14.5-RELEASE `base.txz` provides the target libraries and headers. The builder
checks the [sysroot and guest image hashes](../build/freebsd/inputs.sha256)
and records its installed tools. [x64 base manifest](https://download.freebsd.org/releases/amd64/14.5-RELEASE/MANIFEST),
[ARM64 base manifest](https://download.freebsd.org/releases/arm64/aarch64/14.5-RELEASE/MANIFEST),
[official FreeBSD CI guest images](https://www.freebsd.org/releases/14.5R/announce/).

Both qualifiers boot the official BASIC-CI guests in QEMU with networking
disabled. The x64 guest runs under KVM on the runner's CPU
(`HIEWBIE_QEMU_ACCEL=kvm` with `/dev/kvm` passed into the builder container)
and records the virtual-machine class. The ARM64 guest runs under full-system
TCG and uses the pinned QEMU UEFI firmware. A read-only ISO carries each exact tarball and its cross-built test
programs. The guest checks its kernel and userspace, the
executable digest, and version/help. It runs the portable core and native
persistence suites, the publication watch tests, and the editor's `file::`
save-fault tests. Both guests also run the native encoding and consumer
integration tests. Their logs report the size of the
[portable known-answer corpus](../tests/fixtures/native_encoding_golden.rs).
Each guest decodes AArch64 code and opens real FreeBSD PTYs for Code
navigation, save, reopen, discard, and sparse-file navigation. It uses
FreeBSD `stty -g` to check PTY restoration and verifies file bytes, ownership,
mode, and stable inode/mtime after cancel. The privileged fixture checks
refusal for visible system attributes. It also prepares a plain control,
a file with both user and hidden system attributes, and a system attribute
on a source for Save Copy As. An ordinary guest user runs the saves and the
privileged observer checks the resulting bytes and attributes. The ordinary
user's PTY cancels the metadata warning, saves a separate copy, then
explicitly accepts replacement. Both outputs must match the expected bytes.
Both guests use a
disposable vnode-backed GEOM memory disk for read access, advisory access,
competing-writer refusal, Files device selection, canceled edits, and exact
save and reopen. A read-only memory disk verifies write denial as an ordinary
guest user. The remaining file persistence and PTY tests run as that user.
The workflow retains the exact
tarball, locked notices, SHA-256, and build, ELF, and runtime reports. The
checks cover UFS in an x64 virtual machine and an emulated ARM64 guest.
Bare metal, other filesystems and physical terminals remain outside this evidence.
The [FreeBSD restart workflow](../.github/workflows/freebsd-restart-durability.yml)
uses the same builder image and the pinned x64 inputs, through
[`build/freebsd/inputs.sh`](../build/freebsd/inputs.sh), to cut power to the
guest during saves on UFS and ZFS, and on UFS mounted under another device
number after the first cut; see the
[restart qualification](adr/0001-document-storage.md#restart-qualification).
It runs for pull requests that change the file layer and on demand. The
release candidate does not require it.
FreeBSD and Ubuntu guests run all 26 [example extensions](../examples/plugins/README.md)
with the packaged editor. [`build/extension-check.sh`](../build/extension-check.sh)
compares the [expected report](../build/extension-check.txt) and checks that
the generated input files are unchanged before printing each complete HXE
artifact's SHA-256. Base64 text calls the decoder service. Names as a C header
checks its empty Names case. The CLI regression compares every reported name
and digest with the checkout, including the service. Chromium reports the
same identities and exercises a populated Names export.

Native Linux and macOS jobs run the examples against their debug build.
The two Windows jobs run the editor extracted from the tested ZIP after
matching its digest to inspection. Separate macOS jobs run
[`check_extensions.py`](../build/macos/check_extensions.py) on each native CPU.
They use the target manifest, native release build, inspection and thin archive
packager. Both extracted executables must match their inputs before replay.
These disposable archives have no Developer ID qualification. Only the signed
workflow verifies signing, notarization and the universal archive.

After the runtime marker, the driver requests an orderly guest poweroff and
still requires QEMU to exit successfully. The bounded shutdown grace is 30
seconds for x64 and 90 seconds for the slower full-system ARM64 TCG guest.

Before the first editor session the guest runs its test suites and every example
plugin. This phase has 120 seconds on x64 and 420 seconds in the emulated ARM64
guest. The driver prints how long it took.

## 6. FreeBSD ARM64 target toolchain

Rust 1.98.0 was the first stable release to distribute
`aarch64-unknown-freebsd` std. The pinned Rust 1.101.0 distribution includes
matching standard libraries for both FreeBSD architectures. Run
`cargo xtask build --target aarch64-unknown-freebsd` with the audited
Clang/lld wrapper and ARM64 sysroot.
[Rust 1.101.0 distribution manifest](https://static.rust-lang.org/dist/channel-rust-1.101.0.toml),
[decision and pinned inputs](adr/0003-build-targets.md#freebsd-arm64-compiler-and-standard-library).

## 7. Runtime baselines and artifact evidence

### Selected release intent

Schema **2** of [build/targets.json](../build/targets.json) selects the following
baselines. Every checked-in target and supplemental artifact keeps
`evidence_status: pending`. Actual runtime evidence belongs to a particular
commit and package digest. [#98](https://github.com/stokaro/hiewbie/issues/98)
requires this evidence for each release revision.

| Targets | Selected runtime intent | Selected build inputs / remaining qualification |
| --- | --- | --- |
| Both macOS architectures | macOS **15** | Rust 1.101.0, Apple clang and macOS SDK; `MACOSX_DEPLOYMENT_TARGET=15.0` is applied by `xtask build` and derived CI settings. Exact Xcode/SDK versions belong to build evidence. |
| Windows x64 MSVC | Windows **10 1809 / build 17763**, the API generation of Server 2019 | Record the Visual Studio 2022 or newer MSVC tools and Windows SDK used. Both Windows targets link the C runtime statically (`.cargo/config.toml`). Inspection rejects `vcruntime`, `msvcp` and related DLL imports. Run the 50 common scenarios, including Decode instruction-mask search, in the `Windows1809Minimum` raw ConPTY profile and the 21 shared P0 launches on the [final ZIP](#10-delivery-phases-and-release-gates). Current Windows runners also exercise bracketed paste because build 17763 consumes that framing before the application receives it. |
| Windows ARM64 MSVC | Windows **11 25H2 / build 26200**; runtime evidence records its reported NT kernel version as **10.0** | Native ARM64 MSVC toolchain, matching SDK, full ConPTY replay, Windows Terminal smoke, imports, and minimum-runtime evidence. |
| Linux x64 / ARM64 GNU | Ubuntu **22.04**, kernel **5.15**, glibc **2.35** | Matching GNU development sysroot. The [Jammy guest replay](evidence/linux-gnu-minimum.md) records package qualification for both architectures at one source revision. The release candidate boots the x64 guest under KVM and the ARM64 guest under TCG, and replays the ARM64 archive on an `ubuntu-22.04-arm` runner. |
| Linux RISC-V GNU | Ubuntu **24.04**, kernel **6.8**, glibc **2.39** | Pinned GNU cross-linker and matching RISC-V sysroot. Per-commit QEMU evidence comes from the RISC-V workflow in section 5. |
| Both FreeBSD architectures | FreeBSD **14.5-RELEASE** | Architecture-specific sysroots and QEMU guests in section 5: KVM for x64, TCG for ARM64. Rust 1.101.0 for both CPUs. |
| Browser/WASM | **Google Chrome 120.0.6099.109 on Linux x64**; Rust 1.101.0 default Wasm feature set plus DOM keyboard and local File/Blob import/download | The same clean-checkout release-candidate ZIP is exercised in current Chrome and pinned Chrome for Testing 120. Other browser families and host environments are not release-qualified. See the [verified release](evidence/main-candidate.md#published-files). |

hiewbie supports only hosts that their vendor still supports. The vendor
sources below were checked on **2026-12-21**. Recheck them for each release
and move any floor that has expired. The [package report](evidence/main-candidate.md#execution-by-artifact)
identifies the versions that actually ran the editor.

| Floor | Supported by its vendor | Until |
| --- | --- | --- |
| macOS 15 | Apple released [macOS Sequoia 15.8.4](https://support.apple.com/en-us/150145) on 2026-12-14. See the [security release history][Apple security]. | Not announced |
| Windows build 17763 | [Windows 10 Enterprise LTSC 2019][LTSC 2019] and [Windows Server 2019][Server 2019]. Other editions of Windows 10 1809 are out of support. | 2029-01-09 |
| Windows 11 build 26200 | [Windows 11 25H2][Windows 11 releases]: Home and Pro, then Enterprise and Education | 2027-10-12, 2028-10-10 |
| Ubuntu 22.04 | [Standard security maintenance][Ubuntu releases] | 2027-05 |
| Ubuntu 24.04 | [Standard security maintenance][Ubuntu releases] | 2029-05 |
| FreeBSD 14.5 | [releng/14.5][FreeBSD support] | 2027-06-30 |

The Windows ARM64 floor was build 22000 (21H2) until December 2026. That release left
support in October 2024, and no hosted runner has it. Build 26200 is the oldest build
of the hosted ARM64 runner. Windows 11 24H2 (build 26100) has the same monthly updates
as 25H2, but no replay ran on it, so it is not a supported floor. When GitHub updates the
runner image, the floor needs a new decision.

The [Rust 1.101.0 platform table][Rust targets] gives compiler target floors;
application dependencies and APIs can impose newer requirements. The chosen
macOS floor applies to both universal inputs and follows the documented
[deployment-target/SDK controls][Rust macOS]. The Windows floor accounts for
[ConPTY availability][ConPTY] and the [MSVC toolchain contract][Rust Windows].
The Linux selections use [Ubuntu 22.04 release facts][Ubuntu 22.04], the
[24.04 kernel selection][Ubuntu 24.04 kernel] and its [glibc package][Ubuntu glibc].
FreeBSD 14.5 is a selected release from the [release inventory][FreeBSD releases]
and [support schedule][FreeBSD support]; Rust/std acquisition still follows the
[pinned compiler's FreeBSD rules][Rust FreeBSD].

The browser feature baseline is deliberately more specific than “WebAssembly
1.0”: Rust 1.101.0 defaults include `multivalue`, `mutable-globals`,
`reference-types`, `sign-ext`, `nontrapping-fptoint`, and `bulk-memory`
([pinned target documentation][Rust WASM]). The frontend additionally
needs DOM keyboard events and the [File/Blob/slice/read and blob-URL
contracts][File API]. The target manifest stores Chrome 120.0.6099.109 as the
selected minimum. This is a deliberately bounded Google Chrome on Linux x64
support claim, not evidence for Chromium derivatives, Firefox, Safari, mobile,
or a different host. Expanding that claim requires another named minimum run.

Every target records compiler/MSRV, linker/sysroot selection, native-library
requirements, input-provenance obligations, required runtime scenarios and source
links. A pending sysroot digest or runner image does not become a pinned input
merely because its description is present. Build producers record the actual
versions and immutable input identities before claiming artifact evidence.

### Capabilities and download metadata

`cargo xtask targets` validates and emits the one operational target manifest.
CI and packaging use that output. Match each [published archive](https://github.com/stokaro/hiewbie/releases/tag/v0.1.0)
to the manifest at its tag. Validation preserves all ten
required targets, Windows ZIP / Unix tar.gz formats, and the required universal
macOS archive with both inputs. The specification's required matrix is retained
as a regression contract.

Capability profiles list **requirements**, including unfinished stories. Each ID
is checked against the [shared production registry](capabilities.md), with
decoding, text assembly, references, symbols, extensions and devices independently
represented. Browser native-device unavailability is explicit. The application
reports current implementation availability through `--capabilities [--json]`.
Neither a capability requirement nor a usable compiled-core descriptor proves
that a particular target artifact was built or executed. Per-artifact compiled
and runtime-tested capability IDs belong in the records below; an unavailable
or unknown implementation cannot be promoted by writing its ID into evidence.

### Metadata inspection

After building from an identified source commit, retain the exact executable and
run (replace the placeholders with the actual target, path and full Git SHA):

```sh
cargo xtask inspect --target x86_64-unknown-linux-gnu --artifact target/release/hiewbie --commit FULL_40_CHARACTER_SHA > inspection.json
```

The command hashes the artifact with streaming SHA-256, reads checked binary
headers and invokes an available metadata tool. It **never executes the supplied
artifact** and never calls `ldd`.

| Artifact | Current inspection hook | Scope and limits |
| --- | --- | --- |
| GNU Linux / FreeBSD ELF64 | `readelf` or `llvm-readelf` | Machine/type/OSABI, interpreter, DT_NEEDED and GLIBC version requirements. Linux and FreeBSD cannot qualify each other merely because the CPU matches. Static, sectionless or other-libc cases without recoverable ABI evidence remain unsupported. |
| Thin macOS Mach-O | `otool -l` | Executable kind, CPU, macOS platform/deployment commands and dylib dependencies. iOS/tvOS/watchOS, conflicting deployment commands, and a higher deployment floor cannot qualify. The macOS candidate workflow combines inspected inputs with `lipo` and runs both universal slices on the selected minimum. |
| Windows PE32+ | `llvm-readobj --file-headers --coff-imports` | Executable kind, machine, subsystem version and DLL imports. DLLs do not qualify as the CLI. PE metadata cannot itself prove MSVC provenance or minimum Windows API availability. |
| WASM | [Module inspector](#browser-module-inspection) for the extracted web ZIP | Validates both complete modules against the selected WebAssembly features and worker imports. The native metadata command on its own recognizes only the header. |

Tool output is bounded to **2 MiB** and each invocation to **20 seconds**. Errors
and timeouts terminate the child. Missing tools, unsupported metadata and target
mismatch have explicit JSON diagnostics and a failing exit status. An observed
GLIBC or Mach-O deployment requirement above the selected floor also fails.
`compatible-observed-metadata` means only that the inspected ABI fields fit;
`unknown` retains unresolved minimum-runtime questions. Neither result means the
program has run. PE and FreeBSD can have complete metadata inspection with an
unknown minimum-runtime verdict.

The report binds target, declared source commit, artifact size and digest to its
baseline ID, parsed facts and bounded tool output. The artifact is hashed again
after inspection to detect changes. SHA-256 identifies the bytes; the command's
`--commit` argument is a **producer declaration**, not a proof that arbitrary
bytes were compiled from that revision. Build evidence must originate from a
controlled checkout of that exact commit, with its dirty-tree policy and actual
compiler/linker/sysroot inputs recorded in the build log.

### Attaching and validating evidence

An artifact evidence envelope has this schema (all nested records carry the
same full `identity` object):

| Field / record | Required contents |
| --- | --- |
| Envelope | `schema_version: 1`, `identity`, `state`, optional `build`, `inspection`, `runtime` |
| Identity | `target`, full lowercase `source_commit`, lowercase 64-digit `sha256`, exact `size` |
| Build | `identity`, exact `compiler`, executed `command` array, `inputs` with `rustc`, `linker`, `sysroot` provenance, `compiled_capabilities`, `log_ref`, `passed` |
| Inspection | The complete JSON object emitted by `xtask inspect`; do not reconstruct its parsed fields by hand |
| Runtime | `identity`, `baseline_id`, `environment`, completed `checks`, `verified_capabilities`, `minimum_runtime_tested`, `log_ref`, `passed` |
| Runtime environment | `class` (`native`, `virtual-machine`, `emulated`, `browser`), `system`, `machine`, numeric `versions`, exercised `features`, descriptive runner/VM/emulator/browser details |

`devices.raw` is eligible for artifact evidence on Linux, macOS, Windows,
and FreeBSD because the native frontend provides those adapters. Browser
artifacts cannot claim it. The Windows producer records it as verified after
the native physical-disk and locked-volume replays pass.

`state` is one of `proposed`, `built`, `inspected`, `runtime-verified`. Each
successive state requires its corresponding successful results; absence of a
result never becomes success. A newer-runner result can be attached while the
state remains `inspected`, but cannot set `minimum_runtime_tested: true`. That
flag requires every selected version component at the selected major/minor
floor (patch suffixes are allowed) and the selected feature set. Thus running
with glibc 2.40 does not prove the 2.35 minimum. The web archive uses
its [own inspection and runtime records](#browser-module-inspection).
The Chrome runs identify both the exact browser versions and the tested
archive. The native metadata command cannot promote a browser result.

A concrete pending envelope can be produced from an actual inspection without
inventing build or runtime results:

```python
import json
from pathlib import Path

inspection = json.loads(Path("inspection.json").read_text())
report = {
    "schema_version": 1,
    "identity": inspection["identity"],
    "state": "proposed",
    "build": None,
    "inspection": inspection,
    "runtime": None,
}
Path("artifact-evidence.json").write_text(json.dumps(report, indent=2) + "\n")
```

Attach actual build/runtime records from the named producers as available, then:

```sh
cargo xtask validate-evidence --target x86_64-unknown-linux-gnu --artifact target/release/hiewbie --commit FULL_40_CHARACTER_SHA --evidence artifact-evidence.json
```

Validation compares every record with the supplied artifact's actual digest,
size, target and requested commit. It checks the baseline ID, compiler, scenario
coverage, capability claims and minimum-runtime context. Recorded tool arguments
are allowlisted; ABI fields are reparsed from the bounded raw output and checked
against the structured fields and actual binary header. Altering a GLIBC floor
in JSON while retaining different tool output is rejected. Failed, unsupported,
stale or incomplete records cannot qualify a successful state.

This is consistency validation for **trusted producer logs**, not cryptographic
attestation or automatic authentication of a CI URL. It does not execute commands
stored in JSON. `verify-release` applies the same validation to every packaged
artifact of a candidate, together with universal inputs, notices, runtime
environments and the asset inventory (section 10). Feature coverage remains a
separate part of #98. The checked-in manifest stays pending rather than embedding
stale success from one developer machine.

[Rust targets]: https://github.com/rust-lang/rust/blob/1.101.0/src/doc/rustc/src/platform-support.md
[Apple security]: https://support.apple.com/en-us/100100
[LTSC 2019]: https://learn.microsoft.com/en-us/lifecycle/products/windows-10-enterprise-ltsc-2019
[Server 2019]: https://learn.microsoft.com/en-us/lifecycle/products/windows-server-2019
[Windows 11 releases]: https://learn.microsoft.com/en-us/windows/release-health/windows11-release-information
[Ubuntu releases]: https://ubuntu.com/about/release-cycle
[Rust macOS]: https://github.com/rust-lang/rust/blob/1.101.0/src/doc/rustc/src/platform-support/apple-darwin.md
[Rust Windows]: https://github.com/rust-lang/rust/blob/1.101.0/src/doc/rustc/src/platform-support/windows-msvc.md
[Rust FreeBSD]: https://github.com/rust-lang/rust/blob/1.101.0/src/doc/rustc/src/platform-support/freebsd.md
[Rust WASM]: https://github.com/rust-lang/rust/blob/1.101.0/src/doc/rustc/src/platform-support/wasm32-unknown-unknown.md
[ConPTY]: https://learn.microsoft.com/en-us/windows/console/createpseudoconsole
[Ubuntu 22.04]: https://discourse.ubuntu.com/t/jammy-jellyfish-release-notes/24668/1
[Ubuntu 24.04 kernel]: https://discourse.ubuntu.com/t/introducing-kernel-6-8-for-the-24-04-noble-numbat-release/41958
[Ubuntu glibc]: https://packages.ubuntu.com/noble/libc6
[FreeBSD releases]: https://www.freebsd.org/releases/
[FreeBSD support]: https://www.freebsd.org/security/
[File API]: https://www.w3.org/TR/FileAPI/

## 8. Terminal-first release artifacts

The primary deliverable is a usable terminal command, without a GUI runtime prerequisite.
Package the executable, license information, concise usage instructions and any required
runtime components. Document installation onto `PATH` and clean uninstallation.

- macOS: architecture-specific portable archives plus a universal CLI archive.
- Windows: x64 and ARM64 portable ZIPs; installer/package-manager support may follow.
- Linux: portable archives for x86_64, ARM64 and RISC-V; deb/rpm packaging as appropriate.
- FreeBSD: separate x86_64 and ARM64 portable archives with runtime requirements.
- Web: a self-contained static-site archive with the usable browser terminal adapter.

ArtCraft's DMGs, desktop launchers, GUI font bundles and application menus need not be
copied into a terminal editor. Preserve OS/CPU coverage while adapting packaging to
the actual application. Signing must report its real state; unsigned local and
pull-request builds remain buildable without credentials and must never be
described as signed. macOS signing candidates require Developer ID signing and
Accepted notarization. Missing secrets, the wrong team, rejected submissions,
and changed signed bytes fail the job.

### Signed macOS candidates

The [macOS candidate workflow](../.github/workflows/macos-release.yml) runs by manual
dispatch and as a part of the [release candidate](#release-candidates), which also runs
for `v<workspace version>` tags. The existing **Rust** workflow's
`macos_signing` input also calls it from the selected branch, which permits testing
the first signing change before the new workflow reaches `main`. With that input,
the run builds macOS candidates only; ordinary Rust CI remains unchanged.
Pull requests run the signing helper's offline regressions and receive no signing
secrets. The signing jobs accept manual/tag events in `stokaro/hiewbie` only.

The two jobs that exercise the universal package each have 35 minutes.
The [verification driver](../build/macos/candidate.py) allows the PTY
command 30 minutes. Checkout, archive and signature checks, and uploading
the evidence also take time. One [Intel replay](https://github.com/stokaro/hiewbie/actions/runs/50357389024/job/155371850481)
finished in 19 minutes 48 seconds under the former 20-minute job limit.
The action and cancellation deadlines inside the PTY suite are unchanged.
Both architectures must finish the full replay and supply their own report.

Configure these organization or repository Actions secrets:

| Secret | Value |
| --- | --- |
| `APPLE_CERTIFICATE_BASE64` | Base64 of the Developer ID Application `.p12`, including its private key |
| `APPLE_CERTIFICATE_PASSWORD` | Password protecting that `.p12` |
| `APPLE_SIGNING_IDENTITY` | Full Developer ID Application identity or its certificate SHA-1 |
| `APPLE_TEAM_ID` | Expected ten-character Apple team ID |
| `APPLE_API_KEY` | Contents of the App Store Connect team API `.p8` key |
| `APPLE_API_KEY_ID` | API key ID |
| `APPLE_API_ISSUER_ID` | Team API key issuer UUID |

Each architecture is compiled on its native runner, with the compiler and runner
read from `build/targets.json`. The macOS helper records the source commit, Rust,
Xcode, SDK identity, deployment target, and build log. A separate step imports the
certificate into a temporary keychain, signs with Hardened Runtime and a secure
timestamp, verifies the expected team, and submits a temporary ZIP to Apple.
The job saves the submission ID before waiting up to 60 minutes; the Python
command limit is 61 minutes. Native jobs allow 100 minutes for build, signing,
and packaging, and the universal job allows 80 minutes. Only an `Accepted`
response permits packaging. Slow submissions retain their ID and diagnostics
for `notarytool info`/`log`; a timeout is an incomplete candidate. Apple continues
processing the uploaded submission after the local wait times out. The failure
reports the submission ID and Apple's timeout message, without automatically
creating another submission.

The helper adds its temporary keychain to the existing user search list so
`codesign` can resolve the imported identity. It saves that list before changing
it, restores the original list, and deletes the private key files and keychain
on success and failure; an `always()` step repeats cleanup after interruption.
Secrets are scoped to the signing step and removed from child process
environments. Apple's `notarytool` requires a regular API key file and rejects
`/dev/stdin`. The helper creates the `.p8` staging file atomically with mode `0600`
inside its private `0700` directory, imports it with `notarytool store-credentials`
into the encrypted temporary keychain, and immediately unlinks it in a `finally`
block. This bounded staging is the only plaintext file use. Submit, wait, and
log operations use `--keychain-profile` with the explicit temporary keychain;
no plaintext key remains while notarization waits. Import failure or SIGTERM
also removes staging. Commands receive closed stdin so an unexpected credential
prompt cannot hang the job. The temporary `.p12` retains its password encryption.
No private material is included in artifact paths. The helper uses subprocess
argument arrays and does not print credential-bearing commands. The staging
remains visible to security review; no scanner exclusion or dismissal is applied.

`xtask inspect` and `xtask package` consume the final signed executable. The
archive and SHA-256 sidecar are created only after notarization. The workflow
extracts each archive, checks every packaged file against `package.json`, checks
that its executable is exactly the notarized one, verifies its signature, and
runs help/version/capability output and the existing Unix PTY suite on the
runner's own CPU architecture, without Rosetta. The runners have the selected
macOS floor, so this replay also writes the minimum-runtime evidence of each
thin package. The runners are virtual machines, and the evidence records that
class.

The macOS floor is macOS 15. It was macOS 11.0 until December 2026. No macOS 11
host was available for either architecture. Apple's virtualization framework
starts guests at macOS 12 on Apple Silicon. GitHub's standard hosted runners no
longer include macOS 11, and `macos-15-intel` is the oldest standard Intel
image. An untested floor cannot be claimed, so the floor follows the oldest
native hosts that run both architectures. When GitHub retires those images, the
floor needs a new decision.

The verifier checks the actual macOS version against `build/targets.json`,
rejects Intel runs under Rosetta, and runs the same packaged CLI and PTY suite.
It accepts any update of the selected release: since macOS 11, the major number
names the release and the minor numbers are its updates. The report records
the exact version that ran. Earlier 15.x updates are not exercised individually.
`validate-evidence`, `package` and `verify-release` apply the same rule to the
thin and universal records, so the hosted runners' 15.8.3 and 15.7.9 count
for the 15.0 floor and 14.x or 16.x do not.
The universal verification job repeats its checks with `--minimum-runtime` on
both runners. To qualify a thin candidate or another host, use a checkout at the
package's source commit, copy the complete candidate artifact directory to a
native macOS 15 host, and use Python 3.10 or later.
[Apple's Rosetta detection documentation](https://developer.apple.com/documentation/apple-silicon/about-the-rosetta-translation-environment)

```sh
python3 build/macos/candidate.py verify --minimum-runtime --target "$target" --out "$candidate_dir"
```

Keep `runtime-$target-minimum` with the original archive. It contains the PTY
log and a summary tied to the exact archive and executable digests. A thin
candidate also produces `runtime-verified.json` for `xtask validate-evidence`
and `xtask verify-package`. Check both native architecture reports for the same
universal archive.

The universal job combines those two inputs with Apple's `lipo`, signs and
notarizes the resulting universal executable, and writes the required universal
archive. Before signing, each slice that `lipo -thin` extracts must equal its
tested, notarized input byte for byte. Signing the universal file replaces each
slice's signature, so after signing the job removes the signature from a copy
of each slice and of each input and requires equal digests. It then runs
`cargo xtask inspect` on each signed slice as its own target and keeps the
reports in `slices/`. The archive's `package.json` records each input's digest
without a signature, its signed slice digest, and the inspection status. Its
small platform packager keeps the union of both input notice sets, separate
dependency inventories and inspection records, and a fresh file manifest.
Both native runner architectures then extract and exercise that same universal
archive, and each first repeats the slice check for its own architecture. A
successful ARM64 run cannot substitute for the Intel run.

Apple does not support stapling a ticket to a bare CLI or ZIP. These candidates
retain the Accepted submission and exact signed digest; the helper does not use
`stapler` or an app-bundle-only Gatekeeper assessment. The first Gatekeeper ticket
lookup can require a network connection. See Apple's
[notarization workflow](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow)
and [manual code signing guidance](https://developer.apple.com/documentation/security/creating-distribution-signed-code-for-macos).

Artifacts are named `hiewbie-macos-<triple>` and `hiewbie-universal-macos` in
Actions; each contains the tarball, sidecar checksum, and evidence. The universal
native checks run once on each macOS floor runner with `--minimum-runtime`
and produce separate `universal-runtime-<triple>` artifacts that contain
`runtime-<triple>-minimum`. The macOS signing workflow has read-only
repository permissions. The [publication job](#automatic-publication-on-a-version-tag)
also requires Windows, Linux, FreeBSD, Web and a complete candidate that
passes `verify-release`.

Run the signing regressions without Apple credentials or macOS:

```sh
python3 -m unittest discover -s build/macos -p 'test_*.py' -v
```

### Additional replay on a second Mac

Use the [supplemental verifier](../build/macos/replay_release.py) to test
the downloaded universal package on another macOS version. Start with a
trusted clean checkout of the candidate commit and the complete assets and
evidence from the same run. Use the architecture of the native Python
process. On Apple Silicon run this command from the checkout.

```sh
python3 build/macos/replay_release.py --target aarch64-apple-darwin \
  --assets ../hiewbie-release-candidate/assets \
  --evidence ../hiewbie-release-candidate/evidence \
  --out ../mac-replay
```

On Intel select `x86_64-apple-darwin`. Rosetta cannot qualify that target.
To test a candidate that predates the script, invoke the script from a
newer trusted checkout with `--checkout PATH` pointing to the candidate
checkout. The candidate's own `cargo xtask verify-release`, host inspection
and PTY tests run against that revision. Use a new output directory outside
the release inputs.

The script requires a passing release report, copies the native and
universal archives to private temporary storage, and verifies both digests
before using their contents. For the editor and portable HEM helper it
checks the exact signed inputs and slices, verifies both programs' signatures
and compares complete copies of the corresponding input and slice after
removing their signatures on this Mac. The signing and minimum-runtime jobs
still require their original digest checks.

The extra comparison matters when the host changes. In the
[two-candidate comparison](https://github.com/stokaro/hiewbie/issues/1129),
three of eight copies produced a different digest on macOS 27.2.1 than on
the signing host. All eight input and slice pairs agreed when compared on
one host. The extra replay never trims either file or accepts a partial
match. It exercises Help, version, capabilities, TEST-006 and the full PTY
suite, then records the actual OS version, host class and both archive
digests in `supplemental.json`. This file always sets
`minimum_runtime_tested` to `false`. Both minimum-runtime reports remain
mandatory even if this replay passes.

## 9. WebAssembly deliverable

Web support must produce a usable browser application, not merely a successful core
library compilation. Implement a browser terminal adapter around the same command and
document model, with keyboard navigation, local-file import, editing and file export.
Keep native terminal/file APIs behind adapters so they do not leak into the portable core.

Document browser capability limits explicitly: native raw-device access and arbitrary
filesystem access cannot be assumed. Confirm which disassembly/assembly backends work
in WASM, and test that advertised operations preserve the expected semantics.
The native terminal application remains the primary experience on desktop systems.

Build a development browser archive with the pinned toolchain:

```sh
rustup target add wasm32-unknown-unknown
python3 scripts/build_web.py
node scripts/web_smoke.mjs dist/hiewbie-web.zip google-chrome
```

A release candidate has stricter provenance. It must come from a clean,
identified checkout and records `release-candidate` in `build-info.json`:

```sh
python3 scripts/build_web.py --channel release-candidate
python3 scripts/qualify_browser_archive.py \
  --archive dist/hiewbie-web.zip \
  --browser google-chrome \
  --output dist/browser-current.json \
  --screenshot dist/browser-current.png
```

The zip contains the same-origin static assets, WebAssembly module, and locked
dependency notices. Extract the archive and serve its root over HTTP using
the [browser instructions](../web/README.md). The Chromium smoke test serves
the actual archive. It withholds the first response for `build-info.json`
until the editor opens the ELF sample in Hex and displays the HXE picker.
The response must update original HEM availability in the open panel.
On a startup timeout the log includes the page state, requests, server
responses and resource sizes received by Chromium.
The test also opens a generated local binary, follows a decoded branch,
edits and downloads the patched copy, and reads a generated Blob beyond 4 GiB.
The suite also exercises insertion, deletion, and block copying with exact
exported-byte comparisons. It asserts that runtime requests remain packaged
same-origin assets or local Blob downloads. Browser CI checks the standard
archive on the runner's current Chrome. F11 must keep the original HEM picker
disabled and run the compiled `int3-to-nop.hxe` example without requesting
either HEM asset.

The release matrix uses the opt-in `--legacy-hem` archive. CI runs its exact
bytes first on the runner's current Chrome and then on the SHA-256-pinned
Chrome for Testing 120.0.6099.109. Both runs require the pinned XorBlock and
PeEntryPointHere inputs. The same Wasm edit plugin must work when the server
omits cross-origin isolation and after an HTTP 503 stops the HEM worker in
the current document. Hosting preserves the archive's explicit `legacy_hem`
flag in `build-info.json`. Both hosting and qualification reject mismatches
between that flag and the two worker assets.

Each run retains a JSON record with the archive digest,
source commit, browser version, host, locale, fixture digest, scenario outcomes,
log digest, duration, and screenshot. A failed or unfinished replay also prints
the last 80 lines of its log in the job output. The installed current Chrome
keeps its default process sandbox. The unprivileged runner cannot install the
SUID helper from the extracted Chrome for Testing archive, so only the pinned-minimum replay
passes an explicit `--disable-browser-sandbox` qualification option and records
that disposition in JSON. Runner isolation is the process-security boundary for
that replay; browser web security and CSP enforcement remain enabled. The
[browser version qualification record](evidence/browser-version-qualification.md)
defines the shared native/browser comparison and unsupported environments.
#294 tracks browser command reachability, and #98 tracks aggregation of this
qualified browser artifact with the complete required release matrix.

### Browser module inspection

After checking the archive inventory, inspect both modules from the same
ZIP used by the two Chrome runs. The [web workflow](../.github/workflows/web.yml)
does this in the packaging step. To replay it locally, use the checkout
containing the [inspector](../crates/hiewbie-core/examples/inspect_web_modules.rs).
Use the verified web ZIP as `$archive` and an empty directory as `$site`.

```sh
unzip -q "$archive" hiewbie_web.wasm hiewbie_hem_browser.wasm -d "$site"
cargo test --locked -p hiewbie-core --example inspect_web_modules
cargo run --locked -p hiewbie-core --example inspect_web_modules -- "$site"
```

The inspector prints the module names, SHA-256 digests and import counts.
It reads up to 64 MiB per module and rejects larger files. It validates
the complete code against WebAssembly MVP plus the six features listed
in the target manifest. It requires the exact function names, namespace,
parameter types and return types supplied by the [editor worker](../web/worker.mjs)
and [HEM worker](../web/hem-worker.mjs). Unexpected, duplicate or missing
imports fail the check. Repeat on the downloaded release and compare both
digests with the candidate. Keep the two Chrome replays for actual worker
execution, DOM events, file operations and downloads.

### Hosted development editor

`online.hiewbie.com` serves this repository's accepted `main` build through
the `hiewbie-online` Cloudflare Worker. The same Worker
serves the [documentation](site/README.md) on `docs.hiewbie.com`. It is a development
build, independent of the marketing site in `stokaro/hiewbie.com`. This deployment does not publish a release or change the required
native/browser target matrix.

The hosting build uses `scripts/build_web.py` and its complete archive, including
the MIT license and locked dependency notices. `scripts/build_online.py` extracts
that archive into `dist/online`, validates the required files and Cloudflare's
per-asset size limit, and extends the archive's existing `build-info.json` with
SHA-256 digests of the archive and WebAssembly module. The shared
`scripts/web_build_info.py` supplies the exact source commit, source branch,
development channel, and pinned Rust version for both packages. Cloudflare's
injected commit SHA and the archive's source commit must agree with the checkout
before the hosted build can publish. Manual Workers Builds have also supplied the
branch name in `WORKERS_CI_COMMIT_SHA`; this is accepted only when it exactly
matches `WORKERS_CI_BRANCH` and a validated explicit `refs/remotes/origin/<branch>`
or `refs/heads/<branch>` resolves to the checkout commit. At least one reference
must exist, and both must agree if both exist. Full commit SHAs still require
exact equality; missing, invalid, or conflicting references fail the build.
Identity validation runs before Cargo compilation and is checked again when the
archive is staged. Published metadata always records the full checkout SHA.

`scripts/build_online.sh` also builds the documentation, and `build_online.py` puts
it into `dist/online/docs`. One deployment publishes both, so the version `edge` of
the documentation describes the editor beside it.
`docs/site/scripts/versions.mjs` adds the site of every public stable release from its tag, except versions
listed in `docs/site/excluded-releases.json`. A missing release tag or failed
build stops publication. The version picker links to edge and latest.
`online-worker.mjs` chooses the site by the host name:

| Request | Answer |
| --- | --- |
| `docs.hiewbie.com/` | The home page, one for all versions |
| `docs.hiewbie.com/edge/<path>` | The page for `main`, or the page 404 of the documentation |
| `docs.hiewbie.com/v0.2.0/<path>` | The documentation built from that release tag, including tagged Markdown for pre-Starlight releases |
| `docs.hiewbie.com/latest/<path>` | The pages of the newest included stable release under their canonical URLs |
| `docs.hiewbie.com/<path>` | A redirect to `/edge/<path>`, for a path without a version |
| `online.hiewbie.com/docs/<path>` | A redirect to `docs.hiewbie.com/<path>` |
| `online.hiewbie.com/<path>` | The editor |

The documentation has its own origin because its theme needs inline scripts, which
the content policy of the editor forbids. A Preview has one host name and shows only
the editor. `wrangler.jsonc` lists both custom domains, and the first deployment
creates the DNS record of a new one in the zone `hiewbie.com`.

```sh
npm ci
npm run build:online
npm run check:online
```

`build:online` installs the toolchain named in `rust-toolchain.toml` (currently
1.101.0) with `wasm32-unknown-unknown`, then builds and stages the archive. On the
Cloudflare Linux x86_64 image it can bootstrap rustup using the same pinned
installer and SHA-256 as the native cross-build recipes. On other local hosts,
install rustup first. It also fetches the release tags for the versions of the
documentation, and in a full clone it leaves the history as it is. No Cloudflare
credentials are needed to build or check.

`check:online` verifies archive staging, source identity, static asset references,
the actual compiled WASM command catalog, and the hosting Worker contract for both
host names. It
then runs the complete existing `scripts/web_smoke.mjs` harness on the exact
archive, including local-file import, editing, and exact patched downloads.
`scripts/smoke_online.mjs` uses pinned `@sparticuz/chromium` 158.0.1. Its
temporary launcher adds only the container sandbox and shared-memory flags;
browser web security and CSP enforcement remain enabled. The ordinary
`Packaged editor in Chromium` GitHub job continues using its installed Chrome.
The production workflow validates that all three deployment credentials
are present before installing Node dependencies or building the payload. This
preflight performs no Cloudflare request and never prints credential values.

Cloudflare's Git connection supplies source to Workers Builds, but its automatic
production and Preview branch triggers must be disabled after this workflow is
enabled. GitHub calls the authenticated Workers Builds API only for an accepted
event and pins both the branch and exact commit. Repository secrets
`CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` authorize that narrow API
call. `CLOUDFLARE_PREVIEW_TRIGGER_ID` and
`CLOUDFLARE_PRODUCTION_TRIGGER_ID` select separately configured Cloudflare
triggers whose commands create a Preview or deploy production, respectively.
The token is limited to the account that owns `hiewbie-online` and to Workers
Builds operations. The deployment workflow has these entry points:

| Event | Result |
| --- | --- |
| Same-repository PR targeting `main` gains `wasm-deploy` | Run the ordinary unprivileged browser gate again; after it succeeds, the trusted default-branch workflow asks Cloudflare to build the exact tested PR branch and commit with the Preview trigger. |
| A labeled PR is synchronized or reopened | Run the browser gate and, after success, trigger a new Preview build for that exact branch and commit while the label remains. |
| `workflow_dispatch` selected on `main` | Build and test the exact `main` checkout in GitHub, then ask Cloudflare to build and deploy that exact commit with the production trigger. |
| Documentation site succeeds on a push to `main` | Build and check the current `main` checkout and publish the documentation and editor. |
| Release candidate succeeds for a newly published stable tag | Check the public release and tag commit, then publish the versioned documentation and editor from `main`. |
| Unlabeled PR, fork PR, failed check, or manual dispatch from another ref | No deployment. |

Concurrency is scoped to the jobs that can deploy. The Preview job groups
requests by PR number. The production job has its own group, so a new request waits for the current production deployment and its public inventory check.

GitHub's public-repository policy blocks `pull_request_target` by default. The
Preview path therefore uses privilege separation: a `pull_request` run performs
the browser build and Chromium smoke test without deployment credentials, then
a `workflow_run` job loaded from the default branch performs the narrow
credentialed action. Adding `wasm-deploy` requests a fresh unprivileged browser
run, so applying the label after an earlier run has finished still produces an
eligible completion event.

The privileged Preview job checks out only the trusted default branch and uses
the GitHub API to require an open same-repository PR targeting `main`, the
`wasm-deploy` label, and an exact match between the current PR head and the SHA
tested by the completed browser run. It never checks out, executes, caches,
uploads, downloads, or otherwise transfers PR content; Cloudflare fetches the
named commit through its repository connection. The `wasm-deploy` label
therefore controls Preview cost without granting PR code access to credentials
or crossing an artifact trust boundary. Automatic production jobs use the same build and smoke checks as manual dispatch. GitHub's ordinary browser CI continues to test every PR and `main` push.
It cancels a superseded run for the same PR or branch; only a terminal run for
the exact current head counts as evidence. A canceled superseded SHA is not a
pass for that SHA.

Wrangler is pinned in `package.json` and `package-lock.json`; `wrangler.jsonc`
owns the Worker name, assets binding, Preview configuration, and custom domain.
The Cloudflare trigger configurations use the repository's pinned build,
Preview, and deploy commands. Preview responses serve with
`X-Robots-Tag: noindex`; a Preview does not replace production. The trigger API
returns a build UUID, which the workflow records without printing credentials.

The edge Worker redirects production HTTP to HTTPS and streams static files.
The browser's dedicated `worker.mjs` runs WASM and reads the selected local File;
the edge accepts only GET and HEAD and has no file-upload API. WASM is served as
`application/wasm`, JavaScript modules use a JavaScript MIME type, and missing
assets remain 404 responses. CSP permits same-origin modules and workers plus
`wasm-unsafe-eval`; it does not permit general JavaScript eval. The same CSP is
sent on the dedicated worker script, which has its own execution context.

One directive differs there. `connect-src` is `'self'` for pages and every other file,
and `worker.mjs` also gets `https:` and `http:` on `localhost` and `127.0.0.1`. An
extension can ask to send a request to a server that its manifest names, and the worker
sends it after the user allowed it. The policy cannot know which extension a user loads,
so it cannot list the servers; the editor checks the server, see
[ADR 0008](adr/0008-wasm-plugin-runtime.md#requests). The script has no other request than
the one for its own WASM file.

Fixed asset filenames revalidate through ETags instead of using an immutable
browser cache. Deployments use one Worker version at 100%; revalidation does not
pin separate requests to one version during deployment propagation. After a
deployment, check a fresh page on the actual preview or production hostname:
the WASM and module MIME types, the CSP of the page and of `worker.mjs`, `build-info.json` source SHA, local-file open,
mode switching, one edit and exact patched download, and absence of file uploads.
The original file must remain unchanged. Preserve that distinction between a
hosted development build and a qualified browser release.

Hosting references: [Workers Builds configuration][online-builds],
[Workers Builds API][online-builds-api],
[Worker Previews in GitHub Actions][online-preview-actions],
[Wrangler Worker commands][online-wrangler], [build limits][online-build-limits],
[static asset headers][online-headers], [platform limits][online-limits], and
[version skew][online-version-skew]. Release-only promotion can be configured
separately when release distribution is implemented. Production is manual and
does not follow a Git push.

[online-builds]: https://developers.cloudflare.com/workers/ci-cd/builds/configuration/
[online-builds-api]: https://developers.cloudflare.com/workers/ci-cd/builds/api-reference/
[online-preview-actions]: https://developers.cloudflare.com/workers/previews/examples/#github-actions
[online-wrangler]: https://developers.cloudflare.com/workers/wrangler/commands/workers/
[online-build-limits]: https://developers.cloudflare.com/workers/ci-cd/builds/limits-and-pricing/
[online-headers]: https://developers.cloudflare.com/workers/static-assets/headers/
[online-limits]: https://developers.cloudflare.com/workers/platform/limits/
[online-version-skew]: https://developers.cloudflare.com/workers/versions-and-deployments/version-skew/

## 10. Delivery phases and release gates

Implement the native macOS experience early, alongside shared-core and desktop CI.
Extend the same system to the full native matrix and the browser adapter in tracked
implementation phases. Sequencing does not remove any row from the required matrix.
Early alpha releases may identify incomplete coverage; they must not claim full parity.

Before a release claiming the complete platform matrix is published:

- Build every required target from the same identified commit and locked dependency set.
- Validate artifact names, executable formats, architecture and version metadata.
- Record runtime evidence and any approved qualification for each target separately.
- Produce and verify SHA-256 checksums for every distributed artifact.
- Include hiewbie's MIT license and all required dependency/upstream notices.
- Fail completeness checks if an expected artifact or required validation is absent.
- Treat skipped, cancelled or unavailable jobs as incomplete, never implicit success.
- Verify the published asset list against the manifest after upload.

`cargo xtask verify-release --commit FULL_SHA --assets DIR --evidence DIR`
applies these rules to one assembled candidate. Run it from a clean checkout of
the candidate commit: it rebuilds each native package from that checkout's
notices, license and lockfile.

- The asset directory must hold exactly the required manifest assets, named
  from their templates with the workspace version, and a `SHA256SUMS` file in
  `sha256sum` format that lists each asset once. A missing, extra or
  non-regular file, or a digest mismatch, fails the gate.
- Each native archive may contain only the files its `package.json` records,
  with their sizes, digests and modes, and must record this version, commit,
  target and runtime baseline. The evidence directory must hold
  `<triple>.json`, runtime-verified with a passing minimum-runtime result for
  the same executable whose class is at least the target's `minimum_class`.
  A target with `hardware_replay` also needs `hardware-replay/<triple>.json`
  from [`build/linux/hardware_replay.py`](../build/linux/hardware_replay.py):
  a passing run of this archive and executable at this commit on the named
  runner, at least as the named class, with the named floor versions and every
  required check. The packager then regenerates the archive from the
  extracted executable, any helper its manifest row names, and that evidence
  and requires identical bytes, so every `verify-package` check applies,
  including notices and the binary header.
- Each Windows ZIP also requires a passing `windows-archive/<triple>.json`
  from the [extracted replay](../scripts/windows_archive_replay.ps1).
  It identifies the source commit, version, ZIP, editor, helper, native
  machine and minimum Windows build. The verifier requires the 50 common
  prompt scenarios by name, six more VT scenarios on ARM64, the 21 shared
  P0 launches, the image checks and the helper edit. Repeating a scenario
  does not cover a missing one.
  Repackaging changes the ZIP digest and requires a new run even when
  both executables stay identical.
- The universal macOS archive must combine exactly the manifest's inputs.
  The editor and portable HEM helper must each match their corresponding
  native package inputs. Each signed program must contain exactly one slice
  per required CPU, with a matching digest and a complete inspection recorded
  at signing. Either program can list the CPUs in either order.
  `universal-apple-darwin/<triple>.json` must be the `runtime.json` of a passing
  universal replay on the selected minimum macOS for this archive, and its
  `helper_sha256` must be the digest of the archive's portable HEM helper.
- The browser archive must be a `release-candidate` build of this commit with
  `legacy_hem` enabled. The [browser contract](../build/browser-replay.json)
  lists the required site files, notices and checks. Both Wasm modules need a
  valid header. Each package notice must belong to exactly one package.
  The [producer test](../scripts/test_qualify_browser_archive.py) compares
  these lists with the packaging and replay code.
- Both `browser-current.json` and `browser-minimum.json` must identify
  the exact archive, build metadata, file counts and fixture scripts in
  the checkout. The current run uses the installed Google Chrome above
  the selected minimum with its default sandbox. The minimum run uses the
  exact pinned version. Both run on Linux x64 and need matching HEM inputs,
  passing editor and HEM runs and all required scenario results.
  The gate trusts the producer to select the current installed browser.

After upload, run the same command on the downloaded assets (`gh release
download TAG --dir DIR`) to verify the published inventory. Like
`validate-evidence`, the gate trusts producer records and is not an
attestation. Archive readers bound entry counts and
expanded size, accept only regular files and reject paths that leave the
archive.

### Documentation of a release

The **WASM deployment** workflow runs after **Release candidate** completes a
version-tag build and verifies the published downloads. It checks that GitHub
serves a stable release for that exact tag, packages the documentation for all
included releases, and waits for the matching version inventory to be served
at [docs.hiewbie.com](https://docs.hiewbie.com/). Documentation checks on `main`
also trigger publication, and a manual dispatch can retry publication.

### Checking the published release

Start in a clean checkout of the tagged commit. Set `evidence` to the
absolute path of the candidate's evidence directory. Keep the download
separate from the original archives. Resolve the tag independently because
the release metadata can name a branch.

```sh
set -e
repo=stokaro/hiewbie
tag=v0.1.0
work=$(mktemp -d)
commit=$(gh api "repos/$repo/commits/$tag" --jq .sha)
test "$commit" = "$(git rev-parse HEAD)"
gh release download "$tag" --repo "$repo" --dir "$work/assets"
gh api "repos/$repo/releases/tags/$tag" > "$work/release.json"
cargo xtask verify-release --commit "$commit" --assets "$work/assets" \
    --evidence "$evidence" > "$work/downloaded.json"
```

In the checkout containing the [report](evidence/main-candidate.md) for
that commit, keep the same shell variables and run

```sh
python3 scripts/check_parity_inventory.py --verify-replay-links \
    --candidate-report "$work/downloaded.json" \
    --published-release "$work/release.json" "$commit"
archive="$work/assets/hiewbie-${tag#v}-web.zip"
site="$work/modules"
mkdir "$site"
unzip -q "$archive" hiewbie_web.wasm hiewbie_hem_browser.wasm -d "$site"
cargo run --locked -p hiewbie-core --example inspect_web_modules -- "$site"
```

Compare the two printed module digests with the [browser inspection](evidence/main-candidate.md#browser-module-inspection).
The inventory compares the full verification result with the saved report.
It requires a stable release with a publication timestamp. It checks the
release URL, tag, resolved commit and each uploaded asset's name, size,
digest and download URL.
The checksum block in the report
must preserve the exact bytes of `SHA256SUMS`, including order and final
newline. The inventory reads local files. It relies on the preceding
download and verification for the archive contents.

### Release candidates

The [release candidate workflow](../.github/workflows/release-candidate.yml) produces the
two directories for one commit and runs the gate on them. Start it on `main`, or push a
`v<workspace version>` tag, after all runs of that commit are green.

```text
green runs of the commit ──┬─ Rust ──> Windows executables ──> replay on build 17763 ─┐
                           ├─ Web, RISC-V, FreeBSD: tested archives ──────────────────┤
                           ├─ Fuzz, large files, restart durability ─────────────────┤
                           └─ Terminal applications and transports ──────────────────┼─> verify-release
sign and notarize macOS ──────> replay on macOS 15 ───────────────────────────────────┤
build Linux x64 and ARM64 ────> Ubuntu 22.04 guests: x64 KVM, ARM64 TCG ──────────────┤
                                └─> ARM64 archive on an ubuntu-22.04-arm runner ──────┘
```

[`build/release_candidate.py`](../build/release_candidate.py) selects the runs. It takes
only completed `push` and `workflow_dispatch` runs of this repository at the exact
commit. Each required job and its qualifying steps must occur once and finish
successfully. Extra successful jobs are allowed. Only the optional signing job
of the Rust workflow may finish as skipped. The candidate reuses the tested
archives byte for byte.

The selector derives the native and compile-only Rust jobs and FreeBSD guest
versions from [the target manifest](../build/targets.json). It checks the
platform-specific replays, both browser versions, the RISC-V guest, the native
and WebAssembly corpus runs, the large-file budgets and all three restart
guests (ext4, XFS and Btrfs). Keep the job and step names in the selector in
sync with the workflows. The release-candidate tests exercise omissions,
duplicates, skipped checks and incomplete runs before packaging.

The [terminal workflow](../.github/workflows/terminal-applications.yml) must
pass on that same commit. The selector checks both architectures for each
of four jobs. Terminal.app and iTerm2 share a job on macOS. Kitty runs on
Linux, and Windows Terminal runs on Windows. The transport job covers tmux,
SSH and SSH to tmux on Linux. Each job must run its replay step successfully.
These checks qualify application input and restoration (UX-FRM-08).
On December 29, 2026, the Windows x64 job reached its 40-minute limit twice
while compiling the release-mode console tests. The x64 job has 60 minutes
for compilation and the required replay.
[Windows Terminal x64 run](https://github.com/stokaro/hiewbie/actions/runs/52567573441/job/162678132545).
Extracted package tests qualify the distributed bytes separately.

The terminal workflow filters paths on pushes to `main`. If no run exists for
the candidate, dispatch **Terminal applications** on `main` while it points
at the intended commit. Check the revision and all eight jobs before starting
**Release candidate**. A run on an earlier commit cannot qualify the candidate.

The FreeBSD run boots its x64 guest under KVM. The Linux job boots its x64
guest under KVM and its ARM64 guest under TCG, then replays the ARM64 archive
on an `ubuntu-22.04-arm` runner and uploads `hardware-replay-<triple>`, which
the assembler places in `evidence/hardware-replay/`.
The workflow downloads the exact browser and RISC-V artifacts by name into
their own directories. The assembler reads the qualified archives and evidence
from those directories, including when a producer run has only one artifact.

The Windows x64 executable runs the console scenarios again in a Hyper-V
isolated Windows Server 2019 container. Before creating either x64 container,
the workflow [checks the Windows Docker engine](../build/release_candidate.py)
in the hosted runner's context. A runner can begin work before the engine
opens its named pipe. Only the read-only version request can repeat, for
up to 60 seconds. A non-Windows server or an unavailable engine fails
the job. Container creation, the executable replay and the ZIP replay
still run once. The hosted ARM64 runner already has
the selected build, so its first replay can supply the minimum evidence.
Promotion removes transient paths from the build inputs. Because those
inputs appear in `package.json`, the release workflow builds both final
ZIPs from the promoted records, editor and HEM helper on the assembly host.

The workflow extracts each final ZIP on its own minimum build. A native
x64 process on 17763 and a native ARM64 process on 26200 run inside
Windows VMs. Each checks version and Help, runs a generated i686 HEM
fixture through the packaged helper and verifies all 256 source and
output bytes. The extracted editor inspects the three TEST-006 images
and repeats the console profile with the [P0 sessions](evidence/shared-p0.md).
The assembler copies the tested ZIPs unchanged. The separate
`windows-11-arm` job in the Rust workflow takes the initial ARM64 ZIP and
the test DLL as distinct artifacts. The
[packaged HEM replay](adr/0012-windows-hem-helper.md#packaged-windows-arm64-replay)
checks the fixture and the original XorBlock and PeEntryPointHere modules,
then retains `hem-originals-aarch64-pc-windows-msvc` with only `report.json`.
This job runs outside signing and publication. A missing package, a different
commit, an unrecognized VM or a failed replay blocks qualification.

The verified `hiewbie-release-candidate` artifact contains the assets,
runtime evidence and the gate's JSON report. A manual run stops here.
A new version tag also starts [publication](#automatic-publication-on-a-version-tag).

[Run 50378645827](https://github.com/stokaro/hiewbie/actions/runs/50378645827) of
commit `f47dfe24` is the first candidate that the gate accepted (attempt 2; attempt 1
stopped when checkout got HTTP 503 from GitHub). It was dispatched on the
`ci/release-candidate-98` branch of #925 after the seven producer workflows had passed
there for the same commit. #925 was then squash-merged, so main holds the same changes
under another commit. Earlier runs stopped at the RISC-V layout (48948985181), the
reservation cleanup on build 17763 (50345424604) and the universal helper digest
(50357389024).

The [main run at `fff50707`](https://github.com/stokaro/hiewbie/actions/runs/50644035550)
passed before terminal applications became a required producer.
At [`0f484e99`](https://github.com/stokaro/hiewbie/commit/0f484e99d9594ddadeaf4b4800e584021334b5ef), the
[candidate workflow](https://github.com/stokaro/hiewbie/actions/runs/50674727236) used eight
required producers. The [release workflow](https://github.com/stokaro/hiewbie/actions/runs/50889067572)
used eight fresh runs at `8026a710`. The [archive report](evidence/main-candidate.md)
covers candidate assembly and verification of the published files. Every
new release revision requires its own runs.

### Nightly builds

The prerelease [`nightly`](https://github.com/stokaro/hiewbie/releases/tag/nightly) is always the newest checked
state of `main`. It has a flow of its own and does not touch a version tag or a version release. There
is no separate documentation for it: the site has the versions of the releases and the one of `main`.

The [workflow](../.github/workflows/nightly.yml) starts every night at 01:17 UTC and on request.

```text
main ── nightly.py start ── newest commit with all checks of a release
                                │ the published one: stop
                                ▼
         branch nightly-build ── release-candidate.yml ── gate ── nightly.py publish
                                                           │         │
                                                  failed: stop       ▼
                                                              prerelease nightly
```

- `start` goes back from the head of `main`, up to 40 commits, to the first one for which
  [`release_candidate.py`](../build/release_candidate.py) finds a green run of every workflow that a
  release needs. When that commit is already published, nothing is built.
- On `main` the [checks of the terminal applications](../.github/workflows/terminal-applications.yml) start only
  after a change of the terminal. When a commit has every other check and no run of this one, `start` runs
  it on the branch `nightly-build` and waits. The build stops when it fails.
- When newer commits exist and none of them can be built, the run stays green and has a warning with the reason.
- A workflow can only start on a branch or a tag. `start` therefore puts the branch `nightly-build` on the
  commit and starts the workflow there. The build is the [release candidate](#release-candidates), with
  signed and notarized macOS archives, the replays on the oldest supported systems and `verify-release`.
- [`publish`](../scripts/nightly.py) takes the exact files that passed the gate. It gives them names with
  `nightly` in place of the version, uploads all of them beside the old ones, compares the digests, and only
  then replaces one file after the other. A link to a file is gone for a moment at most. A failure before
  that leaves the published build as it is.
- GitHub refuses a branch or a tag on a commit whose workflow files differ from those of `main`, so
  such a commit waits for the next night.
- Nightly displays the workspace version. The comparison in its notes starts at the latest
  published stable tag, even while the next version is being prepared.
  `hiewbie --version` and the information panel have the first ten
  digits of the commit behind it. A release workflow passes the commit to the compiler in
  `HIEWBIE_COMMIT`, and the replays of the archives compare it. A build without this variable shows the version
  alone. `README.txt` and `package.json` in each native archive have the complete commit.

A push to `main` does not cancel the checks of the push before it. Otherwise a day with many merges would
have no commit with a complete set of checks.

### Automatic publication on a version tag

After all required workflows pass on the release commit, push a new stable
tag `vMAJOR.MINOR.PATCH` matching the version in `Cargo.toml`. A pull request
runs the tests. A manual run qualifies a candidate without publishing it.
The new-tag path in the [release workflow](../.github/workflows/release-candidate.yml)
qualifies the tagged commit and publishes that run's verified files.

Write the user-facing changes in `docs/releases/MAJOR.MINOR.PATCH.md` before tagging.
The publisher includes the matching file from the tagged checkout above the commit and
verification details. When the file is absent, it keeps the standard verification details.
The installation page for a release points to that tag's archives and checksums. The
main documentation links to the latest stable release.

1. The assembly job passes the immutable artifact ID and the SHA-256 of
   `verification.json` to the two downstream jobs. Both download that same
   artifact. The tag must still resolve to the checked-out commit.
2. Only the publication job receives `contents: write`. The
   [publisher](../scripts/publish_release.py) checks the source, version,
   report, manifest and every file before creating a draft for the existing
   tag. It uploads the required archives and `SHA256SUMS`, downloads the
   draft assets and compares every length and digest. It checks the draft
   and tag again before making the release public.
3. A separate read-only runner downloads the public assets into an empty
   directory. It checks the release metadata and bytes, repeats
   `cargo xtask verify-release` using the original evidence and requires a
   byte-for-byte match with the assembly report.

If the connection drops, rerun the failed job in the same tag run. An
unchanged draft owned by the workflow with the same report digest can
receive missing files. An existing public release must already match.
The publisher stops on an edited draft, a changed tag or an unexpected
asset. It never replaces or deletes an asset. If the read-only check fails,
the release is already public. Inspect the failure and rerun that check
against the original package set.

[Version 0.1.0](evidence/main-candidate.md#published-files) predates this
automation. Its published archives came from the verified main candidate.

## 11. Reuse and source references

GridCraft declares `MIT OR Apache-2.0` and supplies an MIT license. Its own applicable
code/scripts may be adapted under the MIT option while retaining required notices.
At the inspected snapshot, `craft-common-actions` has no top-level license file and
GitHub reports no detected license. Do not assume an MIT grant for copying that code.
Write independent orchestration or reuse explicitly licensed app-local material.
**No upstream ArtCraft code has been copied.** The workspace, `xtask`, and CI
are independently written implementations of this target contract.

- [GridCraft workspace and license declaration](https://github.com/storytold/gridcraft/blob/97f2754c1ddf4caddff865015563d7f342b34c52/Cargo.toml)
- [GridCraft MIT license](https://github.com/storytold/gridcraft/blob/97f2754c1ddf4caddff865015563d7f342b34c52/LICENSE-MIT)
- [GridCraft release caller](https://github.com/storytold/gridcraft/blob/97f2754c1ddf4caddff865015563d7f342b34c52/.github/workflows/release.yml)
- [Shared release matrix and toolchain reference](https://github.com/storytold/craft-common-actions/blob/3fe7aa009c15e57932497b5e6d00bf20f781e5ec/.github/workflows/release.yml)
- [Published GridCraft v0.19.1 artifacts](https://github.com/storytold/gridcraft/releases/tag/v0.19.1)
- [GridCraft macOS packaging](https://github.com/storytold/gridcraft/blob/97f2754c1ddf4caddff865015563d7f342b34c52/packaging/macos/package.sh)
- [GridCraft Linux packaging](https://github.com/storytold/gridcraft/blob/97f2754c1ddf4caddff865015563d7f342b34c52/packaging/linux/package.sh)
- [GridCraft FreeBSD packaging](https://github.com/storytold/gridcraft/blob/97f2754c1ddf4caddff865015563d7f342b34c52/packaging/freebsd/package.sh)
- [GridCraft Web packaging](https://github.com/storytold/gridcraft/blob/97f2754c1ddf4caddff865015563d7f342b34c52/packaging/web/package.sh)
- [Shared workflow repository at the inspected commit](https://github.com/storytold/craft-common-actions/tree/3fe7aa009c15e57932497b5e6d00bf20f781e5ec)

## Portable extension artifacts

Portable extensions use one binary `.hxe` on every target in the existing
release matrix. Packaging does not introduce a platform-specific plugin ABI.
See [ADR 0014](adr/0014-single-file-hxe.md) for the file/identity contract and
[the command reference](commands.md#portable-extensions) for installation.
The source-installable [`hxe` utility](hxe.md) provides packing, extraction,
static validation, inspection and SHA-256 comparison without the editor:

```sh
cargo install --locked --path crates/hiewbie-hxe
hxe info examples/plugins/block-sum/block-sum.hxe --json
hxe validate examples/plugins/block-sum/block-sum.hxe
```

`cargo run --locked -p hiewbie-hxe -- ...` runs it from a checkout.
`cargo xtask extension ...` delegates to the same command implementation, and
`inspect` remains an alias of `info`. Native workspace CI includes the utility's
process-level tests; non-Wasm cross-target jobs check its compilation. The required
host matrix, editor release archives and per-commit platform evidence requirements
remain unchanged; adding this source
install path does not publish prebuilt utility releases.

```sh
examples/plugins/build.sh
examples/plugins/build.sh --check
cargo xtask extension info examples/plugins/block-sum/block-sum.hxe --json
```

The first command compiles all 30 example guests to intermediates under
`target/example-plugins`, then uses the shared Rust packer to combine each with
its `.manifest` source, with `--force` explicitly authorizing replacement of
checked-in artifacts. The three key maps are packed without a guest module.
The check invokes `pack --check` against the checked-in `.hxe` files and verifies
current documentation and recording hashes. It still compiles guest intermediates
but does not rewrite artifact outputs or source manifests. Run compiler
optimizers/stripping before this packaging step; post-package tooling must
explicitly preserve `hiewbie.manifest` and the final
artifact must be validated again. Install, publish, and copy only `.hxe` files.

The check also rebuilds every package of `plugins/`, such as the
[instruction set plugins](../plugins/riscv/README.md), and compares each byte for byte.
Then it runs `sh plugins/test.sh`, the tests of every plugin that is not a member of
the workspace and so has its own lockfile. A new plugin needs no change of the
workflow for either. The Wasm compile job runs the check. The job also tests and rebuilds the
[NES cartridge plugin](../plugins/nes-cartridge/README.md) and compares its complete
package with `pack --check`. The native NES CLI, terminal and browser tests exercise
the packaged plugin on generated cartridges. The plugin is distributed separately
from the 30 example extensions.
The job also rebuilds the [microcode plugin](../plugins/microcode/README.md) and
compares its package. `sh plugins/build.sh NAME [--check]` does this for one plugin.
It calls the compiler through `plugins/stable-rustc.sh`, because Cargo puts the
absolute path of a crate that several plugins share into the hash of its symbols.
Without that the folder of the checkout would change the bytes of the package.

Native guest acceptance (`build/extension-check.sh`) and packaged browser smoke
report the SHA-256 of the entire final artifact, so metadata differences are
visible in cross-host evidence. `--run-extension` and `--extension-service`
consume the same single-file format. Demo recording is documented in
[plugin-demos.md](plugin-demos.md); changing metadata requires regenerating the
recording evidence as well as the packaged file. Historical reports remain
records of their named commits and are not rewritten to claim new executions.
