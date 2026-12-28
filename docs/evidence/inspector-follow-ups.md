# Inspector follow-up evaluation

[#1717](https://github.com/stokaro/hiewbie/issues/1717) covers a pinned position and file overview. [#1718](https://github.com/stokaro/hiewbie/issues/1718) covers additional readings and extension views. The baseline is the single passive panel delivered for [#1146](wide-inspector-1146.md#delivery).

## Layout and lifetime

| Scenario | Existing panel | Implication for a pin or overview |
| --- | --- | --- |
| 80 × 25 or Classic | Editor occupies the viewport. Existing position bar and per-mode bookmarks remain available. | A saved position can remain available while its reading is hidden. Keep the viewport entirely available to the editor. |
| 220 × 25, wide Hex or Decode | A 40-cell panel follows the cursor when the current row fits. | A pin can reuse this surface and label its saved file offset in the heading. A second column needs a separate layout decision. |
| Fewer than 12 document rows | Inspector hides. The document mode, cursor and pending digit remain usable. | Restore a pin when room returns if its source revision is still valid. |
| Resident HXE view | The extension owns the companion surface. | Keep one companion surface with the existing focus and close rules. |

A first pin could be one transient physical offset bound to the current document and interpretation. The editor would keep focus and its own cursor. Re-render a pinned reading after a same-layout edit only after resolving it against the current revision. Clear the pin on structural edits, reload, document or member change, and out-of-range positions. A Hex-to-Decode mode change could retain the same checked offset and recompute its reading. Existing per-mode bookmarks already cover storing and recalling several positions. Keep their lifetime independent from a pin. Per-mode visibility preferences are a separate session setting decision.

A file overview can summarize checked ranges, entry points and current selection using the parser's existing data and the existing PercentBar. A byte-density minimap would need explicit analysis and a result tied to the source revision. Discard its result on replacement or structural edits. Two-file comparison, independent alignment and refresh belong to [#257](https://github.com/stokaro/hiewbie/issues/257).

## Reading candidates

| Candidate | Input and work bound | Proposed disposition |
| --- | --- | --- |
| Float and short string readings | Reuse the same 8-byte Hex read for IEEE binary32/64 and printable text. A longer string preview needs an explicit size limit and encoding. | Review as optional Hex rows, including incomplete values, NaNs, signed zero, and byte order. |
| General field index | Use checked parser ranges and key lookups by revision and physical offset. Share the field index established in [#1729](https://github.com/stokaro/hiewbie/issues/1729). | Continue through per-format coverage and existing F8 navigation. |
| Data, indirect and instruction context | Use the checked address mapping and present runtime-dependent destinations as unresolved. | Instruction descriptions are tracked in [#1720](https://github.com/stokaro/hiewbie/issues/1720). Qualify a bounded data preview separately. |
| Incoming references and selection statistics | Work grows with the code or selection size. | Start from an explicit operation, with progress and cancellation. Publish only for the captured revision and selection. |
| Original and pending bytes | Read the logical bytes and their corresponding source bytes in the same bounded interval. A structural edit can remove the correspondence. | Consider a local preview with an explicit unavailable state for unmatched offsets. A full comparison uses #257. |
| Structured extension output | ABI 2 already provides `structure` views and `cursor`, `selection`, `revision`, `mode`, `focus`, and `size` subscriptions. | Start with an explicitly opened read-only resident view using the existing ABI. Keep it separate from per-cursor built-in readings until a measured use case calls for sharing the pane. |

## Evidence and acceptance bounds

On the local Apple Silicon build `9e3b2f71ee`, the macOS PTY replay passed
wide and narrow viewports, show and hide, resizing with an incomplete digit,
and the divider through the last document row.


The [counting-source regression](../../crates/hiewbie-core/src/command/inspector.rs) visits 128 Hex offsets above 4 GiB with reads limited to three bytes per call. Each displayed Hex reading consumes exactly eight bytes independently of viewport reads. The same test bounds the direct Decode preview, whose full budget is 48 bytes. The [core regressions](../../crates/hiewbie-core/src/command/inspector.rs) exercise a staged change, undo, short files, missing mappings, and truncated instructions. The [native cell tests](../../crates/hiewbie/src/terminal/wide_layout_tests.rs) cover the classic profile and preservation of the active digit, mark and branch keys. The [browser replay](../../scripts/web_smoke.mjs) exercises collapse and restoration on resize. [Resident extension tests](../../crates/hiewbie/src/terminal/extensions_tests.rs) cover an active cursor subscription.

The [ABI 2 update model](../adr/0013-integrated-plugin-workflows.md#resident-view-model) already supplies revision and sequence fields. For asynchronous extensions and scans, qualify old result suppression on a newer cursor or revision, hide and close, both paths of cancellation, and recovery after a failed read. A new automatic reading needs a counting-source test for its additional bytes and retained state. The original passive Inspector is synchronous, so hiding it leaves no independent operation to cancel.

These evaluations define the candidate behavior and its acceptance checks. New keys, focus changes and defaults require the individual decisions recorded in the [UX decision register](../ux-deviations.md).
