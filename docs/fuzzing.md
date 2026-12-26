# Bounded fuzzing and portable replay

Issue [#28](https://github.com/stokaro/hiewbie/issues/28) adds five bounded
invariant handlers, deterministic corpus replay, and a separate libFuzzer
campaign. [Crypt](crypt.md) adds a sixth handler and the
[extension runtime](adr/0008-wasm-plugin-runtime.md) a seventh, and the
[file type rules](adr/0018-file-type-rules.md) an eighth. The production core does
not depend on libFuzzer, a nightly compiler, Python, Node, or a C++ runtime.

The [replay crate](../fuzz/replay/src/lib.rs) supplies the same handlers to three
input producers: workspace tests and the stable `replay` command, a small
WebAssembly replay adapter, and coverage-guided libFuzzer targets. A passing
fixed corpus is deterministic regression evidence. A passing guided campaign
also requires observed executions and nonzero coverage; neither establishes
complete format or command compatibility.

## Tested boundaries

| Target | Properties and independent checks |
| --- | --- |
| `formats_symbols` | PE, ELF, Mach-O, fat Mach-O and TE parsing; bounded entries, fields, records, notes, slices, names, retained text and source reads; record/target spans remain inside their selected image; valid symbol/relocation/debug/thread-state seeds; short reads and a sparse virtual source so large count/offset fields reach checked arithmetic; raw bytes, generation and pending edits remain unchanged after success, unknown magic or failure |
| `decoder` | All six implemented modes: x86-16/32/64, ARM, Thumb and AArch64; both byte-order requests; invalid/truncated encodings, bounded instruction text, nonzero progress, raw-byte identity, addresses near overflow and raw fallback after unsupported interpretation; raw code detection over the whole input. The decoders of the instruction set plugins and the [microcode plugin](../plugins/microcode/README.md): any bytes as a profile, and the listing and the Decode rows of any bytes with that profile or with a changed one. One of the base profiles has addresses and targets |
| `addresses` | File offsets, virtual addresses, image bases and slices; a separate `u128` interval model checks mapped, unmapped, zero-fill, ambiguous and overflowing translations; absolute/relative goto parsing remains within the document |
| `search` | Byte and UTF-8 requests, ASCII case folding, forward/backward search, scopes and even-offset filtering; a separate brute-force matcher checks results; zero/nonzero step budgets, short reads, progress, completion, stale generations and rejected oversized patterns |
| `edit_commands` | A bounded full-byte snapshot model checks the core's sparse overlay, cursor, edit/read-only state, mode, generation and undo/redo effects across command sequences; out-of-range/oversized edits and rejected commands preserve bytes and history; save completion, discard, undo and redo have explicit expected transitions. A second model, a plain byte vector, covers the commands that change the length or work on a block: insert, delete, truncate, block delete, copy, move and fill, XOR patterns, integer writes and the range edits of an extension. Offsets and lengths go past 32 and 64 bits |
| `crypt` | Arbitrary and generated programs, settings round trips, budgeted execution, output length and completion, and an independent XOR round trip across all four widths and both traversals. |
| `extensions` | Everything an extension can send to the host. Manifests: an accepted one reads the same when it is written again, only a file argument opens a file, and a key map changes only ASCII keys into characters that the screen can show. Reports: ranges inside the document, text and style limits, and the same result when the report is written again or shown early. Host calls: sequences with valid, borderline and extreme arguments against a byte model of guest memory, private data, arguments, names, derived output, replaced ranges and service replies; what the calls return, the report and the kind of failure must agree. A module whose manifest lacks one of its capabilities never loads. Screens: generated and arbitrary replies of a format view, where an accepted one keeps every window, line, part, key, target and proposed range within the limits of [ADR 0015](adr/0015-extension-contribution-points.md#format-view). Arbitrary modules: loading, a few fuel slices, one view key and the deadline, without a panic |
| `identify` | The [file type rules](adr/0018-file-type-rules.md) on any bytes: the answer is one bounded, printable line and is the same when the source returns seven bytes at a time; a document of 2^64 - 1 bytes keeps the read budget; bytes, generation and edits do not change. The [facts about an executable](commands.md#file-types-on-the-command-line) do not depend on the read size either, and the number of notes is limited |

Each input is at most **4,096 bytes**. The edit model uses at most 64 document
bytes and 128 commands, and the model for lengths and blocks starts with at most
64 bytes, runs 96 commands and stops growing near 1 KiB; the address model uses
at most eight regions. A generated extension makes at most 64 host calls and has
64 KiB of memory. Parser and symbol readers retain their separate
production limits. Format inspection is capped at 1 MiB by default. Large ELF
program tables have an 8 MiB phase limit; extended ELF program/section
inspection shares a 16 MiB cumulative limit. Symbol inspection is capped at 8
MiB. The counting source checks actual read work even for short reads.
Symbol-name limits apply to the bytes in the file. The text can be four times
longer, because an unprintable byte is written as `\xFF`. The budget for retained
text applies to that size.

The mutation handlers supplement the existing unit and integration tests. They do not
exercise terminal input, filesystem save failures, every history-capacity limit,
all legacy executable formats, production text assembly, or a browser frontend.
The extension target covers the runtime, which cannot change a document. Consent
and the edit itself are covered by the frontend tests and by the length model of
`edit_commands`.

## Corpus provenance and stable replay

All initial seeds come from original MIT-licensed hiewbie code: the manifests and
modules of the [example extensions](../examples/plugins/README.md), and what
[`corpus.rs`](../fuzz/replay/src/corpus.rs) generates with the existing
[`symbol_images.rs`](../tests/fixtures/symbol_images.rs),
[`elf_structures.rs`](../tests/fixtures/elf_structures.rs),
[`te_images.rs`](../tests/fixtures/te_images.rs), and
[`macho_images.rs`](../tests/fixtures/macho_images.rs) fixture generators.
The corpus also uses the sectionless AArch64 ILP32 fixture in both data byte
orders and PE32/PE32+ COFF auxiliary records with and without a declared
overrun. Native known-answer tests check slot, symbol, and relocation offsets
and the file record's three auxiliaries. Both replay paths check auxiliary
record spans and text budgets.

The ELF and Mach-O layouts are constructed from published format fields;
[references and reuse](references-and-reuse.md#symbol-table-format-references-and-fixture-provenance)
records the primary specifications. No proprietary HIEW binary, manual excerpt,
or downloaded executable sample is included.

Seeds include empty/all-zero/all-one data, valid PE/ELF/Mach-O symbol tables,
fat slices, large PE offsets/counts, names with invalid text, each decoder mode,
overlapping/zero-fill mappings, search variants, and editable/read-only/empty
transactions. Tests require the valid format seeds to reach actual symbol
records. TE seeds compact alignment padding while preserving a complete legal
header, entry, relocation and debug payload within the 4,096-byte input budget;
a known-answer test requires the real parsed records and entry offset. Mach-O
seeds add baseline thread states in both byte orders, high-VM backing, object
relocations and modern entry metadata. ELF seeds cover both classes and byte
orders, ET_REL/EXEC/DYN, REL/RELA, RELR direct words and bitmaps, backward and
even-but-unaligned direct addresses, empty and malformed bitmaps, cyclic links,
unknown machine layouts, gABI compression and GNU legacy compression, and a
section table larger than the limit for one allocation. A
known-answer test distinguishes the affected bytes at 0x208 from the relocation
at 0x300 and the raw symbol at 0x390/0x398; RELR bitmap provenance is checked
separately. Genuine large extended-numbering fixtures remain in core/native
tests because they exceed the fixed fuzz input cap. Fixed replay also tries deterministic
truncations and bit flips. Those
mutations are deliberately described as corpus replay rather than guided
fuzzing.

Run from the repository root with the pinned stable toolchain:

```sh
cargo +1.101.0 test --locked --package hiewbie-fuzz-replay
cargo +1.101.0 run --locked --package hiewbie-fuzz-replay --bin replay
cargo +1.101.0 run --locked --package hiewbie-fuzz-replay --bin replay -- --list
cargo +1.101.0 run --locked --package hiewbie-fuzz-replay --bin replay -- --write-corpus target/fuzz-corpus
```

`cargo xtask check` includes the replay crate's tests. The stable command accepts
a single saved input without libFuzzer or sanitizers:

```sh
cargo +1.101.0 run --locked --package hiewbie-fuzz-replay --bin replay -- \
  --replay formats_symbols path/to/crash-artifact
```

Unknown targets, nonregular files and artifacts larger than 4,096 bytes are
errors. Oversized input is rejected instead of silently testing a truncation.
Keep a minimized regression in the source-generated corpus, with its defect
reference and provenance, once the parser/model defect is fixed.

## Provenance and license boundary

[`fuzz/config.json`](../fuzz/config.json) is the campaign budget and tool pin.
The isolated [libFuzzer manifest](../fuzz/libfuzzer/Cargo.toml), its lockfile and
toolchain file keep native development tooling out of the production dependency
graph. The separate [WASM manifest](../fuzz/wasm/Cargo.toml) has its own lockfile
and uses the stable replay, core and plugin crates without the fuzz engine.

| Component | Exact version/source | License and target constraints |
| --- | --- | --- |
| Stable replay and WASM adapter | Rust 1.101.0, workspace MSRV 1.101 | Original hiewbie harnesses are MIT; core dependency notices continue to apply. Native replay uses the ordinary host toolchain; WASM replay targets `wasm32-unknown-unknown`. The extension target uses the production runtime, [Wasmi](dependencies.md), and adds it to both fuzz lockfiles. |
| Instrumented compiler | `nightly-2026-12-24` | Development-only compiler pin for sanitizer and coverage flags. The runner records the actual Cargo version; it does not change the production toolchain. |
| `cargo-fuzz` | 0.12.0, [`351f11df33b9416c778265843d98c8ebe61060f9`](https://github.com/rust-fuzz/cargo-fuzz/tree/351f11df33b9416c778265843d98c8ebe61060f9) | Declares `MIT OR Apache-2.0`; exact source and notices are in the published package. The campaign uses a native C/C++ build toolchain and POSIX process groups; CI qualifies Ubuntu Linux, not all release hosts. |
| `libfuzzer-sys` | 0.4.13, [`719e4efb9b8857ebaa782ae59376c8cbb78fed0f`](https://github.com/rust-fuzz/libfuzzer/tree/719e4efb9b8857ebaa782ae59376c8cbb78fed0f) | Package metadata declares `(MIT OR Apache-2.0) AND NCSA`; the Rust wrapper's license must not be substituted for the bundled native engine's notices. |
| Bundled LLVM libFuzzer | LLVM [`a47b42eb9f9b302167b4fc413e6c92798d65dd0b`](https://github.com/llvm/llvm-project/tree/a47b42eb9f9b302167b4fc413e6c92798d65dd0b/compiler-rt/lib/fuzzer), pinned by the wrapper's [`update-libfuzzer.sh`](https://github.com/rust-fuzz/libfuzzer/blob/719e4efb9b8857ebaa782ae59376c8cbb78fed0f/update-libfuzzer.sh) | The inspected source headers use Apache-2.0 with LLVM exception; wrapper documentation/metadata also retains historical NCSA wording. Preserve the applicable package and file-specific notices when redistributing this tooling. This engine is built for development campaigns, not linked into hiewbie releases. |

The exact published package commits above are also recorded in their
`.cargo_vcs_info.json` files. Locked registry checksums identify the downloaded
packages; the campaign records the fuzz lockfile hash. The upstream
[`cargo-fuzz` commands](https://github.com/rust-fuzz/cargo-fuzz/blob/351f11df33b9416c778265843d98c8ebe61060f9/README.md)
and [LLVM libFuzzer guide at the engine revision](https://github.com/llvm/llvm-project/blob/a47b42eb9f9b302167b4fc413e6c92798d65dd0b/llvm/docs/LibFuzzer.rst)
are the primary tooling references.

The stable compiler refuses `-Zsanitizer=address`, so this job needs a nightly. The
program and its archives use the stable version of `rust-toolchain.toml`. Renovate
proposes a new nightly once a month.

## Prepare once, then run offline

The guided runner requires Python 3.11 or later, a POSIX host and its native
C/C++ build toolchain. The CI campaign uses Ubuntu 24.04. Fetch tools and the
locked dependency graphs while network access is available:

```sh
rustup toolchain install 1.101.0 --profile minimal
rustup toolchain install nightly-2026-12-24 --profile minimal
cargo +1.101.0 install cargo-fuzz --version 0.12.0 --locked
cargo +1.101.0 fetch --locked
cargo +nightly-2026-12-24 fetch --locked --manifest-path fuzz/libfuzzer/Cargo.toml
```

Then run the bounded campaign:

```sh
python3 -m unittest discover -s fuzz -p 'test_run.py' -v
python3 fuzz/run.py
python3 fuzz/run.py --target search --target edit_commands --seconds 10 --output target/fuzz-focused
python3 fuzz/run.py --campaign --output target/fuzz-scheduled
```

`run.py` sets `CARGO_NET_OFFLINE=true`, checks the pinned `cargo-fuzz` version,
validates the manifest/nightly pins, uses locked stable corpus preparation and
locked fuzz metadata, and rejects fuzz-lockfile changes. A Cargo environment
wrapper can be supplied with `--cargo PATH`; it must forward `+TOOLCHAIN` and
subcommands normally. Output directories are local/ignored evidence, and a
directory already containing `manifest.json` is rejected to preserve its run.

| Limit | Pull request / normal invocation | Scheduled / `--campaign` |
| --- | --- | --- |
| Guided time per target | 20 seconds | 300 seconds |
| Targets | All configured targets unless explicitly selected | All configured targets unless explicitly selected |
| Single-input timeout | 20 seconds | 20 seconds |
| RSS / single-allocation limits | 1024 MiB / 128 MiB | 1024 MiB / 128 MiB |
| Freed memory that AddressSanitizer keeps | 64 MiB | 64 MiB |
| Maximum input | 4,096 bytes | 4,096 bytes |
| Initial random seed | 20261128 | 20261128 |
| Sanitizer / assertions | AddressSanitizer, debug assertions and overflow checks | Same |

The harness adds a process-group deadline of the selected time plus 60 seconds
per target. Corpus preparation, locked metadata and the instrumented build have
300-, 60- and 900-second deadlines respectively. Deadline cleanup terminates the
whole process group, including a surviving descendant after Cargo exits. A
nonzero exit, deadline, missing executions or missing coverage fails the run.
The small Python tests exercise those reporting/cleanup paths with fake tools;
they do not stand in for the actual sanitizer campaign.

The memory and time limits leave room for the largest result that the program allows. A
symbol table with 524,288 entries, `MAX_SYMBOLS`, has one allocation of 76 MiB, and
the target `formats_symbols` uses about 530 MiB and 4 seconds with it on an idle
computer. A small input can declare such a table, because the target also reads each
input as a sparse file.

`run.py` puts `quarantine_size_mb` before an inherited `ASAN_OPTIONS`, so a value of
yours has priority. The default of AddressSanitizer is 256 MiB, which counts for the
RSS limit and hides how much the program holds. The rest of `ASAN_OPTIONS` and
`LSAN_OPTIONS` is inherited, and both are recorded. In an
environment where LeakSanitizer reports that it cannot run under `ptrace`, keep
that failed run and use a fresh output directory for an explicitly qualified
rerun with `ASAN_OPTIONS=detect_leaks=0`. Such a rerun retains AddressSanitizer
but does not test leaks. The runner never disables leak detection automatically,
and CI leaves the sanitizer defaults enabled.

## Reproduce and minimize a guided failure

Retain the manifest, target log and original crash/timeout artifact together.
Replay a core assertion with the stable command first. Reproduce sanitizer-only
failures with the same pinned nightly, environment and instrumentation; a
successful unsanitized replay does not dismiss a sanitizer failure:

```sh
ASAN_OPTIONS=quarantine_size_mb=64 CARGO_NET_OFFLINE=true \
  cargo +nightly-2026-12-24 fuzz run \
  --fuzz-dir fuzz/libfuzzer --sanitizer address --debug-assertions \
  formats_symbols path/to/crash-artifact -- \
  -runs=1 -timeout=20 -rss_limit_mb=1024 -malloc_limit_mb=128 -max_len=4096
```

On the Linux campaign host, bound minimization as well. The example uses GNU
`timeout` to cap the entire command, including build/startup, and libFuzzer's
own input/time limits:

```sh
ASAN_OPTIONS=quarantine_size_mb=64 CARGO_NET_OFFLINE=true \
  timeout --signal=TERM --kill-after=5s 180s \
  cargo +nightly-2026-12-24 fuzz tmin \
  --fuzz-dir fuzz/libfuzzer --sanitizer address --debug-assertions --runs 255 \
  formats_symbols path/to/crash-artifact -- \
  -max_total_time=60 -timeout=20 -rss_limit_mb=1024 -malloc_limit_mb=128 -max_len=4096
```

Keep the original artifact if minimization fails or expires. Replay the resulting
artifact against the same target before adding it as a regression; compare the
failure with the independent oracle before changing production semantics.

## Portable WASM replay

The decoder handler also exercises all native encoding profiles, including
Unicode, exact UCM mappings and explicitly named WHATWG codecs. The same
source-generated seeds check chunk partitions, contiguous original byte spans,
malformed/truncated inputs and strict-encode round trips in native and WASM
runs. These invariants supplement the independently authored golden fixtures
in `crates/hiewbie-core/tests/native_encoding.rs`; they do not establish
statistical detection accuracy or frontend behavior.

The decoder target includes the native test suite's known-answer checks for
the portable x86 corpus. Both runtimes check exact bytes, lengths, mnemonic
and operand text, truncated and mode-invalid status, and wrapped branch
destinations. [x86 decode corpus](x86-decode-coverage.md)
The replay also checks the HIEW-profile x87 instruction spans and rejection
diagnostics against the Windows observations.
Thumb-2 replay verifies integer operands, instruction width on errors, and
IT-state and reference-stride behavior in little-endian and BE32 storage.
The deterministic decoder replay also switches between automatic, A32 and
Thumb modes at a single mapped offset in LE, BE32 and BE8. It checks the
first two row boundaries and rejects assembly in the two deferred profiles.
For A64 it compares each [assembly vector](../tests/fixtures/aarch64-assembly.tsv)
with its independent LLVM word, checks mapped and raw source addresses in both
ELF data orders, and rejects invalid operands without changing the document.
See the [ARM profile acceptance report](evidence/arm-profile-acceptance.md).
It also checks the AArch64 baseline, extension text, contiguous SVE memory
families, structure, replicate, gather and scatter forms, prefetch, whole-register
transfers, SVE2 non-temporal transfers, pointer authentication, and PC-relative
addresses against the same fixtures.
[AArch64 decode corpus](aarch64-decode-coverage.md)

The small adapter exports an integer-only entry point and does not import host
functions. It executes the same source-generated seeds and deterministic
mutations in Node's WebAssembly engine. This is executed WASM evidence, not
browser UI, browser storage or full release-matrix qualification.

```sh
rustup target add --toolchain 1.101.0 wasm32-unknown-unknown
cargo +1.101.0 fetch --locked --manifest-path fuzz/wasm/Cargo.toml
CARGO_TARGET_DIR=target/fuzz-wasm cargo +1.101.0 build --locked --offline --release \
  --manifest-path fuzz/wasm/Cargo.toml --target wasm32-unknown-unknown
cargo +1.101.0 run --locked --offline --package hiewbie-fuzz-replay --bin replay -- \
  --write-corpus target/fuzz-wasm/corpus
node fuzz/check-wasm.mjs \
  target/fuzz-wasm/wasm32-unknown-unknown/release/hiewbie_fuzz_wasm.wasm \
  target/fuzz-wasm/corpus > target/fuzz-wasm/replay.json
```

The checker requires all configured target replays to return positive case counts and
an invalid target index to return zero. A compile, import, execution or corpus
failure produces a failed JSON report and a nonzero exit. Generate the corpus
from the same source checkout used for the module. Its hash describes those
source-generated seed bytes; the module hash identifies the linked binary.
WASM executes the corpus compiled into that module, not files loaded by the JS
checker. Do not pair an older module with a changed generator and claim matching
source evidence.

## Evidence and CI

The [fuzz workflow](../.github/workflows/fuzz.yml) configures the 20-second
campaign on pull requests and main pushes, the 300-second campaign on the daily
schedule, and portable WASM replay. Manual dispatch uses the shorter budget.
The guided job has a 45-minute outer limit and the WASM job a 10-minute limit.
Run metadata, logs, corpus files and crash artifacts are retained for 14 days;
portable evidence also retains its linked module. These are configured jobs;
only their actual retained results establish a particular run's success.

Native campaign manifests record the commit, `working_tree_dirty`, source hash,
tool versions and lock hash, exact commands, sanitizer environment, budgets,
initial/final corpus digests, elapsed time, exits, execution counts and observed
coverage edges. WASM reports record the commit and dirty state, the same source
hash algorithm, initial corpus digests, linked-module SHA-256, Node version and
per-target case counts. Failed runs remain failed, including tooling or
instrumentation failures.

Source hashing covers tracked and nonignored new files under `fuzz/`,
`crates/hiewbie-core/`, `tests/fixtures/`, plus the root Cargo manifest and lock.
For each sorted relative path, hash its UTF-8 path, a NUL delimiter, and the
binary SHA-256 of its contents into the final SHA-256. Corpus digests use the
same framing for regular files relative to the corpus directory and include
the file count. Empty seed files are included. Generated outputs belong in the
ignored result/target directories so they cannot become source or fixtures by
accident.

Native fixed replay is part of ordinary workspace tests on the configured
native host matrix. Guided Linux execution and Node WASM execution do not
establish native RISC-V, FreeBSD, browser, or missing format/extension support.
The [capability contract](capabilities.md), [compatibility ledger](compatibility-status.md)
and [build matrix](build-and-release.md#3-required-build-matrix) retain those
separate implementation and runtime requirements.
