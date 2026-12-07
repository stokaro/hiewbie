//! Reproducible, dependency-free native encoding throughput probe.
//! Run: cargo run --release --locked -p hiewbie-core --example encoding_bench

use std::{cell::Cell, hint::black_box, io, rc::Rc, time::Instant};

use hiewbie_core::encoding::{self, Decoder, EncodingId, MAX_DECODE_UNITS};
use hiewbie_core::{ByteSource, Document, FileOffset, MemorySource};
use serde_json::{Value, json};

const ROUNDS: usize = 21;

fn measure(bytes: usize, mut run: impl FnMut() -> u64) -> Value {
    black_box(run());
    let mut times = Vec::with_capacity(ROUNDS);
    let mut checksum = 0u64;
    for _ in 0..ROUNDS {
        let start = Instant::now();
        checksum = checksum.wrapping_add(black_box(run()));
        times.push(start.elapsed().as_nanos() as u64);
    }
    times.sort_unstable();
    let p50 = times[ROUNDS / 2];
    let p95 = times[(ROUNDS * 95).div_ceil(100) - 1];
    json!({
        "rounds": ROUNDS, "input_bytes": bytes, "p50_ns": p50, "p95_ns": p95,
        "p50_mib_per_second": (bytes as f64 / 1_048_576.0) / (p50 as f64 / 1_000_000_000.0),
        "checksum": checksum,
        "allocation_count": null,
    })
}

fn stream_checksum(id: EncodingId, bytes: &[u8]) -> u64 {
    let mut decoder = Decoder::new(id, 0);
    let mut checksum = 0u64;
    let mut offset = 0;
    while offset < bytes.len() {
        let end = (offset + 4096).min(bytes.len());
        let progress = decoder
            .feed_with(
                black_box(&bytes[offset..end]),
                end == bytes.len(),
                MAX_DECODE_UNITS,
                |unit| {
                    checksum = checksum.wrapping_add(unit.source.end - unit.source.start);
                    for character in unit.text.chars() {
                        checksum = checksum.wrapping_add(u64::from(u32::from(character)));
                    }
                },
            )
            .expect("generated benchmark input");
        assert!(progress.consumed != 0);
        offset += progress.consumed;
    }
    checksum
}

struct RepeatingSource {
    pattern: Vec<u8>,
    reads: Rc<Cell<u64>>,
}

impl ByteSource for RepeatingSource {
    fn len(&self) -> u64 {
        1u64 << 40
    }

    fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<usize> {
        let available = self
            .len()
            .checked_sub(offset.get())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "past synthetic source"))?;
        let count = output.len().min(available.min(usize::MAX as u64) as usize);
        let mut position = 0;
        let mut source = (offset.get() % self.pattern.len() as u64) as usize;
        while position < count {
            let length = (count - position).min(self.pattern.len() - source);
            output[position..position + length]
                .copy_from_slice(&self.pattern[source..source + length]);
            position += length;
            source = 0;
        }
        self.reads.set(self.reads.get() + count as u64);
        Ok(count)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut results = Vec::new();
    let legacy_bytes: Vec<u8> = (0..256 * 512).map(|index| (index % 256) as u8).collect();
    for name in ["cp437", "cp866"] {
        let id = encoding::resolve(name).unwrap();
        let original = if name == "cp437" {
            measure(legacy_bytes.len(), || {
                black_box(&legacy_bytes).iter().fold(0u64, |sum, &byte| {
                    sum.wrapping_add(u64::from(u32::from(hiewbie_core::codepage::cp437(byte))))
                })
            })
        } else {
            measure(legacy_bytes.len(), || {
                black_box(&legacy_bytes).iter().fold(0u64, |sum, &byte| {
                    sum.wrapping_add(u64::from(u32::from(hiewbie_core::codepage::cp866(byte))))
                })
            })
        };
        results.push(json!({"encoding":name, "operation":"original-single-byte-lookup", "measurement":original}));
        results.push(json!({"encoding":name, "operation":"native-single-byte-lookup", "measurement":measure(legacy_bytes.len(), || {
            black_box(&legacy_bytes).iter().fold(0u64,|sum, &byte| sum.wrapping_add(u64::from(u32::from(encoding::decode_byte(id, byte).unwrap()))))
        })}));
    }
    for (name, sample) in [
        ("cp437", "Hello éÄÖ £╬\r\n"),
        ("cp866", "Привет мир 123\r\n"),
        ("windows-1251", "Привет мир 123\r\n"),
        ("ibm037", "HELLO WORLD 123\r\n"),
        ("utf-8", "Hello Привет 日本語 😀\r\n"),
        ("utf-16le", "Hello Привет 日本語 😀\r\n"),
        ("utf-32le", "Hello Привет 日本語 😀\r\n"),
        ("windows-932", "日本語 ABC\r\n"),
        ("euc-jp", "日本語 ABC\r\n"),
        ("windows-949", "한국어 ABC\r\n"),
        ("big5", "中文 ABC\r\n"),
        ("whatwg-gb18030-2022", "中文 ABC😀\r\n"),
        ("whatwg-iso-2022-jp", "日本語 ABC\r\n"),
    ] {
        let id = encoding::resolve(name).unwrap();
        let text = sample.repeat(4096);
        let bytes = encoding::encode(id, &text)?;
        results.push(json!({"encoding":name, "operation":"stream-decode-with-source-spans", "chunk_bytes":4096,
            "measurement":measure(bytes.len(), || stream_checksum(id, &bytes))}));
        results.push(json!({"encoding":name, "operation":"strict-encode", "measurement":measure(text.len(), || {
            let encoded = encoding::encode(id, black_box(&text)).expect("generated benchmark text");
            encoded.iter().fold(0u64, |sum, &byte| sum.wrapping_add(u64::from(byte)))
        })}));
        let mut document = Document::new(MemorySource::new(bytes.clone()));
        let offset = bytes.len() as u64 / 2;
        results.push(json!({"encoding":name, "operation":"seek-midpoint-bounded-reconstruction", "source_offset":offset,
            "measurement":measure(0, || {
                black_box(encoding::decoder_at(&mut document,id,offset).expect("benchmark stream has regular reset boundaries")).offset()
            })}));
        let reads = Rc::new(Cell::new(0u64));
        let mut sparse = Document::new(RepeatingSource {
            pattern: encoding::encode(id, sample)?,
            reads: reads.clone(),
        });
        let offset = (1u64 << 40) - 4096;
        let mut maximum_read = 0;
        let measurement = measure(0, || {
            reads.set(0);
            let checkpoint =
                encoding::decoder_at(&mut sparse, id, offset).expect("periodic synthetic source");
            maximum_read = maximum_read.max(reads.get());
            black_box(checkpoint).offset()
        });
        assert!(maximum_read <= encoding::MAX_SEEK_BYTES as u64);
        results.push(json!({"encoding":name, "operation":"seek-near-one-tib", "source_offset":offset,
            "source_length":1u64<<40, "maximum_source_bytes_read":maximum_read, "measurement":measurement}));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "schema_version":1,
            "benchmark":"native-encoding-v1",
            "profile":"release (workspace thin LTO, one codegen unit)",
            "architecture":std::env::consts::ARCH,
            "os":std::env::consts::OS,
            "input":"independently authored multilingual strings repeated4096times; all256bytes for original SBCS comparison",
            "allocation_measurement":"not instrumented; no unsafe global allocator added; decoder callback retains no unit vector",
            "timing_scope":"CPU plus allocator cost in process; no filesystem I/O in measurements; strict encode counts UTF-8 input bytes",
            "results":results,
        }))?
    );
    Ok(())
}
