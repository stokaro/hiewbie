# NVIDIA CUBIN

Find CUDA kernels and device functions and jump to their code, symbols, metadata or relocation records.

Load [cubin.hxe](cubin.hxe) with F11 and F2 or put it in your
[extensions folder](https://docs.hiewbie.com/edge/plugins/use/). Open the
[sample object](../../tests/fixtures/gpu/sample.cubin) and choose
**NVIDIA CUBIN** in Extensions or run `extension.cubin.browse`. The browser
uses the same plugin. F8 still opens the built-in ELF header.

In the sample, select **Kernel  fill** and press Enter. Hex opens at D00h,
the first of 384 code bytes. Backspace returns to the previous position.
The rows below the kernel open other parts of the file.

To step through the kernel, load [NVIDIA SASS](../sass/README.md)
and choose `sass.sm90` with Ctrl+A. In the browser, use **F8 Header** →
**Profile**, then Escape and **F4 Mode** → **Decode**. In Decode,
choosing another kernel in a matching code section takes you to its
first instruction. Metadata and unsupported targets open in Hex.

| Row | File offset | What you can inspect |
| --- | --- | --- |
| Symbol 20 | 5B8h | The symbol table entry that identifies the kernel |
| `.nv.info.fill` | 8E0h | Attributes for this kernel |
| `.rela.text.fill` | 970h | Three relocation records |
| `.nv.constant0.fill` | 1098h | Constant data |

Scroll down for individual attributes and relocations. Enter opens their
original bytes, including attributes with unknown IDs. A relocation's
`r_offset` is shown verbatim. It does not become a file position. Shared
memory and invalid ranges have no destination. Use `n` and `p` to move
between pages of 128 rows.

For a report with decimal offsets and lengths, run

```sh
hiewbie --json --run-extension plugins/cubin/cubin.hxe tests/fixtures/gpu/sample.cubin
```

The plugin checks the current ELF64 little-endian document, including pending
edits, against the editor's ELF sections. It recognizes `EM_CUDA` relocatable
and executable images with the [observed flags and ABI records](../../tests/fixtures/gpu/README.md)
for `sm_80`, `sm_90` and `sm_90a` from CUDA 12.6 and 13.1. Unknown profiles
retain the generic ELF view. The plugin does not decode SASS or run GPU code.

A code section alone does not identify a kernel. The index uses function
symbols and preserves their spelling. It shows an index for missing or
unreadable names. Up to 2,048 section headers, 2 MiB of symbol, name and
metadata tables, 16,384 records and 8,192 rows are supported, subject to the
host's image and read limits. A malformed attribute stops only its own stream.
No CUDA installation is needed.

```sh
cargo test --locked --manifest-path plugins/cubin/Cargo.toml
sh plugins/build.sh cubin --check
```
