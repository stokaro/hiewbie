# MZ and PE headers

Inspect the fields of a DOS `MZ` header and, when present in the input window,
the PE signature and COFF file header. Field rows jump to their bytes. This is
the folding header viewer shown in the plugin demonstrations.

Use a DOS executable or a Windows PE file (`.exe`, `.dll` or `.sys`). **Put the
cursor on its `MZ` signature**, normally at file offset `0`. The browser's
default ELF sample is not a suitable input for this plugin.

## Native demonstration

![MZ and PE headers in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [mz-header.hxe](mz-header.hxe) and [mz-header.wasm](mz-header.wasm).
On each GitHub file page, choose **Download raw file**. Keep both in the same
directory with their exact names and take them from the same revision: the
manifest checks the module's SHA-256. These files are ready to use; compilation
is optional.

## Use in the browser

1. Open [online.hiewbie.com](https://online.hiewbie.com/) and open your DOS or
   Windows executable. Go to offset `0`, where the first bytes should be
   `4D 5A` (`MZ`).
2. Choose **Extensions → Load manifest**.
3. Select **both `mz-header.hxe` and `mz-header.wasm` in that one file chooser**.
   On macOS, hold **Command** while clicking the second file; on Windows/Linux,
   hold **Ctrl**. Then choose **Open**. Do not load one file and then the other.
4. Open **Commands → Advanced commands**, select
   `extension.mz-header.inspect`, and choose **Run**.
5. Click a field such as `e_lfanew` to jump to it. Click a section title to fold
   or unfold its fields. The **F5 Fold** and **F6 Unfold** buttons operate on
   both sections.

## Use in the native editor

1. Run `hiewbie --offset 0 program.exe`.
2. Press **F11** or **Ctrl+N**, then **F2**. Enter the path to `mz-header.hxe`
   and press **Enter**. The loader finds the adjacent `mz-header.wasm`.
3. Return to the editor with **Esc**. Press **F1**, then **/**, type
   `extension.mz-header.inspect`, and press **Enter**.
4. Use the arrow keys to select a field and **Enter** to jump to it. **Space**
   or **Enter** on a section title folds/unfolds that section. **F5** folds both
   and **F6** unfolds both. **Tab** switches between the custom view and the
   signature findings.

When present, **Decode the DOS program** switches to Code at the DOS program
and **Mark this header as a block** selects the PE signature plus its 20-byte
COFF header. These actions change the view/selection, not file bytes. The plugin
remembers folded sections between runs using its private storage.
**Esc** closes the result. Reopen it with `extension.mz-header.inspect`; folded
sections remain as stored until the plugin's private data is removed with F6 or
the browser's corresponding clear action. Unloading removes the command and any
open view, but does not silently rewrite the file.

## Run from the command line

From the repository root:

```sh
hiewbie --run-extension examples/plugins/mz-header/mz-header.hxe \
  --offset 0 --json program.exe
```

This prints the header rows and signature findings without opening the editor.
Replace the manifest path if you saved the two plugin files elsewhere.

## What to expect

For a PE file, the view has **DOS header** and **PE file header** sections.
`e_lfanew` is at offset `0x3C` relative to the selected `MZ`; following that row
goes to the pointer field. The `Signature` row in the PE section goes to the
`PE\0\0` signature itself. Signature findings can also be marked with **F3**.

The plugin reads only **64 KiB from the cursor**. It does not show the PE
optional header, section table or imports. If the PE header lies beyond this
window, the DOS fields still appear with an explicit message. **No DOS header
at the cursor** means the starting bytes are not a complete `MZ` header; go back
to the signature before running it again.

[Source](src/lib.rs) · [Build instructions](../README.md#build) ·
[Demonstrations and all examples](../README.md)
