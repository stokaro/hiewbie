# NES and Famicom cartridges

The [NES plugin](../plugins/nes-cartridge/README.md) is the only source of NES
support in hiewbie. Without it the editor opens a `.nes` file as ordinary
bytes: no cartridge header, no CPU addresses and no 2A03 code. Copy
[nes-cartridge.hxe](../plugins/nes-cartridge/nes-cartridge.hxe) into the
[extension directory](commands.md#installed-extensions), or load it with
**F11 → F2**.

Open a `.nes` file in Files. Choose **F4 → F2 Hex**, then press **F8**.
The plugin recognizes the header by its signature. From the extension
directory it loads with the cartridge, so the first screen has the name `NES`
and the CPU addresses. **F5 Entry** goes to
RESET in the current mode. From Hex, press **Enter** to disassemble the
same byte in the main editor. **/** puts it on the first line. Press
**F8 → F7** for CHR tiles or **F8 → F9** for game resources.

[Watch the 4:52 color walkthrough with 14 chapters](assets/nes-void-lancer-demo.mp4)
or [jump to the keyboard guide](#keyboard-guide). The recording starts in
Files and ends on the first stage map. Each key appears over the previous
screen before the editor responds. The recording shows **Home** for the step
that **/** does now, because Home goes to the first instruction of the screen
since [#1260](https://github.com/stokaro/hiewbie/pull/1260).

The cartridge workflow extends the editor for [#263](https://github.com/stokaro/hiewbie/issues/263).
Since [#875](https://github.com/stokaro/hiewbie/issues/875) it is a plugin that
uses the `decoder`, `address-map` and `format-view` points of
[ADR 0015](adr/0015-extension-contribution-points.md).
The header, field editor and resource list follow the corresponding PE
windows in HIEW 8.63. The NES fields, mappings and graphics are specific
to hiewbie. The [design code](../.agents/skills/hiew-design-code/SKILL.md)
documents the measurements and the [decision register](ux-deviations.md)
records the scope of each reviewed difference.

## Keyboard guide

| Starting point | Keys | Result |
| --- | --- | --- |
| Hex or Decode | F8 | Inspect the cartridge, its declared and available sections, and the three vectors. |
| Header | F2 Flags | Inspect flags 6 and 7. Any key closes this window. |
| Header | F3 Edit | Browse all 16 bytes, their bits, and the fields for this container. F4 Bytes opens the selected byte in Hex. |
| Edit | M / B / T | Select mirroring, the battery flag, or NES 2.0 timing. F3 or Enter opens a value list. Select a value and press Enter to review its byte change. Tab opens numeric input. |
| Header | F4 GoHdr | Go to the signature at offset zero in the current mode. |
| Header | Up / Down, Home / End | Read diagnostics on damaged, incomplete or unqualified cartridges. Esc from a child returns to the selected diagnostic. |
| Header or Banks | F5 Entry, 1 / 2 / 3 | Follow RESET or one of NMI, RESET and IRQ/BRK in the current mode. D goes directly to RESET in Code. |
| Header | F6 Banks | Inspect PRG and CHR banks, their physical backing and their CPU or PPU windows. C also opens this page. |
| Header | F7 Tiles | Open the pattern table for the selected CHR bank. |
| Header | F9 Assets or F12 Resour | Browse declared resources or load a profile. F9 is shown at 80 columns, F12 at 96 or more. Both shortcuts work at either width. |
| Header | F10 Dir | Browse structures. Enter follows the current destination in Hex. R opens the record bytes, including unresolved pointer words. |
| Banks | Left / Right, Up / Down | Choose PRG or CHR and a physical bank. Enter selects a switchable bank or opens fixed bytes or tiles. P cycles UxROM PRG, C cycles CNROM CHR. |
| Code | Up / Down, numbered label, 0 | Step by instruction, follow a checked direct branch or JSR, then restore the cursor and viewport. Labels and the return key use the configured jump table. |
| Code | F5, `.8045`, Enter | Go to CPU address `$8045` in the selected mapping. Omit the dot for a file offset. The upper and lower aliases of a mirrored NROM bank stay distinct in navigation history. |
| Banks, Tiles or Assets | F4 or G, F2 | Open source bytes in Hex or mark the entire source range. With a mark in Hex, use F2 Write Block and choose **As Is** for a byte-exact export. |
| Tiles | `[` / `]`, PgUp / PgDn, Home / End | Browse 512 tiles per complete 8 KiB CHR bank. Page keys skip eight tiles. |
| Tiles | Arrow keys, L / H | Select an 8×8 pixel and open the low or high bitplane byte. Both offsets and the bit mask are visible. |
| Tiles | 0–3 | Review the new index and both affected bitplane rows. Each 16-byte tile has eight low bytes followed by eight high bytes. |
| Assets | F10 Load or L | Choose a JSON profile. Up and Down select a resource. Enter opens it. Esc returns to the same list row. |
| Text or palette | Arrows, F3 Edit | Choose a byte by its file offset. Type a hexadecimal value such as `41` and press Enter to review. The prompt also accepts `1=41` for decimal index 1. |
| Pointer table | Up / Down, Enter | Select a pointer and follow its CPU target in Hex. G opens the stored little-endian word. |
| Nametable | Arrows, G or A | Move among 32×30 tile IDs. G opens the selected ID. A opens its attribute byte. |
| Profiled background | Space, F7, Esc | Toggle the ID grid and the color preview, inspect the selected CHR tile with its cell palette, and return to the same map cell. |
| Assets | F9 Store | The prompt suggests a name based on the source offset, such as `NES_00004510.bin`. Type or paste to replace it. Store writes a new file and refuses to overwrite an existing one. For RLE pairs this saves the decoded bytes. F2 marks the encoded source. Structured RLE write-back is unavailable. |

**F1** on any of these screens lists its keys. The
[browser](https://online.hiewbie.com/) has the same screens after **Extensions →
Load extension** with `nes-cartridge.hxe`.

In the structure, field, value, bank, resource and pointer lists, click to
select a row, turn the wheel to move the selection, or double-click to use
Enter. The close mark works like Esc in the front window. In a review,
a click inside the window changes nothing: use the keyboard or the key bar.

In Hex, **Enter** uses the [ordinary Code viewport](reference/hiew-8.63.md).
A RESET near the start of the file can share the first page with header
bytes. **/** starts decoding at the selected byte without changing the
address. A RESET beyond that page already appears on the first line.

A review is the one of every extension edit. **Esc** or **F8** cancels.
**Enter** or **F5** stages a single undoable change and positions Hex on the
first changed byte. F5 and F8 also decide for the later changes of the plugin
until it is unloaded, and with Alt always. **Ctrl+Z** and **Ctrl+Y** undo and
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

The independently written [decoder](../plugins/mos6502-decoder/src/lib.rs),
which the [`mos6502` plugin](../plugins/mos6502/README.md) also uses,
covers all 151 official NMOS opcodes, and the stable undocumented ones in a
[CPU profile](#undocumented-opcodes). Only Code or an explicit disassembly
request decodes instructions. In the main editor, header bytes, CHR, inactive
banks and instructions spanning discontiguous file ranges appear as data.
The CPU-addressed report can assemble an instruction from distinct checked
bank sources. An unknown opcode advances one byte, and an instruction without all
of its bytes takes the rest. Indirect JMP has no guessed destination. An absolute
address of data in PRG, as in `LDA $C123`, has a key that opens the byte in Hex. This capability excludes assembly and
execution. Broader ISA support follows
[#81](https://github.com/stokaro/hiewbie/issues/81).

### Undocumented opcodes

A few games use opcodes that MOS Technology did not document. Code shows
them as undefined at first:

```text
#UD         ; undocumented
```

In Code press **Ctrl+A**, then **C** until the CPU row shows `Undocumented
opcodes`, and **Enter**. The rows then read

```text
LAX         $12 ; LDA+TAX
AXS         #$FC ; X=(A&X)-imm
#UD         ; unstable opcode
SED         ; ADC/SBC stay binary
```

The comment names the operation. Seven opcodes have a result that depends on the
chip or on DMA, so they stay undefined. The choice does not change the other
instructions, their keys or the CPU map. A file does not say whether it uses
these opcodes: data that is read as code also contains them. The
[catalog](cpu-encodings.md#ricoh-2a03-and-2a07-undocumented-opcodes) has the
opcodes, the sources and the other processors.

Without a terminal, use `--contribution decoder` with
`--cpu nes-cartridge.2a03.undocumented`, or add the word `undocumented` to a
`disasm=` query.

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
plugin accepts the profile. A failed load preserves the previous selection.
The profile stays loaded for the open document. The index command uses the
profile that F8 accepted last when it describes the open cartridge. The plugin
keeps that profile as its [private data](commands.md#private-data).

The [independent generated fixture](../tests/fixtures/nes_images.rs) and
[matching profile](../tests/fixtures/nes-assets.json) cover nametable,
palette, pointer, text and `rle_pairs` data. RLE uses a nonzero count byte
and one value byte per run. Both encoded and decoded lengths are declared
and bounded. `03 41 02 42 01 43` produces `AAABBC`. The decoder preserves
the source span and has no write-back operation. Further text encodings,
levels, metatiles, music and uploaded graphics require their own layout
definitions and qualified transformations.

## Headless inspection

`--run-extension` runs the index of the plugin, and its `query` argument asks
for something else. The words of a query have a space between them.

```sh
hiewbie --run-extension nes-cartridge.hxe image.nes
hiewbie --run-extension nes-cartridge.hxe --extension-argument 'query=header cpu=C100 ppu=0000' image.nes
hiewbie --run-extension nes-cartridge.hxe --bank 0:1 --extension-argument 'query=header disasm=8000' uxrom.nes
hiewbie --run-extension nes-cartridge.hxe --extension-argument query=tile-bytes=6 --extension-output tile.bin image.nes
```

| Word of the query | Answer |
| --- | --- |
| none | The index of windows, sections, banks, vectors and resources |
| `header` | The header, the mappings and the diagnostics as text |
| `cpu=ADDR`, `ppu=ADDR` | What the hexadecimal address shows, in the text or the JSON |
| `disasm=ADDR` | 16 instructions from a CPU address, in the text or the JSON |
| `undocumented` | With `disasm=`: decode the [undocumented opcodes](#undocumented-opcodes) too |
| `tile=N` | The planes and color indices of a CHR tile, in the text or the JSON |
| `json` | The [snapshot](format-records.md#nes-cartridge-records) |
| `tile-bytes=N` | The 16 bytes of a tile |
| `extract=NAME` | The stored bytes of a resource. The name takes the rest of the query |
| `decoded=NAME` | The decoded bytes of a resource. The name takes the rest of the query |

The last four answers are a file, which `--extension-output` writes. It never
replaces an existing file. `--extension-argument profile=FILE` loads an asset
profile, and `--bank 0:N` selects the PRG bank of UxROM or the CHR bank of
CNROM. A run by name does not use the profile that F8 loaded.

`--contribution address-map`, `decoder` and `format-view` print the address
map, the instructions and the F8 screens without a terminal, see
[the command guide](commands.md#contribution-points-on-the-command-line).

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
the Hex and Code positions before and after **/**, the exported tile,
the decoded bytes, every saved byte and the unchanged
source ROM. The [MIT notice](assets/nes-void-lancer-LICENSE.txt) accompanies
the video. No game ROM is distributed here. The recorder installs the
checked-in plugin before it starts the editor.

[Tests of the plugin](../plugins/nes-cartridge/src/tests.rs),
[terminal controls](../crates/hiewbie/src/terminal/nes_tests.rs) and
[process tests](../crates/hiewbie/tests/nes_cli.rs) exercise malformed
inputs, exact source navigation, bank changes, revision invalidation,
cancellation, transactions, save, reopen and patch verification.
Run the [Unix PTY replay](../scripts/pty_smoke.py) with
`python3 scripts/pty_smoke.py --binary target/debug/hiewbie --only-nes-cartridge`.
The [Windows ConPTY suite](../scripts/windows_prompt_smoke.ps1) drives the
Windows executable separately, and the
[browser smoke test](../scripts/web_smoke.mjs) loads the plugin into the page.
Each platform's CI job reports its own runtime result. See [source and license notes](references-and-reuse.md).
