# Motorola 68000 family and ColdFire instructions

[m68k.hxe](m68k.hxe) decodes code of the Motorola 68000 family in hiewbie, for
example of the Amiga, the Atari ST, the Sega Mega Drive, the Neo Geo, the classic
Macintosh and many arcade boards, and code of the ColdFire processors in routers and
other devices. HIEW 8.63 has no decoder for them. Copy the package
into the [extension directory](../../docs/commands.md#installed-extensions) or load it
with **F11 → F2**.

ELF and Mach-O files name the processor, so Code uses the decoder as soon as the
plugin is loaded:

| File | Machine | Profile |
| --- | --- | --- |
| ELF | 4 | `68040` |
| ELF with the flag of the 68000 | 4 | `68000` |
| ELF with the flag of CPU32 or of Fido | 4 | `cpu32` |
| ELF with the flags of ColdFire | 4 | The instruction set and the unit of the flags, as `isa-b-emac` |
| Mach-O | CPU type 6 | `68040` |
| Mach-O for the 68030 alone | CPU type 6, subtype 3 | `68030` |

The GNU tools set the flag of the 68000 for code of the 68008 and the 68010 too. For
code of a 68010 choose `68010` with **Ctrl+A** and **C**, or with
`--cpu m68k.m68k.68010`. ColdFire files of older tools have no flags and open with
`68040`, so choose their profile in the same way.

In an ELF or Mach-O object file a relocated branch, jump or call leads to its symbol,
as for the other decoders ([DEC-11](../../docs/ux-deviations.md#dec-11)).

For a ROM, a memory dump or another file without such a header, choose the decoder
yourself:

1. Open the file and press **Ctrl+A** in Hex or Code.
2. Move to `m68k.m68k`. **C** changes the processor. Without a choice it is the
   68000.
3. Press **F4**, type the address of the first byte in hexadecimal and press
   **Enter**.
4. Press **Enter** to open Code.

A Mega Drive ROM starts at address `0`, and the long word at offset 4 holds the
address of its first instruction.

| Profile | Processor |
| --- | --- |
| `68000` (default) | 68000 and 68008 |
| `68010` | 68010 |
| `68020` | 68020 with the 68881 and 68882 FPU and the 68851 PMMU |
| `68030` | 68030 with the 68881 and 68882 FPU and its own MMU |
| `68040` | 68040 with its FPU and MMU instructions, and the FPU instructions that it leaves to software |
| `cpu32` | CPU32 |
| `isa-a`, `isa-a-emac` | ColdFire ISA_A, for example the MCF5272 and the MCF5249 |
| `isa-aplus`, `isa-aplus-emac` | ColdFire ISA_A+, for example the MCF5211 and the MCF5235 |
| `isa-b`, `isa-b-emac` | ColdFire ISA_B, for example the MCF5407, and the MCF547x with its FPU |
| `isa-c`, `isa-c-emac` | ColdFire ISA_C, for example the MCF51 and the MCF5445x |

Each ColdFire instruction set has a profile with the multiply-accumulate unit (MAC)
and one with the enhanced unit (EMAC and EMAC_B). A processor without a unit uses the
first one. All of them have the hardware division.

In the browser, load the package with **Extensions → Load extension**, set the base
with `analysis.set-raw-base` in **Commands → Advanced commands**, and choose the
decoder and, under **CPU**, the processor in **Headers** on the toolbar. Without a
terminal:

```sh
hiewbie --run-extension plugins/m68k/m68k.hxe --contribution decoder \
  --base 0 --arch m68k.m68k rom.bin
hiewbie --run-extension plugins/m68k/m68k.hxe --contribution decoder \
  --base 0 --cpu m68k.m68k.68020 rom.bin
hiewbie --run-extension plugins/m68k/m68k.hxe --contribution decoder \
  --entry program.elf
```

## Rows

The text is Motorola syntax in lower case, as in `move.l d0,(a0)+`. An instruction
has 2 to 10 bytes on the 68000, up to 22 bytes on the 68020 and later, and 2 to 6
bytes on ColdFire.

- Numbers are hexadecimal after `$`, as in `#$2700` and `(-$228,a6)`. Small counts
  are decimal, as in `addq.l #8,a7`, `asl.w #8,d0` and `trap #15`.
- An operand relative to the program counter shows the address that it names, as in
  `lea ($1016,pc),a0`. An absolute address has its size, as in `($dff096).l`.
- Register lists are written as `d0-d7/a0-a6`, and the memory indirect modes of the
  68020 as `([$12345,a0,d0.w],$10)`.
- The MAC writes the halves of a register as `d0.u` and `d0.l`, the shift of the
  product as `<<1` or `>>1`, and `&` behind an address that the MASK register limits,
  as in `mac.w d0.u,d1.l<<1,(a0)+&,d2,acc1`. The MAC has the accumulator `acc`, and
  the EMAC `acc0` to `acc3`.
- `movec` shows the number of a ColdFire control register that the manual and binutils
  do not name, as in `movec d0,$802`.

`bra`, `bsr`, `bcc`, `dbcc`, the branches of the FPU and of the PMMU, and `jmp` and
`jsr` to an absolute or a PC relative address have a target. Its key follows the
target in Code, and **Backspace** returns. An absolute or PC relative data operand
has a key too, and the [reference search](../../docs/commands.md#reference-search)
finds these rows. A jump through a register or through a table has no target, and
neither has a target outside the file. A jump through a pointer at a fixed address
names the pointer. `jmp ([zpc])` and `jsr ([zpc])` without a displacement read the
pointer at address 0. Their text has no number for it, so they have no key.

- The 68000 family and ColdFire are two families here. An instruction or an addressing
  mode that another processor of the same family has, and the selected one lacks, shows
  as `#UNK` with 2 bytes.
- An encoding that no processor of the family has is `#UD`. Words that start with A
  show `#UD ; line A`, and unused encodings that start with F show `#UD ; line F`.
  The classic Macintosh calls its system with words of line A, which the plugin does
  not name.
- An instruction that the end of the file cuts shows as `#TRUNC`.

## Limits

- The ColdFire instructions for an external coprocessor, such as the cryptographic
  unit of the MCF5235, show as `#UNK`. The reference manual does not describe them.
- The plugin does not read containers such as Amiga hunk files, Atari ST `.PRG`
  programs, the header of a Mega Drive ROM or Macintosh resource forks. Their bytes
  show as they are in the file, and their relocations are not applied.
- There is no text assembly.
- The decoder follows the reference manuals. No code ran on real hardware.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/m68k/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/m68k/m68k.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_m68k.wasm \
  --output plugins/m68k/m68k.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change, or run
`sh plugins/build.sh m68k`. The tests run the packed module.
[`m68k-decode.tsv`](../../tests/fixtures/m68k-decode.tsv) has 17,230 rows for the
six profiles, with instructions in their addressing modes and `?` rows for encodings
that a processor lacks. The text comes from GNU objdump 2.42, changed to Motorola
syntax. GNU as, Capstone 5.0.7 and the 68000 disassembler of MAME at commit
`6065dea` check the rows, and where binutils is wrong a row follows the manual.
[`generate_m68k_vectors.py`](../../scripts/generate_m68k_vectors.py) makes the table
and names each such case. [`coldfire-decode.tsv`](../../tests/fixtures/coldfire-decode.tsv) has 9,154 rows for
the eight ColdFire profiles from GNU objdump 2.44, by
[`generate_coldfire_vectors.py`](../../scripts/generate_coldfire_vectors.py), which
also names each place where binutils and the manual differ. The decoder is original
code, written from the M68000 Family Programmer's Reference Manual (M68000PM/AD
Rev. 1), the CPU32 Reference Manual (CPU32RM/AD) and the ColdFire Family Programmer's
Reference Manual (CFPRM Rev. 3), and the [`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
