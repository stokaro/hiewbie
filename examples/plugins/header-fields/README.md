# HDF1 header fields

`header-fields` shows the header of a small file format on F8. It is the
example of the `format-view` contribution point of
[ADR 0015](../../../docs/adr/0015-extension-contribution-points.md): the
plugin answers F8 with pages of rows. A row can open a child page, and a row
can be a field that F3 changes. The plugin checks the new value and proposes
the bytes to change, the field and the checksum after it. You review the
proposal as any other edit of an extension, and it becomes one undo step.
The plugin never draws and never writes the file itself. It also contributes
the `extension.header-fields.fields` command, which lists the same fields as
rows.

The format, HDF1, is made up for this example. No real program uses it:

| Offset | Length | Field | Kind on the page |
| --- | --- | --- | --- |
| 0 | 4 | `HDF1` | |
| 4 | 1 | version, 1 to 255 | number |
| 5 | 1 | flags: bit 0 payload checksum, bit 1 read-only, bit 2 debug build; bits 3-7 reserved | bits |
| 6 | 2 | load address, big endian | number |
| 8 | 16 | title, ASCII padded with zero bytes | text |
| 18h | 1 | region: 0 any, 1 Japan, 2 Americas, 3 Europe | choice |
| 19h | 3 | reserved | |
| 1Ch | 2 | payload length, little endian | number |
| 1Eh | 2 | checksum: the sum of bytes 0 to 1Dh, little endian | |
| 20h | | the payload | |

## Native demonstration

![HDF1 header fields in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

The recording loads the plugin, opens the header page with F8, opens the
Flag bits page and returns with Esc, enters a new load address with F3,
reviews the proposal of the plugin, stages it, and saves the file with F9.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [header-fields.hxe](header-fields.hxe) using **Download raw file** on
GitHub. This one file contains the compiled plugin and its metadata. Rust is
only needed to rebuild it. You can rename the file while keeping the `.hxe`
suffix.

## Make a file

Create `demo.hdf`, 64 bytes, version 1, load address 8000h, title `DEMO`,
region Europe and a 32-byte payload:

```sh
{
  printf 'HDF1\001\005\200\000DEMO\000\000\000\000\000\000\000\000\000\000\000\000'
  printf '\003\000\000\000\040\000\321\002'
  printf '\000\001\002\003\004\005\006\007\010\011\012\013\014\015\016\017'
  printf '\020\021\022\023\024\025\026\027\030\031\032\033\034\035\036\037'
} > demo.hdf
```

## Use it in the native editor

1. Open `demo.hdf`, press F11, then F2, enter the path of `header-fields.hxe`
   and press Enter. The catalog row says *shows F8 pages*. Press Esc.
2. Press F8. The header page opens in HIEW's magenta header list. It lists
   the fields as `00000004: Version         1`, then the rows *Flag bits ►*
   and *Checksum ►*, which open pages. The status row shows the summary,
   *HDF1 header, version 1*. Enter on a field row goes to its bytes.
3. Move to *Flag bits* and press Enter. The child page lists each bit. Esc
   returns to the header page, on the same row.
4. Move to *Load address* and press F3. The form shows the field, its offset
   and kind, and the value now. Type `1234` and press Enter.
5. The plugin proposes two ranges: the load address at 6 and the checksum at
   1Eh. Enter applies the proposal once and F5 allows the plugin's edits until
   it unloads; Esc discards it and F8 refuses the plugin's edits until it
   unloads. After Enter the page shows the new value and a correct checksum;
   the bytes are staged as one undo step.
6. Press Esc to close the page, then F9 to save, or Ctrl+Z to undo.

On *Region* F3 shows the options; Left and Right choose one. A version of 0,
reserved bits, an unknown region or a payload longer than the file are
refused by the plugin, and nothing changes. A value that does not fit the
field is refused before the plugin sees it.

The view applies to a file that starts with `HDF1` and that no built-in format
claims, the same rule as an address map. `analysis.set-format-view` with
`header-fields` applies it to any file, `none` turns it off and `auto`
restores the rule; see [the command guide](../../../docs/commands.md). Without
the plugin, or with `none`, F8 is the editor's own header view.

## Use it in the browser

1. Open `demo.hdf` in [online.hiewbie.com](https://online.hiewbie.com/).
2. Choose **Extensions → Load extension**, select `header-fields.hxe` and wait
   for *Extension registered*.
3. Click **F8 Header**. The panel shows the header page. Click *Flag bits* to
   open that page; **Esc Back** returns.
4. Select the *Load address* row and click **F3 Edit**. Enter `1234` and click
   **Ask the extension**.
5. Review the proposal and click **Apply**. The page shows the new value.
   **Esc** closes the panel; **F9** saves the browser session and **Undo**
   reverts the change.

The browser keeps a loaded plugin until the page is reloaded.

## Command line

```sh
hiewbie --run-extension header-fields.hxe demo.hdf
```

prints the fields as rows:

```text
Version         1
Flags           00000101
Load address    8000
Title           DEMO
Region          Europe
Payload length  0020
Checksum        02D1 correct
```

The pages run as a
[contribution](../../../docs/commands.md#contribution-points-on-the-command-line).
`--contribution format-view` prints the header page, Flag bits and Checksum
with the field of each row. A value for a field gives the same proposal as F3:

```sh
hiewbie --run-extension header-fields.hxe --contribution format-view \
  --extension-field 3=1234 demo.hdf
```

ends with:

```text
Field 3 = 1234: Title changed; the checksum follows it
Proposed edit: 5 bytes in 2 ranges, 00000008-0000001E
  00000008: 44 45 4D 4F → 31 32 33 34
  approval required; not applied
```

`--extension-copy new.hdf` writes a copy with the edit after you saved the
Always decision for the module in the editor; `demo.hdf` never changes.

## How it works

`header-fields.manifest` has:

```text
input=document
format=0:48444631
contributes=format-view@1
capability=edit
```

F8 calls `hiewbie_page(length, 0)` for the header page and
`hiewbie_page(length, page)` for a child page. The module reads the header with
`hiewbie.read` and replies with the rows of ADR 0008 and three more records:

```text
V Version         1
W 0 4 1 uint-le Version
V Region          Europe
W 4 24 1 choice Region
O 0 Any
O 3 Europe
P 1 Flag bits
M HDF1 header, version 1
```

`W` makes the row before it field 0, one byte at offset 4. `O` adds an option
to a choice field, and `P` adds a row that opens page 1. F3 passes the bytes of
the new value to `hiewbie_input` and calls `hiewbie_event(field, 4096)`. The
module answers with only `E` records and one message:

```text
E 6 1234
E 30 9702
M Load address changed; the checksum follows it
```

The editor checks every record and turns the `E` ranges into a proposed edit.
If the module fails or its answer is not valid, nothing changes.

## Limits

The plugin reads only the 32 bytes of the header and never looks at the
payload. It does not correct the checksum after an edit in Hex: F8 then shows
the stored checksum as *wrong* with the expected value, until the next field
edit writes a new one. It has no field for the magic, the reserved bytes or
the checksum itself.

## Build

`examples/plugins/build.sh` rebuilds the module and packs it with
`header-fields.manifest` into `header-fields.hxe`.
