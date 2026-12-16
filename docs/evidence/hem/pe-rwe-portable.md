# PE_RWE section-flags comparison

This qualification uses the exact public dosprog `PE_RWE.HEM` artifact pinned
in the [corpus](corpus.json). The archive has no license statement in that
inventory, so neither the module nor HIEW media is stored in this repository.

The generated four-section PE32 input starts with section characteristics
`60000020`, `40000040`, `C0000040`, and `42000040`. Licensed HIEW 8.63 in a
Hyper-V isolated Windows Server 2022 container and the portable macOS arm64
run both change only their four high bytes. The resulting characteristics are
`FF000020`, `FF000040`, `FF000040`, and `FF000040`, also matching the
independently checked [native Windows helper corpus result](corpus-results/windows-x64-hyperv.json).
The [sanitized paired HIEW record](pe-rwe-hiew-863.json) keeps only the
generated input and output checks, changed offsets, actions, and two observed
dialog predicates. Raw screens, the licensed HIEW executable, and its key stay
outside the repository.
The source bytes remain unchanged until the user reviews the proposal. The
module shows its confirmation and success dialogs; an initial Escape and a
read-only attempt leave the source unchanged and create no output. A fresh
child then completes the successful invocation. Those paths contribute to the
[reviewed reached-operation trace](portable-qualified-traces.json).

The portable confirmation and success dialog text matches the observed HIEW
dialogs. HIEW writes the original file directly; the portable editor returns
a revision-bound copy for review. The earlier seventeen-profile replay passed
on macOS arm64 and with x86-64 editor and child-host binaries under Rosetta 2
on Apple silicon, with no reached-operation drift. The later
[self-modifying-code follow-up](portable-self-modifying-714.md) checks clean
unload for the three paths and repeats the nineteen-profile replay on macOS
arm64. Physical Intel Mac hardware,
GNU/Linux, FreeBSD, and Windows ARM64 remain untested for this portable
scenario.
