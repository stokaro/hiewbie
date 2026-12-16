# CPU encoding catalog v1

[Issue #181](https://github.com/stokaro/hiewbie/issues/181) adds an optional
interpretation to Decode under ISA-010. The selected CPU describes the file.
The editor never queries the host CPU or executes the inspected instructions.

## Selecting a profile

Open the decoder picker with Shift+F1 or Ctrl+A. Press C to cycle the x86
CPU setting. It changes immediately, like the ARM revision setting. Esc keeps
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
| `x86-strict` | Treat just the cataloged reserved forms as unknown. This is a conservative reading of the opcode map, not a validator for the rest of the ISA. |

The choice stays dormant outside x86. Use the same names with `--cpu` in
interactive or headless inspection. To compare profiles on generated input,
run these commands after building the CLI.

```sh
python3 -c 'from pathlib import Path; Path("x87.bin").write_bytes(bytes.fromhex("DFC3 DDC9 D930 EB00 C3 DF"))'
target/debug/hiewbie --disassemble --raw --arch x86-16 --cpu intel-x87 x87.bin
target/debug/hiewbie --disassemble --raw --arch x86-16 --cpu intel-90672 x87.bin
target/debug/hiewbie --disassemble --raw --arch x86-16 --cpu x86-strict x87.bin
```

With `intel-x87`, the first row reads `ffreep st(3) ; Intel free + pop`.
With either conservative interpretation it reads `db 0xdf, 0xc3 ; reserved x87`.
The next row starts at offset 2 in every case. Only the model-specific
profile adds `; real/v86 FDP risk` to the store at offset 4.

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
  three explicit profiles, prefixes, neighboring opcodes, truncation,
  false matches in immediates, ADL001 and the next aligned reference.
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
its product line appears in a summary. Review [AMD revision guide 57926,
family 19h models A0h–AFh](https://docs.amd.com/v/u/en-US/57926-PUB_1.05)
and applicable AMD opcode maps separately. No AMD alias or erratum has
been established here. Preserve independent evidence levels for any future
hardware or emulator measurements.

Other ISA work uses separate profile keys and evidence. See [AArch64 #732](https://github.com/stokaro/hiewbie/issues/732),
[A32/Thumb #733](https://github.com/stokaro/hiewbie/issues/733),
[NES 2A03 #734](https://github.com/stokaro/hiewbie/issues/734),
[RISC-V #735](https://github.com/stokaro/hiewbie/issues/735),
[MIPS #736](https://github.com/stokaro/hiewbie/issues/736),
[PowerPC #737](https://github.com/stokaro/hiewbie/issues/737) and
[eBPF #738](https://github.com/stokaro/hiewbie/issues/738).
