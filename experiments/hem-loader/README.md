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

## Static translation of the generated HEM fixture

The upstream fixture replays above did not identify a HEM-specific boundary.
The generated `x86-interpreter/module.c` was therefore rebuilt as a PE32 i386
DLL with no imports and an exported `Hem_Load` at virtual address
`0x10001020`. The binary is generated evidence and is not committed.

The recorded fixture is deterministic for the named output path. `rust-lld`
is the linker shipped with Rust 1.100.1; the alternate name makes the GNU COFF
symbol satisfy the undecorated export directive emitted for `Hem_Load`.

```sh
zig cc -target x86-windows-gnu -O2 -ffreestanding -fno-stack-protector \
  -c experiments/hem-loader/x86-interpreter/module.c -o module.obj
rust-lld -flavor link /dll /nodefaultlib /machine:x86 \
  /entry:DllMain@12 /base:0x10000000 /dynamicbase /timestamp:0 \
  /alternatename:Hem_Load=_Hem_Load /out:hemprobe.dll module.obj
```

At the pinned Theseus revision, `tc --exe hemprobe.dll --out output` exited 1
with `unexpected file extension`. The translator's command boundary accepts
`.exe` and `.com`, but not the generated HEM DLL.

At the pinned ARET revision, `--mode info`, `--mode imports`, and `--mode walls`
accepted the DLL. ARET reported zero imports, one recovered function, and no
lift gaps. The exported `Hem_Load` was not one of those recovered functions;
the Wasm attempt with `--entry 10001020` exited 1 with `entry function
0x10001020 was not recovered`. It produced neither C nor Wasm.

These are the first tool-owned failures after feeding both routes the HEM ABI
fixture itself. Neither route reached a HiewGate callback, so static translation
remains deferred rather than negatively qualified for all future tools.
[Machine-readable record](../../docs/evidence/hem-static-hemprobe.json)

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

The exact native `x86-emu` graph was separately resolved with default features
disabled. It contains 62 packages (27 workspace, 35 registry) and contains
neither `unicorn-engine` nor SDL. A clean target build with a warm registry
cache took 56.06 seconds and reached 616 MB maximum RSS on macOS arm64.
[Build and dependency audit](../../docs/evidence/hem-retrowin32-build-audit.json)

The generated host lifecycle was then run once cold and 100 more times, each in
a new interpreter process. Cold wall time was 83.5 ms; warm process p50 was
15.4 ms, p95 was 30.9 ms, and a separately timed process reached 9.24 MB peak
RSS. These figures deliberately do not claim latency for a retained plugin
instance. [Raw timing samples](../../docs/evidence/hem-retrowin32-macos-metrics.json)

A conditional generated fixture also makes the in-guest gateway invoke a guest
callback before the gateway returns. The module checks the callback input,
writes a known payload, and returns a known value. The host verifies that value
and payload while its gateway-active guard is still set. Both gateway and
callback remain x86 code in the same emulated address space: this checks packed
ABI and indirect calls, not suspension or re-entry across a Rust/JavaScript
runtime boundary. Build `module.c` and `host.c` with `-DPROBE_NESTED_CALLBACK` and the
same PE32 command above, adding `-march=i586 -mno-sse -mno-sse2 -mno-mmx`, then
run the checked reducer:

```sh
python3 experiments/hem-loader/probe_retrowin32_nested.py \
  "$retrowin32" "$nested_build"
```

The macOS arm64 run returned zero after both callbacks and retained the exact
trace and artifact identities in the
[nested-callback record](../../docs/evidence/hem-retrowin32-nested-callback.json).

The same PE32 host and DLL ran under WOW64 in Windows Server Core
10.0.20348.5499 in a Hyper-V container. The host printed `reload started with
fresh guest state` and exited 0. A separate
[machine-readable Windows helper record](https://github.com/stokaro/hiewbie/blob/0f71ef1e/docs/evidence/hem/windows-helper-reference.json)
retains 14 scenarios over nine original modules, complete reports, hashes, and
changed bytes. That native-helper record uses different input documents and is
not claimed as byte-for-byte agreement with this portable replay. The pinned
interpreter's `FreeLibrary` shim returns success without unmapping the module.
A working adapter would need its own guest isolation and teardown strategy.
Browser execution of this interpreter is qualified separately below.

## Original PE32 modules through a fixture gateway

The same retrowin32 revision and Windows WOW64 ran the original binaries for
PeEntryPointHere 1.05 and XorBlock 1.00 from the [official HEM catalog][hem-catalog].
`original_host.c` supplies the published packed interface and a deliberately
small gateway inside the guest. The fixture uses a generated 1 KiB PE32
document. Reads return the staged document bytes. Writes can target the PE
header or one four-byte marked block, depending on the scenario. All changes
remain in the fixture's private buffer.

In the accept scenario, PeEntryPointHere maps raw offset `0x210`, reads the
PE-header pointer and header, and requests a 248-byte write at `0x80`. The
fixture accepts the full write only when it changes the expected entry point
from RVA `0x1000` to `0x1010` and preserves all other bytes. XorBlock requests
four bytes of storage, reads the marked block at `0x210`, and proposes its
four-byte XOR using ASCII `A`. Both request a reload. The gate returns the
read count and returns zero after a successful write. Returning the write
count instead produced an error in the original PeEntryPointHere invocation.

The same six guest program builds had matching output on macOS arm64 with the
interpreter and on Windows Server Core 10.0.20348.5499 under WOW64. Before each
run, a fresh process loaded the module and initialized its entry point. The
test asserted the complete staged document and return flags before exiting 0.

| Module | Guest response and permission | Entry result | Reads | Writes | Reload requested | Staged document |
| --- | --- | ---: | ---: | ---: | --- | --- |
| PeEntryPointHere | Accept | 0 | 2 | 1 | Yes | Expected PE header change |
| PeEntryPointHere | Decline confirmation | 0 | 0 | 0 | No | Unchanged |
| PeEntryPointHere | Deny write access | 302 | 0 | 0 | No | Unchanged |
| XorBlock | Accept | 0 | 1 | 1 | Yes | Expected four-byte transform |
| XorBlock | Cancel the input prompt | 0 | 0 | 0 | Yes | Unchanged |
| XorBlock | Deny write access | -17 | 0 | 0 | No | Unchanged |

Both registrations leave the HEM unload callback empty. `FreeLibrary` returns
success on both hosts. The generated fixture above separately tests whether
module globals survive unloading. The XorBlock cancel case shows why the host
must discard a reload request on cancellation even when the module returns
success. The Windows run used the independently authored host. The scripted
replies, coarse guest bounds and in-memory document establish behavior for these
pinned DLLs. A supported adapter still needs isolated execution, full guest-address
validation, user-controlled continuations and the editor's revision and transaction
checks.

### Dynamic XorBlock Win32 shim trace

The exact interpreter revision was rebuilt with the one-line
[dispatcher instrumentation](retrowin32-win32-trace.patch). It records the
guest return address and `Shim.name` immediately before dispatch. The bounded
[trace probe](probe_retrowin32_win32_trace.py) reruns XorBlock accept, cancel,
and read-only scenarios, requires their existing exact guest contract, and
separates calls originating inside the relocated module image from calls in the
generated host.

```sh
patch -p1 -d "$retrowin" < \
  experiments/hem-loader/retrowin32-win32-trace.patch
CARGO_TARGET_DIR="$trace_target" cargo +1.100.1 build --locked \
  -p retrowin32 --no-default-features --features x86-emu
python3 experiments/hem-loader/probe_retrowin32_win32_trace.py \
  "$trace_target/debug/retrowin32" "$guest_build" "$xor_module"
```

The result contains 50 matrix rows derived from the checked static inventory:
22 shimmed imports were reached, 21 ordinary shims were not reached, and all
seven `todo!()` panic stubs were not reached. Each scenario made 40
module-origin calls. Five unique generated-host calls were recorded separately
and excluded from the module result by caller address. Passing these scenarios
does not qualify the 28 unreached imports. [Machine-readable trace and complete
call order](../../docs/evidence/hem-retrowin32-xor-win32-trace.json)

Download `PeEntryPointHere105.zip` and `XorBlock.zip` from the official catalog,
extract the two `.hem` members outside the repository, and set `pe_module` and
`xor_module` to those files. The replay verifies both original member hashes.
Use the LLVM tools and isolated build directory described above and generate
`kernel32.lib` with the same command.

```sh
for kind in pe xor; do
  for policy in 0 1 2; do
    set --
    if [ "$kind" = xor ]; then set -- -DPROBE_XOR; fi
    name="$kind-$policy"
    "$llvm_tools/clang" --target=i686-pc-windows-msvc -O2 -march=i586 \
      -mno-sse -mno-sse2 -mno-mmx -Wall -Wextra -Werror -ffreestanding \
      -fno-stack-protector "$@" "-DPROBE_POLICY=$policy" \
      -c "$fixture/original_host.c" -o "$name.obj"
    "$lld" -flavor link /nodefaultlib /machine:x86 /subsystem:console /entry:start \
      /timestamp:0 "/out:$name.exe" "$name.obj" kernel32.lib
  done
done
python3 "$replay_script" "$retrowin32" "$PWD" "$pe_module" "$xor_module"
```

Set `replay_script` to `experiments/hem-loader/probe_original_hem.py` using an
absolute path. The interpreter appends `.dll` when loading a `.hem` name. The
runner stages the verified bytes under that name for each run. On Windows,
place the original `.hem` filenames next to the six executables. Run each
executable from that directory and compare its output and exit status to the
report. Verify the final sentinel as well as status 0, since the interpreter
may exit successfully after reaching its CPU instruction limit.

### Native Linux x86-64 interpreter replay

All six cases also passed on Linux x86-64. The same six generated guest
executables and two original DLLs produced identical checked traces in the
Linux and macOS ARM64 interpreters. The [Linux replay record](linux-original-replay.json)
identifies the exact source archive, compiler, base image, interpreter binary,
and generated executables. The trace retains the guest exit, initialization,
entry result, reload flags, gateway call counts, unload behavior, and final
byte assertion for each case.

Reproduce the build with the locked retrowin32 command above in the pinned
Rust image from the record. Run the existing Python replay there with the
newly built interpreter and the same guest directory. The execution container
had networking disabled, all Linux capabilities dropped, and a 1 GiB memory
limit and 128-process limit. Its input archive held only the interpreter, six
generated executables, two checked public modules, and replay script. When
feeding a macOS-created tar archive to this restricted Linux container, omit
extended attributes and use `tar --no-same-owner` to extract it. The limit
and timeout apply to this fixture run. They do not qualify a production guest
boundary or the shared editor transaction bridge.

### Reviewed bytes through the shared editor

Rebuild the six generated guest executables with `-DPROBE_EDIT_REPORT` added
to the C compiler arguments above. Run the same replay with
`--transaction-report` to require the generated document baseline and each
changed byte from the guest. The runner checks the guest exit and final
sentinel before it accepts a report. It also checks the fixed baseline size,
the expected count, sorted unique offsets, and original byte values.

The host sets the authorization. The PE-header test grants the reviewed
248-byte header range even though the cursor is in a different section. The
XorBlock test grants just the four bytes of the marked block. [Observed
proposals](transaction-proposals.json) contain the one effective header edit,
the four effective XOR edits, and empty proposals for cancel and read-only.
Linux x86-64 and macOS ARM64 produced identical baselines and changes.

The [development integration test](../../crates/hiewbie-core/tests/hem_transaction_bridge.rs)
binds each proposal to a host ticket, an opaque document revision, and the
granted range. At approval it checks the current original bytes before
passing all writes to the editor as one undoable command. The test exercises
overlap rejection, size and range limits, an intervening edit, a different
document with identical bytes, a superseded review, no-op output, rejection,
and read-only enforcement. A rejection retains existing pending bytes and the
redo chain. The regular regression suite uses an active edit transaction and
recorded guest output. A separate opt-in test runs the same commit boundary
against live interpreter and browser-worker replies.

```sh
cargo test --locked -p hiewbie-core --test hem_transaction_bridge
```

The runner limits each fixture interpreter process to 500,000 guest steps,
15 seconds of elapsed time, and 64 KiB of combined standard output and error.
It terminates its POSIX process group on timeout or excess output and signals
the direct process when the host restricts group signals. The Python tests
exercise both limits and a fresh successor process. These are fixture
limits. A runtime that waits for interactive input needs a separate waiting
budget and validated instruction and host-call accounting.

#### Live document and transaction replay

Build the six original-module probe executables with `-DPROBE_LIVE_DOCUMENT`
and `-DPROBE_EDIT_REPORT`, in addition to the module and policy defines above.
The guest reads exactly 1,024 bytes from `hem-document` before initializing the
original DLL. The macOS interpreter uses a separate copy in the run's temporary
directory. The browser worker serves one read-only virtual file and supplies no
handle to real storage. Both paths use the same generated host executable.

The [opt-in integration test](../../crates/hiewbie-core/tests/hem_transaction_bridge.rs)
opens the generated PE in the real shared editor, stages two edits, captures its
logical bytes, and starts both host review tickets before launching the guests.
XorBlock transforms the already edited input byte `31` into `70`. PeEntryPointHere
updates the remote header field, outside the cursor's section. The unrelated
pending edit remains intact. Both replies leave document bytes unchanged until
the user decision. Approval applies exact bytes in one Undo/Redo step and retires
the ticket. Guest cancellation and guest read-only cases report empty write sets.
The host also rejects an otherwise valid reply after an intervening edit or when
the editor is read-only. The Rust test verifies the complete source snapshot and
result bytes.

The live test passed on macOS ARM64 with the pinned retrowin32 interpreter and
again with Chrome 159 running the original modules in dedicated WebAssembly
workers. The Rust editor and review assertions run in the test process for both
backends. A Linux x86-64 container with networking disabled replayed the same
snapshot through the native interpreter. Its six guest traces and proposals
matched macOS exactly. [Replay record](live-editor-replay.json).

A separate regression exercises a four-byte grant near 1 TiB and rejects the
truncated 32-bit alias. The shared editor uses bounded reads to apply that
change. The original guest runs use the 1 KiB profile.

```sh
export HIEWBIE_HEM_GUESTS="$build_dir"
export HIEWBIE_HEM_PE_MODULE="$pe_module"
export HIEWBIE_HEM_XOR_MODULE="$xor_module"
HIEWBIE_HEM_INTERPRETER="$retrowin32" \
  cargo test --locked -p hiewbie-core --test hem_transaction_bridge \
  live_original_modules_round_trip_through_the_shared_editor -- --ignored --nocapture
HIEWBIE_HEM_CHROME="$chrome" HIEWBIE_HEM_BROWSER_GLUE="$glue" \
  cargo test --locked -p hiewbie-core --test hem_transaction_bridge \
  live_original_modules_round_trip_through_the_shared_editor -- --ignored --nocapture
```

This research route uses the selected, hash-checked modules and a generated
document. The stock native interpreter's filesystem mapping remains a limitation.
The regular extension menu and editor dialogs still need adapter wiring.

### Original HEM modules in Chrome workers

All six `PROBE_EDIT_REPORT` guests ran in Chrome 159 on Apple Silicon. Each
case started a fresh dedicated worker. The original module bytes, guest
exit, final sentinel, return flags, gateway call counts, baseline, and changed
bytes matched the native fixture evidence. The browser host grants read-only
access to the one generated executable and one verified DLL in each worker.
It does not grant filesystem access to the browser or expose guest GUI, audio,
or timers. The [browser replay record](browser-original-replay.json) identifies
the tested module and records import names, guest fingerprints and results.

The upstream glue uses `Window.performance` for time. The
[experiment patch](retrowin32-worker.patch) instead reads `performance` from
the browser global, which is available in workers. The patch targets the
[Apache-2.0 retrowin32 source at `7c92430`](https://github.com/evmar/retrowin32/tree/7c9243072755da54054bcaa9e1351371af638ded)
and applies only in an external source checkout.
[Upstream license](https://github.com/evmar/retrowin32/blob/7c9243072755da54054bcaa9e1351371af638ded/LICENSE)
· [Worker performance API](https://developer.mozilla.org/en-US/docs/Web/API/WorkerGlobalScope/performance).

The module is 2,075,504 bytes. Its linear memory reached 257.94 to 258.06 MiB
across the six cases and has a 320 MiB maximum. These are WebAssembly page
counts rather than browser process memory measurements. A two-instruction
budget stopped after the first 59-instruction batch, then a fresh worker
completed the case. The upstream counter checks at batch boundaries. The host
also enforces a 15-second worker deadline and a 64 KiB output budget. Each
recorded timing is one browser execution and excludes fetching and compiling
the WASM module. It provides no cold-start percentile or browser-wide memory
guarantee.

Wasmi 2.0.6 validated the exact browser artifact, including its 5,120-page
memory maximum. Instantiation with an empty linker failed on the first of
65 JavaScript imports. This establishes browser-worker execution of the
original DLLs through the fixture gateway. A host-independent Wasmi route
would require an adapter that supplies or removes those dependencies.

Build in an external checkout of the pinned revision with Rust 1.100.1 and
[wasm-bindgen CLI 0.2.100](https://github.com/wasm-bindgen/wasm-bindgen/releases/tag/0.2.100).
Set `hiewbie` to the repository root, `retrowin` to the external checkout,
`retrowin_target` to an external Cargo target directory, and `glue` to an
output directory. Then run the browser probe on the six already generated
`PROBE_EDIT_REPORT` executables.

```sh
patch -p1 -d "$retrowin" < "$hiewbie/experiments/hem-loader/retrowin32-worker.patch"
(
  cd "$retrowin"
  sysroot=$(rustc +1.100.1 --print sysroot)
  export RUSTFLAGS="--remap-path-prefix=$retrowin=/retrowin32 --remap-path-prefix=$sysroot=/rust-toolchain --remap-path-prefix=$HOME/.cargo/registry=/cargo-registry"
  CARGO_TARGET_DIR="$retrowin_target" cargo +1.100.1 rustc --locked -p glue \
    --features x86-emu --target wasm32-unknown-unknown --release -- \
    -C link-arg=--max-memory=335544320
)
wasm-bindgen --out-dir "$glue" --target web --reference-types \
  "$retrowin_target/wasm32-unknown-unknown/release/glue.wasm"
node "$hiewbie/experiments/hem-loader/probe_retrowin32_chrome.mjs" \
  "$glue" "$build_dir" "$pe_module" "$xor_module" "$chrome"
cargo +1.100.1 run --locked --manifest-path "$hiewbie/experiments/wasm-plugins/Cargo.toml" \
  --bin check_import_free_linkage -- "$glue/glue_bg.wasm"
```

#### Asynchronous prompt replies and cancellation

Build the `accept` and `cancel` executables for both modules again with
`-DPROBE_INTERACTIVE` in addition to `-DPROBE_EDIT_REPORT`. Place those four
files in `interactive_dir` and pass that directory as the last argument to
`probe_retrowin32_chrome.mjs` after the Chrome path. The six scripted cases
still use `build_dir`.

In each interactive run the generated host's synchronous HEM gateway reads
one byte per prompt from a read-only virtual reply file. The worker asks the
browser page for a decision, then waits on one shared 32-bit cell separate from
guest memory. The page answers on a later event-loop turn. The local server
supplies COOP and COEP for [cross-origin isolation](https://developer.mozilla.org/en-US/docs/Web/API/Window/crossOriginIsolated).
The worker's wait has a five-second deadline. The page pauses the active
execution clock during this wait and starts it again when it delivers a reply.

For each original DLL, the test terminates a worker during the prompt,
withholds the reply until a second worker exits with a prompt timeout, and
then runs independent workers for acceptance and denial. A timed-out guest
returns no byte proposal. Accepted changes and declined proposals match the
native fixture. A timeout ends the guest call through a normal short read.
Throwing a JavaScript exception through the Wasm import can leave a borrowed
wasm-bindgen object that must be discarded with its worker.

This fixed reply format does not implement live editor dialogs, repeated prompts
within one module invocation, or simultaneous independent prompts. HEM-to-HEM
discovery and portable runtime re-entry also remain production adapter work.
The generated callback fixture above does not qualify those paths.

#### Worker failure isolation and resource limits

The browser runner also exercises ten failure cases for each selected original
module. Nine generated PE32 hosts use `PROBE_FAULT=1` through `9`; the tenth
input is a two-byte malformed executable. Every case gets a dedicated worker.
After the worker fails or reaches a limit, the runner starts a fresh worker and
requires the normal accept case to produce the independently validated trace
and byte proposal. [Failure replay record](browser-failure-replay.json).

| Case | Trigger | Required result |
| --- | --- | --- |
| `abort` | Exit after an original module writes to its private staged document | No proposal leaves the worker |
| `spin` | Infinite guest loop after the private write | The 500,000-instruction limit ends the worker |
| `services` | Out-of-range document read, invalid guest pointer, oversized allocation, and ungranted DLL load | Every request is denied |
| `output` | More than 64 KiB of combined output | The output limit traps the worker |
| `illegal` | `UD2` after the private write | The undefined instruction traps the worker |
| `repeat` | A 2 MiB `REP STOSB` after the private write | The operation completes, demonstrating that instruction count alone is not a host-work limit, then the worker exits without a proposal |
| `entry` | Lookup of a missing initializer export | The lookup is rejected before module entry |
| `read` | Repeated reads of the pinned module | The 192 KiB aggregate read limit traps the worker |
| `open` | Repeated opens of the generated executable | Open callback 33 is rejected after 32 allowed callbacks |
| `malformed` | Truncated PE input | Loading traps before guest execution |

The worker has separate fixed budgets. Initialization must finish within eight
seconds. Active execution gets 15 seconds and 500,000 guest instructions. A
prompt wait has its own five-second budget and does not consume active execution
time. Combined guest output and host log messages are limited to 64 KiB. Error
diagnostics returned to the runner are limited to 4 KiB. File contents are
limited to 64 KiB each, aggregate successful reads to 192 KiB, and file-open
callbacks to 32. The 320 MiB WebAssembly linear-memory maximum remains separate
from browser-process memory.

The opt-in shared-editor test supplies the editor's exact logical snapshot to
the same fault hosts. For all 20 failures it verifies that no proposal was
published, the failed review ticket cannot be approved or completed later, and
the document bytes and generation remain unchanged. The clean successor's
proposal must equal the corresponding normal live proposal. The existing test
then approves that normal proposal as one command and checks Undo and Redo.

Build fault guests with the same compiler and linker command used above. Add
`-DPROBE_EDIT_REPORT`, `-DPROBE_POLICY=0`, and `-DPROBE_FAULT=N`, where `N` is
1 through 9. Add `-DPROBE_XOR` for XorBlock. For the live-editor replay also
add `-DPROBE_LIVE_DOCUMENT`. The runner creates the malformed case itself.

```sh
node "$hiewbie/experiments/hem-loader/probe_retrowin32_chrome.mjs" \
  "$glue" "$build_dir" "$pe_module" "$xor_module" "$chrome" \
  --fault-recovery "$fault_dir"

export HIEWBIE_HEM_GUESTS="$build_dir"
export HIEWBIE_HEM_FAULT_GUESTS="$live_fault_dir"
export HIEWBIE_HEM_PE_MODULE="$pe_module"
export HIEWBIE_HEM_XOR_MODULE="$xor_module"
HIEWBIE_HEM_CHROME="$chrome" HIEWBIE_HEM_BROWSER_GLUE="$glue" \
  cargo test --locked -p hiewbie-core --test hem_transaction_bridge \
  live_original_modules_round_trip_through_the_shared_editor -- --ignored --nocapture
```

This evidence is scoped to the pinned interpreter, browser artifact, two
selected modules, generated hosts, and the listed failures. The execution
server binds to loopback and its content-security policy denies external network
access.
Malformed relocations, failing imported dependencies, recursive HEM calls,
regular editor menu and dialog wiring, and browser-wide memory and latency
qualification remain open adapter work.

## Independent Unicorn execution oracle

The opt-in [Unicorn probe](probe_unicorn_hem.py) supplies an independent CPU
and host-call scheduling comparison. It is not part of hiewbie, the retrowin32
experiment, or any release graph. It accepts only the hash-pinned
PeEntryPointHere 1.05 DLL, maps at most 144 KiB of guest memory, implements six
HEM gateway operations over a generated in-memory PE document, and enforces
per-segment instruction and time limits. The original module stays outside the
repository.

Five cases run at the preferred and a relocated image base under two scheduling
policies: accepted PE32, accepted PE32+, declined confirmation, denied write
access, and a cursor outside the mapped image. Every case compares the complete
result with independently calculated bytes. Two hundred additional warm
accepted operations run per base and policy, for 20 functional cases and 800
timed operations on each host.

The same probe passed natively on macOS 27.2.1 arm64 and in a Linux x86-64
container. Handling noninteractive gateway calls inside the callback instead
of returning to the Python loop produced warm p50 values of 0.449–0.452 ms on
macOS and 0.513–0.557 ms on Linux. The corresponding p95 ranges were
1.714–19.110 ms and 0.807–0.858 ms; the noisy macOS tail is retained in the raw
record. Measured process peak RSS was 34,996,224 bytes and 35,901,440 bytes.
These timings include the Python adapter and an immediate synthetic UI answer,
but exclude real UI, disk I/O, startup, and a native Windows baseline. They are
latency observations for this small module, not emulator slowdown or
bulk-transform throughput. [Compact results](../../docs/evidence/hem-unicorn-portable.json)
are generated from the complete [macOS](../../docs/evidence/hem-unicorn-macos-raw.json)
and [Linux](../../docs/evidence/hem-unicorn-linux-raw.json) reports.

On the tested Mac, a restricted filesystem sandbox denied the cache-line
`sysctl` used by Unicorn. Its fallback read of `CTR_EL0` then trapped. The same
wheel and probe passed outside that sandbox. This does not invalidate the
native Apple Silicon result, but it leaves a signed application sandbox as a
separate qualification boundary.

Create an isolated Python 3.12 environment. The requirements file pins the
two accepted macOS arm64 and Linux x86-64 Unicorn wheels and the pure-Python PE
reader by SHA-256. Download the original archive from the official catalog,
verify archive SHA-256
`d823be6a639e3149def16354e371e91f8645d7e2d8e5a495c77fa9f416d097b9`,
and supply the extracted DLL path:

```sh
python3 -m venv "$venv"
"$venv/bin/python" -m pip install --only-binary=:all: --require-hashes \
  -r experiments/hem-loader/unicorn-requirements.txt
"$venv/bin/python" experiments/hem-loader/test_unicorn_hem.py
"$venv/bin/python" experiments/hem-loader/probe_unicorn_hem.py \
  "$pe_module" --repeats 200
python3 experiments/hem-loader/summarize_unicorn_hem.py \
  docs/evidence/hem-unicorn-macos-raw.json \
  docs/evidence/hem-unicorn-linux-raw.json
```

The reducer rejects a failed probe, an unexpected module hash, incomplete host
or scheduling matrices, nonexact document results, changed inputs, mismatched
limits, and any report with fewer than the recorded 200 warm operations per
run. Its output is the checked compact record above.

Unicorn 2.1.4 is GPLv2 and uses a native library. It is useful as a development
oracle, but it is not selected for an MIT hiewbie release or for the browser.
The [portable HEM decision](../../docs/adr/0011-portable-hem-runtime.md) instead
keeps the already qualified pure-Rust interpreter route for restricted
implementation work and defers static translation.

## Static inventory of public HEM releases for #159

The [input manifest](inventory-inputs.json) identifies 13 publicly distributed
archives and the exact ZIP paths, lengths, and hashes for 16 HEM modules and
four companion DLLs. It includes PeEntryPointHere, XorBlock, the three SDK 0.54
samples, and a representative dependency sample from the [official catalog][hem-catalog].
The hashes identify these public releases. The archive contents remain local.
Only the selected PE metadata is retained in the [observed inventory](inventory-observed.json).

Every examined file is an x86 PE32 DLL. All 16 HEM files export `Hem_Load`.
The report records loader and exported entry points separately, preferred image
ranges, section permissions, ordinary and delayed imports, named and ordinal
symbols, relocation types, and TLS and CLR directory markers. No selected file
declares a static TLS directory or a delay-import directory. The generated
test supplies both an ordinary import by ordinal and a delay import by name.
Four images declare a CLR directory. LLVM 23.1.6 `llvm-readobj` independently
agreed on all 20 loader entry points, ordinary import-name multisets, and
export ordinal/name/RVA triples.

| Dependency class | Observed static metadata | Separate evidence and remaining runtime work |
| --- | --- | --- |
| Small gateway-focused operation | PeEntryPointHere has no static imports and declares base relocations. | The fixture above exercised its PE-header edit in retrowin32 and WOW64. |
| Transform and CRT state | XorBlock has 50 named `KERNEL32.dll` imports, including the TLS API and dynamic loader calls. | The fixture exercised the transform, cancellation, and write denial. The remaining Win32 calls require tracing. |
| Clipboard and crypto | CopyAs imports `USER32.dll` clipboard operations. Hashes imports the same clipboard surface and `bcrypt.dll` hashing functions. | Clipboard and crypto behavior have no runtime evidence here. |
| HEM-to-HEM services | HiewLua and CalcLuator import `HiewLua.dll`. SciView imports `USER32.dll` and `GDI32.dll`; CalcLuator also imports `ShellExecuteA`. | The catalog describes CalcLuator as a consumer of both HiewLua and SciView. Discovery and inter-module calls require runtime tracing. |
| Embedded language and format runtimes | The PyHiew archive supplies distinct modules importing `python27.dll` and `python25.dll`. Kiewtai lists `KERNEL32.dll` and `SHLWAPI.dll`. | The catalog describes the Kaitai format runtime. Its footprint and gateway use remain unmeasured. |
| GUI, managed code, and elevation | The Entropy Analyzer and PInvoke Viewer modules and GUI DLLs all have CLR markers. Elevate imports `ShellExecuteExA`. | The catalog describes Elevate's UAC behavior. These modules remain outside the initial one-module gateway tests. |

Reproduce the JSON with [pefile 2024.8.26](https://github.com/erocarrera/pefile/tree/4b3b1e2e568a88d4f1897d694d684f23d9e270c4)
(MIT). The isolated requirements file pins the [PyPI wheel](https://pypi.org/project/pefile/2024.8.26/)
by SHA-256. It has no runtime dependencies. Set `archive_dir` to a directory
containing the named downloads from the input manifest. From the repository root:

```sh
python3 -m venv "$venv"
"$venv/bin/python" -m pip install --only-binary=:all: --require-hashes \
  -r experiments/hem-loader/inventory-requirements.txt
"$venv/bin/python" -m unittest discover -s experiments/hem-loader -p 'test_inventory_hem.py'
"$venv/bin/python" experiments/hem-loader/inventory_hem.py "$archive_dir" > "$report"
cmp "$report" experiments/hem-loader/inventory-observed.json
```

The reader checks archive and member identities before parsing, reads selected
members into bounded buffers without extracting them, and gives each PE parser
subprocess ten seconds. These limits apply to the static inventory command.
Dynamic measurements and execution limits are separate research work. The
Python dependency is local to this experiment and does not enter editor builds.

[hem-catalog]: https://www.hiew.ru/hem.html
