# Names as a C header

Export the names attached to the open file as C `#define` lines. Each value is
the name's mapped virtual address when available; otherwise it is the file
offset, marked with a `/* file offset */` comment. This is useful for carrying
labels from Hiewbie into a small analysis tool or source file.

The plugin uses the current Names annotations, not every symbol parsed from an
executable. Add names yourself, import them, or keep another plugin's findings
in Names first. Comments and color marks are not exported as definitions.

## Native demonstration

![Names as a C header in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [names-to-header.hxe](names-to-header.hxe) and
[names-to-header.wasm](names-to-header.wasm) using **Download raw file** on the
GitHub file pages. Keep the original filenames in one directory and download
both from the same revision, so the manifest checksum matches. The Wasm file is
prebuilt; you do not need Rust to use it.

## Use in the browser

1. Open [online.hiewbie.com](https://online.hiewbie.com/) and a file to annotate.
   In Hex or Decode, select a byte and choose **Navigate → Names and annotations
   → Add name**. For a first example, name file offset `0` `file_start`.
2. Choose **Extensions → Load manifest** and select **both**
   `names-to-header.hxe` and `names-to-header.wasm` in **one file chooser**.
   Hold **Command** on macOS or **Ctrl** on Windows/Linux to select the second
   file, then choose **Open**. Separate uploads do not work.
3. Open **Commands → Advanced commands**, select
   `extension.names-to-header.export`, and click **Run**. Loading is the
   one-time registration step; ordinary exports use the command index.
4. Choose **F2 Save … bytes of text** to prepare the output, then click the
   resulting **Download …** link. **Copy** puts the text on the clipboard
   instead, if the browser allows it.

The header is a separate download. To retain the annotations themselves for
another session, use **Export sidecar** in **Names and annotations** as well.

## Use in the native editor

1. Run `hiewbie data.bin`. In Hex, go to the desired byte and press
   **Shift+F12** to add a name such as `file_start`.
2. Press **F11** or **Ctrl+N**, then **F2**. Enter the path to
   `names-to-header.hxe` and press **Enter**; keep the `.wasm` beside it.
3. Return to the editor with **Esc**. Press **F1**, then **/**, type
   `extension.names-to-header.export`, and press **Enter**.
4. Press **F2** in the results and choose a new output file such as `names.h`.
   The inspected file is unchanged.

For a raw binary with `file_start` at offset zero, the header includes:

```c
#define file_start 0x0 /* file offset */
```

**Esc** closes the result without discarding a file already saved or copied.
Invoke `extension.names-to-header.export` again after changing Names to produce
a new snapshot. Unloading removes the command; it does not remove user Names or
previously exported files.

## Run from the command line

First save your annotations in the native editor with **Ctrl+F10**. The CLI
reads the matching annotation sidecar; it cannot see names that exist only in
an unsaved interactive session. Then, from the repository root:

```sh
hiewbie --run-extension examples/plugins/names-to-header/names-to-header.hxe \
  --extension-output names.h --json data.bin
```

`names.h` must be a new output path. `--extension-append names.h` is available
when you deliberately want to append instead. Adjust the manifest path for a
downloaded plugin pair.

## Limits and troubleshooting

- **The file has no names:** add or import Names annotations first. Merely
  opening a file with an executable symbol table is insufficient.
- If a CLI sidecar belongs to another revision of the file, reconcile it in the
  native editor before exporting.
- Characters unsuitable for a C identifier become underscores, and names that
  start with a digit get a leading underscore. Different names can therefore
  produce the same identifier; check the header before compiling it.
- The output consists of definitions, with no include guard or type
  declarations. The example reads up to **4 MiB** of serialized annotations;
  derived output also has the host's **16 MiB** limit.

[Source](src/lib.rs) · [Build instructions](../README.md#build) ·
[Names and sidecars](../../../docs/annotations.md) · [All examples](../README.md)
