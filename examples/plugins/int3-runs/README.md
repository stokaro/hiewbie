# Int3 padding runs

Lists runs of four or more consecutive `CC` bytes in up to 64 KiB from the
cursor. In x86 code, `CC` is the one-byte INT3 instruction and compilers may use
runs of it as padding. This module only reports the byte pattern; it does not
edit the file or establish that a run is padding.

## Native demonstration

![Int3 padding runs in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the files

Download [int3-runs.hxe](int3-runs.hxe) and [int3-runs.wasm](int3-runs.wasm).
On GitHub, open each file and use **Download raw file**. Keep both filenames
unchanged and download the pair from the same repository revision. The manifest
names the module and verifies its SHA-256. Keep the two files in one directory.
The Wasm module is prebuilt; Rust is not needed to use it.

## Example

Create `sample.bin` containing these ten bytes and place the cursor at offset
zero:

```sh
python3 - <<'PY'
from pathlib import Path
Path('sample.bin').write_bytes(bytes.fromhex('00 CC CC CC CC 00 CC CC CC 00'))
PY
```

The result lists one `int3 padding` finding at offset `1`, length `4`. The later
run contains only three `CC` bytes and is ignored. The file remains unchanged.

## Use in the browser

1. Open a file in [Hiewbie online](https://online.hiewbie.com/) and put the
   cursor at the start of the region to inspect.
2. Choose **Extensions → Load manifest**. Select **both** `int3-runs.hxe`
   and `int3-runs.wasm` in **one file-chooser selection**; use Command-click
   on macOS or Ctrl-click on Windows/Linux, then click **Open**. Two separate
   selections do not work.
3. Open **Commands → Advanced commands**, select
   `extension.int3-runs.find`, and click **Run**. Loading through Extensions is
   a one-time registration step; the command has no argument fields.
4. Select a finding to jump to its bytes. **F3 Mark in views** marks the
   findings in **Hex** and **Code**; the browser's Text view does not display
   those marks. **Esc** closes the results.

## Use in the native editor

Run `hiewbie sample.bin` and move the cursor to the desired starting offset.
Install the plugin once with **F11** or **Ctrl+N**, then **F2**: enter the path
to `int3-runs.hxe`, press **Enter**, and keep `int3-runs.wasm` beside it. Return
to the editor with **Esc**. For ordinary use press **F1**, then **/**, type
`extension.int3-runs.find`, and press **Enter**. **Enter** on a finding jumps to
it, **F3** marks the findings, and **Esc** leaves the results. An installed
manifest is discovered when the command index first opens in later sessions.

## Run from the command line

From the repository root:

```sh
hiewbie --run-extension examples/plugins/int3-runs/int3-runs.hxe \
  --offset 0 --json sample.bin
```

`--offset` selects the beginning of the scan. A plain value is hexadecimal, so
`--offset 1000` starts at file offset `0x1000`. Omit `--json` for a text report.
This module takes a cursor window, so `--extension-block` is not accepted.

## Limits

- Scans at most 64 KiB from the cursor. A run crossing the input boundary is
  represented only by the bytes inside that window.
- Reports at most 256 runs, stopping once that limit is reached. The summary
  starts with `First` if input remains unscanned.
- The four-byte minimum is fixed; single INT3 bytes and runs of two or three
  bytes are ignored.
- It searches raw bytes without checking executable sections, architecture,
  instruction boundaries, or whether the bytes are code or data.

For a separate example that proposes replacements in a selected block, see
[Int3 padding to NOP](../int3-to-nop/README.md). See also the [source](src/lib.rs),
[plugin index](../README.md), and [build instructions](../README.md#build).
