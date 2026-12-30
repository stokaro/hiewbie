# CUDA fatbin

Find GPU programs in a CUDA fat binary or host ELF file. Open PTX and CUBIN images read-only, inspect their stored bytes or extract a separate copy by record ID.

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

Use `n` and `p` to page through the results. Press Enter to see the stored
bytes in Hex and Backspace to return to the previous position. Press `x`
to extract a separate copy. Both operations see the current document,
including pending edits.

## Open an image

1. Load [NVIDIA CUBIN](../cubin/README.md) and [NVIDIA PTX](../ptx/README.md)
   alongside CUDA fatbin. You can also load either plugin inside the image.
2. Select `CB0` in CUDA fatbin, press `o` and confirm with Enter. The
   title shows `CF0+45A`, the offset and length in the parent in hex.
   `Logical RO` means the displayed offsets start at zero in the unpacked
   image. `Slice RO` means you can add a local offset to the start of the
   slice to find the byte in the parent.
3. Use F8 to inspect the embedded ELF or run **NVIDIA CUBIN** from F11.
   Choose the kernel `fill` to see its bytes at offset `980h`. For a PTX
   image, the editor opens in Text. Use **NVIDIA PTX** to find its entries
   and labels.
4. Backspace returns through jumps inside the image. Press it again after
   the last jump to return to the same row of the library. You can cancel
   image preparation with Esc. After preparation, press **o** again to
   restore Enter's jump to the stored bytes. No operation writes through
   to the library.

You can open up to three levels of images, with at most 2 MiB of image
bytes open at once. If a stream cannot be decoded, Enter still shows
the stored bytes. NVVM IR is available for extraction.

## From the command line

To list the records and then save the second CUBIN from the command line,
run

```sh
hiewbie --json --run-extension plugins/fatbin/fatbin.hxe tests/fixtures/gpu/cuda-host.elf
hiewbie --json --run-extension plugins/fatbin/fatbin.hxe \
  --extension-argument member=CB0 --extension-output copy.cubin tests/fixtures/gpu/cuda-host.elf
```

To inspect an image directly, pass the analyzer as `--extension-child`.
For example, the following commands list the kernels of `CB0` and the
PTX entries of `10` without creating either file.

```sh
hiewbie --json --run-extension plugins/fatbin/fatbin.hxe \
  --extension-argument member=CB0 --extension-child plugins/cubin/cubin.hxe tests/fixtures/gpu/cuda-host.elf
hiewbie --json --run-extension plugins/fatbin/fatbin.hxe \
  --extension-argument member=10 --extension-child plugins/ptx/ptx.hxe tests/fixtures/gpu/nv-none.fatbin
```

The child report keeps the parent range in `member.source`. Targets use
child offsets. `member.offsets` is `slice` or `logical`.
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
