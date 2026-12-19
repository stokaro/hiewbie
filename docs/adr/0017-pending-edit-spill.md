# ADR 0017: Pending edits kept on disk past the memory bound

- Status: Accepted with [#1010](https://github.com/stokaro/hiewbie/issues/1010).
  The Ctrl+F3 run is the first user. Other large operations can use the same
  document call.
- Related requirements: UI-005 (the Ctrl+F3 run, FK-52); EDIT-002, EDIT-003,
  EDIT-008, EDIT-009 and EDIT-017 for the pending transaction, its save and
  its recovery; IO-002 for the memory bound.
- Base contracts: the resource table and the save sequence in
  [ADR 0001](0001-document-storage.md), and
  [architecture section 3](../architecture.md#3-document-and-storage-contracts).

## Context

A document keeps its pending overwrites in a sparse map in memory, bounded at
1 MiB of distinct byte offsets. The bound keeps memory and history bounded for
untrusted files. The Ctrl+F3 run keeps its replacements as pending document
bytes until it ends, so that the search sees what it already replaced, and
then writes the file once through the save path. At the bound the run stopped
as Esc does. HIEW 8.63 showed no such limit.

On 2026-12-19 the owner decided: "Implement disk-backed spilling for pending
edits when the in-memory limit is reached. Keep memory usage bounded, preserve
existing save, cancellation and recovery semantics, and avoid implicit
intermediate saves to the original file. Make this a reusable core capability
for large editing operations."

## Decision

### A disk tier under the memory map

`hiewbie-core` gives the pending overwrites two tiers. The memory tier is the
existing map, plus markers for bytes restored to their baseline value. The
disk tier is a set of immutable segments in a store that the platform adapter
supplies through the `SpillStore` trait: append, positional read, truncate.
The core never opens a path. Without a store the document behaves as before.

Reads apply the disk tier, then the memory tier, over the bytes of the piece
layout. A newer value in memory, or a restored marker, hides an older value on
disk. Save, search, the views, patch review and the recovery checkpoint all
read through the same logical document, so they see both tiers.

A large operation opts in with `Document::overwrite_bulk`. It checks and
applies one overwrite like `overwrite`, but it keeps no undo entry and drops
the transaction's undo and redo history. When the memory tier would pass its
bound and a store is attached, the call first moves the memory tier to the
disk tier and then applies the overwrite. Ordinary edits never move data to
disk; they keep the 1 MiB bound and its error.

`Editor::begin_edit_with_pending` enters edit mode with the document's pending
overwrites instead of discarding them. A Ctrl+F3 run that stayed within the
memory bound is staged as before, as one undoable replacement in edit mode. A
run with data on disk enters edit mode with its pending bytes as they are,
without an undo entry; the save writes them and Esc discards them.

While the disk tier holds data:

- Ordinary overwrites and byte restores still work on top of it, and Undo
  reaches back to the last move to disk, not further.
- Insertions, deletions, block copy and move, fills and imports are refused
  with `Save or discard the pending edits kept on disk before inserting,
  deleting or moving bytes`, because they would shift every offset on disk.
- Discard, a successful save and every other end of the transaction empty
  both tiers.

### Where the store lives

The native store is one unnamed file per document, created only when the
first segment is written, in the `spill` directory of hiewbie's state
directory: `$XDG_STATE_HOME/hiewbie/spill`, else
`~/.local/state/hiewbie/spill` on Unix and macOS, and
`%LOCALAPPDATA%\hiewbie\spill` on Windows. It is never created beside the
inspected file and never in the system temporary directory. Without a state
directory the editor attaches no store, and the 1 MiB bound applies as before.

- The directory is created with mode 0700 on Unix, and an existing one with
  group or other access is set to 0700. A path that is a symbolic link or not
  a directory, or a directory of another user, refuses the store.
- On Linux the file is an `O_TMPFILE`; on other Unix systems it is created
  and unlinked at once. On Unix its mode is set to 0600. On Windows it has a random name and is
  opened without sharing and with delete-on-close. On every host the step
  that makes save stages private (Windows DACL, macOS and FreeBSD inherited
  ACLs) runs before any data is written.
- A store that cannot be created or written fails the overwrite that needed
  it, with the reason, before the document changes. The Ctrl+F3 run then
  stops as Esc does and writes the replacements made so far, as it did at the
  old bound.

### Memory bound

| Part | Bound |
| --- | ---: |
| Memory tier: pending values and restored markers | 1 MiB entries, the existing bound |
| Index of disk segments, about 64 bytes each | 65,536 segments, 4 MiB |
| One encoded segment | 64 KiB |
| Decoded segment cache | one segment |
| Work of one move to disk | the memory tier, a second index, one decoded and one open segment |
| History of bulk overwrites | none |

The memory tier moves to disk in one step. The step merges it with the disk
segments whose offset ranges it touches and writes the result as new
segments, so segments never overlap. Untouched segments stay where they are.
A forward or backward run touches at most the segment at its edge.

### Bound on disk size

The store may grow to 1 GiB, counting segments that a later move replaced.
Past that, or past 65,536 segments, the overwrite fails before it changes the
document, with `spilled pending edit bytes exceeds the configured limit of
1073741824` or `spilled pending edit segments exceeds the configured limit of
65536`. A failed or partial append is truncated away and leaves the index
unchanged.

### Cleanup

- Save: adoption of the saved file empties both tiers and truncates the store,
  which closes the file and frees its blocks.
- Discard, Esc in edit mode, and Esc after a failed save: the same.
- A canceled or failed save: the pending edits stay, with their disk tier,
  for F9 or Esc.
- Crash or kill: the unnamed file has no name on Unix, and Windows deletes it
  when the process's handles close.
- Next session: before a process creates its first store in the directory, it
  deletes regular files left there, for example after a power loss on
  Windows. Files in use by another instance have no name on Unix, and on
  Windows they cannot be deleted while open.

### Recovery records

Recovery records never refer to the store. As before, the save writes a
checkpoint with the changed ranges and then a record with the complete staged
bytes; both read the logical document, so they copy the bytes from the disk
tier. A checkpoint with more than 65,536 changed ranges holds the whole
document, as before. The store is never reopened. Pending edits are lost on a
crash before the save, as pending edits in memory are.

### Corrupted or foreign data

The index keeps a SHA-256 of each segment as written. Every read checks the
digest, then the segment's magic, offsets, lengths and order, before any byte
is used. A mismatch fails the read with `spilled pending edits failed their
integrity check`. The save stops before it publishes anything, and the pending
edits can only be discarded. Data that this document did not write cannot
match an index entry.

### The original file

Moving pending edits to disk writes only the store. The original file changes
only through an explicit save. The Ctrl+F3 run still writes once, at its end,
through the save path with its staging and recovery record.

## Consequences

- A Ctrl+F3 run is no longer limited to 1 MiB of replaced bytes; HIEW's final
  bytes and its total are reached through one save.
- Memory stays bounded by the table above for any number of replacements.
- Large operations other than the run, such as Crypt or HEM writes, keep the
  1 MiB bound until they call `overwrite_bulk`.
- Undo cannot cross a move to disk, and structural edits wait for a save or a
  discard while data is on disk.
- `Document::patches` reads the disk tier and can now fail.
- The browser and device sources attach no store and keep their bounds.

## Alternatives considered

- Write the file at the bound and continue (the issue's first option):
  rejected by the owner, because it saves the original file in the middle of
  a run.
- Keep match offsets instead of bytes: needs a repeated-patch kind in the
  overlay and the save path, and still grows with the number of matches.
- Dense replacement pieces in the piece layout: reuses the snapshot origin,
  but writes every byte of the covered range to disk and counts against the
  4,096-piece limit.
- Layered segments without merging: cheaper moves, but reads would check
  every layer, and the number of layers grows with every move.

## Verification

- Core, with a store in memory: bulk overwrites past the bound read back
  exactly with at most the bound in memory; random bulk and ordinary
  overwrites, restores, undo and redo match a model; structural edits are
  refused while data is on disk; a failed store write changes nothing; both
  disk limits fail with their resource; damaged and foreign segments are
  refused; rebase and discard release the store
  ([`spill_tests.rs`](../../crates/hiewbie-core/src/document/spill_tests.rs)).
- Native store: private unnamed file created on the first write, private
  directory, refused link, sweep of left files; a save writes the spilled
  bytes once, a failed save at five fault points keeps them for an exact
  retry, and discard keeps the file
  ([`file/spill.rs`](../../crates/hiewbie/src/file/spill.rs)). A process
  killed before the replacement leaves the original, no spill file, and a
  recovery record whose copy has the exact bytes
  (`an_interrupted_save_of_spilled_edits_recovers_the_exact_bytes`).
- The Ctrl+F3 run: 384 replacements of 4,000 bytes, Esc past the bound, a
  store that cannot be created, and a failed save followed by F9 or Esc
  ([`replace_spill_tests.rs`](../../crates/hiewbie/src/terminal/replace_spill_tests.rs)).
