# NES cartridge index

[nes-cartridge.hxe](nes-cartridge.hxe) adds a navigation command to hiewbie.
The [editor](../../docs/nes-cartridges.md) supplies the parser, mapping,
Code view, CHR graphics and transaction engine. This WebAssembly guest
lists the current CPU and PPU windows, cartridge sections, banks, vectors
and declared resources. Each row either links to a checked range or shows
why the destination is unavailable.

1. Copy the package into the [extension directory](../../docs/commands.md#opening-a-format)
   or open **F11 → F2 Load** and select the file.
2. Open a ROM. Use **F8 → F6** to select a switchable bank or **F8 → F9 → L**
   to load [the VOID LANCER profile](profiles/void-lancer.json) on the matching build.
3. Press **F1**, then **/**. Search for `NES cartridge index` and press Enter.
   The command ID is `extension.nes-cartridge.inspect`.
4. The list opens on the first linked row. Offset, size and description share
   one row. The lower border shows the command for the selection.
   Enter on a mapped destination opens Hex. Enter on a bank, resource or
   attribute table selects a block for Write Block. The editor keeps its
   built-in header on F8. **F8 → F5** follows RESET in the current mode.
   Press **Enter** in Hex to decode the same byte in the main editor.

To run the same package without installing it, use a matching ROM and
invoke the extension on that file. Omit the profile for a plain cartridge.

```sh
hiewbie --run-extension plugins/nes-cartridge/nes-cartridge.hxe --json \
  --nes-profile plugins/nes-cartridge/profiles/void-lancer.json void-lancer.nes
```

The manifest declares `input=document` and `reads=image`. Its signature is
checked against the current logical bytes. The guest consumes the host's
[versioned image lines](../../docs/format-records.md#nes-cartridge-records),
has no external dependencies, and requests no writes, processes or network
services. The index is bounded to 128 KiB of input and 1,000 rows. Truncation
is explicit. Use `--nes-cartridge --nes-json` for the full structured report.

## Rebuild and verify

Use the repository toolchain with the `wasm32-unknown-unknown` target.
The guest has a separate lockfile and is outside the example plugin set.

```sh
cargo build --manifest-path plugins/nes-cartridge/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/nes-extension
cargo xtask extension pack --manifest plugins/nes-cartridge/nes-cartridge.manifest \
  --module target/nes-extension/wasm32-unknown-unknown/release/hiewbie_nes_cartridge.wasm \
  --output plugins/nes-cartridge/nes-cartridge.hxe --check
cargo test --locked -p hiewbie --test nes_cli
```

Use `--force` in place of `--check` to refresh the package after a source
change. The [terminal regression](../../crates/hiewbie/src/terminal/extensions_tests.rs)
also checks format matching, revalidation after a pending edit, and native
F8 precedence. The [recording](../../docs/assets/nes-void-lancer-demo.mp4)
includes an index lookup on the profiled cartridge.
