# Can a listing identify the bytes in an sm_90 kernel?

**Decision for [#1660](https://github.com/stokaro/hiewbie/issues/1660).**
Keep SASS in a **decoder@2 HXE in the main Decode view**. Defer
automatic detection and a general decoder. On the measured `sm_90`
inputs, a test guest computed all 39 direct branches from the bytes.
The [CUBIN plugin](../../plugins/cubin/README.md) finds the right
code sections. Our experiment could step through those sections and follow
one local branch using a matched capture. A JSON listing alone cannot
establish that it belongs to the file in the editor. For the optional
HXE and its expanded test set, see [the follow-up](#from-the-experiment-to-the-sass-plugin).

## What is documented

The [Hopper instruction set](https://docs.nvidia.com/cuda/cuda-binary-utilities/index.html#hopper-instruction-set)
describes the register classes, mnemonic families and their purposes.
The [JSON format](https://docs.nvidia.com/cuda/cuda-binary-utilities/index.html#json-format)
describes instruction order, 16-byte slots, operand and predicate text,
control-flow attributes and placeholders. An empty opcode still consumes
a slot and represents a gap. It supplies no instruction to display.

These references leave the bit fields for operands, predicate selectors,
branch displacement and reserved or invalid encodings unspecified. The
[PTX ISA](https://docs.nvidia.com/cuda/parallel-thread-execution/) describes
the compiler input. A PTX label or operation does not determine an offset
in the optimized CUBIN. A few matching hex words cannot establish a
decoder for other inputs.

## Reproduction and scope

The [original MIT source](../../tests/fixtures/gpu/sass.ptx) has two
entries. `paths` uses a predicate, stores and a loop with volatile loads.
`tile` issues a warp matrix multiply and stores its result. No kernel was
run. The relocatable files contain only compiler output from this source.
We used Linux AArch64, CUDA 13.1 Update 1, `ptxas` and `nvdisasm`
V13.1.115, build `cuda_13.1.r13.1/compiler.37061995_0`. The emitted
JSON reports **schema 13.1.0**. The following commands reproduce the
comparison in a scratch directory with a copy of `sass.ptx`. Set `repo`
to the checkout.

```sh
for sm in 90 90a 80
do
  sed "s/sm_90/sm_$sm/" sass.ptx > "trial$sm.ptx"
  ptxas -arch="sm_$sm" -c "trial$sm.ptx" -o "trial$sm.cubin"
  cmp "trial$sm.cubin" "$repo/tests/fixtures/gpu/sass-sm$sm.cubin"
  readelf -hWSs "trial$sm.cubin"
  nvdisasm -json "trial$sm.cubin" > "trial$sm.json"
  nvdisasm -hex "trial$sm.cubin" > "trial$sm.hex"
done
hiewbie --json --run-extension "$repo/plugins/cubin/cubin.hxe" trial90.cubin
python3 "$repo/scripts/check_sm90_evidence.py" --reference trial90.json trial90.hex
```

Ordinary CI runs `python3 scripts/check_sm90_evidence.py` with Python's
standard library and the checked-in objects. It checks the captured
positions, section and image identity, profile collision and negative
cases. The optional replay also requires the exact original JSON bytes,
checks the selected instructions and compares **all 72 slots** to the
two little-endian 64-bit words per row of the separate hex listing.
Reformatting the JSON invalidates this exact-capture test.

### Why automatic profile selection fails

All three objects are ELF64 little-endian `ET_REL` with `EM_CUDA` 190,
OS ABI 41h and ABI version 8. The following values came from the generated
files, readelf and the CUBIN HXE. Offsets and flags are hexadecimal.

| Target | ELF flags | JSON SM | `.text.tile` | `.text.paths` |
| --- | --- | --- | ---: | ---: |
| sm_80 | 06005004 | 8.0 | A00 | B80 |
| sm_90 | 06005A04 | 9.0 | 880 | A00 |
| sm_90a | 06005A04 | 9.0 | 880 | A00 |

The `sm_90` and `sm_90a` objects have identical ELF headers **and
identical code in both sections**. They differ elsewhere. The 28-byte
`.nv.compat` record at 704h starts with `02 09 00 00` and `02 09 01 00`,
respectively. Both JSON captures have the same SM number. The tool
options in their optional notes happen to record different targets.
These observations do not generalize to other ABI revisions.

[ADR 0015](../adr/0015-extension-contribution-points.md) permits a
16-byte instruction and alignment with `decoder@2`. Version 1 stops at
15 bytes. For both Hopper objects the
[profile inputs](../../crates/hiewbie-core/src/formats/machine.rs) are
ELF, machine 190, subtype 0, flags 06005A04h and layout 1. The callback
has neither `.nv.compat` nor the section table. The decode window cannot
identify the containing object. An automatic claim must decline with
`-2` when the inputs are ambiguous. A raw window requires an explicit
target choice. Even an explicit choice cannot override conflicting or
missing evidence for a captured listing. A document HXE can inspect the
section evidence separately, as the CUBIN plugin does.

## Mapping the sm_90 sample

The metadata object reports producer, schema, SM, layout ID, ABI and
notes. Each function has a name, start, byte length, attributes and an
ordered instruction array. Rows have an opcode and may have operands,
a predicate and attributes. A direct branch in this sample has
`control-flow` set to the string `"True"`. Its numeric destination is in
the operand text. The JSON gives no per-row bytes, physical offsets,
ELF section indices, typed branch destination or input digest.

Both starts are **zero**. We first matched each name to its unique ELF
function symbol, section index, checked length and file-backed code span.
Symbol 16 identifies section 13 (`tile`, 880h + 180h). Symbol 17 identifies
section 14 (`paths`, A00h + 300h). Only for this zero-based layout, slot
`n` in a function begins at `section file offset + 16 * n`. The section,
symbol and complete image must match before this calculation is useful.
Slot numbers below are decimal.

| Function | Slot | Local PC | File offset | Observation |
| --- | ---: | ---: | ---: | --- |
| tile | 6 | 60h | 8E0h | `HMMA.16816.F32` |
| paths | 10 | A0h | AA0h | `@!P0 STG.E` |
| paths | 15 | F0h | AF0h | `LDG.E.STRONG.SYS` |
| paths | 23 | 170h | B70h | `@P1 BRA 0xf0` |
| paths | 24 | 180h | B80h | `ISETP.GT.AND` |

At B70h the code bytes are `47 19 DC 00 FC FF FF FF FF FF 83 03 00 EA 0F 00`.
Stepping one slot reaches B80h. Following the taken branch reaches AF0h,
where the hex listing places the destination label. Treating F0h as a
file offset would land outside the kernel. A branch to a gap, external
symbol, register, misaligned address or another section stays unresolved.

### Testing the ordinary Decode view

We also replayed this exact capture in the native Linux AArch64 editor
in a Classic 80×25 terminal. The test driver verified the image and both
sections with the check above before starting the editor. A temporary
`decoder@2` HXE keyed each captured row by file offset and all 16 bytes.
It returned a mnemonic, operand spans and a typed branch target for the
editor's own Code listing. The HXE had no machine registration, no
result window and no vendor runtime. This was an experiment with a
matched capture. It did not infer instructions from unseen encodings.

| Action | Observed in the terminal |
| --- | --- |
| Select `paths` in the CUBIN index and press Enter | Hex at A00h |
| Choose the replay HXE with Ctrl+A | Decode at A00h, with the kernel label and `LDC` |
| F5 to B70h | `@P1 BRA` with a numbered upward jump to AF0h |
| Down, then Up | B80h, then B70h |
| 1, then Backspace | AF0h, then B70h |

The headless `--contribution decoder` call at B70h also returned that
branch and the next instruction. The terminal run verified unchanged
file bytes on exit. The temporary capture and replay HXE are not release
artifacts. A repeat with different input must verify the whole image
before enabling the decoder. Per-row byte equality cannot distinguish
the two Hopper samples.

### Decoding bytes in an HXE test guest

A [second experiment](https://github.com/stokaro/hiewbie/pull/1756)
used a small `decoder@2` guest. We varied the source of our own kernels
and compared compiler output with `nvdisasm` 13.1.115 offline. The guest
derived operands and targets from each little-endian slot in the ordinary
Decode view. Its input had no listing, symbol table or address lookup
table. This test guest stayed outside the distribution catalog and had
no machine claim. Selecting it manually did not validate the current GPU.
The offline comparator checked the identity of both complete objects.

| Program | Slots | Matched text | Unknown | Matched direct branches |
| --- | ---: | ---: | ---: | ---: |
| `tile` and `paths` | 72 | 66 | 6 | 6 of 6 |
| Seven additional loops | 728 | 690 | 38 | 33 of 33 |

All 756 rendered instructions matched the independent reference after
normalizing spacing. This includes padding, repeated instructions and
one tensor operation. These counts apply only to this sample. Unknown
forms include predicate logic, uniform adds and some control fields on
integer additions. An unknown slot
retains its 16 bytes without a target. A short tail is truncated.

For the direct branches in these objects, multiply byte 2 by four and add
256 times the signed little-endian value at bytes 4–7. This gives the displacement
from the following slot. The observed forms also require alignment and
matching extension bits. For B70h this is `0xDC × 4 − 4 × 256 = −0x90`,
so the destination is `0xB80 − 0x90 = 0xAF0`. With the same section at
zero the corresponding positions are 170h and F0h. The CLI test checks
both, plus underflow, an invalid field and a partial slot. The terminal
and browser tests check selection, stepping and returning in Decode.
The packaged Chromium run checks that the popup is closed. We repeated
the editor sequence and the 800-slot comparison with the native macOS
ARM64 0.3.0 binary and the same test HXE.

This is evidence for a constrained experiment. It does not establish a
general encoding specification, resolution of relocations or safety on
unknown variants. Keep unknown fields visible as bytes. The plugin cannot
enforce section or variant identity on its own.

### Failure cases

- Replacing the 16 bytes at AB0h in `paths` with FF bytes produced an
  unrecognized operation diagnostic at B0h. Zero bytes also caused an
  illegal instruction diagnostic. Both runs failed without usable JSON.
  There is no basis to invent a row or shift subsequent rows.
- Changing section 14's `sh_size` to 2FFh while keeping the symbol at 300h
  caused a size error. Truncating the file at CFFh also fails the replay.
- The [check](../../scripts/check_sm90_evidence.py) rejects a changed
  listing digest, a changed image, a different section identity and each
  other profile. Matching only by name, length, flags or code hash would
  accept the wrong `sm_90a` capture.

## From the experiment to the SASS plugin

[Issue #1757](https://github.com/stokaro/hiewbie/issues/1757) moved the
decoder into [sass.hxe](../../plugins/sass/README.md). The host now checks
the current ELF, including `.nv.compat`, on every document revision.
The guest decodes the bytes directly. The expanded sample covers all
1,072 measured slots, with all 53 direct branches. This includes repeats
and padding. A separate raw stream exercises 1,545 combinations of operand
fields, including the interaction between a guard predicate and a carry.
The earlier counts above describe the original experiment.
The ordinary editor handles Ctrl+A, stepping and the return stack.

### Original recommendation for a listing importer

The experiment called for an explicit decoder profile, verified section
bounds and invalidation on edit. The plugin now checks those conditions.
A general decoder would still need versioned encoding evidence and
invalid-instruction tests for each form. No external decoder dependency
was selected.

An offline capture needs the toolchain **at capture time**. It supports
portable inspection if the editor invalidates the capture after edits. NVIDIA tools and their
outputs remain external. No vendor code, external opcode tables,
listing files or runtime dependencies ship with this study. Any redistribution of an
external listing needs its own review. The script and sample sources are
MIT. The script reproduces facts about these samples only.

For a first import experiment, accept one explicitly selected, bounded
data package with an exact image digest, producer and schema, verified
`sm_90` profile, section indices, names, offsets, sizes, digests and
per-slot bytes from the same capture. Recheck every association against
the current document. Treat text as untrusted display data. A hash binds
the inputs together but cannot establish who produced the listing.
Keep the CUBIN index for selection. Decode, stepping and numbered jumps
belong to the editor. An HXE can accept a user-selected file with
[`config=`](../adr/0015-extension-contribution-points.md) and supply
16-byte records, but the configuration and its state are each limited
to 60 KiB. The configuration callback cannot validate the current
document. A document HXE has the checked reads for that validation. A
production import would need to bind the validated state to the exact
document revision, invalidate it on edit and ensure the profile
cannot be applied to an unrelated image. Never open a sibling path.

Require the two entries above, 72 checked slots, the B70h step and
branch, raw gaps with stable slot numbers, an ambiguous symbol, the two
other targets, a stale listing, an edit after selection, malformed text,
an oversized capture and a short final slot in terminal, browser and
headless tests before adding a listing importer. Raw bytes remain
accessible. No automatic SASS decoding is enabled.
