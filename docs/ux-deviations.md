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
