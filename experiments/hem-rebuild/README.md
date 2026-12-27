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

## Reproduce

Supply the [official XorBlock.zip](https://www.hiew.ru/files/XorBlock.zip)
recorded in [#250](https://github.com/stokaro/hiewbie/issues/250). The replay
checks the exact archive and source hashes. The archive, extracted source
and compiled library stay outside tracked files.

```sh
cargo build --locked -p hiewbie-hem-rebuild-probe
python3 experiments/hem-rebuild/replay.py --allow-native-execution \
  /path/to/XorBlock.zip target/debug/hiewbie-hem-rebuild-probe
```

On Windows, use an MSVC Developer Command Prompt for the target architecture
and pass the probe's `.exe` path to the Python script. On macOS, the script builds
a `.dylib`. On FreeBSD, `freebsd.sh` uses the project's pinned cross-toolchain
and runs both the probe and its library in a FreeBSD 14.5 guest.

The [source rebuild workflow](../../.github/workflows/hem-source-rebuild.yml)
exercises Windows x64 and ARM64, both macOS architectures, native Linux x64 and
ARM64, Linux RISC-V under QEMU user-mode translation, and FreeBSD amd64 and ARM64
in full-system guests. Jobs retain JSON reports with the executed library's hash
and test results. The FreeBSD jobs retain their console logs and pinned input
hashes. The workflow retains no upstream source archives or libraries as CI
artifacts.

The Linux x86-64 run used Debian 13, kernel 6.18.64, glibc 2.41, GCC 14.2.0
and Rust 1.101. All five checks passed. The source was
`2745669771e42b5685d9c407aed2f925d099336782e7861be9e362a134d06a0e` and the
resulting ELF shared library was
`a98c657ff9c59d984d89adf0200290f8fd600004ce3a1d40e372c114208183`.

The remaining #253 work includes a production loader with explicit native
execution authorization, F11 integration, CopyAs and its clipboard services,
and the separate native Hiewbie SDK.
