# ADR 0017: Pending edits kept on disk past the memory bound

- Status: Accepted. The owner approved it on 2026-12-19, with the
  limitations in [Current limitations](#current-limitations) as temporary.
  Implemented with [#1010](https://github.com/stokaro/hiewbie/issues/1010).
  [#1076](https://github.com/stokaro/hiewbie/issues/1076) extends the same
  store to ordinary commands and structural edits.
  The new recovery interactions have separate decisions in
  [SPILL-01](../ux-deviations.md#spill-01) and [SPILL-02](../ux-deviations.md#spill-02).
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

On 2026-12-19 the owner approved this record: "Approve ADR 0017 and merge
#1069 after CI passes. Treat the current undo boundary and editing
restrictions as temporary implementation limitations. Create follow-up issues
for transparent undo/redo across spill boundaries, unrestricted editing of
spilled documents, and configurable spill storage limits. The storage backend
should ultimately be transparent to editing operations. Ensure disk
exhaustion, corruption and interrupted writes are handled without losing
pending edits or damaging the original file. Document all current limitations
explicitly."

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

When an overwrite or byte restore would exceed the memory bound, the document
moves the current tier to the store before applying the checked change.
`Document::overwrite_bulk` additionally groups a run from a clean transaction.
Each Crypt preview retains the existing 64 KiB input limit. Applying the
preview uses the same bounded overwrite as typing in Hex.

### Mapping structural changes

The index distinguishes a record's original coordinates from its current
logical span. Each view holds a start, an exclusive end and the record offset
of its first byte. Both stored copies keep their original headers and digest.
A read clips the logical request to the view, translates to record coordinates
and maps the returned bytes back to the requested positions. Clipping a sparse
record trims gaps at both ends and drops a view with no remaining bytes.

An insertion keeps the prefix and shifts the suffix. A deletion omits the
removed span. A copy takes its source from the original index, so overlapping
destinations cannot overwrite unread input. A move also excludes the source
from the surviving spans. A pattern or imported snapshot replaces the covered
bytes in the piece layout. The same rules apply when the bytes cross 4 GiB.

Small edits in memory keep the existing sparse patch path. A large splice or
transfer can select the indexed path earlier if moving its patch vectors
would put pressure on history or exceed the memory bound. With disk data
present, pending memory values and restored markers first merge into a
private, unshifted index. A candidate index then references the appropriate
windows. Without memory changes a structural edit can share the original
records without appending data. Multiple windows can refer to one record.

Reviewed replacements that need the store validate all source ranges against
the starting revision. The document constructs the layout from right to left
and writes the candidate index in ascending logical order. Adjacent equal-size
HEM writes use chunks of at most 64 KiB within the original permission grant,
one review and one history entry. Length-changing literals keep their insertion
limit. A failed read, append or budget check leaves the original transaction
and Redo available. Truncation removes the unpublished tail when possible.

### Undo and Redo

[#1075](https://github.com/stokaro/hiewbie/issues/1075) removes the history
boundary at a move to disk. A Ctrl+F3 run starts from a clean transaction.
Its first change opens one history entry. Later replacements share that
entry through any number of moves. `Editor::begin_edit_with_pending` calls
`Document::finish_bulk` to end the group before saving. A failed save
leaves the group in edit mode. Ctrl+Z transfers the entire memory tier and
segment index to Redo. Ctrl+Y returns them. F9 retries the save, Esc discards
the transaction and a successful save clears both stacks.

In an existing edit history each bulk call is a separate command. A move
retains the previous index and the ranges that occupied memory. Undo reads
those ranges from the merged segments before switching back to the previous
index. Missing values in the ranges were baseline markers. Redo restores the
merged index and applies the triggering overwrite. Ordinary Undo distinguishes
an inherited value from an explicit baseline marker, so repeated Undo and
Redo preserve the memory count.

Both directions check the relevant segment copies again before changing
either stack, including references in the inactive index. Neither direction
appends data. A lost segment or two damaged copies fail the step without
changing the revision, the pending bytes, the original file or the history.
An attached store stays with its document while either stack refers to it.
Lowering the memory bound requires an empty history, including Redo.
Committing a new branch releases a store used only by the abandoned
branch. A failed edit or an unchanged overwrite preserves it.

An indexed structural command retains the original layout and index.
If it merged memory entries, it also retains their unshifted view. Undo
reconstructs those entries before exchanging the layout and index. Redo
reuses the shifted view. Discard, a successful save and other ends of the
transaction release both tiers.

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
| Index of logical segment views, up to 72 bytes each | 65,536 by default (4.5 MiB), at most 131,072 (9 MiB) in native settings |
| One encoded segment | 64 KiB |
| Decoded segment cache | one segment |
| Work of one move to disk | the memory tier, a second index, one decoded and one open segment |
| Building a structural change | active, merged and candidate indexes, one open record, bounded read and decode buffers |
| History of a Ctrl+F3 run | One entry sharing the same memory tier and index with Redo |
| Individual moves in an existing transaction | Retained indexes including unshifted views, memory ranges, layouts, literals and triggering overwrites count toward the shared 8 MiB history budget and 4,096 commands |

The memory tier moves to disk in one step. The step merges it with the disk
segments whose offset ranges it touches and writes the result as new
segments, so segments never overlap. Untouched segments stay where they are.
A forward or backward run touches at most the segment at its edge. Each
individual move adds its previous index to the history budget. Moving
between stacks exchanges indexes, so the total stays bounded by this
budget plus one active index. Reconstructing a prior memory tier needs
at most one additional temporary tier.

### Bound on disk size

By default the store may grow to 1 GiB, counting both copies of each segment and
segments that a later move replaced, so it holds at most about 512 MiB of
encoded pending bytes.
Past that, or past 65,536 segments, the overwrite fails before it changes the
document, with `spilled pending edit bytes exceeds the configured limit of
1073741824` or `spilled pending edit segments exceeds the configured limit of
65536`. The terminal shows the shorter setting name and limit at 80 columns.
If the earlier replacements save successfully, the status row keeps the
reason visible until the user dismisses the abort window. A failed save
shows its own error. A failed or partial append leaves the index unchanged
and requests truncation of the incomplete tail.

The [native settings](../settings.md#pending-edits-on-disk) for
[#1077](https://github.com/stokaro/hiewbie/issues/1077) accept 4 MiB through
2 GiB in `spill.bytes` and 32 through 131,072 in `spill.segments`. The
minimums leave room for both copies of a dense 1 MiB move with headers.
Sparse data can need more space. The maximums bound the temporary file
and index independently. Each regular file gets a fresh store and the
same configured limits, even when opened through History.

### Cleanup

- Save: adoption of the saved file empties both tiers and truncates the store,
  which closes the file and frees its blocks.
- Discard, Esc in edit mode, and Esc after a failed save: the same.
- A canceled or failed save: the pending edits stay, with their disk tier,
  for F9 or Esc.
- Crash or kill: the unnamed file has no name on Unix, and Windows deletes it
  when the process's handles close.
- Next session: after the first store passes the directory and file privacy
  checks, the process checks up to 4,096 entries for leftovers from a power
  loss. It removes only regular files with the temporary name pattern
  (`.tmp` and six ASCII letters or digits) and the segment signature
  `HBSPILL1`. It leaves links, unrelated files, unreadable files, and
  incomplete signatures alone. Live files have no name on Unix and cannot
  be opened by a second process on Windows.

### Recovery records

Recovery records never refer to the store. As before, the save writes a
checkpoint with the changed ranges and then a record with the complete staged
bytes; both read the logical document, so they copy the bytes from the disk
tier. A checkpoint with more than 65,536 changed ranges holds the whole
document, as before. The store is never reopened. An unresolved save record
keeps the document read-only until its question is answered, and takes
priority over a draft. A draft of the same bytes is settled with the record.
A different draft is a question of its own after No. After Yes it is kept, and
the visit does not journal.

### Pre-save journal

For [#1080](https://github.com/stokaro/hiewbie/issues/1080) the native
terminal checkpoints completed revisions of writable regular files. It shows the
new bytes first and records them right after, before it waits for the next key.
A held key records at least twice a second. A command that can end the visit
records first ([#1309](https://github.com/stokaro/hiewbie/issues/1309)). The [profile-independent switch](../settings.md#pending-edits-on-disk)
is `spill.journal`. It defaults to true. False skips both inspection and
writing. A failed configuration read also disables the journal in case
the file contained an opt-out. The device, browser, headless and read-only
paths do not start a journal.

**Storage.** A clean visit creates no data. A first change creates a
private `pending` directory alongside `spill` under the same state root.
The files use the same permission checks as the store. A digest of the
absolute native path selects the manifest. The editor checks the open
source's volume and file identity, length, timestamps, access attributes
and platform revision fields. Even a replacement with identical bytes
has a different file identity. The editor checks the revision again
before accepting a draft. It never writes to the original during recovery.

**Format.** A checksummed manifest of at most 8 KiB names one private,
single-link data file by its generated basename and identity. The body
holds the piece layout, literal or imported data, memory entries including
restored markers and one verified copy of each live disk record. It refers
to original extents by offset. A copied or clipped window refers to its
record by index, preserving sharing and the two tier limits. Parsing checks
piece counts, offsets, source extents, logical length, record order, lengths,
window bounds and references to prior records. Restoring rebuilds both
copies in a new private store. It keeps an unnamed snapshot for imported
and ordinary literal data. A complete cell typed at Hex EOF carries its
own tag. It holds a byte, a word, or an alignment zero followed by a word.
The reader checks the length and that zero before keeping the cell in
memory. This lets Backspace and F3 retract a final typed cell after a
restart. An ordinary insertion or a split piece stays ineligible.
Errors abandon any appended records before publishing the layout or
changing history.

**Publication.** An exclusive lock protects the current manifest. The
writer syncs the data first. Then it syncs a new locked manifest and
publishes it atomically, retaining both locks during replacement. The
first publication refuses an existing entry. A subsequent publication
checks the prior file identities and manifest contents. Directory sync
follows on Unix. A suffix records the most recent contiguous overwrite
when the previous generation and layout match. An interrupted append
leaves the earlier committed length and digest authoritative. Once the
suffix would exceed 2 MiB, or after a change of tier, layout, Undo or Redo,
the editor publishes a fresh image before retiring the previous one.

**Reopen.** A matching, complete draft opens a [choice](../commands.md#recovering-unsaved-edits).
Y verifies the data again and restores one undoable Hex transaction.
F9 commits it through the ordinary save path. N removes the draft.
Esc preserves it and skips journaling for this visit. A successful
replacement, an explicit edit discard or a full Undo retires the held
draft. Redo journals the pending bytes again. Save Copy As keeps the
transaction and the journal. A busy, damaged or foreign journal is left
alone and the editor reports why it cannot use it.

**Input.** Each new draft offer and page of the damage review clears
ordinary typeahead, including input deferred by workers. The terminal
cancels macro playback and discards queued module keystrokes. On Windows,
the editor reads these answers directly from the console, outside HEM
key hooks. Esc and Ctrl+C can still cancel. The editor resets the
visibility check on each frame. Y cannot restore or approve, and N
cannot delete a draft, while the question is clipped or covered.

### Corrupted or foreign data

Each segment is written twice, one copy after the other, and the index keeps
the SHA-256 of the segment as written. Every read checks a copy's digest,
then the segment's magic, offsets, lengths and order, before any byte is used.
When the first copy fails, the read uses the second one, so damage to one
copy loses nothing. Data that this document did not write cannot match an
index entry.

When both copies fail, a read that needs the lost record fails. A newer
pending byte or a byte explicitly restored to its baseline still reads
correctly. Before saving, the native editor checks each distinct active
record without trusting the display cache. A temporary I/O error stops the
save for a retry, even if the other copy fails its integrity check.

### Saving the intact edits

For [#1079](https://github.com/stokaro/hiewbie/issues/1079), an integrity
failure or short read on both copies refuses the ordinary save. A
[review](../../crates/hiewbie-core/src/document/salvage.rs) lists the
affected logical windows after copies, moves and clipping. Each range
keeps its underlying piece bytes. A damaged sparse window can contain
unchanged gaps. Newer values and explicit restores split the ranges so
no byte from memory is reported as lost. No damaged payload determines
a range. The index supplies the endpoints. There are at most as many
ranges as live windows plus memory entries.

The [confirmation](../ux-deviations.md#spill-01) shows four inclusive
Hex ranges per page. Only the last page accepts a fresh Y press and only
after a full draw. Replacement and Save Copy As have distinct prompts.
Approval belongs to that destination, revision and set of windows.
Metadata and dense staging retain their independent checks. The editor
verifies the review again before staging and before publication. A repair,
another fault or a new edit invalidates the earlier decision.

Only the staged read omits the named records. For replacement, the
checkpoint streams the same complete reviewed image as the stage. It
does not use a patch plan requiring the missing values. Cancellation or
failure retains the pending bytes and history. Saving a copy preserves
the original transaction. Only successful replacement adopts the new
baseline. The browser and device paths have no spill store.

### The original file

Moving pending edits to disk writes only the store. The original file changes
only through an explicit save. The Ctrl+F3 run still writes once, at its end,
through the save path with its staging and recovery record.

### Failures

The owner asked that disk exhaustion, corruption and interrupted writes lose
no pending edits and leave the original file intact. The code handles them as
follows; the tests are named under [Verification](#verification).

- Disk exhaustion while moving to disk: the failed or partial append is
  truncated away, the index and both tiers stay as they were, and the
  overwrite fails with the reason. The Ctrl+F3 run then stops as Esc does,
  with every replacement made so far still pending, and writes them through
  the save path. The original file is not touched before that save.
- Disk exhaustion or another failure during the save: a replacement fails
  before it changes the file, and the pending edits stay, with their disk
  tier, for F9 or Esc. A save
  [into a large file](0001-document-storage.md#in-place-saves-of-large-files)
  can fail between two writes. Its record then has the old and the new bytes.
- Interrupted writes: an interrupted append is the case above. A process that
  dies during a replacement leaves the original or the complete new file and a
  recovery record with the exact bytes, as in ADR 0001. A process that dies
  while it writes into a large file can leave old and new bytes in it, and the
  record can restore either version. Before the save,
  the last complete pre-save journal remains available on reopen.
- If an update fails, the terminal reports it. The failure leaves the
  editing transaction available for save or discard. A failed append or
  publication cannot replace the last complete draft with a partial one.
- Corruption of one copy loses nothing. When both fail, the normal save
  refuses publication. The user can retry or explicitly save intact edits.

## Current limitations

- The draft covers the last published revision. A process killed during
  staging can lose the current input. No recovery is promised for edits
  made while the journal is disabled, full or inaccessible. This is a
  process-interruption guarantee. Device power loss is outside this test.
- Drafts can contain sensitive bytes, including prior values in a suffix
  and data outside a clipped window in a shared record. They are private
  files without encryption. A body can reach 2 GiB independently of
  `spill.bytes`. Replacing a body needs space for both images temporarily.
  Opening a draft reads it to verify the digest. Accepting it rereads the
  data and needs space for the private snapshot and the rebuilt store.
  A lower store budget can refuse the draft without deleting it.
- One path identifies a draft. Opening another name of a hard-linked file
  does not pick it up. A kill between creating data and publishing its
  manifest or before removing retired data can leave an unreferenced
  private file. The editor never treats loose data as a draft.

## Consequences

- A Ctrl+F3 run is no longer limited to 1 MiB of replaced bytes; HIEW's final
  bytes and its total are reached through one save.
- Memory stays bounded by the table above for any number of replacements.
- Overwrites, Crypt, HEM writes, block operations and structural edits
  share the store. A fragmented edit can reach the index or history bound
  even with unused disk space. Undo and Redo cross changes to either tier.
- Every segment costs twice its size on disk.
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

- The [core journal tests](../../crates/hiewbie-core/src/document/spill_tests/pending.rs)
  cover both tiers, suffixes, shifts, shared windows, exact disk limits,
  invalid data, a short write, Undo, Redo and a fill over 4 GiB.
  They also restore a byte with a later digit change and retract a
  sequence of appended cells up to an ordinary insertion.
  The [native tests](../../crates/hiewbie/src/file/recovery/pending/tests.rs)
  kill a live writer before F9, check the lock, recover and save exact
  bytes, and reject damage and changed revisions. A storage-full fault
  immediately before publication preserves the earlier committed prefix
  and every live change for retry. The
  [terminal checks](../../crates/hiewbie/src/terminal/pending_tests.rs)
  cover History, explicit refusal, minimum size and opt-out. A second
  editor cannot overwrite the first draft or recover an incomplete digit.
  The [PTY replay](../../scripts/pty_smoke.py) uses SIGKILL on an editor
  after overwriting and inserting before F9. Input sent with the initial
  terminal reply can edit a clean file. An early N or Y followed by F9
  leaves the recovery offer open and preserves both the draft and the
  source. A second crash after typing past a partial Unicode OEM word
  checks that Backspace removes the whole append. Undo and Redo reverse
  that action. F9 saves only the overwrite of the final byte. The
  [Windows test](../../scripts/windows_pending_replay.ps1) runs six
  separate consoles. It checks startup keys with and without a draft,
  Backspace after a typed byte with a later digit change, Undo and Redo,
  the exact saved bytes, the timestamp and draft cleanup.
  The [paired observations](../reference/hiew-8.63.md#process-exit-before-f9)
  compare ordinary saves and an interrupted edit across 30 Windows launches.

- The [core recovery tests](../../crates/hiewbie-core/src/document/spill_tests/salvage.rs)
  cover clipped and shifted windows, newer bytes, truncation, transient
  errors, cache invalidation and stale approvals. The [terminal tests](../../crates/hiewbie/src/terminal/salvage_tests.rs)
  check all six ranges across two pages, resize, cancellation, exact
  replacement and copy bytes, file sizes and changes during staging.

- [Settings tests](../../crates/hiewbie/src/settings/tests.rs) check both
  defaults, each range, invalid types, diagnostics and a round trip through
  `--write-config`. The [file session test](../../crates/hiewbie/src/terminal/file_history/tests.rs)
  opens two files and returns through History. It checks the budget, bytes,
  generation and cleanup on each visit.
- The [history tests](../../crates/hiewbie-core/src/document/spill_tests/history.rs)
  damage or remove referenced records on both stacks, retry failed steps
  and exercise overlapping moves with a full store. The randomized model
  checks 2,000 operations and then unwinds and replays the surviving steps.
  The native failed-save test uses Ctrl+Z and Ctrl+Y before F9 or Esc and
  compares all file bytes at each boundary.
- The [model](../../crates/hiewbie-core/src/document/spill_tests/mapping.rs)
  checks 144 mixed structural operations, including overlaps, and compares
  every byte through Undo and Redo. [Segment tests](../../crates/hiewbie-core/src/document/spill_tests/windows.rs)
  exercise sparse gaps, high offsets, damaged inactive records and rollback.
  [Command tests](../../crates/hiewbie-core/src/document/spill_tests/commands.rs)
  exercise Crypt, block fill, import and cancellation. The native tests also
  check two HEM write paths over 1 MiB, a failed save after moving bytes,
  exact reopen and recovery from an interrupted save of a shifted document.
- In the core, bulk overwrites beyond the bound read back exactly. Random
  bulk and ordinary overwrites, restores, Undo and Redo match a model.
  A store that fills up partway through a move
  changes nothing (`a_failed_store_write_changes_nothing`); both disk limits
  fail with their resource; a damaged copy is read from the other one
  (`a_damaged_copy_is_read_from_the_other_one`); damage to both copies and
  foreign segments are refused while the rest stays pending
  (`corrupted_or_foreign_spill_data_is_refused`); rebase and discard release
  the store
  ([`spill_tests.rs`](../../crates/hiewbie-core/src/document/spill_tests.rs)).
- Native store: private unnamed file created on the first write, private
  directory, refused link, orphan cleanup that preserves unrelated files,
  and truncation of a partial write at the logical end. A save writes the spilled
  bytes once, a failed save at five fault points keeps them for an exact
  retry, and discard keeps the file
  ([`file/spill.rs`](../../crates/hiewbie/src/file/spill.rs)). A process
  killed before the replacement leaves the original, no spill file, and a
  recovery record whose copy has the exact bytes
  (`an_interrupted_save_of_spilled_edits_recovers_the_exact_bytes`).
- The Ctrl+F3 run: 384 replacements of 4,000 bytes, Esc past the bound, a
  store that cannot be created, a full disk after several moves
  (`fk52_full_disk_stops_the_run_and_keeps_every_replacement_so_far`), and a
  failed save followed by Ctrl+Z, Ctrl+Y and then F9 or Esc
  ([`replace_spill_tests.rs`](../../crates/hiewbie/src/terminal/replace_spill_tests.rs)).
