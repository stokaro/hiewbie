# Decoder checkpoint benchmark

This standalone experiment links the shared hiewbie core in native and Chrome
WebAssembly builds. Its optional allocation counter wraps the system allocator.
It does not change or ship in the editor. Its isolated unsafe code is limited to
allocation forwarding, native clock reads, and WebAssembly export attributes.

The generated source reports 1 TiB and holds no content buffer. Periodic samples
seek 512 locations above 4 GiB or near 1 TiB. Each period contains a known reset.
The warm run replays the final 128 of the same access order after population,
so all those entries fit inside the 256-entry cache. Continuous samples seek 96
positions beyond an 8 MiB context with no nearby reset. Their warm run repeats
all 96 indexed positions. Cases use deterministic ascending and permuted orders.

The case number is a bit mask. Bit 0 selects ISO-2022-JP instead of Shift JIS,
bit 1 selects permuted access, bit 2 selects warm access, and bit 3 selects the
continuous fixture. The `metrics` array contains source bytes, source reads,
maximum bytes read by a single operation step, steps, successful allocation
calls, heap bytes retained until the document is dropped, additional peak heap
bytes above the phase baseline, order checksum, and seek count, in that order.

Settings match the repository release profile. The native executable measures
elapsed and thread CPU nanoseconds. Browser elapsed timing uses `performance.now`.
Renderer task CPU uses the Chrome DevTools thread clock delta and includes the
boundary of the DevTools task dispatch. Both timings include dropping the
document once at the end of each batch. Document creation and the population of
the warm cache take place before timing. Allocator counts and heap bytes measure
requested Rust allocation sizes, excluding external VM and OS allocator overhead.
The measurements do not measure terminal painting or browser DOM rendering.

Run from this directory on a Unix host. Set `CARGO_TARGET_DIR` to the desired
absolute build-cache path and `CHROME_EXECUTABLE` to a local Chrome binary.

```sh
cargo build --locked --offline --release
for round in $(seq 0 6); do
  for index in $(seq 0 15); do
    case_number=$(((round * 11 + index) % 16))
    "$CARGO_TARGET_DIR/release/hiewbie-decoder-index-measure" "$case_number"
  done
done > native.jsonl
cargo build --locked --offline --release --lib --target wasm32-unknown-unknown
node chrome.mjs \
  "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/hiewbie_decoder_index_measure.wasm" \
  "$CHROME_EXECUTABLE" > browser.json
python3 summarize.py native.jsonl browser.json
```

## Single-byte decoder baseline

The lookup experiment measures the legacy CP437 and CP866 scalar functions,
the native catalog lookup, and the native streaming decoder. It compares all
three on the same deterministic 64 KiB and 512 KiB inputs. The input cycles
through `20..7E` and `80..9F` in hexadecimal. Setup checks that the legacy and
catalog mappings agree for each byte. The streaming run also checks the
physical span of every decoded unit in 4 KiB input chunks. Input allocation is
outside the measured phase. The native runner snapshots counters before
allocating its report. The summary checks output checksums, consumed bytes, and
the allocation-free path across all variants. It reports median and p95 thread
CPU time, allocation requests, and additional peak requested heap bytes.

After both release builds above, run the lookup cases from this directory.

```sh
bench="$CARGO_TARGET_DIR/release/hiewbie-decoder-index-measure"
for case_number in $(seq 0 11); do
  "$bench" --lookup "$case_number" >/dev/null
done
for round in $(seq 0 20); do
  for index in $(seq 0 11); do
    case_number=$(((round * 11 + index) % 12))
    "$bench" --lookup "$case_number"
  done
done > lookup-native.jsonl
node chrome.mjs \
  "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/hiewbie_decoder_index_measure.wasm" \
  "$CHROME_EXECUTABLE" --lookup > lookup-browser.json
python3 summarize.py lookup-native.jsonl lookup-browser.json --lookup
```
