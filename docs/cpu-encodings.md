# CPU encoding catalog v3

[Issue #181](https://github.com/stokaro/hiewbie/issues/181) adds an optional
interpretation to Decode under ISA-010. Version 2 adds AMD profiles from
[issue #741](https://github.com/stokaro/hiewbie/issues/741). Version 3 adds
Arm core profiles from [#732](https://github.com/stokaro/hiewbie/issues/732)
and [#733](https://github.com/stokaro/hiewbie/issues/733). The selected CPU describes the file.
The editor never queries the host CPU or executes the inspected instructions.

## Selecting a profile

Open the decoder picker with Shift+F1 or Ctrl+A. Press C to cycle the CPU
setting for the highlighted architecture row. On Auto the code at the cursor
decides. For x86 the stops are Intel x87, Intel 90672, AMD x87, AMD 800F12,
strict and off. For ARM and Thumb they are Cortex-A9 r2p0, r3p0 and off, and
for AArch64 Cortex-A53 r0p4, Cortex-A710 r2p0, r2p1 and off. A profile for
another architecture starts the list. Another signature or core revision of
the same architecture, selected at startup or by a recording, moves on to the
last stop. The setting changes immediately, like the ARM revision setting.
Esc keeps the current architecture. Enter applies the highlighted
architecture, which starts on Auto. For example, C then 1 then Enter selects
Intel x87 with 16-bit Decode from the default settings, and 6, C, Enter
selects Cortex-A53 r0p4 with AArch64 Decode. The browser has a **CPU**
selector in **Executable inspection**. A recording carries the setting as
`analysis.set-cpu-profile` with a `profile` string or `null` to clear it.

| Selection | Interpretation |
| --- | --- |
| Off (default) | Keep the current HIEW 8.63 or portable decoding policy. No CPU claims or extra comments. |
| `intel-x87` | Apply Intel's compatibility descriptions below. No particular family, model or stepping is asserted. |
| `intel-90672` | Inspect only findings qualified for Intel family 06h, model 97h, stepping 2, signature 00090672h. Leave the reserved register forms unknown. |
| `amd-x87` | Apply AMD's opcode map below. No particular family, model or stepping is asserted. |
| `amd-SIGNATURE` | Apply `amd-x87` plus the findings qualified for one AMD processor signature, such as `amd-800f12`. Other signatures get no model-specific note. |
| `x86-strict` | Treat just the cataloged reserved forms as unknown. This is a conservative reading of the opcode map, not a validator for the rest of the ISA. |
| `cortex-a9-rNpM` | Apply the Cortex-A9 findings below to ARM and Thumb rows. |
| `cortex-a53-rNpM`, `cortex-a710-rNpM` | Apply that core's extension and erratum findings to AArch64 rows. |

An AMD signature is the CPUID Fn0000_0001_EAX value in hexadecimal, or
`amd-fFAMILY-mMODEL-sSTEPPING` with the displayed values in hexadecimal.
`amd-f17-m01-s2` and `amd-00800F12` both select `amd-800f12`, which is the
form shown and recorded. Following [24594 Rev 3.39, §E.3.2](https://docs.amd.com/api/khub/documents/BqEoC2FadIAgbrUdEzDJIg/content),
the family is BaseFamily plus ExtFamily and the model is ExtModel:BaseModel
when BaseFamily is Fh. Below Fh both extended fields are reserved, so
`amd-10582` is rejected and so is a value with bits 31:28 or 15:12 set.
Families run up to 10Eh. The selection describes the inspected code. It
is never inferred from the file's machine type or the host CPU, and an
Intel signature is not accepted in this form.
An Arm core is named by its part and MIDR revision. In `cortex-a53-r0p4` the
`r` value is MIDR Variant and the `p` value is MIDR Revision, both decimal
from 0 to 15. The catalog knows implementer 41h (Arm) with parts C09h
(Cortex-A9), D03h (Cortex-A53) and D47h (Cortex-A710). A revision that no
cited document lists is accepted and gets no finding for that revision.

An x86 profile stays dormant outside x86. A Cortex-A9 profile applies only to
ARM and Thumb rows, and the other two cores only to AArch64 rows. `--cpu`
rejects a profile for another `--arch`, and Arm core profiles cannot be
combined with `--arm-revision`, because the cataloged cores implement
ARMv7-A and later. Use the same names with `--cpu` in
interactive or headless inspection. The browser selector lists the picker
profiles and adds any other AMD signature or core revision that a command
selects. To compare profiles on generated input,
run these commands after building the CLI.

```sh
python3 -c 'from pathlib import Path; Path("x87.bin").write_bytes(bytes.fromhex("DFC3 DDC9 D930 EB00 C3 DF"))'
target/debug/hiewbie --disassemble --raw --arch x86-16 --cpu intel-x87 x87.bin
target/debug/hiewbie --disassemble --raw --arch x86-16 --cpu intel-90672 x87.bin
target/debug/hiewbie --disassemble --raw --arch x86-16 --cpu x86-strict x87.bin
python3 -c 'from pathlib import Path; Path("amd.bin").write_bytes(bytes.fromhex("DFC3 DAC1 DBF1 DBC8"))'
target/debug/hiewbie --disassemble --raw --arch x86-32 --cpu amd-x87 amd.bin
target/debug/hiewbie --disassemble --raw --arch x86-32 --cpu amd-f17-m01-s2 amd.bin
target/debug/hiewbie --disassemble --raw --arch x86-32 --cpu amd-830f10 amd.bin
python3 -c 'from pathlib import Path; Path("a64.bin").write_bytes(bytes.fromhex("3F2303D5 5F2403D5 5F2203D5"))'
target/debug/hiewbie --disassemble --raw --arch aarch64 --cpu cortex-a53-r0p4 a64.bin
target/debug/hiewbie --disassemble --raw --arch aarch64 --cpu cortex-a710-r2p0 a64.bin
python3 -c 'from pathlib import Path; Path("a32.bin").write_bytes(bytes.fromhex("9F0F9101 9F0F91E1"))'
target/debug/hiewbie --disassemble --raw --arch arm --cpu cortex-a9-r2p0 a32.bin
```

With `intel-x87`, the first row reads `ffreep st(3) ; Intel free + pop`.
With either conservative interpretation it reads `db 0xdf, 0xc3 ; reserved x87`.
The next row starts at offset 2 in every case. Only the model-specific
profile adds `; real/v86 FDP risk` to the store at offset 4.

Every AMD profile reads `DF C3` as `db 0xdf, 0xc3 ; AMD reserved x87`.
Only `amd-800f12` adds `; FCOMI/FCMOV risk` to the two FCMOV rows. The
Rome-B0 signature `830f10` is documented as unaffected and shows no note.

With `cortex-a53-r0p4`, `paciasp` and `bti c` gain `; NOP without PAuth` and
`; NOP without BTI`. With `cortex-a710-r2p0` they have no note and
`tsb csync` gains `; TSB trace risk`. With `cortex-a9-r2p0` the conditional
`ldrexeq r0, [r1]` gains `; LDREXcc monitor risk` and the unconditional
`ldrex` does not.

## Evidence and matching rules

The [matcher](../crates/hiewbie-core/src/instructions/x86/catalog.rs) uses
complete decoded bytes. All hex ranges below are inclusive. These are
independently written static interpretations. No execution on hardware,
emulator observations or processor-specific tests of the inspected code
are claimed.

The [Arm matcher](../crates/hiewbie-core/src/instructions/arm/catalog.rs)
reads the instruction word in its stored order: A32 words and Thumb halfwords
as LE, BE32 or BE8, and A64 words always little-endian.

**Map** — Intel [SDM volume 2D, 334569-080US, June 2023, Appendix A.5.2](https://cdrdv2-public.intel.com/782163/334569-sdm-vol-2d.pdf#page=174).
The unassigned register cells in tables A-10, A-16, A-18, A-20 and A-22 are
reserved. This architectural classification alone cannot determine runtime
behavior or predict a fault.

**Compatibility** — Intel [SDM volume 3B, 253669-087US, March 2025, §24.18.9](https://cdrdv2-public.intel.com/850979/253669-087-sdm-vol-3b.pdf#page=435).
The register table below uses both the map and this vendor compatibility
evidence. The [older §23.18.9](https://cdrdv2-public.intel.com/774491/253669-sdm-vol-3b.pdf#page=419)
prints `D0 C8` for one exchange range. Revision 087 specifies `DD C8`.
The matcher leaves `D0 C8` alone. For FFREE the canonical register range
comes from the DD map, which assigns `DD C0–C7` to that operation.

### Intel reserved register encodings

Every row below applies to unprefixed 16-, 32- and 64-bit x86 Decode
under `intel-x87`. Each consumes an escape and a register ModR/M byte.
The low three bits select `st(i)` and the stack top is implicit. This is
a vendor compatibility profile across decode widths. Intel does not give
a model or stepping list for these cases. No support on a specific chip
or another vendor is inferred. The mnemonics for the two special operations
are display names chosen for this decoder.

| Entry | Bytes | Meaning | Comment |
| --- | --- | --- | --- |
| X87-FREE | DF C0–C7 | `ffreep st(i)` frees the register and pops the stack | Intel free + pop |
| X87-NCE | D9 D8–DF | `fstpnce st(i)` behaves like FSTP without its stack underflow exception | no stack underflow |
| X87-COM | DC D0–D7 | `fcom st(i)` as D8 D0–D7 | Intel reserved alias |
| X87-COMP | DC D8–DF, DE D0–D7 | `fcomp st(i)` as D8 D8–DF | Intel reserved alias |
| X87-XCH | DD C8–CF, DF C8–CF | `fxch st(i)` as D9 C8–CF | Intel reserved alias |
| X87-STP | DF D0–D7, DF D8–DF | `fstp st(i)` as DD D8–DF | Intel reserved alias |

### AMD opcode map

**Map** — AMD [AMD64 Architecture Programmer's Manual Vol. 3, 24594 Rev 3.39,
October 2026, Appendix A, Table A-15 "x87 Opcodes and ModRM Extensions"](https://docs.amd.com/api/khub/documents/BqEoC2FadIAgbrUdEzDJIg/content),
printed pages 548 and 551–554. Every cell in the table above is marked
**reserved**. Section A.1.3 says reserved and invalid cells "have
implementation-specific functions", which can include #UD. The August 2002
Rev 3.02, Table A-10, shows the same cells. Vol. 5 (26569 Rev 3.16,
November 2021) lists only the canonical encodings: FFREE `DD C0+i`, FCOM
`D8 D0+i`, FXCH `D9 C8+i` and FSTP `DD D8+i`.

Under `amd-x87` and every `amd-SIGNATURE`, entry **AMD-X87** turns each of
the 72 pairs into `Unknown` with `; AMD reserved x87`, in all three decode
widths. AMD gives no mode or prefix rule for these cells, so prefixed forms
read `; unverified prefix` as they do for Intel. No Intel alias or erratum
is applied to an AMD profile, and no AMD note appears under an Intel,
strict or unspecified profile.

| Cells | Intel (`intel-x87`) | AMD (24594 Rev 3.39) | Older AMD evidence |
| --- | --- | --- | --- |
| DF C0–C7 | FFREEP | reserved (p. 554) | FFREEP in 22007J, below |
| D9 D8–DF | FSTPNCE | reserved (p. 548) | none found |
| DC D0–D7 | FCOM alias | reserved (p. 551) | none found |
| DC D8–DF | FCOMP alias | reserved (p. 551) | none found |
| DE D0–D7 | FCOMP alias | reserved (p. 553) | none found |
| DD C8–CF | FXCH alias | reserved (p. 552) | none found |
| DF C8–CF | FXCH alias | reserved (p. 554) | none found |
| DF D0–D7 | FSTP alias | reserved (p. 554) | none found |
| DF D8–DF | FSTP alias | reserved (p. 554) | none found |

The AMD Athlon Processor x86 Code Optimization Guide, 22007J, August 2001,
documents `FFREEP ST(i)` as `DF C0+i` (printed pages 154 and 295) and calls
it supported by all 32-bit x86 processors. The only copy found is a
mirror, and the current map marks the cells reserved. The catalog therefore
does not assert FFREEP for AMD. A family-specific profile would need its
own evidence.

### AMD erratum 1049

**Revision guide** — [AMD Family 17h Models 00h–0Fh, 55449 Rev 1.21, August 2023](https://docs.amd.com/api/khub/documents/abOrVU_gcO7ZsC3qDF4uNQ/content),
erratum 1049 "FCMOV Instruction May Not Execute Correctly" on printed page 47.
Table 10 marks signatures `00800F11h` (ZP-B1), `00800F12h` (ZP-B2) and
`00800F82h` (PiR-B2), and the guide says no fix is planned. An FCMOV can
yield incorrect data after an FCOMI and a non-FP instruction that modifies
RFLAGS, under internal timing conditions. The workaround is an MSR setting
that system software may apply.

Entry **AMD-1049** adds `; FCOMI/FCMOV risk` to unprefixed register FCMOV
rows, `DA C0–DF` and `DB C0–DF`, in all decode widths, for exactly those
three signatures. Static inspection cannot see the earlier instructions on
every path, the timing or the MSR, so the note states a risk. The row text,
status, length and next boundary stay unchanged. Memory forms of `DA` and
`DB`, FCOMI itself and prefixed FCMOV rows get no note.

The [Family 17h Models 30h–3Fh guide, 56323 Rev 1.03, February 2026](https://docs.amd.com/api/khub/documents/V2_PYRjhtUCkuQy_LbO5Zg/content)
does not list 1049 for Rome-B0, `00830F10h`. Its note says that errata that
do not affect the family do not appear, so `amd-830f10` is the documented
unaffected boundary. Signatures absent from both guides, such as
`00800F10h` or `00800F13h`, are unknown and receive no note.

A decoded prefix on one of these forms makes the interpretation unverified.
With a CPU profile selected the full decoded span becomes `Unknown` with
`; unverified prefix`. A preexisting rejection, truncated instruction, data
row, unsupported byte order or address failure retains its status and
recovery span. No register form supplies a branch, memory address or F6 hit.

### Intel ADL001

**Specification update** — Intel [12th Generation Core, 682436 revision 042,
processor identification, summary on page 16 and ADL001 on page 26](https://edc.intel.com/output/DownloadPdfDocument?id=11860#page=26).
The selected signature covers ADL-S and ADL-HX 8+8. The summary lists
the erratum for both product lines. The saved x87 data pointer (FDP) can
be wrong in real-address or virtual-8086 mode unless the last non-control
x87 instruction raised an unmasked exception. Static inspection cannot tell
whether that exception occurred or whether a 16-bit segment runs in protected
mode. The comment describes a conditional risk.

The `intel-90672` profile checks x86-16 rows for memory `D9 /6` (FNSTENV)
or `DD /6` (FNSAVE), including complete addressing bytes and any segment,
address-size or operand-size overrides. Register forms and REP/LOCK prefixes
are excluded. A joined `9B` in the HIEW profile denotes FSTENV or FSAVE.
Portable Decode keeps WAIT separate and annotates the following store.
Existing checked memory operands remain available. No condition is inferred
from x86-32, x86-64 or other CPU selections.

### Arm hint aliases

**Architecture** — [Arm DDI 0487 N.a](https://documentation-service.arm.com/static/6b217f8a710e1b466d902eb8).
HINT (C6.2.172, page C6-2282) says that unallocated hints behave as NOP and
that a disassembler shows the allocated instruction rather than HINT. The
pointer authentication hints need FEAT_PAuth (A2.2.4, PACIASP on page
C6-2566), and BTI (C6.2.50, page C6-1955) needs FEAT_BTI (A2.2.6). Without
the feature these encodings execute as NOP.

**Cores** — The [Cortex-A53 TRM, DDI 0500J](https://documentation-service.arm.com/static/6040c321ee937942ba301626)
says on page 1-3 that the core implements Armv8-A, which has neither
feature. The [Cortex-A710 TRM, 101800_0201_07](https://documentation-service.arm.com/static/61ba2d8176bb7f0e683c35cc)
describes Armv9.0-A on page 25, lists FEAT_Pauth2 on page 27 and reports
ID_AA64PFR1_EL1.BT as implemented on page 286.

Entry **A64-PAUTH-HINT** adds `; NOP without PAuth` to HINT #7, #8, #10,
#12, #14 and #24–#31 (XPACLRI, PACIA1716, PACIB1716, AUTIA1716, AUTIB1716
and PACIAZ through AUTIBSP), and **A64-BTI-HINT** adds `; NOP without BTI`
to #32, #34, #36 and #38, for every Cortex-A53 revision. The row text keeps
the architectural alias that the decoder prints. The note states what this
core does with it. Cortex-A710 rows get no note. The unallocated neighbors
#9 and #33 keep `hint #N`. PACM (#39), CHKFEAT (#40) and TSB on the
Cortex-A53 are not cataloged.

### Cortex-A53 erratum 843419

**Errata notice** — [Cortex-A53 SDEN ARM-EPM-048406 v21](https://documentation-service.arm.com/static/6af1b1578dd1453dd1a3c5f5),
pages 22–23. Present in r0p0 to r0p4. Some r0p4 parts are fixed, which
REVIDR[8] reports (page 16) and static inspection cannot read. A load or
store that uses an ADRP result might access an incorrect address. Sequence 1
starts with an ADRP whose address has bits 11:0 equal to FF8h or FFCh,
followed by particular loads and stores. Sequence 2 has no address condition
and depends on the next three instructions.

Entry **A53-843419** adds `; 843419 ADRP risk` to ADRP rows at those two page
offsets for `cortex-a53-r0p0` to `cortex-a53-r0p4`. The offset is that of the
row's virtual address: the mapped address in an image, the raw base
otherwise. ADR and other offsets get no note. Only the address condition of
Sequence 1 is checked. A row without a note is not shown to be safe.

### Cortex-A710 erratum 2054223

**Errata notice** — [Cortex-A710 SDEN-1775101 issue 23](https://documentation-service.arm.com/static/6a74a3f651480a56b87b993d),
§5.3.21 on page 58. Present in r0p0, r1p0 and r2p0, fixed in r2p1. With
ETE enabled and in a trace-prohibited region and TRBE enabled, a TSB might
leave four bytes of earlier trace data unwritten. Entry **A710-2054223**
adds `; TSB trace risk` to `tsb csync` for those three revisions. The
workaround, two consecutive TSB instructions, is not checked. `cortex-a710-r2p1`
is the documented unaffected boundary.

### Cortex-A9 erratum 751480

**Errata notice** — [Cortex-A9 UAN0007D (r2)](https://documentation-service.arm.com/static/608117c55e70d934bc69f136),
§2.5.14 on page 2-67, and [UAN0006D (r1)](https://documentation-service.arm.com/static/6081178f5e70d934bc69f132).
Present in all r0, r1 and r2 revisions, fixed in r3p0. A conditional LDREX
might set the exclusive monitor even when its condition fails, so a later
STREX can succeed when it should not. The [Cortex-A9 TRM](https://documentation-service.arm.com/static/5e7e23ffb471823cb9de5920)
gives part C09h in Table 4-28 on page 4-71.

Entry **A9-751480** adds `; LDREXcc monitor risk` for `cortex-a9-r0pM` to
`cortex-a9-r2pM` to an A32 LDREX with a condition other than AL, and to a
Thumb LDREX.W inside an IT block whose condition is known and is not AL.
A Thumb row without IT context, such as one decoded on its own or after an
unknown IT state, gets no note. LDREXB, LDREXH and LDREXD are not named by
the erratum and get no note. The workaround, the same condition on the
STREX, is not checked.

### ARMv6T2 hints

This is a correction to the `armv6t2` revision profile rather than a CPU
note. [DDI 0406C.d](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1107)
marks the A32 YIELD, WFE, WFI and SEV encodings as executing as NOP in
ARMv6T2 (pages A8-607 and A8-1105 to A8-1109), and DBG as executing as NOP
in ARMv6K and ARMv6T2 (page A8-378). The profile showed NOP for the Thumb
forms only. It now shows `nop` for the A32 forms as well and keeps the
condition, as in `nopeq`.

## Presentation and verification

The shared [CPU note](../crates/hiewbie-core/src/instructions/cpu.rs)
has an entry ID and plain comment. It is separate from the instruction
text used to seed assembly. Native Decode keeps the existing address, byte
and mnemonic columns. It uses compact operand spacing on qualified rows and
appends a space, semicolon and space after operands, symbols, immediate
comments and navigation indicators. If the whole note does not fit, the
native view omits it. Widening the viewport restores it. Headless output,
printed Code blocks and browser rows use the full plain text. The browser
viewport can clip a long line. No instruction acquires a target from a note.

- [Generated register and memory tests](../crates/hiewbie-core/src/instructions/tests.rs)
  cover all 72 register byte pairs, both decoder policies, three widths,
  six explicit profiles, prefixes, neighboring opcodes, truncation,
  false matches in immediates, ADL001, AMD-1049 and the next aligned
  reference. AMD-1049 tests cover every register FCMOV, adjacent FCOMI,
  FUCOMPP and memory forms, a prefix, a short final byte, the three
  affected signatures, Rome-B0 and unknown neighboring steppings.
  [Profile parsing tests](../crates/hiewbie-core/src/instructions/cpu.rs)
  cover extended family and model fields, reserved bits, round trips and
  invalid selectors. A recording keeps a signature that the picker does not
  offer.
- [Arm decoder tests](../crates/hiewbie-core/src/instructions/tests.rs)
  cover all 128 HINT selectors under Cortex-A53, Cortex-A710 and Cortex-A9 profiles, ADRP and ADR at every word
  offset from FE0h to FFCh on four pages, LDREX forms in LE and BE32, IT EQ,
  IT NE and IT AL blocks, missing IT context, a detached halfword, a truncated
  Thumb-2 instruction and a short final word. Each note leaves the rest of the
  row equal to the row without a profile. The ARMv6T2 test covers the A32 and
  Thumb hints in both byte orders.
- [Editor tests](../crates/hiewbie-core/src/analysis_tests.rs) cover stale
  searches, edits and Undo. Cortex-A9 tests use BE32 and BE8 ELF images with
  BLX interworking, an IT block, aligned F6 and `$a`/`$t`/`$d` mapping symbols.
  The [shared AArch64 checks](../tests/fixtures/aarch64_elf_mapping_conformance.rs),
  run natively and in the WASM replay, cover `$d` data and an ADRP at page
  offset FF8h in both ELF byte orders with unchanged PC-relative fields. The [CLI](../crates/hiewbie/tests/analysis_cli.rs),
  [printed selections](../crates/hiewbie/tests/block_export.rs),
  [native cells](../crates/hiewbie/src/terminal/tests.rs),
  [PTY](../scripts/pty_smoke.py), [browser session](../crates/hiewbie-web/src/session.rs)
  and [Chrome](../scripts/web_smoke.mjs) exercise the user-facing paths.
- The [HIEW 8.63 x87 observations](x86-decode-coverage.md#x87-boundaries-and-operands)
  establish default spellings and boundaries only. They are independent of
  CPU evidence. No upstream code, firmware, vendor prose or binary fixture
  is shipped with this catalog.

## Further research

Check prefixed aliases, individual Intel generations, older coprocessors,
additional Alder Lake signatures and other product updates before expanding
the table. For example, an unlisted stepping remains unqualified even when
its product line appears in a summary. Preserve independent evidence levels
for any future hardware or emulator measurements. No hardware or emulator
result is recorded for any entry.

AMD questions that remain open:

- **FFREEP on AMD.** Only the 2001 Athlon guide documents it. Qualifying it
  for a family needs an AMD-hosted source or a recorded hardware run.
- **FXSAVE and FXRSTOR error pointers.** Vol. 5 26569 Rev 3.16 says both
  skip FIP, FDP and FOP unless FSW.ES is set. Vol. 2 24593 Rev 3.46,
  §11.5.10, ties the behavior to CPUID Fn8000_0008_EBX[2] (RstrFpErrPtrs),
  which the Family 17h Model 31h and Family 19h Model A0h references report
  as set. A note needs the bit for each family, which is not established.
- **Erratum 695**, Family 15h Models 00h–0Fh (48063 Rev 3.24), affects
  FNSAVE and FSAVE after a limit fault on `00600F12h` and `00600F20h`. It
  has the same conditional shape as ADL001 and is a candidate for the next
  version.
- **Erratum 315** (Family 10h, 41322) and **erratum 166** (Family 0Fh, 25759)
  need a nearby mode switch or only cost performance. **Erratum 1386**
  depends on XSAVES runtime state. None is suitable for a static note.
- The revision guides for Family 15h Models 10h–7Fh, Family 19h and
  Family 1Ah models not listed above have not been reviewed for x87 errata.

Arm questions that remain open:

- **843419 Sequence 2 and the rest of Sequence 1.** Both depend on the next
  instructions and their registers, which a single-row note cannot check.
- **r0p4 REVIDR[8].** A fixed r0p4 part reads the same as an affected one.
- **LDREXB, LDREXH and LDREXD under 751480**, and the STREX workaround.
- **Cortex-A8 657417.** The primary notice is not public, so it is not cataloged.
- **Later hints.** PACM (FEAT_PAuth_LR), CHKFEAT (FEAT_CHK) and TSB on cores
  without FEAT_TRF need per-core feature evidence.
- **Other cores.** The Cortex-A510, A76 and A77 notices have not been
  reviewed for static candidates.

Other ISA work uses separate profile keys and evidence. See
[NES 2A03 #734](https://github.com/stokaro/hiewbie/issues/734),
[RISC-V #735](https://github.com/stokaro/hiewbie/issues/735),
[MIPS #736](https://github.com/stokaro/hiewbie/issues/736),
[PowerPC #737](https://github.com/stokaro/hiewbie/issues/737) and
[eBPF #738](https://github.com/stokaro/hiewbie/issues/738).
