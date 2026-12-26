# MIPS instructions

[mips.hxe](mips.hxe) decodes MIPS code in hiewbie: the 32-bit instructions of
MIPS I to MIPS V, MIPS32 and MIPS64 up to Release 6, MIPS16e, and microMIPS up
to Release 5. HIEW 8.63 has no MIPS decoder. Copy the package into the
[extension directory](../../docs/commands.md#installed-extensions) or load it with
**F11 → F2**, then open the file.

| File | Chosen profile |
| --- | --- |
| ELF with machine 8 or 10 | From the architecture level in the ELF flags |
| PE with machine 162h (R3000) | `mips1` |
| PE with machine 166h (R4000), 169h (WCE v2) or 266h (MIPS16) | `mips3o32` |
| PE with machine 168h (R10000), 366h (with FPU) or 466h (MIPS16 with FPU) | `mips4o32` |

The byte order comes from the header. For other files choose a decoder with
**Ctrl+A**. **C** in that window changes the profile:

| Decoder | Profiles |
| --- | --- |
| `mips.mips` | `mips1` to `mips5`, `mips32`, `mips32r2`, `mips32r5`, `mips32r6`, `mips64`, `mips64r2`, `mips64r5`, `mips64r6`, and `mips3o32` and `mips4o32` for 64-bit processors with the register names of the 32-bit ABI |
| `mips.mips16` | `32` and `64` for the size of the registers |
| `mips.micromips` | `32` and `64` for the size of the registers |

Without a profile `mips.mips` decodes MIPS32 Release 2. The Release 3 level of
the ELF flags does not exist; Release 5 files have the flags of Release 2, so
choose `mips32r5` or `mips64r5` for them.

## Instruction modes

MIPS16e and microMIPS are modes of the processor, as Thumb is for ARM. Bit 0
of a code address selects the mode. A program has only one of the two, and the
ELF flags say when it is microMIPS.

- `jalx` calls code of the other mode. Following it in Code changes the
  decoder, and Backspace changes it back. Both work after a manual choice in
  Ctrl+A too.
- An odd entry point opens Code in MIPS16e or microMIPS.
- Functions that the ELF symbol table marks as MIPS16 or microMIPS open in
  that mode. The symbol lists name it.

A jump register instruction has no target, so its mode is unknown.

## Delay slots

The instruction after a jump or branch has the comment `; delay slot`. After a
branch-likely instruction, such as `beql`, it is `; delay slot (conditional)`:
the slot runs only when the branch is taken. Release 6 removed these. The
branches of MIPS16e and the compact branches of microMIPS and Release 6 have
none. MIPS16e and microMIPS mix 16-bit and 32-bit instructions, so at the top
of the screen the plugin has to guess the length of the instruction in front.
It can then mark an instruction after data that looks like a jump.

## Unknown instructions

Extensions with their own instructions are not decoded: DSP, MSA, MT, MCU,
EVA, VZ, XPA, CRC, GINV, MIPS-3D, MDMX, SmartMIPS, MIPS16e2, and those of
vendors such as Cavium, Loongson and the R5900. microMIPS of Release 6 is a
different encoding and is not decoded either.

The text follows GNU objdump: register names without `$`, pseudo-instructions
such as `li`, `move`, `beqz` and `nop`, and decimal immediates.

## Differences from GNU objdump 2.44

- `jalx` shows the address without bit 0.
- Addresses of a 32-bit profile have 32 bits. objdump extends the sign.
- Coprocessor 0, floating-point control and hardware registers have names in
  microMIPS as in the 32-bit instructions. objdump prints numbers there.
- 64-bit instructions of microMIPS are unknown in the profile `32`, and so are
  reserved register lists.
- `daui` is a MIPS64 instruction and unknown in `mips32r6`.
- `cvt.s.pu` and `cvt.s.pl` were removed in Release 6.
- `ins` and `dins` with a negative size, `clz` and `clo` with two different
  destination fields, and extended MIPS16e instructions with reserved bits are
  unknown.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/mips/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/mips/mips.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_mips.wasm \
  --output plugins/mips/mips.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change. The tests run the
packed module. [`mips-decode.tsv`](../../tests/fixtures/mips-decode.tsv) has
about 10,600 instructions of 19 profiles with the text of GNU objdump.
[`generate_isa_vectors.py`](../../scripts/generate_isa_vectors.py) writes it
from generated words, without the decoder. The decoder is original code, and
the [`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
