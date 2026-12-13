# Dwords in a range

Finds little-endian 32-bit values between two inclusive bounds in up to 64 KiB
from the cursor. Each result points to the four bytes that contain the value.
It is useful for locating candidate table entries or values in a known range;
it does not change the document.

## Native demonstration

![Dwords in a range in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the files

Download [dwords-in-range.hxe](dwords-in-range.hxe) and
[dwords-in-range.wasm](dwords-in-range.wasm). On GitHub, open each file and use
**Download raw file**. Keep the filenames unchanged, obtain both from the same
repository revision, and keep them in one directory. The manifest names the
module and checks its SHA-256. The Wasm file is prebuilt; no Rust installation
is needed.

## Arguments and example

| Field | CLI argument | Initial value |
| --- | --- | --- |
| **Lowest value** | `low` | `400000` hexadecimal |
| **Highest value** | `high` | `40FFFF` hexadecimal |

Numbers are hexadecimal by default. Append `t` for decimal, for example
`4198400t` for `401000` hexadecimal. Both bounds are included.

Create `sample.bin` containing these eight bytes, then start at its first byte
and enter `401000` through `401FFF`:

```sh
python3 - <<'PY'
from pathlib import Path
Path('sample.bin').write_bytes(bytes.fromhex('00 10 40 00 FF FF FF FF'))
PY
```

The result contains one finding at the first byte, with length four and the
label `dword 00401000`. The displayed position is the location of that value,
not an automatic jump to address `00401000`.

## Use in the browser

1. Open the file in [Hiewbie online](https://online.hiewbie.com/) and place the
   cursor at the start of the region to scan.
2. Choose **Extensions → Load manifest**. Select **both** `dwords-in-range.hxe`
   and `dwords-in-range.wasm` in **one file-chooser selection**, using
   Command-click on macOS or Ctrl-click on Windows/Linux, then click **Open**.
   The loader does not combine files chosen in separate loads.
3. Open **Commands → Advanced commands**, select
   `extension.dwords-in-range.find`, and click **Run**. Loading through
   Extensions is a one-time registration step; ordinary use goes through the
   shared command index.
4. Fill in **Lowest value** and **Highest value**, then click **Run**.
5. Select a finding to jump to its four bytes, or use **F3 Mark in views** to
   mark the findings in **Hex** and **Code**. The browser's Text view does not
   display those marks. **Esc** closes the results.

## Use in the native editor

Run `hiewbie sample.bin` and move to the desired starting offset. Install the
plugin once with **F11** or **Ctrl+N**, then **F2**: enter the path to
`dwords-in-range.hxe`, press **Enter**, and keep `dwords-in-range.wasm` beside
it. Return to the editor with **Esc**. For ordinary use press **F1**, then
**/**, type `extension.dwords-in-range.find`, and press **Enter**. Enter the two
bounds in the form and press **Enter** to run it. **Enter** on a finding jumps
to the bytes; **F3** marks the findings in the document. An installed manifest
is discovered when the command index first opens in later sessions.

## Run from the command line

From the repository root:

```sh
hiewbie --run-extension examples/plugins/dwords-in-range/dwords-in-range.hxe \
  --offset 0 --extension-argument low=401000 \
  --extension-argument high=401FFF --json sample.bin
```

Omitted arguments use the manifest's initial values. Use `--offset` to select
another starting point. This module takes a cursor window, so do not pass
`--extension-block`.

## Limits

- Checks every four-byte window, including unaligned and overlapping values.
  It does not restrict findings to four-byte-aligned positions.
- Scans at most 64 KiB from the cursor. A file shorter than four available
  bytes has no matching value.
- Counts all matches in that window but lists only the first 256. The summary
  states when the list is limited.
- Interprets only little-endian 32-bit values, regardless of the file's detected
  architecture. It does not identify pointers, validate addresses, or decode
  64-bit values.
- A lower bound above the upper bound produces an explanatory message and no
  findings.

See the [source](src/lib.rs), [plugin index](../README.md), and
[build instructions](../README.md#build).
