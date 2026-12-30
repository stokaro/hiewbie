# GPU test inputs

The PTX sources in this directory are hand-written MIT test cases.
`source.ptx` exercises the text index and deliberately contains unresolved
names. `samples.ptx` is a separate, compilable module. None of these tests
runs a GPU program or requires CUDA.

`sass.ptx` and the three `sass-sm*.cubin` objects are a separate
[offline mapping experiment](../../../docs/evidence/sm90-listing.md).
The study records compilation commands, the target distinction, the tested
instruction positions and the decision for #1660. The optional
[sm_90 test guest](../plugins/sm90-probe/README.md) includes the generator
for seven additional PTX loops and the byte-by-byte comparison procedure.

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
