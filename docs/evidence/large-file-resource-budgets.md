# Large-file resource budgets

This is the finite resource and responsiveness gate for `IO-001` through
`IO-007`, `TEST-007`, `TEST-008`, and issue #47. It replaces an unbounded
"large-file support" claim with measured source work, latency, memory, sparse
allocation, and cancellation limits. A passing result applies only to the
recorded binary, commit, machine, operating system, filesystem, and tier.

```mermaid
flowchart LR
    Source["Instrumented 64 MiB and 8 GiB sources"] --> Reads["Fixed open, viewport, and search-step reads"]
    Fixtures["Dense, sparse, and repetitive generated files"] --> PTY["Native PTY navigation, progress, and cancellation"]
    PTY --> Edit["16 MiB copy and move across 4 GiB"]
    Edit --> Save["Sparse save and exact reopen"]
    Reads --> Result["Machine-readable result"]
    Save --> Result
    RSS["Descendant RSS sampler"] --> Result
```

## Enforced tiers

The pull-request and `main` gate runs the fast tier. The scheduled workflow runs
the larger tier weekly; `workflow_dispatch` can select either tier. Both use a
generated 16 MiB block crossing the 4 GiB boundary and enforce the same sparse
allocation policy: the saved file may allocate at most five times the changed
block size. Fixture creation checks free space first. Sparse logical length is
not counted as available capacity.

| Budget | Fast tier | Scheduled tier |
| --- | ---: | ---: |
| Dense fixture | 64 MiB | 512 MiB |
| Sparse logical fixture | 4 GiB + 64 MiB | 16 GiB + 64 MiB |
| Startup | 12 s | 20 s |
| Goto an exact measured offset | 2.5 s | 3 s |
| Maximum page movement | 1 s | 1.5 s |
| Search progress | 2.5 s | 3 s |
| Escape cancellation | 1 s | 1 s |
| Complete copy or move, Undo/Redo, save, and reopen | 180 s | 300 s |
| Peak descendant RSS | 384 MiB | 512 MiB |

The instrumented core source separately enforces zero source bytes at open,
at most 128 KiB for the first and last viewports together, and at most 128 KiB
for one cancellable search step. It runs the same operations on 64 MiB and
8 GiB logical sources and requires browse work to remain identical instead of
growing with file length.

The native replay then opens the dense and sparse files read-only, navigates to
an exact high offset, moves through eight viewports, starts a no-hit search,
observes progress, and cancels it. It compares file identity, logical and
allocated lengths, modification time, and bytes before and after the replay.
The repetitive fixture uses the same size as the dense fixture. It contains a
UTF-16LE BOM, two known matches near the start, and repeated UTF-16LE `A`
code units. The gate runs three trials each for a 4,096-byte Hex mask with
4,095 wildcards and an absent final byte, and a 4,096-byte encoded Text query
with a long matching prefix and an absent final code unit. Each trial starts a
new scan after a completed short search. It measures the first progress frame
and the cancellation notice against the existing budgets. Shift+F7 retries
the interrupted long query under the [H07-05 rule](../ux-deviations.md#h07-05).
The same budgets apply to the retry. Both cancellations must restore the
cursor and visible body. F7 and Enter then resubmit the completed short
query from the beginning. Its first hit is 02h and its next hit is 0Ah.
The source file must remain unchanged.

The [retained macOS ARM64 run](native-repetitive-search-cancellation.json)
passed both tiers on APFS. The largest observed cancellation time was 55 ms
across the twelve trials. Every trial preserved the visible body and cursor,
found the next expected offset on repeat, and left the source unchanged.
This historical run predates H07-05. Its `repeated_hit_after_cancel`
belongs to the earlier behavior. Current runs record separate retry
latencies and `repeated_hit_after_resubmit`.

On December 21, 2026 the revised repetitive fixture ran against the
[optimized ARM64 editor](https://github.com/stokaro/hiewbie/commit/bf1ad60dfe35712dccd51c4e3adc13ad85f5cdc0)
on macOS. Three trials per pattern and size exercised twelve initial
scans and twelve retries. The table gives the slowest cancellation in
each group. All twelve resubmissions found 02h and then 0Ah. The file
identity, timestamp and contents stayed unchanged.

| File size | Initial scan | Shift+F7 retry |
| --- | --- | --- |
| 64 MiB | 53.909 ms | 57.885 ms |
| 512 MiB | 56.868 ms | 54.054 ms |

The separate copy and move cases review a 16 MiB range crossing 4 GiB, exercise
Undo and Redo, verify the untouched source before F9, save, reopen, compare every
block byte and sentinel, and enforce the sparse allocation limit.

## Decode and reference work near EOF

For [#679](https://github.com/stokaro/hiewbie/issues/679), the
[instrumented example](../../crates/hiewbie-core/examples/large_file_resources.rs)
compares the same nine operations on both synthetic zero sources. Enter
Decode, go to the last byte, move one page each way, reanchor at the last
byte with a taller viewport, then move up and down twice. For each event
the test requires the cursor inside a decoded row. It compares the minimum
source offset during context lookup, calls and bytes for context, visible
rows and the entire event across file sizes. The origin of the final row
may vary with instruction boundaries.

| Stage | Enforced limit | Observed on both sizes |
| --- | --- | --- |
| Initial format probe on zeros | 64 KiB | One four-byte read |
| Context lookbehind | 15 bytes and at most 15 calls per row | At most 345 bytes at 23 rows and 495 at 33 |
| Decode including movement and display | 17 calls and 255 bytes per row | At most 267 calls and 3,929 bytes per event |
| Visible rows alone | One call per row | At most one call per row |
| Pending reference step | 128 KiB | One 64 KiB read followed by cancellation |

These are work limits for the generated inputs. Source reads and process
RSS are separate measurements. The [PTY gate](../../scripts/large_file_benchmark.py)
adds the same end-of-file actions on both real files, including 80×25 →
100×35 → 80×25 and four up/down pairs. It requires the final address in
the Decode title. Goto uses the existing Goto limit. Every other action
uses the individual viewport limit, including each resize. Timing includes
waiting for the terminal to settle. Missing samples fail the gate.

The [fast run](native-decode-resource-budgets.json) on macOS arm64 APFS at
`0324c523` used an unoptimized build. The slowest of the 28 Decode samples
took 182 ms rounded up. Peak descendant RSS was 98,254,848 bytes. The fast
suite also passed progress, cancellation, repetitive search, copy, move,
Undo/Redo, save, reopen and sparse allocation checks. CI measures release
binaries separately for each tier.

The [worker tests](../../crates/hiewbie/src/terminal/scan_io.rs) acknowledge
Escape while the read is blocked, redraw on resize and preserve the next
queued key. A late reference hit stays unpublished. The marked transaction
retains its bytes and both history directions and a retry finds offset 5.
The [core tests](../../crates/hiewbie-core/src/analysis_tests.rs) invalidate
ready results after edits and profile changes. The [file switch replay](../../crates/hiewbie/src/terminal/file_history/tests.rs)
checks distinct offsets 5 and 9 across equal-length files, including a return
visit and independent disk reads. A worker cannot force a blocked operating
system call to return. The cancellation indication and refusal to publish a
late result are the observable guarantees.

## Reproduce and inspect

Run the fast gate on a Unix filesystem with sparse-file support:

```sh
cargo build --locked --release --package hiewbie
mkdir -p target/evidence
cargo run --locked --release --package hiewbie-core \
  --example large_file_resources > target/evidence/large-file-core.json
python3 scripts/large_file_benchmark.py \
  --binary target/release/hiewbie \
  --core-report target/evidence/large-file-core.json \
  --tier fast \
  --output target/evidence/large-file-fast.json
```

The result records the exact source commit and binary SHA-256, machine and OS,
CPU count, filesystem, free space before and after, every budget and measured
duration, logical and allocated fixture sizes, high offsets, source-read
counters, peak descendant RSS, sample count, and any violation or harness
error. The CI artifact retains the core and PTY JSON files together. A failed or
canceled run remains failed evidence; a locally successful run is not evidence
for another target or release artifact.

When an exact committed tree is copied into an isolated environment without its
Git metadata, pass its lowercase 40-digit identity with `--source-commit`. This
does not permit a branch name, abbreviation, dirty-tree marker, or unknown
revision.
