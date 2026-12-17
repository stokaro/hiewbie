# CPU encoding catalog v2

[Issue #181](https://github.com/stokaro/hiewbie/issues/181) adds an optional
interpretation to Decode under ISA-010. Version 2 adds AMD profiles from
[issue #741](https://github.com/stokaro/hiewbie/issues/741). The selected CPU describes the file.
The editor never queries the host CPU or executes the inspected instructions.

## Selecting a profile

Open the decoder picker with Shift+F1 or Ctrl+A. Press C to cycle the x86
CPU setting through Intel x87, Intel 90672, AMD x87, AMD 800F12, strict and
off. It changes immediately, like the ARM revision setting. Another AMD
signature selected at startup or by a recording moves on to strict. Esc keeps
the current architecture. Enter applies the highlighted architecture, which
starts on Auto. For example, C then 1 then Enter selects Intel x87 with
16-bit Decode from the default settings. The browser has an **x86 CPU**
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
The choice stays dormant outside x86. Use the same names with `--cpu` in
interactive or headless inspection. The browser selector lists the picker
profiles and adds any other AMD signature that a command selects. To compare profiles on generated input,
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
```

With `intel-x87`, the first row reads `ffreep st(3) ; Intel free + pop`.
With either conservative interpretation it reads `db 0xdf, 0xc3 ; reserved x87`.
The next row starts at offset 2 in every case. Only the model-specific
profile adds `; real/v86 FDP risk` to the store at offset 4.

Every AMD profile reads `DF C3` as `db 0xdf, 0xc3 ; AMD reserved x87`.
Only `amd-800f12` adds `; FCOMI/FCMOV risk` to the two FCMOV rows. The
Rome-B0 signature `830f10` is documented as unaffected and shows no note.

## Evidence and matching rules

The [matcher](../crates/hiewbie-core/src/instructions/x86/catalog.rs) uses
complete decoded bytes. All hex ranges below are inclusive. These are
independently written static interpretations. No execution on hardware,
emulator observations or processor-specific tests of the inspected code
are claimed.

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
- [Editor tests](../crates/hiewbie-core/src/analysis_tests.rs) cover stale
  searches, edits and Undo. The [CLI](../crates/hiewbie/tests/analysis_cli.rs),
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

Other ISA work uses separate profile keys and evidence. See [AArch64 #732](https://github.com/stokaro/hiewbie/issues/732),
[A32/Thumb #733](https://github.com/stokaro/hiewbie/issues/733),
[NES 2A03 #734](https://github.com/stokaro/hiewbie/issues/734),
[RISC-V #735](https://github.com/stokaro/hiewbie/issues/735),
[MIPS #736](https://github.com/stokaro/hiewbie/issues/736),
[PowerPC #737](https://github.com/stokaro/hiewbie/issues/737) and
[eBPF #738](https://github.com/stokaro/hiewbie/issues/738).
