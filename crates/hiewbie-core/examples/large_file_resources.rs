//! Reproducible source-read budgets for browsing, Decode, analysis and search.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use hiewbie_core::{
    ByteSource, Command, Document, Editor, FileOffset, MAX_READ_BYTES, SearchProgress,
    SearchRequest, SearchStream, ViewMode,
};
use serde_json::{Value, json};

const SMALL_LENGTH: u64 = 64 * 1024 * 1024;
const LARGE_LENGTH: u64 = 8 * 1024 * 1024 * 1024;
const SEARCH_STEP_BYTES: usize = 128 * 1024;

#[derive(Debug, Default)]
struct Counters {
    calls: AtomicU64,
    bytes: AtomicU64,
    first: AtomicU64,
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
        self.counters
            .first
            .fetch_min(offset.get(), Ordering::Relaxed);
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

const ROWS: usize = 23;
const TALL_ROWS: usize = 33;
const INSTRUCTION_BYTES: usize = 15;
const CALLS_PER_ROW: usize = INSTRUCTION_BYTES + 2;

fn read_delta(counters: &Counters, before: (u64, u64)) -> Value {
    let (calls, bytes) = snapshot(counters);
    json!({"source_calls": calls - before.0, "source_bytes": bytes - before.1})
}

// Keep the parser and the background reference step out of the viewport total.
// Both probes run on the same logical source as the byte-search benchmark.
fn measure_analysis(
    document: Document<CountedZeroSource>,
    counters: &Counters,
) -> Result<Value, Box<dyn std::error::Error>> {
    let end = document.len() - 1;
    let before = snapshot(counters);
    let mut editor = Editor::new(document, true).with_hiew_x86_decode();
    editor.refresh_analysis();
    let parser = read_delta(counters, before);
    let mut frames = Vec::new();
    for (name, command, rows) in [
        ("enter", Command::SetMode(ViewMode::Code), ROWS),
        ("goto", Command::Goto(FileOffset::new(end)), ROWS),
        ("page_up", Command::MoveCode(-(ROWS as i32)), ROWS),
        ("page_down", Command::MoveCode(ROWS as i32), ROWS),
        ("resize", Command::Goto(FileOffset::new(end)), TALL_ROWS),
        ("up", Command::MoveCode(-1), TALL_ROWS),
        ("down", Command::MoveCode(1), TALL_ROWS),
        ("up", Command::MoveCode(-1), TALL_ROWS),
        ("down", Command::MoveCode(1), TALL_ROWS),
    ] {
        let start = snapshot(counters);
        let timer = Instant::now();
        editor.dispatch(command)?;
        let target = editor.cursor();
        let before_context = snapshot(counters);
        counters.first.store(u64::MAX, Ordering::Relaxed);
        let top = editor
            .code_context_origin(rows / 2, rows)?
            .ok_or("expected x86 Decode")?;
        let first = counters.first.load(Ordering::Relaxed);
        let lookbehind = target.get().saturating_sub(first);
        let context = read_delta(counters, before_context);
        let before_frame = snapshot(counters);
        let window = editor.code_viewport(top, rows)?;
        let elapsed = timer.elapsed().as_micros();
        let frame = read_delta(counters, before_frame);
        let total = read_delta(counters, start);
        if window.is_empty()
            || window.len() > rows
            || !window.iter().any(|row| {
                row.offset <= target
                    && target.get() - row.offset.get() < row.instruction.length as u64
            })
        {
            return Err(format!("{name}: viewport lost the selected instruction").into());
        }
        let max_calls = (rows * CALLS_PER_ROW) as u64;
        if lookbehind > (rows * INSTRUCTION_BYTES) as u64
            || context["source_calls"].as_u64().unwrap() > (rows * INSTRUCTION_BYTES) as u64
            || frame["source_calls"].as_u64().unwrap() > rows as u64
            || total["source_calls"].as_u64().unwrap() > max_calls
            || total["source_bytes"].as_u64().unwrap() > max_calls * INSTRUCTION_BYTES as u64
        {
            return Err(format!("{name}: exceeded Decode budget at {rows} rows: {total}").into());
        }
        frames.push(json!({
            "event": name, "rows": rows, "microseconds": elapsed,
            "distance_to_eof": end - target.get(), "lookbehind_bytes": lookbehind,
            "context": context, "viewport": frame, "total": total,
        }));
    }

    let before = snapshot(counters);
    editor.dispatch(Command::FindReferences)?;
    if !matches!(
        editor.scan_search(SEARCH_STEP_BYTES)?,
        Some(SearchProgress::Pending { .. })
    ) {
        return Err("reference scan should publish progress before reaching EOF".into());
    }
    let references = read_delta(counters, before);
    editor.cancel_search();
    if editor.is_searching() || editor.accept_search_result()?.is_some() {
        return Err("canceled reference step published a result".into());
    }
    Ok(json!({
        "parser": parser,
        "decode": frames,
        "reference_step": references,
    }))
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
        "analysis": measure_analysis(document, &counters)?,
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
                SearchProgress::Counted(_) => "counted",
                SearchProgress::DifferentByteMiss { .. } => "different-byte-miss",
            },
        },
    }))
}

fn metric(value: &Value, section: &str, name: &str) -> u64 {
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
        let analysis = &measurement["analysis"];
        for (stage, limit) in [
            ("parser", MAX_READ_BYTES as u64),
            ("reference_step", search_limit),
        ] {
            if !(1..=limit).contains(&metric(analysis, stage, "source_bytes")) {
                return Err(format!("{stage} is empty or exceeded {limit} bytes").into());
            }
        }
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

    for stage in ["parser", "reference_step"] {
        if small["analysis"][stage] != large["analysis"][stage] {
            return Err(format!("{stage} work changed with logical source length").into());
        }
    }
    let frames = |value: &Value| value["analysis"]["decode"].as_array().unwrap().len();
    if frames(&small) == 0 || frames(&small) != frames(&large) {
        return Err("missing Decode samples".into());
    }
    for i in 0..frames(&small) {
        for field in [
            "event",
            "rows",
            "lookbehind_bytes",
            "context",
            "viewport",
            "total",
        ] {
            if small["analysis"]["decode"][i][field] != large["analysis"]["decode"][i][field] {
                return Err(format!("Decode frame {i} {field} changed with logical length").into());
            }
        }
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
                "parser_source_bytes": MAX_READ_BYTES,
                "reference_step_source_bytes": search_limit,
                "decode_lookbehind_bytes_per_row": INSTRUCTION_BYTES,
                "decode_calls_per_row": CALLS_PER_ROW,
                "decode_bytes_per_row": CALLS_PER_ROW * INSTRUCTION_BYTES,
            },
            "small": small,
            "large": large,
            "passed": true,
        }))?
    );
    Ok(())
}
