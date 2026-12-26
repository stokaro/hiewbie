# Opcode table

`opcode-table` decodes an instruction set that you describe in a text file.
Use it for a processor that has no plugin yet, for the bytecode of an
interpreter, or for the words of a small state machine, when every instruction
has the same size of 1 to 8 bytes. The rows appear in Decode with the usual
keys: jumps, Goto, search for bytes and the Hex switch.

It is the example of a decoder that needs a file. The manifest line
`config=table:table` of
[ADR 0015](../../../docs/adr/0015-extension-contribution-points.md#configured-decoders)
names the file argument, the editor asks for the file, and the plugin checks it
once. The plugin never draws and never changes the file that you inspect. It
also contributes the `extension.opcode-table.usage` command, which counts how
many records each line of the table describes.

## Native demonstration

![Opcode table in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

The recording loads the plugin, chooses its decoder with Ctrl+A, enters the
table, follows a jump, and finds the first record without a line in the table.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [opcode-table.hxe](opcode-table.hxe) using **Download raw file** on
GitHub. This one file contains the compiled plugin and its metadata. Rust is
only needed to rebuild it. You can rename the file while keeping the `.hxe`
suffix.

## Try a small machine

Create `toy16.txt`, the table of a machine that does not exist:

```text
# Toy 16: one 16-bit word for each instruction, high byte first.
name Toy 16
record 2 big
# mask value text
F000 1000 ldi r{8:4}, {x0:8}
FF00 2000 add r{4:4}, r{0:4}
FFF0 2100 dec r{0:4}
F000 3000 jnz r{8:4}, {@0:8}
FFFF FFFF halt
```

Create `demo.toy`, a program for it behind a header of four bytes:

```sh
printf 'TOY1\020\000\021\012\040\001\041\001\061\002\377\377\120\000' > demo.toy
```

With record 0 at offset 4, Decode shows:

| Offset | Bytes | Instruction |
| --- | --- | --- |
| 4 | `1000` | `ldi r0, 0x0` |
| 6 | `110A` | `ldi r1, 0xa` |
| 8 | `2001` | `add r0, r1` |
| A | `2101` | `dec r1` |
| C | `3102` | `jnz r1, 000000008`, with a jump key to record 2 |
| E | `FFFF` | `halt` |
| 10 | `5000` | `#UNK`: no line of the table describes this word |

## Write a table

A line is one of these. Empty lines and lines that start with `#` do not count.

| Line | Meaning |
| --- | --- |
| `name TEXT` | The name that the Decoder window shows, 1 to 60 characters |
| `record BYTES ORDER` | The size of every instruction, 1 to 8 bytes, and `little` or `big`. The default is `little` |
| `MASK VALUE TEXT` | An instruction. It describes a record when the record AND the mask is equal to the value. Both numbers are hexadecimal |

The first line that describes a record gives its text, so put `FFFF 0000 nop`
in front of `F000 0000 mov r{8:4}, r{4:4}`. The text is a mnemonic and its
operands. An operand can have fields, which are bits of the record. The first
number is the lowest bit and the second one is the number of bits:

| Field | Shows |
| --- | --- |
| `{8:4}` | Bits 8 to 11 as a decimal number |
| `{x0:8}` | Bits 0 to 7 as a hexadecimal number |
| `{@0:12}` | The address of the record whose number is in bits 0 to 11. The row gets a jump key |

A table has at most 1,024 instructions and 60 KiB, a line at most 4 fields, and
a row at most 80 characters. The plugin refuses a wrong table and names the
line, for example `Line 5: the value has bits that are not in the mask`.

## Use it in the browser

1. Open `demo.toy` in [online.hiewbie.com](https://online.hiewbie.com/).
2. Choose **Extensions → Load extension**, select `opcode-table.hxe` and wait
   for *Extension registered*.
3. Switch to **Hex** with **F4 Mode** and click the byte at offset 4. The record at the cursor is number 0.
4. Click **Headers** on the toolbar and choose `Opcode table (opcode-table.table)` in the
   **Decode architecture** list. Choose `toy16.txt` in the form that opens and
   click **Decode**. The button **Opcode table...** beside the list chooses
   another file later.
5. Close the panel with **Esc**. Decode shows the instructions. Press **1** to
   follow the jump of the `jnz` row.
6. For the count, click the row at offset 4 again, because the count starts at
   the cursor. Open **Commands → Advanced commands**, select
   `extension.opcode-table.usage` and click **Run**. The form **Opcode table**
   asks for a file: choose `toy16.txt` again and click **Run**. Double-click a
   row of the result to go to the first record that its line describes.

The plugin and the table belong to the open file. Load both again for another
file, and after you reload the page.

## Use it in the native editor

1. Run `hiewbie demo.toy`.
2. Install the plugin once with **F11** or **Ctrl+N**, then **F2**. Enter the
   path to `opcode-table.hxe`, press **Enter**, and return to the editor with
   **Esc**.
3. Press **F4**, then **F2** for Hex. Press **F5** and enter `4`. The record at
   the cursor is number 0.
4. Press **Ctrl+A** and choose `opcode-table.table` with **7** or the arrows.
   Its CPU row says `needs a file`. Press **Enter**, enter the path of
   `toy16.txt` or select the file with **F9**, and press **Enter**.
5. Press the jump key at the right of the `jnz` row to go to record 2.
   **Backspace** returns.
6. To correct the table, change the text file, press **Ctrl+A** and **C**, and
   press **Enter** on the same path. **Enter** without **C** applies the selected
   row, which is Auto. The record at the cursor is number 0 again.
7. To see what the table still needs, go to record 0, press **F1**, then **/**,
   type `extension.opcode-table.usage`, press **Enter**, and enter the table.
   The first row counts the records that no line describes. **Enter** on it goes
   to the first of them.

Closing the results with **Esc** or unloading the plugin with **F9** in the F11
catalog changes nothing in the file. After you unload the plugin, Decode shows
the bytes as data until you choose another decoder.

## Run from the command line

```sh
hiewbie --run-extension opcode-table.hxe --contribution decoder \
  --extension-argument table=toy16.txt --offset 4 demo.toy
```

```text
Extension: Opcode table 1.0.0 (opcode-table)
Decoder: Opcode table (opcode-table.table), 32-bit addresses
Profile: Toy 16, 2 bytes in a record
FO 0000000000000004 00000004  1000  ldi r0, 0x0
FO 0000000000000006 00000006  110A  ldi r1, 0xa
FO 0000000000000008 00000008  2001  add r0, r1
FO 000000000000000A 0000000A  2101  dec r1
FO 000000000000000C 0000000C  3102  jnz r1, 0x8  -> jump 00000008
FO 000000000000000E 0000000E  FFFF  halt
FO 0000000000000010 00000010  5000  #UNK
End: the end of the file
```

Without `--contribution decoder` the command prints the count of each line.
`--json` gives both results as structured data.

## Limits

- Every instruction has the same size. An instruction set with several sizes
  needs a decoder of its own, such as [chip8-decoder](../chip8-decoder/README.md).
- A field is a run of neighboring bits. A number that the machine splits over
  two places needs two fields.
- A jump field has the number of a record, counted from record 0. The table has
  no form for a distance.
- The count reads the first 4,096 records of the 64 KiB from the cursor.
- References (F6) are not searched, because the table does not say which rows
  are code.

See the [source](src/lib.rs), [plugin index](../README.md), and
[build instructions](../README.md#build).
