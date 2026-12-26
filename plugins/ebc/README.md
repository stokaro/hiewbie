# EFI Byte Code

[ebc.hxe](ebc.hxe) decodes EFI Byte Code in hiewbie. HIEW 8.63 has no decoder
for it. UEFI drivers in option ROMs use this code to run on any processor. Copy
the package into the
[extension directory](../../docs/commands.md#installed-extensions) or load it with
**F11 → F2**, then open the file.

A PE or TE image with machine 0EBCh selects the decoder. For raw bytes choose
`ebc.ebc` with **Ctrl+A**. There is one profile, `vm1`, the virtual machine 1.0
of the UEFI Specification. The code is little-endian, and the Endian setting
does not change it. An instruction has 2 to 18 bytes.

The text follows the syntax of the
[UEFI Specification](https://uefi.org/specs/UEFI/2.11/22_EFI_Byte_Code_Virtual_Machine.html),
such as `ADD64 R1,@R2(+1,+8)`:

- `@R2` is the memory at the address in R2, and `R2` the register.
- `(+1,+8)` is a natural index: 1 natural unit and 8 bytes. A natural unit has
  4 or 8 bytes, depending on the computer that runs the code, so the plugin
  shows both numbers and no sum.
- `R2(-16)` is the register and a number that the machine adds.
- The letter for the size of an index is there only with an index: `MOVq R1,R2`
  and `MOVqw R1,@R2(+0,+8)`.
- An immediate is hexadecimal, with its sign extended to the size of the
  operation.

`JMP8`, `JMP32`, `JMP64`, `CALL32` and `CALL64` with an immediate show the
address of their target and have keys, and `MOVREL` shows the address of its
data. A jump or call through a register or memory has no target. `CALL32EX` and
`CALL64EX` call native code, so their address has no key.

The specification marks an absolute `CALL` with the letter `a`, as in `CALL64a`,
and has no mark for `JMP`. The plugin writes `JMP32a` and `JMP32csa` in the same
way, because without a target the text would not tell it from a relative one.

These encodings are unknown instructions: reserved opcodes, reserved bits that
are not zero, reserved break codes, an index for a direct operand 1, `JMP64` and
`CALL64` without an immediate, `LOADSP` to a register other than the flags, and
a 16-bit index with a width of 7 for its natural units, which is more than the
index has.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/ebc/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/ebc/ebc.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_ebc.wasm \
  --output plugins/ebc/ebc.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change. The tests run the
packed module.

GNU objdump and LLVM have no disassembler for EFI Byte Code.
[`ebc-decode.tsv`](../../tests/fixtures/ebc-decode.tsv) has instructions from two
other sources, which
[`generate_ebc_vectors.py`](../../scripts/generate_ebc_vectors.py) reads and
writes without the decoder:

- 493 known answers from the tests of the disassembler
  [Spore](https://github.com/Pebaz/spore) 0.1.1, in the syntax above.
- 785 instructions that the script assembles from the syntax lines and encoding
  tables of the specification, and 60 encodings that no syntax line gives.

The script leaves out 43 answers of Spore. The specification reserves the
encodings of 33 of them, such as an indirect operand 1 of `CMP`. In the others
Spore shows the immediate of `DIVU` and `MODU` as a signed number and the index
of `MOVn` as a number.

The decoder is original code, and the
[`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
