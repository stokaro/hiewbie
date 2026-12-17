# Save boundaries and recovery replay

This is the EDIT-009, EDIT-017 and TEST-013 evidence for
[#678](https://github.com/stokaro/hiewbie/issues/678). The
[storage ADR](../adr/0001-document-storage.md#save-sequence-and-commit-point)
defines the checks, recovery commands and backend limits. All file inputs
below are generated. The local process, simulated device and packaged Chrome
checks use the source in
[`f98e78b3`](https://github.com/stokaro/hiewbie/commit/f98e78b38ec9fb1a17da90e0de5f68c9ae90a9eb)
on macOS arm64. The VM evidence has a separate revision below.

## What survives a failure

| Backend | Before checkpoint | Before publication | Published, verification pending | Reopen and cleanup |
| --- | --- | --- | --- | --- |
| Linux and macOS with exchange | Original, no recovery record | Checkpoint needs unchanged spans from the original. Prepared stage is self-contained | Check the swapped entries and source watch. Roll back a conflict if possible. Report the displaced entry if rollback fails | Verify the new file before clearing the record. A failed refresh requires reconciliation |
| FreeBSD, Windows and Linux or macOS without exchange | Same checkpoint rule | The original may briefly be under the private backup name. An intervening file prevents restoration over it | The exclusive hard link commits the edit. On failed verification retain the backup and diagnose the published save | Reopen the checked file. A process stop can leave private names for inspection even after Clear |
| Save Copy As and recovery copy | Source retained | A private file holds the copy. A used destination is refused | The new directory entry exists. Sync or refresh errors report publication | Verify a separate copy before clearing recovery. Never retry by replacing the copy |
| File-set replacement | Each file starts independently | Per-file backup and identity checks can stop the run | Each published file has its own outcome | Retry skips previous commits and reuses a checked backup |
| Browser | Selected File stays unchanged | F9 generates a checked Blob and validates the new File length | The worker adopts the new source only after validation | No disk checkpoint. The session remains modified until reload or close. Download is separate |
| Raw device | No file checkpoint. Check access and read the touched units | Keep originals and proposed bytes in memory | A write can be partial. Preserve acknowledged and uncertain ranges through flush and readback | Compare every affected unit before retry. Refuse external changes. Recovery stays in memory across a disconnect and ends with the process |

The file rows describe logical and process-level outcomes.
[File faults](../../crates/hiewbie/src/file/save_faults.rs) cover failure
before publishing the record, partial staging writes, generation changes,
late conflicts, verification after linking and an exact retry. The
[replacement tests](../../crates/hiewbie/src/file/replacement.rs) cover
independent per-file outcomes. [Metadata tests](../../crates/hiewbie/tests/persistence.rs)
cover visible metadata and a Windows sharing failure. The
[hidden metadata policy](../adr/0001-document-storage.md#hidden-metadata-and-separate-output)
requires a separate decision before the terminal stages an unverifiable replacement.

## Two interruptions

The [child-process tests](../../crates/hiewbie/src/file/recovery/tests.rs)
insert `!!` at offset 2 in `original`. Interrupting the writer after
checkpoint publication, before replacement or before reopen leaves
`CheckpointReady`, `Prepared` or `Committed` respectively. The first two
keep the source bytes. The third leaves `or!!iginal` at the source path.

For each state, a second child writes a verified recovery copy and is killed
while still holding the record lock, before Clear. Reopening sees the same
state and lengths 8 and 10. The occupied destination refuses another copy,
a fresh destination gets exactly `or!!iginal`, and Clear removes only the
record and its stage. Both copies and the expected source survive.
The same suite checks corrupt and stale records, an absent original,
a directory in its place and interruption in the fallback publication gap.
The two [PTY cases](../../scripts/pty_smoke.py), `recover_interrupted_save`
and `recovery_copy`, cover CLI diagnostics, corrupt data refusal, separate
copy and reopen.

The [device tests](../../crates/hiewbie-core/src/device/tests.rs) use a
simulated aligned source above 4 GiB. A short write acknowledges one byte
and marks the rest of that unit uncertain. A conflicting later unit permits
only reads during retry. Removal, failed flush and incorrect readback retain
the appropriate phase and ranges. This is the separate
[#85](https://github.com/stokaro/hiewbie/issues/85) device policy.

## Browser F9

The [Chromium replay](../../scripts/web_smoke.mjs) opens `ABCDEF`, saves
`ZBCDEF` in the session, then stages `ZBYDEF`. In the same edit it tries
Esc, an injected `QuotaExceededError` on File creation, an empty Blob and
a short File after a valid Blob. These are one-shot worker faults in the
disposable browser. The quota exception simulates the failure, without
exhausting host storage. [#813](https://github.com/stokaro/hiewbie/issues/813)
previously allowed that last File to replace the six-byte source.

Each refusal keeps the frame, generation, caret, selected source and open
transaction. Undo returns to the previous browser save. Redo restores the
exact pending edit. Explicit downloads before and after the successful retry
both contain `ZBYDEF`. Reload restores `ABCDEF`. The
[worker tests](../../crates/hiewbie-web/src/session.rs) also exercise
structural splices, cancellation and rejection of a stale copy plan after
an edit above 4 GiB.

## Restart evidence

The [ext4 run on merged revision 16e573c5](https://github.com/stokaro/hiewbie/actions/runs/49838227685)
passed all nine boundaries. Its `restart.json` agrees with the
[measured table](../adr/0001-document-storage.md#restart-qualification).
Before checkpoint publication one orphan stage and one checkpoint scratch
file remained. At the cut before replacement sync the VM recovered the
original and a Prepared record. Before reopen it recovered the replacement
and a Committed record. The second power cut **after** copy and Clear
preserved the verified output and cleared state. This is distinct from the
second process interruption **before** Clear above.

Revision [`8b502cb1`](https://github.com/stokaro/hiewbie/commit/8b502cb13e956519f1d61e682b61055624ac44f7)
adds XFS, Btrfs and the fallback publication. For each filesystem, a
container of the `build/linux/Dockerfile` image received a `git archive` of
that commit and ran
`bash build/linux/restart.sh /dist/restart --filesystem <fs> --publication exchange --publication fallback`
with AppArmor unconfined, as the workflow does. The three runs shared one
x86_64 Docker host with 6 CPUs. Each passed all 13 cases: nine exchange
boundaries and four fallback boundaries. A case took 21 to 49 seconds, and a
run including the build 468 to 524 seconds. These are local runs; the
workflow artifacts of that revision are not recorded here.

The results agree with the
[measured table](../adr/0001-document-storage.md#restart-qualification) on
all three filesystems. Every exchange case that reached publication
exchanged the entries, and every fallback case entered the reservation. The
cut after an unsynced exchange recovered the original and a Prepared record.
Before checkpoint publication, ext4 and XFS kept one orphan stage and one
checkpoint scratch file; Btrfs kept only the checkpoint file, because its
fsync of that file did not make the stage entry durable. At the fallback cut
before the link, the original path was empty and the original was in the
reservation. Recovery found a SourceChanged record, copied the exact staged
bytes and cleared the record and stage. After the fallback link, recovery
found the replacement and a Committed record. Clear removed the record, and
the reservation and the stage name, a second link to the saved file,
remained after the second power cut.

These VM results apply to the stated configurations. They come from a QEMU
kill, which loses the guest's memory but not writes already passed to the
host. They are separate from the process interruptions and injected faults
above. APFS, NTFS, UFS and ZFS restart results, other Linux filesystems and
mount options, and a fallback that the filesystem itself forces remain open;
see [#881](https://github.com/stokaro/hiewbie/issues/881). The VM leaves the host running and cannot qualify
loss of a physical device cache.
