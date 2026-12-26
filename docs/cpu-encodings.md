# CPU encoding catalog v4

[Issue #181](https://github.com/stokaro/hiewbie/issues/181) adds an optional
interpretation to Decode under ISA-010. Version 2 adds AMD profiles from
[issue #741](https://github.com/stokaro/hiewbie/issues/741). Version 3 adds
Arm core profiles from [#732](https://github.com/stokaro/hiewbie/issues/732)
and [#733](https://github.com/stokaro/hiewbie/issues/733). Version 4 adds the
undocumented opcodes of the NES CPU from
[#734](https://github.com/stokaro/hiewbie/issues/734), which the
[NES plugin](nes-cartridges.md) decodes. The selected CPU describes the file.
The editor never queries the host CPU or executes the inspected instructions.

## Selecting a profile

Open the decoder picker with Ctrl+A. Press C to cycle the CPU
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
rejects a profile for another `--arch`. The Cortex-A9 is an ARMv7-A core, so
its profile can be combined with `--arm-revision armv7` and with no other
version. Use the same names with `--cpu` in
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

### Ricoh 2A03 and 2A07 undocumented opcodes

MOS Technology documents 151 of the 256 opcodes of the NMOS 6502. The CPU of the
NES has the same core without decimal arithmetic. The plugin profile
`nes-cartridge.2a03.undocumented` decodes 98 of the other 105 opcodes. Without
the profile each of them is an undefined opcode of one byte, `#UD ; undocumented`.
There is no CPU detection, and no code was executed for this catalog.

| Entry | Opcodes | Row and comment | Operation |
| --- | --- | --- | --- |
| 2A03-SLO | 03 07 0F 13 17 1B 1F | `SLO` `; ASL+ORA` | shift memory left, then OR it into A |
| 2A03-RLA | 23 27 2F 33 37 3B 3F | `RLA` `; ROL+AND` | rotate memory left, then AND it with A |
| 2A03-SRE | 43 47 4F 53 57 5B 5F | `SRE` `; LSR+EOR` | shift memory right, then XOR it into A |
| 2A03-RRA | 63 67 6F 73 77 7B 7F | `RRA` `; ROR+ADC` | rotate memory right, then add it to A with carry |
| 2A03-SAX | 83 87 8F 97 | `SAX` `; store A&X` | store A AND X, flags unchanged |
| 2A03-LAX | A3 A7 AF B3 B7 BF | `LAX` `; LDA+TAX` | load A and X |
| 2A03-DCP | C3 C7 CF D3 D7 DB DF | `DCP` `; DEC+CMP` | decrement memory, then compare it with A |
| 2A03-ISC | E3 E7 EF F3 F7 FB FF | `ISC` `; INC+SBC` | increment memory, then subtract it from A |
| 2A03-ANC | 0B 2B | `ANC #i` `; AND, C=N` | AND, then copy N to C |
| 2A03-ALR | 4B | `ALR #i` `; AND+LSR` | AND, then shift A right |
| 2A03-ARR | 6B | `ARR #i` `; AND+ROR, C=bit6` | AND, then rotate A right. V is bit 6 XOR bit 5 |
| 2A03-AXS | CB | `AXS #i` `; X=(A&X)-imm` | subtract without borrow |
| 2A03-LAS | BB | `LAS a,Y` `; A,X,SP=M&SP` | AND memory with S into A, X and S |
| 2A03-SBC | EB | `SBC #i` `; undocumented` | as E9 |
| 2A03-NOP | 1A 3A 5A 7A DA FA, 80 82 89 C2 E2, 04 44 64, 14 34 54 74 D4 F4, 0C, 1C 3C 5C 7C DC FC | `NOP` `; undocumented` | one, two or three bytes. The forms with an address read it |
| 2A03-JAM | 02 12 22 32 42 52 62 72 92 B2 D2 F2 | `JAM` `; stops the CPU` | the CPU stops until reset |
| 2A03-BCD | F8 | `SED` `; ADC/SBC stay binary` | official. D is stored, and arithmetic ignores it |

The names are those of ca65, the assembler of most NES projects. Other sources
use `STP` or `KIL` for `JAM`, `SBX` for `AXS`, `ISB` for `ISC`, `ASR` for `ALR`
and `SKB` or `IGN` for the long `NOP` forms.

**Undefined in every profile.** These seven opcodes stay undefined, one byte with
`#UD ; unstable opcode`.

| Opcodes | Other names | Why no meaning is shown |
| --- | --- | --- |
| 8B, AB | ANE or XAA, LXA or LAX #i | The result contains a value that depends on the chip and its temperature. |
| 93 9F, 9B, 9C, 9E | SHA, TAS or SHS, SHY, SHX | The stored value is ANDed with the high address byte plus one, except when DMA stops the CPU in one cycle of the instruction. After a page crossing the address changes too, and the result of SHA and TAS differs between chips. |

**Sources and their level.**

| Source | Level |
| --- | --- |
| NESdev Wiki, [CPU unofficial opcodes, revision 23975](https://www.nesdev.org/w/index.php?title=CPU_unofficial_opcodes&oldid=23975), and [Programming with unofficial opcodes, revision 22809](https://www.nesdev.org/w/index.php?title=Programming_with_unofficial_opcodes&oldid=22809) | community reference for the NES. Opcode matrix, operations, flags |
| NESdev Wiki, [Status flags, revision 22145](https://www.nesdev.org/w/index.php?title=Status_flags&oldid=22145) and [2A03, revision 24459](https://www.nesdev.org/w/index.php?title=2A03&oldid=24459) | the same, for the D flag and the 2A07 |
| [AccuracyCoin at df7b38b3](https://github.com/100thCoin/AccuracyCoin/tree/df7b38b3cdd68c6af34c898960e18c58094d6a39) | hardware test ROM of other authors for an RP2A03G, with a test for each opcode except the NOPs and for the D flag. It accepts more than one result for SHA and SHS |
| [NMOS 6510 Unintended Opcodes, version 1.0](https://csdb.dk/release/?id=258111) | hardware research on the C64. Groups the opcodes into stable and unstable, and calls LAS stable |
| [masswerk.at 6502 instruction set](https://www.masswerk.at/6502/6502_instruction_set.html) | second opcode matrix, with the same stable and unstable groups |
| [W65C02S data sheet](https://www.westerndesigncenter.com/wdc/documentation/w65c02s.pdf), table 7-1 | vendor document for the CMOS chip. Invalid opcodes of the NMOS chip have undefined results, those of the W65C02S are NOPs |

**Affected and unaffected processors.**

| Processor | Undocumented opcodes | Decimal ADC and SBC |
| --- | --- | --- |
| RP2A03 (all revisions), RP2A07 | the table above. The known differences between revisions are in the clock, the sound channels and DMA, not in the stable opcodes | no |
| NMOS 6502, 6510 | the same table. RRA, ISC and ARR also depend on D | yes |
| 65C02, W65C02S | not these. The bytes are NOPs or new instructions | yes |
| UM6561AF-2 clone | 4B is reported to give wrong results | no |
| GS87007 clone | not cataloged | reported as yes |

The profile describes the first row. It makes no claim for a clone, and a file
does not say which chip runs it.

**Not resolved.** The seven unstable opcodes, the opcodes of clone chips, and
the extra bus reads of `NOP` with an address, which can change a hardware
register. No note is shown for them.

The profile `6502x` of the [`mos6502` plugin](../plugins/mos6502/README.md) shows
the same opcodes for the NMOS 6502, 6507 and 6510. It has no note at `SED`,
because these processors have decimal arithmetic. A
[known-answer table](../tests/fixtures/mos6502-decode.tsv) compares all 98 rows
with the text of `da65 --cpu 6502X` from cc65 2.19.

### Z80, 8080 and 8085 undocumented opcodes

The [`z80` plugin](../plugins/z80/README.md) shows an encoding that the manual
lacks as `#UD ; undocumented` with its full length. The profiles `z80x`, `8080x` and
`8085x` show the instruction and the comment `undocumented`. In `8085x` the comment
also says what the instruction does, as in `DSUB ; undocumented, HL=HL-BC`, because
its name does not. There is no CPU detection, and no code was executed for this
catalog.

| Entry | Encodings | Row in the profile | Operation |
| --- | --- | --- | --- |
| Z80-HALF | `DD` or `FD` with a register field for `H` or `L` | `LD A,IXH`, `ADD A,IYL` | a half of `IX` or `IY` as a byte register |
| Z80-SLL | `CB 30` to `CB 37`, also behind `DD` and `FD` | `SLL B` | shift left, bit 0 becomes 1 |
| Z80-COPY | `DD CB d` and `FD CB d` with a register field other than 6, except `BIT` | `RLC (IX+05h),B` | the result goes to memory and to the register |
| Z80-BIT | `BIT` behind `DD CB d` or `FD CB d` with such a field | `BIT 0,(IX+05h)` | as with field 6 |
| Z80-IO | `ED 70`, `ED 71` | `IN F,(C)`, `OUT (C),0` | input for the flags alone, output of 0 |
| Z80-DUP | `ED` with 4C 54 5C 64 6C 74 7C, 55 5D 65 6D 75 7D, 4E 66 6E 76 7E | `NEG`, `RETN`, `IM 0`, `IM 1`, `IM 2` | as `ED 44`, `ED 45`, `ED 46`, `ED 56` and `ED 5E` |
| 8080-NOP | 08 10 18 20 28 30 38 | `NOP` | as 00 |
| 8080-DUP | CB, D9, DD ED FD | `JMP`, `RET`, `CALL` | as C3, C9 and CD |
| 8085-DSUB | 08 | `DSUB` | subtract `BC` from `HL` |
| 8085-ARHL | 10 | `ARHL` | shift `HL` right, the sign stays |
| 8085-RDEL | 18 | `RDEL` | rotate `DE` left through carry |
| 8085-LDHI | 28 | `LDHI n` | `DE` = `HL` + n |
| 8085-LDSI | 38 | `LDSI n` | `DE` = `SP` + n |
| 8085-RSTV | CB | `RSTV` | call 0040h when the flag V is 1 |
| 8085-SHLX | D9 | `SHLX` | store `HL` at the address in `DE` |
| 8085-LHLX | ED | `LHLX` | load `HL` from the address in `DE` |
| 8085-JK | DD, FD | `JNK nn`, `JK nn` | jump when the flag K is 0 or 1 |

**No instruction in every profile.** The other opcodes behind `ED` do nothing for
the time of two `NOP`, so they are `#UD ; acts as two NOPs` and take two bytes. `DD`
and `FD` in front of an instruction without `HL`, and in front of another prefix,
change nothing. Such a prefix is a row of one byte, `#UD ; prefix without effect`.

`ED 63` and `ED 6B` repeat `22` and `2A`, but the Zilog manual lists them, so they are
documented.

**Sources and their level.**

| Source | Level |
| --- | --- |
| [Z80 CPU User Manual](https://www.zilog.com/docs/z80/um0080.pdf), UM0080 | vendor document. It says which encodings are documented |
| Sean Young, [The Undocumented Z80 Documented](http://www.z80.info/zip/z80-documented.pdf), version 0.91 | hardware research. Lists the Z80 entries of the table with their operations |
| [Decoding Z80 opcodes](http://www.z80.info/decoding.htm) | community reference, with the same `ED` duplicates |
| [Intel 8080 opcode table](https://pastraiser.com/cpu/i8080/i8080_opcodes.html) | community reference. Marks the 12 opcodes of the 8080 that repeat others |
| Wolfgang Dehnhardt and Villy M. Sorensen, "Unspecified 8085 op codes enhance programming", Electronics, January 1979 | hardware research, which found the ten instructions of the 8085 and the flags V and K |
| Ken Shirriff, [Reverse-engineering the flag circuits in the 8085 processor](https://www.righto.com/2013/02/looking-at-silicon-to-understanding.html) | analysis of the chip. Tundra calls the flag K `UI` in the data sheet of its CA80C85B, and its instructions `JNUI` and `JUI` |

The peripherals of the Z80 recognize only `ED 4D` as `RETI`. The disassembler
`unidasm` of MAME also calls `ED 5D`, `6D` and `7D` that way. The plugin follows Sean
Young and shows `RETN`.

A [known-answer table](../tests/fixtures/z80-decode.tsv) has every opcode of every
prefix with the text of GNU objdump and `unidasm`.

### Should-be bits before ARMv6

This comment comes with an [architecture version](arm-revision-coverage.md)
rather than with a CPU profile. Entry **A32-SBZ** adds `; UNPREDICTABLE` in
`armv4t`, `armv5t`, `armv5te` and `armv5tej` to an A32 row whose should-be-zero
or should-be-one bits have another value. The row shows the instruction that
the other bits select. It covers `TST`, `TEQ`, `CMP`, `CMN`, `MOV`, `MVN`, `MUL`
and its relatives, `MRS`, `MSR`, `BX`, `BLX`, `CLZ`, `SWP` and the halfword
transfers. Rule 2 of DDI 0100I section A3.16 calls
these words UNPREDICTABLE. HIEW 8.63 shows the instruction without a comment.

### ARMv6T2 hints

This is a correction to the `armv6t2` version rather than a CPU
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
and mnemonic columns. It uses compact operand spacing on noted x86 rows and
keeps the operand column of ARM rows where the comment still fits. It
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

## Candidate profiles without a decoder

These additions to the evidence inventory are **test fixtures only**.
They use the existing `CpuNote` fields and `DecodeStatus`, and do not
register a CPU, a loader or a command. The [catalog test](../crates/hiewbie-core/tests/cpu_candidates.rs)
checks the entry IDs, proposed comments and the actual capability report.
A supported interpretation in a fixture is an expectation for a future
backend. Unrecognized or incomplete input retains its source span. No
hardware execution, emulation, host identification, verifier or JIT result
is implied. No native, CLI or browser instruction rows exist for these
architectures. The decoder issues own integration, including composition
with existing labels, narrow views and cross-frontend checks.

Run `cargo test --locked -p hiewbie-core --test cpu_candidates`.
For a separate encoding check, LLVM MC 23.1.7 with `-show-encoding`
produced the listed C.NOP (`riscv32 +c`), PAUSE, SFENCE.VMA, LD and
AUIPC (`riscv64 +zihintpause`) and the literal load, jump and exit
examples (`bpfel` and `bpfeb` with `-mcpu=v4`). This check covers the
instruction fields only. It cannot confirm timing or affected silicon.

### RISC-V parcels and SiFive profiles

[#735](https://github.com/stokaro/hiewbie/issues/735) · ISA-007, ISA-010 ·
[generated examples](../crates/hiewbie-core/tests/cpu_candidates/riscv.rs) ·
[decoder #967](https://github.com/stokaro/hiewbie/issues/967).

| ID and proposed comment | Required fields and operation | Negative controls and evidence |
| --- | --- | --- |
| `RV-U74-PAUSE` · `U74 21G1: pause up to 32 cycles` | Explicit U74-MC U7 hart, RV64GCB, 21G1.01.00, SiFive vendor 489h, reviewed 7-series architecture ID, implementation 04210324h. Match the entire 0100000Fh word. | A different vendor, unknown model or missing ID gets no timing qualification. The bound comes from the implementation manual. Earlier termination on cache eviction is possible. |
| `RV-CIP-1200` · `SiFive CIP-1200: address fence` | RV64, S 1.10, vendor 489h, architecture 8000000000000007h, implementation 02200630h (20G1.03.00). SFENCE.VMA with rs1 nonzero and rs2 zero. | The global fence, an unconfirmed S mode and other releases get no note. This is a conservative subset of a published OS workaround, not a diagnosis of a particular machine. |

The [SiFive U74-MC manual 21G1.01.00](https://www.starfivetech.com/uploads/u74mc_core_complex_manual_21G1.pdf)
distinguishes the U7 harts from the management hart, lists the privilege
versions and generator releases (tables 100–101), and documents PAUSE in
§7.4. The architecture table prints a short identifier. The RV64 value
above is taken explicitly from [the Linux SiFive match at 0e672789](https://linux.googlesource.com/linux/kernel/git/torvalds/linux/%2B/0e672789d442d3ef08f30b7cd50cbc685f7956a2/arch/riscv/errata/sifive/errata.c).
Its CIP-1200 predicate covers two architecture IDs, checks the low 24
implementation bits through 200630h and exempts 01200626h (19.08p4p0).
The fixtures also exclude 02200710h (20G1.04.00). The
[maintainer explanation](https://lists.infradead.org/pipermail/linux-riscv/2023-November/044143.html)
describes the global flush substitution. Other affected implementations,
nonzero ASIDs and hardware behavior await separate confirmation.

The fixed ILEN=32 examples use little-endian 16-bit parcels. With RV32IC
or RV64GCB, 0001h is a two-byte C.NOP. Without C, this fixture advances
one four-byte slot as unknown. A truncated instruction keeps only the
available bytes. LD is a positive control for RV64 and unknown in the
RV32 corpus. An isolated AUIPC supplies no target. A custom opcode supplies
no vendor ID. The [C 2.0](https://docs.riscv.org/reference/isa/unpriv/c-st-ext.html),
[RV64I 2.1](https://docs.riscv.org/reference/isa/unpriv/rv64.html),
[RV32I 2.1](https://docs.riscv.org/reference/isa/v20240411/unpriv/rv32.html)
and [Zihintpause 2.0](https://docs.riscv.org/reference/isa/unpriv/zihintpause.html)
specifications establish the architectural controls. A standard hint alone
cannot establish an implementation-specific delay.

### eBPF slots and long jumps

[#738](https://github.com/stokaro/hiewbie/issues/738) · ISA-008, ISA-010 ·
[generated examples](../crates/hiewbie-core/tests/cpu_candidates/ebpf.rs) ·
[`ebpf` plugin](../plugins/ebpf/README.md).

**`BPF-JA32` · `JA32: signed immediate in slots`.** Match opcode 06h
with zero registers and offset in the RFC profile, LLVM CPU v4, long
jumps enabled. Opcode 05h uses the signed 16-bit offset and a zero
immediate. Both displacements count from the next eight-byte slot. Only
complete, recognized instruction starts in the same fixture can be branch
destinations. An excursion beyond the input or into the second slot of a
wide constant yields no destination.

[RFC 9669](https://www.rfc-editor.org/rfc/rfc9669.html) defines the byte
orders, wide instruction layout, JA forms and register constraints.
[Linux 5.16 documentation](https://docs.kernel.org/5.16/networking/filter.html)
restricts JA to the JMP class. [Linux 6.10 documentation](https://docs.kernel.org/6.10/bpf/standardization/instruction-set.html)
describes both forms. [LLVM review D144829](https://reviews.llvm.org/D144829)
and [its CPU feature selection](https://llvm.org/docs/doxygen/BPFSubtarget_8cpp_source.html)
distinguish v3 from v4 with `gotol` enabled. These are compiler target
labels. A platform version cannot be inferred from a byte sequence.
The v3, feature-off and older documented profiles withhold the long jump.
Classic BPF is outside this slot model.

The generated controls include a one-slot signed MOV64, a two-slot literal
load in each byte order, malformed or missing continuation fields and a
neighboring opcode. Nonliteral source selectors keep their raw span.
Map handles and relocations, platform-specific helpers, verifier policy
and JIT behavior remain outside these static observations.

### MIPS opcode reuse and instruction lengths

[#736](https://github.com/stokaro/hiewbie/issues/736) · ISA-005, ISA-010 ·
[generated examples](../crates/hiewbie-core/tests/cpu_candidates/mips.rs) ·
[decoder #965](https://github.com/stokaro/hiewbie/issues/965).

| ID and proposed comment | Required fields and operation | Negative controls and evidence |
| --- | --- | --- |
| `MIPS-R6-BEQC` · `R6 compact branch, no delay slot` | Classic MIPS32 or MIPS64 Release 6, opcode 08h and `0 < rs < rt`. The signed 16-bit field counts words from PC + 4. | MIPS32 Release 2 reads 20430002h as ADDI. With rs equal to zero or `rs >= rt`, withhold this branch reading in Release 6. |
| `MIPS-R4K-28` · `R4000 #28: shift follows DIV` | MIPS III, 64-bit, R4000PC or R4000SC, PRId 0422h or 0430h. A known straight-line pair has signed word DIV with both reserved fields zero directly before DSRA32. | No note for a standalone shift, another selector, a missing ID, or a different model. This identifies a documented sequence. Runtime conditions remain unknown. |

The compact case follows [MIPS32 6.05](https://s3-eu-west-1.amazonaws.com/downloads-mips/documents/MIPS_Architecture_MIPS32_InstructionSet_%20AFP_P_MD00086_06.05.pdf)
and [MIPS64 6.06](https://s3-eu-west-1.amazonaws.com/downloads-mips/documents/MD00087-2B-MIPS64BIS-AFP-6.06.pdf), B&lt;cond&gt;C.
20430002h branches by eight bytes from the next instruction if the
registers compare equal. The next position has the Release 6 forbidden
slot restriction. A conventional Release 2 BEQ control has a delay slot.
No target is published for an unknown selector or an isolated displacement.

The [R4000PC/SC revision guide, May 10, 1994](https://repo.oss.cipunited.com/archives/docs/MIPS/R4x00/R4000_3.0_2.2_PC_SC_errata.pdf)
replaces item 16 with item 28. Revisions 2.2 and 3.0 are in scope.
[The PRId discussion](https://lkml.iu.edu/2204.3/08266.html) also lists 0440h for R4400
1.0, used as an out-of-scope control. The shared implementation byte
alone does not distinguish the parts. The catalog leaves other shifts,
multiply timing, other packages and actual execution results open.

Both storage orders have separate [microMIPS32 5.04](https://s3-eu-west-1.amazonaws.com/downloads-mips/documents/MD00582-2B-microMIPS32-AFP-05.04.pdf)
examples. The first 16-bit parcel carries the opcode in either order.
Bits 12–10 from 1 through 3 identify short instructions, also checked
against [the Linux length test at 1bca1000](https://kernel.googlesource.com/pub/scm/linux/kernel/git/zwisler/linux/%2B/1bca1000fa71a1092947b4a51928abe80a3316d2/arch/mips/include/asm/mipsregs.h).
The test recognizes MOVE16, preserves an uninterpreted ADDIU as two
parcels, and keeps incomplete input as received. Disabling microMIPS
does not reinterpret the same parcel in classic mode. MIPS16 and other
application-specific extensions remain outside this set.

### PowerPC register aliases and Power ISA prefixes

[#737](https://github.com/stokaro/hiewbie/issues/737) · ISA-006, ISA-010 ·
[generated examples](../crates/hiewbie-core/tests/cpu_candidates/powerpc.rs) ·
[decoder #966](https://github.com/stokaro/hiewbie/issues/966).

| ID and proposed comment | Required fields and operation | Negative controls and evidence |
| --- | --- | --- |
| `PPC-MPC755-IBAT4U` · `MPC755: IBAT4U` | Classic 32-bit MPC755, PVR 00083200h (2.0), high BAT enabled. MFSPR with SPR 560 and Rc zero. | Keep the numeric SPR for 561, an unknown revision, a disabled feature, Book E or a server profile. The alias is a display convention. |
| `PPC-MPC755-4` · `MPC755: IBAT4U, see erratum 4` | Same selector and feature, PVR 00083100h (1.0) or 00083101h (1.1). | Item 4 concerns use of the additional BATs. A read of the SPR does not establish a translation failure. Revision 2.0 is the fixed control. |

The [MPC755 supplement, rev. 0.1](https://www.bitsavers.org/components/motorola/PowerPC/2000_MPC755UM_MPC755_Embedded_G3_Microprocessor_Supplement.pdf)
lists SPR 560 and HID2[HIGH_BAT_EN]. [MPC755CE rev. 2.1, table 2 and item 4](https://www.nxp.com/docs/en/errata/MPC755CE.pdf)
gives the revision mapping and fix. The [e500 reference, rev. 1](https://www.nxp.com/docs/en/reference-manual/E500CORERM.pdf)
illustrates the separate Book E resource model. Later MPC755 mask
levels, other devices and software privilege state are unqualified.

[IBM's assembler reference](https://www.ibm.com/docs/ssw_aix_71/assembler/assembler_pdf.pdf)
and [Power ISA 2.07B and 3.1C](https://openpowerfoundation.org/specifications/isa/)
supply the instruction controls. Each 64-bit server profile accepts LD.
The 32-bit control withholds it. A known 3.1C PADDI at a 64-byte boundary
occupies eight bytes. The [3.1C public draft, Book I §1.6 and PADDI](https://wiki.raptorcs.com/w/images/5/5f/OPF_PowerISA_v3.1C.pdf)
shows the two words. Each word follows the selected storage order. An
unrecognized suffix stays with its prefix, while 2.07B consumes one
unknown word. Crossing a 64-byte boundary remains outside this example.

B and BL use a signed displacement from the current instruction. Only BL
sets the link flag here. BLR and BCTR require register state. The [64-bit
ELF ABI §3.2.5](https://refspecs.linuxfoundation.org/ELF/ppc64/PPC-elf64abi.html) describes
function descriptors. A descriptor address never becomes a code target
from its symbol name alone. No TOC, dynamic binding or ABI inference is
attempted.

The separate LLVM MC 23.1.7 check covered ADDI versus BEQC, microMIPS32
MOVE and ADDIU, DIV and DSRA32, MFSPR, LD, B, BL, BLR, BCTR and PADDI.
Both storage orders are synthetic controls, independent of which systems
actually boot or operate in a given order.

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

Other ISA work uses separate profile keys and evidence. The 2A03 is an
architecture of the [NES plugin](nes-cartridges.md). See
[NES 2A03 #734](https://github.com/stokaro/hiewbie/issues/734),
[RISC-V #735](https://github.com/stokaro/hiewbie/issues/735),
[MIPS #736](https://github.com/stokaro/hiewbie/issues/736),
[PowerPC #737](https://github.com/stokaro/hiewbie/issues/737) and
[eBPF #738](https://github.com/stokaro/hiewbie/issues/738).
