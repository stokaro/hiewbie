---
name: hiew-design-code
description: Design and review hiewbie terminal screens against the licensed HIEW 8.63 visual language. Use for colors, dialog geometry, menus, focus, keyboard feedback, screenshots, and new format or plugin UIs, including screens without a direct HIEW equivalent.
---

# HIEW terminal design code

Use the original HIEW **8.63** console as the visual baseline. Treat later
behavior as best effort. Use [hiew-ux](../hiew-ux/SKILL.md) for what the
commands do. This skill determines where information appears, how focus
moves, and which original screen supplies the visual comparison.

## Choose a screen family

1. Name the entry mode, active layer, file and permission state, selection,
   pending changes, and key sequence. Choose the closest **operation** in
   [Measured screens](references/screens.md). A new format can reuse the PE
   summary, object list, field editor and resource list. It acquires no PE
   addresses or writable fields by doing so. When HIEW lacks the format,
   F8 still shows information specific to it in such a window, never HIEW's
   MZ reading of the file only to match HIEW (the general rule of the
   [decision register](../../../docs/ux-deviations.md)).
2. Follow [Cell and color rules](references/cells.md). Lay out the default
   80×25 screen first. Check 100×35, narrow terminals and resizing using
   the same selection. Use the existing editor, dialog, help and key
   resolvers. Keep the document visible behind overlays.
3. Put values, units, selection, progress and diagnostics in the window.
   Put available F-key commands **once** on the bottom bar. Put the key
   reference in F1. Never add a second shortcut row just to teach a video.
   In a screencast, show the key over the prior settled frame using the
   repository recorder. Inspect the last scenario as carefully as the first.
4. Check every transition. Look at the parent, focused child, focused input,
   canceled input, restored parent, and accepted target. Check the first and
   last selectable row, error, read-only and missing-data states. Ensure the
   label, enabled color, help entry, keyboard event and click region agree.
   Match the hierarchy and focus before adjusting individual strings.

## Compare privately

Use a generated or redistributable fixture and the same dimensions, palette,
encoding, initial offset and keys on both sides. For a new operation, name
the analogy and the two different inputs. Compare first in the same Windows
console. Document the candidate revision, target and terminal. Repeat the
relevant native PTY tests and deterministic cell tests after the change.

Use [the measurement guide](references/screens.md#measure-without-saving-screens)
to check a live console report in memory. Compare cell positions, glyphs,
attributes and visible caret, including the margin, shadow and uncovered
document. Console attributes alone cannot establish font, pixel color or
cursor shape. Identify a rendered cell comparison as such. Inspect the host
itself for claims about pixels or cursor shape.

## Handle differences

- A mismatch is a defect to fix or an open observation to investigate.
  Existing hiewbie behavior, passing tests and a similar-looking plugin
  cannot establish the reference.
- Record **each** intentional departure separately in the
  [decision register](../../../docs/ux-deviations.md). Show the owner the
  matched views **in the conversation**, labeled with the reference and
  candidate, before requesting a decision. Show a short synchronized
  sequence when a still hides timing, focus or the return path.
- Keep screenshots and recordings for these decisions ephemeral. Never save,
  commit or upload them. Show only the relevant area. Keep private paths,
  registration data, identities and binary fingerprints out of the comparison
  and register. If images cannot be shown safely, leave the item open.
- Request personal approval for one specific difference at a time. Silence,
  approval of another change, a merge, and a positive reaction to a demo do
  not grant it. Until approved, preserve the observed behavior for new work.
  Do not silently change a preexisting project contract. Record the decision
  and its scope. Reopen it if the scope changes.
