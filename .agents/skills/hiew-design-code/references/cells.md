# Cell and color rules

## Coordinates

Use zero-based `(x,y)` from the upper left. An outer surface includes its
padding and the close mark. A **frame** means the visible border inside that
surface. See [measurements](screens.md) for the two sizes. Count columns
on the terminal grid, including padding. Measure display width after
escaping control characters and clipping untrusted labels.

- At 80×25 the title occupies row 0, the viewport rows 1–23 and the bar
  row 24. The scroll indicator uses column 0. Keep address, format, access,
  operation and decoder state in the title. Do not insert a toolbar or
  permanent explanatory line.
- Keep the bar visible under dialogs. At 80 columns slot `n` starts at
  `8 × (n − 1)`. The number occupies two cells, the caption six. A missing
  command leaves its number and a blank label. At 100 columns the original
  shows twelve 8-cell slots plus four shaded cells. Check
  [BAR-01](../../../../docs/ux-deviations.md#bar-01) for project policy.
  Keep pointer hit testing on the same boundaries as rendering.
- For the measured inset dialogs the border is two columns and one row
  inside the surface. The close mark occupies the final three cells of
  the **outer** top row. A list row starts one more cell inward on each
  side. A 76-column surface yields a 72-column frame and a 68-cell focus
  stripe. Numeric values align on the right, offsets use consistent widths.
- Dim the original glyphs at `(+2,+1)` from the surface. A normal blue
  document shines through as dark cyan on black, a gray window with black
  text as black on black. Keep shadows off the key bar. A child obscures
  only its own surface and shadow. Render the parent first.
- Put column names in the top border of a list when the reference does.
  Use the lower border for the current filter, range, or selection status.
  Retain empty rows. Avoid shrinking an object table to a one-row box.
  Keep summaries dense and neutral. Do not tint a heading as though it
  were a selected row, or fill a summary with strips of menu color.
- Match the actual vertical anchor. The measured object table has its top
  border at y=6 on 80×25 and y=11 on 100×35. The resource and field lists
  keep their top border at y=3 and grow with the viewport. The mode picker
  and text inputs stay centered. Clamp for smaller terminals, scroll to the
  active row, and keep the caret in the field.

## Color roles

These are the low byte of a Win32 character attribute in hexadecimal.
The high nibble names the background, the low nibble the foreground.
Use terminal color roles. The same index can have different RGB values
in different hosts. Black is 0, blue 1, green 2, cyan 3, red 4, magenta 5,
gray 7, dark gray 8, bright cyan B, yellow E and white F.

| Attribute | Role observed in 8.63 |
| --- | --- |
| `70` | Black on gray. Title, passive summary, field prompt and metadata |
| `78`, `38`, `58`, `48` | Close mark on gray, cyan, magenta and red |
| `02` | Green scroll indicator on black |
| `1B` | Bright cyan document text on blue |
| `71` | Current Hex byte pair and matching text cell, current Code byte |
| `1E` | Changed byte and its text cell, inline Goto field, some Code tokens |
| `5E` | Marked block in the Hex and text columns |
| `07`, `30`, `37` | Function number, enabled caption, blank or inactive caption |
| `30` | Black on cyan. Menu surface and list frame |
| `31` | Blue on cyan. Ordinary populated list rows |
| `0F` | White on black. One selected row or focused value |
| `50`, `5F` | Black frame and white data on magenta in the PE field editor |
| `3F` | White on cyan. Active input, including unused patterned cells |
| `4E` | Yellow on red. A short error or unavailable action |
| `03`, `00` | Dim shadow over document text and over black dialog text |

Avoid inferring focus from a stored cursor coordinate alone. Windows can
retain the previous caret position while hiding the cursor. Check visible
input with the caret and verify selection with the attribute run. A list
cursor and a text insertion point have different treatments.

## Reuse in this repository

Start in `crates/hiewbie/src/terminal/`.

| Need | First place to inspect |
| --- | --- |
| Document, title, function slots, frame insets and shadows | `render.rs`, including `draw_dialog_at`, `FunctionSlots` and `dialog_surface_with_dimmed_shadow` |
| Two-column summary | `pe_header.rs` and `render_header_columns_with_widths` |
| Stack of windows and contextual actions | `analysis.rs`, `modal_keys.rs` and `help.rs` |
| List with top and bottom border titles | `nested_table_surface`, `pe_resources.rs`, `pe_imports.rs` |
| List that HIEW lacks, with its state in the lower border and a note under it | `list_window.rs` |
| Input selection, editing and caret | `field.rs` and the existing file or search prompt |
| Native tests | `terminal/tests.rs`, the relevant sibling test module, `scripts/pty_smoke.py` and `scripts/windows_prompt_smoke.ps1` |

An extension can supply the values for a summary, rows for a list, or the
contents of a specialized preview. It should not invent another title bar,
color theme, command strip, or private disassembly window. Keep source
offsets and interpretation visible. Reserve content-specific RGB for
the data being viewed, with provenance and a numeric fallback. Match the
frame, selector, prompts and cancellation behavior to the corresponding
HIEW operation.
