# Revision-bound annotations

Names, comments, color marks, and optional bookmark snapshots belong to the
inspected revision. They live in a UTF-8 JSON sidecar beside the native file
with the suffix `.hiewbie-meta.json`. Annotations are available when the
binary is open read-only. The commands never write its bytes or modification
time. The directory must allow sidecar publication.

## Commands

| Key in view mode | Action |
| --- | --- |
| F12 | Open Names to browse names, comments, and color ranges. |
| Shift+F12 or Alt+F12 | Add or edit a name at the current byte. |
| `;` | Add or edit a comment at the current byte. |
| Alt+M | Choose a color for the completed block or current byte. |
| Alt+N | Follow the next resolved color range in file order, wrapping at EOF. |
| Ctrl+F10 | Save staged annotations, opted-in bookmark slots, and configured session positions. |

Enter in Names follows the selected entry and records the origin for
Backspace. F5 edits its text, Delete removes the entry, and R reattaches it
to the editor cursor or completed block. F2 saves the sidecar. F3 toggles
bookmark persistence for that file. F4 starts reconciliation when the sidecar
describes another revision. An unsaved metadata change prompts for Save,
Discard, or Stay before leaving the visit. The annotation editor is available
from view mode. Enter commits the field to memory, and Escape cancels it.

A new name or comment defaults to a file offset. F2 in its entry form cycles
through file offset, virtual address, and selected-container slice offset.
Mapped entries require an unambiguous backed byte. Colors are physical
ranges. Select the same range and choose another color to change it. The
latest added overlapping range takes precedence. Navigation excludes stale
entries. The list labels file offsets `FO`, virtual addresses `VA`, and
slice offsets `SL`. Mapped entries outside their recorded slice appear
stale while another member is active.

The default keeps all eight slots per view transient, including when
switching arguments. F3 in Names opts the current file into snapshots. Save
explicitly with F2 in Names or Ctrl+F10. A matching reopen restores the
numbered slots, active slot, cursor, viewport, and saved Decode bitness.
A bookmark saved for a selected container member also selects that member
on recall. The snapshot can retain built-in Text encoding settings. The
ordinary History state file remains independently configurable.

## Sidecar contract

- The envelope identifies `hiewbie-annotations`, a version, a source revision,
  and metadata. The revision is the native volume/device and file ID, byte
  length, and full SHA-256. It excludes path and timestamps. Rename the
  sidecar alongside its binary to carry annotations across a rename that
  preserves file identity. A copied, replaced, or byte-modified file requires
  explicit reconciliation. Digest verification reads the checked source in
  bounded chunks and can be canceled with Escape.
- Version 1 accepts annotations only. Version 2 adds optional bookmark
  snapshots and a built-in Text profile. A successful save upgrades version 1
  to version 2. A profile stores the built-in mode index, code page, and odd
  alignment. Annotations always use UTF-8. Unknown versions, invalid JSON,
  conflicting paths, and sidecars over 1 MiB are reported while raw file
  access remains available. Invalid sidecar content is retained.
- Annotations have positive numeric IDs, a typed anchor with a physical
  offset and length, and text or a color. Virtual and slice addresses retain
  their distinct coordinate and selected member. The editor limits the
  sidecar to 1,024 annotations and 160 UTF-8 bytes per name or comment.
- A revision mismatch quarantines entries and withholds saved bookmarks.
  F4 and Y authorize saving the reviewed data for the current revision.
  Entries stay stale until individually reattached with R or removed.
  Choosing F4 never changes the binary or guesses a replacement address.
- F9 on a staged byte transaction adopts the new verified binary first.
  Physical anchors follow the retained source-byte provenance. Deleted,
  split, and partially removed ranges become stale. Mapped points retain their
  original domain and resolve only when that coordinate still identifies the
  surviving byte. Undo and discard precede rebasing and preserve the original
  coordinates. Opted-in bookmark slots follow surviving cursor positions,
  retain their numbering, and clear positions whose source byte was deleted.
  Save the rebased metadata separately. If the editor exits before that
  publication, the previous sidecar is reported stale on reopen.
- Cooperating editors hold an exclusive advisory lock on a sibling
  `.hiewbie-meta.json.lock` file and compare the sidecar digest read during
  open or the last save. A competing update is reported and stays on disk.
  The editor syncs a sibling temporary file and publishes it using native
  atomic replacement or no-clobber creation. Unix additionally syncs the
  containing directory and reports post-publication sync errors. The lock
  file is kept to preserve lock identity. These guarantees assume an
  ordinary local filesystem and cooperating writers.

The native sidecar is a hiewbie format. Original HIEW name/map interchange
is tracked in #55. The portable editor commands share address validation and
mutation rules with headless replay. The native terminal owns the sidecar
and bookmark opt-in UI.

## Verification

Run the workspace gate with `cargo xtask check`. The core tests exercise
surviving byte provenance, stale anchors, and fixed per-view slot snapshots.
The native storage tests exercise schema migration, rename and replacement,
truncation, conflicts, malformed metadata, size limits, and unchanged bytes
and timestamp. The generated PTY file exercises the normal keyboard routes,
reopen, navigation, reconciliation, and malformed-sidecar fallback.

```sh
cargo build --locked -p hiewbie
python3 scripts/pty_smoke.py --binary target/debug/hiewbie --only-annotations
```
