# Motorola 68000 family instructions

[m68k.hxe](m68k.hxe) decodes code of the Motorola 68000 family in hiewbie, for
example of the Amiga, the Atari ST, the Sega Mega Drive, the Neo Geo, the classic
Macintosh and many arcade boards. HIEW 8.63 has no decoder for it. Copy the package
into the [extension directory](../../docs/commands.md#installed-extensions) or load it
with **F11 → F2**.

ELF and Mach-O files name the processor, so Code uses the decoder as soon as the
plugin is loaded:

| File | Machine | Profile |
| --- | --- | --- |
| ELF | 4 | `68040` |
| ELF with the flag of the 68000 | 4 | `68000` |
| ELF with the flag of CPU32 or of Fido | 4 | `cpu32` |
| Mach-O | CPU type 6 | `68040` |
| Mach-O for the 68030 alone | CPU type 6, subtype 3 | `68030` |

The plugin does not claim ELF files of ColdFire. They open as without it. The GNU
tools set the flag of the 68000 for code of the 68008 and the 68010 too. For code
of a 68010 choose `68010` with **Ctrl+A** and **C**, or with
`--cpu m68k.m68k.68010`.

In a relocatable ELF file a relocated branch, jump or call leads to its symbol, as
for the other decoders ([DEC-11](../../docs/ux-deviations.md#dec-11)).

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
has 2 to 10 bytes on the 68000 and up to 22 bytes on the 68020 and later.

- Numbers are hexadecimal after `$`, as in `#$2700` and `(-$228,a6)`. Small counts
  are decimal, as in `addq.l #8,a7`, `asl.w #8,d0` and `trap #15`.
- An operand relative to the program counter shows the address that it names, as in
  `lea ($1016,pc),a0`. An absolute address has its size, as in `($dff096).l`.
- Register lists are written as `d0-d7/a0-a6`, and the memory indirect modes of the
  68020 as `([$12345,a0,d0.w],$10)`.

`bra`, `bsr`, `bcc`, `dbcc`, the branches of the FPU and of the PMMU, and `jmp` and
`jsr` to an absolute or a PC relative address have a target. Its key follows the
target in Code, and **Backspace** returns. An absolute or PC relative data operand
has a key too, and the [reference search](../../docs/commands.md#reference-search)
finds these rows. A jump through a register or through a table has no target, and
neither has a target outside the file. A jump through a pointer at a fixed address
names the pointer.

- An instruction or an addressing mode that another processor of the family has, and
  the selected one lacks, shows as `#UNK` with 2 bytes.
- An encoding that no processor of the family has is `#UD`. Words that start with A
  show `#UD ; line A`, and unused encodings that start with F show `#UD ; line F`.
  The classic Macintosh calls its system with words of line A, which the plugin does
  not name.
- An instruction that the end of the file cuts shows as `#TRUNC`.

## Limits

- ColdFire is not covered. It lacks many instructions of the family and adds others,
  so it needs a profile of its own.
- The plugin does not read containers such as Amiga hunk files, Atari ST `.PRG`
  programs, the header of a Mega Drive ROM or Macintosh resource forks. Their bytes
  show as they are in the file, and their relocations are not applied.
- A branch of a Mach-O object file that a relocation changes has no key.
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
and names each such case. The decoder is original code, written from the M68000
Family Programmer's Reference Manual (M68000PM/AD) and the CPU32 Reference Manual,
and the [`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
