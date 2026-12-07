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

Allocation counts were **not instrumented**. No unsafe global allocator was
introduced solely for measurement. The callback path has inline decoded text and
bounded pending state, but this design fact is not a measured allocation count.
WASM CPU/allocation timing and native macOS/Windows/FreeBSD measurements remain
separate qualification work. The native/WASM artifact-size comparison below is
build evidence only.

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
