# PE checksum

Calculate the PE `CheckSum` value, compare it with the stored field, and
optionally propose the four correct bytes. Use a Windows PE32 or PE32+
executable such as an `.exe`, `.dll` or `.sys`; the browser's default ELF sample
does not have this field.

**Show** reports without changing bytes. **Correct** offers a review before
applying a replacement. A zero stored checksum is reported as **not set**;
this is common for programs that do not require a PE checksum. This field is
separate from a cryptographic signature.

## Native demonstration

![PE checksum in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [pe-checksum.hxe](pe-checksum.hxe) and
[pe-checksum.wasm](pe-checksum.wasm) with GitHub's **Download raw file** button.
Keep the two original filenames in the same directory, from the same revision,
so the manifest checksum matches. The module is already built; no Rust
installation is needed.

## Use in the browser

1. Open [online.hiewbie.com](https://online.hiewbie.com/) and your PE file.
   The cursor position does not matter.
2. Choose **Extensions → Load manifest**. Select **both** `pe-checksum.hxe`
   and `pe-checksum.wasm` in **one file chooser**, using **Command-click** on
   macOS or **Ctrl-click** on Windows/Linux. Choose **Open**; selecting them
   one at a time does not work.
3. Open **Commands → Advanced commands**, select
   `extension.pe-checksum.inspect`, and click **Run**. Leave **Action** at
   **Show** and choose **Run** in the plugin form.
4. Read the stored and computed values. Click the `CheckSum` row to jump to the
   field, or use **F3 Mark in views** to color the reported locations.
5. To correct it, run the plugin again with **Action: Correct**. If the value
   differs, review the proposal and choose **Apply**. **Esc Discard** rejects
   it. No proposal is needed if the field is already correct.
6. Applied bytes remain pending. **F9** saves them into the browser session;
   use **Download copy** and the resulting download link to keep the changed
   file. The original file on disk is not overwritten by the browser.

## Use in the native editor

1. Run `hiewbie program.exe`.
2. For one-time installation, press **F11** or **Ctrl+N**, then **F2**. Enter
   the path to `pe-checksum.hxe` and press **Enter**; keep its `.wasm`
   adjacent. Press **Esc** to return to the editor.
3. Press **F1**, then **/**, type `extension.pe-checksum.inspect`, and press
   **Enter**. Use **Left/Right** to select **Show** or **Correct** in
   **Action**, then press **Enter** to run. The same command remains available
   for read-only inspection; a correction still passes through the normal
   read-only and edit-review checks.
4. For **Correct**, review the four-byte proposal. **Enter** applies it;
   **Esc** in the review discards it. After applying, **F9** saves the file.
   Until then the change belongs to the editor's pending edit transaction.

The replacement preserves the file's length. The manifest uses
`capability=resize` because document-input plugins submit explicit replacement
ranges, including replacements of equal length.
**Esc** closes an inspection result; **Esc** in the edit review discards only
that proposal. Invoke `extension.pe-checksum.inspect` again to re-read the
current pending bytes. Applied bytes remain in the editor transaction until F9
saves them or undo/discard removes them, independently of the result window.

## Run from the command line

From the repository root, calculate and print a report without writing:

```sh
hiewbie --run-extension examples/plugins/pe-checksum/pe-checksum.hxe \
  --extension-argument action=Show --json program.exe
```

`action=Correct` prints a proposal. It does not overwrite the source.
Writing a proposed copy with `--extension-copy` additionally requires a saved
edit permission for this exact module; use the interactive review above for a
first correction. See [edit extensions](../../../docs/commands.md#edit-extensions)
for the permission and copy workflow.

## Results and limits

- **Correct** is green, **not set** is yellow, and **wrong** is magenta when
  findings are marked. The PE signature is cyan.
- The plugin reads the whole current document in chunks, including pending
  edits. Large files take time; the run reports progress and can be canceled.
- **No PE header** means the required signature/optional-header fields were
  not found. It does not claim that every malformed executable is valid.
- The example corrects only `CheckSum`; it does not repair other PE fields or
  create a new digital signature.

[Source](src/lib.rs) · [Build instructions](../README.md#build) ·
[All examples](../README.md)
