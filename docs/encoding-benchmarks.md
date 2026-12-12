# Native encoding measurements

Measured on 2026-12-07 with Rust 1.100.1, the workspace release profile (thin LTO,
one codegen unit), and the Linux x86_64 runner. Exact CPU/kernel, source file
hashes, sample sizes, p50/p95 timings, and checksums are retained in the
[raw report](evidence/encodings/linux-x86_64-benchmark.json).

These are in-process measurements on a shared runner, not user-perceived terminal
latency or a cross-platform guarantee. Each operation receives one warmup and 21
measured repetitions. Input bytes and checksums use `black_box`; every decoder
callback consumes output text and source spans. The original CP437 / CP866 baseline
uses direct calls, avoiding artificial function-pointer dispatch overhead.

## Throughput and bounded large-offset seeking

Decode throughput counts original encoded bytes. Strict encode throughput counts
UTF-8 input bytes; their numerical rates therefore use different denominators.
The streaming decoder consumes 4096-byte chunks and does not retain an output-unit
vector. The encoder includes its actual output allocation and strict mapping
checks. The synthetic source is 1 TiB long and generates a periodic independently
authored encoded sample without materializing the file. Seeks start at
`1,099,511,623,680` and include source generation/read and reconstruction cost.
The benchmark asserts that no seek reads more than 65,536 source bytes.

| Profile | Decode p50 MiB/s | Strict encode p50 MiB/s | 1 TiB seek p95 µs | Maximum source bytes read |
| --- | ---: | ---: | ---: | ---: |
| `cp437` | 66.54 | 52.82 | 0.03 | 0 |
| `cp866` | 36.02 | 58.71 | 0.04 | 0 |
| `windows-1251` | 38.63 | 57.31 | 0.04 | 0 |
| `ibm037` | 40.59 | 38.44 | 0.04 | 0 |
| `utf-8` | 17.15 | 197.19 | 0.11 | 3 |
| `utf-16le` | 22.93 | 264.52 | 0.10 | 2 |
| `utf-32le` | 66.91 | 363.00 | 0.04 | 0 |
| `windows-932` | 15.94 | 9.49 | 22.29 | 65,536 |
| `euc-jp` | 6.92 | 38.45 | 35.22 | 65,536 |
| `windows-949` | 22.40 | 33.07 | 16.98 | 65,536 |
| `big5` | 24.96 | 34.60 | 20.44 | 65,536 |
| `whatwg-gb18030-2022` | 21.72 | 13.65 | 14.65 | 65,536 |
| `whatwg-iso-2022-jp` | 10.05 | 3.40 | 16.24 | 65,536 |

On the complete 256-byte lookup fixture, the original CP437 and CP866 functions
measured 2,166.87 and 2,353.16 MiB/s; the generated native lookups measured 1,230.16
and 1,233.93 MiB/s. The general registry/table lookup therefore costs approximately
1.8 times as much as the old specialized lookup on this fixture. It supplies the
larger catalog, explicit undefined values, and strict inverse semantics. The
separate source-span decoder performs additional validity, range, and text work;
its throughput must not be presented as the cost of a raw table lookup alone.

The throughput probe leaves allocation counts uninstrumented. The following
experiments count allocations during scalar lookup, span-aware streaming, and
checkpoint use.

## CP437 and CP866 allocation baseline

This [standalone experiment](../experiments/decoder-index-bench/README.md#single-byte-decoder-baseline)
compares the old specialized lookup, the catalog lookup, and the streaming
decoder on the same generated input. The fixture uses bytes for which both
lookup implementations agree. The streaming lane checks the source span and
status of each emitted unit. Every lane reports the same checksum and consumed
byte count at each code page and size.

The release builds used Rust 1.100.1 on macOS 27.2.1 ARM64 and in headless Chrome
159 WebAssembly on the same machine. Each of the 12 cases has 21 measured
batches per runtime. The input buffer is prepared before measurement, and the
native runner takes its counter snapshot on the stack before formatting the
report. All lanes logged **zero allocation requests, zero additional peak heap
bytes, and zero retained heap bytes** in both runtimes. The figures cover Rust
allocator requests during the operation. [Native samples](evidence/encodings/lookup-native-macos-arm64.jsonl),
[Chrome samples](evidence/encodings/lookup-chrome-macos-arm64.json).

| Code page | Input KiB | Path | Native CPU p50 / p95 µs | Chrome WASM CPU p50 / p95 µs |
| --- | ---: | --- | ---: | ---: |
| CP437 | 64 | Legacy lookup | 56.5 / 58.1 | 147 / 196 |
| CP437 | 64 | Catalog lookup | 85.0 / 87.9 | 218 / 300 |
| CP437 | 64 | Span-aware streaming | 1,225.8 / 1,337.7 | 1,028 / 1,126 |
| CP866 | 64 | Legacy lookup | 57.0 / 64.3 | 131 / 174 |
| CP866 | 64 | Catalog lookup | 85.6 / 86.4 | 215 / 267 |
| CP866 | 64 | Span-aware streaming | 1,318.8 / 1,346.4 | 1,021 / 1,080 |
| CP437 | 512 | Legacy lookup | 442.4 / 451.6 | 305 / 589 |
| CP437 | 512 | Catalog lookup | 669.1 / 679.2 | 996 / 2,426 |
| CP437 | 512 | Span-aware streaming | 8,214.3 / 10,631.2 | 7,401 / 17,403 |
| CP866 | 512 | Legacy lookup | 442.8 / 452.0 | 315 / 392 |
| CP866 | 512 | Catalog lookup | 672.0 / 699.5 | 997 / 1,878 |
| CP866 | 512 | Span-aware streaming | 8,232.2 / 10,538.6 | 7,358 / 13,370 |

For 512 KiB, median catalog lookup took about 1.51 times the native legacy lookup
time and 3.17 to 3.27 times the Chrome WASM legacy lookup time. The streaming
lane adds validity and per-unit physical spans, including the benchmark's checks
of those spans. Chrome CPU includes the DevTools task dispatch and result read.
Raw samples retain the spread of repeated measurements.

## Shared decoder checkpoint navigation

The [decoder index experiment](../experiments/decoder-index-bench/README.md)
runs the shared core with generated Shift JIS and ISO-2022-JP sources. Each
source exposes a logical 1 TiB length. The periodic fixture puts independently
verifiable reset points every 8 KiB and seeks above 4 GiB and near 1 TiB. The
continuous fixture seeks past 8 MiB without a nearby reset. It measures the
bounded reconstruction attempt and each incremental indexing step. Both
fixtures exercise sequential and deterministic random access, then repeat
addresses that fit in the warm cache.

Seven measured batches per scenario ran on macOS 27.2.1 arm64 with Rust 1.100.1
and Chrome 159. Source reads, indexing steps, and navigation checksums agreed
across both builds. Each step read at most 65,536 source bytes. The exact warm
seeks read zero bytes. Warm batches made zero Rust allocation requests in both
runtimes. At the end of each batch, document and index allocations
retained 49,000 to 58,968 bytes on macOS and 33,500 to 40,332 bytes in WASM.
Cold continuous batches read approximately 8.5 MB over multiple steps to
establish context. The first seek into a reset-free region needs to reach a
prior verified state. [Native report](evidence/encodings/decoder-index-native-macos-arm64.jsonl),
[Chrome report](evidence/encodings/decoder-index-chrome-macos-arm64.json).

The experiment reports thread CPU time, wall time, source reads and bytes,
allocation calls, retained heap, and additional peak heap during each batch.
It uses the same decoder and checkpoint implementation as the editor. Its
timings cover the core operation, fixture byte generation, instrumentation, and
one document teardown per batch. They exclude terminal rendering, browser DOM
rendering, and storage latency.

The table gives median batch thread CPU divided by the number of seeks. The
read count per seek includes any progressive steps. Allocation and live-memory
counts refer to the full batch.

| Codec | Access | Context | Cache | Native CPU µs/seek | WASM CPU µs/seek | Bytes read per seek | Allocations/batch (native / WASM) | Live bytes (native / WASM) |
| --- | --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| Shift JIS | Sequential | Periodic | Cold | 302.21 | 328.92 | 8416 | 86 / 86 | 58968 / 40332 |
| ISO-2022-JP | Sequential | Periodic | Cold | 593.24 | 643.22 | 8416 | 86 / 86 | 58968 / 40332 |
| Shift JIS | Permuted | Periodic | Cold | 775.03 | 801.22 | 25584 | 90 / 90 | 49000 / 33500 |
| ISO-2022-JP | Permuted | Periodic | Cold | 1347.91 | 1549.15 | 25584 | 90 / 90 | 49000 / 33500 |
| Shift JIS | Sequential | Periodic | Warm | 0.20 | 1.55 | 0 | 0 / 0 | 58968 / 40332 |
| ISO-2022-JP | Sequential | Periodic | Warm | 0.43 | 1.48 | 0 | 0 / 0 | 58968 / 40332 |
| Shift JIS | Permuted | Periodic | Warm | 0.25 | 1.54 | 0 | 0 / 0 | 49000 / 33500 |
| ISO-2022-JP | Permuted | Periodic | Warm | 0.26 | 1.59 | 0 | 0 / 0 | 49000 / 33500 |
| Shift JIS | Sequential | Continuous | Cold | 3477.01 | 3502.71 | 88175 | 38 / 38 | 53272 / 36428 |
| ISO-2022-JP | Sequential | Continuous | Cold | 6093.35 | 6884.71 | 88175 | 38 / 38 | 53272 / 36428 |
| Shift JIS | Permuted | Continuous | Cold | 3360.26 | 3474.31 | 88435 | 36 / 36 | 50424 / 34476 |
| ISO-2022-JP | Permuted | Continuous | Cold | 6088.12 | 6912.81 | 88435 | 36 / 36 | 50424 / 34476 |
| Shift JIS | Sequential | Continuous | Warm | 0.27 | 2.15 | 0 | 0 / 0 | 53272 / 36428 |
| ISO-2022-JP | Sequential | Continuous | Warm | 0.24 | 1.93 | 0 | 0 / 0 | 53272 / 36428 |
| Shift JIS | Permuted | Continuous | Warm | 0.27 | 2.21 | 0 | 0 / 0 | 50424 / 34476 |
| ISO-2022-JP | Permuted | Continuous | Warm | 0.26 | 2.23 | 0 | 0 / 0 | 50424 / 34476 |

## Artifact size

The pre-change baseline was built from
`4859175c417b37f813d46b6ec5c49c9e974ffd46` with the same pinned toolchain and release
profile. The updated build applies the encoding change to that same baseline, before
integration with later main changes. Its measured artifacts have these sizes; exact SHA-256
identities are retained in the [artifact report](evidence/encodings/artifact-sizes.json).
These identify the actual measured files before the PR commit, not a promise
that later rebuilds or another toolchain produce identical bytes.

| Target | Baseline bytes | Updated bytes | Delta bytes | Delta |
| --- | ---: | ---: | ---: | ---: |
| `linux-x86_64` | 11,320,432 | 13,470,944 | +2,150,512 | +19.00% |
| `wasm32-unknown-unknown` | 5,988,011 | 6,473,299 | +485,288 | +8.10% |

The packaged browser ZIP is 2,703,555 bytes and includes the UCM data
notices plus the encoding_rs code/WHATWG data notices. Archive size is compressed;
it should not be compared directly with the uncompressed WASM column. Building
these artifacts does not establish native runtime behavior on another OS.

The generated table payload alone is 1,638,940 bytes: 108,978 SBCS bytes plus
1,529,962 stateless multibyte bytes. Its source manifest records the individual
artifact hashes. Text metadata, notices, and source tables are outside the
executable except for the compact catalog and packed mappings.

## Statistical detection admission costs

The [v3 qualification](../experiments/encoding-detection/README.md#independent-central-european-v3-cohort)
passed with `central-europe-v2`. The release benchmark compares the same
native detector with and without that policy. It ran on macOS 27.2.1 arm64
with Rust 1.100.1, and in a cross-origin-isolated worker in Chrome
159.0.8154.59 on the same host. Each run warmed up with eight batches, then
measured 31 batches of 64 decisions. Reported latencies are per-decision
batch averages at p50 and p95. The timings start after input read and end
before output serialization. They include the deterministic precheck and
both the model and native codec checks on admitted samples.

| Sample | Bytes | Native baseline p50 / p95 (ms) | Native policy p50 / p95 (ms) | Chrome WASM baseline p50 / p95 (ms) | Chrome WASM policy p50 / p95 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| UTF-8 prefix | 768 | 0.055 / 0.388 | 0.050 / 0.133 | 0.047 / 0.078 | 0.035 / 0.062 |
| Windows-1250 prefix | 768 | 0.027 / 0.040 | 0.048 / 0.065 | 0.035 / 0.064 | 0.061 / 0.066 |
| Mac Central European, complete | 1,024 | 0.037 / 0.063 | 0.071 / 0.082 | 0.047 / 0.106 | 0.091 / 0.113 |
| Windows-1250 at the sample limit | 65,536 | 2.899 / 4.771 | 5.818 / 6.403 | 3.011 / 3.361 | 4.906 / 5.207 |
| Headerless raster at the sample limit | 65,536 | 2.234 / 3.832 | 4.432 / 5.047 | 2.989 / 3.433 | 4.141 / 4.641 |

The UTF-8 sample follows the deterministic path in both builds. The policy
added encoding suggestions for the two Windows-1250 samples and abstained
on the Mac and raster samples. Native and WASM produced the same suggestion
counts. The Rust allocator recorded zero allocation and reallocation requests
and zero requested heap bytes in every measured batch. This count covers the
detector calls. Browser startup, module instantiation, input storage, and
measurement output were prepared separately.

| Release benchmark artifact | Baseline bytes | Policy bytes | Delta bytes |
| --- | ---: | ---: | ---: |
| macOS arm64 executable | 2,413,824 | 2,518,208 | +104,384 |
| `wasm32-unknown-unknown` module | 1,860,612 | 1,962,760 | +102,148 |

These are standalone benchmark artifacts built with the same toolchain and
profile. The largest observed p95 was 6.403 ms. A 64 KiB scan has a visible
cost compared with a short sample. Editor integration must reuse existing
sample bounds and cache results by document revision and selection.

Use the v3 calibration directories generated by the encoding experiment for
`documents` and `binary`. Set `chrome` to the Chrome executable and create a
fresh artifact directory `out`. Build both variants from the same checkout.

```sh
manifest=experiments/encoding-detection/rust-detectors/Cargo.toml
target="${CARGO_TARGET_DIR:-experiments/encoding-detection/rust-detectors/target}"
for variant in baseline policy; do
  features=measure
  if [ "$variant" = policy ]; then features=measure,policy; fi
  cargo build --manifest-path "$manifest" --locked --release \
    --features "$features" --bin measure-detection
  cp "$target/release/measure-detection" "$out/native-$variant"
  cargo build --manifest-path "$manifest" --locked --release \
    --features "$features" --target wasm32-unknown-unknown --lib
  cp "$target/wasm32-unknown-unknown/release/hiewbie_detection_probe.wasm" "$out/$variant.wasm"
done

sample="$documents/gutenberg-68828-windows-1250-long-prefix.bin"
"$out/native-baseline" prefix < "$sample"
"$out/native-policy" prefix < "$sample"
node experiments/encoding-detection/measure_browser.mjs \
  "$chrome" "$out/baseline.wasm" "$out/policy.wasm" "$sample" prefix
```

For UTF-8 use `gutenberg-68828-utf-8-long-prefix.bin` in `documents` with
`prefix`. For Mac Central European use
`gutenberg-16843-mac-centraleurope-excerpt.bin` with `eof`. The two large
`prefix` inputs repeat `gutenberg-68828-windows-1250-excerpt.bin` from
`documents` and `binary-calibration-raster-index-complete.bin` from `binary`,
respectively, truncating each repeated sequence at 65,536 bytes.

## Reproduction

```sh
cargo run --release --locked -p hiewbie-core --example encoding_bench > encoding-bench.json
cargo build --release --locked -p hiewbie
cargo build --release --locked -p hiewbie-web --target wasm32-unknown-unknown
```

Compare exact file sizes and hashes against a separate checkout of the baseline
commit with the same toolchain, target, profile, and dependency lockfile. Do not
compare a debug build against a release build or combine a WASM compile result
with native runtime evidence.
