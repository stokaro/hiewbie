# NES cartridge inspection and editing

Issue [#263](https://github.com/stokaro/hiewbie/issues/263) adds an independent
NES cartridge workflow. It is an additive hiewbie feature. HIEW 8.63 remains
the compatibility baseline; this workflow does not claim an original HIEW
runtime observation or a later-version parity result.

## Container and address domains

The portable reader recognizes the 16-byte iNES and NES 2.0 headers and keeps
the declared and available trainer, PRG-ROM, CHR-ROM, and trailing spans
separate. NES 2.0 extended and exponent-multiplier ROM sizes, explicit RAM/NVRAM
shifts, mapper, submapper, timing, mirroring, battery, and console fields are
retained. Nonzero legacy padding makes the mapper uncertain. A truncated
section is reported with its available raw bytes; its missing suffix is never
fabricated. A missing NES 2.0 CHR-ROM does not imply CHR-RAM.

The format records show the header, section and physical bank spans, and the
stored NMI/reset/IRQ vectors. They use file offsets. CPU and PPU locations have
separate address domains and are never inserted into the executable's flat
region map. NROM, UxROM, and CNROM mappings are qualified only for supported
bank geometry, submapper zero, and ordinary NES/Famicom console type. Vs.
System, PlayChoice-10, and extended console layouts remain physical-only.
UxROM's lower PRG window and CNROM's CHR
window stay unresolved until an analyst selects a bank. A selection is an
inspection context, not a reconstruction of mapper registers during execution.
Internal RAM and I/O do not become file targets. PRG-RAM is labeled RAM only
when declared. Unsupported mapper variants retain physical bank records and
raw bytes without CPU/PPU target claims.

The reader is based on [NESdev's iNES](https://www.nesdev.org/wiki/INES),
[NES 2.0](https://www.nesdev.org/wiki/NES_2.0),
[NROM](https://www.nesdev.org/wiki/NROM),
[UxROM](https://www.nesdev.org/wiki/UxROM), and
[CNROM](https://www.nesdev.org/wiki/CNROM) format descriptions. No source or
binary from a commercial game is copied into the repository.

The in-tree 2A03 decoder uses the documented 151 NMOS 6502 opcodes and
addressing modes from the [NESdev instruction reference](https://www.nesdev.org/wiki/Instruction_reference)
and the [standard opcode matrix](https://www.masswerk.at/6502/instruction-tables/).
The code is independently written; no third-party decoder is included.

The [color MP4 screencast](assets/nes-void-lancer-demo.mp4) records a real
native terminal session against the independently built MIT-licensed
[VOID LANCER](https://github.com/Riyoway/void-lancer-nes) homebrew ROM at
revision `f936b33073cb40915e3195a653710d6f3ec767b5`. It shows reset and
IRQ disassembly, instruction selection, a direct branch follow and return,
raw source navigation, then a reviewed CHR pixel edit and exact save. The
ROM is not stored in this repository. The game's copyright and MIT terms
accompany the recording in its [license notice](assets/nes-void-lancer-LICENSE.txt).
The recording was captured at 100 × 35 cells with the classic color theme;
its CHR tile view shows raw palette indices because no game palette is inferred.

## Native and headless workflows

Open cartridge headers with F8, then press **C** or **F10** on the overview. The cartridge
panel has Summary, CHR tiles, Resources, and 2A03 disassembly pages. Tab cycles
pages; T, R, and D open the latter three directly. D starts from the checked
reset vector. In disassembly, Up/Down select an instruction, Enter follows a
direct branch only when its CPU target has a qualified physical PRG source,
Backspace returns, 1/2/3 open the NMI/reset/IRQ targets, and G opens the
selected instruction's raw source. The panel shows CPU and file offsets
together. Linear decoding does not infer that every displayed byte is code.
Unknown unofficial opcodes and truncated tails remain one-byte raw rows;
indirect JMP and targets in RAM, I/O, or ambiguous banks are not followed.
P selects the next UxROM PRG bank, and C selects
the next CNROM CHR bank. G follows a complete physical bank, tile, or declared
resource. On Summary, 1/2/3 follow the decoded NMI/reset/IRQ target when its
current bank mapping is unique and file-backed. Brackets change the tile number, arrow keys move the pixel cursor,
and 0–3 prepares a pixel-color edit. The preview shows the old and new color
indices, source offset, and exact bitplane bytes. Enter stages one undoable
change; Esc cancels it. The panel closes after a committed edit so its old
revision cannot be reused. L on Resources loads an external JSON profile; E
prepares a byte edit in the selected declared resource using `index=HH`.
The selected resource shows a bounded preview: nametable cells with tile and
attribute source offsets, raw palette indices, pointer targets under the
current bank context, or escaped text bytes. Enter focuses a nametable map;
arrows select one of its 32×30 cells and G follows that tile ID's source byte.
On Summary, E prepares `M=0/1` horizontal/vertical mirroring,
`B=0/1` battery, or `T=0..3` NES 2.0 timing. Geometry and mapper fields are
excluded from this structured editor. Normal Hex mode still allows raw header
inspection and editing, with the same standard save and patch workflow.

The headless interface uses the same cartridge model:

```sh
hiewbie --structures image.nes
hiewbie --nes-cartridge --nes-cpu C100 --nes-ppu 0000 image.nes
hiewbie --nes-cartridge --nes-prg-bank 1 --nes-cpu 8000 uxrom.nes
hiewbie --nes-cartridge --nes-disasm C100 image.nes
hiewbie --nes-cartridge --nes-chr-bank 1 --nes-tile 0 cnrom.nes
hiewbie --nes-cartridge --nes-profile assets.json image.nes
hiewbie --nes-cartridge --nes-profile assets.json --nes-extract message image.nes > message.bin
```

CHR tiles are 8×8 color-index grids decoded from two 8-byte bitplanes; no
display palette is inferred. A profile may provide four explicit RGB preview
swatches, which change only the display. Without them, the TUI and CLI show
indices 0–3. The source bank and 16 file bytes are shown. The
[NESdev nametable layout](https://www.nesdev.org/wiki/PPU_nametables) gives
960 tile IDs followed by 64 attribute bytes; the profile decoder reports a
tile and its 2-bit palette selector, without treating runtime nametable RAM
as ROM. A palette resource exposes its 32 raw indices. Pointer tables decode
little-endian CPU addresses under the current bank context, retaining
unresolved results. Text resources expose raw bounded bytes.

## Explicit asset profiles

No cartridge-wide resource directory is inferred. Version 1 profiles verify
the mapper, declared PRG/CHR geometry, and an exact marker in a physical PRG
bank before exposing any resource. A profile identifies each resource by
physical PRG bank and offset within that 16 KiB bank. The complete
declared resource must be present. Profiles are limited to 64 KiB of JSON,
128 resources, 80-byte names, and 1 KiB per resource. Unsupported or incomplete
entries reject the entire profile before any extraction.

```json
{
  "name": "Independent homebrew fixture",
  "version": 1,
  "identity": {"mapper":0,"prg_rom_bytes":32768,"chr_rom_bytes":8192,
    "marker_bank":1,"marker_offset":1024,"marker_bytes":[72,66,50,54,51,78,69,83]},
  "preview_palette": [[16,16,16],[80,120,240],[240,160,40],[250,250,250]],
  "resources": [
    {"name":"nametable","prg_bank":1,"bank_offset":2048,"kind":{"type":"nametable"}},
    {"name":"palette","prg_bank":1,"bank_offset":3072,"kind":{"type":"palette"}},
    {"name":"pointers","prg_bank":1,"bank_offset":3104,"kind":{"type":"pointer_table","entries":3}},
    {"name":"message","prg_bank":1,"bank_offset":1280,"kind":{"type":"text","length":6}}
  ]
}
```

The profile is analyst-authored and explicitly names unencoded physical
bytes. Encoded asset formats require a declared decoder, source provenance,
and verified inverse before they can offer structured editing; none is
implicitly guessed from a marker. Editing a byte through a profile changes
its exact physical source. The standard document transaction, Undo/Redo,
save, and patch exporter preserve unrelated bytes. No universal cartridge
checksum or header repair is attempted.

## Acceptance evidence and remaining boundaries

The independently authored [homebrew fixture](../tests/fixtures/nes_images.rs)
contains boot code, vectors, CHR data, and profile-declared nametable,
attribute, palette, pointer, and text bytes. [Core regressions](../crates/hiewbie-core/src/formats/nes_tests.rs)
cover header variants, truncation, overflow, mapper-bank selection, tile
bits, profile decoding, stale reviews, read-only refusal, header edits, and
Undo. [Headless tests](../crates/hiewbie/tests/nes_cli.rs) cover mappings,
binary extraction, profile failure, patch verification, save, and exact reopen.
[Native control tests](../crates/hiewbie/src/terminal/tests.rs) exercise
keyboard selection, branch follow/return, raw source navigation, preview,
cancel, edit, and stale-view refusal. The
[`--only-nes-cartridge` PTY replay](../scripts/pty_smoke.py) exercises a real
terminal, exact save, cancel, and read-only refusal. The Windows
[ConPTY suite](../scripts/windows_prompt_smoke.ps1) includes the same route;
its runtime evidence is separate from the local Unix PTY result.

The in-tree decoder covers the 151 official NMOS opcodes in the NES cartridge
workflow. It is not a general Code-mode or assembly backend, and does not
claim unofficial opcode coverage. Broader ISA integration remains subject to
the [#81 capability contract](https://github.com/stokaro/hiewbie/issues/81).
Mapper emulation, console execution, CHR-RAM snapshots, game-specific
resources without a profile, and unknown encoded formats are outside this
reader. Windows ConPTY qualification must be recorded separately from Unix
PTY, unit, and process tests.
