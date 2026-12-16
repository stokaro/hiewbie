# PE_TAILS section-size comparison

This qualification uses the exact public dosprog `PE_TAILS.HEM` artifact pinned
in the [corpus](corpus.json). The archive has no license statement in that
inventory, so neither the module nor HIEW media is stored in this repository.

The generated four-section PE32 input has section virtual sizes `300`, `8F`,
`30`, and `20`, and raw sizes `400`, `200`, `200`, and `200`. The module sets
each virtual size to its corresponding raw size. Licensed HIEW 8.63 in a
Hyper-V isolated Windows Server 2022 container and the portable macOS arm64
run change the same seven bytes in four ranges. The resulting virtual sizes
are `400`, `200`, `200`, and `200`, matching the independently checked
[native Windows helper corpus result](corpus-results/windows-x64-hyperv.json).
The [sanitized paired HIEW record](pe-tails-hiew-863.json) keeps only the
generated input and output checks, changed offsets, actions, and two observed
dialog predicates. Raw screens, the licensed HIEW executable, and its key stay
outside the repository.

The portable confirmation and success dialog text matches the observed HIEW
dialogs. HIEW writes the original file directly; the portable editor returns
a revision-bound copy for review. An initial Escape and a read-only attempt
leave the source unchanged and create no output. A fresh child then completes
the successful invocation. Those paths contribute to the
[reviewed reached-operation trace](portable-qualified-traces.json).
The portable child currently reports a five-second unload timeout after these
operations; [#711](https://github.com/stokaro/hiewbie/issues/711) tracks its
cause and the user-visible delay separately from the checked edit result.

All eighteen profiles passed on macOS arm64 and with x86-64 editor and
child-host binaries under Rosetta 2 on Apple silicon, with no reached-operation
drift. Physical Intel Mac hardware, GNU/Linux, FreeBSD, and Windows ARM64
remain untested for this portable scenario.
