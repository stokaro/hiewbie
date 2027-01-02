# 0015. Extension contribution points for platforms and instruction sets

**Status: Accepted by #874. The `decoder`, `address-map`, `format-view` and
`pixels` points and their headless use are implemented. #964 added
`decoder@2`, and #836 adds `assembler@1`.**

The owner approved the proposal on 2026-12-17. On 2026-12-18 the owner
reviewed and accepted the changes made during implementation. On 2026-12-23
the owner approved version 2 of `format-view` and `address-map`, which the NES
move (#875) needs. The owner has not yet reviewed the assembler point that #836
adds.

## Context

This section describes the state before #874. A plugin can read bytes, add
commands and resident views, propose reviewed edits and keep names ([ADR
0008](0008-wasm-plugin-runtime.md), [ADR
0013](0013-integrated-plugin-workflows.md), [ADR
0014](0014-single-file-hxe.md)). It cannot decode instructions for the Code
view, map CPU addresses to file offsets, own F8 for a file format or draw a
picture of the bytes. Support for a platform therefore has to go into the core.
The NES 2A03 decoder, the cartridge parser, the bank mapping and the tile and
resource views live in `hiewbie-core` and the terminal frontend (#263), and the
`nes-cartridge` plugin only adds an index.

Today the core has no decoder registry: `DecodeMode` is a closed enum and
`decode_in_profile` one `match`. Address mapping, F5 Entry and Goto with a dot
call either `Executable::va_to_file` or the NES `Cartridge`. F8 dispatch tries
the built-in formats first and offers an extension's `format=` reader only for
files that none of them claims.

The NES move (#875) and Z80 (#873) are the first users of this record and its
acceptance tests.

## Decision

Add four contribution points and a headless form of each. #836 adds a fifth,
`assembler`. A plugin declares each point it implements in its manifest, with the
version of that point. The
host keeps everything that is not specific to the platform: rendering, caching,
stepping, labels, the jump table, the return stack, history, review, undo and
saving. A plugin returns data records; it never draws, never moves the cursor
and never writes bytes.

| Point | What the plugin supplies | What the host does with it |
| --- | --- | --- |
| `decoder` | Length, text, operand spans and static targets of instructions at an address | Code rows, stepping, the jump-table keys and labels; `--contribution decoder` without a terminal |
| `assembler` | Encodings of one typed instruction for its decoder | The assembler field, the checks of the encodings, the patch review, undo and saving; `--contribution assembler` without a terminal |
| `address-map` | Ranges from addresses to file offsets, switchable banks, mirrors, entry points, names of the unmapped parts | Goto `.address`, F5 Entry, vector lists, branch targets, history |
| `format-view` | F8 screens: windows in HIEW's forms with their lines, function keys, prompts, proposed bytes | The frames, colors and key bar, the prompts and files, the review, jumps |
| `pixels` | A grid of palette indices with the byte range of each cell | A resident view drawn by the host, cell selection, reviewed edits |

### Declaration and versions

The manifest schema stays `hiewbie-extension 4`. A new optional line, which
may repeat, names a point and its version:

```text
contributes=decoder@1
contributes=address-map@2
```

Each point has its own version, starting at 1. The host implements
`decoder@1`, `decoder@2`, `assembler@1`, `address-map@2`, `format-view@2` and
`pixels@1`. At load it rejects a manifest that names an unknown point or version,
an export that no declaration asks for, or a declaration whose export is missing,
with a message that names the line. This is the rule that imports and resident
views already follow. A later version of one point does not change the others.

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
the Ctrl+A list and in the browser's architecture list only while
the plugin is loaded. Its profiles are `<plugin>.<id>.<profile>` in
`analysis.set-cpu-profile`, and C in the Ctrl+A list cycles them. Without a
selected profile the plugin uses its default. The alignment is the width of a
data row and of a step back from an unknown position.

The export is `hiewbie_decode(length: i32, address: i64, count: i32, decoder:
i32, profile: i32) -> i32`. The host writes a window of `length` bytes through
`hiewbie_input`, gives the address of its first byte and asks for up to `count`
instructions (at most 64). `decoder` is the position of the `decoder=` line
among those of the manifest, from 0. `profile` is the position of the selected
`cpu=` line of that decoder, from 0, or -1 when no profile is selected. The
result is the length of the reply, which the host reads with `hiewbie_output`,
as for an analysis. The reply has one `I` record per instruction, in order,
each followed by its `O` and `T` records:

```text
I <length> <status>[ <text>]     status: ok, undefined, unknown, truncated, data
O <start> <end> <role>           operand span in <text>: mnemonic, register, immediate, address
T <kind> <address>               static target: jump, branch, call, read, write, vector
```

Numbers are decimal, without a sign or leading zeros. An `ok` instruction
needs text. The host draws the other statuses itself, so all decoders look the
same: `undefined` as `#UD`, `unknown` as `#UNK` and `truncated` as `#TRUNC`,
with the optional text as a comment behind the mark, and `data` as the bytes or
its text.
`undefined` says that the architecture makes the encoding invalid or leaves it
undefined. A module that cannot tell reports `unknown`. #1262 added `undefined` to
both versions of the reply, so a hiewbie from before it refuses such a reply and
stops the plugin for the document. Each status is a
result: it consumes at least one byte. The host checks every record: the length is
between 1 and the declared maximum and within the window, the text is at most
80 printable characters, without control or bidirectional formatting
characters and without a leading or trailing space, an
instruction has at most 16 spans, which lie inside the text in order without
overlap, at most 8 targets, and targets fit the declared address bits. The
reply has at least one and at most `count` instructions and at most 256 KiB.
The first invalid reply stops the plugin for the document.

A `jump`, `branch` or `call` target numbers the row in the jump table, and its
key follows the target in Code. A `read`, `write` or `vector` target becomes
the memory operand of the row, and its key opens the data in Hex. The key of a
`vector` in a row without a code target has the mark `*` (#1252). A row
without a code target gets a second key for its second data address, as a
block transfer has a source and a destination (#979). Only the first code
target is used; the other targets are checked but not shown yet.
Code lays out a row with operand spans as an x86 or ARM row (#1209): the
mnemonic gets HIEW's column of 12 cells and each role its color. When the
decoder has 32 address bits or more, the editor writes every span with the role
`address` in the form of the address mode, also one that is not a target, such
as the operand of `larl`. The target of a branch can become a name. Such a span
must hold only the byte address in hexadecimal, with an optional `#`, `$` or
`0x` in front. A number or a name of another kind, such as the destination in a
microprogram, has the role `immediate` (#1510). A row without spans is one piece
of text, in which the editor replaces the address of the target.

The core has `DecodeMode::Contributed` and `CpuProfile::Contributed`, both
holding a `ContributedName`, and a `Decoders` trait that the frontends
implement over the plugin runtime; `hiewbie-core` does not depend on Wasmi.
The core asks for a window of up to 64 longest instructions. It stops at
the end of the document, address space, contiguous mapped range or
[checked code section](#explicit-elf-code-profiles), whichever comes first.
It caches up to 4,096 complete instructions by document revision, architecture,
profile, offset and address, so scrolling does not call the plugin again.
Targets resolve through the file's own mapping, or through the address map
when one applies.

### Decoder version 2

`decoder@2` (#964) lets the header of an executable choose the decoder and its
profile, takes longer instructions and knows delay slots. Version 1 stays:
its manifests, `.hxe` files and call do not change, and its reply got only the
status `undefined`.

```text
contributes=decoder@2
decoder=toy:Toy machine:18:2:64
cpu=toy:base:Toy base
cpu=toy:extended:Toy extended
machine=toy:elf:60000
machine=toy:pe:60000:extended
machine=toy:macho:16777312
```

The longest instruction is 1 to 32 bytes and a decoder has up to 16 profiles.
`machine=<decoder>:<format>:<value>[:<profile>]` claims a machine value of a
file format, in decimal: `elf` for `e_machine`, `pe` for the `Machine` field
of PE and TE images and COFF object files, `macho` for `cputype`. The lines follow `cpu=` and come
before `address-space=`. A module has at most 32, and each format and value
once.

The host uses a claim only for a machine that hiewbie does not decode itself,
so a plugin cannot replace the x86, ARM or AArch64 decoder. In automatic mode
Code, stepping and the jump table then use the claiming decoder. If several
loaded plugins claim the value, the first loaded one decodes the file, and the
F8 header window names it. An explicit architecture, profile or byte order wins
and stays when the plugin is loaded again. Without the plugin the file behaves
as before.

A module may also export
`hiewbie_profile(decoder: i32, format: i32, machine: i32, subtype: i32, flags: i32, layout: i32) -> i32`
to choose the profile from the header. The host calls it once for a file that
a `machine=` line claims. `format` is 1 for ELF, 2 for PE, TE and COFF object
files and 3 for Mach-O. `subtype` is the Mach-O `cpusubtype`, otherwise 0. `flags`
is `e_flags`, the COFF characteristics or the Mach-O flags. A `/bigobj` file has no
characteristics, so `flags` is 0 there. Bit 0 of `layout` is
set for a 64-bit format and bit 1 for a big-endian one. The result is the
position of a `cpu=` line of the decoder, -1 for the profile of the
`machine=` line, or -2 when the file has no code of the decoder. After -2 the
next loaded plugin with a `machine=` line for the file gets it, and without one
the file behaves as if no plugin claimed it. SuperH needs this: the flags of an
SH-5 file say that its code is of another instruction set (#973). Any other
result stops the plugin for the document. The export needs a decoder with a
`cpu=` and a `machine=` line.

`hiewbie_decode` takes two more arguments: `hiewbie_decode(length: i32,
address: i64, count: i32, decoder: i32, profile: i32, before: i32, order: i32)
-> i32`. The first `before` bytes of the window precede `address`, at most one
longest instruction and only as far as they are contiguous in the file and in
the address space. The module reads them to recognize a delay slot, or to find
the start of an IA-64 bundle, and does not decode them. With an alignment
smaller than the longest instruction the bytes may also be the end of a longer
one, so this is a hint. `order` is 0 for little-endian and 1 for big-endian
data, from the file or from the Endian setting.

`,slot` behind the status `ok`, `undefined` or `unknown` marks an instruction in
the delay slot of the branch in front of it, and `,conditional-slot` one that
runs only when that branch is taken, as after a MIPS branch-likely instruction
or a SPARC conditional branch with the annul bit. Code adds the comment
`delay slot` or `delay slot (conditional)` to the row. The host refuses a slot
with another status, and a slot as the first instruction of a window without
preceding bytes.

A step back in Code decodes from up to eight longest instructions earlier and
takes the last row that ends at the current one. When no start reaches it, the
step is the alignment, as in version 1.

#### Bundles

IA-64 code is a sequence of bundles (#914): 16 bytes with a template and three
instruction slots of 41 bits. Only the bundle has an address. A plugin declares
such code with a line after the `odd=` lines (#1250):

```text
decoder=ia64:IA-64:16:2:64
bundle=ia64:16:5+41,46+41,87+41
```

`bundle=<decoder>:<bytes>:<first bit>+<bits>,...` gives the size of a bundle,
which is a power of two and the longest instruction of the decoder, and its 2 to
8 slots. The bits count from bit 0 of the first byte. The slots are in order and
do not overlap, and each one starts in another byte, the first one in byte 0. A
bundle starts at an address that is a multiple of its size.

Each slot is a row that starts at the byte with its first bit, here at the
bundle's offsets 0, 5 and 10. An instruction can take several slots, but it
cannot end behind its bundle. The bytes at a border hold bits of two slots, so
the module reads one byte behind a row, and for a later slot it reads the
template and the first bits from the bytes before the address.

The host needs no other rule for these instruction sets. Code shows the address
in the first row of a bundle only and joins its rows with a bracket. The title,
Goto, the name prompt and the headless listing use the address of the bundle
plus the number of the slot, from 0, as GDB and the relocations of ELF do. Goto
also takes the address of any other byte and goes to its row. Code opened at a
byte inside a row starts at the bundle. JSON has the slot and its bits in
`bundle`.

The layout is in the manifest and not in the reply, because Goto, the title and
a step back need it for bytes that are not decoded yet. One row for the whole
bundle was the alternative. But a row has a key for one target, a bundle can
have three branches, and the text of three instructions does not fit in 80
columns.

The cost is the same as in version 1: a fresh instance with 20 million fuel
for each call of either export, and no host calls.

Raw bytes have no header. When the detectors of #1027 find an instruction set
that hiewbie does not decode itself, the host looks for a claim with the ELF
values of that set, so a loaded RISC-V plugin also decodes raw RISC-V code.

#### Address units

Some processors address their program memory in words. The data sheets and the
tools of the PIC16 name a place by its word, and a binary dump has two bytes for
each word (#990). A plugin declares that with a line after the `bundle=` and
`context=` lines:

```text
decoder=p16:PIC10/12/16:2:2:15
unit=p16:2
```

`unit=<decoder>:<bytes>` gives the bytes of one address: 2, 4 or 8, and they
divide the alignment of the decoder. The address bits of the decoder then count
units, and there are less than 32 of them: the views rewrite the address
operands of wider decoders, which would need the factor too. Without the line,
the unit is one byte.

The protocol does not change. The host passes byte addresses to the module, and
its `T` records name byte addresses, so a plugin converts both in its text. The
host divides only what the user reads and multiplies what the user types: the
address column and the title of Code, the addresses of the headless listing and
of its JSON, the target of the reference list, the destinations of the browser,
the raw base and Goto `.ADDR`. The data pointers that the reference search looks
for and that Shift+F9 and Shift+F10 read hold the address in units, as the program
does. The PIC18 is different: its tools count words, but the program reads tables
by byte address (#1491). `unit=p18:2:1` says that: `:1` behind the bytes makes the
pointers count bytes. File offsets, the Hex and Text
views and the addresses of extension screens and of maps stay bytes. Hex and Text
of an image show its byte addresses, so there Goto `.ADDR` reads bytes; a raw
file has no other addresses, so it reads units in every view. A position of an
image without an address shows its file offset, also in the headless listing. Its
targets are file offsets too, and the listing takes the new address at each
border of a segment (#1492).
The distance of a Names shift counts what the list shows. The lists of an address
map stay in bytes, while Code with a unit decoder that the user chose over a map
shows and takes units, as for an image.

A decoder with a `unit=` line has no `bundle=` or `config=` line, and no
`code=` line of a map names it, because a map counts and shows bytes.

A unit in the protocol was the alternative. Then every address of a call and of
a record would count units, and each check of the host would need the factor.
The unit only changes what the user reads, so the host keeps one kind of
address.

#### Explicit ELF code profiles

For #1757 the NVIDIA objects used the same ELF machine, header flags
and even kernel bytes for two different GPU variants. A decoder window
at the cursor cannot establish the variant. A `decoder@2` extension can
constrain one explicit decoder to a file profile. After `unit=` and
before `address-space=` it can give one line per decoder.

```text
elf-code=<decoder>:<machine>:<ident>:<flags>:<section>:<type>:<bytes>
```

The machine is the decimal ELF number of a processor for which the
editor has no built-in decoder. The next field holds the
five bytes starting at `EI_CLASS` in hex. Flags and section type are
eight hex digits each, in numeric order. The named section must occur
once and contain exactly the given 1 to 64 bytes, written in hex. A
marker cannot be compressed, executable or a NOBITS section. See the
[SASS manifest](../../plugins/sass/sass.manifest) for a complete line.
The decoder cannot also have `machine=`, `odd=` or `config=`. A profile
never selects a decoder automatically or replaces a built-in decoder.

The editor validates the current document before sharing an instruction
window. Only complete, nonoverlapping ELF section ranges qualify. Windows
and lookbehind stay within one uncompressed, executable PROGBITS section.
Only a stored branch into the same checked code section gets a jump
target. The operand remains visible if the destination falls outside it.
Reference scans skip gaps. A CLI batch reports `end=section` when it runs
out of section bytes. Editing the document invalidates this decision.
An unsupported image retains its bytes. An explicit decoder can still
read raw code without an executable header, where the user supplies
the target. A truncated ELF with its signature intact is never raw code.
The guest gains no new imports or document access.

For a fixed-width, byte-addressed decoder with this constraint, the
[Inspector](../commands.md#inspector) can show one checked destination
batch. It uses the same revision, decoder, profile and byte order as the
listing. The request fits both the 48-byte preview and the verified
code range. It excludes partial slots and decoders that need context,
bundles or configuration. The Inspector keeps just the last preview
for repeat redraws. A fault stops the plugin for this document as in
the main listing.

The guest can finish a reply at a block boundary. For example, the
[SASS guest](../../plugins/sass/src/lib.rs) uses the optional
`batch` argument of `decoder_exports!` to end a reply at a branch,
call, exit or return, even without a known destination. This uses
the existing short batch reply. The main listing continues with a
new request, while the Inspector stops at the last returned instruction.

#### Instruction modes

Some processors have a second instruction encoding, which bit 0 of a code
address selects: Thumb next to ARM, MIPS16e and microMIPS next to MIPS (#965).
A plugin declares one decoder for each encoding and connects them after the
`machine=` lines:

```text
decoder=mips:MIPS:4:4:64
decoder=mips16:MIPS16e:4:2:64
decoder=micromips:microMIPS:4:2:64
machine=mips:elf:8
odd=mips:mips16
odd=mips:micromips
```

`odd=<decoder>:<decoder>` says that the second decoder has the code at odd
addresses. A decoder can have several such lines. Each decoder of odd addresses
is in one line and has none of its own. The host then reads bit 0 of a code
address as the mode and not as a part of the address, in the entry point, in
function symbols and in the `T` records `jump`, `branch` and `call` of all
these decoders. A data address stays as it is.

An odd entry point selects the other decoder in automatic mode. Following a
target or a symbol of the other mode switches the decoder, and going back
restores it, with the code that does this for ARM and Thumb. For ELF files
with machine 8 or 10 the symbol reader also turns the MIPS16 and microMIPS
marks of `st_other` into the mode.

The host calls `hiewbie_profile` for each of these decoders. After -2 for a
decoder of odd addresses the first remaining one gets them. So the flags of a
MIPS file decide between MIPS16e and microMIPS.

A plugin without `odd=` lines has no modes, and its odd addresses are
addresses.

`tests/fixtures/plugins/toy-machine` is the test module: an instruction set
that no real file uses. The real ones are in `plugins/`:
[`plugins/riscv`](../../plugins/riscv/README.md) (#967) and
[`plugins/mips`](../../plugins/mips/README.md) (#965). They share
`crates/hiewbie-decoder-guest`, which walks the window, writes the records and
keeps the limits, so a plugin has only its decode function.

#### Bytes in front of the window

Version 2 gives a decoder one longest instruction in front of the window, which is
enough for a delay slot. The width of an immediate operand of the 65C816 depends on
the last `REP` or `SEP`, which can be hundreds of bytes away (#978). A line after the
`bundle=` lines asks for more bytes:

```text
decoder=w65816:WDC 65C816:4:1:24
context=w65816:512
```

`context=<decoder>:<bytes>` gives the most bytes of `before`, from the longest
instruction to 1,024 (`MAX_CONTEXT_BYTES`). A decoder has one such line. The host gives
fewer bytes at the start of the file, of the address space and of a contiguous range,
as without the line. A decoder with a `config=` line has none, because its records do
not depend on each other. The window and the bytes in front of it share the input:
`hiewbie-decoder-guest` has room for 2,080 bytes, so 64 longest instructions and the
context have to fit there.

The bytes are the only thing that a row can depend on. The host could keep a state
of the decoder for each row and give it to the next call instead. Then a row that the
user reaches with Goto could differ from the same row after scrolling. A decoder should
also use the same number of bytes for each row of a call, because the later rows have
the earlier ones in front of them.

#### Configured decoders

Some decoders cannot know their instruction set in advance. The meaning of a
microcode word is in a profile of its machine (#742), and a user can describe a
small machine in a table. A line of `decoder@2` names the file argument that
the decoder needs (#745):

```text
decoder=table:Opcode table:8:1:32
argument=table:file:Opcode table:
config=table:table
```

`config=<decoder>:<argument>` follows the `argument=` lines. The argument has
the kind `file` and is not optional. A decoder has one such line, and then no
`cpu=`, `machine=`, `odd=`, `bundle=` or `context=` line: the file selects what the first
two select, and all instructions of a file have one size, so there are no
bundles and no second encoding. An argument that only `config=` lines name
does not need the import `hiewbie.argument`.

The editor asks for the file, reads it once and calls
`hiewbie_configure(length: i32, decoder: i32) -> i32` with its bytes as the
input. The output is one of these:

```text
C 2 Toy 16
<state>
```

```text
E Line 5: the value has bits that are not in the mask
```

`C` has the bytes of a record, from 1 to the longest instruction of the
`decoder=` line, and the name of what the file describes, 1 to 60 printable
characters. All bytes after the line are the state, which the module defines.
`E` has the reason in 1 to 200 printable characters and no state. The file and
the state have at most 60 KiB each (`MAX_DECODER_CONFIG_BYTES`,
`MAX_DECODER_STATE_BYTES`). The call has the fuel of an analysis, 200 million
(`MAX_CONFIGURE_FUEL`), because it runs once. A refusal, a trap or an invalid
reply changes nothing: the editor shows the reason and keeps the decoder and
the file that it had. It does not stop the plugin.

`hiewbie_decode` then has two more arguments, `hiewbie_decode(length: i32,
address: i64, count: i32, decoder: i32, profile: i32, before: i32, order: i32,
state: i32, first: i64) -> i32`. The window starts with the `state` bytes of the
state, `before` is 0 and `first` is the number of the first record. A module that
also has a decoder without a `config=` line gets 0 in both arguments for it. Every
instruction of the reply has the size of a record. Only the rest at the end of
the bytes may be shorter, with the status `truncated`.

Record 0 is at the cursor when the user gives the file, because a header can
have any length and only the user knows where the words start. The host counts
the records from there in both directions, but it does not decode in front of
record 0: these bytes are data rows. A position inside a record also gives a
data row, up to the next record, so an offset from Goto or Hex never moves the
records. The file and the place of record 0 stay with the document until the
user gives another file. When the plugin is loaded again, the host calls
`hiewbie_configure` again with the kept file. Without a file the rows are data
and say which file is missing.

The state exists because every decode call runs in a fresh instance. The host
could give the file to each call instead, but parsing 7 KiB of JSON took more
than half of the fuel of a batch. A decoder that keeps its instance between
calls was the other choice. Then a row could depend on the rows that the user
looked at before.

F6 and the reference list refuse these decoders, because nothing says which
records are code. Record sizes that are not whole bytes, and instruction sets
with several sizes, need a decoder of their own.

`crates/hiewbie-decoder-guest` has this side too: `configured`, `refused` and
`decode_records`. The providers are
[`microcode`](../../plugins/microcode/README.md) and the example
[`opcode-table`](../../examples/plugins/opcode-table/README.md). The host knows
neither of the two file formats.

#### Instruction descriptions

A `decoder@2` plugin may also export `hiewbie_describe`. The ordinary decode
call, reply records and ABI version stay the same. The Inspector calls this
export for its selected decoded instruction when descriptions are enabled.
The host skips the export when the setting is off or the panel is hidden.
Older plugins continue to decode using only `hiewbie_decode`.

```text
hiewbie_describe(length: i32, address: i64, decoder: i32,
                 profile: i32, order: i32, state: i32, first: i64) -> i32
```

The input is the optional configured-decoder state, then the exact bytes of
one instruction. `state` gives the length of the opaque prefix and `first`
its record number. Both are zero for an ordinary decoder. `address`,
`decoder`, `profile`, and `order` have their decode meanings. There are no
lookbehind bytes or host calls. The result is a byte count and the guest
writes one explanation to the usual output buffer. Return zero when there is
no description. The host accepts up to 192 bytes of printable ASCII, and
ignores invalid text, traps, and limits without stopping ordinary decoding.
The [CHIP-8 example](../../examples/plugins/chip8-decoder/README.md) shows
an implementation using the same decoded instruction bytes.

### Assembler

`assembler@1` (#836) turns one typed instruction into bytes for the decoders of
the same plugin. It needs `contributes=decoder@1` or `decoder@2` and has no line
of its own. The editor offers it for each decoder of the plugin, except one with
a `config=` or a `bundle=` line.

```text
contributes=decoder@2
contributes=assembler@1
decoder=avr:AVR:4:2:32
```

The export is `hiewbie_assemble(length: i32, address: i64, decoder: i32,
profile: i32, order: i32, destination: i64) -> i32`. The host writes the instruction through
`hiewbie_input`: 1 to 256 bytes of printable ASCII, without blanks at its ends.
`address` is where the instruction starts, a multiple of the alignment within
the address bits. It counts bytes, also for a decoder with a `unit=` line, as for
`hiewbie_decode`. `decoder`, `profile` and `order` are those of `hiewbie_decode`,
and the profile and byte order are the ones that Code decodes with. The result is
the length of the reply, which the host reads with `hiewbie_output`. Every line
of the reply ends with a line feed. It is one to eight encodings, the preferred
one first, or one reason why the text is not an instruction, or one number:

```text
B 0BE2
```

```text
E ldi needs a register from r16 to r31
```

```text
N 68
```

An `N` line is for a plain number that the text has as the destination of a jump,
call or branch. The number means what it means in the rows of the view, as for
the built-in assemblers ([numbers in the
assembler](../commands.md#numbers-in-the-assembler)): in Edit a file offset. It
is 1 to 16 hexadecimal digits, with `-` for a negative one. The host computes the
address that it stands for and calls again with it in `destination`, which is
`i64::MIN` in the first call. A second `N` for one instruction is a fault of the
assembler. An address that the text marks, such as `.68`, needs no question, so
a module with several destinations in one instruction has to mark all but one.

A `B` line has 2 to 30 hexadecimal digits, two for each byte, and a reason has 1
to 200 printable ASCII characters. The user reads the reason as the module wrote
it.

The host does not trust the bytes. A candidate is at most the declared longest
instruction and 15 bytes, a multiple of the alignment, and differs from the other
candidates. Then the decoder of the plugin reads each one at the address. It must
give one `ok` instruction of the same length, or the host refuses the text with
`the decoder does not read <bytes> back`. Such a refusal stops nothing. A fault
of the decoder during this read is a fault of the decoder, which stops the plugin
for the document. A trap of the assembler, a limit of fuel, time or memory, a
reply of another form and a candidate that breaks the rules above stop the
assembler of the plugin for the document with the reason. The decoder then keeps
working, and loading the plugin again starts the assembler again.

The candidates then go through the patch review of the built-in assemblers. The
field starts with the text of the row without its comment, which begins at the
first ` ;`, and the stored bytes come first while the text is unchanged. A longer
instruction also takes bytes of the next one after the question of #1324, which a
profile can turn off, and one that passes the end of the file is refused. The
span follows the [rule of address maps](#address-map), so a map with banks or
mirrors cannot take an instruction across a boundary. NOP padding and the NOP
command use the `nop` of the assembler, which the host assembles at address 0, so
the bytes of a plugin's `nop` must not depend on the address. There are no
symbols or labels, and the instruction search does not use a plugin's assembler.
A recording keeps the bytes of the instruction, so a replay does not assemble its
text again. It keeps the choice of NOP padding and not the padding bytes: as for
a built-in architecture, the replay makes them again, here with the `nop` of the
loaded assembler, and is refused when there is none.

The call has the budget of a decoder call, 20 million fuel
(`MAX_DECODE_FUEL`), in a fresh instance and with no host calls. The first
module with this point is [`plugins/avr`](../../plugins/avr/README.md).

### Address map

```text
input=document
format=0:424E4B31
contributes=address-map@2
address-space=cpu:BNK1 CPU:16
```

`address-space=<id>:<name>:<address bits>` declares the one address space of a
plugin. The id and name follow the rules of `decoder=`, and an address has 8 to
64 bits. The line follows the `decoder=`, `cpu=` and `machine=` lines, needs
`contributes=address-map@2` before it, and `contributes=address-map@2` needs
it. Two optional lines may follow it, in this order, such as `code=2a03` and
`label=NES` of the NES plugin. `code=<decoder id>` names a `decoder=` line of
the same manifest: Code uses that decoder while the map applies and the user
chose no architecture. `label=<text>` has 1 to 3 printable ASCII characters,
which the title shows in Hex as the format name while the map applies, in the
place where HIEW shows `PE`.

`code=hiewbie.<decoder>` names a decoder of the editor in the same place, and
`code=hiewbie.arm:<version>` or `code=hiewbie.thumb:<version>` its version of ARM, such
as `code=hiewbie.arm:armv4t` of the `gba` plugin. The names are those of `--arch` and
`--arm-revision`. The version holds for ARM and for Thumb code while the map applies, and
a user who chooses another one in Ctrl+A or with `--arm-revision` overrides it. A plugin for a
file format then needs no second decoder of an instruction set that the editor knows, and
its rows have all that the rows of the editor have. **This form is proposed for
[#1523](https://github.com/stokaro/hiewbie/issues/1523), and the owner has not decided yet.**
The alternative was to let a contributed decoder read the document, which keeps two decoders
with the same bugs to fix. The version of the point stays 2, because a map without the form
means what it did.

The map reads the document, so the manifest needs
`input=document`. The space is `<plugin>.<id>` in `analysis.set-address-map`;
the plugin's `format=` lines are its signatures for the automatic choice below.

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
N <file offset> <length> <name>                     a named part of the file without an address
C <profile>|-                                       the processor that the file names; - for one of another decoder
```

Numbers are decimal and `<end>` is the last address of a range. The access is
`-` or `r`, `w` and `x` in this order; it is checked and kept but does not
restrict anything yet. A slot or bank name has 1 to 40 printable ASCII
characters and does not start or end with a space; the bank name is the rest of
the line, and so is the name of an `N` record, which has the same limits. A
vector name has 1 to 16 printable ASCII characters without a space.

The host checks the whole map. Ranges are sorted and do not overlap; ranges,
mirrors and vectors fit the address bits; file ranges and banks lie inside
the document. A mirror lies outside every range and other mirror and refers
to addresses inside one range. Each slot has a `B` record for each bank, each
range of a slot lies inside one of its banks, all ranges of a slot show the
same bank, and that bank is the one the user selected, if any. At most one
vector is the entry. Named parts lie inside the document and do not overlap;
their records may come in any order.
Limits: 256 ranges and mirrors together, 16 slots, 1,024 banks, 64 vectors, 64
named parts and a 256 KiB reply. A call runs in a fresh instance with
50 million fuel (`MAX_MAP_FUEL`), and can call only the host functions that
read the document and the context. A plugin answers with an empty reply for a file
that it cannot map, which is no fault. The file then has no addresses, a Goto to one
gives the reason (`the map of banked-map has no range for this file`), and another
plugin that recognizes the file gets its turn. The host calls the plugin again after the
next edit. A trap, a limit or an invalid reply stops the map for the document instead.

The `C` record (#989) needs a `code=` line and comes at most once. With a decoder of the editor
only `C -` is possible, because a profile belongs to a `cpu=` line. The header of a
firmware image can name the chip, and `hiewbie_profile` does not see such a header.
`<profile>` is the id of a `cpu=` line of the `code=` decoder: Code uses it while it
uses this decoder and the user chose no processor, and Ctrl+A shows it as `auto`.
With `-` the file has code for a processor that the decoder does not know. The map
then gives the addresses and no decoder. Without the record, Code uses the decoder
without a profile, as before. The version of the point stays 2, because a map without
the record means what it did; an older host refuses a map with it. A decoder for each
chip was the alternative. Then the Ctrl+A list would have four names for one
instruction set, and an ELF file could choose only one of them.

Goto with a leading dot, Entry, the vectors and the branch targets of Code,
including the `T` records of a contributed decoder, go through the map. Hex
and Code show the mapped addresses; bytes outside the map keep their file
offsets in Hex and are data rows in Code with the reason: the name of the `N`
record that has the byte, such as `iNES header`, or `Switchable bank 0 is not
selected`. An unmapped address stays unavailable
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
LE and the others), without a raw base, a DOS `.COM` choice or forced
raw addressing, and whose first bytes match one of the plugin's `format=`
signatures. An explicit `<plugin>.<id>` wins over all of these until the user
chooses `auto` or `none`. `none` turns maps off.

A map that `auto` chose stays while the document is open: an edit of the bytes of
its signature does not turn the file into another one, and the format view of the
same plugin stays with it. After an empty reply for the edited file it has no map until
an edit or an undo gives the plugin a file that it can map. A bank that the user had
selected is then not selected any more. Without the bytes of a signature such a file is
only bytes, so a Goto with a leading dot goes to a file offset. Another choice and another
choice back to `auto` read the signatures again.

Over an extension's map, every assembler, the built-in ones too, the NOP command
and the replay of a patch refuse a span unless each of its bytes has the address
that follows from the address of the first.

The core has `address_map::AddressMaps`, a trait that the frontends implement
over the plugin runtime, and checks every map with `check_map`; it does not
depend on Wasmi. It caches the map by space, document revision and bank
selection.

### Format view

```text
input=document
format=0:48444631
contributes=format-view@2
capability=edit
```

The screens read the document, so the manifest needs `input=document`.
`capability=edit` is optional and allows proposed bytes; with
`input=document` it is accepted only for a view of this record, which proposes
same-length edits. `capability=resize` is refused with this point. A module
with a format view can have `argument=` lines for its `hiewbie_analyze`
command; F8 does not ask for them. A format-view module never opens on F8
through the older `format=` path of ADR 0008; its `format=` lines are the
signatures of its view.

The view applies by the rules of an address map. With `auto`, the default,
F8 opens the plugin's screens only for a file that no built-in format claims,
without a raw base, a DOS `.COM` choice or forced raw addressing, and whose
first bytes match one of the plugin's `format=` signatures. The view of a plugin
whose [automatically chosen map](#address-map) stays through an edit of those
bytes stays with it. The command
`analysis.set-format-view` takes `auto`, `none` or a plugin id; a named view
opens for any file, an executable included, until the user chooses `auto` or
`none`. A named plugin that is not loaded makes F8 say so and open the built-in
view. Without a plugin view F8 does what it does in HIEW 8.63.

The plugin describes the whole screen in words of HIEW, and the host draws it.
The plugin names one of four window forms and the role of each line and
part; the host owns the frames, shadows, colors, cut marks and the key bar
([EXT-01](../ux-deviations.md#ext-01), [NES-02](../ux-deviations.md#nes-02)):

| Form | HIEW window | Columns that the frame takes |
| --- | --- | --- |
| `dialog` | The gray window of the PE header | 6 |
| `fields` | The magenta list of the header field editor | 8 |
| `table` | The cyan table with column names in the upper border and a summary in the lower one | 8 |
| `list` | The cyan list of values to choose from | 8 |

The export is `hiewbie_screen(length: i64) -> i32`, which F8 calls first. Each
key then goes to `hiewbie_event(value, key)`. Both return the length of a
reply, read with `hiewbie_output`, and every reply describes the whole screen
again. `hiewbie.context(7)` and `hiewbie.context(8)` give the columns and rows
of the terminal or panel, and `hiewbie.context(16 + slot)` the bank that the
user selected in the plugin's own address map. The instance stays while the
document is open, also after the screen closes, so that F8 can return to the
same place. Each call has 50 million fuel (`MAX_SCREEN_FUEL`) and may use the
host functions that the module imports, as an event of an interactive view
does. The reply has one record per line:

```text
W <form> <columns> <rows>[ <title>]             a window over the ones before it
B <text>                                        the text in the lower border of a table
T <role>[ <text>]                               the next line of the window
R <item> <role>[ <text>]                        the next line, which shows a list item
S <start> <end> <role>                          the role of a part of the line before
C <start> <end> <rrggbb>|- <rrggbb>|-           text and background colors of a part
K <slot> <label>|<description>                  a function key, F2 to F12
U <slot> <label>|<reason>                       a function key that does nothing now
M <message>                                     a line over the status row
X <message>                                     a red window that the next key closes
I <id> <kind> <columns> <title>|<label>|<value> a prompt: text, file or store
E <offset> <hexadecimal bytes>                  bytes to write, after a review
Q <text>                                        what the review says about them
A close                                         what the editor does
A header
A offset <offset> <mode>
A address <address> <mode>
A mark <offset> <length>
A bank <slot> <bank>
N <notice>                                      what the editor says after the action
```

Roles are `plain`, `heading` and `selected`; modes are `keep`, `hex` and
`code`. `C` is for the colors of the image itself, such as a palette. Every
character of a text takes one cell: printable ASCII, Latin-1, Greek, Cyrillic,
arrows, and the box, block and shade characters. Limits: 8 windows, 256
lines of 256 characters in each, 8,192 styled parts, 240 characters for a
message or a description, 8 for the label of a key, 2 `Q` lines, one prompt
and one action, and 256 KiB for the reply.

| Key | `hiewbie_event(value, key)` |
| --- | --- |
| Show the screen again | `(0, 0)` |
| A printable ASCII character, Tab, Enter, Esc | `(0, code)`: 32 to 126, 9, 13, 27 |
| F2 to F12 | `(0, 256 + n)` |
| Up, Down, Left, Right, PgUp, PgDn, Home, End | `(0, 4097)` to `(0, 4104)` |
| A click or a double click on the line of an `R` record | `(item, 4105)` or `(item, 4106)` |
| The answer of a prompt, read with `hiewbie_input` | `(prompt id, 4107)` |
| The file of a store prompt was written | `(prompt id, 4108)` |

The host asks for the screen again after a review was discarded, after bytes
were applied without an action, after `A bank` and after a new size of the
terminal. F1 stays with the host and lists the keys of the screen with their
descriptions. A function key that the screen does not declare does nothing,
and one with `U` shows its reason. Keys typed while a call runs reach the
screen in order. A call that takes longer than a moment shows the progress
window, and Esc then stops it.

A `text` prompt returns the line that the user entered. A `file` prompt
returns the bytes of the file with that name, up to 1 MiB. A `store` prompt
writes the bytes that the module passed to `hiewbie.emit` in the same call, up
to 16 MiB, to a new file; it needs an `output=` line. The user always enters
the name: the plugin may suggest one without a directory and never learns the
path.

`E` needs `capability=edit`. A reply has at most 16 ranges of 1 to 256 bytes,
in order, not overlapping, inside the document and within 64 KiB. The host
makes a proposal of them, which goes through the existing review: the window
shows the `Q` lines and the old and new bytes, Enter or F5 applies it once, Esc
or F8 discards it, and the consent rules of `capability=edit` decide later
proposals. The screen under the review is the one in the same reply. An
applied proposal is one undo step. It may join an edit transaction that is
already open, as a built-in header field does; it is refused in Text mode, on
a read-only document and during a search, fill or block transfer. An action in
the same reply runs after the bytes were applied, and only then. `A mark` and
`A bank` cannot come with `E` records: the applied bytes are an open edit, and
both need it saved or undone first. The review always shows the first old and
new bytes, with `...` and the number of the others when a run does not fit.
Keys typed before the review was on the screen do not answer it.

`A close` closes the screen, `A offset` and `A address` go to a byte or to an
address of the plugin's map, `A mark` selects a block in Hex, `A bank` shows a
bank of the plugin's map and stays, and `A header` opens the header page that
the editor has for the file. The action moves the view only. `A address` and
`A bank` are refused while the map of another plugin applies to the file.

Esc goes to the plugin, which may close one of its windows. The host closes the
view when the reply to Esc has the windows of the screen before it and no
prompt, action or red window, and after 16 presses in a row whatever the reply
has. A plugin cannot keep the user in its view.

A trap, a timeout or an invalid reply stops the view and changes no byte. A red
window shows the reason, and the next key closes it and the view. F8 then
starts the view again in a new instance.

`--run-extension` alone runs the module's `hiewbie_analyze` command;
`--contribution format-view` prints a screen and presses keys on it without a
terminal ([Headless use](#headless-use)).

Built-in formats still win for the files they claim. NES is no longer a
built-in format, and the
[`nes-cartridge`](../../plugins/nes-cartridge/README.md) plugin owns F8 for
cartridges.

#### Why the plugin describes whole screens

The cartridge workflow of [the NES document](../nes-cartridges.md) sets the
requirements: the F8 header is a gray window of HIEW's PE form (NES-02), the
bank and asset lists are tables, tiles and maps need a cursor of their own and
colors, assets load a profile and store decoded data, and most screens have
more function keys than F3 and F8. Two ways were considered:

- The plugin returns pages of rows with typed fields, and the host asks for the
  new value. Windows, prompts, keys and cells would be additions to it, so the
  host would own the cursor of some screens and the plugin that of others, with
  two sets of rules for the same keys.
- The plugin describes every screen and owns the cursor. The host keeps the
  frames, colors, prompts, files, reviews and jumps. This is the decision.

A plugin with only a field list needs more code this way:
[`header-fields`](../../examples/plugins/header-fields/README.md) moves its own
cursor and checks the values that the user enters. In return the host has no
typed fields, and a plugin can follow any HIEW window that has one of the four
forms.

### Pixels

```text
input=document
format=0:50585431
contributes=pixels@1
view=grid:tiles:PXT1 tiles:pixels
subscribe=grid:revision
capability=edit
```

`pixels` is a new kind of resident view (ADR 0013). The view reads the
document, so the manifest needs `input=document` and at least one `view=` line
of the kind `pixels`, whose id has 1 to 15 lowercase letters, digits or
hyphens. `capability=edit` is optional and allows proposals;
`capability=resize` is refused, because a pixels view proposes same-length
edits. A pixels module never opens on F8 through the `format=` path of
ADR 0008; its `format=` lines are the signatures of its view.

The view opens by the rules of an address map. With `auto`, the default, the
command that opens it works only for a file that no built-in format claims,
without a raw base, a DOS `.COM` choice or forced raw addressing, and whose
first bytes match one of the plugin's `format=` signatures; otherwise it says
that the view does not apply. The command `analysis.set-pixel-view` takes
`auto`, `none` or `<plugin>.<view>`; a named view opens for any file, and
`none` keeps pixel views closed. Without a plugin view the editor does what it
does in HIEW 8.63.

The view calls `hiewbie_analyze` for the first grid and `hiewbie_update` for
each event it subscribes to, as other resident views do. Each call has
50 million fuel (`MAX_SCREEN_FUEL`). Every reply is the whole grid:

```text
Q <index> <rrggbb>                         palette entry 0 to F, declared once
Y <row> <cells>                            one row of cells, one hex digit per cell
Z <x> <y> <width> <height> <offset> <length>   the bytes behind a rectangle of cells
E <offset> <hexadecimal bytes>             bytes to write, only in the reply to a key
M <message>                                at most one
```

Rows come in order from 0, have 1 to 256 cells each and the same width; the
grid is at most 256 by 256 cells. Every cell names a declared palette entry.
A reply has at most 4096 rectangles; a rectangle has at least one cell, lies
inside the grid, shares no cell with another and names at least one byte
inside the document. Other records are refused, and the whole reply has at
most 256 KiB.

The terminal draws two cells per character with an upper half block, the upper
cell in the foreground and the lower in the background, in 24-bit color; a
terminal without it shows the nearest color it has. The cell under the cursor
is drawn in black or white, whichever stands out from its color. Below the grid
the view names the cell, its palette index and the first byte of its
rectangle, then the module's message. The browser draws a canvas scaled to its
panel. The arrows move the cell cursor, PgUp and PgDn by a page, Home and End
to the ends of the row; a click selects a cell, the wheel moves two rows.
Enter or a double click goes to the first byte of the cell's rectangle and
gives the keys to the editor. A printable key goes to `hiewbie_update` with
the action event, the cell's row as the view row and its column as the view
column.

With `capability=edit` the reply to a key may have `E` records, with the
limits of a format view: at most 16 ranges of 1 to 256 bytes, in order, not
overlapping, inside the document and within 64 KiB. The same reply has the
grid as it would be after the change, and the view shows it during the review.
The review is the one of a format view: Enter applies the proposal once, the
consent rules of `capability=edit` decide later proposals, and Esc discards it
and shows the grid from before. An applied proposal is one undo step; it is
refused in Text mode, on a read-only document and during a search, fill or
block transfer. A reply whose bytes are already there changes nothing and
shows its message. Other resident views still cannot propose edits.

A trap, a timeout or an invalid reply stops the view and changes no byte. The
view shows the reason, and the command does not open it again for the
document: `<plugin>.<view> stopped for this document: <reason>`.

`--run-extension` alone calls `hiewbie_analyze` without the view's invocation,
so a module can list what it would draw as rows; `--contribution pixels`
prints the grid itself ([Headless use](#headless-use)).

### Embedded documents

In the [CUDA host fixture](../../tests/fixtures/gpu/cuda-host.elf), following
the range `CF0+45A` leaves F8 on the 6,384-byte host ELF. An address map can
change the addresses shown for those bytes, but cannot supply the 5,392 bytes
of the embedded ELF. Emitting them for export requires saving a copy and
opening another file. None of these operations preserves a return to the
selected image in the extension's list.

Use the [member row commands](0008-wasm-plugin-runtime.md#row-commands)
for that case. They add no Wasm imports. The user accepts a row with
a checked range in the current revision. The host takes a detached snapshot
of that range, including staged bytes, or copies the logical bytes emitted
with that row. A plugin supplies no path, program or name of a second
plugin. The caller chooses the viewer. F8 and the loaded HXE analyzers
see a fresh document, with its own address map, names and decoder selection.

Direct slices map byte `n` back to `source.offset + n` for `n < source.len`.
For a decoded stream the source span is provenance only. Neither logical
offsets nor device addresses imply positions in the host file. Each stored
range and opened image is limited to 1 MiB. A chain retains at most 2 MiB
of child bytes across at most three levels. A guest run can be canceled
while preparing an image. Reject stale, empty or excessive requests before
switching editors. Returning from the child restores the suspended editor
and list after the child's own jump history is exhausted. No member has a
write-through operation.

### Headless use

`--run-extension` gains `--contribution POINT[:ID]`, which runs one point of
the module in place of its analysis command:

```text
hiewbie --run-extension chip8-decoder.hxe --contribution decoder:chip8 --offset 0 --address 200 --count 16 --json game.ch8
hiewbie --run-extension avr.hxe --contribution assembler:avr --offset 4 --assemble "ldi r16,0x2b" firmware.bin
hiewbie --run-extension banked-map.hxe --contribution address-map --bank 0:1 --address 8000 --json game.bnk
hiewbie --run-extension header-fields.hxe --contribution format-view --extension-key Down --extension-key F3 --json file.hdf
hiewbie --run-extension tile-pixels.hxe --contribution pixels:grid --json tiles.pxt
```

The module goes through the same calls, host checks and limits as in the
editor: `check_batch` and the decoder budget for each batch, the map checks
and its budget, `PendingRun` and the screen budget for a screen, a key and a
grid. The id may be left out when the module declares one
decoder, one address space or one pixel view. The id of `assembler` is that of
a `decoder=` line. The command line names the
module, so its point applies to any file, as a choice by name does in the
editor, and `format=` lines are not checked. An explicit decoder still
checks its [`elf-code=` constraints](#explicit-elf-code-profiles). The
[command guide](../commands.md#contribution-points-on-the-command-line)
has the options of each point.

- `decoder` decodes up to `--count` instructions, 16 by default and at most
  1024, from the position of `--offset`, `--entry` or `--end`. The first
  address is the one Code shows there: through the module's map, which applies
  as while the module is loaded, the virtual address of an executable, or the
  raw base of `--base`. `--address` alone goes to an address as Goto `.ADDR`
  does; with a position it names the address of that position. The batches
  are the windows that Code asks for, and an instruction that may continue
  past a window that was not cut there is decoded again in the next one. Here
  `--arch PLUGIN.DECODER` and `--cpu PLUGIN.DECODER.PROFILE` are accepted;
  without `--contribution decoder` they are still refused, with a message that
  names this command and Ctrl+A. With `--references` the command lists the
  places that refer to the address, as the reference list of the editor does.
  The rows of an ELF or COFF object file have the targets of its relocations, and
  `--references` takes a position there, because the file has no addresses yet.
  `--extension-argument` gives the file of a `config=` line, and record 0 is at
  the first row. JSON then has `configuration` with the name and the bytes of a
  record.
- `assembler` assembles the text of `--assemble` as Enter in the editor's field
  does, at the position of `--offset`, `--entry` or `--end` or at `--address`,
  but not both. It is not in Edit, so a plain destination is the address of view
  mode, not a file offset. It prints each encoding in hexadecimal and writes
  nothing. It
  does not check whether the bytes fit there, as the review of the editor does.
  `--arch`, `--cpu`, `--endian`, `--raw` and `--base` apply as for `decoder`.
- `address-map` selects the module's space by name, applies `--bank SLOT:BANK`
  as Enter on a bank does, and prints the ranges, mirrors, slots, banks and
  vectors, and the processor of a `C` record, which is `cpu` in JSON.
  `--address` gives the file offset of an address and a position option the
  address of a file offset, or the reason that there is none; a lookup without
  a result is not an error.
- `format-view` prints the first screen for a terminal of 80 by 25 cells, or
  the screen after the keys of `--extension-key KEY`, at most 256 of them. A
  key has the name that the keyboard has, or is one character; `=TEXT` answers
  a prompt, and for a file prompt TEXT is the path of the file. The keys follow
  the rules of the editor: a key that the screen does not declare, an answer
  without a prompt or a key after the screen closed ends the command with an
  error. `A bank` applies as in the editor. A proposal is printed and not
  applied, and `--extension-copy` writes it to a new file only after a saved
  **Always** decision.
- `pixels` prints the grid of a `view=` line of the kind `pixels`, with the
  view's invocation and a view of 80 columns by 20 rows, the default of a headless
  report.

`--bank SLOT:BANK` also works without `--contribution`: the analysis command
of the module then reads the selected banks with `hiewbie.context(16 + slot)`.

`--json` keeps `schema_version` 1 for existing invocations and uses 3 for a
contribution, with `extension`, `contribution` (point, version, name and
title) and then `instructions`, the `candidates` of an assembler,
`address_map`, the screen or `pixels`. A
screen is `keys`, `windows`, `function_keys`, `message`, `alert`, `prompt`,
`action`, `notice`, `review` and `proposed_edit`. Offsets, lengths and
addresses are decimal text.

Status 0 means the result was printed. Any error ends with status 1, as for
every other command: an invalid option, a module without the point, a trap, a
module out of fuel or time, a reply that the host refuses and a copy that
cannot be written. Standard error has one line with the point and the reason,
standard output stays empty and no byte changes. A separate status for module
failures was considered and not added, because scripts already treat 1 as
the failure of a headless command.

Decided in step 6, compared with the record above:

- The decoder table named `--disassemble` for headless use. `--disassemble`
  loads no module, so it still refuses an extension's architecture, and
  `--contribution decoder` decodes instead.
- The JSON of each point has more than its main key: `profile`,
  `address_bits` and `end` for a decoder and `address_bits` for a map.

### Reference search

F6 and the reference list decode with the module (#1205). A step reads up to
256 of the longest instructions, decodes them in the batches of Code with the
same checks, context bytes and byte order, and compares every target with the
address. `jump`, `branch` and `call` are branches; `read`, `write` and
`vector` are memory references. Instructions start at the scope and at mapped
bounds, then at the declared alignment. A scan does not use the cache of Code,
which holds one screen, and does not fill it. If the module fails, it stops for
the document as after a failure in Code, and the list keeps its hits.

An address map gives the scan its runs of addresses, for the built-in
architectures too (#1207). A target in a mirror counts when it shows the byte
that the user searches for.

### Limits and failures

Each call runs under the existing fuel, time and memory limits of ADR 0008.
Decoder calls get a smaller budget, 20 million fuel per batch
(`MAX_DECODE_FUEL`), because Code calls them while the user scrolls. Each batch
runs in a fresh instance and cannot call the host. A call of an assembler has the
same limits.
A map call gets 50 million fuel (`MAX_MAP_FUEL`) and may only read the
document and the context. Each call of a format view and of a pixels view gets
50 million fuel (`MAX_SCREEN_FUEL`).
The fuel limits the work of these calls. Their time limit is the 10 seconds of
every call (`MAX_RUN_TIME`), because a decoder or map that runs out of time
stops for the whole document. A shorter limit measures the computer and not the
plugin: when other programs use the processor, a call that needs a few
milliseconds of it can take seconds (#1293).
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

1. This record, manifest parsing and `contributes=` validation. Done in #874
   with version 1 of each point. #964 added `decoder@2`.
2. The decoder point, the core trait and an example plugin that decodes CHIP-8.
   Done in #874 with [`chip8-decoder`](../../examples/plugins/chip8-decoder/README.md).
3. The address map and an example with two switchable banks and a mirror.
   Done in #874 with [`banked-map`](../../examples/plugins/banked-map/README.md).
4. The format view and an example that reads and edits a small header.
   Done in #874 with [`header-fields`](../../examples/plugins/header-fields/README.md).
5. Pixels and an example that draws 1-bit and 2-bit tiles.
   Done in #874 with [`tile-pixels`](../../examples/plugins/tile-pixels/README.md).
6. Headless contributions and the rows of `docs/extension-coverage.md`.
   Done in #874: `--contribution` runs the four example modules in the CLI
   tests and in `build/extension-check.sh`.
7. Decoders that need a file of the user. Done in #745 with
   [`microcode`](../../plugins/microcode/README.md) and
   [`opcode-table`](../../examples/plugins/opcode-table/README.md).
8. The assembler point. #836 adds it with [`avr`](../../plugins/avr/README.md).

Each step runs its example natively on macOS, Linux, Windows and FreeBSD and in
the browser, as the existing examples do.

#875 moved NES onto these points. It also changed two things outside them: a
`file` or `large-file` argument may have the default `optional`, so that the
command runs without the file, and an analysis may answer `X <reason>` instead
of a report, which ends the command with that error. #873 adds Z80.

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
