# PE_HINTS import-hint comparison

This qualification uses the exact public dosprog `PE_HINTS.HEM` artifact pinned
in the [corpus](corpus.json). The archive has no license statement in that
inventory, so neither the module nor HIEW media is stored in this repository.

The generated PE32 input has two named imports and zero import-hint fields.
Licensed HIEW 8.63 ran the module on that input in a Hyper-V isolated Windows
Server 2022 container. It displayed a confirmation and then `Import hints
corrected`. The only changed bytes were at `860`–`861` and `86E`–`86F`:
the 16-bit hints became `354` for `ExitProcess` and `633` for
`GetModuleHandleA`. These are the export indices independently measured from
that container's 32-bit `kernel32.dll` by the
[native Windows corpus runner](corpus-results/windows-x64-hyperv.json).
The [sanitized HIEW record](pe-hints-hiew-863.json) keeps the generated input
and output checks, changed offsets, actions, and dialog predicates. Raw
screens, the licensed HIEW executable, and its key stay outside the
repository.

The portable macOS arm64 interpreter uses its own emulated `kernel32` export
table. The same module and input produce hints `28` and `87`, respectively.
The portable replay checks those values, the two observed dialogs, the
unchanged source, and a reviewed output copy. It also checks that initial
Escape and a read-only attempt leave the source unchanged and create no
output. The [reached-operation trace](portable-qualified-traces.json)
includes the late-bound `GetProcAddress` and file operations. This is
functional parity for computing valid hints for each host's export table;
the resulting PE bytes differ between the native and emulated hosts. The
profile makes no claim that the two export tables have identical ordinals.

The earlier portable child returned promptly after the completed edit but
reported an out-of-bounds error during `DLL_PROCESS_DETACH`. The
[teardown record](portable-unload-711.md) measures that earlier pin; the
[self-modifying-code follow-up](portable-self-modifying-714.md) checks clean
unload for the three paths on the corrected interpreter. Physical Intel Mac hardware,
GNU/Linux, FreeBSD, and Windows ARM64 remain untested for this portable
scenario.
