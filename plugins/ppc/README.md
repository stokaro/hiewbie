# PowerPC instructions

[ppc.hxe](ppc.hxe) decodes PowerPC code in hiewbie: the 32-bit processors from
the 601 to the G4, the 970, and POWER8 to POWER10 with the prefixed
instructions of Power ISA 3.1. HIEW 8.63 has no PowerPC decoder. Copy the
package into the [extension directory](../../docs/commands.md#installed-extensions)
or load it with **F11 → F2**, then open the file.

| File | Chosen profile |
| --- | --- |
| ELF with machine 20 (PowerPC) | `g4` |
| ELF with machine 21 (PowerPC64) | `power10` |
| PE with machine 1F0h or 1F1h | `ppc32` |
| Mach-O for PowerPC | `ppc32` for the 601 to 750, `ppc64` for the 970, `g4` for the others |
| Mach-O for PowerPC64 | `ppc64` |

An ELF header does not name the processor, so the plugin takes the newest one.
The byte order comes from the header. For other files choose `ppc.ppc` with
**Ctrl+A**. **C** in that window changes the profile:

| Profile | Processors |
| --- | --- |
| `ppc32` | 601 to 750, with the POWER instructions of the 601 |
| `g4` | 7400 and 7450, with AltiVec. The default |
| `ppc64` | 970, 64-bit with AltiVec |
| `power8` | Power ISA 2.07 |
| `power9` | Power ISA 3.0 |
| `power10` | Power ISA 3.1 |

An instruction that the profile does not have is unknown. `ppc32` and `g4`
also use the names of the registers that only the 750 and the G4 have, such as
`mfhid0`.

## Function descriptors and local entry points

These rules of 64-bit ELF files also work without the plugin:

- In the first version of the ABI, the entry point and the function symbols
  are addresses of descriptors in section `.opd`. A descriptor is data, whose
  first eight bytes are the address of the code. Entry in Code follows it to
  the code. Entry in Hex and a symbol open the descriptor in Hex.
- In the second version a function can have a local entry point after its
  first instructions. The details of the symbol give its address. Calls inside
  a module go there.

## Unknown instructions

Book E, SPE, VLE, the paired singles of the Gekko and Broadway processors, and
the instructions of the Cell processor are not decoded.

The text follows GNU objdump with its extended mnemonics, such as `li`, `mr`,
`blr`, `beq` and `clrlwi`. Immediates are decimal.

## Differences from GNU objdump 2.44

- `beq` and the other conditional branches have the sign `+` or `-` only when
  the instruction has a prediction. For 32-bit processors objdump also writes
  the default one.
- A prefixed instruction relative to its own address shows the address, as
  `pld r4,0x10009000`. objdump shows the distance and adds the address as a
  comment.
- `plq`, `pstq` and `dcffixqq` with an odd register are unknown. objdump
  shows the even one.
- The 64-bit profiles have `mftb` too, which reads the time base.
- `pnop` takes any second word that the manual allows. objdump takes only zero.
- The accumulator instructions have the names of the manual, such as
  `xvf32ger`, and not those of a later version, such as `dmxvf32ger`.
- `wait` with a reserved bit is unknown.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/ppc/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/ppc/ppc.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_ppc.wasm \
  --output plugins/ppc/ppc.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change. The tests run the
packed module. [`ppc-decode.tsv`](../../tests/fixtures/ppc-decode.tsv) has
about 14,000 instructions of six profiles with the text of GNU objdump.
[`generate_isa_vectors.py`](../../scripts/generate_isa_vectors.py) writes it
from generated words, without the decoder. The decoder is original code, and
the [`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
