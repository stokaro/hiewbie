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
| `alloc-stdlib` 0.3.0 | [dropbox/rust-alloc-no-stdlib `0a81fd69`](https://github.com/dropbox/rust-alloc-no-stdlib/tree/0a81fd6928ea3b33c8cd484aa4575d50ffb98012) | `LICENSE` |
| `blake2s_simd` 1.0.5 | [oconnor663/blake2_simd `47714dc3`](https://github.com/oconnor663/blake2_simd/tree/47714dc3c424e82213d7f2eb4a833e3843017be5) | `LICENSE` |
| `objc2` 0.6.5 | [madsmtm/objc2 `d7d2fa23`](https://github.com/madsmtm/objc2/tree/d7d2fa23ceaa5e6096c923b081040e5d81b3b9df) | `LICENSE.md` |
| `objc2-core-foundation` and `objc2-foundation` 0.3.2 | [madsmtm/objc2 `7b1abfd7`](https://github.com/madsmtm/objc2/tree/7b1abfd750a2cacaea71d6a56ecfb83cb7de560b) | `LICENSE.md` |
| `objc2-encode` 4.1.0 | [madsmtm/objc2 `8d214f54`](https://github.com/madsmtm/objc2/tree/8d214f5477365ffcbcbb7de058c86ed9a518efb7) | `LICENSE.md` |

At those revisions `LICENSE.md` of objc2 names the MIT license without its text.
`LICENSE-MIT.txt` next to it comes from the later revision
[`7ae07cf7`](https://github.com/madsmtm/objc2/tree/7ae07cf7fd238026137ace8e62f94a43cab4870a).

The iced-x86 notice predates this directory and stays in
[web/notices](../../web/notices).
