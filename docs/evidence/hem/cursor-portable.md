# CURSOR 0.001a portable screen hook

The exact public `cursor.HEM` artifact is identified by SHA-256
`0f8af2da9c27e123da16fbde5df9a219d6fc2257e94d116636d1d2749d28a01f`.
The [Windows console-hook record](console-hooks.json) separates licensed HIEW
8.63's visible cursor-row attributes from the native helper's hidden 80 by 25
probe. After Enable, both change the cursor row's attributes: the helper
reports three changed spans with `3F`, `79`, and `3F`. The generated source
file is unchanged.

The portable guest presents an independently generated PE32 program header
with a writable `WriteConsoleOutputW` import slot. The module replaces that
slot. For each frame, the editor sends bounded `CHAR_INFO` cells through the
owned child protocol. The resident guest calls the replacement with those
cells, and the child reads their attributes after the call. The emulated
standard output is isolated from the user's terminal. Neither the HIEW image
nor proprietary console bytes are used to construct the header or probe.

The [qualification replay](portable-qualified-traces.json) checks the selected
menu row, changed import slot, three exact screen spans, artifact digest,
resource profile, and unchanged source bytes against the recorded native
helper result. The HIEW frame observation independently confirms the visible
attribute change. Other console dimensions and themes have not been
qualified.
