# HDF1 header fields

`header-fields` shows the header of a small file format on F8. It is the
example of the `format-view` contribution point of
[ADR 0015](../../../docs/adr/0015-extension-contribution-points.md): the
plugin answers F8 and every key with a whole screen: a window in one of HIEW's
forms, its lines, the function keys and a prompt. The plugin keeps the cursor
and the pages, checks a new value and proposes the bytes to change, the field
and the checksum after it. You review the proposal as any other edit of an
extension, and it becomes one undo step. The editor draws the windows, and the
plugin never writes the file itself. It also contributes
the `extension.header-fields.fields` command, which lists the same fields as
rows.

The format, HDF1, is made up for this example. No real program uses it:

| Offset | Length | Field | What F3 asks for |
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

1. Copy `header-fields.hxe` into the
   [extension directory](../../../docs/commands.md#installed-extensions) once.
   The editor finds it there.
2. Open `demo.hdf`, press F11 and select *HDF1 header*. The line below the list
   says *shows F8 pages*. Enter lists the fields of the file. Press Esc twice.
3. Press F8. The header page opens in HIEW's magenta header list. It lists
   the fields as `00000004: Version         1`, then the rows *Flag bits ►*
   and *Checksum ►*, which open pages. The status row shows the summary,
   *HDF1 header, version 1*. Enter on a field row goes to its bytes.
4. Move to *Flag bits* and press Enter. The child page lists each bit. Esc
   returns to the header page, on the same row.
5. Move to *Load address* and press F3. The prompt shows the name of the field
   and the value now. Type `1234` and press Enter.
6. The plugin proposes two ranges: the load address at 6 and the checksum at
   1Eh. Enter applies the proposal once and F5 allows the plugin's edits until
   it unloads; Esc discards it and F8 refuses the plugin's edits until it
   unloads. After Enter the page shows the new value and a correct checksum;
   the bytes are staged as one undo step.
7. Press Esc to close the page, then F9 to save, or Ctrl+Z to undo.

On *Region* F3 opens the list of the options; Enter takes the selected one. A
number is hexadecimal, or decimal with the suffix `t`, and the flags are eight
binary digits. The plugin refuses a value that does not fit the field, a
version of 0, reserved bits and a payload longer than the file: a red window
gives the reason, the next key closes it, and nothing changes.

The view applies to a file that starts with `HDF1` and that no built-in format
claims, the same rule as an address map. `analysis.set-format-view` with
`header-fields` applies it to any file, `none` turns it off and `auto`
restores the rule; see [the command guide](../../../docs/commands.md). Without
the plugin, or with `none`, F8 is the editor's own header view.

## Use it in the browser

1. Open `demo.hdf` in [online.hiewbie.com](https://online.hiewbie.com/).
2. Choose **Extensions → Load extension**, select `header-fields.hxe` and wait
   for *Extension registered*.
3. Switch to **Hex** with **F4 Mode** and click **F8 Header**. The panel shows the same screen as the native editor,
   and the same keys work. Double-click *Flag bits* to open that page; **Esc**
   returns.
4. Click the *Load address* row and press **F3** or click **Edit** on the key
   bar. Enter `1234` and press Enter.
5. Review the proposal and click **Apply**. The page shows the new value.
   **Esc** closes the panel; **F9** saves the browser session and **Undo**
   reverts the change.

The plugin belongs to the open file. Load it again for another file, and after
you reload the page.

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

The screens run as a
[contribution](../../../docs/commands.md#contribution-points-on-the-command-line).
`--contribution format-view` prints the first screen, and `--extension-key`
presses keys on it. This selects *Load address*, asks for a new value and
answers the prompt:

```sh
hiewbie --run-extension header-fields.hxe --contribution format-view \
  --extension-key Down --extension-key Down --extension-key Down \
  --extension-key F3 --extension-key =1234 demo.hdf
```

It ends with:

```text
Review: Load address changes, and the checksum follows it
Proposed edit: 3 bytes in 2 ranges, 00000006-0000001E
  00000006: 80 00 → 12 34
  approval required; not applied
```

`--extension-copy new.hdf` writes a copy with the edit after you saved the
Always decision for the module in the editor; `demo.hdf` never changes.

## How it works

`header-fields.manifest` has:

```text
input=document
format=0:48444631
contributes=format-view@2
capability=edit
```

F8 calls `hiewbie_screen(length)`, and every key calls
`hiewbie_event(value, key)`. The module reads the header with `hiewbie.read`
and replies with the whole screen:

```text
W fields 76 14
R 0 plain 00000000: Magic           HDF1
R 1 selected 00000004: Version         1
K 3 Edit|Enter a new value for the field
K 8 Header|Show the editor's own header page for this file
N HDF1 header, version 1
```

`W` opens a window of 76 by 14 cells in the form of HIEW's header list. Each
`R` is a line that shows an item of the list, which a click selects, and `K`
names a function key. On F3 the reply also has a prompt:

```text
I 2 text 76  Load address |Value|8000
```

The editor asks for the value, passes it to `hiewbie_input` and calls
`hiewbie_event(2, 4107)`. The module checks it and answers with the bytes to
change and a line for the review, or with an `X` record, which the editor
shows as a red window:

```text
E 6 1234
E 30 9702
Q  Load address changes, and the checksum follows it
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
