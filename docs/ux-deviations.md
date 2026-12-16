# HIEW UX decisions

[HIEW 8.63](reference/hiew-8.63.md) is the baseline. This register tracks
intentional differences separately from bugs and gaps in the evidence.
The owner decides each one after seeing the comparison in the conversation.
No screenshots, recordings, private paths, or original runtime files belong
in the register. Use the
[design code](../.agents/skills/hiew-design-code/SKILL.md) for measurements.

Give each difference its own ID. Record the starting state, keys, reference
result, proposed result, user impact, and the decision with its scope.
Use **Pending** until the owner explicitly decides. An accepted difference
applies only to its stated scope. For a declined proposal, keep the baseline
and link a regression. A visual bug has no implicit approval.

## H22 annotation controls

Each entry is **Pending** under [#667](https://github.com/stokaro/hiewbie/issues/667).
The [paired observations](evidence/annotation-interchange.md) use generated
data. Saved bytes, sidecars and field geometry are separate from these decisions.

### H22-01

**Pending.** Create a name and a comment at one address, open F12 and
press Delete. The reference left both entries in the list. The candidate
removes the selected entry immediately in memory. Keeping that shortcut
allows precise removal alongside the reference's clear-field gesture.

### H22-02

**Pending.** At a named byte in Hex the measured reference printed the
name and comment next to the bytes. The candidate uses the status area,
leaving byte rows in place and showing the owner of extension entries.

### H22-03

**Pending.** With no completed block, Alt+M had no visible effect in the
measured reference. The candidate allows marking a single byte directly.

### H22-04

**Pending.** With a completed block, Alt+M opened a palette in the
reference. The candidate gives four named colors with numeric shortcuts.
These cover the current sidecar palette and limit the available choices.

### H22-05

**Pending.** After moving beyond a cyan range, Alt+N then Enter cleared
the highlight in the reference probe. The candidate uses Alt+N to follow
the next range and F12 Delete to remove it. The follow operation preserves
the range and records the origin for Backspace.

## NES-01

**Declined by the owner on 2026-12-16.** Enter the header in Hex and press F5 Entry.
On a generated PE32, HIEW moves to the entry point in Hex. The NES implementation in
`ae0cf41f` also selects Code when jumping to RESET. This saves a mode switch
for disassembly and interrupts inspection of the original bytes. The paired
80×25 views were shown privately. Keep the current mode when following Entry.
In Hex, Enter then switches to the main Code view at the same byte. Code
stays in Code. The regression is [`nes_entry_preserves_mode_and_hex_enter_decodes_the_same_byte`](../crates/hiewbie/src/terminal/nes_tests.rs).

## BAR-01

**Approved by the owner on 2026-12-16.** Open a PE header in a 100×35 console.
HIEW uses twelve eight-cell slots and four shaded cells on the right. The existing UI-008
contract spreads the slots across the window. This uses all columns and
moves some click boundaries. The paired bars were shown privately.
Both layouts have ten eight-cell slots at 80 columns. Approval covers the
shared wide bar and matching click boundaries, including PE and NES.
Color, availability and command labels remain separate decisions.
