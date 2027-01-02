# Dependency and license inventory

Review date: 2026-11-28. This inventory covers the native editor, portable analysis
core, and workspace tools at the versions resolved in [Cargo.lock](../Cargo.lock).
The review used the exact downloaded package manifests, their shipped license
files, and their `.cargo_vcs_info.json` provenance records. Registry checksums in
the lockfile identify the package archives; upstream revisions below are the
revisions reported by those archives.

The fuzz targets and some experiments are packages of their own that use `hiewbie-core` by
its path, and each has a `Cargo.lock`. Renovate updates only the lock file of the workspace.
After an update of a dependency of the core, bring the others to the same version in the
same pull request, or their builds stop at `--locked`:

```sh
git grep -l 'name = "yaxpeax-arch"' -- '*/Cargo.lock' | while read -r lock; do
  cargo update --manifest-path "${lock%.lock}.toml" -p yaxpeax-arch --precise 0.3.4
done
```

The review covers the examined package sources and notices. Cargo retrieves
the packages from the registry except for the pinned
[Crossterm source and key-report extension](../vendor/crossterm/UPSTREAM.md).
The separately retained agent skills have their own provenance and
notices in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md).

## HIEW state import

The native CLI uses [brieflz 0.2.0](https://docs.rs/brieflz/0.2.0/brieflz/)
solely to decompress the legacy save-state payload. The registry archive
reports [revision `43790540b793c461a6141dc2cc250294a805a1cf`](https://github.com/hey-jj/brieflz/tree/43790540b793c461a6141dc2cc250294a805a1cf).
Its `LICENSE` carries the Zlib license and covers the Rust implementation and
the original BriefLZ codec. The native package notice collector takes that
file from the registry archive. The codec has no runtime dependencies or
native build step. The importer uses the bounded decoder after validating
the measured session size and compressed length.

## Dependency boundaries

| Workspace component | Third-party dependency boundary |
| --- | --- |
| `hiewbie-core` | Three exact-pinned Rust dependencies provide instruction interpretation: `iced-x86`, `yaxpeax-arm`, and `yaxpeax-arch`. Serde serializes the shared capability contract. `regex-lite` runs the regular expressions of the [file type rules](#regular-expressions-of-the-file-type-rules). The document model, bounded executable readers, address mapping, and application commands are hiewbie code. No native filesystem, terminal adapter, or C engine enters this crate. |
| `hiewbie` | Ratatui/Crossterm provide terminal rendering and input; `tempfile`, `same-file`, and target-specific platform helpers support native persistence. `time` formats Files timestamps; Serde JSON emits the core capability report. ureq sends the [HTTP requests of extensions](#http-requests-of-extensions). Otherwise the editor uses only the loopback interface, for a [shared session](commands.md#share-a-session) whose token comes from `getrandom`. The application depends on the local MIT-licensed `hiewbie-core`. |
| `hiewbie-web` | The Wasm worker and its native tests use the locked Serde, Serde JSON and SHA-256 crates plus the [Text layout dependencies](#browser-text-layout). The worker uses local core and plugin crates. |
| `hiewbie-plugin` | Wasmi 2.0.6 validates and interprets WebAssembly analysis modules. It uses `hiewbie-core` for the list of commands a view row may name and the input a manifest declares. The native editor and the browser adapter depend on this crate; the portable core does not. |
| `hiewbie-hem-portable` | Interprets x86 PE32 HEM modules in a child host on macOS, GNU/Linux and FreeBSD and a separate worker in the `--legacy-hem` browser archive. The ordinary editor library and portable core do not depend on retrowin32. |
| `xtask` | Serde and Serde JSON read and validate the checked-in target manifest and per-build evidence. The core capability catalog validates backend claims; SHA-256 identifies inspected artifacts. Packaging uses a separate compression/archive dependency graph and identifies the exact locked sources and licenses shipped with the editor. |
| `fuzz/replay` | Development-only portable invariant handlers and generated corpus, depending on the local core and `hiewbie-plugin`. Isolated libFuzzer and WASM adapters reuse this helper; no fuzz engine enters the application dependency graph. |

The native editor enables only Ratatui's `crossterm` feature and disables
Ratatui's default features. It uses `ratatui::crossterm`, so terminal input and
the Ratatui backend share the same resolved Crossterm 0.29.0 instance. The
complete target and verification requirements are in
[build and release](build-and-release.md).

## External HEM runtime research dependencies

The [portable HEM experiment](../experiments/hem-loader/README.md) is not part
of the workspace dependency graph or a shipped hiewbie feature. It evaluates
external tools and user-supplied original modules under
[ADR 0011](adr/0011-portable-hem-runtime.md).

| Research input | Pinned version or revision | Current boundary |
| --- | --- | --- |
| Unicorn | 2.1.4 | GPLv2 native emulator used only by the Python development oracle; it cannot enter an MIT hiewbie distribution under the tested arrangement |
| pefile | 2024.8.26 | MIT Python package used only by opt-in inventory and Unicorn probes |
| retrowin32 | `7c9243072755da54054bcaa9e1351371af638ded` | Top-level repository declares Apache-2.0 and the revision is the upstream abandonment commit. The exact native `x86-emu` CLI graph contains 62 packages and excludes `unicorn-engine` and SDL; [the audit record](evidence/hem-retrowin32-build-audit.json) retains license-expression counts. File-level provenance and notice assembly remain open. |
| ARET | pinned in the experiment record | External static-translation research input; no source or generated artifact is distributed by hiewbie |
| Theseus | pinned in the experiment record | External static-translation research input; its translated example is not a HEM runtime dependency |

Original HEM modules are neither dependencies nor redistributable fixtures.
The probes accept user-supplied paths and retain only metadata and independently
generated results.

## Selected portable HEM dependency

`hiewbie-hem-portable` pins the hiewbie-owned
[`stokaro/retrowin32`](https://github.com/stokaro/retrowin32) fork at
`5e63ef66ca64e60d4c8d13ddc3f8801f1319d050`, derived from the upstream revision
in the research table. The fork retains upstream history and the root
Apache-2.0 license. This pin reads and writes unaligned `SetFilePointer`
high-distance guest values through checked memory access, as PE-OVL requires.
It also applies `SetFileTime` through the host's granted file handle, as
PE_TIME requires.
It accepts unaligned guest output pointers for `GetFileSize`, `ReadFile`, and
`WriteFile` through checked memory access, as LOCATE requires. The selected
revision also includes guest stdcall callback support and rectangular console
output. These are generic interpreter changes in the reusable fork.
It caps each decoded x86 basic block at 256 instructions so the machine's
instruction and time limits can be checked between chunks, including when a
guest enters zero-filled executable memory during teardown.
It also validates cached decoded x86 blocks against current guest bytes before
reuse, so an unpacker that changes its entry point is not reexecuted during
`DLL_PROCESS_DETACH`.
It maps unnamed views of host-granted files as private copies and writes a
writable view back through the grant when it is unmapped, as CheckSumAdjust
requires. `wsprintfA` formats into a bounded buffer from checked guest reads.
The probes behind `IsBadReadPtr` and `IsBadCodePtr` check the whole guest range.
The embedder sets the file-view limits through `MachineLimits`; hiewbie keeps
the fork's defaults because a granted file is at most 4 MiB.
`RaiseException` and `RtlUnwind` dispatch guest structured exceptions through
the `fs:[0]` handler chain, as LibView's C++ runtime requires. A handler that
resumes in an outer frame abandons the host call that invoked it, and the
interpreter drops such calls by stack pointer.
Guest memory is zero-filled on demand: the backing comes from one zeroed
allocation, so the host commits a page only when the guest touches it, and a
failed allocation is an error rather than an abort. An external DLL loads at
its preferred base when that range is free, 64 KiB aligned and inside guest
memory, and is relocated otherwise; an image without relocations fails to load
instead of moving, as on Windows. `Machine::reserve_guest_range` lets hiewbie
keep the guest's own allocations below the configured budget while the
guest's address space extends to the modules' preferred bases.
It also implements checked CNG MD5, SHA-1, and SHA-256 hashing, CRC-32, and
thread completion waits used by the public Hashes 2.00 module. The hash
implementations use the RustCrypto crates recorded in this inventory.
Its first changes add checked guest access and execution
budgets, safe DLL callback lifecycle and reusable guest-packet operations,
host-to-guest `_cdecl` calls while a checked host shim is suspended,
reentrant dispatch of the same installed host callback through guest code,
`.hem` name preservation, bounded `DLL_PROCESS_DETACH` execution before a
portable machine is discarded, the x86 and SSE operations reached by invoking the
generated fixture (including complete `SETcc` and 32-bit `CMOVcc`), bounded
Windows-1252 and UTF-8 conversion, and loaded-module ranges for callback
validation. It now includes checked external-PE preflight, resolves the fibers
API-set contract internally without a host filesystem read, and implements the
fixture-reached `MOVUPS`, `MOVDQA`, `PXOR`, `MOVQ`, `PCMPEQB`, `PAND`, `PANDN`,
`POR`, `MOVDQU`, `MOVSS`, `MOVLHPS`, and `SHUFPS` operations. The fork also
accepts a PE32 image whose declared `SizeOfHeaders` extends past EOF when the
actual PE records and section ranges are file-backed and the declared header
span fits `SizeOfImage`. The portable loader copies only the available bytes;
this admits the public PE_WIN9X 1.00 module without relaxing section checks.
It also corrects the `NEG` sign and overflow flags required by the fixture's
signed decimal formatter and implements fiber-local storage used by the MSVC 14.44
runtime. The x86 dispatcher accepts a host-selected Win32 service
allowlist and reports unlisted services, unknown shim references, malformed
syscall stacks, and an exhausted scheduler as stable machine errors instead of
entering incomplete handlers or panicking. Every validated original module
receives the same restricted HEM and Win32 service union; a file name or
artifact identity grants no additional authority. The exact public identities
that separately carry qualification evidence are listed in
[ADR 0011](adr/0011-portable-hem-runtime.md). The fork also exposes bounded
clipboard allocations to the host without
giving the guest access to the native clipboard. A separate generated fixture
profile adds only the 27 deterministic compiler-runtime services its regression
reaches, including the four fiber-local storage calls and Windows-1252
character classification reached by the native-link Windows CI artifact, plus
the fixture's own module path query.
Guest heap exhaustion and invalid, duplicate, or oversized allocation requests
return bounded Win32 failure values; `HeapReAlloc` keeps the source allocation
when it cannot reserve a replacement. A shared bulk-memory counter charges each
byte touched by x86 string instructions and stops `REP` before the next
over-limit iteration, even when another guest thread consumed the earlier work.
The current pin returns `false` for unknown processor-feature identifiers
instead of panicking when a guest asks about a newer host feature.
The current pin additionally treats `FILE_ATTRIBUTE_ARCHIVE` as an ordinary
file attribute and converts unsupported `CreateFile` argument combinations
into `ERROR_INVALID_PARAMETER` rather than an interpreter panic. The portable
runtime also resolves `LoadLibraryExA` through its bounded builtin-DLL loader,
checks file-lock handles within the isolated guest process, and rejects a
zero-size `VirtualAlloc` request without entering the mapper. These services
let the PECompact-packed PE-Hints module initialize without granting its
failure-only `MessageBoxA` path. The portable host still exposes only in-memory
files explicitly copied through hiewbie's bounded grant protocol; the fork does
not receive native filesystem access.

The ordinary host suite skips three portable tests that require the generated
`i686-pc-windows-msvc` DLL. The [Windows job](../.github/workflows/rust.yml)
builds the release fixture and checks registration. To repeat all three
checks, export `HIEWBIE_PORTABLE_HEM_FIXTURE` with the absolute path of that
DLL from the same commit, then run the following from the workspace root.

```sh
set -e
for test_name in generated_fixture_registers_through_the_portable_runtime \
    generated_fixture_loads_at_its_preferred_base_only_within_the_ceiling \
    a_hem2hem_only_fixture_loads_as_a_peer_and_is_not_invoked
do
    cargo test --locked -p hiewbie-hem-portable --lib -- --ignored --exact "tests::$test_name"
done
```

Original modules remain private, user-supplied qualification inputs. The opt-in
test runs PeEntryPointHere 1.05 and XorBlock 1.00 through the same production
runtime and checked gateway without recording their paths or fingerprints:

```console
HIEWBIE_PORTABLE_HEM_PE_ENTRY=/path/to/peentrypointhere.hem \
HIEWBIE_PORTABLE_HEM_XOR_BLOCK=/path/to/xorblock.hem \
  cargo test --locked -p hiewbie-hem-portable \
  -- --ignored --exact tests::original_modules_match_the_restricted_gateway_scenarios
```

The portable helper process uses the native helper's framed protocol without
putting guest pointers on the wire. The same public XorBlock input qualifies
that process boundary separately:

```console
HIEWBIE_PORTABLE_HEM_XOR_BLOCK=/path/to/xorblock.hem \
  cargo test --locked -p hiewbie-hem-portable --test portable_host \
  qualified_host_runs_xor_block_through_the_process_protocol -- --ignored --exact
```

The provider regression loads the SDK Sample1 1.20 and Sample2 1.01 artifacts
in one guest and verifies the HEM-to-HEM request and response through that same
wire protocol:

```console
HIEWBIE_PORTABLE_HEM_SAMPLE1=/path/to/Sample1.hem \
HIEWBIE_PORTABLE_HEM_SAMPLE2=/path/to/Sample2.hem \
  cargo test --locked -p hiewbie-hem-portable --test portable_host \
  qualified_host_keeps_hem2hem_peers_in_the_same_guest -- --ignored --exact
```

This local test is not a distributable fixture or a CI gate. It covers
accepted, canceled, and read-only outcomes against an independently generated
PE32 document. It also forces XorBlock past a three-byte cumulative I/O limit,
checks that the first four-byte read publishes nothing, and runs a clean
successor. A one-call gateway profile separately stops its next callback before
packet decoding. Only the two accepted byte results have also been observed in
licensed HIEW 8.63; private runtime files, license material, and fingerprints
stay outside the repository.

The [initial dependency count](adr/0011-portable-hem-runtime.md#licensing-and-provenance)
belongs to the first implementation. For a current target, use
`cargo tree --locked -p hiewbie-hem-portable --edges normal,build --target TRIPLE`.
The [runtime manifest](../crates/hiewbie-hem-portable/Cargo.toml),
[lockfile](../Cargo.lock), [source review](references-and-reuse.md) and
[qualification traces](evidence/hem/portable-qualified-traces.json)
identify the same revision. The portable HEM jobs check that agreement
before replaying the profiles.

The fork retains its [license](https://github.com/stokaro/retrowin32/blob/5e63ef66ca64e60d4c8d13ddc3f8801f1319d050/LICENSE)
and [change notice](https://github.com/stokaro/retrowin32/blob/5e63ef66ca64e60d4c8d13ddc3f8801f1319d050/NOTICE-HIEWBIE.md).
The macOS, GNU/Linux, FreeBSD and `--legacy-hem` browser inventories include
both files for the selected fork packages. The universal macOS archive has two
inventories. Windows uses the native HEM helper. No original HEM modules
are vendored or redistributed. See [ADR 0011](adr/0011-portable-hem-runtime.md)
for the limits of each runtime comparison.

## Direct native dependencies

All direct third-party native dependencies in this table provide an MIT option.
The alternatives are recorded as published rather than relabeling the packages
as exclusively MIT. Native dependency versions are exact manifest pins.

| Package and API reference | Locked version | Purpose in hiewbie | Declared license and inspected package files |
| --- | --- | --- | --- |
| [ratatui](https://docs.rs/ratatui/0.30.2/ratatui/) | `0.30.2` | Terminal cells, widgets, bounded viewport rendering, and deterministic `TestBackend` tests | `MIT`; `LICENSE`, including Florian Dehau and The Ratatui Developers notices |
| [unicode-segmentation](https://github.com/unicode-rs/unicode-segmentation/tree/35ee5c10a5ff119d9e9197a475bd27fbe260978f) | `=1.14.0` | Text grapheme boundaries, byte mapping and the cut of a long Decode row in the shared core. Already locked as a Ratatui dependency. | `MIT OR Apache-2.0`; inspected the registry archive's `LICENSE-MIT`, `LICENSE-APACHE`, and recorded revision. |
| [tempfile](https://docs.rs/tempfile/3.27.0/tempfile/) | `3.27.0` | Sibling temporary files, replacement persistence, and generated test fixtures | `MIT OR Apache-2.0`; `LICENSE-MIT` and `LICENSE-APACHE`; MIT notice names Steven Allen |
| [getrandom](https://docs.rs/getrandom/0.4.4/getrandom/) | `=0.4.4` | The token of a shared session. Already locked as a dependency of `tempfile`. | `MIT OR Apache-2.0` |
| [same-file](https://docs.rs/same-file/1.0.6/same_file/) | `1.0.6` | Compare opened-file identity with path identity before reads and replacement | Manifest spells the choice `Unlicense/MIT`; `COPYING` explicitly permits either license. Inspected `LICENSE-MIT` and `UNLICENSE`; MIT notice names Andrew Gallant |
| [time](https://docs.rs/time/0.3.55/time/) | `0.3.55` | Checked date conversion for Files timestamps. Uses `std` and enables `local-offset` on Windows. | `MIT OR Apache-2.0`. Inspected `LICENSE-MIT` and `LICENSE-Apache`. |
| [signal-hook](https://github.com/vorner/signal-hook/tree/0a1de6b932a20f6e38f0503bca6b2e9bcd12472b) | `0.4.6` | Unix signal flags for terminal suspension and termination. Crossterm brings [`0.3.18`](https://github.com/vorner/signal-hook/tree/e343491fa55de81cc3e79aa32380764f0730d5ee); both register through the same `signal-hook-registry`. | `MIT OR Apache-2.0`; inspected `LICENSE-APACHE` and `LICENSE-MIT`. The manifest of `0.3.18` spells the choice `Apache-2.0/MIT`. |
| [libc](https://docs.rs/libc/0.2.191/libc/) | `0.2.191` | `cfg(unix)` only: supplies `O_NONBLOCK` to avoid blocking while opening a path that may be a FIFO | `MIT OR Apache-2.0`; `LICENSE-MIT` and `LICENSE-APACHE`; MIT notice names The Rust Project Developers |
| [rustix](https://github.com/bytecodealliance/rustix/tree/4a563ad698b2c20ff848515821023d2265a788d0) | `1.1.6` | Linux, macOS and FreeBSD. Existing locked dependency used directly with `process` to end the programs of an extension with their process group, and on Linux and macOS with `fs` for bounded, handle-based extended attributes, Linux access ACLs, the Linux inotify source watch, and the rename exchange used for checked save publication. | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT`; inspected the locked registry package manifest, source and all three license files. |
| [winapi-util](https://docs.rs/winapi-util/0.1.11/winapi_util/) | `0.1.11` | `cfg(windows)` only: safe file information used to find files with several hard links, which a save does not replace | `Unlicense OR MIT`; `COPYING`, `LICENSE-MIT`, and `UNLICENSE`; MIT notice names Andrew Gallant |
| [winconsole](https://omarkmu.github.io/docs/winconsole/console/index.html) | `0.11.1` | `cfg(windows)` only: safe wrappers for [reading](https://learn.microsoft.com/en-us/windows/console/getconsolecursorinfo) and [setting](https://learn.microsoft.com/en-us/windows/console/setconsolecursorinfo) console cursor height | `MIT OR Apache-2.0`; `LICENSE-MIT` and `LICENSE-APACHE`; MIT notice names Omar M. |

The first-party `hiewbie-macos-acl` crate calls the macOS system ACL API and `fchflags` through
a narrow descriptor-based boundary. It uses the SDK declarations and the
[Libc descriptor operations](https://github.com/apple-oss-distributions/Libc/blob/71bbe350ab79eef58113991d817ccc6165061a64/posix1e/acl_file.c)
and [serialization contract](https://github.com/apple-oss-distributions/Libc/blob/71bbe350ab79eef58113991d817ccc6165061a64/posix1e/acl_copy_ext.3)
as API references. The crate ships no Apple source, adds no registry dependency,
and keeps the workspace's unsafe-code prohibition in the editor and core.
The first-party `hiewbie-unix-publish` crate does the same for checked save
publication on Linux and macOS: it exchanges entries through the C library's
`renameat2` or `renamex_np`, so the native fault injector can interpose the
call as it does `rename`, and on macOS it arms the kqueue vnode filter on the
opened source. It uses only the locked `libc` declarations.

The first-party `hiewbie-freebsd-metadata` crate wraps the descriptor-based
[FreeBSD ACL API](https://github.com/freebsd/freebsd-src/blob/1e85e58a3d48efeca097629666c7d52659869898/sys/sys/acl.h)
and [user extended attributes](https://github.com/freebsd/freebsd-src/blob/1e85e58a3d48efeca097629666c7d52659869898/sys/sys/extattr.h).
It uses the existing locked `libc` bindings for extended attributes and `fchflags`, and ships
no FreeBSD source.

`hiewbie-hem` holds the module layouts and the helper protocol without unsafe
code and adds no registry dependency. The 32-bit
`hiewbie-hem-host` helper uses the existing locked `windows-sys` 0.101.0
bindings for
[LoadLibraryExW](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadlibraryexw),
[VirtualQuery](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-virtualquery),
the process heap and the code page conversions. `hiewbie-hem-fixture` is an MIT
module built only for the tests. The separate `hiewbie-hem-portable` crate uses
the selected dependency boundary above and forbids unsafe code; it is not in the
ordinary editor graph. The editor and the core keep the workspace-level
unsafe-code prohibition. See [ADR 0011](adr/0011-portable-hem-runtime.md) and
[ADR 0012](adr/0012-windows-hem-helper.md).

The first-party `hiewbie-windows-metadata` crate uses the existing locked
`windows-sys` 0.101.0 bindings. It reads
[FILE_STREAM_INFO](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_stream_info)
and [FILE_BASIC_INFO](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_basic_info)
and passes only named data records to
[BackupWrite](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-backupwrite).
The [record layout](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-bkup/71b49aa4-1f4f-4e1b-84a4-56f560002cf6)
defines lengths, names, and the alternate data record type. The editor and
portable core retain their workspace-level unsafe-code prohibition.
The same Windows boundary reads and sets file security through
[GetSecurityInfo](https://learn.microsoft.com/en-us/windows/win32/api/aclapi/nf-aclapi-getsecurityinfo)
and [SetSecurityInfo](https://learn.microsoft.com/en-us/windows/win32/api/aclapi/nf-aclapi-setsecurityinfo).
The [security information flags](https://learn.microsoft.com/en-us/windows/win32/secauthz/security-information)
document the separate rights for reading an integrity label, setting a DACL,
and assigning a group SID.

The registry archive for [time](https://github.com/time-rs/time/tree/857d9c404c5b6f6cb64d1bfa604c695be3369e12)
records that revision. Its date conversion dependencies in the lockfile are
[time-core 0.1.9](https://github.com/time-rs/time/tree/5d8737c39b9170c36c99cfc1f9f49cf0c059c63a),
[num-conv 0.2.2](https://github.com/jhpratt/num-conv/tree/b022fe87ac3ad5b0d7606ea7465549eaa92efe97),
[powerfmt 0.2.1](https://github.com/jhpratt/powerfmt/tree/3dd45162a7e64d6b354675e4282d0550dce8bfc8),
and [deranged 0.5.9](https://github.com/jhpratt/deranged/tree/aeb03a4be17fe287d5fdd509e9ae134d4b9999fc).
Each archive includes `LICENSE-MIT` and `LICENSE-Apache` and declares
`MIT OR Apache-2.0`.

The Windows-only cursor dependency also resolves `rgb 0.8.53` (MIT, `LICENSE`,
Kornel) and its `bytemuck 1.25.2` dependency (Zlib OR Apache-2.0 OR MIT,
`LICENSE-ZLIB`, `LICENSE-APACHE`, and `LICENSE-MIT`, Daniel "Lokathor" Gee).

`libc` licenses the Rust bindings and constants. Its package license does not
replace the licenses of host system libraries or toolchains.

## Browser Text layout

On 2026-12-16 the browser adapter added direct pins for two packages already
locked through Ratatui. The worker and its host tests use the same versions.
Neither dependency introduces a native engine or a new package in Cargo.lock.

| Package and revision | Version | Role |
| --- | --- | --- |
| [unicode-segmentation](https://github.com/unicode-rs/unicode-segmentation/tree/35ee5c10a5ff119d9e9197a475bd27fbe260978f) | `=1.14.0` | Extended grapheme boundaries across consecutive valid source units |
| [unicode-width](https://github.com/unicode-rs/unicode-width/tree/f8c8b20d0ef0102dc4c136bcd5a1b39d2aef8a69) | `=0.2.3` | Column widths including double-width glyphs. The shared core uses it for the columns of a Decode row |

Both declare `MIT OR Apache-2.0`. The registry archives identify the revisions
above. The browser ZIP includes each package's `COPYRIGHT`, `LICENSE-MIT` and
`LICENSE-APACHE` in its versioned notices directory.

## Direct portable analysis dependencies

The single-file HXE reader and the [browser archive inspector](../crates/hiewbie-core/examples/inspect_web_modules.rs)
use the direct `hiewbie-core` dependency [wasmparser 0.264.0](https://github.com/bytecodealliance/wasm-tools/tree/9929c14cfcaf56a0024eb43f7e41495bcda14cbc/crates/wasmparser)
to validate whole modules without executing them. The dependency enables
only `std`, `validate` and `features`. The crate offers
`Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT`. The archive contains
all three license texts under `notices/wasmparser-0.264.0/`. Wasmi uses
the separately locked 0.228.0 version in the inventory below. Each
version has its own notice directory.

The first analysis slice adds the three direct packages below and eight
transitive packages. Existing locked packages were not upgraded as part of this
selection. These engines are Rust implementations; their use does not require a
native C disassembler build. The accepted scope, capability gaps, malformed-input
experiments, and separate textual-assembly gate are recorded in
[ADR 0004](adr/0004-analysis-backends.md).

| Package and API reference | Exact version | Enabled features and purpose | Declared license and inspected source |
| --- | --- | --- | --- |
| [iced-x86](https://docs.rs/iced-x86/1.23.0/iced_x86/) | `=1.23.0` | Defaults disabled. `std`, `decoder`, `intel`, `instr_info`, `encoder`, and `op_code_info` support x86 16/32/64-bit decoding, Intel text, branch metadata, and checked textual assembly via the in-tree parser | `MIT`. The crate archive does not include a license file; the repository's [LICENSE.txt](https://github.com/icedland/iced/blob/78ec34b1cc57494c68291e357982378bf62e0e37/LICENSE.txt) was inspected at the package's reported revision |
| [yaxpeax-arm](https://docs.rs/yaxpeax-arm/0.5.0/yaxpeax_arm/) | `=0.5.0` | Defaults disabled; `std`, `fmt`, `non-exhaustive-enums`. ARM, Thumb, and AArch64 decoding and text; ARM/Thumb use strict nonconforming-input checks | `0BSD` in the pinned [Cargo.toml](https://github.com/iximeow/yaxpeax-arm/blob/a2723ae2043777472dd373feef4b9c40d52569bb/Cargo.toml). No standalone license file was found in this crate archive or at that repository revision |
| [yaxpeax-arch](https://docs.rs/yaxpeax-arch/0.3.4/yaxpeax_arch/) | `=0.3.4` | Defaults disabled; `std`. Shared decoder traits, bounded byte reader, and instruction lengths | `0BSD`; inspected [LICENSE](https://github.com/iximeow/yaxpeax-arch/blob/d369694a22e2b10aca1c497fc31cdc94fa9a6f41/LICENSE), with the iximeow copyright notice |
| [rustc-demangle](https://github.com/rust-lang/rustc-demangle/tree/1fd8a3e2a25e6cb5a75cf7806dc0c421cfd94465) | `=0.1.28` | Display-only Rust names in Decode. Default features disabled; no runtime dependencies. The published package revision matches its `.cargo_vcs_info.json`. | MIT OR Apache-2.0; inspected the archive's `LICENSE-MIT` and `LICENSE-APACHE`. The MIT notice names Alex Crichton. |
| [demangler](https://github.com/polazarus/demangler/tree/d7425b3571a9946da158cf4c39d5be9ce23c2cf0) | `=0.6.4` | Decode text for the Itanium and Microsoft C++ ABIs, stable Swift, D, and GNU Fortran module names. The registry package names this revision. Default features are disabled, the enabled engines are pure Rust, and the crate has no runtime dependencies. | MIT OR Apache-2.0. Inspected both license files and the upstream ABI source and oracle records. The registry archive excludes the vendored reference material and external test tools. |

No decoder implementation was copied or patched into hiewbie. Cargo retrieves
the original published archives, identified by their checksums in `Cargo.lock`.
The production core uses iced-x86 encoding and an in-tree AArch64 word
encoder. [ADR 0006](adr/0006-text-assembler-selection.md) records the
independently locked evaluation of asm-rs 0.2.0. That package is confined to
the [research probe](../experiments/assembler/README.md).

## Archive members

`hiewbie-archive` reads archives with
[ArcForge](https://github.com/stokaro/arcforge) and is part of the native editor.
[ADR 0019](adr/0019-archive-members.md) has the reasons. `arcforge-core`
is MIT, from the owner of this repository. With its own packages it brings 207
packages on all native targets together, 138 on macOS and 182 on Linux, and part
of them were in the graph before. None of them compiles C code.

These packages offer no MIT option. Packaging ships their notices:

| Package | Locked version | License and notice files |
| --- | --- | --- |
| arcforge-lzma-rust2, a fork of lzma-rust2 | 0.27.0+arcforge | Apache-2.0, `LICENSE` |
| lzma-rust2 | 0.27.0 | Apache-2.0, `LICENSE` |
| sevenz-rust2 | 0.30.0 | Apache-2.0, `LICENSE` |
| arcforge-rars, a fork of rars | 0.13.6+arcforge | Apache-2.0, `COPYING` |
| zstd-codec | 0.10.2 | Apache-2.0, `LICENSE` and `NOTICE` of WALLIX |
| winx, Windows | 0.36.5 | Apache-2.0 WITH LLVM-exception, `LICENSE` |
| alloc-no-stdlib, alloc-stdlib | 3.0.0, 0.3.0 | BSD-3-Clause, `LICENSE` |
| ferrosys-lzfse | 0.9.0 | BSD-3-Clause, `LICENSE` |
| libbz2-rs-sys | 0.2.8 | bzip2-1.0.6, `LICENSE` |
| zlib-rs | 0.6.10 | Zlib, `LICENSE` |

The RAR decoder comes from [bitplane/rars](https://github.com/bitplane/rars).
Its contribution rules forbid the source of UnRAR as a reference.

ArcForge enables the `zlib-rs` backend of `flate2`, and Cargo builds `flate2`
once per program. The native editor therefore also uses `zlib-rs` for
[compressed ELF sections](#portable-elf-compression).

`alloc-stdlib`, `blake2s_simd` and four `objc2` packages have no license file in
their archives. Copies from the source revisions are in
[data/notices](../data/notices/README.md).

## Regular expressions of the file type rules

The [file type rules](adr/0018-file-type-rules.md) contain POSIX regular
expressions. `hiewbie-core` rewrites them and runs them with
[regex-lite](https://docs.rs/regex-lite/0.1.9/regex_lite/) `=0.1.9` on at most
8 KiB of a file. The matching time is linear in the input. The features are `std`
and `string`, and the package has no dependencies. It is `MIT OR Apache-2.0`; the archive has
`LICENSE-MIT` and `LICENSE-APACHE` with the notice of The Rust Project Developers.

The rules are data of the `file` project under BSD-2-Clause. Their
[source and license](references-and-reuse.md#file-type-rules) are recorded
separately.

## Terminal backend and workspace tools

| Package and API reference | Locked version | Relationship and purpose | Declared license and inspected package files |
| --- | --- | --- | --- |
| [crossterm](https://docs.rs/crossterm/0.29.0/crossterm/) | `0.29.0` | Transitive through Ratatui and used through its re-export for key events, paste handling, raw mode, cursor, and alternate-screen lifecycle | `MIT`; `LICENSE`, with the Timon notice |
| [serde](https://docs.rs/serde/1.0.230/serde/) | `1.0.230` | Core capability serialization and typed `xtask` target/evidence validation, with `derive` | `MIT OR Apache-2.0`; `LICENSE-MIT` and `LICENSE-APACHE` |
| [serde_json](https://docs.rs/serde_json/1.0.157/serde_json/) | `1.0.157` | Portable patch JSONL, native `--capabilities --json`, and `xtask` manifest/evidence input and output | `MIT OR Apache-2.0`; `LICENSE-MIT` and `LICENSE-APACHE` |

The split Ratatui core, Crossterm backend, and widget crates ship the
same MIT notice as Ratatui. The layout package resolves `lru 0.18.5`
through `ratatui-core`. The `lru` archive ships `LICENSE` under MIT with
Jerome Froelich's notice. The locked version includes the fixes for
[RUSTSEC-2026-0002](https://rustsec.org/advisories/RUSTSEC-2026-0002.html)
and [RUSTSEC-2026-0253](https://rustsec.org/advisories/RUSTSEC-2026-0253.html).

The workspace manifests allow the Serde `1.0` version line; the committed
lockfile fixes the versions recorded here. Use locked dependency resolution for
verification and update this inventory when the lockfile changes.

## Artifact evidence and portable patch hashing

`xtask` pins `sha2 =0.11.3` to calculate SHA-256 while streaming an artifact.
The digest binds inspection and runtime records to the same bytes; it does not
prove who built them or turn a declared result into an independent attestation.
The portable core also uses the same pinned `sha2 =0.11.3` for the
[patch format](patch-format.md): complete source/target revision hashes and
original-range preconditions are calculated in bounded chunks. This adds the
already reviewed hashing graph below to the native and WASM application graph;
it does not add a native C engine or upgrade any dependency. Patch checksums do
not authenticate an author or invoke executable signing.
On Unix, `xtask` also uses the already reviewed `libc =0.2.191` constant
`O_NONBLOCK` to reject non-regular artifact inputs without blocking on a FIFO.

The exact registry archives below were inspected, including their package
manifests, `.cargo_vcs_info.json` and shipped license files. All provide an MIT
option. No upstream implementation was copied or vendored into hiewbie.

| Package | Reported source revision | Declared license and shipped notices |
| --- | --- | --- |
| `sha2 0.11.3` | [RustCrypto/hashes, `9efc7ca`](https://github.com/RustCrypto/hashes/tree/9efc7ca3478f4618751e7ad3391f86e774d753f1/sha2) | `MIT OR Apache-2.0`; `LICENSE-MIT`, `LICENSE-APACHE`; RustCrypto Project Developers, Artyom Pavlov, Mozilla Foundation and Graydon Hoare |
| `digest 0.11.3` | [RustCrypto/traits, `2fb9ed8`](https://github.com/RustCrypto/traits/tree/2fb9ed8922e244117040bb037a7d141a6a2b8228/digest) | `MIT OR Apache-2.0`; `LICENSE-MIT`, `LICENSE-APACHE`; RustCrypto Developers and Artyom Pavlov |
| `block-buffer 0.12.2` | [RustCrypto/utils, `f2b3916`](https://github.com/RustCrypto/utils/tree/f2b391665afefdbfcdc5402b9703b4e7cfe19f8b/block-buffer) | `MIT OR Apache-2.0`; `LICENSE-MIT`, `LICENSE-APACHE`; RustCrypto Project Developers |
| `crypto-common 0.2.2` | [RustCrypto/traits, `93dee26`](https://github.com/RustCrypto/traits/tree/93dee26c6bde3741a197f1c5f6b7baac277705f3/crypto-common) | `MIT OR Apache-2.0`; `LICENSE-MIT`, `LICENSE-APACHE`; RustCrypto Developers |
| `cpufeatures 0.3.2` | [RustCrypto/utils, `2fc6c85`](https://github.com/RustCrypto/utils/tree/2fc6c859c8ae574a73a5f7adec530b0d92e9c3dd/cpufeatures) | `MIT OR Apache-2.0`; `LICENSE-MIT`, `LICENSE-APACHE`; RustCrypto Project Developers |
| `hybrid-array 0.4.16` | [RustCrypto/hybrid-array, `88165fa`](https://github.com/RustCrypto/hybrid-array/tree/88165faad1f7e0cc8c27f35498820b04b4522655) | `MIT OR Apache-2.0`; `LICENSE-MIT`, `LICENSE-APACHE`; RustCrypto Project Developers |
| `const-oid 0.10.3` | [RustCrypto/formats, `3c35e97`](https://github.com/RustCrypto/formats/tree/3c35e972cd4bbaf72c947364fdb964f8f95c3e9a/const-oid) | `Apache-2.0 OR MIT`; `LICENSE-MIT`, `LICENSE-APACHE`; RustCrypto Project Developers |
| `typenum 1.20.1` | [paholg/typenum, `0db9a0f`](https://github.com/paholg/typenum/tree/0db9a0f731981f29266b63586c29fa07e4477b1a) | `MIT OR Apache-2.0`; `LICENSE`, `LICENSE-MIT`, `LICENSE-APACHE`; Paho Lurie-Gregg |

The selected retrowin32 revision adds these registry archives for its CNG
implementation. Their manifests, `.cargo_vcs_info.json` revisions, and shipped
license files were inspected separately from the original application graph.

| Package | Reported source revision | Declared license and shipped notices |
| --- | --- | --- |
| `md-5 0.10.6` | [RustCrypto/hashes, `026b0e8`](https://github.com/RustCrypto/hashes/tree/026b0e81e90ba476a5d343a8e4efbc63b814737b/md5) | `MIT OR Apache-2.0`; `LICENSE-MIT`, `LICENSE-APACHE`; RustCrypto Developers |
| `sha1 0.10.7` | [RustCrypto/hashes, `0b32162`](https://github.com/RustCrypto/hashes/tree/0b32162344ab2bbc3749889370927ae49137d4ae/sha1) | `MIT OR Apache-2.0`; `LICENSE-MIT`, `LICENSE-APACHE`; RustCrypto Developers |
| `sha2 0.10.9` | [RustCrypto/hashes, `82c36a4`](https://github.com/RustCrypto/hashes/tree/82c36a428f8d6f05f3bfccdedb243e9d1f85359d/sha2) | `MIT OR Apache-2.0`; `LICENSE-MIT`, `LICENSE-APACHE`; RustCrypto Developers |
| `digest 0.10.7` | [RustCrypto/traits, `3443894`](https://github.com/RustCrypto/traits/tree/344389411fd9718a0742435152e933a9e71461ee/digest) | `MIT OR Apache-2.0`; `LICENSE-MIT`, `LICENSE-APACHE`; RustCrypto Developers |
| `crypto-common 0.1.7` | [RustCrypto/traits, `66a997c`](https://github.com/RustCrypto/traits/tree/66a997ccf5776ce873da5a48e2885a9908e940f6/crypto-common) | `MIT OR Apache-2.0`; `LICENSE-MIT`, `LICENSE-APACHE`; RustCrypto Developers |
| `block-buffer 0.10.4` | [RustCrypto/utils, `6d35952`](https://github.com/RustCrypto/utils/tree/6d35952d3d3b124bc1049ad6fb406b42b1ce4bfe/block-buffer) | `MIT OR Apache-2.0`; `LICENSE-MIT`, `LICENSE-APACHE`; RustCrypto Developers |
| `generic-array 0.14.7` | [fizyk20/generic-array, `1397d2b`](https://github.com/fizyk20/generic-array/tree/1397d2bb40c406901b7827161b73b34b056cbe3a) | `MIT`; `LICENSE`; Bartlomiej Kaminski and Aaron Trent |

The actual binary metadata tools (`readelf`, `otool` and `llvm-readobj`) are
external developer/runner tools. They are invoked for inspection and are not
linked into or distributed with the application. Their availability, versions
and output remain distinct from runtime compatibility evidence.

## Unix archive tools

`xtask` creates deterministic gzip-compressed USTAR files. It uses `flate2` with
the Rust backend and `tar` with default features disabled. The ELF section
decoder also uses the same `flate2` feature graph in the portable runtime.
The `tar` and `filetime` packages below belong to archive assembly.

| Package | Locked version | Declared license and registry source revision |
| --- | --- | --- |
| flate2 | 1.2.0 | MIT OR Apache-2.0, `276a1738d93312383925dcd51b61f09aa1e15c94` |
| tar | 0.4.46 | MIT OR Apache-2.0, `fc459c149f83bf4daceaa52e17d351989002e1a9` |
| filetime | 0.2.30 | MIT OR Apache-2.0, `13bf4e976d2488444a9c0245fe05bf177126cb28` |
| miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0, `4e582392df3a739d2b0dfd2c537dc33e8942be38` |
| adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0, `89a031a0f42eeff31c70dc598b398cbf31f1680f` |
| crc32fast | 1.5.6 | MIT OR Apache-2.0, `1cc840080a9f59b95018683890a0bf870fb64526` |
| simd-adler32 | 0.3.10 | MIT, `d93164f98d7fe2daf883f2e1bec82778dd26199a` |

The published registry archives contain the corresponding standalone license
files. `Cargo.lock` identifies their exact package checksums.

The lockfile also includes the optional Sirocco backend of `flate2` 1.2.0.
No workspace target enables it. Both locked packages ship `LICENSE-MIT` and
`LICENSE-APACHE`.

| Package | Locked version | Declared license and registry source revision |
| --- | --- | --- |
| sirocco | 0.4.3 | MIT OR Apache-2.0, `4d313b64a37e0774fca06b964a2ad24334681acb` |
| adler32furious | 0.1.2 | MIT OR Apache-2.0, `4b5bcf241421a3b9401d1f6e87b0d1c866bcbedf` |

## Portable ELF compression

The locked core runtime uses `flate2` with only `rust_backend` for gABI and
GNU legacy zlib. It uses `ruzstd` with `std` and `hash` for Zstandard. The
WebAssembly target decodes zlib with `miniz_oxide`, and the native editor with
the `zlib-rs` that [ArcForge](#archive-members) enables. Both are Rust. The
optional C backends and the dictionary builder are outside this feature graph.

| Package | Locked version | License, source revision, inspected notice |
| --- | --- | --- |
| ruzstd | 0.9.1 | MIT, `aa145e8757c6982aab6a8336d3bba43d1a4c6fae`, `LICENSE` |
| twox-hash | 2.1.5 | MIT, `0222275b9e2faaa0a09eead8057753609ff891d1`, `LICENSE.txt` |

Runtime checksum support uses only `xxhash64` from `twox-hash`. The zlib
dependency and its Rust transitive versions and source revisions are listed
above. The native and web archive builders collect the resolved runtime notice
files. The target graph, checksums, and license filenames come from the locked
registry archives. [Zstandard source](https://github.com/KillingSpark/zstd-rs/tree/aa145e8757c6982aab6a8336d3bba43d1a4c6fae)
[Checksum source](https://github.com/shepmaster/twox-hash/tree/0222275b9e2faaa0a09eead8057753609ff891d1)

## CUDA fatbin compression

The optional [CUDA fatbin guest](../plugins/fatbin/Cargo.lock) uses
`lz4_flex` 1.0.1 (MIT, [source](https://github.com/pseitz/lz4_flex/tree/3985f3d17268feb6894f5c313b6012d428af1454),
`LICENSE`). The reviewed crate forbids unsafe code. The guest enables only
`std` with default features off. It decodes a block into a bounded buffer
and checks the exact output length. For Zstandard
the guest pins the same `ruzstd` and `twox-hash` revisions and features as
[ELF compression](#portable-elf-compression). No C backend is linked.
[License copies](../plugins/fatbin/THIRD_PARTY.txt) are embedded in the
standalone HXE. Neither the host's runtime dependency graph nor the
installation requirements change.

## WebAssembly plugin runtime

Wasmi 2.0.6 archive checksums, source revisions and notice copies were
reviewed on 2026-12-12. Its MIT and Apache-2.0 notice files are unchanged
from 2.0.5.

`hiewbie-plugin` uses Wasmi with default features off and only `std`,
`validate` and `portable-dispatch` enabled. Without the `wat`, `simd` and
`memory64` features, the WAT parser and the SIMD and memory64 paths stay out
of the graph. The plugin tests encode their modules in Rust instead of
enabling `wat`, because `cargo metadata` unifies dev-only features into the
notice inventory.

| Package | Locked version | License, source revision, notice |
| --- | --- | --- |
| [wasmi](https://github.com/wasmi-labs/wasmi/tree/73043945031ca07ab283bcad9d0d45c0c01cb4c7) | `=2.0.6` | `MIT/Apache-2.0`, `73043945031ca07ab283bcad9d0d45c0c01cb4c7`. The archive has no license file; packaging ships `LICENSE-MIT` and `LICENSE-APACHE` from that revision |
| [wasmi_core, wasmi_ir, wasmi_collections](https://github.com/wasmi-labs/wasmi/tree/73043945031ca07ab283bcad9d0d45c0c01cb4c7) | `2.0.6` | `MIT/Apache-2.0`, `73043945031ca07ab283bcad9d0d45c0c01cb4c7`. Same as wasmi |
| [wasmparser](https://github.com/bytecodealliance/wasm-tools/tree/e66235859a6ec0502bf6f9dcc358953eda4cafcc) | `0.228.0` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT`, `e66235859a6ec0502bf6f9dcc358953eda4cafcc`. The archive has no license file; packaging ships the three license files from that revision |
| [spin](https://github.com/mvdnes/spin-rs/tree/d882207a7befa5dd74981306e9c2cc2c3ef21cd7) | `0.9.9` | `MIT`, `d882207a7befa5dd74981306e9c2cc2c3ef21cd7`, `LICENSE` |
| [libm](https://github.com/rust-lang/compiler-builtins/tree/dfd2203a4d6110820ad7bb65cafe1bf331a03a3d/libm) | `0.2.16` | `MIT`, `dfd2203a4d6110820ad7bb65cafe1bf331a03a3d`, `LICENSE.txt` |

Wasmparser also uses the already locked `bitflags`. The checked-in license
copies and their provenance are in [data/notices](../data/notices/README.md);
`xtask` adds them to the release notice inventory and `scripts/build_web.py`
to the browser package. In the browser module the runtime adds 1.68 MB, or
321 KB compressed. The lockfile also lists
optional dependencies of these crates, such as `string-interner` and
`indexmap`. No enabled feature builds them, and the notice inventory excludes
them. The example plugin under `examples/plugins` is a separate workspace
without dependencies and is not part of the editor package.

## HTTP requests of extensions

The native editor sends a request only for an extension and only after the user allowed
it, see [ADR 0008](adr/0008-wasm-plugin-runtime.md#requests). It uses ureq with default
features off and `rustls-no-provider` and `platform-verifier` enabled, so there is no
asynchronous runtime, cookie store, compression or JSON. rustls checks certificates with
the verifier of the operating system: Security.framework on macOS, CryptoAPI on Windows,
and the certificate files of the system on Linux and FreeBSD. The browser adapter uses
`fetch` and has none of these packages.

ring does the cryptography instead of AWS-LC, the default of rustls. AWS-LC needs CMake on
some release targets. ring needs only the C compiler that each target has already, and
its archive contains the assembly for the architectures that it supports. The price is
that the key exchange has no post-quantum algorithm.

| Package | Locked version | License, source revision, notice |
| --- | --- | --- |
| [ureq](https://github.com/algesten/ureq/tree/3334a22684b9fef6e84753523322886c5bb5b538) | `=3.6.0` | `MIT OR Apache-2.0`, `3334a22684b9fef6e84753523322886c5bb5b538` |
| [ureq-proto](https://github.com/algesten/ureq-proto/tree/24dc66a19b86f2ef1b73b4c67aa9df7eb764ec48), [utf8-zero](https://github.com/algesten/utf8-zero/tree/b6967a15edb15bde05b587f23783109c92acc0bb) | `0.7.2`, `0.8.1` | `MIT OR Apache-2.0`, `24dc66a19b86f2ef1b73b4c67aa9df7eb764ec48` and `b6967a15edb15bde05b587f23783109c92acc0bb` |
| [rustls](https://github.com/rustls/rustls/tree/caa8b108a545eebbb9e7425a501660f464389a82) | `=0.23.48` | `Apache-2.0 OR ISC OR MIT`, `caa8b108a545eebbb9e7425a501660f464389a82` |
| [rustls-webpki](https://github.com/rustls/webpki/tree/7d4f8d83cc13d3f4169ef774aebb6319a376e000) | `0.103.17` | `ISC`, `7d4f8d83cc13d3f4169ef774aebb6319a376e000`, `LICENSE` |
| [rustls-pki-types](https://github.com/rustls/pki-types/tree/26de75cf1eab9143c5a97faa1effca237b401b86) | `1.16.0` | `MIT OR Apache-2.0`, `26de75cf1eab9143c5a97faa1effca237b401b86` |
| [rustls-platform-verifier](https://github.com/rustls/rustls-platform-verifier/tree/252e25161a91af476cbea620e29d277592d27ec7) | `0.7.1` | `MIT OR Apache-2.0`, `252e25161a91af476cbea620e29d277592d27ec7` |
| [rustls-native-certs](https://github.com/rustls/rustls-native-certs/tree/4bcc4bb91d0b0bdffa49a9b3c85bb0fc03d49899), [openssl-probe](https://github.com/rustls/openssl-probe/tree/f5964f9e8994251dea150d3e82fcabca8433731c) | `0.8.5`, `0.2.2` | Linux and FreeBSD. `Apache-2.0 OR ISC OR MIT` and `MIT OR Apache-2.0`. openssl-probe only looks for the certificate files; OpenSSL itself is not used |
| [security-framework](https://github.com/kornelski/rust-security-framework/tree/5f6e65114b77d5bc161d2b099cad09f2a67609d2), [core-foundation](https://github.com/servo/core-foundation-rs/tree/548b65cd3046bb46fc5cebb9f39e7bfd56eaeaa2) | `3.7.0`, `0.10.1` | macOS. `MIT OR Apache-2.0` |
| [ring](https://github.com/briansmith/ring/tree/2723abbca9e83347d82b056d5b239c6604f786df) | `0.17.14` | `Apache-2.0 AND ISC`, `2723abbca9e83347d82b056d5b239c6604f786df`. The archive has `LICENSE`, `LICENSE-BoringSSL` and `LICENSE-other-bits`, and all three apply. There is no MIT option |
| [untrusted](https://github.com/briansmith/untrusted/tree/89c8b8415f692d3803d183fc5fbf9ec08a6adcf4) | `0.9.0` | `ISC`, `89c8b8415f692d3803d183fc5fbf9ec08a6adcf4`, `LICENSE.txt` |
| [subtle](https://github.com/dalek-cryptography/subtle/tree/5457b5448b021d1da101ababbb854e6657233943) | `2.6.1` | `BSD-3-Clause`, `5457b5448b021d1da101ababbb854e6657233943`, `LICENSE` |
| [zeroize](https://github.com/RustCrypto/utils/tree/c66481d9952cb8f363e7140c7122e3d238581ca6) | `1.9.2` | `Apache-2.0 OR MIT`, `c66481d9952cb8f363e7140c7122e3d238581ca6` |
| [http](https://github.com/hyperium/http/tree/91b02a18413b9fe27eab7c1978953abb6445be7d), [httparse](https://github.com/seanmonstar/httparse/tree/9f29e79f9832dbd0ae5220acb17c1866745bdecd), [bytes](https://github.com/tokio-rs/bytes/tree/67edc2b999d669eb4f471aff576e213dbcb58871) | `1.6.0`, `1.10.1`, `1.12.2` | `MIT OR Apache-2.0`, `MIT OR Apache-2.0` and `MIT` |
| [base64](https://github.com/marshallpierce/rust-base64/tree/069bf7067b949f5c0a92b6ceb82492920502f2c2), [percent-encoding](https://github.com/servo/rust-url/tree/91377f48bf35011d042aa5abef9e7f2a0a625aaa), [getrandom](https://github.com/rust-random/getrandom/tree/b625985d852600a3eeb68556811e59e7c9a6a098) | `0.23.1`, `2.3.2`, `0.2.17` | `MIT OR Apache-2.0` |
| [cc, find-msvc-tools](https://github.com/rust-lang/cc-rs/tree/5935be10609d2bbd2ad19da8d7bea6efffd12e32), [shlex](https://github.com/comex/rust-shlex/tree/e82b1411beb7c92871c2c078c9ab415bbcf207ef) | `1.14.0`, `0.1.18`, `2.0.1` | Build of ring only. `MIT OR Apache-2.0` |

The notice collector adds the license files of these packages to every native package. The
lockfile also lists packages for Android, such as `jni` and `webpki-root-certs`. No release
target builds them, and the notice inventory excludes them. On Windows ARM64 ring also
uses `windows-sys 0.52.0` and `windows-targets 0.52.6`, both `MIT OR Apache-2.0`.

## Isolated fuzzing dependencies

The stable `hiewbie-fuzz-replay` helper has no registry dependency beyond those of
the portable core and the extension runtime. Its WASM export adapter has a separate lockfile and uses the same
helper. The guided engine is isolated in `fuzz/libfuzzer`: `libfuzzer-sys =0.4.13`
wraps bundled native LLVM libFuzzer code and is driven by the development command
`cargo-fuzz 0.12.0` on the separately pinned nightly toolchain.

The [fuzzing provenance review](fuzzing.md#provenance-and-license-boundary)
records exact revisions, wrapper and engine notices, including the distinction
between the crate's NCSA metadata and newer Apache/LLVM source headers. This
engine is not an MIT-only dependency and is never linked into the shipped editor
or its portable core. No third-party binary corpus or proprietary HIEW fixture
is used. Existing release-notice work must account for actual distributed
components if development tools are ever packaged.

## Documentation site

The site in [`docs/site`](site/README.md) has its own `package.json` and
lockfile. No release archive and no Rust package contains it or its npm
packages. The fonts are the files of the web editor in `web/assets`, with the
[notices](../THIRD_PARTY_NOTICES.md#browser-presentation-assets-and-deployment-tools) kept there.

| Package | Locked version | Purpose | License |
| --- | --- | --- | --- |
| [astro](https://www.npmjs.com/package/astro) | `7.5.3` | Builds the static pages | `MIT` |
| [@astrojs/starlight](https://www.npmjs.com/package/@astrojs/starlight) | `0.43.4` | Layout, navigation, code blocks and the Pagefind search | `MIT` |
| [playwright-core](https://www.npmjs.com/package/playwright-core) | `1.66.1` | Drives the installed Chrome in the checks; it downloads no browser | `Apache-2.0` |
| [axe-core](https://www.npmjs.com/package/axe-core) | `4.14.1` | Checks the WCAG rules in that browser | `MPL-2.0` |

The check of the first plugin in other languages
([`languages.py`](site/scripts/languages.py)) has its own
[`package.json`](site/scripts/languages/package.json) and lockfile for two compilers.
They run in a temporary folder in one CI job:

| Package | Locked version | Purpose | License |
| --- | --- | --- | --- |
| [assemblyscript](https://www.npmjs.com/package/assemblyscript) | `0.28.22` | Compiles the AssemblyScript source of the plugin | `Apache-2.0` |
| [wabt](https://www.npmjs.com/package/wabt) | `1.0.39` | Compiles its WAT source with `wat2wasm` | `Apache-2.0` |

All these packages are installed with `npm ci --ignore-scripts`. `sharp` and its
LGPL `libvips` build come with Astro as an optional package that the site does
not use. `npm audit` reports `css-what` and `domutils` through Astro's SVG
optimizer (checked on 2026-12-24). They read only the files of this repository
during the build, and the current Astro release still depends on them.

## Inspected source provenance

These links identify the source revisions reported by the corresponding
published packages. The shipped license filenames in the tables above refer to
the package root, which can differ from the repository root.

| Package | Reported upstream revision |
| --- | --- |
| `ratatui 0.30.2`, `ratatui-core 0.1.2`, `ratatui-crossterm 0.1.2`, `ratatui-widgets 0.3.2` | [e665c36cb14752a61cd777fbd06dbef8474f2add](https://github.com/ratatui/ratatui/tree/e665c36cb14752a61cd777fbd06dbef8474f2add) |
| `crossterm 0.29.0` | [36d95b26a26e64b0f8c12edfe11f410a6d56a812](https://github.com/crossterm-rs/crossterm/tree/36d95b26a26e64b0f8c12edfe11f410a6d56a812) |
| `lru 0.18.5` | [f1e972197053a6814e77b77afacb51f03fc03170](https://github.com/jeromefroe/lru-rs/tree/f1e972197053a6814e77b77afacb51f03fc03170) |
| `tempfile 3.27.0` | [5c8fa12eb584931b4f1bccfde87eb72fbfa7dc61](https://github.com/Stebalien/tempfile/tree/5c8fa12eb584931b4f1bccfde87eb72fbfa7dc61) |
| `same-file 1.0.6` | [5799cd323b8eefd17a089c950dac113f66c89c9e](https://github.com/BurntSushi/same-file/tree/5799cd323b8eefd17a089c950dac113f66c89c9e) |
| `libc 0.2.191` | [ccc2ff4aaab962f7fde7b8edda7379c045b1ca12](https://github.com/rust-lang/libc/tree/ccc2ff4aaab962f7fde7b8edda7379c045b1ca12) |
| `winapi-util 0.1.11` | [803874c57dc1f10ecd42f7c86d9de72f53818432](https://github.com/BurntSushi/winapi-util/tree/803874c57dc1f10ecd42f7c86d9de72f53818432) |
| `winconsole 0.11.1` | [1b8304d1486c0e827aa493d16f54dffc41700b7c](https://github.com/omarkmu/winconsole/tree/1b8304d1486c0e827aa493d16f54dffc41700b7c) |
| `rgb 0.8.53` | [f453adedbbd1a672c654239b0eb0576de606d7d2](https://github.com/kornelski/rust-rgb/tree/f453adedbbd1a672c654239b0eb0576de606d7d2) |
| `bytemuck 1.25.2` | [f363643e951a7ac9e4b9921de982f2b0918902e3](https://github.com/Lokathor/bytemuck/tree/f363643e951a7ac9e4b9921de982f2b0918902e3) |
| `serde 1.0.230` | [0233d417233589e5429d6235cacdb93d738d543a](https://github.com/serde-rs/serde/tree/0233d417233589e5429d6235cacdb93d738d543a), package path `serde` |
| `serde_json 1.0.157` | [fb0e0849a5f39efdf2847519d762fd130ec9f290](https://github.com/serde-rs/json/tree/fb0e0849a5f39efdf2847519d762fd130ec9f290) |
| `iced-x86 1.23.0` | [78ec34b1cc57494c68291e357982378bf62e0e37](https://github.com/icedland/iced/tree/78ec34b1cc57494c68291e357982378bf62e0e37), package path `src/rust/iced-x86` |
| `yaxpeax-arm 0.5.0` | [a2723ae2043777472dd373feef4b9c40d52569bb](https://github.com/iximeow/yaxpeax-arm/tree/a2723ae2043777472dd373feef4b9c40d52569bb) |
| `yaxpeax-arch 0.3.4` | [d30333bb7c16fcade714a17bf0343f9e0c28307f](https://github.com/iximeow/yaxpeax-arch/tree/d30333bb7c16fcade714a17bf0343f9e0c28307f) |
| `regex-lite 0.1.9` | [0c07fae444adf0802d84455e689f1143d2dd7790](https://github.com/rust-lang/regex/tree/0c07fae444adf0802d84455e689f1143d2dd7790), package path `regex-lite` |

The two yaxpeax packages report repositories at `git.iximeow.net`; the links
above use the inspected GitHub mirrors at those exact reported commits. The
archive checksums remain the package identity used by Cargo.

## Analysis transitive dependencies

These eight packages are the additional transitive dependencies introduced by
the decoder selection. Their versions are fixed by the lockfile. All listed
license files were inspected in the downloaded packages.

| Locked package and reported upstream revision | Dependency path | Declared license and package files |
| --- | --- | --- |
| [lazy_static 1.5.1](https://github.com/rust-lang-nursery/lazy-static.rs/tree/4c1b9a170c157d679592e2682b13cc780c1db814) | `iced-x86` → `lazy_static` | `MIT OR Apache-2.0`; `LICENSE-MIT`, `LICENSE-APACHE` |
| [bitvec 1.1.1](https://github.com/bitvecto-rs/bitvec/tree/f90d81cac0eb1dfa24be848405d64f3a321b2502) | `yaxpeax-arm` → `bitvec` | `MIT`; `LICENSE.txt` |
| [funty 2.0.0](https://github.com/myrrlyn/funty/tree/25ca048375e389d703a0cefb377e32c4cc0a9dc5) | `bitvec` → `funty` | `MIT`; `LICENSE.txt` |
| [wyz 0.5.1](https://github.com/myrrlyn/wyz/tree/83f076970d745dc1706b46126d5700aa072af031) | `bitvec` → `wyz` | `MIT`; `LICENSE.txt` |
| [tap 1.0.1](https://github.com/myrrlyn/tap/tree/f5315f0f5ca90ce6399daac76c1fe3ba645a4e4e) | `bitvec` and `wyz` → `tap` | `MIT`; `LICENSE.txt` |
| [radium 0.7.0](https://github.com/bitvecto-rs/radium/tree/3f27e0d827338aee919213fd071b99819a1b9fff) | `bitvec` → `radium` | `MIT`; `LICENSE.txt` |
| [num-traits 0.2.19](https://github.com/rust-num/num-traits/tree/7ec3d41d39b28190ec1d42db38021107b3951f3a) | `yaxpeax-arch` → `num-traits` | `MIT OR Apache-2.0`; `LICENSE-MIT`, `LICENSE-APACHE` |
| [autocfg 1.5.1](https://github.com/cuviper/autocfg/tree/2799b09c24e6632f8e653c5cd8fc303e85a906ba) | `num-traits` build dependency | `Apache-2.0 OR MIT`; `LICENSE-MIT`, `LICENSE-APACHE` |

## Transitive license distinctions

Most other locked registry packages declare an MIT option. That does not make
the complete dependency graph MIT-licensed. The metadata inventory identified
the following distinctions, and the listed license texts were inspected:

| Locked package | Declared license | Dependency path and inspected notices |
| --- | --- | --- |
| [foldhash 0.2.0](https://github.com/orlp/foldhash/tree/8f878c636fda9c9e93384824ea45e06d03f009f5) | `Zlib` | Ratatui → `ratatui-core` → `lru` → `hashbrown` → `foldhash`; package `LICENSE` names Orson Peters and retains the Zlib origin, altered-source, and notice conditions |
| [unicode-ident 1.0.27](https://github.com/dtolnay/unicode-ident/tree/c1ac3afb721f3cea6527bc2255340a04d0de3ca0) | `(MIT OR Apache-2.0) AND Unicode-3.0` | Procedural-macro parsing dependencies used by Ratatui and Serde derives; inspected `LICENSE-MIT`, `LICENSE-APACHE`, and `LICENSE-UNICODE`. Choosing MIT does not remove the additional Unicode-3.0 notice |
| [ryu 1.0.23](https://github.com/dtolnay/ryu/tree/f0b52bb194befe6fd242154f2182fafd43a819b8) | `Apache-2.0 OR BSL-1.0` | Ratatui → `compact_str` → `ryu`; inspected `LICENSE-APACHE` and `LICENSE-BOOST`. This package does not offer an MIT option |
| ring 0.17.14, rustls-webpki 0.103.17, untrusted 0.9.0, subtle 2.6.1 | `Apache-2.0 AND ISC`, `ISC`, `ISC`, `BSD-3-Clause` | ureq → rustls. See [HTTP requests of extensions](#http-requests-of-extensions) |

These observations include build-time dependencies and do not assert that every
locked package is linked into every target artifact. Target-specific native
libraries, generated code, file-specific notices, and actual shipped content
must be accounted for when producing release notices.

## Reproduction and remaining distribution work

Use the pinned toolchain and committed lockfile to inspect the current graph:

```sh
cargo metadata --locked --format-version 1
cargo tree --locked -p hiewbie-core
cargo tree --locked -p hiewbie
cargo tree --locked -p xtask
cargo tree --locked -i lru
cargo tree --locked -i foldhash
cargo tree --locked -i unicode-ident
cargo tree --locked -i ryu
```

For target-specific decisions, inspect the graph for that target rather than
treating the host graph as the release matrix. `cargo metadata` provides each
resolved package's `manifest_path`; inspect the adjacent shipped license files
and `.cargo_vcs_info.json`, not only the manifest's license expression.

Each native archive, a Unix tarball or a Windows ZIP, includes the project
license, lockfile, locked application dependency inventory, applicable crate
notices and the pinned Rust standard library's copyright and license record.
It includes build-time dependencies as a conservative inventory. The iced-x86 MIT license comes from the inspected
upstream revision. The yaxpeax-arm entry identifies the declared 0BSD license
and the absence of a standalone upstream file. The archive uses system-provided
glibc and libgcc on Linux. [The RISC-V qualifier](build-and-release.md#linux-risc-v-release-candidate)
checks the exact archive. The [FreeBSD qualifier](build-and-release.md#freebsd-release-candidates)
uses the same notice bundle and relies on the guest's libc, libthr, and libgcc_s.
Windows executables link the MSVC C runtime and the Universal CRT statically
and import only Windows system DLLs, so the ZIP carries no runtime libraries.
The sysroot and guest image are build and test inputs. The portable archive
contains the application, documentation, checksums, and notices. Full target
coverage, distribution-wide inventory, and release acceptance remain tracked in
#97 and #98.

## Native character encodings (2026-12-07)

The shared native registry uses one exact-pinned Rust codec dependency and
checked-in generated mapping data. [`ADR 0009`](adr/0009-native-encodings.md)
records the source and variant decisions, byte provenance, strict inverse
contract, and bounded seeking limitations. The generated
[support matrix](encoding-support.md) and [source manifest](../data/encodings/manifest.json)
are the authoritative catalog inventory.

| Component | Exact source | Runtime role | License and provenance |
| --- | --- | --- | --- |
| `encoding_rs` | `=0.8.44`, crate VCS revision `8e8556af3cf976392b993a9dbe07456a5ef58469` | Explicit WHATWG Shift_JIS, EUC-JP, ISO-2022-JP, Big5-HKSCS, EUC-KR/UHC, and GB18030-2022 adapters | `(MIT OR Apache-2.0) AND BSD-3-Clause`; inspected archive manifest, `COPYRIGHT`, `LICENSE-MIT`, `LICENSE-APACHE`, `LICENSE-WHATWG` |
| ICU UCM data | `unicode-org/icu-data` revision `6eac2f4d349d9f4a0825103bb41845d8e5ab7add` | Generated 85 single-byte maps and 10 stateless multibyte maps with strict `\|0` inverses and explicit `\|3` decode-only records | Unicode-3.0. The repository retains the original per-file headers, full upstream license, source SHA-256 and generator schema. |
| Unicode codecs | Original hiewbie Rust code using scalar/UTF primitives | Strict ASCII, UTF-8, UTF-16LE/BE, UTF-32LE/BE, and explicit BOM-negotiating modes | MIT; no third-party implementation copied |

`encoding_rs` enables its default `alloc` feature; optional speed/size tradeoff
features and the separate `std` feature are not enabled. No native
ICU/iconv/WinAPI runtime, JavaScript codec, Python runtime, or host-locale lookup
enters the core. The actual transitive and build dependencies are listed below. The exact
crate manifests, shipped notice files, and `.cargo_vcs_info.json` revisions were
reviewed together with the main, WASM-fuzz, and libFuzzer lockfiles; all three
lockfiles select identical versions and archive checksums for this backend.

| Package | Source revision | Role / target scope | License and inspected files |
| --- | --- | --- | --- |
| `cfg-if 1.0.5` | [`8b0a2b0fc1fa3b3741b9e72895f390cf499fe36f`](https://github.com/rust-lang/cfg-if/tree/8b0a2b0fc1fa3b3741b9e72895f390cf499fe36f) | Conditional compilation; all targets | MIT OR Apache-2.0; `LICENSE-MIT`, `LICENSE-APACHE` |
| `multiversion_no_op 1.0.0` | [`5463f2d9272305f21eed5111eaf221a195abf2f4`](https://github.com/hsivonen/multiversion_no_op/tree/5463f2d9272305f21eed5111eaf221a195abf2f4) | Portable compilation helper; all targets | Apache-2.0 OR MIT; `COPYRIGHT`, `LICENSE-MIT`, `LICENSE-APACHE` |
| `rustversion 1.0.23` | [`3a7c76605450b9a7299c6502a421909de9126a59`](https://github.com/dtolnay/rustversion/tree/3a7c76605450b9a7299c6502a421909de9126a59) | Compiler version gates; build dependency | MIT OR Apache-2.0; `LICENSE-MIT`, `LICENSE-APACHE` |
| `scopeguard 1.2.0` | [`bb988222848d39b0b9037b29da3a3a1eb05ebf4b`](https://github.com/bluss/scopeguard/tree/bb988222848d39b0b9037b29da3a3a1eb05ebf4b) | Scoped cleanup; all targets, defaults disabled | MIT OR Apache-2.0; `LICENSE-MIT`, `LICENSE-APACHE` |
| `core_detect 1.0.0` | [`a0f957776563806e7d20978471676e0db72892ba`](https://github.com/thomcc/core_detect/tree/a0f957776563806e7d20978471676e0db72892ba) | x86/x64 CPU feature detection | MIT OR Apache-2.0; `LICENSE-MIT`, `LICENSE-APACHE`; Rust Project Developers notice |
| `simdutf8 0.1.5` | [`87ee8d9d20b849eae1974a82b248ee6fe7491bcc`](https://github.com/rusticstuff/simdutf8/tree/87ee8d9d20b849eae1974a82b248ee6fe7491bcc) | UTF-8 validation on x86/x64, AArch64, and WASM only with `simd128`; defaults disabled | MIT OR Apache-2.0; `LICENSE-MIT`, `LICENSE-Apache` |

The ordinary `wasm32-unknown-unknown` build excludes `core_detect` and `simdutf8`
through the upstream target predicates. The packaged Web notice inventory was
inspected for the five applicable packages including encoding_rs; its original
license files are retained. Native collection follows every non-development
edge, including build dependencies, and includes the target-specific packages
and their shipped license files. These helpers do not add another codec engine.

The [`generate_native_encodings.py`](../scripts/generate_native_encodings.py)
source inventory pins each individual UCM checksum before generated output can
be accepted. Independent CPython strict-codec comparisons cover every mapped
sequence, every standalone byte, and every strict inverse scalar for the
available oracle profiles. Known Windows/IBM/Mac version differences are
recorded rather than silently normalized. Retained `glibc-*.ucm` files contain
IBM-authored conversion observations; no LGPL glibc implementation is copied.
Native and browser package notice collectors explicitly retain the UCM data
license, source headers, and provenance manifest in addition to Cargo's normal
registry notices.

## Statistical Text detection

The core pins [chardetng 1.0.0](https://docs.rs/crate/chardetng/1.0.0), crate
revision [`4a53a99e07e418ceb91e0049580e6bbcb2df0591`](https://github.com/hsivonen/chardetng/tree/4a53a99e07e418ceb91e0049580e6bbcb2df0591),
with optional features disabled. The crate declares Rust 1.40. The native and
WASM runtime edges are the existing `cfg-if`, `encoding_rs`, and `memchr`.
The comparison detectors remain in the standalone experiment.

The code is Mozilla Foundation copyright under MIT OR Apache-2.0. Its
generated character-pair data in `src/data.rs` carries a CC0 dedication.
The native and browser notice inventory collects the original `COPYRIGHT`,
`LICENSE-MIT`, and `LICENSE-APACHE`. See [ADR 0010](adr/0010-bounded-encoding-detection.md)
for the model's training provenance and exact-profile admission criteria.
