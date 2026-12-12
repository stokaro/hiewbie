# Windows DLL machine compatibility probe

This is a generated MIT-licensed fixture for [the HEM adapter decision](../../docs/adr/0007-extension-boundary.md).
It exercises Windows loader architecture matching with one exported arithmetic
function, independent of HIEW and its SDK. The two programs load only
the two fixtures named in the source from the program directory. Run them from
a directory containing only the artifacts generated here.

Build with llvm-mingw or equivalent Windows target compilers. Run the two
executables on x64 Windows where WOW64 is available.

```sh
i686-w64-mingw32-clang -O2 -shared module.c -o probe-x86.dll
x86_64-w64-mingw32-clang -O2 -shared module.c -o probe-x64.dll
i686-w64-mingw32-clang -O2 probe.c -o host-x86.exe
x86_64-w64-mingw32-clang -O2 probe.c -o host-x64.exe
```

Observed with llvm-mingw 20261117 UCRT cross-builds on macOS and the x64
Windows Server Core container reporting NT 10.0.20348.0. The x64 process ran
natively and the x86 process ran under WOW64. Both programs exited 0.

```text
host=64-bit dll=probe-x86.dll loader-error=193
host=64-bit dll=probe-x64.dll result=42
host=32-bit dll=probe-x86.dll result=42
host=32-bit dll=probe-x64.dll loader-error=193
```

An ARM64 DLL also cross-built with `aarch64-w64-mingw32-clang` and identified
as PE32+ AArch64. ARM64 runtime and an actual HEM gateway are outside the
observed results. No licensed HIEW files are needed by or shipped with the probe.

## ARET WASM fixture replay for #159

This separate probe replays the seven cases named by ARET's own
[`tests/wasm_target.rs`](https://github.com/aciderix/Automatic-reverse-engineering-toolkit/blob/0708c37f65bdf6f0dc5a92e9bdf6398fd6169792/tests/wasm_target.rs)
at revision `0708c37f65bdf6f0dc5a92e9bdf6398fd6169792`. The runner reads the
fixture names and expected output from that checkout. It requires a working
WASI compiler and runtime, produces a report even when fixture translation
fails, and returns a failing exit status unless all seven fixtures produce
the expected output with a zero Wasmtime exit status. ARET and its fixture
binaries stay in the external checkout.

Build the external checkout with `cargo +1.100.1 build --locked --bin aret`,
then run the probe from the hiewbie checkout. Set the paths to the verified
checkout, compiled translator, SDK directory, and runtime executable.

```sh
python3 experiments/hem-loader/probe_aret_wasm.py \
  "$aret_source" "$aret_binary" "$wasi_sdk" "$wasmtime_binary" aret-wasm-output
```

On macOS arm64, a generated C preflight compiled and ran with wasi-sdk 30
(Clang 21.1.4) and Wasmtime 51.0.0. The archive checksums came from the official
[wasi-sdk release](https://github.com/WebAssembly/wasi-sdk/releases/tag/wasi-sdk-30)
and [Wasmtime release](https://github.com/bytecodealliance/wasmtime/releases/tag/v51.0.0).
The pinned ARET source archive SHA-256 was
`fe1caaa7dd191cc7a72d6c250ff44d2c7e4b1b3c1e59e84e06595c790679639e`.

All seven fixtures reached C compilation and failed with exit status 1. The
shared C runtime includes `pwd.h` in its Win32 username adapter and uses
`popen` in its C runtime adapter. Clang reported the missing header and
rejected the conversion of the undeclared `popen` result to `FILE *`.
No fixture produced a WASM module. This is a failure of the pinned translation
path at its shared runtime boundary. A separate HEM adapter would need its own
bounded services and evidence on real HEM modules.
[Per-fixture results](../../docs/evidence/hem-aret-wasm.json)

## Theseus WinAPI browser fixture for #159

At [Theseus revision `33ca29dc`](https://github.com/evmar/theseus/tree/33ca29dc44cb914f7443aa5df90e8081820d1f67),
the shipped WinAPI example contains a previously translated executable. Its
worker ran in headless Chromium and wrote exactly `hello` to the upstream
console. This establishes that the upstream example can execute in its browser
host. The built module requires the shared-memory worker and wasm-bindgen
host. Translation of a new DLL and the HEM callback ABI are separate tests.

The upstream shell script expects `winapi.wasm`, while the locked package
manifest names the emitted `cdylib` `winapi_lib.wasm`. Pass that actual path to
wasm-bindgen and use `--out-name winapi` so the upstream worker finds it.
Chromium reached cross-origin isolation when the loopback Vite server sent
COOP and COEP headers. The replay starts a fresh browser profile and supplies
these headers locally.

Build in the external Theseus checkout with nightly `2026-12-11`, `rust-src`,
and the upstream linker settings. Use a matching wasm-bindgen CLI `0.2.121`.

```sh
theseus_links='-Ctarget-feature=+atomics -Clink-args=--shared-memory -Clink-args=--max-memory=1073741824 -Clink-args=--import-memory -Clink-args=--export=__heap_base -Clink-args=--export=__wasm_init_tls -Clink-args=--export=__tls_size -Clink-args=--export=__tls_align -Clink-args=--export=__tls_base'
theseus_sysroot=$(rustc +nightly-2026-12-11 --print sysroot)
theseus_registry="${CARGO_HOME:-$HOME/.cargo}/registry"
theseus_paths="--remap-path-prefix=$HOME=/build-home --remap-path-prefix=$PWD=/theseus --remap-path-prefix=$theseus_target=/target --remap-path-prefix=$theseus_sysroot=/rust-toolchain --remap-path-prefix=$theseus_registry=/cargo-registry"
CARGO_TARGET_DIR="$theseus_target" RUSTFLAGS="$theseus_links $theseus_paths" \
  cargo +nightly-2026-12-11 build --locked -F wasm_worker --lib \
    -Z build-std=std,panic_abort --target wasm32-unknown-unknown -p winapi-exe
wasm-bindgen --out-dir web/exe/winapi --out-name winapi --typescript \
  --target web --reference-types \
  "$theseus_target/wasm32-unknown-unknown/debug/winapi_lib.wasm"
npm --prefix web ci --no-audit --no-fund
```

Run the probe from hiewbie with the paths to the external `web` directory
and the Chromium executable. `$theseus_target` is a separate build directory.

```sh
node experiments/hem-loader/probe_theseus_chrome.mjs "$theseus_source/web" "$chrome"
```

The recorded worker ran the path-remapped artifact in Chromium 159 on macOS
arm64. [Browser fixture results](../../docs/evidence/hem-theseus-wasm.json)

## retrowin32 PE32 interpreter fixture for #159

At [retrowin32 revision `7c92430`](https://github.com/evmar/retrowin32/tree/7c9243072755da54054bcaa9e1351371af638ded),
the native headless interpreter loaded a generated PE32 DLL in a PE32 guest.
The host and module run inside the same guest address space. The fixture checks
process attach, the `Hem_Load` export, guest entry and unload callbacks, and
two calls into a minimal guest gateway carrying offsets above 4 GiB. It models
only the interface fields used by the fixture. The input DLL is generated from
local source and uses no HIEW executable, module, or proprietary header.

Build the external checkout with `cargo +1.100.1 build --locked -p retrowin32
--no-default-features --features x86-emu`. In a clean output directory, set
`fixture` to the absolute path of `experiments/hem-loader/x86-interpreter`,
`llvm_tools` to the LLVM bin directory, `lld` to a linker binary that accepts
`-flavor link`, and `retrowin32` to the built interpreter.

```sh
"$llvm_tools/llvm-dlltool" -m i386 -k -d "$fixture/imports.def" -l kernel32.lib
for source in module host; do
  "$llvm_tools/clang" --target=i686-pc-windows-msvc -O2 -ffreestanding \
    -fno-stack-protector -c "$fixture/$source.c" -o "$source.obj"
done
"$lld" -flavor link /dll /nodefaultlib /machine:x86 /entry:DllMain@12 \
  /base:0x10000000 /dynamicbase /timestamp:0 /out:hemprobe.dll module.obj
"$lld" -flavor link /nodefaultlib /machine:x86 /subsystem:console /entry:start \
  /timestamp:0 /out:host.exe host.obj kernel32.lib
"$retrowin32" --exit-after 200000 host.exe
```

Observed on macOS arm64 with Clang 23.1.6 and the Rust 1.100.1 linker. The
fixture produced the following guest output and returned status 20. A fresh
reload would print `reload started with fresh guest state` and exit 0.

```text
loaded PE32 DLL
Hem_Load registered entry and unload
two 64-bit gateway round trips and HEM unload passed
FreeLibrary returned success
reload retained guest state
```

The same PE32 host and DLL ran under WOW64 in Windows Server Core
10.0.20348.5499 in a Hyper-V container. The host printed `reload started with
fresh guest state` and exited 0. The pinned interpreter's `FreeLibrary` shim
returns success without unmapping the module. A working adapter would need its
own guest isolation and teardown strategy. Browser execution of this interpreter
and original HEM module coverage remain open.
