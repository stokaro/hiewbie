# IA-64

[ia64.hxe](ia64.hxe) decodes the code of Intel Itanium processors in hiewbie.
HIEW 8.63 has no decoder for it and shows x86-64 instructions. Copy the package
into the [extension directory](../../docs/commands.md#installed-extensions) or load
it with **F11 → F2**, then open the file.

An ELF file with machine 50 and a PE or TE image with machine 200h select the
decoder. For raw bytes choose `ia64.ia64` with **Ctrl+A**. There is one profile,
`itanium`, for all processors.

## Rows

IA-64 code is a sequence of bundles of 16 bytes. A bundle has a template of 5
bits and three slots of 41 bits. Each slot has a row, and a bracket joins the
rows of a bundle:

```text
.00401020:┌0A30281C07       M cmp.eq    p6,p7=10,r14 ;;
         :│B981773C72       M (p06) st8.rel [r15]=r14,-8
         :└AF03E1104880     I (p07) shladd r8=r14,3,r2
```

- Only the bundle has an address. The title and Goto name an instruction by the
  address of the bundle plus the slot, from 0: `.00401021` is the second
  instruction, as in GDB. Goto also takes the address of any other byte.
- A row starts at the byte with the first bit of its slot, so the rows have 5, 5
  and 6 bytes. The slots do not end at whole bytes: the first byte of the second
  and of the third row also holds the last bits of the slot before it. In Edit a
  change of such a byte changes both instructions.
- The letter in front is the unit that the template gives to the slot: `M`
  memory, `I` integer, `F` floating point, `B` branch. The three letters are the
  name of the template, here `MMI`.
- `;;` is a stop of the template. The processor can run the instructions
  between two stops at the same time.
- `(p06)` is the predicate. Without one the instruction always runs.
- An L+X instruction, such as `movl` or `brl.call`, uses two slots. It has one
  row of 11 bytes and the letter `X`.
- A bundle with a reserved template has no slots and is one row of 16 bytes.

The address decides where a bundle starts. For raw bytes set a base address that
is a multiple of 16 bytes away from the first bundle.

The targets of branches, calls and speculation checks (`chk.s`, `chk.a`,
`fchkf`) have keys. A target is the address of a bundle. The addresses in
`brp` and in `mov` to a branch register are hints for the processor and have no
key.

Bundles are little-endian also in big-endian files, such as those of HP-UX, and
the Endian setting does not change them.

## Entry point of PE images

The entry point and the exported functions of a PE or TE image are addresses of
descriptors. A descriptor is data: the address of the code, then the address of
the global data, with 8 bytes each. Entry in Code follows it to the code, and
Entry in Hex opens the descriptor, with or without the plugin. An export opens
it in Hex. The entry point of an ELF file is the address of the code.

## Text

The text follows GNU objdump with its short forms, such as `mov r8=r9` for
`adds r8=0,r9` and `br.few` for `br.cond.sptk.few` without a predicate.

These encodings are different from GNU objdump 2.40:

- The Specification Update adds locality hints. Loads and stores that change
  their address register show `.d1` and `.d2`, which objdump does not decode.
- `brp` and `mov` to a branch register show their hints `.many` and, for
  example, `.tk.nt`. objdump leaves them out. `mov` also shows the address
  when it has no other hint.
- `hint.m` shows a hexadecimal number, as the other hints do.
- Fields that must be 0 make the instruction unknown when they are not: the
  second register of a compare to zero, `popcnt`, `clz` and `tf`, and the
  predicate of `alloc`, `cover`, `rfi`, `flushrs`, the counted loops and similar
  instructions.
- An `alloc` with more than 96 registers, or with more local or rotating
  registers than the frame has, is unknown. The processor refuses it.
- `mov` from and to `msr` is unknown. The manual does not have these registers.

The Specification Update also gives the encoding of `brp.exit` to `ifetch`. The
plugin shows `brp.exit`, as in the manual and in objdump.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/ia64/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/ia64/ia64.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_ia64.wasm \
  --output plugins/ia64/ia64.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change. The tests run the
packed module.

[`ia64-decode.tsv`](../../tests/fixtures/ia64-decode.tsv) has about 4,100 rows
in bundles of every template, with the text of GNU objdump 2.40.
[`generate_ia64_vectors.py`](../../scripts/generate_ia64_vectors.py) makes them
again. It leaves out the encodings of the list above.

The decoder is original code, written from the Intel Itanium Architecture
Software Developer's Manual, volume 3, revision 2.3 (document 323207), and its
Specification Update (document 248699-014). The
[`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
