# Upstream notices for crate archives without license files

Some registry packages in the native application graph declare their licenses
in `Cargo.toml` but omit the license files from the published crate archive.
Release packaging ships the files below in their place. Each file is a byte
copy of the license at the source revision that the archive's
`.cargo_vcs_info.json` reports.

| Package | Source revision | Files |
| --- | --- | --- |
| `wasmi`, `wasmi_core`, `wasmi_ir`, `wasmi_collections` 2.0.6 | [wasmi-labs/wasmi `73043945`](https://github.com/wasmi-labs/wasmi/tree/73043945031ca07ab283bcad9d0d45c0c01cb4c7) | `LICENSE-MIT`, `LICENSE-APACHE` |
| `wasmparser` 0.228.0 | [bytecodealliance/wasm-tools `e6623585`](https://github.com/bytecodealliance/wasm-tools/tree/e66235859a6ec0502bf6f9dcc358953eda4cafcc) | `LICENSE-MIT`, `LICENSE-APACHE`, `LICENSE-Apache-2.0_WITH_LLVM-exception` |

The iced-x86 notice predates this directory and stays in
[web/notices](../../web/notices).
