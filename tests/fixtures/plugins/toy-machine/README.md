# toy-machine

A test plugin for `contributes=decoder@2`. It is not an example for users: the
instruction set does not exist, and the machine values in the manifest belong
to no real machine. The native, headless and browser tests load the packed
`toy-machine.hxe`.

| Bytes | Text | Notes |
| --- | --- | --- |
| `00 00` | `NOP` | |
| `01 rr nn nn` | `LDI Rr, #nnnn` | The number has the byte order of the file |
| `02 dd` | `BRA address` | `dd` counts pairs of bytes from the next instruction; the next instruction is a delay slot |
| `03 dd` | `JSR address` | As `BRA` |
| `04 00` | `RTS` | The next instruction is a delay slot |
| `05 dd` | `LDA address` | Reads the address, which is formed as for `BRA`; no delay slot |
| `10 rr` and 14 bytes | `LDV Rr` | 16 bytes |
| `12 rr` and 16 bytes | `LDW Rr` | 18 bytes, the declared maximum |
| `20 rr` | `MUL Rr` | Only with the profile `extended` |
| `3F xx` | `#UD` | The machine defines it as invalid |
| `EE xx` | | The reply claims 19 bytes, which stops the plugin |

`hiewbie_profile` reads the low four bits of `e_flags`: 0 keeps the profile of
the `machine=` line, 1 is `base`, 2 is `extended`, and 15 returns a number that
no profile has. All other bytes are unknown, `#UNK`, and an instruction without
all of its bytes is `#TRUNC`. For Mach-O the subtype 2 is `extended`.

Rebuild it with `examples/plugins/build.sh`, which also packs this module.
