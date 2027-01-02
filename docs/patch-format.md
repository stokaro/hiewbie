# Pending patch review and portable export

Issue [#48](https://github.com/stokaro/hiewbie/issues/48), requirements
`EDIT-020` and `EDIT-012`. This is an additive hiewbie workflow. It does not
claim a matching original-HIEW command or patch-file format.

## Review and export

Press **Ctrl+U** or **Alt+J** from the document to open **Pending patches**.
Each row has the original and the current file offset, the length, and the first bytes
before and after the change. `5>3` is a range of 5 bytes that now has 3. For a longer range the
lines under the list show up to 16 bytes of the selected one. Offsets and range lengths are
hexadecimal; the lower border has the file lengths in decimal.
Arrows, Page Up/Down, Home and End select ranges. Enter visits the selected
current range; Ctrl+U returns to the same review, selection, and prior viewport.
A deletion at EOF visits the last surviving byte, or offset zero for an empty
document. The panel keeps an incomplete Hex nibble across Help, cancellation,
export and navigation return. Escape closes the topmost panel.

**F2** or **E** opens the export path prompt. Enter starts the operation; an
existing regular destination requires an explicit **Y**. **N** returns to the
path. Ctrl+U clears the path within this prompt. Escape cancels either the prompt
or an in-progress export. The source path, its hard-link aliases, symlinks, and
non-regular output paths are rejected. A new destination is published without
overwriting a concurrently created path. Existing-destination replacement uses
the native adapter's checked replacement policy described in the
[storage ADR](adr/0001-document-storage.md).

Hashing, range checking, and replacement output advance in bounded steps with
visible progress. Export stages into a sibling temporary file and publishes the
destination only after all steps and source/destination checks succeed. Dropping
or canceling the operation removes its private temporary. It never saves the
open document or changes its history, selection, dirty state, bytes or modification
time. Normal filesystem access-time behavior still applies to reads. **F9 from
the editor** remains the separate source-save action.

```mermaid
flowchart TD
    A["Pending document changes"] --> B["Review original and current ranges"]
    B --> C["Export path and confirmation"]
    C --> D["Hash and stream to temporary file"]
    D --> E["Recheck source and destination"]
    E --> F["Publish patch file"]
    D --> G["Cancel and remove temporary file"]
```

## Version 1 format

An `.hbp` file is UTF-8 JSON Lines. Every record is one object terminated by LF,
including the footer. Object field order is fixed by the Rust serializer;
all hex strings use lowercase. There are no timestamps, host paths, executable
format annotations, commands to execute, or platform-native integer encodings.
Exporting the same source, piece layout and pending overwrites produces identical
bytes across hosts. Different edit histories can produce different valid splice
layouts even when their final file bytes agree.

All numbers are exact unsigned 64-bit JSON integers. Consumers must preserve
their precision, including offsets beyond JavaScript's ordinary Number range.
The independent Python verifier uses arbitrary-precision integers and rejects
values outside `u64`, booleans in integer fields, unknown fields, duplicate JSON
keys, unsupported versions and malformed/truncated streams.

| Record | Required fields beyond `type` | Meaning |
| --- | --- | --- |
| `header` | `format: "hiewbie-patch"`, `version: 1`, `source_length`, `target_length`, `source_sha256` | Exact complete source revision and resulting length |
| `range` | `source_offset`, `source_length`, `target_offset`, `target_length`, `source_sha256` | Original range to remove, target range to produce, and SHA-256 of the exact original range |
| `data` | `target_offset`, `hex` | Next contiguous replacement chunk, at most 65,536 decoded bytes |
| `end` | `ranges`, `target_sha256` | Number of range records and SHA-256 of the complete resulting file |

The header comes first. Each range is immediately followed by enough data
records to supply exactly its `target_length` bytes. Deletions have no data
records. Insertions have a zero-length source range and the SHA-256 of empty
input as their original-byte precondition. Empty data records and ranges with
both lengths zero are invalid. The footer is mandatory and must be the last
record. An unchanged document has a header and footer with zero ranges.

### Coordinate and application rules

Source offsets always refer to the **complete original saved file**; target
offsets refer to the **complete current logical file**. Neither is a coordinate
in a partially edited intermediate file. Source and target ranges are ordered
and do not overlap. Adjacent ranges and zero-length insertions at a shared
boundary are interpreted in their explicit stream order.

Let the previous range end at original offset `s` and current offset `t`, both
initially zero. The next range at original offset `a` must start at current
offset `t + (a - s)`. Copy the unchanged source gap `[s, a)`, verify and remove
the stated original range, and append the replacement data. After the last
range, copy the untouched source tail. The resulting length and final SHA-256
must agree with the header/footer before an output is published.

For example, changing byte 1 of `ABC` to `X` produces one range with source and
target offset 1, lengths 1 and 1, and one data record whose hex is `58`.
Neither `A` nor `C` is copied into the patch file. Whole-source and original-range
SHA-256 checks supply the original-byte preconditions. An unrelated source with
the same length is rejected before output publication. These hashes establish
byte identity and integrity; they do not authenticate the patch's author.

### Structural changes and disclosure

The planner chooses the largest total byte span of monotonically ordered,
unmodified source pieces as unchanged anchors. Moving a short block across a
large file therefore keeps the large unchanged part out of the patch payload.
Overwrites, inserted literals, repeated fills, copied blocks and reordered
pieces become splices between those anchors. Move/copy operations therefore
describe the final bytes without depending on edit history or in-place copy
order. Undo changes the planned result; undone commands are not exported.

The format is a reproducible final-state description, not an edit-history log
or a minimum-size binary diff. An explicitly replaced structural range can
contain equal before/after bytes. All bytes of that declared **current** range
are present in its replacement records, including moved or copied source bytes.
Unchanged gaps and deleted source bytes are never serialized; only their
positions, lengths, and hash preconditions are included. Review the displayed
ranges before sharing a patch that contains sensitive edited data.

No checksum, relocation, signature, executable section, or instruction span is
repaired implicitly. A field is exported only as part of the logical changes
the user explicitly staged. Future recovery/automation clients can consume this
same versioned representation; crash recovery is a separate feature.

## Apply a patch

**F4** in the list of pending changes asks for a patch file and puts its changes into the
edit. `hiewbie --apply-patch PATCH FILE` saves the changed file, and with a third path it
writes a new file and leaves `FILE` as it is. Both work without the Python script below.

A patch file is untrusted input. It is parsed completely before anything else happens. The
limits are 64 MiB for the file, 65,536 ranges and 65,536 bytes for each data record. Unknown and
duplicate fields, other versions, ranges out of order and a missing or second footer are errors,
and the message names the line.

| Check, in this order | A difference |
| --- | --- |
| No pending changes in the editor | Refused. The places of a patch belong to the saved file |
| Length of the file | Refused, with both lengths |
| SHA-256 of the original bytes of each range | Refused, with the place and the length of the first range that differs |
| SHA-256 of the complete original file | The editor applies the patch and says `Other bytes differ from the original`. The command refuses it |
| SHA-256 of the result | Refused as a damaged patch |

Nothing changes before all checks are done, and Esc stops them. In the editor the changes
are ordinary pending changes: the list shows them, one Ctrl+Z takes all of them back, F3 in the list takes back
single ones, and F9 saves them.

## Patch groups

A group is a set of changes with a name and a description, for example one experiment. Several groups
can be on together, each can go off again, and they stay when the editor ends without a save
([#256](https://github.com/stokaro/hiewbie/issues/256)). HIEW has nothing like it.

Press F5 in the list of pending changes. Each row has the state, the name, the number of changed bytes and the
first place of a group.

| Key | Effect |
| --- | --- |
| F2 `Add` | Puts all pending changes that are in no group into a new one |
| Space | Switches the selected group on or off. Its bytes become pending changes, or go back |
| F5 `Chosen` | Switches every group as you left it. After a start the groups are off until you press it |
| Enter | Goes to the next place that the group changes |
| F3 `Name`, F4 `Note` | Change the name and the description |
| F8 `Delete` | Forgets the group after a question. Its bytes stay as they are |
| F7 `Accept` | Uses the groups with the contents that the file has now, see below |
| Esc | Returns to the pending changes. F2 there exports the chosen groups as an `.hbp` file |

The state comes from the bytes: `[x]` when the document has the new bytes at every place of the group,
`[ ]` when it has the old ones, and `[?]` when it has others. So nothing can get out of step:

- **Undo** takes a switch back like any other edit, and the window shows it.
- **Other pending changes** stay. A group with `[?]` is not switched, and the window names the place.
- **F9** saves the bytes of the groups that are on. The groups stay, and a saved group can go off
  again, which puts the old bytes into the edit.
- **Esc** in the edit drops the pending bytes, and the groups stay. F5 brings them back.

Only changes that keep the length can be in a group, and two groups cannot change the same byte. While the
edit inserts or deletes bytes, groups are neither made nor switched. The list of pending changes, the
export and F9 work as before.

### The groups file

The groups are in `NAME.hiewbie-groups.json` beside the file, and every change in the window writes it. It is
replaced as a whole, so an interrupted write leaves the old one. The editor never saves the inspected file
for it. When another session has changed the groups file, this one does not replace it. Without groups there is no file.

```json
{
  "format": "hiewbie-patch-groups",
  "version": 1,
  "base_length": 4096,
  "base_sha256": "…",
  "groups": [
    {
      "name": "Skip the check",
      "note": "",
      "enabled": true,
      "changes": [{ "offset": 0, "base": "0001", "new": "aabb" }]
    }
  ]
}
```

`base` and `new` have the same length and differ. `base_sha256` is the hash of the file with every group
off. It does not depend on which groups are saved in the file, and a save in the editor writes it again. When the length or
the hash differs, another program has changed the file, or it is another file. The groups are then shown and
not switched. F7 accepts the contents when every group still finds its old or new bytes.

The file is untrusted input, with limits of 64 MiB, 256 groups, 65,536 changes and 8 MiB of new bytes.
Damage, an unknown field or overlapping groups make the editor refuse it, and the file stays as it is. An
archive member has no groups file. The browser editor has no groups.

## Budgets and stale-state handling

The planner reads existing bounded piece/overlay metadata, never the file body.
Anchor selection is limited to 4,096 pieces and at most 4,096² comparisons, plus
bounded sparse-overlay traversal.
It retains at most **65,536** ranges; excess complexity returns an explicit error
without publishing an incomplete patch. A range contains four `u64` values;
large file length alone does not increase its retained storage.

Each encoder step reads at most **64 KiB**. Hex encoding and JSON serialization
use bounded per-record memory. No full source, target, or replacement range is
allocated. Work consists of a complete source-hash pass, removed-range
preconditions and replacement output, and a complete target-hash pass.
Hashing a large sparse source still visits its logical bytes, while allowing
cancellation between chunks; export does not promise constant time for sparse
input. The native adapter yields to input and coalesces progress redraws.

A plan pins the document's identity, generation and original/current lengths.
Edits, undo, discard, rebase/save or switching to another document invalidate
it even if the new document has the same length and generation counter. Every
encoder step and navigation action checks the plan. Native export also checks
the source file's identity/metadata during the operation and before publication.
An error after a partial temporary write poisons that encoder/export instance;
retry requires a new operation.

## Independent reproduction

The standard-library Python reference implementation validates the schema and
both source/target digests, then publishes a **new** output file:

```sh
python3 scripts/patch_verify.py original.bin changes.hbp reproduced.bin
python3 -m unittest discover -s scripts -p 'test_patch_verify.py' -v
```

It opens the source read-only, hashes it before reconstruction and again while
consuming it, checks each original-range precondition and the complete target
digest, and stages output in the destination directory. Publication refuses an
existing or concurrently created output; it never modifies the source. Its
publication step requires same-directory hard-link support. Errors remove the
temporary and leave an existing destination untouched.

The verifier rechecks the staged bytes, source and patch identities, and staging
path before publication. As with the native adapter, the destination directory
must be trusted: portable path-based checks do not prevent a hostile writer with
permission to replace files between the final check and publication. No stronger
filesystem transaction or publisher-authentication guarantee is implied.

## Evidence

- [Portable planner and encoder tests](../crates/hiewbie-core/src/patch/tests.rs):
  exact one-byte serialization, source/target preconditions, structural edits,
  overlap matrix, repeated patterns, bounded chunks, stale identity, read/write
  faults, range limits, sparse offsets beyond 4 GiB, and `u64::MAX` arithmetic.
- [Native export tests](../crates/hiewbie/tests/patch_export.rs): source bytes and
  modification time, collision/alias rejection, cancellation and late failures,
  destination races, and exact deterministic serialized output.
- [Import tests](../crates/hiewbie-core/src/patch/import_tests.rs): round trip with
  insertions, deletions and long ranges, 4,000 ranges in one step of Undo, another original,
  damaged records and every cut of the file.
- [Terminal tests](../crates/hiewbie/src/terminal/patches_tests.rs): selection,
  bounded previews, tiny/resized displays, nested Help, pending input, navigation
  return, stale review and export actions.
- [Independent verifier tests](../scripts/test_patch_verify.py): generated known
  outputs, structural splices, malformed/overlapping streams, hash failures and
  races without destination publication.
- [Unix PTY scenario](../scripts/pty_smoke.py) and
  [recording](evidence/native-patches.cast): byte and structural exports,
  independent reconstruction, cancel/return/resize and a separate explicit save.

Fixtures are generated and implementation code is original MIT-licensed hiewbie
code. SHA-256 and JSON dependencies reuse the pinned, reviewed versions in
[the dependency inventory](dependencies.md). Native execution and CI results
belong to the tested commit; the browser UI does not yet expose this workflow.
