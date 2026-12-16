# CopyAs 1.00 marked-block comparison

The public `.SVD.` archive labeled CopyAs 1.00 is the [`svd-copyas` corpus
variant](corpus.json). Its module reports version 2.00 at registration. The
exact `copyas.hem` bytes are identified by the manifest digest. The separate
Merces CopyAs 2.00 release is another artifact.

A [licensed HIEW 8.63 replay](svd-copyas-hiew-863.json) on Windows 10 used
this rebuild and a generated 256-byte file containing `00..FF`. With
`0x10..0x1F` marked, F11 registered `CopyAs` and opened a six-row menu. The
80-column console showed the recorded prefixes; selecting the fourth row
copied the complete C-byte sequence from `0x10` through `0x1f` to the text
clipboard. The input file was unchanged. The record contains only generated
values and observed menu details; licensed media, raw frames, private paths,
and the original clipboard transport remain outside the repository.

The [native Windows x64 helper corpus run](corpus-results/windows-x64-hyperv.json)
used the same artifact, input, and marked range. Its checks compared all six
format strings with generated expected values and the complete selected
clipboard string with the fourth format. Both passed. The corpus ledger
shortens its human-readable check details, while `scripts/hem_corpus_run.py`
contains the full equality checks.

The [macOS arm64](corpus-results/macos-arm64.json) and
[x86-64 Rosetta 2](corpus-results/macos-x86_64.json) corpus runs already pass
this workflow.
The exact artifact's portable qualification now compares its menu prefixes,
complete clipboard text, source bytes, and reached HEM and Win32 operations
with the recorded HIEW scenario. A canceled menu leaves the clipboard and
document unchanged. Qualification records this scenario; it does not change
the generic restricted runtime's permissions or claim that all six copy
formats were compared in full.

The [public CopyAs image](copyas-public-ui.md) is a separate visual reference
with an unknown HIEW version. This 8.63 run establishes the selected
clipboard result and visible menu rows for the SVD rebuild.
