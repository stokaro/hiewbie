---
name: hiew-ux
description: Implement or review hiewbie terminal UX against observed HIEW 8.63 screens, state transitions, contextual keys, dialogs, editing, blocks, file selection, and PE navigation.
---

# HIEW UX reference

Use this skill for hiewbie changes that affect modes, keys, rendering, dialogs,
editing feedback, block selection, file selection, or executable-header workflows.
HIEW 8.63 is the permanent baseline. For a screen with a versioned later
licensed observation or public recording, use the later visible behavior as
the UI target and keep the older functional evidence separate. Record the
version and the exact behavior shown; do not infer unshown keys or screens.

Before changing behavior, read the relevant requirements in
[`docs/compatibility.md`](../../../docs/compatibility.md), frontend design in
[`docs/architecture.md`](../../../docs/architecture.md), and the observed UX in
[`references/observed-ux.md`](references/observed-ux.md). When planning parity,
closing a gap, or reviewing a compatibility claim, also read the applicable rows
in [`references/acceptance-matrix.md`](references/acceptance-matrix.md). Read only
the relevant scenarios in
[`docs/reference/hiew-8.63.md`](../../../docs/reference/hiew-8.63.md) when command
semantics or remaining unknowns matter.

## Visual acceptance

Use [hiew-design-code](../hiew-design-code/SKILL.md) for measured colors,
positions, focus and screen families. Show intentional differences to the
owner in the conversation and obtain individual approval through the
[UX decision register](../../../docs/ux-deviations.md). Do not save
comparison images.

At the same terminal dimensions, terminal settings, and application state, a
user familiar with the versioned reference for a screen must be unable to
distinguish hiewbie from the original at first glance. HIEW 8.63 remains the
default reference; a documented later observation can supersede its UI details
for a specific screen. This is a rendering requirement. Track command and
feature coverage independently.

Keep the eight-column function-key slots at 80 columns. For wider terminals,
check [BAR-01](../../../docs/ux-deviations.md#bar-01).

Show host filesystem metadata using the host's conventions. On Windows, match
HIEW's four DOS attribute cells with the file's actual flags. On Unix, show the
actual POSIX file type and permission bits in a Mode column. Apply the same
rule wherever filesystem attributes are displayed.

Compare matching reference and hiewbie frames, including titles and bars,
double or single borders, padding, field lengths, shadows, colors, selected
rows, native cursor shape, and active cell. Capture transient windows such as
search progress, cancellation, and errors as well as stable screens. Use
generated fixtures to compare mode selection, search, help, headers, and file
lists. Identify terminal-dependent limitations and preserve the observed
geometry at matched sizes. Use independently written rendering code and
keep proprietary binaries, assets, original captures, and manual prose private.

Build the same hiewbie revision for each platform under review and run it on
that platform. Record the revision, build target, terminal, dimensions, palette,
and active encoding for each run. Use generated files and replay the same keys
from the same starting state in Text, Hex, and Decode. Compare the original and
hiewbie in the same Windows terminal first. Replay the fixture and keys in the
native macOS and Linux terminals when those platforms are in scope. PTY and
ConPTY captures can verify cells, colors, and caret coordinates. Verify the
font and visible cursor shape in the actual terminal when checking appearance.

## Apply the reference

1. Identify the complete UI state, including view, edit transaction, block,
   active dialog, file format, address representation, and modifier state.
2. Match the observed cells, styles, and contextual command availability.
   Keep the original labels for corresponding commands and states.
3. Route keys through stable semantic commands. The main function-key bar,
   modifier bar, dialog bar, and help must describe the same dispatch table.
4. Preserve the shared cursor and document across Text, Hex, and Code. Keep
   current address, access state, edit state, format, and decoding profile visible.
5. Make cancellation restore the prior state. Make saving explicit and expose
   pending changes through color and state text before persistence.
6. Add deterministic cell snapshots and command-level regressions for every
   changed state transition. Editing regressions must assert resulting bytes and
   transaction state.

When an observed detail conflicts with current hiewbie behavior, update the
affected requirement, rationale, ledger entry, and regression together. Record
intentional improvements as hiewbie behavior instead of attributing them to HIEW.
Keep the public page in step with the register, as the
[site guide](../../../docs/site/README.md#beyond-hiew) describes.

Report requirement IDs, checks actually run, and any reference behavior that
remains unobserved.
