# ADR 0016: Annotation sidecar identity across device renumbering

- Status: Accepted with [#922](https://github.com/stokaro/hiewbie/issues/922)
  for sidecars beside the file. hiewbie has no per-user store; the rule for
  one applies when it is added.
- Related requirements: META-002, and EDIT-017 for the same identity in
  recovery records.
- Base contracts: the [sidecar contract](../annotations.md#sidecar-contract)
  and the identity rule for recovery records in
  [ADR 0001](0001-document-storage.md#interrupted-replacement)
  ([#908](https://github.com/stokaro/hiewbie/issues/908),
  [#912](https://github.com/stokaro/hiewbie/pull/912)).

## Context

A native sidecar binds names, comments, color marks and opted-in bookmark
slots to one revision of a file: its identity, its length and its SHA-256.
Versions 1, 2 and 4 store the identity; version 3, the browser export, does
not. The sidecar is `NAME.hiewbie-meta.json` in the directory of the path the
user opened. When the revision does not match, the entries are stale and saved
bookmarks are withheld. F4 in Names starts reconciliation, and each entry stays
stale until the user reattaches it with R or removes it.

The identity is the one that recovery records use: `st_dev` and `st_ino` on
Unix, and on Windows the volume serial number and the 64-bit file index of
`GetFileInformationByHandle`. The file index survives a restart on every
filesystem below. The volume number does not always:

| Platform and filesystem | Volume number | After a restart | Stable volume ID |
| --- | --- | --- | --- |
| FreeBSD UFS | devfs number of the disk | Follows the order devfs finds disks; #908 saw 65 become 54 | `f_fsid`, from the superblock |
| FreeBSD ZFS | Derived from the dataset | Kept in the FreeBSD restart runs | `f_fsid`, the same value |
| Linux ext4 | Block device number | Device-mapper minors follow activation order, disk minors follow probe order | `f_fsid`, derived from the filesystem UUID by `ext4_statfs` |
| Linux XFS | Block device number | As ext4 | None cheap: `xfs_fs_statfs` derives `f_fsid` from the device number |
| Linux Btrfs | Anonymous number for each subvolume | Assigned when the kernel first reads the subvolume after a mount | `f_fsid`, the filesystem UUID mixed with the subvolume ID by `btrfs_statfs` |
| macOS APFS | Number of the disk node | Follows the order disks attach | The volume UUID from `getattrlist`; `f_fsid.val[0]` is the device number |
| Windows NTFS | Volume serial number | Stored in the volume | The serial number |
| Windows ReFS | Volume serial number | Stored in the volume | The serial number; the 64-bit index is not guaranteed unique, `FileIdInfo` has 128 bits |

Before this decision a sidecar compared the identity exactly. After a restart
that renumbered the disk, every entry of an unchanged file was stale and had to
be reconciled one by one.

## Decision for a sidecar beside its file

When the path names the file directly, the file is in the sidecar's directory
and therefore on the sidecar's volume. The loader reads the volume number of
the open sidecar and compares the recorded identity with the file:

1. The same volume number and index match, as before.
2. A file on the sidecar's current volume with the recorded index matches.
   The recorded number is taken as that volume's earlier number.
3. Anything else does not match. A file on another volume than its sidecar
   must have exactly the recorded volume number and index.

The length and SHA-256 must match in every case. A version 3 sidecar has no
identity and matches by content, as before. The next save records the number
that the volume has now.

So a file on another volume or Btrfs subvolume than its sidecar never matches
by index alone. A copy or a replacement at the same path has another index on
the same volume and stays stale. The rule is the same on every platform and
filesystem: where the number is stable, case 2 does not arise. A file opened
through a symbolic link to another volume is compared exactly, so a
renumbering of that volume still makes its entries stale.

A recovery record knows the number its own volume had, because its stage was
made beside it, and #912 moves only that number. A sidecar does not store its
own volume number, so case 2 accepts any recorded number for a file on the
sidecar's volume. Two cases follow. Both need byte-identical content, so the
entries still describe the bytes they are shown on:

- The path named a file on another volume through a symbolic link when the
  sidecar was saved, and later names a file on the sidecar's volume with the
  same index. An existing sidecar cannot tell this from a renumbering.
- A Btrfs snapshot, ZFS clone, LVM snapshot or block copy of the volume copies
  the sidecar and keeps the file's index. It matches as the original would
  after a renumbering. No device number, index or filesystem UUID tells them
  apart, since a block copy also copies the UUID.

Exact comparison on another volume keeps an older exposure: if a restart gives
another volume the recorded number and the path links to a file there with the
same index and bytes, it matches. Only a stable volume ID removes that.

## Alternatives not taken

- **Store the sidecar's own volume number.** That makes the #912 rule exact
  for a file reached through a link. It needs a version 5 field. Written on
  every native save, it makes every new sidecar unreadable by earlier hiewbie;
  written only for linked files, it still leaves every existing sidecar as
  ambiguous as now. Both cases it closes need identical bytes.
- **Store a stable volume ID.** No cheap ID exists for Linux XFS, other Linux
  filesystems or network filesystems, macOS needs a second call on the mount
  point, and a block copy keeps the UUID. It also needs a new version. The
  per-user store below needs it; a sidecar beside the file does not.
- **Compare by path.** The sidecar is found by its path, so the path adds
  nothing here, and a rename that keeps the identity must keep the entries.

## Decision for a per-user store

hiewbie writes sidecars only beside the file. A directory that refuses
publication refuses the save. A store under the state directory, for
read-only directories or removable media, would be on another volume than
most of the files it describes, so its own volume says nothing about theirs
and case 2 cannot apply. An entry there matches only when all of these match:

- the path the store is keyed by;
- the file index;
- the length and SHA-256 that every sidecar already holds;
- the volume, by a stable ID where the platform gives one cheaply: the volume
  serial number on Windows, with the 128-bit `FileIdInfo` ID on ReFS;
  `f_fsid` on FreeBSD UFS and ZFS; `f_fsid` on Linux ext4 and Btrfs,
  recognized by `f_type`; and the volume UUID on macOS APFS. Elsewhere, such
  as Linux XFS and network filesystems, the exact device number.

Where only the device number is available, a renumbering makes the entries
stale until the user reconciles them; the store never takes one volume number
for another. The store needs its own versioned format for the stable ID.
Measure each ID across a restart before relying on it.

## Format

The sidecar format does not change. Versions 1, 2 and 4 with the file ID and
version 3 without it are read as before, and a save still writes the oldest
version that holds the data.

## Evidence

- Core `annotations::sidecar::tests::a_file_on_its_sidecars_volume_matches_by_index_and_others_match_exactly`
  covers the three cases, another index, another volume than the sidecar's,
  and version 3.
- Native `file::annotations::tests::volume::a_renumbered_volume_keeps_the_marks_of_every_native_version`
  saves real sidecars as versions 1, 2 and 4 and rewrites their recorded
  volume number. Each loads current with its entries, version 2 also with its
  bookmark slots and Text profile, and the next save records the actual
  number.
- `file::annotations::tests::volume::a_renumbered_sidecar_matches_neither_another_file_nor_another_volume`
  keeps a byte-identical copy at the same path stale, and does not match the
  file when the sidecar is on another volume.
- On Linux, `file::annotations::tests::volume::a_file_linked_from_another_volume_matches_only_exactly`
  opens a file in `/dev/shm` through a link beside the sidecar. A renumbered
  record of it, or one that names the sidecar's volume with its index, is
  stale.
- With the exact comparison restored, the first two native tests fail at the
  renumbered load.

No restart run renumbers a disk under a sidecar. The FreeBSD `--renumber`
driver from #912 checks recovery records only.
