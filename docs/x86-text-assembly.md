# x86 text assembly

The portable core assembles one instruction for an explicit little-endian
x86-16, x86-32, or x86-64 profile. The resolver supplies virtual addresses
for symbols. The editor adapter computes the instruction address from the
current executable mapping or raw base and file offset. It reads executable
symbol tables on demand from the logical document generation. Successful and
failed requests preserve document bytes, pending edits, undo and redo history,
and the file cursor. The edit dialog and patch transactions belong to #78.
[Portable API](../crates/hiewbie-core/src/assembly.rs)
[Shared editor adapter](../crates/hiewbie-core/src/command.rs)

The [8.63 family and mode matrix](evidence/x86-8.63-family-matrix.md)
separates Decode from text input and compares defaults, alternatives,
numeric notation, label lookup and rejected operators.

## Syntax

| Element | Accepted forms |
| --- | --- |
| Source | One ASCII instruction, up to 256 bytes. Mnemonics, registers, and size qualifiers are case-insensitive. A semicolon outside quoted text begins a comment. Comments accept printable Unicode, including the displayed character annotations in HIEW Decode. |
| Numbers | Default hexadecimal, hexadecimal `0x` prefix or `h` suffix, decimal `t` suffix. A backtick can divide a hexadecimal address into high and low 32-bit words. `VA` or a dot before a number marks a virtual address. The core takes a plain number as an address too, and the editor gives it the [meaning of the rows](commands.md#numbers-in-the-assembler). |
| Constants | Signed terms, addition and subtraction. Double-quoted ASCII packs zero to eight bytes with the first byte most significant. Empty double quotes mean zero. Single quotes are a hiewbie extension preserving one to eight bytes in source order. |
| Registers | General-purpose, segment, control, debug, x87 `st(n)`, MMX, XMM, and YMM where the selected opcode accepts them. |
| Memory | Brackets with an absolute address or a base, optional index, scale of 1, 2, 4 or 8, and displacement. The base, index and displacement can also use HIEW-style groups, as in `[rdi][rcx]*2[053]` or `[bp][si][-8]`. The external scale applies to a single register. 16-bit index forms use scale 1. |
| Memory width | Short and long qualifiers including `b`/`byte`, `w`/`word`, `d`/`dword`, `fword`, `q`/`qword`, `tbyte`, `oword`/`xmmword`, and `yword`/`ymmword`. HIEW also writes a separate size before the bracket, as in `lock add w,[bx],1`. Optional `ptr` suffix and segment before the bracket. An ambiguous width requires a qualifier. |
| Names | Case-sensitive names resolved by the caller. Use `@name` to force lookup of names that also parse as hexadecimal or a register. The editor resolves mapped definitions, section-relative file targets, and import slots. `$` is the address of the instruction, and `$1` to `$8` are the [bookmarks](commands.md#bookmarks-in-the-assembler). `@` in front makes them names too. |
| Prefixes | `lock` on a supported memory destination, and `rep`, `repe` or `repne` on string instructions. |
| Aliases | `jmps`, `jmpf`, `callf`, `loopz`, `loopnz`, `retn` and the J, CMOV and SET suffixes `c`, `nae`, `nc`, `nb`, `z`, `nz`, `na`, `nbe`, `pe`, `po`, `nge`, `nl`, `ng`, `nle`. SAL encodes /6 and SHL encodes /4. |
| Comparison aliases | Eight SSE predicate names and 32 AVX predicate names for each of the PS, PD, SS, and SD forms. The mnemonic supplies the immediate. |

Earlier hiewbie versions used source order for both quote forms. Review
old double-quoted input before assembling again. For example,
`mov eax,"sign"` now gives `B8 6E 67 69 73`,
`mov eax,'sign'` gives `B8 73 69 67 6E` and
`mov ax,10t` to `B8 0A 00` in x86-16. For a target of hexadecimal 1010
and PC of hexadecimal 1000, `jmp 1010` gives `E9 0B 00 00 00` in
x86-32 and x86-64. `jmps 1010` gives `EB 0E`. Moving the PC by one byte
changes the respective displacements to `0A` and `0D`. Relative encodings
check signed displacement against the next instruction in the full linear
address space, including when the 16- or 32-bit architectural IP uses the
low bits of a higher raw base.

In x86-64, `[rip - 4]` and `[eip - 4]` use a signed 32-bit displacement
from the end of the instruction. EIP-relative addressing emits the
address-size prefix and truncates the effective address to 32 bits. An
address without registers that has no signed 32-bit form is encoded relative
to RIP, as Decode shows it: at `140001000`, `call q,[00000001`400021D0]` gives
`FF 15 CA 11 00 00`. It must be within 2 GiB of the instruction. The editor and
`--assemble` offer the form relative to RIP first for every address without
registers, at any address of the image, and the form with the address itself
after it. At `100`, `mov rdi,[140]` gives `48 8B 3D 39 00 00 00` and then
`48 8B 3C 25 40 01 00 00`. The native and browser assembler prompts prefill the
address that the row shows.
See section 2.2.1.6 of the [Intel instruction reference](https://cdrdv2-public.intel.com/789575/253666-sdm-vol-2a.pdf#page=50).

A plain direct `jmp` selects the mode's near width, and `jmps` selects
the one-byte displacement. Conditional branches can expose both matching
widths. Immediate far `segment:offset` selects 16:16 in x86-16 and 16:32
in x86-32. `jmpf` and `callf` select indirect far memory forms with
an explicit pointer width, as in `jmpf f,[eax]`. HIEW's 32-bit prefilled
far forms use a separate size operand. The core also accepts named sizes,
such as `fword`, supported by the same operand-width checks.
Intel `jmp short target` is outside the
accepted grammar. HIEW 8.63 rejected that spelling in the sampled x86-32
session.

Use `cmpnltps xmm1,xmm2` for `cmpps xmm1,xmm2,5` and
`vcmpge_oqps xmm1,xmm2,xmm3` for `vcmpps xmm1,xmm2,xmm3,1d`.
The aliases accept the same checked register and memory operands, including
RIP-relative memory where available. The comparison name already provides
the immediate, so the parser expects only the comparison operands.
Instruction search by comparison name uses the architectural predicate bits.
For `vcmpge_oqps`, both `1D` and `3D` match with the selected encoding.
The signaling predicate in `vcmpgeps` remains distinct even when the
registers match. An explicit numeric predicate or Hex query checks the full
byte. [Intel comparison predicate fields and pseudo-ops](https://cdrdv2-public.intel.com/843847/253666-sdm-vol-2a-dec-24.pdf#page=295)

A registered HIEW 8.63 Windows console at 100×30 confirmed the comparison
aliases below. F3 and F2 opened the prefilled source, Enter advanced by
the instruction's original length, and Escape discarded the transaction.

| Mode | Observed source | Bytes after Enter |
| --- | --- | --- |
| x86-16 | `cmpnltps xmm1,xmm2` | `0F C2 CA 05` |
| x86-32 | `vcmpeq_uspd ymm1,ymm2,ymm3` | `C5 ED C2 CB 18` |
| x86-64 | `vcmpfalse_osss xmm15,xmm9,[r13][-020]` | `C4 41 32 C2 7D E0 1B` |

An unsized near indirect `call` or `jmp` uses the mode's pointer width.
An unsized memory `nop` uses a word in x86-16 and a dword in x86-32 and
x86-64. An explicit width overrides these defaults where supported.
The portable assembler emits the architectural `0F 1F /0` memory NOP form.
A registered HIEW 8.63 Windows replay emitted `0F 19 44 00 00` when
confirming the memory NOP in `66 0F 1F 44 00 00 90 CC`. It emitted
`83 F8 FF` when confirming the prefilled `cmp` in `81 F8 FF FF FF FF 90 CC`.
Both overwrites retained the following bytes. Hiewbie also selects the
short `cmp` by default. See the [Intel NOP reference](https://cdrdv2-public.intel.com/858447/253667-088-sdm-vol-2b.pdf#page=168).

Each candidate contains the entire instruction and is valid for the
request's mode and address. The API orders distinct candidates by encoded
length and then by bytes. F4 uses that order too. For example, the
three-byte `add eax,1` appears first in hiewbie and last in HIEW 8.63.
Both choose it with F4 off. See the [selection table](evidence/x86-8.63-family-matrix.md#selection).

Applicable VEX forms offer both two- and three-byte
prefixes. For instructions whose W field is ignored in all modes, the
three-byte encoding offers both W values. Each IP-relative candidate uses its
own encoded length to evaluate the operand at the request address. The
assembler continues to use the canonical L field for length-ignored forms.
The x86-32 candidates for VCVTSI2SS and VMOVMSKPS use W=0, matching the
HIEW-compatible Decode profile. That profile reports `#UD(32)` for the
sampled W=1 forms, even where Intel defines W as ignored in 32-bit mode.
[Registered AVX move and conversion cases](../tests/fixtures/x86-avx-moves-hiew-8.63.tsv)

The native and browser Code assembler prefill VEX instructions from their
decoded operands. Masked stores use Intel's mask-then-data order. Comparisons
with canonical predicate bytes prefill the named SSE or AVX mnemonic. If the
stored immediate has nonzero bits above the three SSE or five AVX predicate
bits, the input uses the numeric immediate so it can reproduce the full byte.
The prefill also exposes the register width needed to reproduce the VEX.W bit
of VMOVMSKPS and VMOVMSKPD in x86-64.
The Decode listing retains its HIEW-compatible display.

## Text of the row

The assembler field starts with the text of the row in HIEW's spelling, such as
`jmps         000000005` or `mov          eax,[rip][-4]`. It accepts that text
for every decoded instruction. While the text is unchanged, the stored bytes
are the first entry of the encoding chooser (F4 in the terminal, **Preview** in
the browser), so Enter keeps them ([H20-06](ux-deviations.md#h20-06)). The
other encodings follow. This also covers forms that the encoder does not know
and prefixes that the text does not name. `xlat`, `fwait` and the register names
`r8b` to `r15b` are read as `xlatb`, `wait` and `r8l` to `r15l`.

A byte that the processor extends with its sign has a sign in the field:
`and rsp,-010` for `48 83 E4 F0`, where the row has `and rsp,0F0`. The
assembler reads `0F0` as 240, so with the text of the row a change of the
register would also change the constant ([H20-07](ux-deviations.md#h20-07)).
The two-operand `imul edx,064` means `imul edx,edx,064`, and `int 3` gives `CC`
first and `CD 03` after it.

A stored `VEX.L=1` bit on a decoded length-ignored form is one example of an
encoding that only the unchanged text offers. Newly entered assembly and
instruction-search candidates use the ordinary encoder. Intel advises using `VEX.L=0` for newly
assembled VADDSS because `VEX.L=1` can behave differently across processors.
[Intel VADDSS encoding guidance](https://cdrdv2-public.intel.com/843847/253666-sdm-vol-2a-dec-24.pdf#page=144)

[Intel VMOVMSK reference](https://cdrdv2-public.intel.com/782151/253667-sdm-vol-2b.pdf#page=92) ·
[Registered AVX memory observations](../tests/fixtures/x86-avx-memory-hiew-8.63.tsv)

A registered HIEW 8.63 replay at 100×30 used F3, F2, and Enter on four
generated inputs. The x86-32 VMASKMOVPS and x86-64 VMASKMOVPD stores
prefilled data before mask. The x86-64 VCMPPS used its predicate alias,
and VMOVMSKPS with W=1 showed `rcx`. Enter advanced by 7, 7, 5, and 5 bytes
respectively and retained each original encoding. The hiewbie regression
exercises the same four encodings through its assembly input.

A registered HIEW 8.63 Windows console at 100×30 showed the same two
source instructions in x86-32 and x86-64. With CommandSelect off, Enter
staged the canonical forms below. They also match LLVM MC 23.1.6.

| Source | Stored bytes | HIEW and default hiewbie encoding |
| --- | --- | --- |
| `vaddss xmm1,xmm2,xmm3` | `C4 E1 6E 58 CB` | `C5 EA 58 CB` |
| `vfmadd132sd xmm1,xmm2,xmm3` | `C4 E2 ED 99 CB` | `C4 E2 E9 99 CB` |

Across 1,621 full-width AVX and FMA3 rows decoded by both HIEW 8.63 and
hiewbie, 1,602 now have a byte-exact Code patch candidate, up from 1,517.
The 19 remaining rows use other fields or operand forms. The stored
length-bit option applies only to candidates that match in all other bits.
[AVX and FMA3 fixtures](../tests/fixtures)

A separate registered Windows replay confirmed that F2 shows the predicate
name for immediate bytes `FD`, `3D`, and `BF` in x86-16 SSE, x86-32 AVX, and
x86-64 RIP-relative AVX respectively. Enter staged `05`, `1D`, and `1F`.
Escape discarded the edits. Hiewbie preserves the stored byte when accepting
the numeric prefill. Entering the named alias explicitly uses the canonical
predicate byte.

For base-relative ModR/M operands, the encoding chooser offers the shortest
form first and includes the longer legal displacement widths. For example,
`mov eax,[ebx]` in x86-32 offers `8B 03`, `8B 43 00`, and
`8B 83 00 00 00 00`. Select the six-byte form to preserve an existing
instruction boundary when changing its displacement. The address size
determines the full displacement width, even with an address-size override.
RIP-relative, EIP-relative, and baseless indexed operands keep their required
displacement widths. The core tests derive the x86-16 bytes from Intel's
ModR/M table and cross-check 32- and 64-bit encodings with LLVM MC 23.1.6.
[Intel SDM, Vol. 2A, §§2.1.4–2.1.5](https://cdrdv2-public.intel.com/789575/253666-sdm-vol-2a.pdf#page=42)

In a registered HIEW 8.63 Windows console at 100×30, F3 entered Decode
edit, F2 opened the prefilled instruction, and F4 enabled CommandSelect.
Enter applied a shorter form immediately for each generated fixture.
Escape discarded the edits. Each source file retained its original bytes.

| Mode | Stored instruction | HIEW pending bytes after Enter | hiewbie encoding choices |
| --- | --- | --- | --- |
| x86-16 | `8B 80 00 00` | `8B 40 00` | `8B 00`, `8B 40 00`, `8B 80 00 00` |
| x86-32 | `8B 83 00 00 00 00` | `8B 43 00` | `8B 03`, `8B 43 00`, `8B 83 00 00 00 00` |
| x86-64 | `49 8B 85 00 00 00 00` | `49 8B 45 00` | `49 8B 45 00`, `49 8B 85 00 00 00 00` |

The observed `nop` sequence exposes one candidate
in x86-16 and nine in x86-32/64. No candidate writes to a document.

## Instruction families

The in-tree parser supplies typed operands to iced-x86 1.22.0. The encoder
checks the opcode's mode, operand form, prefix legality, and feature family.
The following table describes the current operand grammar and versioned
family policy. The golden tests exercise the stated representative forms.

| Family | Supported forms | Examples |
| --- | --- | --- |
| Legacy scalar | Integer arithmetic, shifts, register transfers, stack, comparison, basic string and selected system forms | `mov`, `lea`, `cmp`, `enter`, `rep movsb`, `lock add` |
| Control transfer | Checked near relative, conditional, segmented far and sizes for indirect memory | `jmp`, `jmps`, `jz`, `jmpf` |
| x87, MMX, SSE through SSE4.2 | Typed registers, sized memory, and supported immediates in allowed legacy opcode forms | `fadd st(0),st(1)`, `paddb mm1,mm2`, `addps xmm1,xmm2` |
| AES, PCLMULQDQ and selected system extensions | Legacy forms selected by the explicit CPUID-family filter and supported operands | Legacy vector forms and integer/system forms with supported operands |
| Virtualization, model-specific registers and SSE4a | `vmread`, `vmwrite`, `vmcall` and the other VMX instructions, `getsec`, `rsm`, `rdmsr`, `wrmsr`, `rdpmc`, `extrq`, `insertq`, `movntsd`, `movntss`, `tzcnt`, `prefetchw`, `cldemote`, `femms` | `vmread [rbx],rax`, `extrq xmm1,4,8` |
| Baseline AVX | VEX instructions tagged AVX by iced-x86 with supported XMM/YMM, memory and immediate operands in x86-16/32/64 | `vaddps`, `vblendps` |
| VEX.128 AES and carry-less multiply | XMM or 128-bit memory forms in x86-16/32/64 with AES and AVX, or PCLMULQDQ and AVX | `vaesenc`, `vaeskeygenassist`, `vpclmulqdq` |
| FMA3 | VEX instructions tagged FMA by iced-x86 in x86-16/32/64, including XMM/YMM registers and sized memory | `vfmadd132ps`, `vfmsub213sd`, `vfnmadd231pd` |

In 16-bit code an address without registers, a pushed number or a far offset of more
than 16 bits gets the form with the size prefix, such as `67 A0 24 10 20 00` for
`mov al,[201024]`. A branch target out of reach of a 16-bit displacement is refused.
`retf` in 64-bit code gives `CB` and, as the second choice, `48 CB`.

A row of Decode can be typed as it is shown, with these exceptions. HIEW's words
`#ICE1`, `addr16`, `addr32`, `xacquire` and `xrelease` are no instructions of the
assembler. The listing calls PREFETCHW `prefetch` and PREFETCH `prefetch_exclusive`, and
the assembler takes only `prefetchw`. `nop` takes no register behind an address. A row
does not show a prefix that changes nothing in its text, or that changes the size of the
instruction pointer of a branch, so its text can give another encoding. The unchanged
text of a row always keeps its bytes. `the_assembler_reads_the_text_of_the_listing` in the
[patch tests](../crates/hiewbie-core/src/command/assembly_patch_tests.rs) checks more than
30,000 rows of the three modes.

The family filter omits AVX2, FMA4, VEX.256 VAES and VPCLMULQDQ,
EVEX/AVX-512, XOP, MVEX, and other unqualified extensions. In 16-bit mode
an accepted VEX encoding can span several legacy Decode rows. The
[decision register](ux-deviations.md#h20-x86-assembly) covers F4 ordering
and explicit address widths. The constant grammar excludes multiplication,
division, shifts, grouping and bitwise operators. Register scaling is a
memory operand rule. Macros, directives, and
multi-instruction source are outside the single-instruction API.
[Versioned opcode filter](../crates/hiewbie-core/src/assembly/x86.rs)

## Verification

The checked-in tests use independently derived instruction bytes and generated
raw and PE fixtures. They check first and alternate encodings, interpreted
addresses in all three modes, symbol-generation refresh, exact branch limits,
overflows, invalid syntax, missing names and unchanged editor state.
Native HIEW 8.63 Windows observations cover `jmp` versus `jmps`,
two `vaddps` widths, representative scalar encodings in all three modes,
and `nop` choices. [Reference evidence](evidence/hiew-8.63-windows-x86-assembly.json)
The FMA3 regression assembles 402 register and memory inputs with exact bytes
from LLVM MC 23.1.6. It assembles the displayed HIEW 8.63 source for 396 of those
inputs. For the six remaining operands, the HIEW Decode column records the
resolved address and the LLVM input provides the relative displacement.
[FMA3 test inputs and expected bytes](../tests/fixtures/x86-fma3-hiew-8.63.tsv)
The AVX regressions cover VEX.128 AES and carry-less multiply, OEM glyphs in
lane-immediate comments, and both VEX prefix lengths at ordinary and high
addresses. The mapped Code patch preview can reproduce the original
three-byte VEX prefix and preserve the encoded RIP displacement.
[Arithmetic fixture](../tests/fixtures/x86-avx-arithmetic-hiew-8.63.tsv) ·
[Lane fixture](../tests/fixtures/x86-avx-lanes-hiew-8.63.tsv) ·
[Intel instruction reference](https://cdrdv2-public.intel.com/843847/253666-sdm-vol-2a-dec-24.pdf)
[Core regressions](../crates/hiewbie-core/src/assembly/tests.rs)
