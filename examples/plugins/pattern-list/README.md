# Patterns from a file

`pattern-list` searches the next **64 KiB from the cursor** for byte patterns
you provide in a separate text file. It reports named matches that you can
jump to or mark in the editor. It accepts any binary input and does not change
its contents.

## Native demonstration

![Patterns from a file in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [pattern-list.hxe](pattern-list.hxe) and
[pattern-list.wasm](pattern-list.wasm) using **Download raw file** on each
GitHub file page. Keep the two files in one directory with their exact names;
download both from the same revision so the manifest's SHA-256 matches.
The module is already compiled; Rust is only needed if you want to rebuild it.

## Prepare a pattern list

Each line has a name, a colon, and space-separated hexadecimal bytes.
Use `??` to match any one byte. Blank lines and lines beginning with `#`
are ignored.

For a complete small example, save this as `patterns.txt`:

```text
# AB followed by any two bytes
AB record: 41 42 ?? ??
```

Create an input file:

```sh
printf 'AB12AB34' > pattern-demo.bin
```

Run the plugin with the cursor at offset **0** and choose `patterns.txt`.
Expect two **AB record** findings, at offsets **0** and **4**, each four
bytes long.

## Use it in the browser

1. Open `pattern-demo.bin` in [online.hiewbie.com](https://online.hiewbie.com/)
   and place the cursor at the first byte.
2. Choose **Extensions → Load manifest**. Select **both `pattern-list.hxe`
   and `pattern-list.wasm` together in one chooser**, then open them.
   Hold **Command** on macOS or **Ctrl** on Windows/Linux to select both.
   Loading them separately does not work.
3. Open **Commands → Advanced commands**, select
   `extension.pattern-list.find`, and click **Run**. Loading through Extensions
   is a one-time registration step.
4. In **Pattern file**, choose `patterns.txt`, then click **Run**. This picker
   selects your search definitions, not another plugin file.
5. Click a finding to jump to it, or use **F3 Mark in views** to underline
   the matches in **Hex** or **Code**. The browser's **Text** view does not
   display these marks.

## Use it in the native editor

1. Run `hiewbie --offset 0 pattern-demo.bin`.
2. Install the plugin once with **F11** or **Ctrl+N**, then **F2**. Enter the
   path to `pattern-list.hxe` and press **Enter**. Its `.wasm` must be beside
   it. Return to the editor with **Esc**.
3. Press **F1**, then **/**, type `extension.pattern-list.find`, and press
   **Enter**.
4. Enter the path to `patterns.txt` in **Pattern file**, then press **Enter**.
5. Select a finding and press **Enter** to jump to its bytes. **F3** marks
   the matches in the editor views.

An installed manifest is discovered when the command index first opens in
later sessions.
**Esc** closes the result. Invoke `extension.pattern-list.find` again to choose
another pattern list or scan from a new cursor; closing or unloading clears the
plugin's transient marks without removing user-owned annotations.

## Limits and troubleshooting

- The search window begins at the cursor and ends after 64 KiB or at end of
  file. Move the cursor and rerun to inspect another window. A pattern crossing
  the end of the window cannot match in that run.
- The pattern file can contain at most **1 MiB**. Each pattern is **1–32 bytes**
  and must contain at least one concrete byte; an all-wildcard pattern is skipped.
- Names must contain **1–48 printable ASCII characters**. Byte tokens must be
  exactly two hex digits or `??`.
- Malformed lines are skipped and counted as **lines not understood** in the
  summary. At most **200 matches** are reported.
- These are literal byte patterns with whole-byte wildcards, not regular
  expressions or disassembly-aware instruction patterns.

## Run from the command line

From the repository root, with `hiewbie` installed:

```sh
hiewbie --run-extension examples/plugins/pattern-list/pattern-list.hxe \
    --extension-argument patterns=patterns.txt --offset 0 --json pattern-demo.bin
```

See the [source](src/lib.rs) and [build instructions](../README.md#build).
