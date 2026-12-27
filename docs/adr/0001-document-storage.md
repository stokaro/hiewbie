# ADR 0001: bounded raw-byte documents and replacement saves

Status: accepted for native overwrite and bounded structural edits.
Device editing and recovery before completed save staging remain open. Related requirements: EDIT-001..022,
ADDR-001..002, IO-001..007, TEST-002/003/007/013.

## Decision

`hiewbie-core` owns a logical `Document<S: ByteSource>`. File offsets use the
explicit `FileOffset(u64)` type. A source supplies bounded random reads; native
files and in-memory fixtures use the same logical document operations. No mmap
or whole-file buffer is required. A native source checks both the open handle
and the currently named file for identity/metadata changes around reads.
Unix opens use nonblocking flags before checking the opened object's type so
that an accidental FIFO, including a replacement FIFO, cannot stall the editor.
Only regular files are accepted by this adapter.

The logical layout stores ordered runs of source offsets, repeated fill bytes,
or bounded literal buffers. Adjacent compatible runs coalesce. A splice retains
its prior layout and deleted overwrite entries for undo. Reads traverse the
layout and apply sparse overwrite entries keyed by logical offset. Surviving
entries shift with their bytes. Validation, source reads when needed, and
resource checks precede mutation. Undo/redo for structural edits needs no
source reads. An empty insertion or deletion and truncation at EOF preserve
history and generation. An insertion position can be at EOF, including offset
zero for an empty source.

Source-byte restore follows each surviving byte to its offset in the persisted
source. Restoring an inserted byte reports that it has no source origin.
Deletion followed by a separate insertion creates new bytes without source
origin, even when the values match. Undoing deletion restores previous source
provenance and pending overwrites. Discard returns to the original layout.
A successful save makes every saved byte part of the new source baseline.

Structural changes, including undo and redo, advance the logical generation.
The editor clamps the numeric cursor and clears block marks, screen bookmarks,
search and string sessions, reference results, branch-return history, and
selected image scope. The explicit decoder profile persists. Interpretation
is refreshed from the logical document. Insert, delete, and truncate operate
on the specified byte range. Executable headers, checksums, offsets, and
relocations are interpreted from the resulting bytes and receive no implicit
updates.

| Resource | Initial bound |
| --- | ---: |
| One read, overwrite, or literal insertion | 64 KiB |
| Runs in one logical layout | 4,096 |
| Distinct pending byte offsets in memory, with a private store for eligible native files ([ADR 0017](0017-pending-edit-spill.md)) | 1 MiB |
| Combined undo and redo payload, including retained layouts | 8 MiB |
| Combined history records | 4,096 |
| Search literal | 4,096 bytes |
| One search step | At most 64 KiB |

Map/history overhead is additional and bounded by entry and record counts.
Limits produce explicit errors before changing a transaction. A repeated-byte
insertion uses a run independent of its length, and deletion retains source
ranges instead of copying their bytes. Native file imports use the snapshot
and disk budget described below. Other large literal entry and persistent
crash recovery remain open. Search uses incremental KMP, preserves matches across
chunks, and rejects stale document generations. Cancellation drops the search.
The frontend scans one bounded step per event-loop iteration.

## Save sequence and commit point

1. Verify source identity, metadata, and the supported save policy. The terminal
   runs these checks and private stage creation on a scoped worker.
2. For a clean transaction, reopen the verified source without rewriting it.
3. Create a private sibling temporary file in the destination directory.
4. Stream the changed byte ranges to a private checkpoint. A scoped worker
   syncs and publishes the checkpoint before full staging starts. During the
   flush, the terminal redraws on resize and acknowledges Esc or Ctrl+C with
   a cancellation message. Any filesystem call already in progress can finish
   before cleanup. A scoped worker streams both the checkpoint and the complete
   logical document in 64 KiB blocks. While a filesystem call is pending, the
   terminal can show cancellation and continue redrawing without reading the
   document. The worker stops before its next chunk. After it joins, the editor
   drops the checkpoint and stage and retains the edit history.
5. Show the finishing phase before handing the staged file to a scoped worker.
   The terminal handles resize and accepts Esc or Ctrl+C until publication
   starts. It holds up to 32 ordinary key events for the editor after success.
   A pending filesystem call can finish before canceled staging is cleaned up.
6. Set the final length and sync the logical bytes. Atomically replace the
   checkpoint with the complete recovery record while holding both file locks.
   On Windows, clear the temporary file attribute before publication. This
   record makes recovery independent of the source bytes.
7. Apply and sync supported metadata and recheck the source and stage identities.
   The worker claims publication before attempting exchange or reserving
   the original entry. Cancellation and publication compete for this transition. A successful
   cancellation leaves the source unchanged and removes the record and stage.
   Once the worker claims publication, Esc and Ctrl+C leave the worker to
   complete the operation. The commit point is the exchange (subject to
   verification and rollback) or creation of the new destination link.
8. Notify the terminal after the destination entry is published. If checking
   it is still in progress, show the published phase while sync and verification
   run. Sync the replacement and its directory. Reopen the replacement read-only,
   compare its identity with the staged file, and close the writer before
   capturing the new revision. Remove the recovery record after verification,
   then join the worker and adopt the result in the terminal. On success,
   clear the overlay and history, leave edit mode, and display success. Terminal
   I/O failure also joins the worker before returning.

FreeBSD UFS can update change time during deferred filesystem bookkeeping. On
a live UFS source, the editor also monitors the opened vnode for data, metadata,
link, or identity changes. A change-time-only difference can be accepted when
the watch reports no mutation. Other differences and notifications still refuse
replacement. Without a working UFS watch, the editor checks change time strictly.

```mermaid
flowchart TD
    Pending["Source plus pending bytes"] --> Validate["Validate source and create private files"]
    Validate --> Checkpoint["Sync edit ranges and publish checkpoint"]
    Checkpoint --> Stage["Stream complete logical bytes"]
    Checkpoint -->|"Esc during checkpoint sync"| Retain
    Stage --> Finish["Worker takes the staged save and terminal handles resize"]
    Finish --> Record["Sync staged bytes and upgrade recovery record"]
    Record --> Metadata["Apply and sync metadata"]
    Metadata --> Replace["Claim publication and replace"]
    Metadata -->|"Esc before publication"| Retain
    Checkpoint -->|"process stops during staging"| Replay["Verify edits and reconstruct from the recorded source revision"]
    Record -->|"process stops"| Recover["Classify source and verify staged bytes"]
    Metadata -->|"failure or process stops"| Recover
    Replace --> Verify["Report publication and verify the new source"]
    Verify --> Adopt["Clear transaction and continue"]
    Validate -->|"error or Esc"| Retain["Keep original and pending edits"]
    Stage -->|"error or Esc"| Retain
    Replace -->|"before commit error"| Retain
    Verify -->|"error after commit"| Reopen["Report replacement; require reopen"]
```

Precommit failures retain the original file and pending history, except for any
independent external writer's changes. A failure after replacement uses a
distinct error and persistent UI state: the file was replaced, further editing
is blocked, and Esc exits so the user can reopen it. The application never
reports that an already completed replacement was rolled back.

An earlier Windows implementation used direct replacement. Native tests
showed that readers could keep old handles across Rust's replacement but
prevented the original tempfile-based save. The current NTFS path moves the
old entry to a reserved name and creates a new link without replacement.
The regression still checks both readers' byte sequences.

## Initial policy and limits

- Replacement requires a writable source with one name and a
  regular directory entry. A file with several names is
  [written in place](#in-place-saves-of-large-files). On open and on entry to edit mode,
  the terminal identifies a symbolic link or a read-only file and offers
  Alt+S to save the pending edits at a new path.
- On Unix, a different owner prevents replacement, and such a file is written in place.
  If a new sibling would
  inherit a different group, the editor sets the original group on the empty,
  private stage before writing any data. If that permission is unavailable,
  the editor reports it and keeps Save Copy As available.
- The original file length, modification time, identity, and available metadata
  must stay unchanged. Unix also compares device/inode, link count, mode,
  owner/group, and change time. Access time is excluded because reads may change
  it. The safe `same-file` handle wrapper supplies portable identity checks;
  its Windows identity has documented filesystem-specific false-positive limits.
  A conflict reports the first changed metadata field or path identity.
- Ordinary modes and executable bits are preserved. Linux and macOS
  replacement saves capture visible extended attributes from the original
  handle and apply them to the staged inode. Linux POSIX access ACLs are part
  of this snapshot. FreeBSD uses the user namespace. Inherited attributes
  absent from the original are removed. The stage is verified and the original
  attributes are checked again before rename. An attribute failure leaves
  replacement incomplete.
- macOS extended ACLs and FreeBSD POSIX.1e and NFSv4 access ACLs are captured
  separately from extended attributes, preserving their entries, identities,
  and permissions. On both hosts, save staging, the recovery record, and
  recovery-copy staging clear inherited ACLs before writing any payload.
  Replacement installs the snapshot and reads it back on the staging handle.
  A changed source ACL refuses replacement and retains the staged recovery bytes.
  Save Copy As and recovery copy output use their private creation mode.
- The metadata snapshot is bounded to 64 KiB of names, 8 MiB per value, and
  16 MiB of values in total. The editor refuses replacement for attributes
  that encode Linux IMA/EVM integrity, file capabilities, or macOS compressed
  storage state. Save Copy As is available for the logical bytes.
- Windows replacement reads the named data streams listed by the opened file
  handle. It checks each stream's file identity before reading its bytes,
  writes the streams through the staged file handle, and verifies and flushes
  the staged streams before publication. The save limits are 64 KiB of stream
  information, 256 named streams, 8 MiB per stream, and 16 MiB total. Before
  rename it rechecks the source list and exact bytes. Where the filesystem
  provides change time, the native save also checks it against the open
  revision even when the file has no named streams. Save Copy As carries
  the logical default stream.
- On Windows volumes with persistent ACLs, staging, the recovery record, and
  recovery copy use a protected DACL granting access to the process account.
  The editor verifies the Windows owner and integrity label before staging,
  and attempts to preserve a different primary group on the empty stage.
  It refuses replacement if the owner, group, or integrity label cannot
  match. It rechecks the source security information and restores the original
  DACL and inheritance settings immediately before rename. It copies a bounded
  native backup security descriptor for the owner, group, and DACL so Windows
  retains the ordered entries and inheritance control flags. It queries the
  DACL and integrity label separately. A combined query on hosted NTFS returned
  a different inheritance flag even when the raw descriptors matched. It
  verifies the descriptor before rename. A failed rename restores private
  access to the retained stage. A native NTFS test holds the original without
  delete sharing, verifies that publication fails, copies the exact logical
  edit from recovery, and retries the same transaction after clearing the
  checked record. The retry applies its structural changes once.
- FreeBSD replacement checks system-namespace names when the process has
  permission to list them. An attribute other than the active file ACL's
  backing attribute refuses replacement before staging. The adapter checks the
  source again before rename and also checks the stage. Save Copy As remains
  available for logical bytes. When the system namespace cannot be listed,
  the terminal asks before replacement. The FreeBSD guest qualification
  measures the risk on UFS. Root sets a system attribute on a file owned by
  an ordinary user. That user cannot list it. After an approved replacement
  the attribute is gone. The same warning applies to a plain control because
  the editor cannot distinguish the two files.
- Windows audit SACL entries are visible only through a handle opened with
  `ACCESS_SYSTEM_SECURITY`, which requires `SeSecurityPrivilege`. Before the
  first save the editor enables that privilege if the token holds it; the
  privilege permits reading and setting audit entries and bypasses no DACL
  check. With it, the editor captures the source audit entries and the SACL
  protection flag, sets them on the empty stage, verifies them before rename,
  and treats a source audit change during staging like any other access
  control change. A stage that cannot match refuses replacement, and Save
  Copy As remains available. When the audit list on a volume with persistent
  ACLs is unreadable, the terminal asks before replacement. An approved
  replacement keeps the entries inherited from the directory and can lose
  entries set directly on the file or a SACL protection flag. `ReplaceFileW` does not preserve SACLs either.
  Inherited entries are the usual way audit policy reaches files. Tests run
  the replacement steps with a restricted token that holds no privileges.
  The audit tests skip on a host whose token lacks the privilege; the
  Windows CI jobs set `HIEWBIE_REQUIRE_AUDIT_PRIVILEGE=1`, which makes them
  fail there instead.
  Resource attribute and scoped policy entries are not compared.
- On Linux and macOS, publication is checked. Before the final source check,
  the editor arms a watch on the opened source: inotify on its descriptor
  link on Linux, a kqueue vnode filter on macOS. It then exchanges the staged
  file and the source in one step with `renameat2(RENAME_EXCHANGE)` or
  `renamex_np(RENAME_SWAP)`. After the exchange it requires that the displaced
  entry is the opened source, that the published entry is the staged file,
  and that the watch saw no write, truncation, link, or attribute change.
  The exchange itself reports only `IN_MOVE_SELF` on Linux (overlayfs, tmpfs,
  ext4) and `NOTE_DELETE` on APFS, and neither is treated as a change. If the
  watch cannot be armed (no `/proc`, or the inotify watch limit is reached),
  only the identity checks apply.
  macOS keeps the attribute `com.apple.macl` with the path. The exchange moves
  it between the two files and reports `NOTE_ATTRIB` for the source. After an
  event of that kind alone, the editor compares the source with the state read
  just before the exchange: length, modification and creation times, identity,
  mode, owner, link count, flags, access control list, and every other
  extended attribute. Any difference is a change by another program.
  A change that the watch reports before the exchange refuses the save without
  moving the files.
  If a check fails, the editor exchanges the entries back. The original path
  then keeps whatever another process wrote or put there, the save fails, and
  the recovery record and stage are retained. A same-length write that
  restores the modification time is refused this way. Both exchanges advance
  the original's change time, so the open document must be reopened; the
  retained stage holds the exact edit unless the stage itself was substituted,
  in which case recovery refuses it. If the exchange back fails, the
  replacement stays published, the error names the stage path that now holds
  the previous file, and the terminal requires a reopen. An interruption
  between a successful check and removing the displaced original can leave
  the previous file under the stage name.
- When Linux or macOS lacks exchange support, and on FreeBSD and Windows,
  the editor first pins the staged file as `ready` in a new sibling directory
  named `.hiewbie-reserve-*` (mode 0700 on Unix). This tests hard link support
  before moving the source. It moves the entry at the original path to
  `original` inside that directory, checks what it actually moved against the
  open handle, and checks for writes. Only a verified source and stage allow
  a hard link from `ready` to the vacant path. Creating this link commits the
  save. A competing entry makes link creation fail without replacing it.
  After verifying the published identity, the editor removes its staging name,
  rechecks the displaced file, then removes the backup and pin.
- This fallback **briefly leaves the original path absent**. This tradeoff was
  accepted for [#676](https://github.com/stokaro/hiewbie/issues/676) to keep
  ordinary F9 available. Readers opening the path in that interval can see a
  missing file. Existing handles continue to refer to the prior file. A
  precommit failure restores the entry actually displaced by linking it back
  without replacement. If restoration fails, the error names the retained
  backup. A failure after publication reports a published save that needs
  inspection and keeps the backup on verification failure. The editor never
  retries by renaming over an occupied destination. A filesystem without
  same-volume hard links, write access to the directory, or the required
  source checks can refuse F9. Use Alt+S (Save Copy As) with a new path.
- A process stop during the gap can leave the path missing, with the
  displaced file in `.hiewbie-reserve-*/original` and `ready` still linked
  to the edit. Opening the path from the command line, Files or History, or
  `hiewbie --recovery FILE` on a terminal, reports this and asks before moving
  the original back. Declining in Files or History keeps the current document
  and returns to the list. Other file navigation in the editor only names the
  reservation. Without a terminal, `hiewbie --restore-original FILE` does it.
  Recovery finds the reservation beside the path by its name and its
  contents: it belongs to the record only if `original` is the recorded
  source revision or `ready` is the recorded stage, it holds nothing else,
  and each entry still has its recorded identity and metadata. Anything else
  refuses restore and Clear and names the reservation for inspection. Opening
  the path then gives the ordinary open error. Restore links `original` back
  without replacement, so a file that has taken the path stays and the
  original stays in the reservation. The reservation is removed only after
  the original is back at the path and the directory is synced. Clear
  refuses while the path is empty and the original is reserved, because the
  record is then the only check of the reserved file. After a restore, the
  recorded bytes can still be copied with `--recover-copy`.
- A stop after the link but before cleanup leaves the saved file at the path
  and the record `Committed`. Clear then verifies that the path and the
  staging name are both the saved file and removes the staging name, the
  reservation and the record, as the completed save would have done. If
  another file has taken the path instead, Clear removes the record, the
  stage and `ready` and keeps the reserved original. The process termination
  test covers both intervals without claiming power-loss durability.
- The fallback requires an active inotify watch on Linux or a kqueue vnode
  watch on macOS and FreeBSD. It checks local writes and truncations before
  and after linking. Moving the source into the reservation is expected.
  An identity mismatch detects both move-away with substitution and deletion
  with substitution. Remote changes such as another NFS client's writes may
  escape local notifications. The FreeBSD guest runs the file tests on UFS.
  The [restart qualification](#restart-qualification) cuts power to it on
  UFS and ZFS.
- On NTFS an exclusive byte-range lock spans the final check and publication.
  Another handle's ordinary reads and writes fail while the lock is held.
  A conflicting lock refuses publication. Before linking the stage, the
  editor also holds delete access on that file through cleanup. This detects
  an existing reader that [denies delete sharing](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew)
  while the source and stage still have their original names. A refusal
  restores the private stage DACL. The source lock permits moves and size
  changes through `SetEndOfFile`, so the editor checks identity and the
  locked handle's length. An existing writable mapping can bypass the lock.
  Size changes reversed between checks can escape detection.
- The source directory and private staging and reservation names must remain
  under the user's control. The editor verifies file identities, but a
  process able to modify those private entries can race their cleanup.
- No host protects against a writer that keeps the original open and writes
  after publication; those writes reach the displaced file. No cross-process
  locking is claimed. Concurrent truncation is an I/O/conflict error, not a
  mapped-page fault.
- The temporary file and recovery record are synced. On Unix the containing
  directory is synced before and after replacement, after the record of a
  completed save is removed, after Clear recovery, and after Save Copy As or a
  recovery copy is published. The [restart qualification](#restart-qualification)
  measures this on Linux ext4. Continuous path availability requires
  exchange support.
- A replacement save reads the full logical file. For a sparse source, it checks the staging
  filesystem, leaves all-zero 64 KiB blocks unallocated, and sets the logical
  length even when the file ends in a hole. On Windows it uses
  [FSCTL_SET_SPARSE](https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ni-winioctl-fsctl_set_sparse)
  and measures the allocation of a small empty-file probe. Syncing dirty
  extents before extending the zero tail avoids dense preallocation on APFS.
  Original extent boundaries can change. If sparse staging is unavailable,
  the terminal presents the logical size and asks the user to approve a dense
  copy. A dense save can require free space comparable to the edited file size.
- A large file with a small edit is [written in place](#in-place-saves-of-large-files).
- Raw devices and preserving earlier transactions across a completed save remain
  open.

## In-place saves of large files

For [#1308](https://github.com/stokaro/hiewbie/issues/1308) F9 writes only the
changed bytes into a file of at least 32 MiB. A replacement copies, hashes and
syncs the complete file: one changed byte in a 2 GB file took 7 seconds on a fast
internal disk. HIEW 8.63 writes the bytes into the file too, at any size
([observation](../reference/hiew-8.63.md#what-f9-does-to-the-file)).

A smaller file is written in place too when a new file cannot stand for it
([#1635](https://github.com/stokaro/hiewbie/issues/1635)): it has several hard links, or on
Unix it belongs to another user, or to a group that a new file in the same directory does
not have and the user cannot set.

**When.** The edit keeps the length, changes at most 4 MiB, and fits the range
limit of a patch. The editor can open the file for writing and gets the same file
object. The file has no set-user-ID or set-group-ID bit and, on Linux, no file
capabilities, IMA or EVM attribute, because a write removes or invalidates them.
On Linux the file is on ext2 to ext4, XFS, Btrfs, F2FS, ZFS, bcachefs, tmpfs, FAT,
exFAT, NTFS3, NFS or SMB. Another file system can copy the file when it is only
opened for writing. Overlayfs does that with a file from a lower layer, as in a
container image: the copy has a new creation and change time, so the editor took
it for the file of another program and could not save the edits any more
([#1335](https://github.com/stokaro/hiewbie/issues/1335)). A Windows Server 2022
container changed none of these times for a file of its image.
Every other save is a replacement, and the replacement refuses what it cannot
preserve: a file with capabilities, an IMA or EVM attribute, or macOS compression.
macOS stores a compressed file without compression as soon as a program opens it
for writing, so the editor checks for it before that
([#1338](https://github.com/stokaro/hiewbie/issues/1338)).

Linux, FreeBSD and Windows do not open a running program for writing. On Linux and
FreeBSD it gets a new file. Windows lets such a program be renamed but not deleted,
so a replacement would end with the new file in place, the old one in the reservation
and an error. The editor asks for write access before any save there and refuses it
with `the file is in use` ([#1594](https://github.com/stokaro/hiewbie/issues/1594)).
macOS opens a running program for writing. A shared library in use is written in
place, and its processes see the new bytes.

**Metadata.** The two ways keep the same metadata.
[`a_small_and_a_large_file_keep_the_same_metadata`](../../crates/hiewbie/src/file/recovery/in_place/tests.rs)
saves one change on each side of the limit and compares it:

| Metadata | A new file, below 32 MiB | Written in place |
| --- | --- | --- |
| Mode, owner and group | Copied and verified. Another owner: written in place | Stay |
| Set-user-ID, set-group-ID | Copied | Never written in place, because a write clears them |
| ACL, extended attributes, alternate streams, integrity label | Copied and verified, or the save is refused | Stay |
| Linux file capabilities, IMA and EVM, macOS compression | Refused | Refused |
| Hidden, system and other Windows attributes | Copied and verified | Stay. Windows sets the archive attribute after a write |
| `nodump`, `hidden` and `opaque` on macOS; also `system` and `offline` on FreeBSD; `nodump`, `noatime` and `sync` on Linux | Copied and verified | Stay |
| Creation time on macOS and Windows | Copied when the file system allows it | Stays |
| Creation time on Linux and FreeBSD | New. The systems have no call to set it | Stays |
| Modification time | The time of the save. `restore_mtime` and the exit put the first one back | The same |
| Access time | New | Stays until the next read |
| Hard links | Written in place. An edit that needs a new file is refused | Stay |
| Symbolic link | Refused | Refused |
| Inode or file ID | New | Stays |

**Sequence.** The worker reads the original bytes of each changed range and the
intended ones. It writes both to a private record beside the file, syncs the
record, publishes it under the name of a recovery journal and syncs the directory
on Unix. Then it checks the source revision and the original bytes again, claims
publication, writes the ranges, syncs the file and reads the ranges back. The
record is removed last. Cancellation is possible until the claim.

**Interruption.** The path always names the same file, but between the first
write and the sync the file can have a mix of old and new bytes. The record is
durable before that, and recovery compares each range with both images. If all
ranges have the old bytes, nothing was written. If all have the new ones, the save
is complete. Otherwise the state is partly written: `--restore-original` puts the
old bytes back, and `--recover-copy` writes the complete new version elsewhere.
Clear refuses in this state. A range that matches neither image belongs to
another writer, and recovery changes nothing.

**Consequences.** The file keeps its identity, links to its data, ACLs, audit
entries, named streams and extended attributes without a copy of them. A write
into a hole of a sparse file allocates the block around it; APFS allocated up to
8 MiB. Files below 32 MiB are still replaced, since their copy is cheap and a
reader of the path never sees a partly written file.

The [in-place tests](../../crates/hiewbie/src/file/recovery/in_place/tests.rs) stop
the save at the write, at the sync, at the reopening and at the removal of the
record, and restore, copy and clear what it leaves. They check these cases of a
replacement: another length, a small file, one byte or one range more than the
limits, a set-user-ID and a set-group-ID file, and a running program on Linux and
FreeBSD. They also check the refusal of a compressed file on macOS and of a running
program on Windows. The Linux workflow mounts an overlay and saves a file of its lower
layer twice, and tries a file with capabilities. No test has a file with an IMA or EVM
attribute; the same check looks for them.

## Recovery copy

Alt+S creates a new file containing the current logical document, including
pending size-changing edits. It leaves the original session and its undo/redo
history open. Reopen the new file explicitly to adopt it as a baseline.

The native adapter duplicates the read-only handle for the original file object
and verifies it against the open document's full fingerprint before staging,
around each source read, and again before publication. Ordinary document reads
and F9 still check the current source path. For example, moving a directory and
placing a different file at the old path can leave the original file object
verifiable even when F9 refuses. In-place content changes and metadata changes
that alter the original fingerprint cause recovery to fail. The Windows reader
also checks the original handle's change time when available, including after a
writer restores the opening modification time. Metadata checks have the same
external-writer limits described for ordinary saves.

The destination must be a new path. A private sibling file uses the same
64 KiB staging and sparse policy as F9. Cancellation is available until the
worker claims publication. The final operation syncs the staged bytes and publishes without replacing an existing entry,
including one created after the prompt. The adapter verifies the published
entry before showing success. A failure after publication reports uncertainty
about the new path. Neither form of failure changes the current transaction.
After an interrupted F9 save, use the recovery record described below.

[Persistence tests](../../crates/hiewbie/tests/persistence.rs) cover read-only
input, a Unix directory-path conflict, output collisions, cancellation, and
a changed original. The [PTY scenario](../../scripts/pty_smoke.py) checks
conflict, canceled prompt, exact copy, and reopen from the native terminal.

### Hidden metadata and separate output

For EDIT-018, the owner accepted two independent safeguards on December
16, 2026. [H05-01](../ux-deviations.md#h05-01) covers the reservation and
no-overwrite publication described above. [H05-02](../ux-deviations.md#h05-02)
covers the decision in [#677](https://github.com/stokaro/hiewbie/issues/677).

On a dirty regular file the terminal checks the source metadata snapshot
before creating a stage or checkpoint. If FreeBSD system attributes or
Windows audit policy cannot be inspected, it names the possible loss.
Esc keeps the transaction open. Alt+S creates a new file with the logical
edits and its own metadata. The source stays in place and the transaction
remains open. A fresh Y authorizes replacement for this risk and revision.
The retry repeats preflight. It cannot override a visible unsupported
attribute, a source conflict or a later change in metadata visibility.
A clean save and a fully inspected save need no such prompt.

File-set review considers only included, eligible files. Y confirms the
disclosed risk for these targets with the usual per-file backups. A new
risk on a previously inspectable target stops that replacement. Backups
preserve logical bytes and cannot recover invisible metadata. To keep the
original, cancel and use Save Copy As on the individual edit.

Interactive callers use [`SaveJob::begin_with_metadata_check`](../../crates/hiewbie/src/file/save.rs).
The low-level `SaveJob::begin` and synchronous `save_document` entry points
retain their programmatic contract and accept loss of unobservable metadata.

The [guest setup](../../build/freebsd/guest.sh) compares a plain control
and a UFS file with a visible user attribute and a hidden system attribute.
A privileged observer checks both namespaces around the ordinary-user
save. A second hidden file exercises separate output, including unchanged
source identity and modification time, pending edits and undo.
The [persistence tests](../../crates/hiewbie/tests/persistence.rs) also
exercise refusal when the system attribute is visible.

The [Windows security tests](../../crates/hiewbie-windows-metadata/src/security/tests.rs)
compare a directory control, inherited entries, explicit entries and a
protected audit list. They perform the metadata operations with a restricted
token and read back the audit policy after leaving that context. Their direct
file copy is a control. The separate Windows persistence test exercises
Save Copy As and replacement through the file backend with visible audit
entries, checking both protection settings.

Edit Help and the capability report explain the risk. The
[terminal tests](../../crates/hiewbie/src/terminal/tests.rs) inject both
outcomes and exercise cancellation, separate output, repeated keys and a
stale revision. The [FreeBSD PTY](../../build/freebsd/run_guest.py) drives
all three choices under an ordinary account.

## Interrupted replacement

F9 seals an early checkpoint before reading the first complete staging
chunk. A binary marker and bounded JSON header identify the source revision
and partial stage. Ordered source and target ranges describe insertions,
deletions, and overwrites. The payload contains the target bytes for those
ranges. A SHA-256 trailer covers the header and payload. The parser checks
the 8 MiB header bound, at most 65,536 ranges, range arithmetic, matching
unchanged gaps, and the exact record length before reading payloads.
If the patch plan exceeds its supported bounds, the checkpoint streams the
entire logical output as one range. That fallback can use up to another
target file's worth of staging space. All payload I/O uses bounded buffers.

Inspect and copy validate the checkpoint digest. When untouched bytes are
needed, recovery also verifies the original revision and rechecks that it
is unchanged immediately before publishing a copy. A moved, changed, or
unavailable source may therefore prevent complete recovery until the full
stage was published. The checkpoint remains inspectable and can be cleared
explicitly. A checkpoint covering the entire output can be copied without a
source. Clearing checks the partial stage identity before removing it.

After complete byte staging and the data flush, F9 publishes an exclusive,
locked sibling record before applying the destination's metadata. The record
carries the original object and metadata revision, and the staged identity,
length, and SHA-256. The version 1 and 2 wire phase `ready_to_replace` records
the verified logical bytes. Recovery checks the pathname and object identity
to establish whether replacement happened. It includes up to 256
ordered source and target ranges. Larger lists retain the full replacement
extent. The reader limits the record to 64 KiB and validates version, phase,
identity, generated filename, and range coordinates before examining the bytes.

On reopen, the terminal reports the record. The first command that changes
bytes asks what to do with the edit in it, and shows its changes. To go on,
the editor reads the recorded ranges, checks the complete staged file or the
checkpoint against its digest, and stages the same changes in memory. A
refused save can take its exchange back, which moves only the change time of
the original. Then every byte outside the ranges is compared as well. The
pre-save journal takes the changes over before the record is removed. A save
in place that stopped halfway first gets its original bytes back. A record
that cannot be read is renamed, never deleted.

`hiewbie --recovery FILE` checks the persisted state.
A verified original revision and stage mean replacement did not reach the
source path. A source entry with the staged identity and digest verifies that
the replacement completed. A changed or missing source with intact staged
bytes leaves the source status uncertain and the staged output available. The
version 2 record includes Windows change time when the filesystem supplies
it. A write that restores the previous mtime still invalidates the recorded
revision if change time differs. On Windows, version 1 records and filesystems
without change time can verify the staged bytes and retain uncertain source
status.

An identity is a volume number and a file index: `st_dev` and `st_ino` on
Unix, and on Windows the volume serial number and the 64-bit file index of
`GetFileInformationByHandle`. A Unix device number need not survive a
restart. FreeBSD numbers a UFS disk in the order devfs finds it (#908),
Linux assigns device-mapper minors and Btrfs subvolume numbers when they are
activated, and macOS numbers APFS volumes as their disks attach. `statfs`
does not help everywhere: Linux XFS and macOS derive `f_fsid` from the device
number. The record is therefore read relative to its own volume. The stage
is always created beside the record, so its recorded volume is the record's.
When the open record now reports another volume number, every identity
recorded on the old number is compared as the same index on the record's
current volume. Identities on any other volume keep their number, so a file
on another volume or Btrfs subvolume never matches a recorded one. A source
that was recorded on another volume than its record cannot be followed this
way and leaves the source status uncertain. When the stage does not match
after such a move, the refusal names both volume numbers. The record format
is unchanged, so version 1 and 2 records are read the same way. ZFS kept
its dataset's number across the FreeBSD restart runs, and NTFS stores its
serial number in the volume; the same rule covers either if it changes.
ReFS has 128-bit file IDs, and Windows does not guarantee that their 64-bit
index is unique there. That limit predates this rule. Annotation sidecars
record the same identity; [ADR 0016](0016-annotation-sidecar-identity.md)
compares it on the sidecar's current volume.

`hiewbie --recover-copy OUTPUT FILE` checks the digest while streaming to a
private temporary file and publishes only to a new path. Open that copy
explicitly to adopt its bytes. `hiewbie --clear-recovery FILE` explicitly
discards a verified record and any still-staged file. Only
`hiewbie --restore-original FILE`, or a confirmed prompt or Recovery window,
writes to the source path, and only to an empty one: it links the reserved
original back.
A corrupt record or payload is refused. The lock prevents
a second hiewbie process from copying or clearing while a save is committing.

Cancellation during staging drops the temporary files and retains the
in-memory transaction. Publishing the early checkpoint makes the save
recoverable through the CLI. The independent [pre-save journal](0017-pending-edit-spill.md#pre-save-journal)
can restore a draft in the native editor before that point.

| Save boundary | Durable state | Available recovery |
| --- | --- | --- |
| Before F9, and while F9 records and syncs the early checkpoint | Last published draft, if any | Escape cancels F9 and keeps the transaction. Alt+S can then write a copy. A process stop loses changes beyond the draft. Reopen the unchanged file to review the draft. Scratch files beginning with `.hiewbie-save-` or `.hiewbie-checkpoint-` are invisible to `--recovery` and leave a later save unaffected. |
| After the checkpoint is published, during complete staging | Checkpoint record and partial stage | `--recovery`, `--recover-copy` and `--clear-recovery`. A copy that needs unchanged source ranges requires the verified original revision; a moved, replaced or rewritten source refuses it. |
| After complete staging is recorded | Record with the staged identity, length and digest | The same commands. The copy no longer reads the original, which may be missing or replaced by a directory. |

Process-crash regressions terminate the actual save job before the
checkpoint sync, before its publication, after its publication, after a
partial stage write, before metadata application, before its flush, before
replacement, and before reopening the committed file. The copied bytes
are verified against independent expected bytes. These tests stop processes
and do not simulate power loss. The [Unix PTY scenario](../../scripts/pty_smoke.py)
drives a real F9 insertion, stops the editor while the checkpoint and partial
stage exist, and verifies startup diagnostics. It uses the shipped CLI to
reject a corrupt checkpoint, publish an exact copy, and clear the record.
Reopening the copy establishes the recovered bytes as its saved baseline.

### Restart qualification

The [save boundary matrix](../evidence/save-recovery-boundaries.md) links
the backend tests, including a second process interruption after recovery
copy and before Clear, to the separate VM results below.

[`build/linux/restart.sh`](../../build/linux/restart.sh) cuts power to a
disposable Linux VM at each save boundary. A
[workflow](../../.github/workflows/restart-durability.yml) runs it for changes
to the file layer, once for each of ext4, XFS and Btrfs. Each case formats a
new disk and boots the guest three times. The first boot pauses a save at the
boundary, and QEMU is killed. The second boot verifies the source and the
record, moves a reserved original back to an empty path, writes a recovery
copy to another directory, clears the record, and loses power again. The
third boot checks that the restore, the copy and the clear survived.

The exchange publication runs all nine boundaries. Every filesystem measured
here supports `RENAME_EXCHANGE`, so the fallback publication runs four
boundaries again with the exchange reported as unsupported. That save
reserves the original, syncs both directories, and links the stage into the
vacant path. The guest reports when a save enters the reservation. An
exchange case that reaches a boundary after publication without that report
has exchanged the entries, because publication tries the exchange first.

The measured guest is an Ubuntu 5.15.0-203 kernel under QEMU 6.2 TCG, with a
raw virtio-blk image (`cache=writeback`). Each filesystem uses its mkfs
defaults and keeps unsynced metadata in memory for up to 60 seconds:

| Filesystem | Image and mkfs | Mount | What an fsync makes durable |
| --- | --- | --- | --- |
| ext4 | 64 MiB, mke2fs 1.46.5 | `data=ordered,commit=60` | It commits the running journal transaction, which holds every earlier change |
| XFS | 64 MiB, mkfs.xfs 5.13.0 | Defaults. The sysctl `fs.xfs.xfssyncd_centisecs=6000` moves the periodic log force from 30 to 60 seconds | It forces the log up to the inode's last change. Recovery replays checkpoints in order, so every earlier change is included |
| Btrfs | 128 MiB, mkfs.btrfs 5.16.2: DUP metadata, no-holes, free-space tree | `commit=60` | It normally writes only that file's or directory's changes to the tree log, which the next mount replays. Other changes wait for the transaction commit |

The host fails a case if a cut comes 60 seconds or more after the mount; the
longest measured interval was 0.9 seconds. Nothing else commits during a case,
so every unsynced change is lost. The fault model loses the guest page cache
and unsubmitted I/O. Writes that QEMU already passed to the host persist,
because the host itself does not crash.

| Boundary at the power cut | Source after restart | Record after restart | Scratch files left |
| --- | --- | --- | --- |
| Before the early checkpoint sync | Original | None | None |
| Before the checkpoint is published | Original | None | One checkpoint scratch file, which no record names. On ext4 and XFS also the partial stage; Btrfs lost its unsynced entry |
| After the checkpoint is published | Original | `CheckpointReady` | None after Clear recovery |
| During complete staging | Original | `CheckpointReady` | None after Clear recovery |
| Before replacement | Original | `Prepared` | None after Clear recovery |
| After replacement, before its sync | Original: the exchange was lost | `Prepared` | None after Clear recovery |
| Before reopening the replacement | Replacement | `Committed` | None |
| After a completed save | Replacement | None | None |
| After a completed Save Copy As | Original, and the exact copy | None | None |
| Fallback, before the link | None at the path: the original is in the reservation | `SourceChanged` | None after the original is moved back and the record is cleared |
| Fallback, after the link, before its sync | Replacement | `Committed` | None after Clear recovery |
| Fallback, before reopening | Replacement | `Committed` | None |
| Fallback, after a completed save | Replacement | None | None |

All three Linux filesystems gave these results at revision 2ab14ccc of
#903. At 8b502cb1, before recovery moved a reserved original back and Clear
removed the fallback's leftovers, the last column of the two fallback rows
held the reservation and, after the link, the stage name. Each recovery copy
holds the exact staged bytes and survives the second power cut, as does each
cleared record.
An exchange that is not yet synced may be lost or kept; after replacement and
before its sync, the verifier accepts `Prepared` with the original and
`Committed` with the replacement. The fallback syncs the directory after the
link, so at its matching boundary only the replacement is accepted. Before
the link, the second boot moves the original back from the reservation, and
the third boot requires the original bytes at the path. After a cleared
record the check phase accepts no reservation, and no stage name unless the
record is absent and the stage is an orphan from before checkpoint
publication.

Without the directory syncs added with this qualification, a completed save
restored its `Committed` record after the power cut, a cleared `Prepared`
record returned, and a completed Save Copy As lost its copy. The recovery copy
also gains a directory sync. On ext4 the later Clear recovery happened to
commit its entry, because any fsync commits the whole journal transaction.
XFS forces its log in order and has the same effect. Btrfs does not commit
unrelated changes with each fsync: it lost the unsynced partial stage that the
checkpoint file's fsync made durable on ext4 and XFS. A missing directory sync
is therefore more likely to show on Btrfs.

[`build/freebsd/restart.sh`](../../build/freebsd/restart.sh) runs the same
three boots in the official FreeBSD 14.5-RELEASE amd64 BASIC-CI image. A
[workflow](../../.github/workflows/freebsd-restart-durability.yml) runs it for
changes to the file layer, once for UFS, once for ZFS, and once for UFS
mounted under another device number after the first cut. The root disk is a
QEMU snapshot. Each case gives the guest a new blank virtio disk, which the
first boot formats. Every boot logs in on the serial console and runs its
phase from a read-only ISO. [`build/power_cut.py`](../../build/power_cut.py)
holds the boundary list and the power-cut loop of both drivers, and the
guest's test alone decides what recovery may leave behind.

FreeBSD has no atomic exchange, so every save takes the fallback without a
test fault, and each boundary runs once: the five before publication, the
four fallback boundaries and Save Copy As. Every case that reached
publication reported the reservation.

| Filesystem | Disk and format | Flush settings | What an fsync makes durable |
| --- | --- | --- | --- |
| UFS | 128 MiB, `newfs -U -j`: UFS2 with soft updates and their journal, the installer's default | Defaults. The syncer writes a changed file, directory or metadata block 30, 29 or 28 seconds after the change. Each boot after a cut runs `fsck_ffs -p`, which replays the journal | That file or directory, after the metadata it depends on. The journal lets fsck fix link counts and free space; it does not restore directory changes |
| ZFS | 256 MiB pool, `zpool create` defaults, OpenZFS 2.2.9 | `vfs.zfs.txg.timeout=60` instead of 5 seconds. Each boot after a cut imports the pool, which replays its intent log | It commits the intent log, which holds every namespace change and the writes to that file |

The host fails a UFS case if a cut comes 27 seconds or more after the mount,
and a ZFS case at 60 seconds; the syncer advances once a second, so 27
seconds is below its shortest delay. The longest interval in the workflow
runs was 0.2 seconds. Every boot has the same SMBIOS UUID and therefore the
same host ID, so the pool imports without `-f`. The guest runs under QEMU
8.2.2 with KVM when the host offers it, and TCG otherwise; the fault model is
the same.

Both filesystems gave the results of the table above at all ten boundaries:
the rows before replacement, the four fallback rows and Save Copy As. The
runs at d6e00e66 and 1e96dee9 predate the restore and the fuller Clear, so,
as at 8b502cb1, the reservation and the stage name remained in the last
column of the two fallback rows. At 2ab14ccc of #903 both filesystems
matched the whole table. Before
the checkpoint is published, UFS and ZFS kept the partial stage and the
checkpoint scratch file, as ext4 and XFS do. After each cut, `fsck_ffs -p`
replayed the UFS journal and freed up to four orphan inodes, and the pool
imported without errors. Each recovery copy and cleared record survived the
second cut.

A recovery record names its files by device and inode number. On UFS the
device number is the devfs number of the disk, which FreeBSD assigns in the
order devices appear at boot. In local runs before #908 a boot renumbered
the test disk. Recovery then reported SourceChanged for an unchanged
original, or failed when the stage name was already gone; Clear failed the
same way, and F9 refused to save while the record existed
([evidence](../evidence/save-recovery-boundaries.md#restart-evidence)).
Recovery now compares a record's identities on the record's current volume
(see [interrupted replacement](#interrupted-replacement)). The drivers print
the device number on every boot and keep it in `restart.json`. A case whose
number changed is marked `renumbered` and runs to its result; the number did
not change in the workflow runs above. ZFS derives the number from the
dataset.

To make the renumbering repeatable, `--renumber` makes the FreeBSD driver
mount the UFS disk through its `ufsid` label on every boot after the first
cut. The label is another devfs node for the same disk, so the guest finds
the same inode numbers under another device number. The workflow runs this
as a third job, and the driver fails a case whose number did not change. In
the [6d10e9d0 run](https://github.com/stokaro/hiewbie/actions/runs/50292115867) every case found device 66 at the cut and 67
afterward, and all ten boundaries gave the results of the table. A local run
of the code before #908 with the same option failed at the first two cases
tried: the checkpoint reported a changed source, and recovery after the
reopen boundary could not find the stage.

Not measured: loss of a volatile device write cache (a host crash or real
power loss), other Linux filesystems and mount options, UFS without soft
updates or their journal, ZFS with its default 5 second interval, ARM64
FreeBSD guests, a filesystem that refuses the exchange by itself, and power
cuts on APFS and NTFS, for which no guest operating system was available.

#### Accepted limit

On 2026-12-19 the owner accepted the cases above as a documented limit of
EDIT-017 and TEST-013 instead of a condition for them
([#901](https://github.com/stokaro/hiewbie/issues/901)). The restart table
covers ext4, XFS, Btrfs, UFS and ZFS guests that lose power under QEMU, and
the process interruptions and injected faults cover every host. No claim is
made for the unmeasured cases: a save interrupted by power loss there may
leave the states that the table does not list. Exports, Strings Store, and
annotation files are published without a directory sync.

[Fault tests](../../crates/hiewbie/src/file/save_faults.rs) exercise the native
save path with real staged files and injected I/O failures:

| Failure boundary | Source and recovery outcome |
| --- | --- |
| Sibling creation, checkpoint sync, checkpoint publication, partial write, final length, file sync, record sync | Original bytes and mtime remain intact. Pending edits and undo survive in the session. A retry starts from the verified source. |
| Directory sync after publication, metadata apply or sync, replacement refusal | Original bytes remain intact in the injected cases. Exact staged bytes can be verified, copied, and cleared before retry. |
| Replacement sync, reopen, verified-record cleanup | Disk contains the replacement. Reconciliation verifies the committed bytes and a stale transaction cannot save again. |

A retry of a partially written chunk seeks to its logical staging offset
before writing. Progress and the digest update after a complete write.


## Block transfers

Both endpoints of a fixed block are included. The document validates the
original coordinates and source readability before publishing a new layout.
Transfer staging reads at most 64 KiB per buffer and shares source and literal
pieces. It stores only structural metadata and affected sparse overwrites in
history. Existing piece, overlay, and undo limits apply. Move commits its two
splices as one generation, and undo reverses them in the opposite order.

An overwrite must fit in the starting destination range. Move with overwrite
places the snapshot there and removes source bytes outside that range. Move
with insert removes the source and inserts its snapshot at the corresponding
offset in the shortened document. A destination within or directly after the
source is a no-op for insertion moves. An equal overwrite copy leaves history
and generation alone. Invalid ranges, read failures, and exhausted budgets
leave the original state intact.

Moved bytes keep the provenance of their previous position, including any
pending overwrites. Copied bytes are new logical bytes. They share backing
pieces for reads and have no F3 source origin until save. The terminal validates
at most 64 KiB of source bytes per step, plus the corresponding destination
bytes for an overwrite copy. It displays checked bytes and polls for Esc
between steps. A canceled or stale transfer leaves the layout and history
intact. A completed transfer publishes one undoable edit.

The native PTY test marks a 4 GiB sparse block, starts copying to a destination
above 4 GiB, waits for checked-byte progress, and cancels with Esc. The
local-filesystem budget is one second including terminal settling. The test
verifies the original file identity, length, modification time, and the
source and destination sentinels after cancellation.

## Block export

The terminal can export a fixed block while the source remains open, including
a read-only source. A named output must be a distinct regular file. Existing
outputs require confirmation and must pass destination identity, permission,
ownership, and link checks. Append uses the verified output length. Absolute
offsets preserve outside bytes and can create a sparse, zero-filled gap.

Scoped workers stage at most one 64 KiB copy buffer of logical or existing
output bytes per iteration. The terminal can redraw and acknowledge cancellation
while a chunk's file I/O is pending. Source and existing-destination identities are
checked before commit. A newly created destination uses a no-clobber commit.
Existing destinations follow the same replacement, temporary-path checks,
metadata limits, and final-check race policy as save. Esc drops the temporary
file and leaves the previous destination in place until the worker claims
publication. Finalization revalidates the exact document revision, syncs the
stage, and publishes the complete output on the scoped worker. The terminal
reports publication until the worker returns the final result. Patch export
uses the same handoff and cancellation boundary.
Source bytes, edit overlay, and undo state are unaffected by either export.

## Block import

Native GetBlk copies one range of an independently opened regular source file.
It rejects aliases of the open document and checks both paths and file
identities before making staged bytes visible. Review captures the
destination revision, position, and placement. The source identity and
metadata are rechecked throughout reads and before publication. The original
files remain unchanged through review, copy, and cancellation.

The copy takes at most 64 KiB per event-loop step. The editor polls for keys
between steps. A read, write, or metadata call can delay response until that
one I/O call returns. After the final copied chunk an additional step rechecks
the files and publishes a single undoable splice. Esc before that step drops
the staged bytes. F9 has its separate persistence commit point.

Each snapshot owns an unnamed or automatically deleted temporary file.
The native session budgets 256 MiB for active imports and snapshots retained
by the current layout or undo/redo. Copying a snapshot-backed piece shares
its backing file. Dropping its last reference releases the budget. The
temporary file follows normal handle cleanup on process exit. A completed
import belongs to the [pre-save journal](0017-pending-edit-spill.md#pre-save-journal)
when enabled. An import still being staged has no document revision to recover.

Overwrite preserves the original destination byte identities for F3 restore.
Insertion gives the new bytes no source origin. Move preserves the origin
of the moved bytes. Copy creates fresh logical bytes. Save establishes a
new baseline and releases the old edit snapshots.

## Browser block storage

The browser stages a reviewed import range in a worker-owned origin-private
file, reading and writing at most 64 KiB per chunk. A browser file picker
supplies no native device, inode, or path identity. The browser uses its
selected File snapshot while copying and publishes only after the staging file
has the verified length. The original source and destination Files are never
opened for writes.

Review rejects unsupported lengths and insertions beyond JavaScript's exact
integer limit. A worker retains up to 256 MiB and 64 staged snapshots across
current pieces and undo/redo history. It checks the origin's available quota
before copying and treats short or quota-failed writes as a failed operation.
The preflight estimate is advisory and the actual writes are checked. OPFS and
Web Locks require a secure context. The packaged archive supports localhost
HTTP and HTTPS static hosting.

Each snapshot holds an origin-scoped lock. Dropping its last Rust reference
closes and deletes its backing file. Closing a file session drains the owned
snapshots. A later bounded sweep reclaims abandoned files after a worker or tab
stops holding its locks. A canceled or stale import releases its staging file
and leaves the live edit unchanged.

Block fill retains a repeating pattern piece after the shared bounded scan.
Raw block export in view mode uses a checked slice of the selected source File.
The download leaves the input in place. Browser block export uses raw bytes.
Native formatted block printing, destination append/overwrite, and user XLT
tables retain their terminal adapters.

## Modification time on close

The source returned by each native replacement keeps the opening modification
time for its file visit. A clean F9 refresh carries it forward. View F10 keeps
the current time. With the default `RestoreMtime = On`, View Esc restores the
opening mtime through the saved handle after checking the named entry,
revision, link policy, and permissions. The hiewbie INI option
`RestoreMtime = Off` keeps the written mtime on Escape as well.
Windows additionally checks the saved change time and requests an
attribute-write handle to the same object. Clean visits perform no timestamp
write. The editor leaves access time to the filesystem. File navigation ends
the current visit with the saved time in place.

The check and handle-bound timestamp update are separate operations. A writer
that modifies the same object during that interval can race the update. If
the named entry changes after the check, the write remains bound to the open
object. Restoration failure keeps the terminal open and reports the error.

## Evidence

[Core tests](../../crates/hiewbie-core/src/tests.rs) cover exact overlays,
overlapping undo/redo, bounds, limits, short reads, failure atomicity, search,
and fake sources above 4 GiB. [Native persistence tests](../../crates/hiewbie/tests/persistence.rs)
cover exact saved bytes, untouched ranges across block boundaries, discard and
clean-save timestamps, external changes, replacement, truncation, missing files,
readonly/link policies, Unix executable mode, and actual sparse-file reads and
pending edits beyond 4 GiB. The focused sparse-save regression inserts and
deletes 16 MiB ranges beyond 4 GiB and overwrites a shifted source range. It
checks undo, redo, and discard, then saves the reapplied transaction. The test
verifies the saved bytes and bounds physical allocation. Run it on a sparse filesystem with
`cargo test --locked -p hiewbie --test persistence sparse_save_streams -- --ignored`.
The Windows persistence tests create generated sparse sources with the native
file control. They check the saved markers, logical length, trailing zero range,
and allocated bytes returned by the opened file. The Windows x64 CI target
also runs the same save beyond 4 GiB. The fallback test injects a backend
without sparse support, verifies the displayed cost before staging, and checks
a separately approved dense save after truncation.
The [native PTY suite](../../scripts/pty_smoke.py) sends Esc during staging of
an actual sparse file beyond 4 GiB after data reaches the temporary file.
Its native CI budget is one second from sending Esc through receiving the
canceled frame and settling the PTY. The test proves that the source stays
unchanged, that staging is removed, and that the retained edit can be saved
on retry. The budget applies to this local-filesystem fixture. Stalled
filesystem calls can delay polling between chunks.
[Adapter tests](../../crates/hiewbie/src/file.rs) check temporary-path substitution.
The native persistence fixtures cover binary and empty xattrs, an xattr-only
concurrent change, and a Linux named-user ACL. Generated macOS fixtures check
ordered allow/deny entries, ACL inheritance before staging writes, and recovery
after an ACL-only conflict. [Structural tests](../../crates/hiewbie-core/src/document/structural_tests.rs)
compare an independent byte and provenance oracle and check retained history for
a 16 MiB edit above 4 GiB. The isolated Apple Silicon test recorded 4.31 MiB
peak RSS with macOS `/usr/bin/time -l`. The test also asserts under 4 KiB of
retained history after insertion and deletion and empty history after discard. [Structural replay](../evidence/structural-edits.cast)
records insertion, truncation, block deletion/discard, and EOF append through
the native save path.

Exact dependency versions, sources, and licenses are in
[dependencies.md](../dependencies.md). Fixtures are generated by these tests;
no proprietary executable is included.
