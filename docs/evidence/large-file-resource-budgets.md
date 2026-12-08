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
and the cancellation notice against the existing budgets, then verifies
the restored cursor and visible body, repeat of the short query at its next
exact byte offset, and the unchanged source file.

The [retained macOS ARM64 run](native-repetitive-search-cancellation.json)
passed both tiers on APFS. The largest observed cancellation time was 55 ms
across the twelve trials. Every trial preserved the visible body and cursor,
found the next expected offset on repeat, and left the source unchanged.

The separate copy and move cases review a 16 MiB range crossing 4 GiB, exercise
Undo and Redo, verify the untouched source before F9, save, reopen, compare every
block byte and sentinel, and enforce the sparse allocation limit.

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
