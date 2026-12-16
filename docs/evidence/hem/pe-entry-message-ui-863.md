# PE Entrypoint Here message UI in HIEW 8.63

A user-supplied side-by-side observation on licensed HIEW 8.63 and hiewbie
used the same generated PE input and cursor. The HIEW module titled the
confirmation `PE EP Here` in a compact red message window and displayed
`Do set entrypoint here ? [y/n]`. The editor's status and function-key rows
remained visible. The previous hiewbie renderer used a wide gray extension
dialog with an `Enter | Esc` hint even though its HEM gateway already accepted
the module's `y` and `n` answers. The private images and licensed artifacts
remain outside the repository; the scenario is also described in [#517](https://github.com/stokaro/hiewbie/issues/517).

The HEM `Message` renderer now uses a compact red surface, retains the literal
choice text, and shows the registered short name when the module leaves the
message title empty. The functional byte oracle remains a separate HIEW 8.63
comparison. This record establishes the observed window type and answer
labels, not exact cell coordinates or behavior of later HIEW versions.
