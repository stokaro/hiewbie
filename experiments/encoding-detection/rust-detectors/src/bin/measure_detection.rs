use std::io::{self, Read};
use std::time::Instant;

use hiewbie_detection_probe::{MAX_SAMPLE_BYTES, measure};
use serde_json::json;

const REPETITIONS: u32 = 64;
const BATCHES: usize = 31;

fn main() -> io::Result<()> {
    let complete = match std::env::args().nth(1).as_deref() {
        Some("eof") => true,
        Some("prefix") => false,
        _ => return Err(io::Error::other("usage: measure-detection eof|prefix")),
    };
    let mut sample = Vec::new();
    io::stdin()
        .take((MAX_SAMPLE_BYTES + 1) as u64)
        .read_to_end(&mut sample)?;
    if sample.len() > MAX_SAMPLE_BYTES {
        return Err(io::Error::other("sample exceeds 64 KiB"));
    }
    for _ in 0..8 {
        measure::batch(&sample, complete, REPETITIONS);
    }
    let mut times = [0; BATCHES];
    let mut suggestions = 0;
    let mut allocations = 0;
    let mut bytes = 0;
    for time in &mut times {
        let start = Instant::now();
        let outcome = measure::batch(&sample, complete, REPETITIONS);
        *time = start.elapsed().as_nanos() / u128::from(REPETITIONS);
        suggestions += outcome.suggestions;
        allocations += outcome.allocations;
        bytes += outcome.bytes;
    }
    times.sort_unstable();
    println!(
        "{}",
        json!({
            "p50_ns": times[BATCHES.div_ceil(2) - 1],
            "p95_ns": times[(BATCHES * 95).div_ceil(100) - 1],
            "invocations": BATCHES * REPETITIONS as usize,
            "suggestions": suggestions,
            "allocations": allocations,
            "bytes_requested": bytes,
        })
    );
    Ok(())
}
