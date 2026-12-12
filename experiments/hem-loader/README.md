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
