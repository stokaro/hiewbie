# SaveEditUndo in HIEW 8.80

Observations of 2026-12-25 for
[#1186](https://github.com/stokaro/hiewbie/issues/1186). A script pressed the keys in a Windows console of
80×25 cells, in a container without a network, and compared the files after each step.
Each scenario started with a new file of 256 bytes, `00 01 02 … FF`, named `t.bin`.
Unless noted, an edit is F3, `AA BB` at offset 0, F9, F10. A check opens the file again
and presses F3 three times: once for Edit and twice for Undo.

The INI file of 8.80 has the line `SaveEditUndo = Off ; Off | On | Ask ; v8.73`.

| Setting | Steps | Undo in the check | State file |
| --- | --- | --- | --- |
| `Off`, or no line | Edit | Nothing comes back | None |
| `On` | Edit | `AA BB` → `00 01` | `t.hedu`, 32 bytes, written on exit |
| `Ask` | Edit, `Y` to `Save undo bytes ?` | `AA BB` → `00 01` | `t.hedu` |
| `Ask` | Edit, `N` or Esc | Nothing comes back | None |
| `On` | Process ended by force after F9 | Nothing comes back | None |
| `On` | Edit dropped with Esc, or no edit | Not checked | None |
| `On` | F9, then Undo in the same run | `AA BB` → `00 01` | `t.hedu` on exit |
| `On` | File replaced: 256 bytes of 55h | `55 55` → `00 01` | Unchanged |
| `On` | File written again with the same bytes | `AA BB` → `00 01` | Unchanged |
| `On` | Edit at F0h, file replaced by its first 16 bytes | Nothing changes at 0 | Records of F0h and F1h stay |
| `On` | State file deleted | Nothing comes back | New after the next edit |
| `On` | State file empty, or its first byte changed, or its last byte cut | Nothing comes back | New after the next edit |
| `On` | State file read-only | `AA BB` → `00 01` | A later edit is not added, without a message |
| `On`, then `Off` | Edit, setting changed | `AA BB` → `00 01` | A later edit is not added |
| `On` | Undo twice, F9, F10 | Nothing to undo | Deleted |
| `On` | `t.dat` beside `t.bin`: `DD` at 0 in `t.dat` | `t.dat`: `DD` → `00`. `t.bin`: `AA BB` → `00 BB` | One `t.hedu` for both, record of offset 1 gone |
| `On` | File renamed, or moved without the state file | Nothing comes back | Stays at the old name |
| `On` | File moved with the state file | `AA BB` → `00 01` | Moved |
| `On` | 128 KiB marked, Alt+F2 with `7A` | Nothing comes back | None |

`Save undo bytes ?` is a red question with `(Y)es or (N)o ?` in its lower border. A
damaged state file gives two red windows when the file is opened, one with the path
and one with `Invalid data`. Any key closes them, and the editor goes on.

The state file has a header of 16 bytes and a record of eight bytes for each changed
byte, in the order of the offsets:

| Bytes | Content |
| --- | --- |
| `48 69 65 77 45 64 69 74 55 6E 64 6F 00 00` | `HiewEditUndo` and two zero bytes |
| `08 73` | The version that introduced the format |
| `F0 00 00 00 00 00 00 F0` | A record: offset F0h, little-endian, and the original byte F0h |

Only offsets below 100h were written, so the width of the offset field is not proved.

Not established: which byte comes back after the same offset was changed in two runs.
The second edit, `CC` at 0, was on the screen after F9, but the file still had `AA`
after the exit. The same happened with `Off`, so it does not come from this setting.
