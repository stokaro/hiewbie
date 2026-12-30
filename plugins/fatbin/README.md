# CUDA fatbin

Find PTX, CUBIN and NVVM images in a CUDA fat binary or host ELF file. Inspect the stored bytes or extract one image by its record ID.

Load [fatbin.hxe](fatbin.hxe) with F11 and F2 or put it in your
[extensions folder](https://docs.hiewbie.com/edge/plugins/use/). Open the
[sample host ELF](../../tests/fixtures/gpu/cuda-host.elf) and choose
**CUDA fatbin** in Extensions or run `extension.fatbin.browse`. If asked
for an ID, leave it at zero to see all records. F8 still shows the host ELF.

Two entries in the sample say **CUBIN sm_90**. Their IDs are the hexadecimal
file offsets of their respective image headers. The left column points to
the stored data after the header.

| ID | Stored bytes start at | Stored length | Decoded length |
| --- | --- | ---: | ---: |
| 208 | 248h | 1,114 | 5,392 |
| CB0 | CF0h | 1,114 | 5,392 |

Use `n` and `p` to page through the results. Press Enter to open stored bytes
in Hex and Backspace to return. Press `x` on an image to extract a separate
copy. Extraction reads the current document, including pending edits. It
never writes back to the container.

To list the records and then save the second CUBIN from the command line,
run

```sh
hiewbie --json --run-extension plugins/fatbin/fatbin.hxe tests/fixtures/gpu/cuda-host.elf
hiewbie --json --run-extension plugins/fatbin/fatbin.hxe \
  --extension-argument member=CB0 --extension-output copy.cubin tests/fixtures/gpu/cuda-host.elf
```

Open the copy with [NVIDIA CUBIN](../cubin/README.md) or inspect extracted
PTX with [NVIDIA PTX](../ptx/README.md). NVVM IR is available as bytes.
The SM value comes from the record. A compiler can package source that
declares a different target.

## Supported inputs

The plugin accepts version 1 containers and version 1.1 image headers
observed with [CUDA 12.6 and 13.1](../../tests/fixtures/gpu/README.md).
In ELF files it checks file-backed `.nv_fatbin` sections. A registration
wrapper named `.nvFatBinSegment` is listed separately. It never follows
a pointer out of the document.

Extraction supports plain data, LZ4 blocks and single Zstandard frames
without a dictionary. The stored input, decoded output and Zstandard
window are each limited to 1 MiB. A frame may contain at most 512 blocks.
PTX extraction removes its trailing string terminator and storage padding.
Logical positions inside compressed data have no direct file offset.

The index allows up to 128 CUDA sections, 2,048 images and 4,096 steps
over containers, records and padding. Image headers up to 4,096 bytes
can be interpreted. If a length or alignment is damaged, the plugin
shows the remaining bytes and resumes at the next proven boundary.
Unknown kinds, versions and flags remain available in Hex. CUDA tools
and a GPU are unnecessary.

```sh
cargo test --locked --manifest-path plugins/fatbin/Cargo.toml
sh plugins/build.sh fatbin --check
```
