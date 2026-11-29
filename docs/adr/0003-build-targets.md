# ADR 0003: Portable build tooling and explicit target evidence

Status: accepted for the native editor bootstrap, 2026-11-27.

## Context

M0 requires a working workspace and native CI, plus a build strategy or explicit
blocker for every target in [the build contract](../build-and-release.md).
Compilation, native execution, emulation, browser operation, packaging, and
release completeness are separate claims. No target may disappear because a
standard library, linker, runner, or adapter is missing.

## Decision

Use Rust **1.90.0**, edition **2024**, with the exact compiler version pinned in
`rust-toolchain.toml` and application dependencies locked in `Cargo.lock`.
The workspace's declared minimum Rust version matches the pinned compiler;
older compilers are not supported by this bootstrap.

`build/targets.json` is the machine-readable source of truth for required Rust
triples, planned artifact names, package scope, CI strategy, runtime plans, and
release blockers. The additional macOS universal archive references both macOS
rows; it is an artifact requirement, not an eleventh Rust target. The workflow
derives its matrices from the manifest instead of maintaining another list.
The manifest records configuration and remaining work, not successful builds.
CI logs identify actual evidence for each commit.

The portable `xtask` binary provides these commands:

| Command | Implemented behavior |
| --- | --- |
| `cargo xtask check` | Validate the target manifest; run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`; stop on the first failure. |
| `cargo xtask build --target <triple>` | Select a declared target and build its application or portable core using `--release --locked --target`; report prerequisites and fail if compilation/linking fails. |
| `cargo xtask targets` | Validate and print the full JSON manifest. |
| `cargo xtask package ...` | Build a deterministic native Unix tarball from matching inspected artifact evidence. |
| `cargo xtask verify-package ...` | Match the whole archive to the locked package inputs and its artifact's minimum-runtime evidence. |
| `cargo xtask verify-release ...` | Fail explicitly because release verification is not implemented. |

The Cargo alias itself uses `--locked`. `xtask` invokes Cargo directly through
Rust process APIs, sets the workspace directory, preserves diagnostics, and
propagates failures. It requires no particular shell or Python installation.
The existing Python agent-tooling regression job remains a separate gate.
The small CI matrix reader and Unix PTY harness are CI/test adapters, not build
or release orchestration dependencies.

## Dependency boundary

The shared `hiewbie-core` crate uses the standard library without terminal or
native filesystem dependencies. The `hiewbie` crate owns native storage and
terminal APIs using Ratatui, Crossterm, and tempfile. `xtask` uses Serde and
serde_json for the target manifest.

This bootstrap does not add an embedded C/C++ disassembly or assembly engine,
or require building bundled C/C++ sources. Native binaries still depend on the
platform linker, system runtime, and operating-system APIs. Windows requires
the MSVC build tools and SDK; Unix targets require the applicable system linker
and runtime libraries. A future engine must be assessed against every target
and its own license before introduction. Rust wrappers alone do not resolve
native-engine portability or licensing.

## Target feasibility at the pinned compiler

The following summarizes the strategies in the manifest. These are configured
checks and implementation plans, not assertions that every job has executed.
Rust tier information is from the **1.90.0** source tag, not current stable docs.

| Required target | Rust 1.90.0 distribution | Bootstrap strategy | Remaining evidence |
| --- | --- | --- | --- |
| `aarch64-apple-darwin` | Tier 1 host tools and std | Native `macos-15`; workspace gates, help/version, Unix PTY smoke | Release packaging, supported minimum OS, complete terminal scenarios |
| `x86_64-apple-darwin` | Tier 2 host tools and std | Native `macos-15-intel`; same gates | Intel minimum OS, packaging, universal combination |
| `x86_64-pc-windows-msvc` | Tier 1 host tools and std | Native `windows-2022`; workspace gates and help/version | ConPTY interaction/cleanup and Windows/console baselines |
| `aarch64-pc-windows-msvc` | Tier 2 host tools and std | Native `windows-11-arm`; require an ARM64 Rust host | ConPTY interaction/cleanup, packaging, supported Windows baseline |
| `x86_64-unknown-linux-gnu` | Tier 1 host tools and std | Native `ubuntu-22.04`; workspace gates, help/version, Unix PTY smoke | Actual linked ABI floor, packaging, minimum-runtime testing |
| `aarch64-unknown-linux-gnu` | Tier 1 host tools and std | Native `ubuntu-22.04-arm`; same gates | Actual linked ABI floor, packaging, minimum-runtime testing |
| `riscv64gc-unknown-linux-gnu` | Tier 2 host tools and std | `cargo check` of the native app from Linux x86_64 | Dedicated RISC-V workflow builds and inspects the ELF with the pinned GNU toolchain and tests the extracted archive in a named QEMU guest. |
| `x86_64-unknown-freebsd` | Tier 2 host tools and std | `cargo check` of the native app from Linux x86_64 | Dedicated FreeBSD workflow links and inspects the archive against the pinned 14.5 sysroot, then runs its executable in the official guest. |
| `aarch64-unknown-freebsd` | Matching std distributed with Rust 1.98.0 | Compile check from Linux x86_64 with target compiler 1.98.0 | Dedicated FreeBSD workflow links the ELF and runs the extracted archive on ARM64 QEMU. |
| `wasm32-unknown-unknown` | Tier 2 std, no host tools | Compile **only `hiewbie-core`** | Browser terminal/storage adapter, browser import/edit/export tests, usable static-site archive |

GitHub's official runner documentation lists the selected x64 and ARM64 labels.
Every native job installs the pinned toolchain for its expected host and checks
`rustc --version --verbose` before tests. This prevents an x64 compiler running
under Windows ARM64 emulation from being accepted as native ARM64 evidence.
Each job has a bounded timeout; older runs for the same ref are cancelled.
Workflow permissions are read-only, and checkout is pinned to an exact revision.

### Linked cross-build paths

`cargo check` exercises target-specific Rust code without a target linker. It
does not create a release executable and cannot validate system ABI or runtime
behavior. The separate [RISC-V qualifier](../build-and-release.md#linux-risc-v-release-candidate)
and [FreeBSD qualifier](../build-and-release.md#freebsd-release-candidates)
use pinned target sysroots and toolchains. They inspect the linked ELF, then
run editor and PTY scenarios with the extracted archives in named QEMU guests.
The FreeBSD qualifier uses the official 14.5-RELEASE base archive and BASIC-CI
image for the cross-link and runtime, respectively.

### FreeBSD ARM64 compiler and standard library

At Rust 1.90.0, `aarch64-unknown-freebsd` is Tier 3. That release's FreeBSD
documentation lists only x86_64 and i686 artifacts as rustup-distributed.
Running `rustup target add aarch64-unknown-freebsd` is therefore not a build
strategy for this pin. Newer stable documentation may describe a different
support tier; it must not be used as evidence for the pinned release.

Rust 1.98.0 is the first stable distribution with downloadable ARM64 FreeBSD
std. A probe linked the locked editor with Rust 1.98.0 (commit `88d9e12ae`),
its matching target std, and Clang/lld 18.1.3 against FreeBSD 14.5-RELEASE ARM64.
The exact archives were identified by these SHA-256 checksums.

| Input | SHA-256 |
| --- | --- |
| Rust 1.98.0 `rust-std` for `aarch64-unknown-freebsd` | `8a382e4ccac880d2ba3e68ee6d336e2db3142e3019c6c24f3021c99804ef9772` |
| FreeBSD 14.5-RELEASE ARM64 `base.txz` | `4b7a61ed4ddbd598b5048d5800898ba0d43dcba4cdb12ba58302e0202eaa26aa` |

The release workflow pins Rust 1.98.0 specifically for ARM64 and retains
workspace MSRV 1.90. Official rustup components supply the matching compiler/std.
A pinned FreeBSD ports build remains an alternative. The target reaches Cargo
and native build scripts through the same target-specific compiler wrapper.
Architecture inspection reads the resulting ELF and validates the AArch64
machine, FreeBSD OSABI, and `/libexec/ld-elf.so.1`.
An ARM64 FreeBSD hardware, VM, or emulator environment must then exercise the
same document/command and terminal scenarios. A separately reviewed Rust
upgrade may simplify the standard-library acquisition, but does not supply the
missing linker, sysroot, runtime evidence, or packaging automatically.

Until these inputs are resolved, the manifest retains the required row as
blocked and no placeholder success job is created.

### WebAssembly scope

`cargo xtask build --target wasm32-unknown-unknown` builds the portable core as a
Rust library. It creates no browser UI or static-site archive. The native app
is deliberately excluded because its terminal and file APIs require a host OS.
The Rust standard library on this target does not supply ordinary native
filesystem or thread behavior. The browser adapter must implement import,
export, keyboard translation, and terminal display around the shared command
and document semantics, then be tested in a real browser.

## Runtime baselines and release status

Runner versions are development/test environments, not minimum supported OS
claims. No minimum macOS, Windows, Linux/glibc, FreeBSD, or browser version is
established by this ADR. Release work must inspect linked ABI requirements and
exercise the stated minimums. In particular, the Rust compiler's target floor
does not prove the application's dependency/runtime floor.

Packaging, SHA-256 generation, executable architecture inspection, dependency
notices, signing state, release completeness, and published-asset verification
remain required work. The full matrix and macOS universal archive remain
mandatory for a release claiming complete distribution support.

## Sources

- [Rust 1.90.0 platform support](https://github.com/rust-lang/rust/blob/1.90.0/src/doc/rustc/src/platform-support.md).
- [Rust 1.90.0 FreeBSD support](https://github.com/rust-lang/rust/blob/1.90.0/src/doc/rustc/src/platform-support/freebsd.md).
- [Rust 1.90.0 RISC-V support](https://github.com/rust-lang/rust/blob/1.90.0/src/doc/rustc/src/platform-support/riscv64gc-unknown-linux-gnu.md).
- [Rust 1.90.0 WebAssembly support](https://github.com/rust-lang/rust/blob/1.90.0/src/doc/rustc/src/platform-support/wasm32-unknown-unknown.md).
- [GitHub-hosted runner names and architectures](https://docs.github.com/en/actions/reference/runners/github-hosted-runners), inspected 2026-11-27.

The implementation and workflow are independently written. No ArtCraft build
scripts or unlicensed shared-workflow code were copied.
