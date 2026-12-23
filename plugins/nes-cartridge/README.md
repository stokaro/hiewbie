# NES cartridge plugin

[nes-cartridge.hxe](nes-cartridge.hxe) is all the NES support that hiewbie
has. The editor itself contains no NES code: without this file a `.nes` file
opens as ordinary bytes. The [user guide](../../docs/nes-cartridges.md)
describes the workflow, the qualified mappers and the asset profiles.

The plugin supplies three contribution points of
[ADR 0015](../../docs/adr/0015-extension-contribution-points.md) and one command:

| Part | What it does |
| --- | --- |
| `decoder@1` | Decodes the official 2A03 opcodes for Code |
| `address-map@2` | Maps the CPU addresses of NROM, UxROM and CNROM cartridges, with the selected bank, the vectors and the names of the parts without a CPU address |
| `format-view@2` | The F8 screens: header, flags, field editor, banks, CHR tiles, assets, structures |
| `extension.nes-cartridge.inspect` | The index of windows, sections, banks, vectors and resources, and the answers to queries on the command line |

## Use it

1. Copy the package into the [extension directory](../../docs/commands.md#opening-a-format)
   or open **F11 → F2 Load** and select the file. In the
   [browser](https://online.hiewbie.com/) choose **Extensions → Load extension**.
2. Open a ROM and press **F8** in Hex. Use **F8 → F6** to select a switchable
   bank or **F8 → F9 → F10** to load
   [the VOID LANCER profile](profiles/void-lancer.json) on the matching build.
3. **F8 → F5** follows RESET in the current mode. Press **Enter** in Hex to
   decode the same byte in the main editor.
4. For the index press **F1**, then **/**. Search for `NES cartridge index` and
   press Enter. The list opens on the first linked row. Enter on a mapped
   destination opens Hex. Enter on a bank, resource or attribute table selects
   a block for Write Block. The index also lists the resources of the profile
   that F8 loaded.

The same file runs without a terminal:

```sh
hiewbie --run-extension plugins/nes-cartridge/nes-cartridge.hxe \
  --extension-argument profile=plugins/nes-cartridge/profiles/void-lancer.json void-lancer.nes
```

The [user guide](../../docs/nes-cartridges.md#headless-inspection) lists the
queries and the replacements for the `--nes-*` options of hiewbie 0.1.0.

## What it may do

The manifest declares `input=document`, so the module reads the open file. With
`capability=edit` it proposes bytes, and the editor shows every proposal in a
review before it changes anything. `output=bytes` lets it derive the bytes of
a tile, a resource or the snapshot, which the editor writes to a new file that
the user names. `storage=private` keeps the asset profile that F8 accepted
last, for the index command; **F8 Forget** in F6 Info of the Extensions window
removes it. The module has no external dependencies and requests no processes,
servers or files of its own.

## Rebuild and verify

Use the repository toolchain with the `wasm32-unknown-unknown` target.
The guest has a separate lockfile and is outside the example plugin set.

```sh
cargo test --locked --manifest-path plugins/nes-cartridge/Cargo.toml
cargo build --manifest-path plugins/nes-cartridge/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/nes-extension
cargo xtask extension pack --manifest plugins/nes-cartridge/nes-cartridge.manifest \
  --module target/nes-extension/wasm32-unknown-unknown/release/hiewbie_nes_cartridge.wasm \
  --output plugins/nes-cartridge/nes-cartridge.hxe --check
cargo test --locked -p hiewbie --test nes_cli
cargo test --locked -p hiewbie --bin hiewbie nes_
```

Use `--force` in place of `--check` to refresh the package after a source
change. The [terminal tests](../../crates/hiewbie/src/terminal/nes_tests.rs) run
the packaged file through the screens, edits and bank changes, and
`cargo xtask check` fails if NES code returns to the editor. The
[recording](../../docs/assets/nes-void-lancer-demo.mp4) shows the workflow on a
homebrew cartridge.
