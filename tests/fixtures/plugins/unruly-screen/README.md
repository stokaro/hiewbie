# unruly-screen

A test plugin for `contributes=format-view@2`. It is not an example for users:
its view asks for what the host must refuse, and does not let go of the user.
It opens for a file that starts with `UNR1` and has no address map.

| Key | Reply |
| --- | --- |
| F2 | Marks 5 bytes at 10 |
| F3 | Proposes 40 bytes at 8, more than a review can show |
| F4 | Selects bank 1 of slot 0, which belongs to the map of another plugin |
| F5 | Goes to address E002, which belongs to the map of another plugin |
| F7 | Traps |
| `p`, `b`, `x` | From now on Esc is answered with a prompt, a bank or a red window |

Item 5 follows item 0 with a heading between them, so that the lines of the
window and the numbers of the items differ.

Rebuild it with `examples/plugins/build.sh`, which also packs this module.
