# Int3 padding to NOP

Finds runs of at least four `CC` bytes in a marked block and proposes replacing
those bytes with `90`. In x86 code these byte values encode INT3 and NOP. The
replacement has the same length and changes no bytes outside the selected block.
The host presents the proposal before applying it.

## Native demonstration

![Int3 padding to NOP in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the files

Download [int3-to-nop.hxe](int3-to-nop.hxe) and
[int3-to-nop.wasm](int3-to-nop.wasm). On GitHub, open each file and use
**Download raw file**. Keep their filenames unchanged and download both from
the same repository revision. The manifest names the module and verifies its
SHA-256. Keep the pair in one directory. The Wasm module is prebuilt; no Rust
installation is needed.

## Example

Create `sample.bin` containing these ten bytes, then mark the whole sample:

```sh
python3 - <<'PY'
from pathlib import Path
Path('sample.bin').write_bytes(bytes.fromhex('00 CC CC CC CC 00 CC CC CC 00'))
PY
```

The proposal changes the run of four and leaves the run of three alone:

```text
00 90 90 90 90 00 CC CC CC 00
```

The result reports `1 int3 runs become NOP`, with one finding at offset `1`,
length `4`. The document length stays ten bytes.

## Use in the browser

1. Open the sample in [Hiewbie online](https://online.hiewbie.com/), switch to
   **Hex** or **Code**, and mark the block with `*` at its first and last bytes.
2. Choose **Extensions → Load manifest**. Select **both** `int3-to-nop.hxe`
   and `int3-to-nop.wasm` in **one file-chooser selection**. Use Command-click
   on macOS or Ctrl-click on Windows/Linux, then click **Open**. Do not load
   the two files in separate selections.
3. Open **Commands → Advanced commands**, select
   `extension.int3-to-nop.replace`, and click **Run**. The command is available
   only for an editable document with a completed block.
4. Review the changed ranges and byte preview. Click **Apply** to accept once,
   or **Esc Discard** to leave the document unchanged.
5. Applied bytes are pending edits. Close the results and use **F9** to save
   them in the browser session, then **Download copy** and its download link
   to keep the changed file. This does not overwrite the original local file.
   **Undo** reverts the applied operation.

## Use in the native editor

Run `hiewbie sample.bin`, switch to Hex or Decode, and mark the first and last
bytes of the block with `*`. For one-time installation, press **F11** or
**Ctrl+N**, then **F2**, enter the path to `int3-to-nop.hxe`, and press
**Enter**. Keep `int3-to-nop.wasm` beside the manifest and press **Esc** to
return to the editor. For ordinary use, press **F1**, then **/**, type
`extension.int3-to-nop.replace`, and press **Enter**.

At the review, **Enter** applies this proposal once; **Esc** discards it.
Applying stages one undoable edit. **F9** saves it to disk, and **Ctrl+Z**
undoes it. No bytes are saved merely by running the module.

## Preview from the command line

From the repository root, for the ten-byte sample:

```sh
hiewbie --run-extension examples/plugins/int3-to-nop/int3-to-nop.hxe \
  --extension-block 0:A --json sample.bin
```

Block offsets are hexadecimal and the end is excluded: `0:A` selects ten
bytes. The command reports findings and the proposed edit without changing the
source. `--extension-copy output.bin` can save a separate changed copy only
after an **Always** edit decision has been saved in the native editor for the
exact module revision. The destination must be a new file.

## Limits

- Requires a completed block of 1 through 65,536 bytes in Hex or Decode/Code;
  larger blocks are refused.
- The four-byte minimum is fixed. A run cut by the block boundary is considered
  only within the selection.
- Changes at most 256 runs. The scan stops at that limit so every changed run
  has a finding; later runs remain unchanged and the summary says so.
- It recognizes a byte pattern, not the purpose of the bytes. It does not
  verify the file architecture or distinguish padding from intentional code or
  data. It does not recalculate file checksums.

For read-only inspection, use [Int3 padding runs](../int3-runs/README.md).
See also the [source](src/lib.rs), [plugin index](../README.md), and
[build instructions](../README.md#build).
