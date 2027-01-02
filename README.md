<h1 align="center">
  <img src="docs/assets/hiewbie-logo-light.png#gh-light-mode-only" alt="hiewbie" width="320">
  <img src="docs/assets/hiewbie-logo-dark.png#gh-dark-mode-only" alt="hiewbie" width="320">
</h1>

<p align="center"><strong>An open-source, cross-platform hex editor and disassembler.</strong></p>

<p align="center">
  <a href="https://github.com/stokaro/hiewbie/releases/latest"><img alt="Latest stable hiewbie release" src="https://img.shields.io/github/v/release/stokaro/hiewbie?style=plastic"></a>
  <a href="https://github.com/stokaro/hiewbie/releases/tag/nightly"><img alt="Download the nightly build" src="https://img.shields.io/badge/try-nightly-orange?style=plastic"></a>
  <a href="https://github.com/stokaro/hiewbie/actions/workflows/rust.yml"><img alt="Rust CI" src="https://img.shields.io/github/actions/workflow/status/stokaro/hiewbie/rust.yml?branch=main&amp;label=CI&amp;logo=github&amp;style=plastic"></a>
  <a href="#required-release-platforms"><img alt="Build targets: macOS, Linux, Windows, FreeBSD" src="https://img.shields.io/badge/build%20targets-macOS%20%7C%20Linux%20%7C%20Windows%20%7C%20FreeBSD-blue?style=plastic"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-blue?style=plastic"></a>
</p>

If you've wanted HIEW beyond Windows, hiewbie is for you. It brings the
familiar terminal workflow to macOS, Windows, Linux, and FreeBSD. Use
familiar keys to switch between Text, Hex, and Code, follow addresses
and branches, and edit bytes or instructions.

Our goal is to support everything HIEW can do and go further while preserving
the commands and workflows HIEW users know. hiewbie is an independent project
written in Rust and released under the [MIT License](LICENSE).

**[Download the latest stable release](https://github.com/stokaro/hiewbie/releases/latest)** for macOS, Windows,
Linux, FreeBSD or the browser. Verify the archive against the
[`SHA256SUMS`](https://github.com/stokaro/hiewbie/releases/latest/download/SHA256SUMS)
from the same release. Keep the native editor and helper together.

### Nightly build

To try a change before the next release, take the
[nightly build](https://github.com/stokaro/hiewbie/releases/tag/nightly). It is the newest
commit of `main` that passed the checks of a release. The macOS archives are signed and
notarized. The links stay the same, and the files behind them change every night that has a new checked commit.

| System | Nightly build |
| --- | --- |
| macOS | [Apple silicon](https://github.com/stokaro/hiewbie/releases/download/nightly/hiewbie-nightly-aarch64-apple-darwin.tar.gz) · [Intel](https://github.com/stokaro/hiewbie/releases/download/nightly/hiewbie-nightly-x86_64-apple-darwin.tar.gz) · [Universal](https://github.com/stokaro/hiewbie/releases/download/nightly/hiewbie-nightly-universal-apple-darwin.tar.gz) |
| Windows | [x64](https://github.com/stokaro/hiewbie/releases/download/nightly/hiewbie-nightly-x86_64-pc-windows-msvc.zip) · [ARM64](https://github.com/stokaro/hiewbie/releases/download/nightly/hiewbie-nightly-aarch64-pc-windows-msvc.zip) |
| GNU/Linux | [x64](https://github.com/stokaro/hiewbie/releases/download/nightly/hiewbie-nightly-x86_64-unknown-linux-gnu.tar.gz) · [ARM64](https://github.com/stokaro/hiewbie/releases/download/nightly/hiewbie-nightly-aarch64-unknown-linux-gnu.tar.gz) · [RISC-V 64](https://github.com/stokaro/hiewbie/releases/download/nightly/hiewbie-nightly-riscv64gc-unknown-linux-gnu.tar.gz) |
| FreeBSD | [x64](https://github.com/stokaro/hiewbie/releases/download/nightly/hiewbie-nightly-x86_64-unknown-freebsd.tar.gz) · [ARM64](https://github.com/stokaro/hiewbie/releases/download/nightly/hiewbie-nightly-aarch64-unknown-freebsd.tar.gz) |
| Browser | [Web ZIP](https://github.com/stokaro/hiewbie/releases/download/nightly/hiewbie-nightly-web.zip) |

Compare a file with [`SHA256SUMS`](https://github.com/stokaro/hiewbie/releases/download/nightly/SHA256SUMS). `hiewbie --version`
shows the workspace version and the commit. Please add
both to a [bug report](https://github.com/stokaro/hiewbie/issues).

**[Open Hiewbie in your browser](https://online.hiewbie.com/).** Inspect a local
file or try the built-in ELF example. File bytes stay on your device, and edits
are downloaded as a separate copy. The online edition identifies the exact
deployed `main` commit.

**[Read the documentation](https://docs.hiewbie.com/).** It has a first session
with pictures, [what each key does](https://docs.hiewbie.com/reference/keys/),
[a guide for HIEW users](https://docs.hiewbie.com/hiew/),
[what is better than in HIEW 8.63 or different on purpose](https://docs.hiewbie.com/hiew/beyond/)
and [how to write a plugin](https://docs.hiewbie.com/plugins/first/).

[Project website](https://hiewbie.com/) · [Browser capabilities](web/README.md)

<p align="center">
  <img src="docs/assets/hiewbie-demo.gif" alt="hiewbie disassembles its own macOS ARM64 and FreeBSD x86-64 builds, inspects executable layouts, searches bytes and strings, exports a selection, and patches a temporary copy. Key overlays show each action.">
  <br>
  <a href="docs/screencast.md">Reproduce this screencast</a> ·
  <a href="docs/assets/nes-void-lancer-demo.mp4">Explore an NES cartridge (MP4, 4:52)</a>
</p>

**Current status.** hiewbie supports binary editing, disassembly, executable
inspection, and instruction patching. The [compatibility ledger](docs/compatibility-status.md)
records the scope and limits of each feature. The [HIEW 8.63 test report](docs/evidence/requirement-replay.md)
links all 157 requirements, 49 UX cases and 25 reference scenarios to
named checks. The [decision register](docs/ux-deviations.md) describes
intentional differences. The [package report](docs/evidence/main-candidate.md)
records which archives ran on each target and the limits of those tests.

In Text mode, press **F8 → F2** to browse the
[encoding catalog](docs/commands.md#native-encoding-catalog). Type a
name or code page such as `1251` to narrow the list.

In Hex mode, wide terminals show up to 32 bytes per row.
Use `--hiew-layout` for the 16-byte limit. For writable regular files,
[private drafts](docs/settings.md#pending-edits-on-disk) are enabled by default.
Drafts can contain file bytes in plain form. Set `spill.journal` to `false`
to turn them off.

## Compatibility and extensibility roadmap

Full HIEW feature parity includes advanced workflows and extension
compatibility. The [HIEW 8.63 comparison](docs/reference/hiew-8.63.md) records
evidence for selected behaviors. The [compatibility specification](docs/compatibility.md)
defines the broader goal.

- **Windows HEM binary compatibility.** Run existing HIEW External Modules
  (HEM) without recompilation through a compatible Windows host.
- **Portable HEM binary compatibility.** Run qualified original x86 HEM
  modules through a restricted interpreter on non-Windows hosts.
- **HEM source and API compatibility.** Preserve the HEM API where possible
  so modules can be rebuilt for macOS, Linux, and FreeBSD, with
  platform-specific adaptations where needed.
- **hiewbie's own cross-platform plugin system.** Provide an extension API
  for new commands, analysis capabilities, views, and file formats.

The [Windows x64 and ARM64 packages](docs/commands.md#original-hem-modules)
use a separate 32-bit helper for F11 and `--run-hem`. The module runs
with your Windows permissions. Only approve modules you trust.
On macOS, GNU/Linux and FreeBSD, the editor uses a restricted interpreter
in a separate helper process. [Qualification](docs/hem-corpus-results.md)
covers specific module versions and workflows.

The [release web ZIP](web/README.md#editor-controls) includes the restricted
HEM worker. It needs cross-origin isolation. Tests cover PeEntryPointHere
1.05 and XorBlock 1.00. The [capability matrix](docs/capabilities.md#extension-capabilities)
explains the limits on each platform. Supply your own original modules.

A source-compatible API for rebuilding HEM modules remains a roadmap item.
Hiewbie's own plugins run in the native editor and the browser. They can
analyze files, show views and formats, add commands and resident views,
and propose edits for review.

## Build and run

Install Rust through [rustup](https://rustup.rs/). The repository selects Rust
1.101.0 and commits its dependency lockfile. A native system linker is required;
macOS uses Xcode command-line tools and Windows uses the MSVC build tools.

```sh
git clone https://github.com/stokaro/hiewbie.git
cd hiewbie
cargo build --release --locked --package hiewbie
cargo run --release --locked --package hiewbie -- path/to/file.bin
```

The command is `target/release/hiewbie` (`hiewbie.exe` on Windows). A file path
alone opens Text at byte zero. Use `hiewbie --mode hex file.bin` to open Hex.
At 142 columns, ordinary files show 32 bytes per row. Long addresses need
151 columns. In Hex, press F1, End, Space to switch between 16 and 32 bytes
for this session. Use `--hiew-layout` for the 16-byte maximum or
`--wide-layout` to override a [saved preference](docs/settings.md#hex-row-width).

You can also inspect a file read-only or run a command without opening the editor.

```sh
cargo run --locked --package hiewbie -- --read-only path/to/file.bin
cargo run --locked --package hiewbie -- --dump --offset 0x100 path/to/file.bin
cargo run --locked --package hiewbie -- --headers path/to/program
cargo run --locked --package hiewbie -- --structures --structure-page 0 path/to/firmware.te
cargo run --locked --package hiewbie -- --imports path/to/program.exe
cargo run --locked --package hiewbie -- --symbols --slice 1 path/to/universal-macho
cargo run --locked --package hiewbie -- --disassemble --entry path/to/program
cargo run --locked --package hiewbie -- --disassemble raw.bin
cargo run --locked --package hiewbie -- --disassemble --arch x86-64 --base 0x1000 raw.bin
cargo run --locked --package hiewbie -- --capabilities
cargo run --locked --package hiewbie -- --capabilities --json
cargo xtask check
```

`--dump` prints at most 256 bytes; it does not require a terminal. Offsets are
hexadecimal by default; append `t` for decimal. A leading dot selects an absolute
virtual address, for example `--offset .401000`. In DOS MZ, `--offset 0003:0004`
uses a segment:offset relative to the load module. In NE, `--offset .10004`
selects offset 4 of segment 1. For NetWare modules, a dotted
offset is relative to the code payload. Use `--` before a filename that
starts with a hyphen. Files are opened with bounded reads, including offsets
beyond 4 GiB, without loading the complete file into memory.

Use `hiewbie /Oh=0 file.bin`, `hiewbie /Ot=END file.txt`, or
`hiewbie /Oc=OEP program.exe` to open Hex at offset zero, Text on the last
full page, or Decode at the executable entry point. The native options are
`--mode text|hex|decode` and one of `--offset`, `--end`, or `--entry`.

The native editor reads Decode shortcut order from `JumpTable` in `hiew8.ini`.
Pass `--ini PATH` or `/INI=PATH` to choose a file explicitly.
The same INI accepts DOS color bytes in `ColorCodeMemory` and
`ColorCodeNumber` for Decode operands.
See [Decode key configuration](docs/commands.md#configure-decode-keys).

### HXE authoring utility

The standalone `hxe` command packs and unpacks portable extensions, validates their
static loader contract, inspects metadata and computes or compares SHA-256 hashes.
It uses the same HXE parser as the editor. Validation runs no guest code unless
`--probe-abi` explicitly requests a bounded call to the guest's ABI export.

```sh
cargo install --locked --path crates/hiewbie-hxe
hxe info examples/plugins/block-sum/block-sum.hxe --json
hxe validate examples/plugins/block-sum/block-sum.hxe
hxe validate examples/plugins/block-sum/block-sum.hxe --probe-abi --json
```

See the [HXE command reference](docs/hxe.md) for packaging, extraction, overwrite
protection, reproducible build checks, ABI probing and JSON output.

## Current controls

| Context | Keys | Behavior |
| --- | --- | --- |
| View | Enter | Cycle Text / Hex / Code, keeping the file offset |
| View | F4 | Choose Text, Hex or Code; arrows select, Enter applies, Esc cancels |
| View | F3 / Ctrl+E | Begin a pending overwrite transaction |
| View / edit | Alt+S | Save Copy As: write the file with its pending changes to a new path |
| Editor | Alt+P / Ctrl+P | Export the visible body in HIEW format. F2 in the prompt selects the full UTF-8 frame |
| Editor | Alt+B | Switch the sound of red windows. It is off at the start |
| View | F5 / Ctrl+G | Goto a hex, decimal `t`, or relative file offset. Use a dot for a mapped VA or PE RVA, and two dots for a current-section offset |
| Hex / Decode view | Alt+F1 | Toggle virtual addresses and file offsets |
| View | `$` | Copy the displayed address, in Code the address of the current instruction |
| View / edit | D in Help | List the differences from HIEW 8.63 with their reasons |
| View / edit | Alt+A | Show the file offset, address, RVA and section of the byte at the cursor |
| View / edit | Alt+D | Compare the file with another one |
| View | Backspace | Return after Goto, Search, or an executable target jump |
| View | Alt+Backspace | Go forward again to the place that Backspace left |
| Hex / Code view | Ctrl+F5 / Ctrl+X | Set a signed display base or anchor the cursor to `*address` |
| View | F7 / Ctrl+F | Search exact hex bytes or UTF-8 text with ASCII case folding |
| View | Alt+F6 / Ctrl+W | Collect strings with an encoding and file, block, or image scope |
| Strings | F6 / F9 / G | Choose encoding or scope / filter / go to the selected string bytes |
| Search | Tab / F2 / F4 / F5 | Switch field / reverse direction / file or completed block / last hit |
| View | Shift+F7 / Ctrl+Enter / Ctrl+R | Repeat in the same direction from the last hit, without wrapping |
| Hex / Code view | `*` / `[` / `]` | Start, finish, or clear a block / first byte / last byte |
| Hex / Code view | Alt+`*` / Ctrl+`*` or Ctrl+K | Move the marked endpoint / select the whole file |
| Hex edit | F4 / F5 / F6 | Edit bits in one byte, word, or dword |
| Hex edit | Alt+F3 / Alt+F4 / Ctrl+T | Enter a dword or qword / choose any integer editor |
| Integer editor | F9 / Esc | Stage the complete field / cancel this field |
| View / edit | Ctrl+U / Alt+J | Review pending patches, with original/current ranges and byte previews |
| Pending patches | Enter / Ctrl+U / F2 | Visit the selected range / return to review / export a reproducible patch without saving the source |
| Pending patches | F3 / Space / F4 | Take back the selected or marked changes / mark a change / apply a patch file |
| Hex / Code view | Alt+M / Alt+N | Color the completed block or the current byte / go to the next color mark |
| Code view | Alt+L | Highlight a text, such as a register, in every row on the screen |
| Hex / Code view | `;` | Write or edit a comment at the current byte |
| Completed block | Alt+F2 | Repeat a Hex or ASCII pattern across the mark. F7 assembles pattern bytes. F9 saves the staged fill |
| Completed block | F2 | Write raw bytes to a file. Confirm its path, offset, and format. Use `*` as the offset to append |
| Completed block | Shift+F5 / Shift+F6 | Copy or move to the cursor. In the confirmation Insert or Ctrl+B switches placement and Y stages the transfer |
| Decode edit | F2 / Enter | Open the assembler at the current instruction |
| Assembler | F4 / Ctrl+P | Toggle CommandSelect / preview the bytes and patch span |
| Decode edit, no block | Alt+F2 | Replace the current instruction with architecture-appropriate NOPs |
| View | F9 | Browse and open a file |
| View | Esc / F10 | Quit and restore the opening modification time / quit with the current time |
| View | Ctrl+Backspace / Tab | Open session history / cycle its files |
| View | `+` / `-` | Store the screen as a bookmark / go back to the active bookmark |
| View | Alt+1 to Alt+8 / Alt+- / Alt+0 | Go back to a numbered bookmark / remove the active one / clear the bookmarks of all views |
| View / edit | Ctrl+. / Ctrl+- | Start or stop recording a macro / list the nine macro slots |
| View / edit | Ctrl+0 to Ctrl+8 | Play a macro slot at the cursor |
| View | Ctrl+F9 / Ctrl+F11 / Ctrl+F12 | Select / previous / next command-line file |
| Editor viewport | Left click / wheel | Select a displayed byte or instruction / scroll rows or pages |
| Text view | Wheel click | Return to the former position |
| Files / History | F9 | Switch between the directory and history lists |
| History | F2 / F5 / F8 | Toggle full paths / mark for Tab / remove a history entry |
| Files | Arrows / Enter / Esc | Select / open a directory or file / cancel |
| Files | F2 / F3–F8 / F10 | Toggle hidden entries / sort and reverse / set a filename mask |
| View | F8 / Ctrl+O | Executable header window with the format's keys in the footer; S slices, T structures, G file ranges |
| [NES cartridge](docs/nes-cartridges.md), with the [NES plugin](plugins/nes-cartridge/README.md) | F8, then F5 / F6 / F7 / F9 | Go to RESET (Enter in Hex opens Code) / inspect banks / browse CHR tiles / open declared resources |
| Game Boy cartridge, with the [Game Boy plugin](plugins/gameboy/README.md) | F8, then F5 / F6 | Go to the entry (Enter in Hex opens Code) / select the bank at 4000h |
| Game Boy Advance cartridge, with the [Game Boy Advance plugin](plugins/gba/README.md) | F8, then F5 / F6 | Go to the entry (Enter in Hex opens Code) / select the load address of a multiboot image |
| AVR firmware, with the [AVR plugin](plugins/avr/README.md) | F8, then Enter / F5 | Decode the selected vector / go to the reset vector |
| ESP8266 or ESP32 firmware, with the [Xtensa plugin](plugins/xtensa/README.md) | F8, then F5 / F6 / F7 | Go to the entry point (Enter in Hex opens Code) / list the segments / select one of the images of the file |
| Headers | F7 / F9 / N | Parsed imports / exports / all symbols; tables load on request |
| Symbols | Enter / R | Follow target bytes / the exact metadata record |
| View / Edit | Alt+= / Ctrl+L | Open the 64-bit Calculator |
| Calculator | Enter / Insert / Page Up | Evaluate / toggle insertion / clear the expression |
| Calculator | Ctrl+E | Evaluate with checked signed 64-bit arithmetic |
| View | Ctrl+A | Decoder profile, byte order and explicit raw base |
| Code | Shift+F1 | Switch between x86 and ARM; 64-bit x86 changes to Thumb |
| Code | Ctrl+F1 / Ctrl+B | Cycle the width (x86 16/32/64, ARM 16/32), then automatic |
| Hex / Decode view | F6 / Ctrl+D | Find the first x86 reference to the current address |
| Decode, viewing | Ctrl+F6 / Ctrl+T | Find the next x86 reference |
| Decode, viewing | Alt+F9 | Toggle instruction-aligned and byte-by-byte reference scanning |
| Decode, viewing | 1–9 / A–Z / 0 | Follow a displayed destination, return, or cycle through reference hits. `JumpTable` configures the labeled keys |
| Code, viewing | / | Restart decoding at the current byte |
| Hex edit | Left / Right / Tab | Select either hex digit / switch to printable ASCII entry |
| Decode edit | Tab / Enter / F2 | Edit the selected instruction as assembly |
| Hex edit | Insert / Ctrl+B | Toggle between overwrite and insertion; Ctrl+B on a Mac, which has no Insert key |
| Input fields | Insert / Ctrl+T | Toggle between overwrite and insertion |
| Code, viewing | Home / End | Go to the first / last instruction on the screen |
| Hex insert | Delete / Ctrl+End | Delete the current byte / reach the append position |
| Hex / Code | Shift+F3 / Shift+F2 | Insert repeated bytes / confirm deletion of a completed block |
| Hex / Code edit | F10 | Confirm pending truncation at the cursor |
| Edit | F3 / Backspace | Restore the original current / previous byte |
| Edit | Ctrl+Z / Ctrl+Y | Undo / redo pending byte changes |
| Edit | F9 / Ctrl+S | Save and complete the transaction |
| Edit | Esc | Discard the transaction without writing |
| Hex/Text | Arrows, PgUp/PgDn, Home/End | Move by byte, row, page, or row edge |
| Code, viewing | Up/Down, PgUp/PgDn | Traverse instruction rows; reverse movement uses known boundaries or the documented byte/alignment fallback |
| Code | Left/Right | Move by byte for explicit resynchronization |
| Text / Hex view | Ctrl+PgUp / Ctrl+PgDn | Move the screen by one row |
| Hex view | Ctrl+Left / Ctrl+Right | Move the screen by one byte |
| Text view | Ctrl+Left / Ctrl+Right | Scroll by 20 columns with wrapping off, move the first byte of the screen with wrapping on |
| Code view | Ctrl+Left / Ctrl+Right | Show one byte less / more in the opcode column |
| Any view | Ctrl+Home / Ctrl+End | Move to the first / last byte |
| View | Ctrl+Alt | While both are held: the license panel, and in Text a ruler of the columns |
| View | Ctrl+C | Cancel the active operation or exit |
| Context | F1 / Esc | Help / cancel the active operation before exiting |

Calculator value tags accept explicit byte order: `@W:be` reads an unsigned
16-bit big-endian value, `@w:le` a signed little-endian value. Bare tags retain
little-endian behavior. See the [expression contract](docs/calculator.md) for
widths, precedence, checked arithmetic and errors.

Run `hiewbie` without a filename to browse the working directory. F9 opens
the same browser from a view, saves in edit mode, and opens parsed exports
in headers. Give multiple paths to browse files in argument order. History
retains the mode and offset of each visited file for the session. Native Text
supports the [native encoding catalog](docs/encoding-support.md), including
UTF-8/16/32, DOS/OEM, Windows, ISO, Mac, EBCDIC and CJK profiles, plus optional
user-supplied translation tables. F8 → F2 opens the searchable native picker;
`hiewbie --encodings --json` reports its individual capabilities.
In Hex and Decode edit, F9 can save a change to either hex digit while
preserving the other half of the byte. Bracketed
paste enters data in supported prompts and is rejected during byte editing.
macOS function keys may require Fn. When macOS or your terminal reserves F11,
press **Ctrl+N** to open the extensions catalog. You can also click **11 Hem**
when the window is wide enough to show it. The function bar preserves the
dense 80-column layout. Above 80 columns, it distributes the visible slots
across the full width, including their clickable padding. Run
`hiewbie --key-report` in the affected terminal, press the keys you want to
test, then press Esc twice to print the negotiated protocol and decoded
events. The report omits bracketed paste contents. See
[the input decision](docs/adr/0002-terminal-input.md) for terminal behavior and
remaining gaps.

On macOS, **Cmd+Up** and **Cmd+Down** are aliases for Ctrl+Home and Ctrl+End
when the terminal forwards them. iTerm2's regular Command modifier stays with
the terminal unless a key mapping forwards it or the profile maps Command to
Super. To forward just these two combinations, run
`python3 scripts/iterm2_cmd_arrows.py` from your preferred iTerm2 profile. The
installer adds a dynamic profile that forwards the two keys when hiewbie is
the foreground job. You can also select **hiewbie Cmd arrows** from the
Profiles menu and switch back when you finish.

In Code edit mode, digits write bytes, Backspace cancels a pending digit or
restores the previous byte and moves there, and vertical movement uses the byte
grid rather than instruction rows. Backspace in Code view returns from a branch.

F3 restores the selected byte from the current transaction's source; it is
different from undoing the most recent command. Backspace first cancels an
incomplete hex digit, otherwise restores and moves to the previous byte.
Ctrl+Z/Y additionally undo/redo commands, including restores. The
[Hiew 8.63 comparison](docs/reference/hiew-8.63.md) records documentation-derived
expectations, observed Windows console behavior, and remaining search, Text,
and navigation differences.

Saving stages the logical document in a sibling temporary file before
replacement and checks for external changes. A small edit of a large file is
[written into the file](docs/adr/0001-document-storage.md#in-place-saves-of-large-files)
after its old and new bytes are in a recovery record. So is an edit of a file with several
hard links. The editor offers Save Copy As for symlinks and read-only sources. The
[storage decision](docs/adr/0001-document-storage.md) describes preserved
metadata, cancellation, concurrent-writer limits, and recovery.

The [recorded Unix terminal scenario](docs/evidence/native-editor.cast) shows
the initial workflow. It is generated from a temporary fixture by the automated
PTY test, not a comparison recording of proprietary HIEW.

## Executable analysis

The inspected architecture is independent of the host: the same ARM64 Mac build
can decode an x86 PE and an ARM64 Mach-O. Automatic selection uses image metadata.
An unrecognized raw file starts in x86-32, or in A32, Thumb or AArch64 when it
[looks like such code](docs/commands.md#raw-code-detection). In Decode, Shift+F1
switches between x86 and ARM and Ctrl+F1 cycles the width. Profiles are `x86-16`, `x86-32`, `x86-64`,
`arm`, `thumb` and `aarch64`. The profile dialog offers automatic selection,
little/big/automatic instruction byte order, raw addressing and an explicit base.
The title and Decode rows distinguish mapped VAs, raw-based addresses and unmapped
file offsets. Use F4 then Decode, or press Enter from Hex. In the default x86
view, adjacent single-byte NOPs share a row and Page Up and Page Down move by the
visible rows. The headless listing reports each instruction individually.
[Windows Decode evidence](docs/evidence/hiew-8.63-windows-decode.json)

| Input | Selected current capabilities |
| --- | --- |
| PE32 / PE32+ | Headers, mappings, entry, ordinary name/ordinal imports and exports, explicit forwarders |
| COFF objects | `.obj` and `.o` files of MSVC, clang-cl and MinGW, also in the `/bigobj` form: sections, symbols, and branches that follow their relocations |
| ELF32 / ELF64 | Extended numbering; program/section records, section-backed `SYMTAB`/`DYNSYM`, REL/RELA scalar relocations and RELR in either byte order ([scope and bounds](docs/elf-structures.md)) |
| Mach-O32 / Mach-O64 | Every load-command record, section flags/ranges, `LC_MAIN` and baseline `LC_UNIXTHREAD` entries, `SG_HIGHVM`, section relocations and `LC_SYMTAB`/nlist in either byte order |
| Universal Mach-O | Fat32/fat64 tables, explicit `--slice N` or header-dialog selection; indices start at zero |
| DOS MZ | Load module, initial CS:IP and SS:SP, relocation records, overlay, and segment-relative navigation |
| NE | Header fields, segment records, initial registers, ordinal-relative navigation and x86-16 near branches |
| LE / LX | Object and page mappings, entry bundles, names, imports, resources, and read-only fixup records |
| NetWare NLM / LAN / DSK | Version 4 x86 headers, code/data/custom payloads, code-relative entry and exit, and allocation-only data records |
| TE / TE64 | One 40-byte firmware header, machine-based width, checked stripped-header translation, sections, entry, relocation/debug records and raw patch/save/reopen |

The first fat slice is the default, independent of the computer's CPU. Invalid
metadata leaves raw viewing and byte editing available. Edited headers and
instructions are reinterpreted from the current logical bytes; undo, discard and
save invalidate dependent results. Selecting a field or region navigates to its
actual backing bytes and never rebuilds the executable.

`--headers` prints at most 64 fields, regions and slices per category;
`--disassemble` prints at most 32 rows. `--symbols`, `--imports` and `--exports`
print at most 64 entries and every coverage note. `--structures` prints 64 records
per page; `--structure-page N` reaches subsequent pages and every coverage note
is printed. These seven output modes are
mutually exclusive. `--arch`, `--endian`, `--raw` and `--base`
are explicit interpretation controls. Setting a base selects raw addressing;
it cannot be combined with slice selection. Unknown or truncated instructions
retain their bytes. See the [Decode assembler workflow](docs/commands.md#decode-assembler).

In headers, T opens the shared structure list. Enter follows a checked target;
R follows the exact source record even when its interpretation is unsupported.
Left/Right scroll the selected detail. Selections are tied to document generation
and fat member; edits and member changes invalidate them. Relocations are
inspected, never applied. [Format-record scope and fixtures](docs/format-records.md)
explain unsupported commands, loader-specific relocations, TE machine labels,
and source provenance. TE symbol/import/export tables remain unavailable.

`hiewbie --identify FILE...` says what any files are, in the words of the `file`
program: packers, installers, archives, images, scripts and text encodings. For an
executable it also lists the entry point, libraries, build ID, version strings and
other facts, as text or JSON.
See [file types](docs/commands.md#file-types-on-the-command-line).

hiewbie opens a file in an archive without unpacking it first. Press Enter on a
ZIP, 7z, RAR or TAR archive in Files and answer whether to open a file from it or
the archive itself, or run `hiewbie games.zip/ROGUE.EXE`. The
member is read-only, and Alt+S saves an edited copy.
See [archives](docs/commands.md#archives).

`--capabilities` reports the backends compiled into this executable without
opening a file. Add `--json` for the versioned, machine-readable contract shared
with headless consumers. Decoding, text assembly, references, symbols, formats,
extensions and devices have independent entries, including unavailable features
and their limits. Research probes do not enable production assembly. The
[capability contract and finite roadmap](docs/capabilities.md) distinguish current
support from evaluated MIPS, PowerPC, RISC-V and other optional extensions.

Symbol tables load only when requested and have separate read, entry and text
budgets. Their results follow logical byte edits, undo, restore, discard, save
and selected Mach-O slice. A table error leaves headers, Code and raw access
available. Enter follows a definition's backed bytes or a PE import's IAT pointer
slot; it does not resolve an external function. R opens the source metadata
record, including unresolved names, forwarders and definitions without file
bytes. Names are escaped before terminal or CLI output.

Executable inspection includes PE delay imports and bound descriptors,
ELF section-backed and sectionless dynamic symbols, and Mach-O export tries,
dyld binding streams, and supported chained fixups. These readers report
the supported records and the remaining coverage limits.
[Current format and symbol capabilities](docs/capabilities.md#independent-production-operations)
· [Symbol navigation recording](docs/evidence/symbol-navigation.cast)

x86 and AArch64 decode little-endian instructions. ARM and Thumb also support
BE32 and linked ELF32 BE8. Instruction order and container data order are
tracked separately. See the [compatibility ledger](docs/compatibility-status.md#isa)
for supported ISA subsets and remaining analysis gaps.

## Project specification

- [Implementation epic](https://github.com/stokaro/hiewbie/issues/1)
- [HIEW compatibility and acceptance requirements](docs/compatibility.md)
- [Architecture and implementation plan](docs/architecture.md)
- [Build, release, and platform matrix](docs/build-and-release.md)
- [Compiled capabilities and extension roadmap](docs/capabilities.md)
- [Fuzzing, corpus replay, and resource limits](docs/fuzzing.md)
- [Reference projects and reuse policy](docs/references-and-reuse.md)
- [Contributor and agent instructions](AGENTS.md)
- [Development workflow and verification](docs/development-workflow.md)
- [Implemented command inventory](docs/commands.md)
- [Hiew 8.63 reference comparison and 25 scenarios](docs/reference/hiew-8.63.md)

## Product goals

- Reproduce the console HIEW experience in Rust, with native macOS, Windows,
  Linux, and FreeBSD executables.
- Support raw bytes, executable structures, disassembly, and textual assembly
  patches through one consistent document model.
- Keep host CPU support separate from the instruction sets in files. A macOS
  ARM64 executable must still analyze and patch x86/x64 Windows binaries.
- Achieve full HIEW feature parity, including advanced and legacy workflows,
  while preserving familiar commands and keys.
- Improve on the original with ARM64 analysis, undo/redo, reproducible patch
  workflows, and automated compatibility tests.

## Required release platforms

The required target set follows the inspected ArtCraft application release
matrix. The [machine-readable manifest](build/targets.json) retains every row
and records intended runtime baselines, toolchain requirements, capability
profiles, configured CI strategies and release blockers. Per-build evidence is
bound to a commit and artifact digest; configured or compiled support does not
establish a minimum-OS runtime result. Native CI is
configured for macOS, Windows, and Linux on x64/ARM64. The
[Linux RISC-V](docs/build-and-release.md#linux-risc-v-release-candidate) and
[FreeBSD x64 and ARM64](docs/build-and-release.md#freebsd-release-candidates)
qualifiers build portable tarballs. FreeBSD x64 runs in a KVM virtual
machine. FreeBSD ARM64 and Linux RISC-V run under QEMU emulation.
The [macOS candidate workflow](docs/build-and-release.md#signed-macos-candidates)
handles signing and notarization for thin and universal archives. The
[browser workflow](.github/workflows/web.yml) builds a static-site archive
and exercises it in Chromium. The [runtime matrix](docs/build-and-release.md#5-compilation-and-runtime-validation)
identifies each minimum environment and the approved limits of its evidence.

| Platform | Required architectures / delivery |
| --- | --- |
| macOS | Apple Silicon and Intel; universal terminal binary |
| Windows | x64 and ARM64 |
| Linux | x86_64, AArch64, and RISC-V 64 |
| FreeBSD | x86_64 and AArch64 |
| Web | Static-site archive with a WebAssembly core and browser terminal |

See the [build specification](docs/build-and-release.md) for exact Rust target
triples, reference commits, validation levels, and release artifacts. Apple
Silicon and Intel Macs have the same usability requirements for function
keys, Option/Alt, keyboard layouts, Unicode paths, and terminal restoration.

## Development approach

The native terminal application and the [browser editor](web/README.md)
share the portable `hiewbie-core`. The browser supports opening local files,
navigation, editing, and downloading a patched copy. The browser guide lists
filesystem, device, and feature limits.

`cargo xtask check` validates the workspace, `cargo xtask targets` lists the
target matrix, and `cargo xtask build --target TRIPLE` builds the declared
package. For native targets, `cargo xtask package` builds a deterministic
Unix tarball or Windows ZIP from matching inspection evidence and
`cargo xtask verify-package` checks the archive against the exact artifact
and its minimum-runtime evidence. `cargo xtask notices` writes the dependency
notices that native and browser packages carry. `cargo xtask verify-release`
checks every required asset, checksum, package, universal slice and runtime
record. See the [candidate results](docs/evidence/main-candidate.md)
and the [published download checks](docs/evidence/main-candidate.md#published-files).
[Build and artifact commands](docs/build-and-release.md#4-portable-orchestration-and-repository-structure)

Stable workspace tests replay generated seeds against parser, symbol, decoder,
address, search and editor invariants. Separate bounded libFuzzer campaigns use
coverage feedback, and a WebAssembly harness replays the same portable corpus.
The editor harness compares bytes and transaction history with an independent
model. See the [fuzzing guide](docs/fuzzing.md) for reproduction and CI budgets.

AI-assisted contributions are welcome and must satisfy the same review,
licensing, compatibility, and automated verification requirements as other work.

## References and license

[HIEW](https://www.hiew.ru/) is the behavior reference. This is an independent
implementation, with no affiliation or endorsement implied. Its proprietary
source, binaries, and assets are not part of this repository.

[ArtCraft's applications](https://getartcraft.com/apps) inform the portable Rust
architecture and release coverage. Their licensing is evaluated per repository
and per reused file; see [reuse notes](docs/references-and-reuse.md).

hiewbie's original source and documentation are licensed under the [MIT
License](LICENSE). Third-party components retain their own licenses and notices;
see [third-party development material](THIRD_PARTY_NOTICES.md).
