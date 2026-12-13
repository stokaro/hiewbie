# PNG chunks

Inspect a PNG image's chunk structure, jump to a chunk, and check its CRC.
The example shows the chunk type and data length and can color the length,
type and CRC fields in the byte views. It inspects the PNG container; it does
not render the image or decompress its pixel data.

Use any ordinary `.png`, for example a PNG screenshot. The file must start
with the PNG signature; changing another image's extension to `.png` is
insufficient. The cursor position does not matter.

## Native demonstration

![PNG chunks in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [png-chunks.hxe](png-chunks.hxe) and
[png-chunks.wasm](png-chunks.wasm) with **Download raw file** on GitHub. Save
both together with the exact filenames, from the same revision, so the
manifest's checksum matches the module. No build is needed to use them.

## Use in the browser

1. Open [online.hiewbie.com](https://online.hiewbie.com/) and open `image.png`.
2. Choose **Extensions → Load manifest**, then select **both** `png-chunks.hxe`
   and `png-chunks.wasm` in **one chooser**. Use **Command-click** on macOS or
   **Ctrl-click** on Windows/Linux to select both files, then choose **Open**.
   Do not load them in separate steps.
3. Open **Commands → Advanced commands**, select
   `extension.png-chunks.inspect`, and choose **Run**.
4. Read the chunk list: a normal image starts with `IHDR`, contains one or more
   `IDAT` chunks, and ends with `IEND`; other chunks may appear too.
5. Click a row to jump to its chunk. Choose **F3 Mark in views** to highlight
   its fields in Hex/Code, then close the results to inspect them.

Once this plugin is loaded, **F8** can open it for a PNG through format
recognition. The plugin's own **F8 Executable inspection** result button opens
the editor's built-in inspection page instead.

## Use in the native editor

1. Run `hiewbie image.png`.
2. Press **F11** or **Ctrl+N**, then **F2**. Enter the path to `png-chunks.hxe`
   and press **Enter**. Keep `png-chunks.wasm` beside it.
3. Return to the editor with **Esc**. Press **F1**, then **/**, type
   `extension.png-chunks.inspect`, and press **Enter**. On later visits with
   the plugin loaded, **F8** also opens it directly for the PNG.
4. Select a chunk row and press **Enter** to go to its bytes. **F3** marks the
   reported fields in the editor's views. **F1** explains the colors and limits.

The file is unchanged by running the plugin or marking its findings.

## Run from the command line

From the repository root:

```sh
hiewbie --run-extension examples/plugins/png-chunks/png-chunks.hxe \
  --json image.png
```

The report contains chunk rows, field findings and a summary of wrong or
unchecked CRCs. Adjust the manifest path for a downloaded plugin pair.

## Colors and limits

| Field | Color when marked |
| --- | --- |
| Chunk length | Yellow |
| Chunk type | Cyan |
| Correct CRC | Green |
| Wrong CRC | Magenta |
| CRC not checked | No assigned color |

The example lists up to **1,000 chunks**, subject to its report buffer, and
checks at most **256 MiB of chunk data** per run. Later checks that do not fit
the budget are labeled **CRC not checked**, not reported as correct. Large
images show progress and the run can be canceled. Truncated chunks, a missing
`IEND`, or bytes after `IEND` are reported in the summary; this is not a complete
PNG conformance check or a repair tool.

[Source](src/lib.rs) · [Build instructions](../README.md#build) ·
[All examples](../README.md)
