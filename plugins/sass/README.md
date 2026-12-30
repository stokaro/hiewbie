# NVIDIA SASS

Step through NVIDIA `sm_90` kernels in Decode and follow direct branches by number. The plugin recognizes a subset of the 16-byte instructions used by Hopper GPUs.

## Try a branch

Load [sass.hxe](sass.hxe) with F11 and F2 or put it in your
[extensions folder](https://docs.hiewbie.com/edge/plugins/use/).
Use a build of hiewbie with support for `elf-code=`. The 0.3.0 release
predates that manifest field. The terminal and browser run the same
WebAssembly decoder. Neither needs CUDA or a GPU.

1. Open [sass-sm90.cubin](../../tests/fixtures/gpu/sass-sm90.cubin)
   and go to A00h with F5. With [NVIDIA CUBIN](../cubin/README.md)
   you can also select **Kernel  paths** in the index and press Enter.
2. Press Ctrl+A and choose `sass.sm90`. In the browser, open **F8 Header**,
   select `sass.sm90` under **Profile**, press Escape and choose
   **F4 Mode** → **Decode**. The editor shows the instructions at the
   cursor with their bytes and file offsets.
3. Go to B70h. Down moves to B80h and Up returns to the conditional
   branch `@P1 BRA`. Press the number beside it to go to AF0h.
   Backspace returns to B70h.
4. Choose **Kernel  tile** in the CUBIN index. The list closes and
   Decode starts at 880h. At 8E0h you can see `HMMA.16816.F32`.
   Backspace after selecting the kernel returns to `paths`.

In a wide window the Inspector previews the branch destination without
moving the cursor. At B70h it shows three loads starting at AF0h. At B90h
it shows two instructions because the branch at C10h ends the block.
The [Inspector](../../docs/commands.md#inspector) reads at most 48 bytes.
Each instruction occupies 16 bytes.

To try this on a compressed image, open [sass.fatbin](../../tests/fixtures/gpu/sass.fatbin)
with [CUDA fatbin](../fatbin/README.md). Select image `4B0` and press
`o`, then Enter. The title shows `4F0+4DD  Logical RO`. Follow the same
steps inside the read-only CUBIN. Backspace retraces the jumps, then
returns to the selected image in the parent file. The
[shared library example](../../tests/fixtures/gpu/README.md#from-a-shared-library-to-a-hopper-kernel-and-back)
starts in AArch64 Decode, visits this kernel and restores the host function.

To inspect the same branch from the command line, run

```sh
hiewbie --json --run-extension plugins/sass/sass.hxe \
  --contribution decoder --offset B70 --count 2 tests/fixtures/gpu/sass-sm90.cubin
```

The first instruction starts at file offset 2928. The branch address
is 2800 in this relocatable object. Moving just the kernel to offset
zero moves the branch to 170h and its destination to F0h. The CLI
stops at the current code section even when you request more rows.

## What the plugin can tell you

Select the profile explicitly. `EM_CUDA` alone covers many GPU generations.
For the CUDA 13.1 objects tested here, `sm_90` and `sm_90a` can even have
identical code and ELF flags. The host checks the ELF identity, flags,
and exact `.nv.compat` record from the [manifest](sass.manifest) before
supplying bytes from a file-backed executable section. Editing the
document invalidates those checks. A different toolchain can produce a
record outside this profile. Use Hex or F8 to inspect such files. For
headerless code you must know its target and start at a 16-byte boundary.

Supported forms include predicated `BRA` and `EXIT`, loads and stores,
address calculations and a block barrier. The [arithmetic decoder](src/alu.rs)
handles selected integer and predicate operations, carry inputs and outputs,
`.reuse` on the first source, `FADD`, `FMUL`, `FFMA` and `HMMA.16816.F32`.
The [guest](src/lib.rs) checks the fields it
recognizes. It leaves unsupported slots at their full length and reports
short tails as truncated. There is no assembler. A stored absolute call
operand may need relocation, so it has no jump number. The plugin does
not resolve indirect destinations or reconstruct runtime addresses.

## Reproduce the checks

These commands exercise the guest, the exact HXE package, the terminal,
the browser session and the headless editor without vendor tools.

```sh
cargo test --locked --manifest-path plugins/sass/Cargo.toml
sh plugins/build.sh sass --check
cargo test --locked -p hiewbie -p hiewbie-web sass_
python3 scripts/check_sm90_evidence.py
```

For the optional reference comparison, build the editor with
`cargo build --locked -p hiewbie`. Set `repo` to the absolute checkout
path and change to an empty scratch directory. The capture step uses
Linux AArch64 CUDA 13.1 Update 1 (`ptxas` and `nvdisasm` 13.1.115).
You can copy the eight generated files to a separate checkout on another
machine for the second step. The editor reads five CUBINs and one raw
instruction stream. Only the comparison script reads the reference listings.

```sh
python3 "$repo/plugins/sass/replay.py" --capture
python3 "$repo/plugins/sass/replay.py" --compare "$repo/target/debug/hiewbie"
```

The [replay](replay.py) checks file identities, slot offsets, bytes,
lengths, text with normalized spacing, branch kinds and destinations.
These counts include repeated instructions and padding. They describe
the [generated inputs](../../tests/fixtures/gpu/README.md) only.

| Object | Matching slots | Matching direct branches |
| --- | ---: | ---: |
| `sass-sm90.cubin`, two kernels | 72/72 | 6/6 |
| `checks.cubin`, seven generated loops | 728/728 | 33/33 |
| `sample.cubin`, two kernels and a helper | 56/56 | 3/3 |
| `arrays.cubin`, `axpy` and `gather` | 56/56 | 2/2 |
| `lanes.cubin`, four kernels with predication and floating-point math | 160/160 | 9/9 |

The replay also generates `operands.raw` by varying predicates, register
numbers, modifiers and reuse flags independently. All 1,545 generated slots
matched the reference. These combinations test how the decoder reads
individual fields. They do not measure instruction frequency in real kernels.

See the [original experiment](../../docs/evidence/sm90-listing.md)
for the profile evidence, the branch calculation and the reasons
automatic selection is disabled.
