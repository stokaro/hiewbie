# PXT1 tiles

`tile-pixels` draws the tiles of a small file format as pixels. It is the
example of the `pixels` contribution point of
[ADR 0015](../../../docs/adr/0015-extension-contribution-points.md): the plugin
answers with a grid of palette indices, a palette and the bytes behind each
tile, and the editor draws the grid in a resident view beside the bytes. A
digit on a pixel sets it. The plugin proposes the changed bytes and shows the
tile as it would be; you review the proposal as any other edit of an
extension, and it becomes one undo step. The plugin never draws and never
writes the file itself. Its `extension.tile-pixels.tiles` command opens the
view.

The format, PXT1, is made up for this example. No real program uses it. Its
2-bit tiles have the layout of NES CHR tiles:

| Offset | Length | Field |
| --- | --- | --- |
| 0 | 4 | `PXT1` |
| 4 | 1 | count of 1-bit tiles |
| 5 | 1 | count of 2-bit tiles |
| 6 | 2 | reserved |
| 8 | 8 each | the 1-bit tiles: one byte for each row of 8 pixels, bit 7 on the left |
| then | 16 each | the 2-bit tiles: 8 bytes of low bits, then 8 bytes of high bits |

The view shows four tiles in a row, the 1-bit tiles first, then two empty
rows, then the 2-bit tiles. A 1-bit pixel is the darkest or the lightest of
four greens; a 2-bit pixel is one of the four. Cells without a tile are gray.

## Native demonstration

![PXT1 tiles in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

The recording loads the plugin, opens the view through the command index,
selects a pixel of the first tile, proposes a new value with a digit, discards
it with Esc, proposes it again, stages it with Enter and saves the file with
F9. The GIF adds reading time between the captured actions.

## Get the plugin

Download [tile-pixels.hxe](tile-pixels.hxe) using **Download raw file** on
GitHub. This one file contains the compiled plugin and its metadata. Rust is
only needed to rebuild it. You can rename the file while keeping the `.hxe`
suffix.

## Make a file

Create `demo.pxt`, 96 bytes, with three 1-bit tiles (a face, a heart and an
arrow) and four 2-bit tiles (stripes, a ball, bricks and a checkerboard):

```sh
{
  printf 'PXT1\003\004\000\000\074\102\245\201\245\231\102\074\000\146\377\377\176\074\030\000'
  printf '\030\074\176\377\030\030\030\000\063\063\063\063\063\063\063\063\017\017\017\017\017\017\017\017'
  printf '\074\102\261\241\201\203\106\074\000\074\176\176\176\174\070\000'
  printf '\377\020\020\377\377\001\001\377\357\357\357\000\376\376\376\000'
  printf '\125\252\125\252\125\252\125\252\125\252\125\252\125\252\125\252'
} > demo.pxt
```

## Use it in the native editor

1. Open `demo.pxt`, press F11, then F2, enter the path of `tile-pixels.hxe`
   and press Enter. The catalog row says *draws pixels*. Press Esc.
2. Press F1, then /, type `extension.tile-pixels.tiles` and press Enter. The
   view opens with the focus on the first pixel. Each character shows two
   pixels, one above the other. The line under the grid names the cell, its
   palette index and the offset of its tile, for example
   `Cell 0,0 = 0  FO 00000008`.
3. The arrow keys move by one pixel, PgUp and PgDn by a page, Home and End
   to the ends of the row. A click selects a pixel; the wheel moves two rows.
4. Move to the third pixel of the first row and press `0`. The plugin proposes
   one byte and the view shows the tile as it would be. Enter applies the
   proposal once and F5 allows the plugin's edits until it unloads; Esc
   discards it and the tile returns, and F8 refuses the plugin's edits until
   it unloads. After Enter the line says
   `Staged 1 changed byte; F9 saves, Ctrl+Z undoes`.
5. In a 2-bit tile a digit from 0 to 3 changes one bit in each plane, so the
   proposal has two ranges. Other keys say what the digits do.
6. Enter or a double click goes to the bytes of the selected tile. Tab
   returns to the view. Esc gives the keys to the editor; another Esc closes
   the view. F9 saves, Ctrl+Z undoes one proposal.

At 80 columns the focused view takes the screen and the review opens over the
editor. At 96 columns or wider the view stays beside the bytes and shows the
proposed tile during the review.

The view applies to a file that starts with `PXT1` and that no built-in format
claims, the same rule as an address map. `analysis.set-pixel-view` with
`tile-pixels.grid` opens it for any file, `none` turns pixel views off and
`auto` restores the rule; see [the command guide](../../../docs/commands.md).
If the plugin fails, the view stops for the document with the reason and no
byte changes.

## Use it in the browser

1. Open `demo.pxt` in [online.hiewbie.com](https://online.hiewbie.com/).
2. Choose **Extensions → Load extension**, select `tile-pixels.hxe` and wait
   for *Extension registered*.
3. Run **PXT1 tiles** from the command index. The view beside the editor draws
   the tiles. Click a pixel to select it; the line under the grid names it.
   The arrow keys move the selection; a double click goes to the bytes.
4. Press `0`. The extension panel shows the proposal and the view shows the
   tile as it would be. Click **Apply** to stage it, or **Esc Discard** to
   keep the bytes. **F9** saves the browser session and **Undo** reverts the change.
5. **← Editor** returns the keys to the editor; **×** closes the view.

The plugin belongs to the open file. Load it again for another file, and after
you reload the page.

## Command line

```sh
hiewbie --run-extension tile-pixels.hxe demo.pxt
```

prints the tiles as rows, each with its bytes:

```text
1-bit tile 0
1-bit tile 1
1-bit tile 2
2-bit tile 0
2-bit tile 1
2-bit tile 2
2-bit tile 3
```

The grid runs as a
[contribution](../../../docs/commands.md#contribution-points-on-the-command-line):

```sh
hiewbie --run-extension tile-pixels.hxe --contribution pixels demo.pxt
```

prints the palette, one hex digit per cell and the bytes of each tile:

```text
Pixel view: PXT1 tiles (tile-pixels.grid), 32 x 18 cells
Message: PXT1: 3 1-bit and 4 2-bit tiles
Palette: 0=0f380f 1=306230 2=8bac0f 3=9bbc0f 4=5a5a5a
Rows (18):
  00333300000000000003300044444444
  ...
Cells (7):
  0,0 8x8 FO 0000000000000008+8
  ...
```

Pixel edits need the view.

## How it works

`tile-pixels.manifest` has:

```text
input=document
format=0:50585431
contributes=pixels@1
view=grid:tiles:PXT1 tiles:pixels
subscribe=grid:revision
capability=edit
```

The command opens the view `grid`. The module reads the tiles with
`hiewbie.read` and replies with a palette, one row of hexadecimal digits for
each row of pixels, and the bytes behind each tile:

```text
Q 0 0f380f
Q 3 9bbc0f
Q 4 5a5a5a
Y 0 00333300000000000003300044444444
Z 0 0 8 8 8 8
M PXT1: 3 1-bit and 4 2-bit tiles
```

`Q` declares a palette entry, `Y` a row of cells and `Z` a rectangle of
cells, here 8 by 8 at 0,0, with the 8 bytes at offset 8. A digit on a cell
calls `hiewbie_update` with the cell and the key. The module replies with the
grid as it would be and the changed bytes:

```text
E 8 1C
M 1-bit tile 0, pixel 2,0: 1 to 0
```

The editor checks every record and turns the `E` ranges into a proposed edit.
If the module fails or its answer is not valid, nothing changes.

## Limits

The view shows at most 60 tiles of each depth. The plugin has no tile editor
beyond single pixels, no palette of its own for each tile and no way to add or
remove tiles. The colors are 24-bit; a terminal without them shows the nearest
colors it has.

## Build

`examples/plugins/build.sh` rebuilds the module and packs it with
`tile-pixels.manifest` into `tile-pixels.hxe`.
