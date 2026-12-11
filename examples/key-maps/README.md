# Example key maps

A key map changes the characters that keys type into a Text edit and into the
character column of a Hex edit. It is a version 1 manifest without a module; see
[Key maps](../../docs/commands.md#key-maps) for the format. Copy a file to the
[extension directory](../../docs/commands.md#installed-extensions) or load it
with F11 and F2, then press Enter on its row. Enter again turns it off.

| File | Keys | Characters |
| --- | --- | --- |
| [russian-keys.hxe](russian-keys.hxe) | A US keyboard | The usual Russian layout |
| [ukrainian-keys.hxe](ukrainian-keys.hxe) | A US keyboard | The usual Ukrainian layout, with `ґ` on the backslash |
| [box-drawing.hxe](box-drawing.hxe) | `7 8 9`, `4 5 6`, `1 2 3`, `0` and `.` | Single lines: the corner, the crossing or the side at the place of the key on a number pad |
| | `q w e`, `a s d`, `z x c`, `r` and `f` | Double lines in the same way |
| | `t g h b` | `░ ▒ ▓ █` |

Choose an encoding that has the characters, such as `cp866` for Russian text and
box drawing characters, or UTF-8 for all of them.
