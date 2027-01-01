# Native HEM source rebuild probe

The probe builds XorBlock 1.00 from its unchanged `Src/xorblock.c` using an
independently written `hem.h` for the SDK calls that module uses. The C
structures follow native C alignment with fixed-width scalar fields. Module
entry points and buffers use native pointers. The source interface covers
registration, document data, a dual-mask answer, allocation and freeing in
the module's C runtime, and gateway reads and writes. The prototype treats
the reload action as a request to return to the same in-memory document.

The native library is loaded in the probe process with the current user's
OS rights. The `--allow-native-execution` argument makes this an explicit
decision before the loader runs. The editor's shared HEM gateway stages
document writes for review. The only document used by the probe is a generated
256-byte input. The probe checks the complete output before and after a single
Undo/Redo transaction, including a pre-existing pending edit. It also checks a
canceled prompt, a read-only refusal and a zero mask.

## Build and qualify a local copy

Obtain [XorBlock.zip](https://www.hiew.ru/files_hem/XorBlock.zip) separately from
hiewbie. The script checks the archive and `Src/xorblock.c` against their
pinned SHA-256 digests before compiling. The hiewbie repository and release
packages carry the compatibility header, probe and recipes. Keep upstream
archives, source, and built libraries in local working directories. See
the [source and license inventory](../../docs/hem-module-inventory.md#public-source-is-a-starting-point-for-a-native-port)
and [source reuse policy](../../docs/references-and-reuse.md).

Use Python 3.10 or later, the Rust toolchain pinned by the checkout, and a
C11 compiler that targets the same OS and CPU as the probe. From the repository
root on Linux or macOS, set `archive` to the ZIP you obtained and run:

```sh
archive=/absolute/path/to/XorBlock.zip
mkdir -p target/local-hem
cargo build --locked -p hiewbie-hem-rebuild-probe
python3 experiments/hem-rebuild/replay.py --allow-native-execution \
  --keep-library target/local-hem \
  "$archive" target/debug/hiewbie-hem-rebuild-probe \
  > target/local-hem/xorblock-replay.json
```

The output library is `xorblock.so` on Linux or `xorblock.dylib` on macOS.
Use a fresh output directory for another replay. Omit `--keep-library` to
retain only the report. The temporary source is removed after compilation.

On Windows, use an MSVC Developer Command Prompt for the target architecture
and use the probe's `.exe` path in the replay. If passing `--target` to Cargo,
use the executable in `target/<target>/debug`. The library is `xorblock.dll`.
On FreeBSD, [the FreeBSD recipe](freebsd.sh) uses the project's pinned
cross-toolchain and runs both the probe and its library in a FreeBSD 14.5
guest. The [workflow](../../.github/workflows/hem-source-rebuild.yml) gives
the corresponding Windows, RISC-V, and FreeBSD invocations.

To compile locally without loading the module or building the probe, use:

```sh
mkdir -p target/local-hem-build
python3 experiments/hem-rebuild/replay.py --build-only target/local-hem-build \
  "$archive" > target/local-hem-build/xorblock-build.json
```

## Read the qualification record

The JSON report identifies the build environment, compiler and flags, and
SHA-256 digests of the input archive, source, header, replay script and output
library. Compare `native_library_sha256` with the kept library to identify
the exact bytes tested. `qualification: "compile-only"` records compilation.
`qualification: "probe-replay"` also records the execution mode, probe digest,
denial without the native execution grant, and all five behavioral checks.

The [source rebuild workflow](../../.github/workflows/hem-source-rebuild.yml)
exercises Windows x64 and ARM64, both macOS architectures, native Linux x64 and
ARM64, Linux RISC-V under QEMU user-mode translation, and FreeBSD amd64 and ARM64
in full-system guests. Jobs retain JSON reports with the executed library's hash
and test results. The FreeBSD jobs retain their console logs and pinned input
hashes. The workflow retains no upstream source archives or libraries as CI
artifacts.

The [local Linux x86-64 record](../../docs/evidence/hem/xorblock-source-rebuild-linux-x86_64.json)
uses Debian 13, kernel 6.18.64, glibc 2.41, GCC 14.2.0 and Rust 1.101.0.
The probe was built from the Rust sources at
[`6118fc1b`](https://github.com/stokaro/hiewbie/commit/6118fc1b8ae1aad1d2214f941e8427cea7bf732a).
All five checks passed. The library digest matches the earlier Debian 13 run
in [PR #1693](https://github.com/stokaro/hiewbie/pull/1693), which also links
the nine-target qualification.

Production F11 support for rebuilt HEM libraries and the CopyAs rebuild and
clipboard services are tracked in [#253](https://github.com/stokaro/hiewbie/issues/253).
The compatibility header currently covers the calls used by XorBlock.
