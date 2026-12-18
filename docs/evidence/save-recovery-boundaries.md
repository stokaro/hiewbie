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
| FreeBSD, Windows and Linux or macOS without exchange | Same checkpoint rule | The original may briefly be under the private backup name. An intervening file prevents restoration over it | The exclusive hard link commits the edit. On failed verification retain the backup and diagnose the published save | Reopen the checked file. After a stop before the link, recovery offers to move the reserved original back. After the link, Clear removes the stage name and reservation |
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
The [reservation tests](../../crates/hiewbie/src/file/recovery/tests/reservation.rs)
stop a fallback save before and after its link. Before the link, Clear
refuses while the path is empty; restore links the original back, removes
the reservation and never replaces a file that took the path. After the
link, Clear removes the stage name, the reservation and the record. A changed
original, another file as `ready` or as the stage name, or an extra entry in
the reservation refuses both commands and changes nothing. The
[CLI tests](../../crates/hiewbie/tests/recovery_cli.rs) cover the same
layout through `--recovery`, `--restore-original` and `--clear-recovery`.
The [volume tests](../../crates/hiewbie/src/file/recovery/tests/volume.rs)
rewrite the volume number of a real interrupted record, as a restart that
renumbers the disk presents it. `CheckpointReady`, `Prepared`, `Committed`
and both fallback cases keep their state, copy and Clear, and the next F9
saves the file. Another file under the stage name is still refused, with
both volume numbers in the message, and a source recorded on a third volume
stays uncertain.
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

The FreeBSD workflow runs on revisions
[`d6e00e66`](https://github.com/stokaro/hiewbie/actions/runs/50264884768) and
[`1e96dee9`](https://github.com/stokaro/hiewbie/actions/runs/50274451491) cut
power to the FreeBSD 14.5 amd64 guest on UFS (soft updates with their
journal) and on ZFS. Every job passed all ten cases: the five boundaries
before publication, the four fallback boundaries and Save Copy As. FreeBSD
has no exchange, so every save that reached publication entered the
reservation without a test fault. The runners offered KVM. A case took 38 to
43 seconds; the cross build and the ten cases together took 8 to 11 minutes.
The `1e96dee9` run recorded the device number of the test filesystem on all
60 boots, and it did not change within a case. The Linux runs of the same
revisions ([`d6e00e66`](https://github.com/stokaro/hiewbie/actions/runs/50264884786),
[`1e96dee9`](https://github.com/stokaro/hiewbie/actions/runs/50274451500))
passed the 13 cases on ext4, XFS and Btrfs with the shared driver, and the
second kept each device number as well.

The UFS and ZFS results agree with the
[measured table](../adr/0001-document-storage.md#restart-qualification). The
cut before checkpoint publication kept the partial stage and the checkpoint
scratch file, as on ext4 and XFS. The fallback cuts left what they leave on
Linux: before the link, the original in the reservation with a SourceChanged
record; before the replaced file's sync, the replacement with a Committed
record, and after Clear the reservation and the stage name. Every cut came
0.2 seconds or less after mounting, well inside the 27 second UFS and 60
second ZFS windows.
`fsck_ffs -p` replayed the UFS journal after all 20 cuts.

Local runs on an x86_64 Docker host under TCG found a recovery failure that
does not depend on what the cut kept. A recovery record stores the device and
inode numbers of the original and the stage. FreeBSD gives a UFS file the
devfs number of its disk, and that number follows the order in which devices
appear at boot. Four guests started together on one host; two of them gave
the test disk 54 on the first boot and 65 after the cut. Recovery on that
boot reported the unchanged original of the CheckpointReady case as
SourceChanged. In the 34 boots of those four runs, these 2 had the other
number. An earlier full UFS run, before the guests printed the number,
failed at the cut before the reopen: the original path held the saved file,
the stage name was gone, and Copy failed with "opening the staged recovery
data". The saved file is the stage's inode, so only the device number can
have differed. Clear fails the same way, and F9 refuses to save while the
record exists, so the record has to be removed by hand. The drivers now
print the device number on every boot and keep it in `restart.json`. ZFS
reports a number derived from the dataset, which did not change in 18 local
boots.

Those failures predate [#908](https://github.com/stokaro/hiewbie/issues/908).
Recovery now compares a record's identities on the record's current volume,
and a case whose device number changed is marked `renumbered` in
`restart.json` and runs to its result instead of stopping. The FreeBSD
driver's `--renumber` option mounts the UFS disk through its `ufsid` label
on every boot after the first cut, which gives the same inodes another
device number on every run, and fails a case whose number stayed the same.

The [FreeBSD workflow run](https://github.com/stokaro/hiewbie/actions/runs/50292115867) for revision `6d10e9d0` of
[#912](https://github.com/stokaro/hiewbie/pull/912) ran this as a third job
with KVM. In all ten cases the disk was 66 at the cut and 67 on the next two
boots, and each case gave the same source, record, recovery copy and
leftovers as the UFS job without renumbering in the same run. A local run
under TCG on the same Docker host, with this option and the code of #903
before #908, failed both cases it tried. At `after-checkpoint` the verify
boot reported `CheckpointSourceChanged` for the unchanged original. At the
fallback `before-reopen` boundary, opening the record failed with "opening
the staged recovery data" and `NotFound`: the saved file at the original
path is the stage's inode, but it no longer matched the recorded device
number, and the stage name was gone. With #908 the same two local cases
passed.

The fallback results above, on Linux and on FreeBSD, describe Clear as it
was at `8b502cb1`, `d6e00e66` and `1e96dee9`. Since then, recovery moves the
reserved original back before the copy, and Clear of a `Committed` record
removes the stage name and the reservation. The check phase requires the
original bytes at the path, or the replacement, with no reservation and no
stage name left.

The workflow runs for revision `2ab14ccc` of
[#903](https://github.com/stokaro/hiewbie/pull/903) passed with these checks:
all 13 cases on ext4, XFS and Btrfs in the [Linux run](https://github.com/stokaro/hiewbie/actions/runs/50289928603), and all ten
cases on UFS and ZFS in the [FreeBSD run](https://github.com/stokaro/hiewbie/actions/runs/50289928440), with KVM. At the cut before
the link, the second boot moved the original back from the reservation,
copied the staged bytes and cleared the record; the third boot found the
original bytes at the path. In every fallback case no stage name and no
reservation remained after the second power cut. The other cases, including
the orphan files before checkpoint publication, matched the earlier results,
and each case kept its device number on all three boots. The Linux
[run](https://github.com/stokaro/hiewbie/actions/runs/50266157141) at
`e27c4dc9`, before #903 was rebased onto the FreeBSD drivers, and a local
ext4 run of that commit on a 6-CPU x86_64 Docker host gave the same Linux
results.

These VM results apply to the stated configurations. They come from a QEMU
kill, which loses the guest's memory but not writes already passed to the
host. They are separate from the process interruptions and injected faults
above. The VM leaves the host running and cannot qualify loss of a physical
device cache, which remains unmeasured. Other Linux filesystems and mount
options, other UFS and ZFS settings, ARM64 FreeBSD guests and a fallback that
the filesystem itself forces are also unmeasured.

APFS and NTFS were not measured because no guest operating system was
available. The prepared Windows Hyper-V guest stopped at the Windows Setup
license screen, and its license and accounts are for the project owner to
set up. APFS needs a macOS guest with a restore image and Setup Assistant.
Both remain open in [#901](https://github.com/stokaro/hiewbie/issues/901).
