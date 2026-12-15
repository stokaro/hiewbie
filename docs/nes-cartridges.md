# NES and Famicom cartridges

Open a `.nes` file in Files. Choose **F4 → F2 Hex**, then press **F8**.
The editor recognizes the header by its signature. **F5 Entry** follows
RESET in the main Code view. Press **F8 → F7** for CHR tiles or **F8 → F9**
for game resources.

[Watch the 5:32 color walkthrough with 14 chapters](assets/nes-void-lancer-demo.mp4)
or [jump to the keyboard guide](#keyboard-guide). The recording starts in
Files and ends on the first stage map. Each key appears over the previous
screen before the editor responds.

This is an additive workflow for [#263](https://github.com/stokaro/hiewbie/issues/263).
HIEW 8.63 remains the compatibility baseline. No behavior here depends on a
later HIEW runtime.

## Keyboard guide

| Starting point | Keys | Result |
| --- | --- | --- |
| Hex or Decode | F8 | Inspect the cartridge, its declared and available sections, and the three vectors. |
| Header | F2 | Browse structures. Enter follows the current destination in Hex. R opens the record bytes, including unresolved pointer words. |
| Header | F4 | Inspect all 16 bytes, their bits, and the fields for this container. Enter opens that byte in Hex. |
| Header | Up / Down, Home / End | Read each diagnostic on damaged, incomplete or unqualified cartridges. |
| Header or Banks | F3 | Review `M=0` or `M=1` for horizontal or vertical mirroring, `B=0` or `B=1` for the battery flag, or `T=0` through `T=3` for NES 2.0 timing. |
| Header or Banks | F5 or D | Follow RESET in Code. The keys 1, 2, and 3 open NMI, RESET, and IRQ/BRK respectively. |
| Header | F6 | Open Banks. C and F10 also open this page from the overview. |
| Banks | Left / Right, Up / Down | Choose PRG or CHR and a physical bank. Enter selects a switchable bank or opens fixed bytes or tiles. P cycles UxROM PRG, C cycles CNROM CHR. |
| Code | Up / Down, numbered label, 0 | Step by instruction, follow a checked direct branch or JSR, then restore the cursor and viewport. Labels and the return key use the configured jump table. |
| Code | F5, `.8045`, Enter | Go to CPU address `$8045` in the selected mapping. Omit the dot for a file offset. The upper and lower aliases of a mirrored NROM bank stay distinct in navigation history. |
| Banks, Tiles or Assets | F4 or G, F2 | Open source bytes in Hex or mark the entire source range. With a mark in Hex, use F2 Write Block and choose **As Is** for a byte-exact export. |
| Tiles | `[` / `]`, PgUp / PgDn, Home / End | Browse 512 tiles per complete 8 KiB CHR bank. Page keys skip eight tiles. |
| Tiles | Arrow keys, L / H | Select an 8×8 pixel and open the low or high bitplane byte. Both offsets and the bit mask are visible. |
| Tiles | 0–3 | Review the new index and both affected bitplane rows. Each 16-byte tile has eight low bytes followed by eight high bytes. |
| Assets | L or F10 | Load a JSON profile. Up and Down select a resource. F3 opens a byte review using a decimal index and hexadecimal value, such as `1=41`. |
| Pointer table | Enter, Up / Down, Enter | Focus the table, select a pointer, and follow its CPU target in Hex. G opens the stored little-endian word. |
| Nametable | Enter, arrows, G or A | Move among 32×30 tile IDs. G opens the selected ID. A opens its attribute byte. |
| Profiled background | Space, F7, F9 | Toggle the ID grid and the color preview, inspect the selected CHR tile with its cell palette, and return to the same map cell. |
| RLE pairs | Enter, Up / Down, F3 | Scroll the decoded bytes and save them to a new file. F2 marks the encoded source. Structured write-back is unavailable. |

In a review, **Esc** cancels. **Enter** stages a single undoable change and
positions Hex on the first changed byte. **Ctrl+Z** and **Ctrl+Y** undo and
redo. **F9** saves through the normal editor transaction. The usual patch
export works on the same pending bytes. Read-only mode still allows inspection
and extraction to a new file.

The structured editor preserves layout, reserved bits, padding, and unrelated
payloads. It rejects mapper and size changes, four-screen mirroring changes,
and incompatible NES 2.0 battery and NVRAM declarations on the qualified boards.
Raw Hex edits remain available. No universal cartridge checksum is assumed.

## Container and mapper coverage

| Profile | Qualified behavior | Boundaries |
| --- | --- | --- |
| iNES | Header bytes, optional 512-byte trainer, 16 KiB PRG and 8 KiB CHR units, flags, declared RAM, TV hint, and trailing data | Nonzero legacy padding invalidates the upper mapper interpretation. `DiskDude!`, nonstandard version and extension bytes are diagnosed. |
| NES 2.0 | Extended and exponent-multiplier sizes with overflow checks, submapper, RAM and NVRAM shifts, timing, console, and miscellaneous ROM count | Undeclared CHR memory stays unknown. The trailing span is preserved without guessing individual miscellaneous ROM boundaries. |
| NROM, mapper 0 | One mirrored or two fixed PRG banks, zero or one CHR bank | Both CPU aliases can name one physical byte. |
| UxROM, mapper 2 | 2–256 PRG banks, last bank fixed at `$C000`, lower `$8000` window selected explicitly | This profile requires zero CHR-ROM bytes. It models inspection windows only. |
| CNROM, mapper 3 | One mirrored or two fixed PRG banks, 1–4 CHR banks | An 8 KiB PPU window with more than one choice requires a selection. |
| Other boards and variants | Physical sections and available bytes | No invented CPU entry, PPU mapping, or asset directory. |

The initial mappings apply to ordinary NES/Famicom consoles and submapper zero
or an absent submapper. Physical PRG, physical CHR, file offsets, CPU addresses
and PPU addresses are separate domains. The inspector reports fixed, selected,
unresolved, RAM, I/O, missing and unqualified destinations. It cannot determine
a running program's mapper registers, uploaded CHR-RAM, or sprite placement.
A truncated word, an unresolved bank, or a destination without ROM backing has
no follow action. Available bytes remain inspectable.

The independently written [2A03 decoder](../crates/hiewbie-core/src/formats/nes/disasm.rs)
covers all 151 official NMOS opcodes. Only Code or an explicit disassembly
request decodes instructions. In the main editor, header bytes, CHR, inactive
banks and instructions spanning discontiguous file ranges appear as data.
The CPU-addressed report can assemble an instruction from distinct checked
bank sources. Unknown opcodes and truncated tails advance one byte. Indirect
JMP has no guessed destination. This capability excludes assembly, unofficial
opcodes and execution. Broader ISA support follows [#81](https://github.com/stokaro/hiewbie/issues/81).

## Profiles and provenance

The [VOID LANCER profile](../plugins/nes-cartridge/profiles/void-lancer.json)
targets the MIT-licensed [homebrew source at its recorded revision](https://github.com/Riyoway/void-lancer-nes/tree/f936b33073cb40915e3195a653710d6f3ec767b5).
It requires mapper 0, 32 KiB of PRG, 8 KiB of CHR and the exact marker
`VOID SIGNAL DIVISION` in PRG bank 0 at offset 8551. This is a layout check.
It does not authenticate a ROM. The profile follows the
[screen loads](https://github.com/Riyoway/void-lancer-nes/blob/f936b33073cb40915e3195a653710d6f3ec767b5/src/main.asm#L355-L449)
and [ordered palettes and nametables](https://github.com/Riyoway/void-lancer-nes/blob/f936b33073cb40915e3195a653710d6f3ec767b5/src/main.asm#L2805-L2839).
Offsets below are hexadecimal file offsets in that build.

| Map | 1,024-byte nametable | 32-byte palette |
| --- | --- | --- |
| Title | `2050` | `1FB0` |
| Stage 1 | `2450` | `1FD0` |
| Stage 2 | `2850` | `1FF0` |
| Stage 3 | `2C50` | `2010` |
| Game over | `3050` | `1FB0` |
| Victory | `3450` | `2030` |

The remaining entries are the five menu bytes `START` at `229B` and the
three interrupt pointers at `800A`. Each map contains 960 IDs and 64
attribute bytes. The selected quadrant supplies two palette bits. The six
screens use pattern table 0 in CHR bank 0. Pixel zero uses the shared
background color. The 64 RGB samples were chosen for this preview. The
raw palette view retains all eight bits of each index. Only the low six
bits select a preview color. A bare CHR tile needs no palette and always
exposes indices 0–3.

A version 1 profile is limited to 64 KiB of JSON, 128 uniquely named
resources, 80 bytes per name and 1,024 source bytes per resource. Each
source names a physical PRG bank and an offset within it. Every marker,
resource, background association and transform must validate before the
editor accepts the profile. A failed load preserves the previous selection.

The [independent generated fixture](../tests/fixtures/nes_images.rs) and
[matching profile](../tests/fixtures/nes-assets.json) cover nametable,
palette, pointer, text and `rle_pairs` data. RLE uses a nonzero count byte
and one value byte per run. Both encoded and decoded lengths are declared
and bounded. `03 41 02 42 01 43` produces `AAABBC`. The decoder preserves
the source span and has no write-back operation. Further text encodings,
levels, metatiles, music and uploaded graphics require their own layout
definitions and qualified transformations.

## Headless inspection

```sh
hiewbie --structures image.nes
hiewbie --nes-cartridge --nes-cpu C100 --nes-ppu 0000 image.nes
hiewbie --nes-cartridge --nes-prg-bank 1 --nes-disasm 8000 uxrom.nes
hiewbie --nes-cartridge --nes-chr-bank 1 --nes-tile 0 cnrom.nes
hiewbie --nes-cartridge --nes-extract-tile 6 image.nes > tile.bin
hiewbie --nes-cartridge --nes-json --nes-profile assets.json image.nes
hiewbie --nes-cartridge --nes-profile assets.json --nes-extract message image.nes > message.bin
hiewbie --nes-cartridge --nes-profile assets.json --nes-extract-decoded runs image.nes > runs.bin
```

The [schema 1 snapshot](format-records.md#nes-cartridge-records) contains
the selected context, checked spans, mappings, stable IDs and profile.
The [optional NES extension](../plugins/nes-cartridge/README.md) consumes
the same model. It adds a searchable index of source ranges and destinations.
Normal F8 and Code work without installing an extension or a profile.

## Recording and checks

Build [VOID LANCER](https://github.com/Riyoway/void-lancer-nes/tree/f936b33073cb40915e3195a653710d6f3ec767b5)
at the pinned revision with `make` outside this repository. On macOS, use
the [README recording environment](screencast.md#regenerate) and FFmpeg
with libx264. Run the following from the repository root.

```sh
cargo build --locked -p hiewbie
python3 scripts/record_nes_demo.py \
  --binary target/debug/hiewbie \
  --rom /path/to/void-lancer-nes/build/void-lancer.nes \
  --output docs/assets/nes-void-lancer-demo.mp4
```

The recording uses real 80×25 PTY sessions. Its chapter frame, key overlay,
fade and fonts are shared with [the README GIF](../scripts/record_demo.py).
Generated cartridges demonstrate bank switching and RLE. The other chapters
use a disposable homebrew copy. The recorder checks branch positions,
the exported tile, the decoded bytes, every saved byte and the unchanged
source ROM. The [MIT notice](assets/nes-void-lancer-LICENSE.txt) accompanies
the video. No game ROM is distributed here.

[Core fixtures](../crates/hiewbie-core/src/formats/nes_tests.rs),
[terminal controls](../crates/hiewbie/src/terminal/tests.rs) and
[process tests](../crates/hiewbie/tests/nes_cli.rs) exercise malformed
inputs, exact source navigation, bank changes, revision invalidation,
cancellation, transactions, save, reopen and patch verification.
Run the [Unix PTY replay](../scripts/pty_smoke.py) with
`python3 scripts/pty_smoke.py --binary target/debug/hiewbie --only-nes-cartridge`.
The [Windows ConPTY suite](../scripts/windows_prompt_smoke.ps1) drives the
Windows executable separately. Each platform's CI job reports its own
runtime result. See [source and license notes](references-and-reuse.md).
