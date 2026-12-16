# PE_ASLR flag comparison

This qualification uses the exact public dosprog `PE_ASLR.HEM` artifact pinned
in the [corpus](corpus.json). Its archive has no license statement in the
inventory, so neither the module nor licensed HIEW media is stored here.

The generated 3,584-byte PE32 input begins with COFF Characteristics `0x0002`.
The [sanitized paired record](pe-aslr-hiew-863.json) comes from registered HIEW
8.63 in a Hyper-V isolated Windows Server 2022 container. The module displays
a confirmation about setting the **Relocations Stripped** flag, then a success
dialog. HIEW changes exactly one byte at file offset `0x96`, from `02` to
`03`. This sets the COFF flag and disables ASLR; the module name alone does not
describe the direction of the operation. The record retains generated input
and output digests and changed offsets, without the HIEW executable, license,
or raw screens.

The portable macOS arm64 replay invokes the same module on the same input
through the restricted child. It checks both dialog texts and answers, the
single-byte reviewed copy, the unchanged source, and clean unload. Initial
Escape and a read-only attempt leave the source unchanged, publish no copy,
and unload cleanly. The [reached-operation record](portable-qualified-traces.json)
pins the HEM and Win32 service calls for this scenario.

The earlier five-second unload note in [#720](https://github.com/stokaro/hiewbie/issues/720)
was caused by running an editor and helper built from different worktrees in
a shared Cargo `target` directory. A same-commit rebuild completed success,
cancel, and read-only paths without that note. HIEW 8.63 is the versioned
reference for this workflow; no later licensed HIEW observation of this module
is recorded. Physical Intel Mac hardware, GNU/Linux, FreeBSD, Windows ARM64,
and browser delivery remain unqualified for this portable scenario.
