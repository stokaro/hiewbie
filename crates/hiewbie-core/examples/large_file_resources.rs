//! Reproducible source-read budgets for opening, browsing, and one search step.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use hiewbie_core::{
    ByteSource, Document, FileOffset, MAX_READ_BYTES, SearchProgress, SearchRequest, SearchStream,
};
use serde_json::{Value, json};

const SMALL_LENGTH: u64 = 64 * 1024 * 1024;
const LARGE_LENGTH: u64 = 8 * 1024 * 1024 * 1024;
const SEARCH_STEP_BYTES: usize = 128 * 1024;

#[derive(Debug, Default)]
struct Counters {
    calls: AtomicU64,
    bytes: AtomicU64,
}

#[derive(Debug)]
struct CountedZeroSource {
    len: u64,
    counters: Arc<Counters>,
}

impl ByteSource for CountedZeroSource {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        if offset.get() > self.len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "offset exceeds synthetic source",
            ));
        }
        let remaining = usize::try_from(self.len - offset.get()).unwrap_or(usize::MAX);
        let count = out.len().min(remaining);
        out[..count].fill(0);
        self.counters.calls.fetch_add(1, Ordering::Relaxed);
        self.counters
            .bytes
            .fetch_add(count as u64, Ordering::Relaxed);
        Ok(count)
    }
}

fn snapshot(counters: &Counters) -> (u64, u64) {
    (
        counters.calls.load(Ordering::Relaxed),
        counters.bytes.load(Ordering::Relaxed),
    )
}

fn measure(length: u64) -> Result<Value, Box<dyn std::error::Error>> {
    let counters = Arc::new(Counters::default());
    let opened = Instant::now();
    let mut document = Document::new(CountedZeroSource {
        len: length,
        counters: Arc::clone(&counters),
    });
    let open_microseconds = opened.elapsed().as_micros();
    let after_open = snapshot(&counters);

    let browsed = Instant::now();
    let mut first = [0_u8; MAX_READ_BYTES];
    let mut last = [0_u8; MAX_READ_BYTES];
    document.read_at(FileOffset::new(0), &mut first)?;
    document.read_at(FileOffset::new(length - MAX_READ_BYTES as u64), &mut last)?;
    let browse_microseconds = browsed.elapsed().as_micros();
    let after_browse = snapshot(&counters);

    let request = SearchRequest::bytes(vec![0xff; 8])?;
    let mut search = SearchStream::new(request, document.len(), document.generation());
    let searched = Instant::now();
    let progress = search.step(&mut document, SEARCH_STEP_BYTES)?;
    let search_microseconds = searched.elapsed().as_micros();
    let after_search = snapshot(&counters);

    Ok(json!({
        "logical_bytes": length,
        "open": {
            "microseconds": open_microseconds,
            "source_calls": after_open.0,
            "source_bytes": after_open.1,
        },
        "browse_first_and_last_viewports": {
            "microseconds": browse_microseconds,
            "source_calls": after_browse.0 - after_open.0,
            "source_bytes": after_browse.1 - after_open.1,
        },
        "one_search_step": {
            "microseconds": search_microseconds,
            "source_calls": after_search.0 - after_browse.0,
            "source_bytes": after_search.1 - after_browse.1,
            "progress": match progress {
                SearchProgress::Pending { .. } => "pending",
                SearchProgress::Found(_) => "found",
                SearchProgress::NotFound => "not-found",
                SearchProgress::DifferentByteMiss { .. } => "different-byte-miss",
            },
        },
    }))
}

fn metric<'a>(value: &'a Value, section: &str, name: &str) -> u64 {
    value[section][name]
        .as_u64()
        .unwrap_or_else(|| panic!("missing numeric {section}.{name}"))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let small = measure(SMALL_LENGTH)?;
    let large = measure(LARGE_LENGTH)?;
    let browse_limit = (2 * MAX_READ_BYTES) as u64;
    let search_limit = SEARCH_STEP_BYTES as u64;

    for measurement in [&small, &large] {
        if metric(measurement, "open", "source_bytes") != 0 {
            return Err("opening a document read source bytes".into());
        }
        if metric(
            measurement,
            "browse_first_and_last_viewports",
            "source_bytes",
        ) > browse_limit
        {
            return Err("browsing exceeded the fixed source-byte budget".into());
        }
        if metric(measurement, "one_search_step", "source_bytes") > search_limit {
            return Err("one cancellable search step exceeded its source-byte budget".into());
        }
    }
    if metric(&small, "browse_first_and_last_viewports", "source_bytes")
        != metric(&large, "browse_first_and_last_viewports", "source_bytes")
    {
        return Err("browse work grew with the logical source length".into());
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "schema": 1,
            "kind": "instrumented-source-budget",
            "budgets": {
                "open_source_bytes": 0,
                "browse_source_bytes": browse_limit,
                "search_step_source_bytes": search_limit,
            },
            "small": small,
            "large": large,
            "passed": true,
        }))?
    );
    Ok(())
}
