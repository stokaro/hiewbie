# Base64 text

Finds Base64 sequences in up to 64 KiB starting at the cursor and lists the
printable text they decode to. A finding points to the encoded bytes in the open
file. This is a read-only analysis; it does not replace those bytes.

It requires the [Base64 decoder service](../base64-decoder/README.md). Load the
service first, then this module.

## Native demonstration

![Base64 text in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the files

Download [base64-text.hxe](base64-text.hxe) and
[base64-text.wasm](base64-text.wasm), plus
[base64-decoder.hxe](../base64-decoder/base64-decoder.hxe) and
[base64-decoder.wasm](../base64-decoder/base64-decoder.wasm). On GitHub, open each
file and use **Download raw file**. Keep the filenames unchanged, keep each
manifest beside its module, and get each pair from the same repository revision.
The manifests check the modules' SHA-256 hashes. Both modules are already built;
Rust is not needed.

Save this text as `encoded.txt` for a small example:

```text
SGVsbG8sIHdvcmxkIQ==
```

Starting at offset zero produces one finding with the label `Hello, world!`.

## Use in the browser

1. Open `encoded.txt` in [Hiewbie online](https://online.hiewbie.com/) and put the
   cursor at the start of the text.
2. Choose **Extensions → Load manifest** and select **both**
   `base64-decoder.hxe` and `base64-decoder.wasm` in **one file-chooser selection**.
   Use Command-click on macOS or Ctrl-click on Windows/Linux, then click **Open**.
3. Repeat **Extensions → Load manifest** with both `base64-text.hxe` and
   `base64-text.wasm` selected together. Selecting the two files in separate
   loads does not work.
4. Open **Commands → Advanced commands**, select
   `extension.base64-text.inspect`, and click **Run**. Loading is the one-time
   registration step; ordinary use goes through the shared command index.
5. Select a finding to jump to its encoded bytes. **F3 Mark in views** marks
   the findings in **Hex** and **Code**; the browser's Text view does not display
   those marks. **Esc** closes the results.

The decoder is a service, so select **Base64 text**, not **Base64 decoder**, to
analyze the file. There are no argument fields for this module.

## Use in the native editor

Run `hiewbie encoded.txt` and place the cursor at the start of the region to
scan. Install the service once with **F11** or **Ctrl+N**, then **F2**: enter
the path to `base64-decoder.hxe` and press **Enter**. Use **F2** again to load
`base64-text.hxe`. Their `.wasm` files must remain beside their manifests.
Return to the editor with **Esc**. For ordinary use press **F1**, then **/**,
type `extension.base64-text.inspect`, and press **Enter**. **Enter** on a
finding jumps to it; **F3** marks the findings and **Esc** leaves the results.
The command is disabled with a dependency reason until the decoder is loaded.

## Run from the command line

From the repository root:

```sh
hiewbie --run-extension examples/plugins/base64-text/base64-text.hxe \
  --extension-service examples/plugins/base64-decoder/base64-decoder.hxe \
  --offset 0 --json encoded.txt
```

Use `--offset` to start at another file offset. Without the matching service,
the host refuses the run and asks for a provider of `base64` version 1.

## Limits

- Scans at most 64 KiB from the cursor, rather than the whole file. Move the
  cursor and run it again to inspect another region.
- Candidates must contain at least 16 Base64 characters after trimming to whole
  groups of four. Short examples such as `SGk=` are deliberately ignored.
- Only decodes containing printable ASCII, tabs, carriage returns, or newlines
  are listed, and at least one character must be non-whitespace. Encoded binary
  data and non-ASCII UTF-8 text are not shown.
- Lists at most 128 findings and shows at most 60 decoded characters per label.
  Tabs and line breaks appear as dots in labels.
- Uses the standard Base64 alphabet. It does not join candidates split by
  whitespace and does not support URL-safe Base64. A match is a text heuristic,
  not proof that the original file intended that text to be Base64.

See the [source](src/lib.rs), [plugin index](../README.md), and
[build instructions](../README.md#build).
