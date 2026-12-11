# Wasm plugin research

This isolated workspace evaluates issue [#154][research]. It builds a
fixed-length block complement in C and Rust, runs the exact generated
Core Wasm files through Wasmi on the native host and in a Chromium worker,
and compares a C implementation of the same operation exposed as a WIT
component through Wasmtime and a generated browser adapter. All fixtures
and code in this experiment are independently authored.

## Reproduce

Use Rust 1.100.1 with `wasm32-unknown-unknown`, Clang with the Wasm backend,
`wasm-ld`, Python 3 on Unix, Node 22 or newer, Chromium, and Wasmtime 36.0.12.
The [research workflow](../../.github/workflows/wasm-plugin-probe.yml) pins the
public Wasmtime artifact and verifies its SHA-256. On systems with separately
installed LLVM tools, set the paths with `--clang` and `--wasm-ld`.

From the repository root, run the commands below. Set `WASMTIME` to the
absolute path of the pinned executable and `CHROMIUM` to the browser executable.

```sh
probe=experiments/wasm-plugins
export CARGO_TARGET_DIR="$PWD/target/wasm-plugin-probe"
export PYTHONDONTWRITEBYTECODE=1
npm ci --prefix "$probe/tools" --ignore-scripts --no-audit --no-fund
python3 "$probe/build_guests.py" "$CARGO_TARGET_DIR/fixtures" \
  --rustc "$(rustup which --toolchain 1.100.1 rustc)" \
  --jco "$probe/tools/node_modules/.bin/jco"
cargo +1.100.1 build --locked --release --manifest-path "$probe/Cargo.toml"
cargo +1.100.1 build --locked --release --manifest-path "$probe/Cargo.toml" \
  --target wasm32-unknown-unknown --lib
host="$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/hiewbie_wasm_plugin_probe.wasm"
node "$probe/browser/run.mjs" "$CARGO_TARGET_DIR/fixtures" "$host" "$CHROMIUM" \
  > "$CARGO_TARGET_DIR/browser.json"
python3 "$probe/measure.py" "$CARGO_TARGET_DIR/fixtures" \
  --native "$CARGO_TARGET_DIR/release/hiewbie-wasm-plugin-probe" \
  --wasmtime "$WASMTIME" --browser-host "$host" \
  --browser-report "$CARGO_TARGET_DIR/browser.json"
```

Toolchain installation and dependency acquisition may use the network. Guest
execution and the browser probe use generated local artifacts. The test server
binds to loopback and serves only the enumerated assets. Native Windows can
run `hiewbie-wasm-plugin-probe.exe FIXTURE_DIRECTORY` with the same fixture
files. The separate measurement driver uses Unix peak RSS accounting.

The native CLI checks the expected bytes, pending-state preservation, one
transaction with undo/redo, read-only behavior, document revision, and late
or mismatched confirmation. Browser replay tests the same guest rejections.
A dedicated, generated infinite loop allows the browser owner to demonstrate
explicit worker termination and deadline expiry independently of interpreter
fuel. The normal guest worker always uses Wasmi.

## Provenance

- Wasmi 2.0.4, including its sibling crates, is dual MIT/Apache-2.0 at
  [source revision 54af418][wasmi]. Its MSRV is 1.86. The experiment selects
  `std`, `validate`, and `portable-dispatch`.
- wasmparser 0.228.0 is
  [Apache-2.0 with LLVM exception, Apache-2.0, or MIT][wasmparser].
  Cargo checksums pin the artifacts in the separate [Cargo lockfile](Cargo.lock).
- Wasmtime 36.0.12 is [Apache-2.0 with LLVM exception][wasmtime]. The experiment
  invokes its release CLI as a comparator. jco 1.43.0 is distributed with the
  same license. npm tarball integrity and transitive versions are in the
  [npm lockfile](tools/package-lock.json). The manifest overrides `tar` and
  `minimatch`, because the versions that jco 1.43.0 asks for have published
  vulnerabilities.
- The editor's Cargo graph and release assets do not include these tools. A
  future production runtime or shipped generated adapter needs its own
  resolved dependency and notice audit under #97.

[Decision and implementation follow-up](../../docs/adr/0008-wasm-plugin-runtime.md)

[research]: https://github.com/stokaro/hiewbie/issues/154
[wasmi]: https://github.com/wasmi-labs/wasmi/tree/54af418101da4183aef27a1c6b5b12d8a92338be
[wasmparser]: https://github.com/bytecodealliance/wasm-tools/tree/e66235859a6ec0502bf6f9dcc358953eda4cafcc/crates/wasmparser
[wasmtime]: https://github.com/bytecodealliance/wasmtime/releases/tag/v36.0.12
