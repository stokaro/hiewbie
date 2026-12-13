# Same bytes nearby

`same-bytes` looks for copies of the **four bytes at the cursor** within
32 KiB before and after it. Use it to spot repeated constants, record tags,
or raw pointer bytes. Its resident list updates as you move the cursor or edit
the document, while the ordinary editor remains usable. It does not edit the
file.

## Native demonstration

![Same bytes nearby in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [same-bytes.hxe](same-bytes.hxe) and [same-bytes.wasm](same-bytes.wasm)
using **Download raw file** on each GitHub file page. Put both in one
directory with these exact names and take both from the same revision. The
manifest contains the module's filename and SHA-256. The module is already
built, so you do not need to install Rust.

## Try a small input

```sh
printf 'ABCD----ABCD----ABCD' > same-demo.bin
```

Place the cursor on the first `A` at offset **0**. Its next four bytes are
`41 42 43 44` (`ABCD`); expect two matches at offsets **0x08** and **0x10**.
The original four bytes at the cursor are not reported as a copy.

## Use it in the browser

1. Open `same-demo.bin` in [online.hiewbie.com](https://online.hiewbie.com/),
   choose **Hex** (or **Code**) in the view controls, and place the cursor at
   offset 0. The browser's **Text** view does not display extension marks.
2. Choose **Extensions → Load manifest**. Select **both `same-bytes.hxe`
   and `same-bytes.wasm` in one chooser**, then open them. Hold **Command**
   on macOS or **Ctrl** on Windows/Linux to select both files.
   Selecting them in separate dialogs does not work.
3. Open **Commands → Advanced commands**, select
   `extension.same-bytes.open`, and click **Run**.
4. Move the cursor through the bytes. The resident list is replaced with the
   matches for the new four-byte value. Click a row, press **Enter**, or
   double-click it to navigate.
5. Click **← Editor** or press **Esc** to return focus without disabling the
   tool. Use the filename-bar toggle to focus it again and **×** to close it.

The legacy explicit Extensions run still produces a one-time findings list;
**F3 Mark in views** marks those findings in Hex or Code. It is separate from
the resident command.

## Use it in the native editor

1. Run `hiewbie --offset 0 same-demo.bin`.
2. Install it once with **F11** or **Ctrl+N**, then **F2**. Enter the path to
   `same-bytes.hxe`, keep the `.wasm` beside it, and return with **Esc**.
3. Press **F1**, then **/**, type `extension.same-bytes.open`, and press
   **Enter**. Installed manifests are discovered by this command index without
   opening F11 in later sessions.
4. Move the cursor in Hex or Decode. The resident list follows the cursor;
   document edits update it too. **Enter** on a row navigates to that copy.
5. **Tab** focuses the list from the editor. **Esc** returns focus to the
   editor; another **Esc** closes the unfocused list and disables the tool for
   this document.

At 80 columns the list is a focusable page. At 96 columns or wider it stays
beside the byte view. An explicit F11 run remains available as a one-time
findings report, but it does not open the resident list.

## What is compared

The match is four exact bytes, independent of byte order or instruction
meaning. It searches only the nearby window, not the entire document, even
though its manifest uses `input=document` to read around the cursor.
At most **128 non-overlapping copies on each side** are reported.

There must be four bytes available at the cursor. Near end of file the
plugin can report **Place the cursor on four bytes**; move back far enough
to provide all four. Matches need to fit entirely within the search window.

## Run from the command line

From the repository root, with `hiewbie` installed:

```sh
hiewbie --run-extension examples/plugins/same-bytes/same-bytes.hxe \
    --offset 0 --json same-demo.bin
```

This performs one run at the requested offset. The resident lifecycle requires
the interactive editor.

See the [source](src/lib.rs) and [build instructions](../README.md#build).
