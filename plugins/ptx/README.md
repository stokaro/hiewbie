# NVIDIA PTX

Jump to PTX entry points, functions, parameters and local labels in Text or Hex.

Load [ptx.hxe](ptx.hxe) from Extensions with F11 and F2, or put it in your
[extensions folder](https://docs.hiewbie.com/edge/plugins/use/). Open the
[source sample](../../tests/fixtures/gpu/source.ptx) and run **NVIDIA PTX**
from Extensions or the command list (`extension.ptx.browse`). In the
browser, load the same file in Extensions.

- Enter on a function opens its name. Each argument and return value has
  its own source range. A prototype ends in a semicolon. An external
  declaration has `.extern`. A body starts with a brace.
- On a branch, the left column is the destination. The second offset tells
  you where the branch occurs. Both `fill` and `clear` branch to `done`
  in this example. Enter on `bra.uni` goes to the second `done`, at byte
  174h in the LF file. Backspace returns to the previous position.
- A question mark means the label is missing or ambiguous. The plugin
  follows only `bra` and `bra.uni` within one function. It never follows
  an indirect call. Use `n` and `p` for the next and previous 128 rows.
- Text stays in Text. Hex and Decode open the bytes in Hex. The plugin
  runs on request and leaves F8 and the selected instruction set alone.

For a JSON report with decimal byte ranges, run

```sh
hiewbie --json --run-extension plugins/ptx/ptx.hxe tests/fixtures/gpu/source.ptx
```

The index reads up to 512 KiB from the current document, including pending
edits. It counts original bytes through comments, tabs, quoted text and CRLF.
A final NUL or zero padding from an extracted member is accepted. A module
must begin with `.version` and `.target sm_…`. An optional `.address_size`
must give 32 or 64. The reader recognizes the PTX 8.0 forms in the example
and skips unknown directives. It reports an incomplete signature, body,
comment or string at its byte offset. It indexes at most 65,536 tokens
and 8,192 rows. Long labels end in `~` and still point to the full name.

This is a source browser. It does not validate instructions, run a
preprocessor, assemble PTX, execute code or interpret SASS. The [PTX ISA
reference](https://docs.nvidia.com/cuda/parallel-thread-execution/) describes
the source language. No CUDA tools are needed to build or use the plugin.

```sh
cargo test --locked --manifest-path plugins/ptx/Cargo.toml
sh plugins/build.sh ptx --check
```
