# PE_OVL overlay comparison

This qualification uses the exact public dosprog `PE_OVL.HEM` artifact pinned
in the [corpus](corpus.json). Its archive has no license statement in the
inventory, so neither the module nor HIEW media is stored here.

The generated PE32 input is 3,584 bytes with a 64-byte overlay at file offset
`E00`. The [sanitized paired record](pe-ovl-hiew-863.json) comes from licensed
HIEW 8.63 in a Hyper-V isolated Windows Server 2022 container. It records
three actions on this same input: Goto selects `E00`; Save writes the exact
64 overlay bytes to `overlay.bin`; Strip removes precisely those bytes, leaving
the original 3,584-byte PE. The record includes generated-input and output
digests, without the licensed executable, key, or raw screens.

The portable macOS arm64 replay invokes the same module through the generic
restricted runtime. It checks the four-item menu and the selected action,
the Goto offset, the Save prompt and exact sibling file, and the Strip result.
Hiewbie presents Strip as a reviewed copy and leaves the source file untouched.
The replay checks that initial Escape and a read-only Strip attempt leave the
source unchanged and publish no output. All three successful paths unload
without a teardown note. The [reached-operation record](portable-qualified-traces.json)
pins their HEM and Win32 service calls for later engine changes.

HIEW 8.63 is the versioned reference for these three PE_OVL actions. No later
licensed HIEW observation of this module is recorded, so this evidence does
not establish UI parity with a later version. Physical Intel Mac hardware,
GNU/Linux, FreeBSD, Windows ARM64, browser delivery, and the Add action remain
unqualified for this portable scenario.
