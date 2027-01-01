# Kaitai Struct fields

Show the fields that a [Kaitai Struct](https://kaitai.io) description, a `.ksy` file, finds in the open file.
The plugin knows [a part of the language](#what-a-description-can-have). `imports` and `process`
are not in it, so many files of the public format gallery do not work as they are.

Load [ksy.hxe](ksy.hxe) with F11 and F2 or put it in your
[extensions folder](https://docs.hiewbie.com/edge/plugins/use/). Choose
**Fields of a .ksy description** in the command index (F1) and name the
description. The format begins at the start of the file, at the cursor, or it is the
marked block.

To try it, open [parcel.bin](tests/parcel.bin) with [parcel.ksy](tests/parcel.ksy). The
view shows one row for each field:

```text
parcel
  magic = 50 41 52 43
  version = 1
  items = 2 elements
    items[0]: item
      code = note (1)
      len = 6
```

| Key | Effect |
| --- | --- |
| Enter | Goes to the bytes of the field. The view stays open |
| Tab | Goes between the editor and the view |
| `n`, `p` | Next and previous page of 400 fields |
| Escape | Returns to the editor, and then closes the view |

The view follows the cursor: it selects the smallest field with the byte. After an
edit or an undo it reads the file again, with the changes that are not saved yet.
Your names, comments and marks stay as they are.

When a file does not fit the description, the view keeps the fields before the
wrong one and says `Incomplete` with the field, the reason and the offset.

For a report with offsets, types and values, run

```sh
hiewbie --json --run-extension plugins/ksy/ksy.hxe \
  --extension-argument schema=plugins/ksy/tests/parcel.ksy plugins/ksy/tests/parcel.bin
```

[Parsed fields](../../docs/adr/0008-wasm-plugin-runtime.md#parsed-fields) describes the report.

## What a description can have

The plugin reads the description itself. The parsers that the Kaitai compiler
writes for most languages do not keep the offset of a field.

| Supported | Not supported |
| --- | --- |
| `seq`, `instances`, `types`, `enums`, `params` | `imports`: put the types into one file |
| `u1` to `u8`, `s1` to `s8`, `f4`, `f8`, `b1` to `b64` | `process`, such as zlib and XOR |
| `str`, `strz` and bytes with `size`, `size-eos`, `terminator`, `pad-right` | A byte order that depends on the file |
| `contents`, `valid`, `if`, `switch-on` | `sizeof`, opaque types |
| `repeat` with `eos`, `expr` and `until` | |
| `pos`, `io`, `value`, and expressions with `_parent`, `_root`, `_io`, `_index` | |

A key that is not supported is an error with its line, before the plugin reads the file. Text
in an encoding other than ASCII, UTF-8, UTF-16 or ISO-8859-1 is shown as ASCII, and its
type says so.

One run shows up to 16,384 fields. It reads only the bytes of the fields, so a description of a small
region needs no more for a large file. A description has up to 1 MiB and 2,048 types.

## Origin

The code is original and has the MIT license of this repository. It uses no code of Kaitai Struct
and no code of Kiewtai. `tests/parcel.ksy` and `tests/parcel.bin` are made up for the tests.

Build with `plugins/build.sh ksy`.
