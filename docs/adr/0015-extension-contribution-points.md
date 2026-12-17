# 0015. Extension contribution points for platforms and instruction sets

**Status: Accepted by #874. The `decoder` and `address-map` points are
implemented; the `format-view` and `pixels` points and headless contributions
are proposed and not implemented.**

## Context

A plugin can read bytes, add commands and resident views, propose reviewed
edits and keep names ([ADR 0008](0008-wasm-plugin-runtime.md),
[ADR 0013](0013-integrated-plugin-workflows.md),
[ADR 0014](0014-single-file-hxe.md)). It cannot decode instructions for the
Code view, map CPU addresses to file offsets, own F8 for a file format or draw
a picture of the bytes. Support for a platform therefore has to go into the
core. The NES 2A03 decoder, the cartridge parser, the bank mapping and the
tile and resource views live in `hiewbie-core` and the terminal frontend
(#263), and the `nes-cartridge` plugin only adds an index.

Today the core has no decoder registry: `DecodeMode` is a closed enum and
`decode_in_profile` one `match`. Address mapping, F5 Entry and Goto with a dot
call either `Executable::va_to_file` or the NES `Cartridge`. F8 dispatch tries
the built-in formats first and offers an extension's `format=` reader only for
files that none of them claims.

The NES move (#875) and Z80 (#873) are the first users of this record and its
acceptance tests.

## Decision

Add four contribution points and a headless form of each. A plugin declares
each point it implements in its manifest, with the version of that point. The
host keeps everything that is not specific to the platform: rendering, caching,
stepping, labels, the jump table, the return stack, history, review, undo and
saving. A plugin returns data records; it never draws, never moves the cursor
and never writes bytes.

| Point | What the plugin supplies | What the host does with it |
| --- | --- | --- |
| `decoder` | Length, text, operand spans and static targets of instructions at an address | Code rows, stepping, the jump-table keys and labels; `--disassemble` with headless use |
| `address-map` | Ranges from addresses to file offsets, switchable banks, mirrors, entry points | Goto `.address`, F5 Entry, vector lists, branch targets, history |
| `format-view` | F8 pages: header rows, diagnostics, field lists, child pages, editable fields | The F8 screen, field editing through the proposal and review path |
| `pixels` | A grid of palette indices with the byte range of each cell | A resident view drawn by the host, cell selection, reviewed edits |

### Declaration and versions

The manifest schema stays `hiewbie-extension 4`. A new optional line, which
may repeat, names a point and its version:

```text
contributes=decoder@1
contributes=address-map@1
```

Each point has its own version, starting at 1. The host lists the versions it
implements for each point. At load it rejects a manifest that names an unknown
point or version, an export that no declaration asks for, or a declaration
whose export is missing, with a message that names the line. This is the rule
that imports and resident views already follow. A later version of one point
does not change the others. Plugins without `contributes=` lines load and run
exactly as before; their `.hxe` files do not change.

The plugin ABI stays 2. Each point adds exports that exist only when the point
is declared; ABI 1 modules cannot declare points.

### Decoder

```text
contributes=decoder@1
decoder=z80:Z80:4:1:16
cpu=z80:z80-nmos:Zilog Z80 (NMOS)
cpu=z80:z80-cmos:Zilog Z84C00 (CMOS)
```

`decoder=<id>:<name>:<longest instruction>:<alignment>:<address bits>`
declares an architecture. A plugin may declare up to four, each with up to
eight CPU profiles (`cpu=<decoder id>:<profile id>:<name>`). An id has 1 to 15
lowercase ASCII letters, digits or hyphens; a name has 1 to 40 printable ASCII
characters and may contain colons. The longest instruction is 1 to 15 bytes,
the alignment 1 to the longest instruction and the address 8 to 64 bits. The
lines follow `format=` and come before `reads=`, in the order `contributes=`,
`decoder=`, `cpu=`, and a `cpu=` line names a decoder declared before it. A
`decoder=` line needs `contributes=decoder@1`, and `contributes=decoder@1`
needs at least one `decoder=` line.

The architecture appears as `<plugin>.<id>` in `analysis.set-architecture`, in
the Shift+F1 and Ctrl+A list and in the browser's architecture list only while
the plugin is loaded. Its profiles are `<plugin>.<id>.<profile>` in
`analysis.set-cpu-profile`, and C in the Ctrl+A list cycles them. Without a
selected profile the plugin uses its default. The alignment is the width of a
data row and of a step back from an unknown position.

The export is
`hiewbie_decode(length: i32, address: i64, count: i32, decoder: i32, profile: i32) -> i32`.
The host writes a window of `length` bytes through `hiewbie_input`, gives the
address of its first byte and asks for up to `count` instructions (at most
64). `decoder` is the position of the `decoder=` line among those of the
manifest, from 0. `profile` is the position of the selected `cpu=` line of that
decoder, from 0, or -1 when no profile is selected. The result is the length
of the reply, which the host reads with `hiewbie_output`, as for an analysis.
The reply has one `I` record per instruction, in order, each followed by its
`O` and `T` records:

```text
I <length> <status>[ <text>]     status: ok, unknown, truncated, data
O <start> <end> <role>           operand span in <text>: mnemonic, register, immediate, address
T <kind> <address>               static target: jump, branch, call, read, write, vector
```

Numbers are decimal, without a sign or leading zeros. An `ok` instruction
needs text; for the other statuses the text is optional and the host shows the
bytes with the status. An unknown or truncated instruction is a result: it
consumes at least one byte. The host checks every record: the length is
between 1 and the declared maximum and within the window, the text is at most
80 printable characters, without control or bidirectional formatting
characters and without a leading or trailing space, an
instruction has at most 16 spans, which lie inside the text in order without
overlap, at most 8 targets, and targets fit the declared address bits. The
reply has at least one and at most `count` instructions and at most 256 KiB.
The first invalid reply stops the plugin for the document.

A `jump`, `branch` or `call` target numbers the row in the jump table, and its
key follows the target in Code. A `read`, `write` or `vector` target becomes
the memory operand of the row, and its key opens the data in Hex. Only the
first code target and the first data target are used; the others are
checked but not shown yet.
Operand spans are checked but Code does not color them yet.

The core has `DecodeMode::Contributed` and `CpuProfile::Contributed`, both
holding a `ContributedName`, and a `Decoders` trait that the frontends
implement over the plugin runtime; `hiewbie-core` does not depend on Wasmi.
The core asks for a window of up to 64 longest instructions, cut at the end of
the document, of the address space and of a contiguous mapped range, and
caches up to 4,096 complete instructions by document revision, architecture,
profile, offset and address, so scrolling does not call the plugin again.
Targets resolve through the file's own mapping, or through the address map
when one applies.

### Address map

```text
input=document
format=0:424E4B31
contributes=address-map@1
address-space=cpu:BNK1 CPU:16
```

`address-space=<id>:<name>:<address bits>` declares the one address space of
a plugin. The id and name follow the rules of `decoder=`, and an address has 8
to 64 bits. The line follows the `decoder=` and `cpu=` lines, needs
`contributes=address-map@1` before it, and `contributes=address-map@1` needs
it. The map reads the document, so the manifest needs `input=document`. The
space is `<plugin>.<id>` in `analysis.set-address-map`; the plugin's `format=`
lines are its signatures for the automatic choice below.

The export is `hiewbie_map(length: i64) -> i32`, called once per document
revision and bank selection. The guest reads the document with
`hiewbie.read`. `hiewbie.context(16 + slot)`, for slots 0 to 15, returns the
bank that the user selected in that slot, or -1. The result is the length of
the reply, which the host reads with `hiewbie_output`. The reply has one
record per line, in any order:

```text
R <start> <end> <slot>|- <file offset>|- <access>   a range; - for no slot or no file bytes
S <slot> <name> <bank count>                        a switchable slot
B <slot> <bank> <file offset> <length> <name>       a bank of a slot
M <start> <end> <of>                                <start>-<end> shows the addresses from <of>
E <address> <name>[ entry]                          a vector; one may be the entry
```

Numbers are decimal and `<end>` is the last address of a range. The access is
`-` or `r`, `w` and `x` in this order; it is checked and kept but does not
restrict anything yet. A slot or bank name has 1 to 40 printable ASCII
characters and does not start or end with a space; the bank name is the rest
of the line. A vector name has 1 to 16 printable ASCII characters without a
space.

The host checks the whole map. Ranges are sorted and do not overlap; ranges,
mirrors and vectors fit the address bits; file ranges and banks lie inside
the document. A mirror lies outside every range and other mirror and refers
to addresses inside one range. Each slot has a `B` record for each bank, each
range of a slot lies inside one of its banks, all ranges of a slot show the
same bank, and that bank is the one the user selected, if any. At most one
vector is the entry. Limits: 256 ranges and mirrors together, 16 slots, 1,024
banks, 64 vectors and a 256 KiB reply. A call runs in a fresh instance with
50 million fuel and 500 ms (`MAX_MAP_FUEL` and `MAX_MAP_TIME`), and can call
only the host functions that read the document and the context. An empty reply
is invalid ("the map has no range"): a plugin answers this way for a file it
cannot map.

Goto with a leading dot, Entry, the vectors and the branch targets of Code,
including the `T` records of a contributed decoder, go through the map. Hex
and Code show the mapped addresses; bytes outside the map keep their file
offsets in Hex and are data rows in Code with the reason, such as
`Switchable bank 0 is not selected`. An unmapped address stays unavailable
with a precise message: `address 4000 is not in the address map of BNK1 CPU
(banked-map.cpu)` or `address 100 has no file bytes in ...`. History keeps the
address space, the address and the bank selection, so two mirrors of the same
bytes stay distinct entries, and Backspace restores the bank. The command
`analysis.select-bank <slot> <bank>` switches a bank and keeps the cursor at
its address when the slot shows it. Shift+F8, in Hex and Code and only while
a map applies, lists the slots, banks and vectors with the plugin's names
(see MAP-01 in [the UX decision register](../ux-deviations.md)); the command
`analysis.open-address-map` opens the same list. The browser has the commands
but no list yet.

Built-in formats keep their mapping. `analysis.set-address-map` takes
`auto` (the default), `none` or `<plugin>.<id>`. With `auto`, a plugin's map
applies only to a file that no built-in format claims (PE, ELF, Mach-O, NE,
LE, NES and the others), without a raw base, a DOS `.COM` choice or forced
raw addressing, and whose first bytes match one of the plugin's `format=`
signatures. An explicit `<plugin>.<id>` wins over all of these, including the
NES mapping, until the user chooses `auto` or `none`. `none` turns maps off.

The core has `address_map::AddressMaps`, a trait that the frontends implement
over the plugin runtime, and checks every map with `check_map`; it does not
depend on Wasmi. It caches the map by space, document revision and bank
selection.

### Format view

```text
format=0:4E45531A
contributes=format-view@1
```

When a manifest's `format=` signature matches and no built-in format claims the
file, F8 opens the plugin's pages. The export is `hiewbie_page(length, page)`.
Page 0 is the header. The reply uses the row records of ADR 0008 (`V`, `G`,
`C`, `S`, `L`, `F`, `M`) and adds:

```text
P <page> <title>                                  a child page that F-keys and Enter open
W <field> <offset> <length> <kind> <name>        an editable field: uint-le, uint-be, bits, text, choice
```

Editing a field opens the host's input for its kind. The host sends the new
value to `hiewbie_event`; the plugin answers with a proposal, which goes
through the existing review: one undo step, the consent rules of
`capability=edit`, and the original bytes when the user cancels. A format view
proposes only same-length edits.

After #875, NES is no longer a built-in format, and the NES plugin owns F8 for
cartridges. Built-in formats still win for the files they claim.

### Pixels

```text
contributes=pixels@1
view=tiles:show-tiles:CHR tiles:pixels
```

`pixels` is a new kind of resident view (ADR 0013). Its report:

```text
Q <index> <rrggbb>                         palette entry, at most 16
Y <row> <indices>                          one row of cells, one hex digit per cell
Z <x> <y> <width> <height> <offset> <length>   the bytes behind a rectangle of cells
```

The grid is at most 256 by 256 cells. The terminal draws two cells per
character with half blocks and the nearest color the terminal has; the browser
draws a canvas. The arrows move a cell cursor, Enter goes to the cell's bytes,
and a printable key is sent to `hiewbie_update` with the cell, as resident
views already do. A pixels view may return a proposal when the plugin declares
`capability=edit`; it goes through the same review as a format view. Other
resident views still cannot propose edits.

### Headless use

Not implemented yet: `--arch` and `--cpu` refuse an extension's architecture or
profile and say to choose it in the editor. `--run-extension` gains
`--contribution`:

```text
hiewbie --run-extension z80.hxe --contribution decoder:z80 --offset 100 --address 8000 --count 16 --json file.bin
hiewbie --run-extension nes.hxe --contribution address-map --json game.nes
hiewbie --run-extension nes.hxe --contribution format-view:0 --json game.nes
hiewbie --run-extension nes.hxe --contribution pixels:tiles --json game.nes
```

The JSON output keeps `schema_version` 1 for existing invocations and uses 2,
with `instructions`, `address_map`, `pages` or `pixels`, for a contribution.
Platform options such as `--nes-*` are then not needed in `hiewbie`.

### Limits and failures

Each call runs under the existing fuel, time and memory limits of ADR 0008.
Decoder calls get a smaller budget, 20 million fuel and 100 ms per batch
(`MAX_DECODE_FUEL` and `MAX_DECODE_TIME`), because Code calls them while the
user scrolls. Each batch runs in a fresh instance and cannot call the host.
A map call gets 50 million fuel and 500 ms (`MAX_MAP_FUEL` and
`MAX_MAP_TIME`) and may only read the document and the context.
Replies are limited to 256 KiB.
Results carry the document revision they were computed for, and the host
discards results for an older revision.

A plugin that traps, runs out of fuel or time, or returns an invalid record is
stopped for that document. For a decoder, the architecture stays selected and
Code shows the bytes as data rows whose comment names the plugin and the
reason, until the user unloads and loads the plugin again or chooses another
architecture; the bytes stay readable in Hex and in Code with the built-in
architectures. After an unload the selection also stays, and the rows say that
no loaded extension decodes it. For an address map, the host drops the map for
that document with the reason `the map of <plugin> stopped for this
document: <reason>`. With `auto` the file keeps its raw addressing, and a
dotted Goto that has no raw base to use reports that reason; with an explicit
choice every dotted Goto reports it. `analysis.open-address-map` shows it
too. None of these failures
changes a byte or panics the host. Hostile-plugin tests cover invalid lengths,
targets outside the image, oversized text, overlapping or inconsistent ranges,
traps and timeouts.

## Delivery

1. This record, manifest parsing and `contributes=` validation. Done in #874:
   `decoder@1` and `address-map@1` load; `format-view` and `pixels` are
   refused as not implemented yet.
2. The decoder point, the core trait and an example plugin that decodes CHIP-8.
   Done in #874 with [`chip8-decoder`](../../examples/plugins/chip8-decoder/README.md).
3. The address map and an example with two switchable banks and a mirror.
   Done in #874 with [`banked-map`](../../examples/plugins/banked-map/README.md).
4. The format view and an example that reads and edits a small header.
5. Pixels and an example that draws 1-bit and 2-bit tiles.
6. Headless contributions and the rows of `docs/extension-coverage.md`.

Each step runs its example natively on macOS, Linux, Windows and FreeBSD and in
the browser, as the existing examples do. #875 then moves NES onto these points
and #873 adds Z80.

## Consequences

- A platform becomes a plugin that can be released on its own. The core stops
  growing with each platform.
- The core needs an extensible architecture identity in place of the closed
  `DecodeMode`, and a decoder interface that the frontends provide. Built-in
  x86 and ARM keep their direct path.
- Decoding through an interpreter is slower than native code. The batch call
  and the revision cache keep the number of calls small; the decoder budget
  bounds a slow plugin.
- Each point is versioned on its own, so a change to the pixel grid does not
  break decoders.
