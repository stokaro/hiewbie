# GPU test inputs

The PTX sources in this directory are hand-written MIT test cases.
`source.ptx` exercises the text index and deliberately contains unresolved
names. `samples.ptx` is a separate, compilable module. None of these tests
runs a GPU program or requires CUDA.

`sass.ptx` and the three `sass-sm*.cubin` objects are a separate
[offline mapping experiment](../../../docs/evidence/sm90-listing.md).
The study records compilation commands, the target distinction, the tested
instruction positions and the decision for #1660. The optional
[SASS plugin](../../../plugins/sass/README.md) includes the generator
for seven additional PTX loops and the byte-by-byte comparison procedure.

`arrays.ptx` contains two more original kernels, `axpy` and `gather`, for
testing address calculations, memory operations and fused multiply-add.
`lanes.ptx` adds four original kernels. `slope` computes an absolute weighted
difference, `tile_copy` permutes a vector across a block barrier, `tally`
adds even values in a loop and `saturate` caps a value. They exercise
floating-point modifiers, predicate and carry operands, thread coordinates
and reuse flags. We inspect compiler output without running the kernels.
Build the relocatable objects here with `ptxas` 13.1.115 on Linux AArch64.

```sh
ptxas -arch=sm_90 -c arrays.ptx -o arrays.cubin
ptxas -arch=sm_90 -c lanes.ptx -o lanes.cubin
```

The [offline replay](../../../plugins/sass/replay.py) verifies both objects
against `nvdisasm` 13.1.115. It checks all 56 instruction slots and two direct
branches in `arrays.cubin` and all 160 slots and nine branches in `lanes.cubin`.
No vendor listing ships with the test.

`sass.fatbin` packages two of the experiment's relocatable objects.
To reproduce it in a scratch directory with CUDA 13.1 Update 1 on Linux
AArch64, copy the two CUBINs there and run

```sh
fatbinary --64 --create=sass.fatbin \
  --image3=kind=elf,sm=80,file=sass-sm80.cubin \
  --image3=kind=elf,sm=90,file=sass-sm90.cubin \
  --compress-mode=size --compress-all
cuobjdump -xelf all sass.fatbin
cmp sass-sm80.cubin sass.1.sm_80.cubin
cmp sass-sm90.cubin sass.2.sm_90.cubin
```

Both extractions match the originals byte for byte. The second record
starts at 4B0h. Its 1,245 compressed bytes at 4F0h expand to 5,496 bytes.
The [browser test](../../../scripts/web_smoke.mjs) follows the branch at
B70h in that logical image and returns to the same parent row.

## CUBIN

`sample.cubin` is the relocatable output of `samples.ptx`. It includes
only code and data produced from this module. No runtime library, driver,
tool executable or tool source is included. To reproduce it offline with
CUDA 13.1 Update 1 (`ptxas` and `cuobjdump` V13.1.115, Linux x86-64),
run in this directory

```sh
ptxas -arch=sm_90 -c samples.ptx -o sample.cubin
cuobjdump -elf sample.cubin
readelf -W -hSsr sample.cubin
```

The two dumps agree on the following file ranges. Offsets and sizes here
are hexadecimal. The [plugin tests](../../../plugins/cubin/src/tests.rs)
and host integration tests check those ranges without running either tool.

| Name | Offset | Size | Symbol | `st_other` |
| --- | ---: | ---: | ---: | ---: |
| `.text.clear` | B00 | 100 | 18 at 588 | 10 |
| `.text.twice` | C00 | 100 | 19 at 5A0 | 00 |
| `.text.fill` | D00 | 180 | 20 at 5B8 | 10 |
| `.nv.info` | 7FC | 6C | | |
| `.nv.info.fill` | 8E0 | 60 | | |
| `.rela.text.fill` | 970 | 48 | | |
| `.nv.constant0.fill` | 1098 | 21C | | |

Symbol numbers are decimal. In this sample `clear` and `fill` are PTX
entry points. `twice` is a device helper. The reader uses `STT_FUNC`,
the section index, checked symbol value and size, and the observed CUDA
bits of `st_other`. The first relocation at 970h names symbol 19 and
carries `r_offset=80h`. Its target is unresolved before linking. For
`ET_REL` the symbol value is section-relative. In the linked `ET_EXEC`
sample (omit `-c`) the helper lives inside `.text.fill` at +B0h.
The reader subtracts the section address before checking file bounds.

For the other targets we changed both the `.target` line and `-arch` and
repeated the experiment with V13.1.115 and CUDA 12.6 Update 3 (`ptxas`
V12.6.85, `cuobjdump` V12.6.77). These are observations from generated
inputs, not a specification of every CUDA ABI.

| OS ABI and version | `sm_80` flags | `sm_90` flags | `sm_90a` flags |
| --- | --- | --- | --- |
| 33h, 7 | 00500550 | 005A055A | 005A0D5A |
| 41h, 8 | 06005004 | 06005A04 | 06005A04 |

For the last two columns on ABI 8, `.nv.compat` (type 70000086h) starts
with `02 09 00 00` or `02 09 01 00` respectively. We only interpret this
marker in the observed 28-byte record layout. Missing, duplicate or
unrecognized evidence leaves the target unresolved. Hex and the existing
ELF header are available even if CUDA interpretation fails.

The public [CUDA Binary Utilities guide](https://docs.nvidia.com/cuda/cuda-binary-utilities/)
describes the offline commands. This fixture establishes no decoder or
execution support.

## CUDA fat binaries

The fatbins contain output from the MIT sources in this directory.
Use an empty working directory with copies of `samples.ptx`, `store.cu`
and `wrapper.s`. With CUDA 13.1 Update 1 (V13.1.115) run

```sh
sed 's/sm_90/sm_80/' samples.ptx >sm80.ptx
for mode in none size speed
do
  nvcc --fatbin --compress-mode="$mode" \
    -gencode arch=compute_90,code=sm_90 \
    -gencode arch=compute_90,code=compute_90 \
    -gencode arch=compute_80,code=sm_80 sm80.ptx -o "nv-$mode.fatbin"
  cuobjdump -xelf all -xptx all "nv-$mode.fatbin"
done
nvcc --fatbin --compress-mode=none \
  -gencode arch=compute_90,code=lto_90 store.cu -o nv-lto.fatbin
cuobjdump -elf nv-lto.fatbin
as -o cuda-host.elf wrapper.s
cuobjdump -lelf -lptx cuda-host.elf
```

The three PTX builds produced identical files on Linux x86-64 and AArch64.
The LTO input and host object were built on Linux AArch64 with GNU as for
the host. The LTO case checks a kind 8 NVVM payload at 88h. The ELF wraps
two copies of the size-optimized fatbin with eight zero bytes between
them. The registration section at 40h is separate from the data at 58h.
There are four CUBINs and two PTX entries. The repeated `sm_90` CUBINs
have record IDs 208h and CB0h and stored bytes at 248h and CF0h.

For CUDA 12.6 Update 3 on Linux x86-64 run

```sh
ptxas -arch=sm_90 -c samples.ptx -o old.cubin
fatbinary --64 --create=cuda12.fatbin --compress-all \
  --image3=kind=elf,sm=90,file=old.cubin \
  --image3=kind=ptx,sm=90,file=samples.ptx
cuobjdump -xelf all -xptx all cuda12.fatbin
```

The [nvcc manual](https://docs.nvidia.com/cuda/cuda-compiler-driver-nvcc/)
describes the compression choices. The following **observations** apply
to the generated files. All fields are little-endian. The outer record
starts with 32-bit magic BA55ED50h, 16-bit version 1, 16-bit header size
16 and the 64-bit length of the following data. Each image starts on an
eight-byte boundary.

| Image field | Byte offset (decimal) | Width in bytes |
| --- | ---: | ---: |
| Kind (1 PTX, 2 CUBIN, 8 NVVM) | 0 | 2 |
| Version 0101h | 2 | 2 |
| Header size | 4 | 4 |
| Payload size including padding | 8 | 8 |
| Compressed size or zero | 16 | 4 |
| Recorded SM | 28 | 4 |
| Flags (11h plain, 2011h LZ4, 8011h Zstandard) | 40 | 8 |
| Uncompressed count or zero | 56 | 8 |

The [regressions](../../../plugins/fatbin/src/tests.rs) compare decoded
data with the plain ranges checked against `cuobjdump` extractions.
Each cell gives the stored file offset in hex and byte count in decimal.
The CUDA 13.1 PTX record says 90 even though the source declares 80.
The decoded PTX occupies 695 bytes with its terminator. Both extraction
tools return 694 source bytes.

| Input | PTX | CUBIN sm_90 | CUBIN sm_80 |
| --- | --- | --- | --- |
| nv-none | 60h + 696 | 358h + 5392 | 18A8h + 4712 |
| nv-size | 60h + 336 | 1F0h + 1114 | 690h + 1034 |
| nv-speed | 60h + 434 | 258h + 5392 | 17A8h + 4712 |

The size build compresses all three images with Zstandard. The speed
build uses LZ4 only for PTX. CUDA 12.6 uses LZ4 for both images, including
the 5,432-byte relocatable CUBIN. These samples establish no general
compatibility with other header or codec variants.

## From a shared library to a Hopper kernel and back

The optional [AArch64 host](sass-host.s) combines `sass.fatbin` and
`nv-size.fatbin` from this directory. The host function and registration
record are test data. The library needs no driver and is never executed.
To repeat the check on Linux AArch64 with GNU Binutils 2.44, put the two
fatbins and `sass-host.s` in an empty directory and run

```sh
as -o demo.o sass-host.s
ld -shared --soname libsamples.so -o libsamples.so demo.o
readelf -hSW libsamples.so
cuobjdump -lelf -lptx libsamples.so
cuobjdump -xelf all -xptx all libsamples.so
```

In this build `.text` starts at 1CCh, the registration record at 1D8h
and `.nv_fatbin` at 1F0h. [CUDA fatbin](../../../plugins/fatbin/README.md)
extracted the same four CUBINs and one PTX source as `cuobjdump`, byte for
byte. Record 6A0h contains `sass-sm90.cubin`, stored at 6E0h.

In AArch64 Decode at `sample_count`, use the CUDA fatbin index to open
that image with `o` and Enter. Choose `paths` in the CUBIN index, then
`sass.sm90` in Ctrl+A. Follow the [branch at B70h](../../../plugins/sass/README.md#try-a-branch).
Backspace retraces the child history and restores record 6A0h. Escape
closes the index. The editor again shows `add w0, w0, #0x1` at 1CCh.

Open record BD8h the same way to inspect PTX. The container lists
`sm_90`. The [PTX index](../../../plugins/ptx/README.md) shows `sm_80`
from the source directive. Select `fill` and press Enter. Text opens
at D8h in the decoded source. Backspace twice restores the same PTX
record in the library.
