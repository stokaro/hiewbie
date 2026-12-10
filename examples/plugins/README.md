# Example analysis plugins

These modules use plugin ABI 1, described in
[ADR 0008](../../docs/adr/0008-wasm-plugin-runtime.md#production-analysis-abi).
Each directory holds the Rust source, the built `.wasm` module, and the
version 2 manifest that names it.

| Plugin | Input | Reports |
| --- | --- | --- |
| [int3-runs](int3-runs) | 64 KiB from the cursor | Runs of four or more 0xCC bytes, which compilers use as padding between functions |

## Run

Press F11 or Ctrl+N in the native editor, press F2, enter the path of
`int3-runs/int3-runs.hxe`, and press Enter. Select **Int3 padding runs** and
press Enter. Enter on a finding jumps to it.

## Build

The modules are built from source with the toolchain pinned in
`rust-toolchain.toml` and the `wasm32-unknown-unknown` target:

```sh
rustup target add wasm32-unknown-unknown
examples/plugins/build.sh
```

The script rebuilds each module and writes its SHA-256 into the manifest.
`examples/plugins/build.sh --check` rebuilds without copying and fails if a
module differs from the checked-in file. CI runs the check on Linux; the
checked-in module was built on macOS ARM64 and matched a Linux x64 build.

Each plugin is a separate Cargo workspace without dependencies. It uses
`no_std`, static input and output buffers, and a panic handler that traps.
That keeps the module free of imports, which ABI 1 rejects.
