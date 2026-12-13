# Example key maps

A key map changes the characters that keys type into a Text edit and into the
character column of a Hex edit. Each download below is a single binary `.hxe`
extension containing its key-map metadata. It has no executable plugin code.
Use **Download raw file** on GitHub, then copy the `.hxe` file to the
[extension directory](../../docs/commands.md#installed-extensions) or load it
with F11 and F2. Press Enter on its row to activate the map; Enter again turns
it off. In the browser, choose **Extensions → Load extension**, select the
`.hxe` file, then activate its row. The filename can change while retaining the
`.hxe` suffix.

| File | Keys | Characters |
| --- | --- | --- |
| [russian-keys.hxe](russian-keys.hxe) | A US keyboard | The usual Russian layout |
| [ukrainian-keys.hxe](ukrainian-keys.hxe) | A US keyboard | The usual Ukrainian layout, with `ґ` on the backslash |
| [box-drawing.hxe](box-drawing.hxe) | `7 8 9`, `4 5 6`, `1 2 3`, `0` and `.` | Single lines: the corner, the crossing or the side at the place of the key on a number pad |
| | `q w e`, `a s d`, `z x c`, `r` and `f` | Double lines in the same way |
| | `t g h b` | `░ ▒ ▓ █` |

Choose an encoding that has the characters, such as `cp866` for Russian text and
box drawing characters, or UTF-8 for all of them.

## Edit or build a map

The adjacent `.manifest` files are authoring sources. They use schema 4 with
`kind=key-map`; see [Key maps](../../docs/commands.md#key-maps) for the mapping
syntax. Package a changed source before loading it:

```sh
cargo xtask extension pack \
  --manifest examples/key-maps/russian-keys.manifest \
  --output russian-keys.hxe
```

Distribute only the resulting `.hxe`. The editor reads its embedded metadata;
the source `.manifest` is not an installable extension.
