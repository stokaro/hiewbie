# Hex text to bytes

Converts a marked block of hexadecimal text into the bytes it represents. It
proposes a replacement of the whole block, so accepting it makes the document
shorter and moves the following bytes. The proposal is reviewed before it is
applied.

## Native demonstration

![Hex text to bytes in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the files

Download [hex-to-bytes.hxe](hex-to-bytes.hxe) and
[hex-to-bytes.wasm](hex-to-bytes.wasm). On GitHub, open each file and use
**Download raw file**. Keep their filenames unchanged and take both from the
same repository revision. The manifest names the module and checks its SHA-256.
Keep the pair together in one directory. The module is already built; Rust is
not needed.

## Example

Save exactly this ASCII text as `hex.txt`, without a trailing newline:

```text
4D 5A 90 00
```

Select all eleven characters. The proposal replaces them with four bytes
`4D 5A 90 00`, reports `11 characters spell 4 bytes`, and makes the file seven
bytes shorter. These are raw output bytes, not another string of hex digits.

## Use in the browser

1. Open `hex.txt` in [Hiewbie online](https://online.hiewbie.com/). Switch to
   **Hex** or **Code** and mark the text with `*` at its first and last bytes.
   For the example, select offsets `0` through `A`, including the spaces.
2. Choose **Extensions → Load manifest**. Select **both** `hex-to-bytes.hxe`
   and `hex-to-bytes.wasm` in **one file-chooser selection**. Use Command-click
   on macOS or Ctrl-click on Windows/Linux, then click **Open**. Loading them
   separately does not work.
3. Open **Commands → Advanced commands**, select
   `extension.hex-to-bytes.decode`, and click **Run**. Loading through
   Extensions is installation; ordinary decoding uses this selection-aware
   command.
4. Check the proposed replacement and length change. Click **Apply** to accept
   this proposal once, or **Esc Discard** to leave the document unchanged.
5. Applied bytes remain pending. Close the results and use **F9** to save them
   in the browser session. Use **Download copy**, then its download link, to
   keep a separate file on disk. The browser does not overwrite the original
   local file. **Undo** reverts the applied operation.

## Use in the native editor

Run `hiewbie hex.txt`, switch to Hex or Decode, and mark the first and last
bytes of the text with `*`. For one-time installation, press **F11** or
**Ctrl+N**, then **F2**, enter the path to `hex-to-bytes.hxe`, and press
**Enter**. Keep `hex-to-bytes.wasm` beside it and press **Esc** to return to the
editor. For ordinary use, press **F1**, then **/**, type
`extension.hex-to-bytes.decode`, and press **Enter**. The command is disabled
without a completed block or when the document cannot be edited.

At the review, **Enter** applies the proposal once and **Esc** discards it.
Applying stages one undoable edit; **F9** saves the changed document to disk
and **Ctrl+Z** undoes the edit. Review the reported movement of following bytes
before saving a file whose internal offsets matter.

## Preview from the command line

From the repository root, for the eleven-character example:

```sh
hiewbie --run-extension examples/plugins/hex-to-bytes/hex-to-bytes.hxe \
  --extension-block 0:B --json hex.txt
```

Block offsets are hexadecimal and the end is excluded: `0:B` selects eleven
bytes. This command reports the proposed edit and does not change the source.
`--extension-copy output.bin` can write a separate changed copy only after an
**Always** edit decision has been saved in the native editor for this exact
module revision. It refuses to overwrite an existing destination.

## Limits and rejected input

- Requires a completed block of 1 through 65,536 bytes in Hex or Decode/Code.
  Larger blocks are refused.
- Accepts `0–9`, `a–f`, and `A–F`, plus spaces, tabs, carriage returns, and
  line feeds. Whitespace is ignored even between the two digits of a byte.
- `0x` prefixes, commas, separators such as `:`, and other characters are
  rejected. The result points to the first invalid character.
- An odd number of digits reports `The last byte has only one digit`; a block
  containing only whitespace reports `The block has no digits`. Neither case
  proposes a change.
- This is a byte conversion, not a format-aware rewrite: it does not update
  file headers, lengths, checksums, or addresses elsewhere in the document.

See the [source](src/lib.rs), [plugin index](../README.md), and
[build instructions](../README.md#build).
