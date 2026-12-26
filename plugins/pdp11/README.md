# PDP-11 and K1801 instructions

[pdp11.hxe](pdp11.hxe) decodes code of the PDP-11 and the K1801VM1 and VM2 in
hiewbie, for example of the BK-0010, the DVK, the UKNC and machines that ran
RT-11 or UNIX. HIEW 8.63 has no decoder for them. Copy the package into the
[extension directory](../../docs/commands.md#installed-extensions) or load it with
**F11 → F2**.

No file header names these processors, so choose the decoder yourself:

1. Open the file and press **Ctrl+A** in Hex or Code.
2. Move to `pdp11.pdp` for octal numbers or to `pdp11.pdphex` for
   hexadecimal numbers. **C** changes the processor.
3. Press **F4**, type the address of the first byte and press **Enter**. The field
   takes hexadecimal: octal 1000 is `200`, and octal 100000 is `8000`.
4. Press **Enter** to open Code.

## Profiles

Both decoders have the same profiles.

| Profile | Processor | Instructions |
| --- | --- | --- |
| `all` (default) | Every DEC processor | `base`, EIS, FIS, FP11, `MTPS`, `MFPS` and the system instructions that only some processors have: `SPL`, `MFPT`, `MFPI`, `MTPI`, `MFPD`, `MTPD`, `CSM`, `TSTSET` and `WRTLCK` |
| `base` | PDP-11 without options | The basic instructions with `RTT`, `SXT`, `XOR`, `SOB` and `MARK` |
| `eis` | With EIS | `base` with `MUL`, `DIV`, `ASH` and `ASHC` |
| `fis` | With EIS and FIS | `eis` with `FADD`, `FSUB`, `FMUL` and `FDIV` |
| `fp11` | With EIS and FP11 | `eis` with FP11 |
| `vm1` | K1801VM1 | `base` with `MTPS`, `MFPS`, `START` and `STEP` |
| `vm1g` | K1801VM1G | `vm1` with `MUL` |
| `vm2` | K1801VM2 | `fis` with `MTPS`, `MFPS`, `START`, `STEP`, `RSEL`, `MFUS`, `RCPC`, `RCPS`, `MTUS`, `WCPC` and `WCPS` |

## Notation

The text is that of MACRO-11 in uppercase, as in `MOV #1000,SP`,
`JSR PC,@#001012`, `CLR -(R1)` and `LDF #^O40200,AC0`. The registers are `R0` to
`R5`, `SP` and `PC`, and the accumulators of the FP11 are `AC0` to `AC5`.

- PDP-11 words are little-endian. The byte order of the data that you select in
  hiewbie does not change them.
- `pdp` writes octal numbers. `pdphex` writes hexadecimal numbers with `0x`,
  which MACRO-11 does not read.
- An address has six octal digits, as in `001014`, or at least four hexadecimal
  digits, as in `0x020C`. Branches, `SOB` and relative operands show the address
  that they lead to.
- Other numbers have no leading zeros in octal. In hexadecimal, immediates and
  displacements have at least four digits, as in `#0x0001` and `-0x0002(R1)`.
  `EMT`, `TRAP` and `MARK` have at least two, and `SPL` has one.
- Displacements are signed: `-2(R1)`, `0(R1)` and `@0(R1)`.
- With `PC`, the modes that take a word are `#n`, `@#A`, `A` (relative) and `@A`
  (relative deferred). The others are `PC`, `(PC)`, `-(PC)` and `@-(PC)`.
- A floating immediate operand is `#^O40200` in `pdp`, because MACRO-11 reads a
  bare number there as a decimal fraction. In `pdphex` it is `#0x4080`.
- The condition codes are `NOP` (000240), `CLC`, `CLV`, `CLZ`, `CLN`, `CCC`,
  `SEC`, `SEV`, `SEZ`, `SEN` and `SCC`. Combinations are joined with `!` in the
  order C, V, Z, N, as in `CLC!CLV`. 000260 sets nothing and is
  `.WORD 260 ; no-op`, or `.WORD 0x00B0 ; no-op` in hexadecimal.
- The FP11 has the names of the F and I formats, such as `ADDF`, `STCFI` and
  `LDCIF`. Single or double precision and the size of an integer are mode bits
  of the running processor, which `SETF`, `SETD`, `SETI` and `SETL` change. The
  source comes first, as in `ADDF fsrc,AC`, and a store is `STF AC,fdst`.

## Rows

- `BR`, the conditional branches, `SOB`, `JMP` and `JSR` with an address have a
  target. Its key, 1–9 or A–Z, follows the target in Code, and **Backspace**
  returns. **Enter** in Code changes the view mode and does not follow.
- A data operand at a relative or absolute address has a key that opens the
  address in Hex. The key of `@A` opens the word with the address, and it has the
  mark `*` in `JMP` and `JSR`. A row with two such operands inside the file has a
  key for each. An operand through another register has no key, because the
  register is not known.
- A target outside the file has no key.
- The [reference search](../../docs/commands.md#reference-search) also finds the
  targets of these rows.
- `#UD` is a reserved word, an instruction outside the profile or an illegal
  operand, such as `JMP R0`. A comment gives the reason where there is one, as in
  `#UD ; MUL is not in this profile`. The row has all the words of the
  instruction, so the next row stays in step.
- `#UNK` is CIS, `MED` or `XFC` of the 11/60, or an FP11 maintenance instruction.
- `#TRUNC` is an instruction that the end of the file cuts.

## Browser and command line

In the browser, load the package with **Extensions → Load extension**, set the base
with `analysis.set-raw-base` in **Commands → Advanced commands** (octal 1000 is
`0x200`) and choose the decoder in **Headers** on the toolbar. Without a terminal:

```sh
hiewbie --run-extension plugins/pdp11/pdp11.hxe --contribution decoder \
  --base 200 --arch pdp11.pdp program.bin
hiewbie --run-extension plugins/pdp11/pdp11.hxe --contribution decoder \
  --base 8000 --cpu pdp11.pdphex.vm1 rom.bin
```

The plugin has two decoders, so name one with `--arch` or `--cpu`. `--base` takes
hexadecimal, and the address column of the output is hexadecimal too. A program
at octal 1000 gives these rows:

```text
FO 0000000000000000 0200  C6150002      MOV #1000,SP
FO 0000000000000004 0204  DF090A02      JSR PC,@#001012  -> call 020A
FO 0000000000000008 0208  0000          HALT
```

## K1801VM1 and K1801VM2

- The K1801VM1 has no EIS. The K1801VM1G has `MUL` alone.
- The K1801VM2 has EIS. It decodes FIS but traps to emulate it.
- `START` and `STEP` are instructions of the HALT mode of both processors. The VM2
  also has `RSEL`, `MFUS`, `RCPC`, `RCPS`, `MTUS`, `WCPC` and `WCPS`.
- Undocumented encodings of these instructions show as `#UD`. 000010, 000011 and
  000013 act as `START`, and 000014, 000015 and 000017 as `STEP`. On the VM2,
  000023 acts as `RCPC`, 000025 to 000027 as `RCPS`, 000033 as `WCPC` and 000035
  to 000037 as `WCPS`, and 000030 is undocumented.
- The sources for these processors are third-party: the
  [reverse-engineered PLA of the processors](https://github.com/1801BM1/cpu11)
  with the VM2 test program of the same project, and the emulators
  [BKBTL](https://github.com/nzeemin/bkbtl) and
  [UKNCBTL](https://github.com/nzeemin/ukncbtl). Only facts come from them.
  [References and reuse](../../docs/references-and-reuse.md#instruction-set-plugins)
  has the revisions and licenses.

## Not covered

The plugin does not assemble text. It does not read a.out files, the absolute
loader format of DEC or tape images of the BK-0010, so their headers show as
instructions. For a file with one header, set the base to the load address minus
the size of the header. The base cannot be negative, so where the load address is
smaller than the header, as in an a.out file that loads at 0, open a copy without
the header. CIS, `MED` and `XFC` show as `#UNK`. The address column of Code, Goto
and the base are hexadecimal, because hiewbie has no octal address column.

## Rebuild and verify

```sh
sh plugins/build.sh pdp11
sh plugins/build.sh pdp11 --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

The first command builds the module for `wasm32-unknown-unknown` with `cargo
build` and packs it with `cargo xtask extension pack`. The second one compares the
result with the checked-in package. The script keeps the bytes of the module
independent of the folder of the checkout. The tests run the packed
module.

[`pdp11-decode.tsv`](../../tests/fixtures/pdp11-decode.tsv) has about 4,000
vectors with the text of GNU objdump 2.42 and SIMH 3.8.1.
[`generate_pdp11_vectors.py`](../../scripts/generate_pdp11_vectors.py) writes the
file without the decoder and names the defects of both tools that it corrects.
Neither tool knows the HALT mode instructions of the K1801, so their vectors
follow the sources above. The decoder is original code.
No binutils, SIMH, MAME, BKBTL or UKNCBTL code or table is included.
