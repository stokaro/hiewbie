# Differences from a file

`file-diff` compares the open file against another file at the **same byte
offsets**. It reports differing ranges, shows bytes from both sides, and can
mark those ranges in the editor. It does not change either file.

Use it to compare two versions of a binary or two same-layout data files.
It does not align moved or inserted data and does not create a patch.

## Native demonstration

![Differences from a file in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [file-diff.hxe](file-diff.hxe) and [file-diff.wasm](file-diff.wasm)
using **Download raw file** on each GitHub file page. Keep both in one
directory with their exact filenames and download them from the same
revision, because the manifest checks the module's SHA-256. The module is
already compiled; no Rust installation is needed.

## Try two small files

Create these files in a shell:

```sh
printf 'ABCDEF' > before.bin
printf 'ABXDEF' > after.bin
```

Open `before.bin` as the document and choose `after.bin` as **Other file**.
Expect one difference at offset **2**, length **1**: `43` here and `58` in
the other file (`C` versus `X`).

## Use it in the browser

1. Open `before.bin` in [online.hiewbie.com](https://online.hiewbie.com/).
2. Choose **Extensions → Load manifest** and select **both `file-diff.hxe`
   and `file-diff.wasm` together in the same chooser**. Hold **Command** on
   macOS or **Ctrl** on Windows/Linux, select both, and open them.
   Loading the plugin files one at a time does not work.
3. Open **Commands → Advanced commands**, select
   `extension.file-diff.compare`, and click **Run**. Loading is the one-time
   registration step; ordinary comparisons use the shared command index.
4. In the **Other file** field, choose `after.bin`, then click **Run**.
   This is a separate file picker for the comparison input, after the plugin
   has been loaded.
5. Click a result to inspect it. Use **F3 Mark in views** to underline the
   differences in **Hex** or **Code**. The browser's **Text** view does not
   display these marks.

## Use it in the native editor

1. Run `hiewbie before.bin`.
2. Press **F11** or **Ctrl+N**, then **F2**, enter the path to `file-diff.hxe`,
   and press **Enter**. Leave `file-diff.wasm` beside the manifest.
3. Return to the editor with **Esc**. Press **F1**, then **/**, type
   `extension.file-diff.compare`, and press **Enter**.
4. Enter the path to `after.bin` in **Other file**, then press **Enter**.
5. Select a row and press **Enter** to jump to the difference. **F3** marks
   the reported differences in the editor views.

## Read the result and limits

Each row gives the offset, range length, and up to eight bytes from each file.
Differences separated by fewer than four equal bytes are grouped into one
range. The report stops at **1,000 differing ranges**.

The second file is limited to **64 MiB**. Comparison scans the common length
of both files; if their lengths differ, the summary states which file has
extra bytes. Those trailing bytes are not additional byte-by-byte result rows.
The cursor and marked block do not limit this whole-file comparison.
**Esc** closes the result without changing either file. Invoke
`extension.file-diff.compare` again to choose another comparison input; the
last accepted field value is retained for that loaded plugin session.

## Run from the command line

From the repository root, with `hiewbie` installed:

```sh
hiewbie --run-extension examples/plugins/file-diff/file-diff.hxe \
    --extension-argument other=after.bin --json before.bin
```

`other` is the argument ID; its value is a path to the comparison file.

See the [source](src/lib.rs) and [build instructions](../README.md#build).
