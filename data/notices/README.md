# Upstream notices for crate archives without license files

Some registry packages in the native application graph declare their licenses
in `Cargo.toml` but omit the license files from the published crate archive.
Release packaging ships the files below in their place. Each file is a byte
copy of the license at the source revision that the archive's
`.cargo_vcs_info.json` reports.

| Package | Source revision | Files |
| --- | --- | --- |
| `wasmi` 2.0.4 | [wasmi-labs/wasmi `54af4181`](https://github.com/wasmi-labs/wasmi/tree/54af418101da4183aef27a1c6b5b12d8a92338be) | `LICENSE-MIT`, `LICENSE-APACHE` |
| `wasmi_core`, `wasmi_ir`, `wasmi_collections` 2.0.5 | [wasmi-labs/wasmi `b3e24c1c`](https://github.com/wasmi-labs/wasmi/tree/b3e24c1ceb635df8248406784ff6970a550b8013) | `LICENSE-MIT`, `LICENSE-APACHE` |
| `wasmparser` 0.228.0 | [bytecodealliance/wasm-tools `e6623585`](https://github.com/bytecodealliance/wasm-tools/tree/e66235859a6ec0502bf6f9dcc358953eda4cafcc) | `LICENSE-MIT`, `LICENSE-APACHE`, `LICENSE-Apache-2.0_WITH_LLVM-exception` |

The two wasmi revisions carry identical license files. The iced-x86 notice
predates this directory and stays in [web/notices](../../web/notices).
