# x86 Decode capability for HIEW 8.63

The [8.63 family and mode matrix](evidence/x86-8.63-family-matrix.md)
compares the listing with interactive assembly. In 16-bit mode F2 accepts
VEX input even though the listing splits the emitted stream at legacy
boundaries. Instruction stepping continues to follow the listing.

The portable adapter uses iced-x86 1.22.0. The
[fixture corpus](../tests/fixtures/x86-decode-8.63.tsv) contains 58 rows in
16-, 32-, and 64-bit modes. The
[31-row 16-bit corpus](../tests/fixtures/x86-16-hiew-8.63.tsv) and the
[181-row 32/64-bit corpus](../tests/fixtures/x86-32-64-hiew-8.63.tsv) record
portable operand text, HIEW opcode boundaries, and HIEW instruction cells.
The 32/64-bit corpus contains 49 independently assembled rows and 132
hand-encoded boundary probes. Core tests
assert the complete operand text,
opcode length, preserved bytes, absence of direct branch metadata, and
one-byte recovery when the final byte of a multi-byte encoding is missing.
Separate branch tests check architectural PC wrap and file-offset validation.
In 16-bit code of a flat file the segments are not known. As in HIEW 8.63, a 16-bit
displacement stays inside the 64 KiB that the instruction is in, and an 8-bit one counts
from the next instruction
([observation](reference/hiew-8.63.md#branches-in-16-bit-code-behind-64-kib)).
Flat 32- and 64-bit sources require each byte of a complete instruction to
fit in the selected address space. A source that crosses the limit keeps
its stored bytes with a diagnostic. Its branch and operand addresses are
unavailable to Decode navigation and F6. A complete instruction may end at
the last address and still use wrapped next-IP arithmetic. In x86-32,
physical file positions above 4 GiB retain decoded text without typed
targets. DOS and NE check the active segment's extent independently.
[Intel SDM, vol. 1, §3.5](https://cdrdv2-public.intel.com/843827/253665-sdm-vol-1-dec-24.pdf#page=80)
and [vol. 3, §5.3](https://cdrdv2-public.intel.com/812391/325384-sdm-vol-3abcd.pdf#page=169).

The reference observations came from the licensed HIEW 8.63 executable on
an x64 Windows Server Core console in a Hyper-V VM. All inspected files were
generated data and were opened for disassembly only. The corpus records the
Intel source assembled by LLVM MC 23.1.6. To regenerate a raw stream for a given
mode, prepend `.intel_syntax noprefix`, `.text`, and `.code16`, `.code32`,
or `.code64` to that mode's source column. Assemble with
`llvm-mc -triple=x86_64 -filetype=obj` and extract `.text` with
`llvm-objcopy --only-section=.text -O binary`. For the 16-bit and 32/64-bit
corpora, assemble each source line independently and pad it to 16 bytes with
`90`. Copy the explicit input bytes for hand-encoded rows, which have a
`-` in the portable-text column. Test each group and mode as a separate raw
file at the offsets in its rows.

The [HIEW author's release VIII overview](https://www.hiew.ru/) advertises
x86-64 disassembly and AVX. The [8.63 release announcement](https://eugenys.blogspot.com/2018/01/863.html)
lists release changes without enumerating the x86 families. The table records
the observed 8.63 profile and the portable iced-x86 1.22.0 behavior supported
by the fixtures. Code and data references and textual assembly have their own
capability entries in the [compatibility ledger](compatibility-status.md).

| Family | Representative fixture | Adapter modes exercised | HIEW 8.63 observations |
| --- | --- | --- | --- |
| Integer and addressing | `mov`, segment overrides, scaled index, RIP/EIP-relative memory | 16/32/64 | Decoded in all three modes on the applicable samples. |
| Scalar shifts and rotates | Group 2 register and memory forms with implicit one, CL, and immediate counts | 16/32/64 | `/4` shows `shl`, `/6` shows `sal`, and memory forms retain their encoded widths and segment prefixes. |
| Cache hints and multibyte NOP | `0F 0D`, `0F 18`, and `0F 19` through `0F 1F` | 16/32/64 | Prefetch and NOP use one r/m operand. The sampled `0F 18` register forms consume ModR/M and report `#UD`. |
| Legacy-only and implicit operands | `pusha`, `rep movsb`, `cmovz` | 16/32/64 | `60` is `pusha` in 16-bit mode, `pushad` in 32-bit mode, and `#UD(64)` in 64-bit mode. Conditional move samples decoded in 16-bit mode. [String instructions](../tests/fixtures/x86-string-hiew-8.63.tsv), port input and output, and `xlat` show no operands in the three modes. |
| x87 | D8–DF register and memory forms and `fwait` sequences | 16/32/64 | All register ModR/M bytes, two memory address forms for each selector, and selected prefixes are covered. HIEW joins `9B` with the sampled adjacent no-wait forms of `fstenv`, `fstcw`, `fclex`, `finit`, `fsave`, and `fstsw`. |
| System and protected-mode instructions | Descriptor and control-register access, `cpuid`, `rdtscp`, VMX, SVM, XSAVE, XRSTOR, and fences | 16/32/64 | The 0F 01 and 0F AE register selectors, representative memory operands, and selected prefixes have recorded boundaries and cells. SYSCALL, SYSRET, and SWAPGS show mode diagnostics in 16/32. |
| Special-register transfers | Control, debug, and historical test registers, plus reserved `0F 25` | 16/32/64 | Register names, ignored ModR/M mode bits, and exact reserved and LOCK boundaries. |
| Translation invalidation | INVEPT, INVVPID, and INVPCID with memory and register encodings | 16/32/64 | INVEPT and INVVPID require the `66` prefix and a memory descriptor. INVPCID displays an opcode-only rejection. |
| MMX and 3DNow! | `paddb`, all 256 trailing 3DNow! selector bytes and representative memory/prefix forms | 16/32/64 | MMX and all 24 defined 3DNow! selectors decode. The other selectors show `#3D` with the full instruction bytes and operands. |
| SSE through SSE4.2 and SSE4a | `movaps`, `paddq`, `haddps`, `pabsb`, `pmulld`, `pcmpistri`, `extrq`, `insertq` | 16/32/64 | Selected forms and both EXTRQ forms decode. Dedicated matrices cover SSSE3 and SSE4.1 immediate and register maps, PCMPGTQ, and the shared VMX and SSE4a opcodes. INSERTQ stops at its opcode. |
| POPCNT, AES-NI, PCLMULQDQ | `popcnt`, all six legacy AES-NI opcodes, and `pclmulqdq` | 16/32/64 | Legal sampled forms decode in all three modes. Prefix rejections for legacy AES and PCLMULQDQ stop before ModR/M. |
| AVX | 128/256-bit arithmetic, moves, comparisons, conversions, permutations, masked stores, and immediate controls | 16/32/64 | Sampled forms decode in 32/64. The 16-bit VEX inputs show legacy opcode diagnostics. Broadcasts valid in AVX2 with a register source show `#UD(mod)`. |
| FMA3 | All FMA3 mnemonics with register and memory forms | 16/32/64 | Valid forms decode in 32/64. In 16-bit mode the VEX start uses legacy decoding. |
| Group 9 | `rdrand`, `rdseed`, `cmpxchg8b`, `cmpxchg16b`, and VMX pointer operations | 16/32/64 | The `0F C7` selector matrix records prefix precedence and opcode-only rejection boundaries. |
| AVX2 | `vpxor ymm`, `vpaddd ymm`, `vpshufb ymm`, `vperm2i128`, `vpbroadcastd` | 32/64 | The first three forms show `#UD(vex.L)`, as do the sampled legal YMM packed shifts. The other forms show `#UD`. Each row stops at the opcode. |
| BMI1 and BMI2 | `tzcnt`, `andn`, `bzhi`, `pext`, `pdep`, `bextr`, `blsi`, `blsmsk`, `blsr`, `rorx`, `mulx` | 16/32/64 | HIEW displays TZCNT as BSF. In 32/64 the tested VEX forms stop at the opcode with `#UD`. |
| F16C and FMA4 | `vcvtph2ps`, `vcvtps2ph`, `vfmaddps` | 16/32/64 | In 32/64 the tested 128- and 256-bit forms stop at the opcode with `#UD`. Portable Decode accepts the full encodings. |
| Intel SHA extensions | All four SHA-1 and three SHA-256 mnemonics, with register and memory forms | 16/32/64 | HIEW stops before ModR/M. Plain forms show `#UD` and the LOCK forms show `#UD(lock)`. Portable Decode accepts the full architectural encodings. |
| CRC32 and MOVBE | Both shared opcode selectors, register and memory operands, and legacy and REX prefixes | 16/32/64 | HIEW reports opcode-only prefix and MOVBE register rejections. CRC32 memory operands carry the `b,`, `w,`, `d,`, or `q,` size marker. |
| Transactional instructions | XABORT, XBEGIN, XEND, XTEST and neighboring immediate MOV selectors | 16/32/64 | HIEW rejects the transactional encodings. Portable Decode consumes the whole instruction and reports the XBEGIN abort target. |
| XOP | Vector selection, comparison, rotation, shift and multiply, plus immediate BEXTR | 16/32/64 boundary probes and 32/64 portable cases | HIEW interprets the sampled bytes through the legacy POP selector. Reserved selectors stop at the selector byte. |
| ADX and neighboring `0F 38 F6` encodings | ADCX, ADOX, WRSSD and prefix variants | 16/32/64 boundary probes and 32/64 portable cases | HIEW stops before ModR/M and reports active LOCK on the opcode row. |
| FSGSBASE and PKU | All four base-register forms, RDPKRU and WRPKRU, plus adjacent selectors | 16/32/64 boundary probes and applicable portable cases | HIEW rejects the sampled register forms after ModR/M. Legacy `0F AE` memory forms retain their own operand boundaries. |
| AVX-512F | masked and zeroing `vaddps` | 32/64 | HIEW displays `62 #UD(mod)` in 32-bit mode and `62 #UD(64)` in 64-bit mode. The portable adapter decodes the full EVEX instruction. |
| Scalar extensions | `lzcnt`, `rdseed`, `movbe`, `clflushopt` | 32/64 | LZCNT, RDSEED, and MOVBE decoded. CLFLUSHOPT displays as CLFLUSH. |

The table is the frozen HIEW 8.63 instruction-family inventory for #211.
Each required family has positive rows, rejection or mode controls where
applicable, and an exact mode disposition. The profile does not claim that
every possible byte string is a distinct reference observation; selector
matrices below exhaust the finite fields whose boundaries affect row length,
recovery, or operand text. The locations and byte spans behind the licensed
observations are recorded in the
[general Windows evidence](evidence/hiew-8.63-windows-x86-coverage.json),
[16-bit Windows evidence](evidence/hiew-8.63-windows-x86-16.json), and
[32/64-bit Windows evidence](evidence/hiew-8.63-windows-x86-32-64.json).

Any instruction exposed by pinned iced-x86 1.22.0 but absent from the table
has one explicit disposition: it is an additive portable Decode form, not a
HIEW 8.63 compatibility claim. This includes MPX, SGX, CET, GFNI, VAES,
VPCLMULQDQ, AVX-512 subsets beyond the recorded lead-byte boundary, WAITPKG,
CLDEMOTE, MOVDIRI/MOVDIR64B, ENQCMD/ENQCMDS, SERIALIZE, UINTR, AMX, and APX.
Valid portable forms may decode; the interactive 8.63 profile retains only
its measured boundaries. Unknown, unsupported, or invalid forms keep their
raw bytes and make bounded forward progress. A future pinned-backend upgrade
must add a required-family row or retain this portable-only disposition.

This inventory closes the mandatory x86 Decode scope of
[#211](https://github.com/stokaro/hiewbie/issues/211). It leaves assembly,
semantic search, and the broader whole-ISA roadmap in their own requirements.

The native viewport has tests for the observed segmented and split memory
operands, encoded displacement widths, scaled indexes, x87 operands, repeat
and lock prefixes, conditional-move mnemonics, and vector selectors. The
Windows comparisons matched 42 original corpus rows, 93 later rows across
16-bit and 32-bit views, and all 181 selected rows in the 32/64-bit corpus.
Headless output uses the adapter's Intel syntax. Exact graphical cell styling
outside the recorded rows remains a UI parity concern, not a missing decoder
family.

[Mapped operand observations](evidence/hiew-8.63-windows-x86-operands.json)
cover numbered memory and literal references, a file-backed indirect slot,
and return from Hex to Decode. The original used separate numbers for a
memory operand and a direct branch that shared the same address.

Complete, unambiguous legacy opcodes rejected in long mode have an
`InvalidForMode` status. Interactive 16-bit Decode interprets C4, C5, and
62 as LES, LDS, and BOUND. In their register-only ModR/M forms the row contains
the legacy prefixes and opcode, displays `#UD(mod)` or `#UD(lock)`, and leaves
the ModR/M byte for the next row. Instruction movement and aligned F6 scans
use that same boundary. In 32- and 64-bit windows the profile models the
observed VEX prefix errors and opcode rejections, legacy POP group rejections,
EVEX lead-byte diagnostics, and selected system-opcode boundaries. The sampled
F3-prefixed forms of FXSAVE, FXRSTOR, LDMXCSR, and STMXCSR use the legacy
mnemonic and the full encoded length for addressing. The sampled XSAVE and
XRSTOR forms consume the complete memory operand and show `#UD()`.
The portable adapter interprets valid modern encodings using iced-x86.

### Opcode sweep

The [opcode corpus](../tests/fixtures/x86-opcodes-hiew-8.63.tsv) captures 7,639
rows of licensed HIEW 8.63 at 100×120 on the Windows console, 3,719 in 32-bit
and 3,920 in 64-bit Decode. A generated PE image holds each one-byte and
two-byte opcode in its own 16-byte slot, padded with NOPs. Every opcode has a
register and a memory form. The one-byte map is also captured with `66`, and
with REX.W in 64-bit mode, where all rows but those of `8C` and `8E` have a
register operand. The two-byte map is captured with `66`, `F2` and
`F3`. The selectors of the ModR/M groups, all segment fields of `8C` and `8E`, the
register forms of `0F 01` and LOCK before undefined opcodes are
included. The core test compares the byte span and the whole text of each row.

The interactive profile follows these observations:

- Conditions are `jc`, `jnc`, `jz`, `jnz`, and the same suffixes for `setcc`
  and `cmovcc`. `D6` is `setalc`. The assembler accepts these names and the
  usual aliases.
- An undefined opcode is `#UD`. The row holds the prefixes and the whole
  opcode, two bytes for `0F xx` and three for `0F 38 xx` and `0F 3A xx`. UD0 and
  the VIA PadLock groups `0F A6` and `0F A7` are `#UD` as well. An opcode that
  64-bit mode removed is `#UD(64)`.
- A register in the place of a required memory operand is `#UD(mod)` for LEA,
  LSS, LFS, LGS and MOVNTI, and in x86-32 for BOUND. Other instructions show plain
  `#UD`: MOVNTPS, MOVNTPD, MOVNTQ, MOVNTDQ, LDDQU, CMPXCHG8B, the far forms of
  CALL and JMP, and the memory forms of MOVLPS, MOVHPS, MOVLPD and MOVHPD.
- A move into CS, or with a segment register that does not exist, is `#UD(reg)`. The
  row holds the whole instruction, with the bytes of a memory operand.
- With an active LOCK an undefined opcode is `#UD(lock)`, and the row ends before
  ModR/M. `F2` or `F3` behind the LOCK makes it `#UD` again.
- At the end of a file the missing bytes count as zeros, so `0F 04` is one `#UD`
  row there and `0F BA` too.
- A prefix that changes nothing has no name in the row: the operand size of a
  stack operation or a return, BND or a repeat before a branch or a return, and
  the hints `2E` and `3E` of a conditional branch. The same is true for several
  of them before one instruction. `66 90` and `F2 90` are `nop`, and `F3 0F 09` is `wbinvd`.
- GETSEC, EMMS and MOVNTI ignore `66`, `F2` and `F3`. PMOVMSKB, MASKMOVQ,
  MOVDQ2Q and MOVQ2DQ read a memory ModR/M as a register.
- LAR and LSL show a 16-bit selector register. A move to a segment register
  shows the encoded width of its source. The port of OUT has the same character
  comment as the port of IN.

Portable disassembly keeps the iced-x86 names and rejections. An opcode that it
rejects has the mark of Code on a row of one byte.

Three groups of the 64-bit rows differ on purpose, and the core test checks
that they still do:

| Bytes | HIEW 8.63 | hiewbie | Reason |
| --- | --- | --- | --- |
| `66 E8`, `66 E9`, `66 0F 80`–`66 0F 8F` | 16-bit displacement | 32-bit displacement | Intel processors ignore the prefix here. [Intel JMP instruction semantics](https://cdrdv2-public.intel.com/868140/253666-089-sdm-vol-2a.pdf#page=614). AMD processors use 16 bits, as [an AMD engineer explains](https://lkml.indiana.edu/hypermail/linux/kernel/0402.3/0758.html) |
| `63` without REX.W | `movsxd rax,ecx` | `movsxd eax,ecx` | Without REX.W the destination has 32 bits, or 16 with `66`. |
| `48 E5`, `48 E7`, `48 ED`, `48 EF` | `in rax,dx` | `in eax,dx` | Port input and output have no 64-bit form. |

### x87 boundaries and operands

The [opcode corpus](../tests/fixtures/x87-opcodes-hiew-8.63.tsv) captures 1,968
rows in the three x86 views of licensed HIEW 8.63 at 100×58 on the Windows
console. Each view covers all 512 register ModR/M bytes for the eight escapes,
128 memory cases (each selector with and without a displacement), and 16
prefix cases. Each file group uses the recorded offset, input bytes, and NOP
padding to fill each 16-byte slot. Rejected selectors consume the opcode and
ModR/M and leave any displacement for the following row. The sampled
LOCK-prefixed rejections stop at the opcode and leave ModR/M. A valid memory
form missing part of its address is still truncated. Aligned F6 uses the same
boundaries and rejects reference metadata from invalid rows.
The original shows `#UD` for `DB E4` in all three views. The portable decoder
retains the historical `fnsetpm` interpretation.

HIEW uses short `w`, `d`, `q`, and `t` width labels for the applicable memory
operands, omits implicit stack operands where observed, and shows both
registers for the sampled stack-pop arithmetic. Names such as `fstp1` and
`fcomp5` describe the observed HIEW spelling of alternate encodings. The
[opt-in CPU catalog](cpu-encodings.md) independently qualifies reserved
interpretations and errata for [#181](https://github.com/stokaro/hiewbie/issues/181).

The [WAIT corpus](../tests/fixtures/x87-wait-hiew-8.63.tsv) captures 54 rows
in the three x86 views of licensed HIEW 8.63 at 100×58 on the Windows console.
Each input is a hand-encoded sequence padded to 16 bytes with NOPs. The native
viewport test compares the first row's bytes and instruction cells. WAIT can
join both the memory and AX forms of `fstsw`. A prefix before the following
x87 opcode, another WAIT, or an unrelated opcode leaves WAIT on its own row.
A truncated following instruction also leaves WAIT intact. The core reference
test checks the combined byte span and the RIP-relative slot address. The
portable profile decodes WAIT on its own and reports the slot reference at the
following instruction.

Native and WASM replay check both corpora for exact byte spans, decode status,
and the absence of branch targets. The native TUI compares opcode and
instruction cells against the recorded Windows reference.

### ModR/M opcode groups

The [group corpus](../tests/fixtures/x86-groups-hiew-8.63.tsv) captures 464
rows across the three x86 views of licensed HIEW 8.63 at 100×58 on
Windows Server Core. It includes valid near and far group forms as
length controls. For POP, immediate MOV, INC/DEC, the FF group, and
immediate bit tests, the observed reserved selectors consume the opcode
and ModR/M. Subsequent SIB, displacement, and immediate bytes remain
available for decoding on the next row. With an active LOCK prefix,
the row stops at the opcode and displays `#UD(lock)`. In the mixed
prefix samples, the last LOCK or REP prefix determines the result.
[Architectural opcode groups](https://cdrdv2-public.intel.com/929356/334569-093-sdm-vol-2d.pdf#page=176)

The interactive adapter checks the same boundaries in Decode and aligned
F6. Rejected rows do not emit branch or operand references. The regression
`FE F3 EB 02` finds the branch at byte two, after the rejected
`FE F3`. Portable disassembly retains the iced-x86 decoding of XABORT and
XBEGIN. Paired Windows terminal captures matched all 117 sampled byte
boundaries and all 106 rejection texts. The corpus stores sanitized row
addresses, bytes, and observed text.

### Scalar shift and rotate selectors

The [Group 2 corpus](../tests/fixtures/x86-group-two-hiew-8.63.tsv) contains
504 rows from licensed HIEW 8.63 in a 100×120 Windows Server Core console.
It covers C0, C1, and D0–D3 with every selector, both register and memory
operands, and representative operand-size, address-size, REX, LOCK, REP,
and segment prefixes. `/4` renders `shl` and `/6` renders `sal`. Scalar
memory operands display a `b,`, `w,`, `d,`, or `q,` size marker. All six
explicit segment names remain visible, including the default `ss` or `ds`
when explicitly encoded and the overrides ignored in long mode. The portable profile uses iced-x86's `shl` spelling for both selectors.
[Intel shift instruction reference](https://cdrdv2-public.intel.com/874240/325462-090-sdm-vol-1-2abcd-3abcd-4.pdf#page=1888).

The initial Windows comparison found 253 instruction-text differences and
no differences in the consumed bytes. The updated build matched all 504
rows in opcode span, instruction text, and nonblank instruction colors.
Shared native and WASM replay check the opcode spans and profile-specific
names. For an `EB` inside a shift's
displacement, aligned F6 finds the later jump to the same target. Bytewise
F6 can also start inside the displacement. Native terminal tests check the
reference's operand text and opcode spans.

### Transactional instructions

The [transaction corpus](../tests/fixtures/x86-rtm-hiew-8.63.tsv) contains
40 synthetic encodings, including single operand-size, repeat, and LOCK
prefixes and neighboring immediate MOV selectors. The paired 100×120
Windows x64 run matched all 120 rows across 16-, 32-, and 64-bit Decode,
including the byte span, instruction text, and nonblank cell colors.

HIEW rejects XABORT and XBEGIN through the C6 and C7 groups, and rejects
XEND and XTEST through the 0F 01 group. Portable tests exercise all four
instructions and check the architectural XBEGIN relative abort target.
[Intel instruction reference](https://cdrdv2-public.intel.com/929356/334569-093-sdm-vol-2d.pdf#page=37)

### XOP, ADX, FSGSBASE, and PKU boundaries

The [extension corpus](../tests/fixtures/x86-extension-boundaries-hiew-8.63.tsv)
records 519 rows across 16-, 32-, and 64-bit Decode on the licensed Windows
x64 console. It separates XOP maps 8, 9, and A from the adjacent POP encodings
and checks register, memory, and reserved selector forms. Independently
assembled operands use LLVM MC 23.1.6. The portable tests check legal examples,
the exact encoded spans, and truncated tails.

The HIEW profile stops at `0F 38 F6` before decoding the operand. The
prefixed `0F AE` memory cases retain segment and address-size prefixes and
any final REX. The sampled prefixed XSAVE and XRSTOR forms consume the
complete memory operand and report `#UD()`. Code and aligned F6 share
these boundaries. The bytewise scan can report a branch beginning inside
an operand, as shown by a displacement that contains short-branch bytes.
In 64-bit Decode, a REX followed by another prefix terminates the sampled
row at that second prefix. Portable Decode keeps the architecture's decoding.
[AMD64 instruction encoding](https://www.amd.com/content/dam/amd/en/documents/processor-tech-docs/programmer-references/24594.pdf#page=73) ·
[Intel instruction reference](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html)

### System instruction selectors

The [system corpus](../tests/fixtures/x86-system-hiew-8.63.tsv) captures 672
rows for 224 synthetic byte sequences at 100×58 in licensed HIEW 8.63 on
Windows Server Core. In each mode it covers all register ModR/M bytes for
`0F 01` and `0F AE`, two displaced memory cases per selector, and 16 register
cases per prefix `66`, `F0`, `F2`, and `F3`. Recreate each input by padding
the recorded bytes with NOPs to its 16-byte slot. LLVM MC 23.1.6 independently
confirmed the sampled SGDT, FXSAVE, XSAVE, VMCALL, VMRUN, INVLPGA, and
canonical fence encodings.

HIEW displays the sampled SVM instructions with implicit operands and the
register fence names for every low three-bit value. The sampled `66`, `F2`,
and `F3` fence forms retain their prefixes in the displayed bytes. The
portable profile still decodes `66 0F AE F0` as `tpause eax`. The table
records HIEW boundaries and spelling. Processor-specific instruction
semantics and applicability are tracked in [#181](https://github.com/stokaro/hiewbie/issues/181).
[Architectural opcode groups](https://cdrdv2-public.intel.com/782163/334569-sdm-vol-2d.pdf#page=172)

The observed invalid selectors consume ModR/M and leave any displacement
available to the next row. Sampled LOCK rows stop before ModR/M. The Decode
and aligned F6 regression checks a branch starting at the first unconsumed
byte of `0F AE /6`. A valid XRSTOR memory operand missing its displacement
still reports truncation. Native tests compare the observed bytes and
instruction cells and the shared corpus checks byte spans, diagnostics,
and the absence of reference metadata on rejected rows. Paired x64 Windows
console captures matched all 672 rows in opcode cells, instruction text, and
nonblank cell styles.

### Translation invalidation

The [invalidation corpus](../tests/fixtures/x86-invalidation-hiew-8.63.tsv)
covers 66 generated inputs and 198 Windows console rows in the three
Decode modes. Twelve positive inputs come from LLVM MC 23.1.6 using
`-triple=x86_64` and the recorded `.code16`, `.code32`, or `.code64`
directive. The other inputs are explicit prefix and ModR/M controls.
The input files use 24-byte NOP-padded slots. The paired Windows Server
Core 2022 x64 console comparison at 100×120 matched bytes, instruction
cells, and nonblank cell colors in all 198 rows. The baseline differed on
87 rows.

HIEW recognizes memory forms of INVEPT and INVVPID with a `66` prefix.
An active LOCK prefix produces `#UD(lock)`. A repetition prefix or
missing `66` produces `#UD`. Otherwise, a register ModR/M gives
`#UD(mod)`. The rejected rows stop at the opcode, so the ModR/M byte can
start the next instruction. INVPCID uses the same opcode boundary with
`#UD` or `#UD(lock)` even for otherwise valid operands.
The native viewport reproduces the signed spelling for the measured
negative RIP- and EIP-relative descriptor addresses. The portable decoder
accepts all three architectural memory forms and retains checked operand
addresses. Shared native and WASM replay also verifies a direct branch after
a rejected row, aligned F6, available PC-relative references, and portable
truncation.
[Intel instruction set reference](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html)

### Special-register transfers

The [register transfer corpus](../tests/fixtures/x86-special-registers-hiew-8.63.tsv)
captures 441 rows from 147 synthetic inputs in licensed HIEW 8.63 on a
Windows Server Core x64 console at 100×120. The `input` column gives each
sequence. Pad it with `90` to 24 bytes at its recorded offset in each
seven-sequence file. LLVM MC 23.1.6 independently confirmed the canonical
CR0, CR4, CR8, DR0, and DR7 operand selections.

The six read and write opcodes consume one ModR/M byte. The sampled
memory-shaped ModR/M values still choose a general-purpose register and
leave the next byte available to Decode and aligned F6. Active LOCK
ends the row before ModR/M, with a legacy-mode exception for the control
register forms that select CR8. The reserved `0F 25` row ends at its
opcode, including with LOCK. In 64-bit Decode, REX.B extends the general
register and REX.R extends the control selector. The observed debug and
test register names use the low three selector bits.

hiewbie preserves the observed operands and marks reserved control
selectors and extended debug encodings invalid. It marks test-register
rows invalid for 64-bit mode. TR3–TR5 are qualified for the historical
i486 instruction set and TR6–TR7 also appear in the 80386 instruction
set. CPU-specific availability, privilege, and DR4/DR5 alias selection
depend on the processor and its runtime state. The portable iced-x86
profile keeps its original rules. Shared native and WASM tests check
operand spelling, missing ModR/M bytes, and exact F6 source offsets.
[Intel instruction reference](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html) ·
[Intel 80386 reference](https://pdos.csail.mit.edu/6.828/2005/readings/i386/MOVRS.htm) ·
[Intel486 register reference](https://bitsavers.trailing-edge.com/components/intel/80486/241731-002_Intel486_Microprocessors_and_Related_Products_Jan95.pdf#page=84) ·
[AMD LOCK and CR8](https://www.amd.com/content/dam/amd/en/documents/processor-tech-docs/programmer-references/24594.pdf)

### Cache hints and multibyte NOP

The [hint corpus](../tests/fixtures/x86-hints-hiew-8.63.tsv) captures 324
licensed Windows HIEW rows. It covers every ModR/M selector for `0F 0D`,
`0F 18`, and `0F 1F`, with register and displaced memory operands,
sampled prefix combinations, and absolute and RIP-relative addresses.
The sampled `0F 19` through `0F 1E` neighbors also preserve one r/m operand.
LLVM MC 23.1.6 confirms the portable PREFETCHW, PREFETCHNTA, PREFETCHT0/T1/T2,
NOP, and ENDBR64 control encodings.

The HIEW profile displays `0F 0D` as `prefetch` for every tested selector.
`0F 18` memory selectors `/0` through `/3` keep their SSE hint names, and
`/4` through `/7` display `nop`. The unprefixed `0F 18` register forms
consume ModR/M and report `#UD`. Sampled active LOCK forms stop at the
opcode so aligned Decode and F6 can start a row at ModR/M. A generated
PE32+ image in the original showed F6 finding the encoded RIP-relative
operand for both Prefetch and NOP, then Ctrl+F6 finding the following direct
branch. Portable Decode retains the decoder's separate instruction names,
including `prefetchw` and `endbr64`.
[AMD64 instruction reference](https://www.amd.com/content/dam/amd/en/documents/processor-tech-docs/programmer-references/24594.pdf) ·
[Intel instruction reference](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html).

### Group 9 system and random-number selectors

The [Group 9 corpus](../tests/fixtures/x86-group-nine-hiew-8.63.tsv)
contains 259 synthetic inputs and 777 licensed HIEW 8.63 rows across the
16-, 32-, and 64-bit Decode views. It exercises all eight `0F C7`
selectors with register operands and all three memory ModR/M classes. It
also covers operand-size, LOCK, repeat, and REX prefixes, their priority
in selected combinations, and RIP-relative memory operands. Each input
occupies one 24-byte slot padded with `90`.
[Intel Group 9 selector table](https://cdrdv2-public.intel.com/929356/334569-093-sdm-vol-2d.pdf#page=176)

The paired 100×120 Windows Server Core x64 console run matched all 777
rows on displayed bytes, instruction text, and foreground and background
colors of nonblank byte and instruction cells. The baseline differed on
475 rows.

In the observed HIEW profile, invalid selectors stop at the two opcode
bytes, with LOCK reporting `#UD(lock)` where applicable. Register `/6`
and `/7` use RDRAND and RDSEED. The memory forms include CMPXCHG8B,
CMPXCHG16B, VMXON, VMCLEAR, VMPTRLD, and VMPTRST. The decoder uses only
the effective prefixes for each form and preserves the original instruction
span. Portable decoding keeps the architectural interpretation of RDPID,
XRSTORS, XSAVEC, and XSAVES.

Aligned F6 finds a branch starting at the first unconsumed byte after a
rejected group entry. The shared core verifies the full RIP-relative span
when ignored prefixes precede VMPTRST and declines a static reference when
an FS base is required. Native and WASM replay check the recorded spans and
portable controls. The native terminal snapshot checks the displayed bytes
and instruction cells.

### CRC32 and MOVBE shared opcodes

The [CRC32 and MOVBE corpus](../tests/fixtures/x86-crc-movbe-hiew-8.63.tsv)
records 230 rows from generated 12-byte NOP-padded slots in the licensed
HIEW 8.63 Windows x64 console. It covers both `0F 38 F0` and `0F 38 F1`,
prefix order, register selection, and memory address widths. One 32-bit
slot start fell inside the preceding instruction and produced no independent
row.

The HIEW profile uses effective `F2` for CRC32. Effective LOCK or `F3`
stops before ModR/M, as does a register-only MOVBE. Native Decode uses
the measured CRC32 memory size markers and signed long-mode addresses.
HIEW displays a word MOVBE operand when `66` precedes `REX.W`. Portable
decoding keeps the architectural quadword form and the checked CRC32
RIP-relative target. Shared tests cover truncation and the aligned F6
branch immediately following a rejected MOVBE opcode.
[Intel CRC32 reference][Intel CRC32], [Intel MOVBE reference][Intel MOVBE].

[Intel CRC32]: https://cdrdv2-public.intel.com/671110/325383-sdm-vol-2abcd.pdf#page=371
[Intel MOVBE]: https://cdrdv2-public.intel.com/671110/325383-sdm-vol-2abcd.pdf#page=787

### SSE4a and VMX shared opcodes

The [SSE4a and VMX corpus](../tests/fixtures/x86-sse4a-vmx-hiew-8.63.tsv)
records 381 licensed HIEW 8.63 Windows x64 rows across the 16-, 32-, and
64-bit views. Each input starts a 16-byte NOP-padded slot. The matrix covers
`0F 78` and `0F 79` with register and displaced memory operands,
prefix combinations, extended registers, and immediate display.

Plain VMREAD and VMWRITE consume the encoded ModR/M and address. Effective
LOCK, F2, and F3 stop before ModR/M. The diagnostic is `#UD(lock)` for LOCK
and `#UD` for F2 or F3. With `66` alone or with address and register
prefixes, HIEW treats both EXTRQ forms as register operands regardless of
the ModR/M addressing bits. The immediate form also ignores its group
selector and reads the two bytes immediately following ModR/M. Decode displays
both immediates and annotates the first byte at or above `20h` with its PC glyph.

Portable decoding retains the architectural EXTRQ and INSERTQ encodings
and RIP-relative VMREAD metadata. The aligned F6 fixture finds a branch
after a complete HIEW EXTRQ row. Bytewise F6 also considers an alternate
branch starting within its immediate bytes.
[AMD SSE4a instruction reference](https://www.amd.com/content/dam/amd/en/documents/processor-tech-docs/programmer-references/26568.pdf#page=182) ·
[Intel VMX opcode table](https://www.intel.com/content/dam/www/public/us/en/documents/manuals/64-ia-32-architectures-software-developers-manual.pdf#page=795).

### Legacy SSSE3 packed operations and SSE4.1 immediates

The [legacy SSE corpus](../tests/fixtures/x86-sse-legacy-controls-hiew-8.63.tsv)
records 963 rows from 321 generated encodings in all three Decode modes on
a 100×120 licensed HIEW 8.63 Windows x64 console. The inputs start 16-byte
NOP-padded slots. The matrix
covers the SSSE3 packed `0F 38` selectors `00–0B` and `1C–1E`, both widths
of `PALIGNR`, and the four rounding forms, `DPPS`, `DPPD`, and `MPSADBW`.
It includes register and memory forms, displaced and relative addresses,
and selected address-size and REX prefixes.

An active LOCK or repeat prefix stops the HIEW row before ModR/M. LOCK
shows `#UD(lock)` and repeat shows `#UD`, including the sampled combinations
with `66` in either order. The rounding, dot-product, and sum-of-differences
forms also stop at the opcode without `66`. `PALIGNR` and the SSSE3 packed
forms select MMX without `66` and XMM with it. Decode displays the encoded
immediate width and the observed signed short values. The shared regression
checks that aligned F6 can start at the byte after a rejected `ROUNDPS`
opcode in all three modes. Twelve LLVM-assembled portable controls verify
instruction lengths and truncated results, with independent RIP-relative
memory targets for `ROUNDSS` and `PABSD`.
[Intel instruction set reference](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html).

### Legacy SSE4.1 register map, PCMPGTQ, and AES-NI

The [legacy SIMD corpus](../tests/fixtures/x86-sse-map-hiew-8.63.tsv)
records 1,296 licensed HIEW 8.63 rows across all three x86 modes. It covers
SSE4.1 variable blends, PTEST, signed and unsigned widening moves, the
integer comparisons and min/max forms, products, packing, PHMINPOSUW,
and MOVNTDQA. It also covers SSE4.2 PCMPGTQ, the six legacy AES-NI opcodes,
and PCLMULQDQ. There are 432 NOP-padded slots per mode, including
register, memory, address-size, REX, repeated-prefix and prefix-order cases.
LLVM MC 23.1.6 reassembled 75 architectural register and memory forms
byte for byte.
[Intel SSE4.1 encodings](https://www.intel.com/content/dam/develop/external/us/en/documents/d9156103-705230.pdf#page=181) ·
[Intel AESENC encodings](https://cdrdv2-public.intel.com/835781/325462-sdm-vol-1-2abcd-3abcd-4.pdf#page=655)

In the compatibility profile these opcodes stop before ModR/M when
66 is absent or a repeat or LOCK prefix is active. The diagnostic is
`#UD(lock)` for active LOCK and `#UD` for other tested prefix failures.
The aligned reference scan can find an instruction beginning at the
unconsumed byte.

The compatibility profile displays the sampled register-only MOVNTDQA
rows with their XMM selectors and no address operand. Architectural
MOVNTDQA requires a memory source. Long-mode memory rows retain the
observed CS spelling without adding a segment base to reference addresses.
The shared fixtures verify opcode spans, truncated portable instructions,
and checked RIP-relative addresses. The native terminal test compares all
captured instruction cells.
[Intel MOVNTDQA](https://cdrdv2-public.intel.com/858447/253667-088-sdm-vol-2b.pdf#page=99)

### SHA opcode boundaries

The [SHA corpus](../tests/fixtures/x86-sha-hiew-8.63.tsv) contains 132
synthetic encodings and 396 observed rows in the 16-, 32-, and 64-bit
Decode views of licensed HIEW 8.63 on a 100×120 Windows x64 console.
It covers all seven Intel SHA instructions, four adjacent selectors,
register and displacement memory forms, and single `66`, `67`, `F2`,
`F3`, and `F0` prefixes. Each sequence uses a 24-byte NOP-padded slot.
[The Intel SHA encoding table](https://www.intel.com/content/dam/develop/external/us/en/documents/intel-sha-extensions-white-paper-402097.pdf#page=6)
identifies the seven architectural forms.

HIEW retains the prefixes and stops after the three opcode bytes. The
following ModR/M, displacement, and SHA1RNDS4 immediate remain available
for resynchronization. An active LOCK shows `#UD(lock)`. The unprefixed
SHA forms have separate portable tests for full instruction length,
mnemonic, and truncation. Aligned F6 uses the compatibility boundary and
can find a branch starting at the first unconsumed byte.

### Segment prefixes

The [segment prefix corpus](../tests/fixtures/x86-segment-prefixes-hiew-8.63.tsv)
has 623 rows of licensed HIEW 8.63 in the three x86 modes. It covers the six
prefixes with moves, arithmetic, near and far branches through memory, multibyte
NOP, SSE and x87 operands, and each prefix in front of an instruction without a
memory operand.

HIEW writes every stored segment prefix in front of the memory operand. This
includes the default segment, as in `mov ax,ds:[bx]`, and a prefix that long mode
ignores, as in `nop cs:[rax][rax][0]`. String instructions, XLAT, and
instructions without a memory operand show no segment. HIEW gives no name to
prefix 3E in front of an indirect branch, which the portable text calls `notrack`.
The compatibility profile does the same. The assembler gives the same bytes back for such a row.

### Scalar immediate display

The [immediate corpus](../tests/fixtures/x86-immediates-hiew-8.63.tsv)
records 234 rows from licensed HIEW 8.63 at 100×58. The scalar ADD, OR,
ADC, SBB, AND, SUB, XOR, CMP, PUSH, IMUL, MOV, and TEST forms use the
encoded immediate width. HIEW prints values from −9 through 9 in decimal.
Other values use the field width in hexadecimal. An eight-byte field with
a zero high dword uses the 32-bit spelling. Wider values show two groups
of eight hex digits. A split value beginning with A–F uses
`ColorCodeName`. Other immediate cells use `ColorCodeNumber`.
The character annotation reads the encoded bytes
from most to least significant using the PC glyph table. Operand-size
prefixes on the sampled PUSH rows affect decoding and stay in the opcode
cells.

Paired Windows terminal captures matched the byte boundaries, text, and
colors of all 234 corpus rows and 50 additional wide immediate rows.
The additional probes included `ColorCodeName` and `ColorCodeNumber`
overrides. The macOS PTY check covered imm8, PUSH, and imm32.
The portable instruction text, decoded value and address metadata remain
the architectural interpretation of the instruction. A checked mapped
address retains the address display and navigation behavior.

### LOCK prefixes

The registered Windows replay exercised 44 raw slots in each of 16-, 32-,
and 64-bit Decode at 100×35. Each slot contains an explicit encoding
followed by `90` padding to 16 bytes. For the sampled disallowed LOCK
forms, HIEW shows `#UD(lock)` through the opcode, including its legacy
escape bytes. For example, `F0 91` uses both bytes, `F0 83 C0 01` leaves
`C0` for the next row, and `F0 0F 38 F0 08` leaves `08` for the next row.
The ADD and CMPXCHG memory-destination controls retain their full lengths.

The later LOCK or REP prefix determines the visible operation in the tested
mixed-prefix forms. `F0 F3 90` displays PAUSE, and `F0 F2 90` displays NOP.
The sampled HLE encodings display the LOCK mnemonic with their original
bytes. Ordinary disassembly retains iced-x86's strict prefix handling
and its XACQUIRE/XRELEASE mnemonics.

The second corpus exercises both widths of ADD, OR, ADC, SBB, AND, SUB, and
XOR with memory as the source, plus register-only operands, CMP, and
displacement controls. HIEW prints the full memory-source instructions with
LOCK. Hiewbie preserves that spelling in Decode, retains the
`InvalidEncoding` status, and omits reference metadata for those rows.
The adapter enables relaxed encoding checks for these memory-source forms
to obtain the display text. [iced-x86 decoder options](https://docs.rs/iced-x86/1.22.0/iced_x86/struct.DecoderOptions.html#associatedconstant.NO_INVALID_CHECK)

The two corpora matched the raw opcode span and whitespace-normalized
instruction text in all 207 paired rows. In a separate edit replay, both
editors changed `90 91` to `F0 91`, moved Down to byte two with the same
caret cell, and saved the one changed nibble.

Incomplete operands still report `Truncated` when the prefix can apply to
the operation or the opcode itself is missing. For example, HIEW displays a
zero-filled operand for a trailing `F0 83 00`; hiewbie reports truncation
from the actual input.

### 3DNow! selectors and operand boundaries

The [selector corpus](../tests/fixtures/x86-3dnow-hiew-8.63.tsv) captures 990
rows from licensed HIEW 8.63. It covers every trailing selector with the
same register ModR/M in each x86 mode, plus representative displacements,
SIB addressing, legacy prefixes, and all 16 single REX prefixes for a
defined and a reserved selector. LLVM MC 23.1.6 independently assembled all
24 defined register forms in each mode. The AMD manuals specify the trailing
selector after the complete addressing expression.
[AMD 3DNow! Technology Manual](https://www.amd.com/content/dam/amd/en/documents/archived-tech-docs/programmer-references/21928.pdf) ·
[AMD64 Architecture Programmer’s Manual, Volume 3](https://docs.amd.com/api/khub/documents/j44LvPXzuuXgM0WyHKQfeQ/content)

The other 232 selectors yield `#3D` in the observed register form. HIEW keeps
the full encoding and formats the operands. In the interactive profile the
row carries the original bytes and has no operand or branch target metadata.
Aligned F6 steps past the whole row. Bytewise F6 still considers each byte
as a potential instruction start. A truncated row keeps the ordinary
truncation diagnostic. The portable adapter retains its unknown-selector
diagnostic and one-byte recovery. The paired Windows x64 console runs matched
opcode and operand cells and nonblank glyph styles across the corpus. The
prefix batches were replayed after correcting the register placeholder color.
Native cell tests check the corpus. WASM replay checks instruction lengths,
known and reserved selectors, and truncation.

The observed LOCK cases consume the prefixes and the two opcode bytes and
display `#UD(lock)`. In x86-64, a single REX.B prefix with a register source
displays `mm?` in that operand position. This is a compatibility spelling in
the HIEW profile.

### AVX operands and extension boundaries

The [extension corpus](../tests/fixtures/x86-extensions-hiew-8.63.tsv)
preserves 514 sampled rows from licensed HIEW 8.63 at 100×58. It covers AVX
loads and stores, scalar and packed arithmetic, permutations, comparisons,
immediate controls, AES and carry-less multiply, FMA, legacy floating point,
SSE4a, system instructions, and newer scalar and VEX neighbors. The raw fixture
records the LLVM MC 23.1.6 assembly or explicit bytes for each slot.
The [publisher's AVX description](https://www.hiew.ru/) supplies the baseline;
the licensed captures establish individual forms and their displayed boundaries.
The paired Windows build matches the opcode and instruction cells of all 514
sampled rows. The comparison covers 146 rows in 16-bit mode and 184 each in
32- and 64-bit modes. Portable known-answer checks cover selected architectural
operands and truncation in those same three modes.

For the sampled AVX2 operations, HIEW distinguishes an unavailable opcode,
a vector length rejected for an existing 128-bit opcode, and a register
source rejected for an AVX memory-only broadcast. Those cases leave the
ModR/M byte for the next row. INSERTQ, F16C, and FMA4 stop at the opcode.
The sampled CLWB forms stop after ModR/M and leave SIB and displacement bytes.
The aligned F6 regression verifies that a branch beginning at either kind of
boundary is found and that the rejected row produces no reference metadata.

The store forms of VMASKMOVPS and VMASKMOVPD display data before the mask.
PCLMULQDQ and VPCLMULQDQ show the explicit selector. The sampled vector shift
and shuffle controls use the width and sign of the immediate byte. Long AVX mnemonics leave a space before their operands.
In the 16-bit view, MOVBE defaults to a 32-bit register and switches to a 16-bit
register with an operand-size prefix. These display rules preserve the
architectural operand and address information in the portable decoder.

### AVX broadcasts and masked memory operations

The [AVX memory fixture](../tests/fixtures/x86-avx-memory-hiew-8.63.tsv)
records 489 licensed Windows HIEW 8.63 rows at 100×120 across the 16-, 32-,
and 64-bit Decode modes. It exercises the three floating-point broadcasts,
both widths of masked loads and stores, displacement and index forms, and
nearby VEX map 2 opcodes. LLVM MC 23.1.6 provides the legal encodings, and
explicit byte mutations exercise rejected and conflicting field values.
The [Intel AVX instruction tables](https://cdrdv2-public.intel.com/843827/253665-sdm-vol-1-dec-24.pdf#page=354)
describe the architectural memory operands.

The observed profile checks the mandatory prefix, reserved broadcast
VEX.vvvv, W, L, and the memory form in that order where each field applies.
A rejection in these rows stops at the opcode, so aligned F6 can find an
instruction starting at the unconsumed ModR/M byte. Valid RIP-relative masked
stores retain the whole memory operand and its data reference. HIEW also
accepts VPMOVZXBW with a noncanonical unused VEX.vvvv field in the 128-bit
form. The portable decoder keeps its architectural validation and decodes
the legal AVX2 register broadcasts and wide integer memory forms.

### AVX lane controls and test instructions

The [lane-control corpus](../tests/fixtures/x86-avx-lanes-hiew-8.63.tsv)
covers vector permutations, lane insertion and extraction, shuffles, blends,
rounding, dot products, tests, duplicate moves, and upper-register clearing.
It contains 159 generated sequences across the original's 16-, 32-, and
64-bit views. All 477 paired Windows rows match the displayed opcode bytes,
instruction text, and foreground and background colors on nonblank cells
in a 100×120 console.

In 32- and 64-bit Decode, HIEW checks the mandatory VEX prefix for the
sampled `VPERMILPS/PD`, `VPERM2F128`, `VINSERTF128`, `VEXTRACTF128`,
`VTESTPS/PD`, and `VPTEST` forms. The invalid prefix and the observed
`vex.W` and `vex.L` diagnostics consume through the opcode. Decode and
aligned F6 both resume at the following byte. When both W and L are wrong
for a tested insertion or two-lane permutation, the diagnostic reports W.

The observed `VEXTRACTF128` form ignores the W bit in the HIEW profile.
The original encoding, immediate and displacement widths, and RIP-relative
address stay intact. Portable Decode still applies the architectural W=0
constraint.
[Intel VEXTRACTF128 encoding](https://cdrdv2-public.intel.com/929355/326018-093-sdm-vol-2c.pdf#page=174)

### AVX moves and conversions

The [move and conversion corpus](../tests/fixtures/x86-avx-moves-hiew-8.63.tsv)
covers packed and scalar moves, non-temporal stores, mask extraction, and
integer and floating-point conversions. It records 245 generated byte
sequences and 735 Decode rows across the 16-, 32-, and 64-bit views of
licensed HIEW 8.63 in a 100×120 Windows Server Core 2022 x64 console.
The paired Windows build matched all 735 rows on displayed bytes,
instruction text, and foreground and background colors on nonblank cells.
The comparison found 180 mismatched rows before the changes.

For the sampled invalid forms in the 32- and 64-bit views, HIEW reports
`#UD`, `#UD(32)`, `#UD(vex.L)`, `#UD(vex.vvvv)`, or `#UD(mod)` and
consumes through the opcode. Decode and aligned F6 continue at the next
byte. For the sampled `VMOVMSKPS/PD` forms with a non-register ModR/M,
HIEW displays the r/m field as a register and leaves any SIB or displacement
bytes for the next row. That displayed operand carries no memory address.
The portable decoder rejects those forms. In 64-bit Decode, HIEW uses the
three-byte VEX.W bit to select a 64-bit mask destination register.

The native instruction column omits packed memory size qualifiers in
`VCVTPD2PS`, `VCVTPD2DQ`, and `VCVTTPD2DQ`. It uses `d,` or `q,` in
the memory color for `VCVTSI2SS` and `VCVTSI2SD`. Address and displacement
metadata are preserved.

### AVX vector zeroing and MXCSR

The [AVX control fixture](../tests/fixtures/x86-avx-control-hiew-8.63.tsv)
checks 393 rows across the three decode modes in the licensed Windows x64
console. It covers both VEX header widths, vector-zeroing lengths,
memory-only MXCSR operands, each MXCSR group selector, and simultaneous
errors in the VEX fields. The 16-bit view retains the observed legacy
boundaries.

In the 32- and 64-bit views, nonzero `VEX.pp` stops after the opcode. With
the default prefix selector, the MXCSR group checks ModR/M before
`VEX.vvvv` and `VEX.L`. An unsupported group or register form consumes
ModR/M and stops before SIB or displacement. A rejected VEX field leaves
ModR/M available to the following row. Aligned F6 skips a branch-shaped
byte consumed by the earlier row, while bytewise F6 can start there.
Portable Decode follows the Intel operand and prefix rules.
[Intel VZEROUPPER](https://cdrdv2-public.intel.com/874240/325462-090-sdm-vol-1-2abcd-3abcd-4.pdf#page=2820) ·
[Intel VSTMXCSR](https://cdrdv2-public.intel.com/782151/253667-sdm-vol-2b.pdf#page=666).

### AVX arithmetic, packed integer operations, and AES

The [arithmetic and AES corpus](../tests/fixtures/x86-avx-arithmetic-hiew-8.63.tsv)
records 392 generated inputs and 1,176 licensed HIEW 8.63 console rows in
the 16-, 32-, and 64-bit views. It covers floating-point arithmetic, logic,
square root, reciprocal, comparisons, 128-bit packed integer operations,
AES instructions, and controls for VEX prefix fields. The 187 positive
encodings were assembled by LLVM MC 23.1.6 with `+avx,+aes`. Controls use
explicit stored bytes and 16-byte NOP-padded slots. The paired run in a
100×120 Windows Server Core 2022 x64 console matched all 1,176 rows on
displayed bytes, instruction text, and foreground and background colors on
nonblank cells. The baseline differed on 274 rows.
[Intel AVX arithmetic families](https://cdrdv2-public.intel.com/819711/253665-sdm-vol-1.pdf#page=140)

The compatibility decoder stops at the opcode for the sampled invalid
mandatory-prefix and reserved vvvv cases. The sampled 256-bit packed
integer and AES extensions also stop there with `#UD(vex.L)`. Aligned F6
continues at the byte after that opcode. The 128-bit VAESKEYGENASSIST
display accepts the sampled non-reserved vvvv value and retains the
original raw encoding. Portable Decode keeps the architectural constraints
and decodes the newer architecturally valid 256-bit AES form.

For the sampled 128-bit VEX packed add and subtract encodings, the native
instruction column follows these HIEW spellings.

| Opcode after VEX | Architectural mnemonic | HIEW 8.63 cells |
| --- | --- | --- |
| `F8` | `vpsubb` | `vpaddb` |
| `F9` | `vpsubw` | `vpsubb` |
| `FA` | `vpsubd` | `vpsubw` |
| `FB` | `vpsubq` | `vpsubd` |
| `FC` | `vpaddb` | `vpsubq` |

The assembly editor seeds the architectural mnemonic. Submitting the
untouched `vpaddb` register form preserves its original bytes.

### SSE and VEX lane operands

The [lane operand corpus](../tests/fixtures/x86-lane-operands-hiew-8.63.tsv)
covers 262 generated inputs and 786 rows in the three x86 views of licensed
HIEW 8.63. The 58 LLVM-assembled inputs cover MMX and XMM PINSRW and PEXTRW,
SSE4.1 insert and extract instructions, and VEX lane and variable-blend
instructions. Displaced, RIP-relative, and extended-register controls
preserve their original addresses and bytes. The paired run in a
100×120 Windows Server Core 2022 x64 console matched all 786 rows on
displayed bytes, instruction text, and foreground and background colors on
nonblank cells. The baseline differed on 408 rows.
[Intel SSE4.1 lane operations](https://cdrdv2-public.intel.com/843827/253665-sdm-vol-1-dec-24.pdf#page=307)

For the older `0F C5` PEXTRW encoding and its VEX form, HIEW uses the
ModR/M register fields even when the MOD bits indicate memory. The byte
immediately after ModR/M is the displayed index. Decode and aligned F6
keep the remaining bytes available as the next row and the register form
carries no memory reference. The portable decoder treats that MOD value
as an unknown encoding. Sampled legacy and VEX prefix errors stop at
the opcode, including the 32-bit width, reserved vvvv, and VEX length
diagnostics.

The native instruction column uses signed small index values and padded
hexadecimal spellings for larger immediates. It also reproduces the
measured wide-register case and the four-bit blend selector display in
32-bit mode. Headless output and the assembly editor retain architectural
register spellings.

### MMX, SSE2, and AVX packed shifts

The [packed-shift corpus](../tests/fixtures/x86-packed-shifts-hiew-8.63.tsv)
contains 206 generated inputs and 618 rows from licensed HIEW 8.63 in the
16-, 32-, and 64-bit Decode views. It covers the ten immediate shift
mnemonics for words, doublewords, quadwords, and 128-bit lanes. It also
covers the register and memory count forms, extended registers,
RIP-relative operands, and unallocated encodings. LLVM MC 23.1.6 assembled
the legal inputs, including YMM forms available to portable Decode.
[Intel packed byte shift encodings](https://www.intel.com/content/dam/www/public/us/en/documents/manuals/64-ia-32-architectures-software-developer-vol-2b-manual.pdf#page=457)

The paired 100×120 Windows Server Core 2022 x64 console run matched all
618 rows on displayed bytes, instruction text, and foreground and
background colors of the nonblank byte and instruction cells. The
baseline differed on 294 of those rows.

In the observed immediate groups, a bad VEX mandatory prefix stops at the
opcode. With a valid prefix, an invalid ModR/M selector or memory form
stops after ModR/M and takes precedence over a bad vector length. The
legacy encodings stop at the opcode for the sampled invalid ModR/M forms.
A legal AVX2 YMM shift stops at the opcode with `#UD(vex.L)` in the HIEW
profile. Aligned F6 scans can find a branch at the first unconsumed byte.

The native instruction column reproduces the immediate spelling and the
sampled signed RIP-relative addresses. The compatibility view also retains
the extended XMM names shown by HIEW for VEX3 immediate shifts in 32-bit
mode. Portable Decode keeps the architectural register names, instruction
lengths, and RIP-relative addresses. Native and WASM replay check both
profiles, including truncated portable encodings.

### SSE4.2 string comparisons

The [string-comparison corpus](../tests/fixtures/x86-sse42-strings-hiew-8.63.tsv)
covers PCMPESTRM, PCMPESTRI, PCMPISTRM, PCMPISTRI, and all four VEX
counterparts. There are 112 generated inputs and 336 rows in licensed HIEW
8.63 across the 16-, 32-, and 64-bit Decode views. The paired run in a
100×120 Windows Server Core 2022 x64 console matched all 336 rows on
displayed bytes, instruction text, and foreground and background colors on
nonblank cells. The baseline differed on 169 rows.
[Intel instruction set reference](https://cdrdv2-public.intel.com/825743/325462-sdm-vol-1-2abcd-3abcd-4.pdf#page=1469)

The compatibility decoder stops at the opcode for the sampled invalid
mandatory prefixes, vector lengths, and reserved vvvv fields. Reserved
vvvv takes priority when the length is also invalid. Aligned F6 keeps
reading at the byte after the opcode. The native instruction column uses
HIEW's selector and register-length spellings and the signed spelling for
the observed negative RIP-relative target. Shared native and WASM tests
retain the architectural mnemonic and complete bytes of legal portable
rows and verify their checked RIP-relative addresses.

### BMI1, BMI2, and scalar count instructions

The [bit-manipulation corpus](../tests/fixtures/x86-bit-manipulation-hiew-8.63.tsv)
covers 179 generated inputs and 537 rows in licensed HIEW 8.63 across the
16-, 32-, and 64-bit Decode views. It includes all VEX BMI1 and BMI2
mnemonics and the legacy TZCNT, LZCNT, and POPCNT forms, with register
sources and displaced or RIP-relative memory operands where applicable.
The paired 100×120 Windows Server Core 2022 x64 console run matched all
537 rows on displayed bytes, instruction text, and foreground and
background colors on nonblank cells. The baseline differed on 114 rows.
[Intel BMI instruction set summary](https://cdrdv2-public.intel.com/874241/253665-090-sdm-vol-1.pdf#page=124)

In 32- and 64-bit Decode, HIEW rejects the tested VEX BMI encodings at the
opcode regardless of pp. The 16-bit view and 32-bit VEX/LES boundary keep
the observed legacy interpretation. HIEW renders TZCNT as BSF, while LZCNT
and POPCNT use their named mnemonics. The unprefixed and F2-prefixed
POPCNT selectors and the F2-prefixed BSR selector also stop at the opcode.
Aligned F6 scans resume immediately after these rejected spans. Portable
Decode keeps the architectural instructions, full encoding lengths, and
valid RIP-relative addresses.

### FMA3 encodings

The [FMA3 corpus](../tests/fixtures/x86-fma3-hiew-8.63.tsv) covers all 60
mnemonics for the 132, 213, and 231 operand orders. It checks scalar XMM
and packed XMM/YMM widths, register and memory sources, extended registers,
and RIP-relative memory operands. LLVM MC 23.1.6 assembled the sources for
32-bit and 64-bit x86. Use the recorded bytes for the mutated rows and pad
each sequence to 16 bytes with NOPs. The 358 sequences were inspected in
16-, 32-, and 64-bit views of registered HIEW 8.63 at 100×120.

The paired run in a Windows Server Core 2022 x64 console matched all 1,074
recorded Decode rows. The comparison covered displayed opcode bytes, mnemonic
and operand cells, and foreground and background colors on nonblank cells.
The x64 MSVC candidate used Rust 1.90.0 and the production source recorded in
`e0db97297b04db4b655a070ee2eb93cd11b72271`. An earlier build differed on 36 of
the 804 rows compared before expanding the mandatory-prefix controls.
The shared corpus test also passed on Windows x64, macOS ARM64, and WASM
under Node.

For each of the 30 FMA3 opcodes, a non-`66` VEX mandatory-prefix field
shows `#UD` through the opcode in the 32-bit and 64-bit views. The six
neighboring selectors at `94h`/`95h`, `A4h`/`A5h`, and `B4h`/`B5h`
also stop at the opcode with the tested field values. Decode and the aligned
F6 scan resume at ModR/M. Scalar VEX.L is ignored on the valid cases tested,
and the instruction width follows the actual bytes. Portable Decode uses
iced-x86 and checks the valid instructions, RIP-relative metadata, and
truncation independently of the HIEW rejection rules.
[Intel FMA3 instruction encodings](https://www.intel.com/content/dam/www/public/us/en/documents/manuals/64-ia-32-architectures-software-developer-vol-2c-manual.pdf#page=135)

### SSE and AVX comparison predicates

The [predicate corpus](../tests/fixtures/x86-predicate-hiew-8.63.tsv)
covers the four legacy floating-point comparison mnemonics, all 32 AVX
compare predicates for scalar XMM and packed XMM/YMM operands, and selected
reserved high bits and memory forms. The 352 LLVM MC 23.1.6 sequences use
the recorded 16-byte slots padded with NOPs. The licensed 8.63 Windows
reference shows the predicate name selected by the low three bits for
legacy comparisons and low five bits for VEX comparisons. This spelling
retains the original immediate and instruction width. The portable
formatter retains the explicit immediate for the tested reserved bits.
[Intel comparison predicate encodings](https://cdrdv2-public.intel.com/835757/325383-sdm-vol-2abcd.pdf#page=289)

The corpus also covers the four canonical PCLMULQDQ and VPCLMULQDQ selectors
and twelve alternate immediate values for each mnemonic. Decode shows
the encoded control byte, its signed spelling for values near zero, and
the character annotation where observed. The aligned F6 regression
verifies the checked RIP-relative operand of an AVX comparison with
reserved predicate bits set. The shared core tests verify the byte spans
and 16-bit VEX diagnostics. The paired x64 Windows console captures
matched all 1,056 rows by displayed bytes, text, and nonblank cell styles.

### Input boundaries and navigation

A licensed HIEW 8.63 session in a 100×40 Windows Server Core console tested
the one-byte segment-register stack opcodes, PUSHA/POPA, AAM, and INTO in
64-bit mode. Its `#UD(64)` rows consume the prefixes and opcode. For
`66 60` and `66 61` both bytes stay on the rejection row. For `D4 0A`
the next row starts at `0A`. Decode and aligned F6 use those boundaries.
The positive control `0F A1` remains `pop fs`.
The current x64 MSVC build matched all 27 captured rows on the generated
fixture by offset, opcode bytes, and whitespace-normalized instruction text.

The portable decoder reports complete legacy-only instructions as
`InvalidForMode` in 64-bit mode. This includes the one-byte PUSH and POP
of ES, CS, SS, and DS where those encodings exist, plus operand-size-prefixed
PUSHA and POPA. It first verifies that the complete bytes decode in a legacy
mode. Shared BOUND/EVEX and LES or LDS/VEX opcode space retains the backend
diagnostic. [Intel instruction opcode map](https://www.intel.com/content/dam/www/public/us/en/documents/manuals/64-ia-32-architectures-software-developer-vol-2d-manual.pdf#page=51)

`Unknown` records an undecoded byte and
`Truncated` records incomplete input. These results preserve the first raw
byte and allow the next offset to be inspected. The original terminal can
continue past the end of a file with a different interpretation. For example,
it displays `sldt [rax]` for a lone trailing `0F` on the observed fixture.

Near branches keep their architectural 16-, 32-, or 64-bit destination. A Code
row shows a 16-bit destination in 32-bit code with eight digits and without a
key, as HIEW 8.63 does.
Mapping that destination back to the file still requires a real in-range
offset. The branch tests include operand-size overrides in 16- and 32-bit
mode and a prefixed 64-bit branch at the address-width limit.
[Intel JMP instruction semantics](https://cdrdv2-public.intel.com/868140/253666-089-sdm-vol-2a.pdf#page=614)
Numbered rows are refreshed after buffer changes, raw-base and profile
changes, slice selection, and explicit resynchronization.

The [x86 state conformance test](../tests/fixtures/x86_decode_conformance.rs)
replays the same generated bytes through the portable and HIEW profiles.
Resynchronizing exposes a short jump inside a MOV immediate and replaces the
visible branch numbering. Byte overwrite and Undo recompute instruction length
and targets. Changing the raw base invalidates the previous F6 result, while
switching between x86-16/32/64 recomputes near jump width and destination.
Resynchronizing also clears the previous movement boundaries.

Native Cargo tests and the Node WebAssembly replay use the same known-answer
checks for the 138 portable encodings across the three corpora, truncated rows,
legacy-mode diagnostics, and branch destinations. The HIEW-only boundary
probes run separately against the interactive profile in native tests.
[Portable WebAssembly replay](fuzzing.md#portable-wasm-replay)

Textual assembly is tracked separately through the
[assembler decision](adr/0006-text-assembler-selection.md) and
[#76](https://github.com/stokaro/hiewbie/issues/76).
[Reference search](commands.md#reference-search) has its own coverage
under [#75](https://github.com/stokaro/hiewbie/issues/75). Executable format
recognition and address mapping are tracked by the format entries in the
[compatibility ledger](compatibility-status.md). Browser integration is
covered by [#95](https://github.com/stokaro/hiewbie/issues/95) and
[#96](https://github.com/stokaro/hiewbie/issues/96).
