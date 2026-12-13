# Entropy of sections

`section-entropy` lists the sections of an executable with their name, virtual
address, size in the file, and byte entropy. It uses the executable metadata
already recognized by Hiewbie. It can help identify sections worth inspecting
more closely, and does not change the document.

Use a recognized executable such as a PE, ELF or Mach-O file. If Hiewbie has
mapped regions but no section table, the plugin analyzes those regions instead.
For arbitrary data without executable metadata, use
[entropy-map](../entropy-map/README.md).

## Native demonstration

![Entropy of sections in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [section-entropy.hxe](section-entropy.hxe) and
[section-entropy.wasm](section-entropy.wasm) using **Download raw file** on
each GitHub file page. Keep both in the same directory with their original
names and download them from the same revision. The manifest checks the
module's SHA-256. The checked-in `.wasm` is ready to use without Rust.

## Use it in the browser

1. Open an executable in [online.hiewbie.com](https://online.hiewbie.com/).
   The built-in ELF sample is also a suitable starting point.
2. Choose **Extensions → Load manifest**. Select **both
   `section-entropy.hxe` and `section-entropy.wasm` in the same file chooser**,
   then open them. Hold **Command** on macOS or **Ctrl** on Windows/Linux
   to select both. The files cannot be loaded separately.
3. Open **Commands → Advanced commands**, select
   `extension.section-entropy.analyze`, and choose **Run**.
4. Wait for the sections to appear. Once analysis finishes, click a row to
   jump to its file bytes. Sections with no file bytes are informational rows.
5. To highlight sections reported as high entropy, use **F3 Mark in views**
   and view the file in **Hex** or **Code**; the browser's **Text** view does
   not display these marks. **Esc Stop** during a long run keeps the rows
   already calculated.

## Use it in the native editor

1. Open an executable, for example `hiewbie program.exe`.
2. Press **F11** or **Ctrl+N**, then **F2**. Enter the path to
   `section-entropy.hxe` and press **Enter**. Keep its `.wasm` beside it.
3. Return to the editor with **Esc**. Press **F1**, then **/**, type
   `extension.section-entropy.analyze`, and press **Enter**.
4. Select a section with file bytes and press **Enter** to jump to it.
   **Tab** switches to the findings; **F3** marks them in the editor views.
5. **Esc** during analysis stops the remaining work and retains completed rows.

The cursor and any marked block do not restrict the analysis.

## Read the result

Rows show the section name, virtual address when known, file size in hex,
and entropy in bits per byte. A section existing only in memory has no bytes
to inspect and no entropy value. Sections above **7.50 bits per byte** receive
the warning color and a finding.

High entropy can occur in compressed or encrypted content, but this measure
alone does not identify a packer, prove encryption, or unpack the data.
Low entropy also does not establish that a section is ordinary executable code.

At most **128 sections or mapped regions** are analyzed. The plugin reads up
to 256 KiB of the editor's metadata and shows at most 20 characters of each
section name. If it says **The editor knows no sections of this file**, open
a recognized executable or use the whole-file entropy map instead.

## Run from the command line

From the repository root, with `hiewbie` installed:

```sh
hiewbie --run-extension examples/plugins/section-entropy/section-entropy.hxe \
    --json program.exe
```

See the [source](src/lib.rs) and [build instructions](../README.md#build).
