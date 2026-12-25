//! The view of the microcode plugin: a page of records as report rows.

use std::fmt::Write;

use crate::decode::{Part, Status, Target};
use crate::node::Result;
use crate::profile::Profile;

/// Records of one report. A full 8086 control store has two pages.
pub const PAGE: u64 = 256;
/// Characters of a row that the editor accepts.
const MAX_ROW: usize = 120;
/// What stands behind a row that is cut.
const CUT: &str = "...";

/// The bytes under the control words.
pub trait Source {
    fn len(&self) -> u64;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Fill `to` from `offset`.
    ///
    /// # Errors
    ///
    /// Why the bytes cannot be read.
    fn read(&mut self, offset: u64, to: &mut [u8]) -> Result<()>;
}

/// A stream of records that starts at `origin` and ends with the document.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stream {
    pub origin: u64,
    /// Bytes of the document.
    pub end: u64,
    pub stride: u64,
}

impl Stream {
    #[must_use]
    pub fn new(profile: &Profile, source: &impl Source, origin: u64) -> Self {
        Self {
            origin,
            end: source.len(),
            stride: profile.stride() as u64,
        }
    }

    /// Records, with an incomplete one at the end.
    #[must_use]
    pub const fn records(self) -> u64 {
        self.end.saturating_sub(self.origin).div_ceil(self.stride)
    }

    /// The first record of the page after the one that starts at `first`, or of
    /// the last page.
    #[must_use]
    pub fn next_page(self, first: u64) -> u64 {
        let last = self.records().saturating_sub(1) / PAGE * PAGE;
        first.saturating_add(PAGE).min(last)
    }

    /// Where a complete record is.
    fn complete(self, record: u64) -> Option<u64> {
        let offset = record.checked_mul(self.stride)?.checked_add(self.origin)?;
        (offset.checked_add(self.stride)? <= self.end).then_some(offset)
    }
}

/// The report for the page that has the record `first`.
///
/// # Errors
///
/// Why the bytes cannot be read.
pub fn page(
    profile: &Profile,
    source: &mut impl Source,
    origin: u64,
    first: u64,
) -> Result<String> {
    let stream = Stream::new(profile, source, origin);
    let records = stream.records();
    let mut out = String::new();
    row(
        &mut out,
        &format!("{} ({} {})", profile.name, profile.id, profile.revision),
    );
    if records == 0 {
        row(&mut out, "There are no bytes from the cursor on");
        let _ = writeln!(out, "M No records");
        return Ok(out);
    }
    let first = first.min(records - 1) / PAGE * PAGE;
    let last = (first + PAGE).min(records) - 1;
    row(
        &mut out,
        &format!(
            "Record 0 is at offset {origin:X}h, {} {} each, {} bits",
            stream.stride,
            if stream.stride == 1 { "byte" } else { "bytes" },
            profile.layout.bits
        ),
    );
    let from = origin + first * stream.stride;
    let length = (stream.end - from).min(PAGE * stream.stride);
    let mut bytes = vec![0; usize::try_from(length).unwrap_or(0)];
    source.read(from, &mut bytes)?;
    let digits = last.to_string().len();
    let hex_width = profile.stride() * 3 - 1;
    for (number, bytes) in (first..).zip(bytes.chunks(profile.stride())) {
        let Some(record) = profile.decode(number, bytes) else {
            break;
        };
        let mut head = format!("{number:>digits$}  ");
        if let Some(width) = profile.address_digits() {
            match record.address {
                Some(address) => _ = write!(head, "{address:0width$X}  "),
                None => _ = write!(head, "{:width$}  ", "-"),
            }
        }
        let hex: Vec<_> = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
        let _ = write!(head, "{:hex_width$}  ", hex.join(" "));
        let (text, parts) = record.text();
        let offset = origin + number * stream.stride;
        let _ = writeln!(
            out,
            "G {offset} {} {}",
            record.length,
            clipped(&format!("{head}{text}"))
        );
        if record.status != Status::Decoded {
            let _ = writeln!(out, "S {} {} dim", head.len(), text.len().min(MAX_ROW));
            continue;
        }
        links(
            &mut out,
            stream,
            (offset, record.length),
            (head.len(), head.len() + text.len()),
            &parts,
        );
    }
    let _ = writeln!(out, "M {}", summary(first, last, records));
    if last + 1 == records {
        let _ = writeln!(out, "U F5 This is the last page");
    }
    if first == 0 {
        let _ = writeln!(out, "U F6 This is the first page");
    }
    Ok(out)
}

/// The row goes to its own bytes, except for the operands with a target. The
/// text of the operations is at `head..end` of the row.
fn links(
    out: &mut String,
    stream: Stream,
    (offset, length): (u64, usize),
    (head, end): (usize, usize),
    parts: &[Part],
) {
    let shown = if end <= MAX_ROW {
        end
    } else {
        MAX_ROW - CUT.len()
    };
    let found: Vec<_> = parts
        .iter()
        .filter_map(|part| {
            let Target { record, .. } = part.target?;
            let end = head + part.range.end;
            (end <= shown).then_some((head + part.range.start, end, stream.complete(record)?))
        })
        .collect();
    if found.is_empty() {
        return;
    }
    let mut at = 0;
    for (start, end, target) in found {
        if at < start {
            let _ = writeln!(out, "L {at} {} {offset} {length}", start - at);
        }
        let _ = writeln!(out, "L {start} {} {target} {}", end - start, stream.stride);
        at = end;
    }
    let end = end.min(MAX_ROW);
    if at < end {
        let _ = writeln!(out, "L {at} {} {offset} {length}", end - at);
    }
}

fn summary(first: u64, last: u64, records: u64) -> String {
    if last - first + 1 == records {
        format!(
            "{records} {}",
            if records == 1 { "record" } else { "records" }
        )
    } else {
        format!(
            "Records {first} to {last} of {records}, page {} of {}",
            first / PAGE + 1,
            records.div_ceil(PAGE)
        )
    }
}

fn row(out: &mut String, text: &str) {
    let _ = writeln!(out, "V {}", clipped(text));
}

/// The rows are ASCII, so a byte is a character.
fn clipped(text: &str) -> String {
    if text.len() <= MAX_ROW {
        return text.to_owned();
    }
    let mut end = MAX_ROW - CUT.len();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{CUT}", &text[..end])
}

/// A reason that a report can carry.
#[must_use]
pub fn refusal(reason: &str) -> String {
    let reason: String = reason
        .chars()
        .map(|c| if matches!(c, ' '..='~') { c } else { '?' })
        .collect();
    format!("X {}\n", clipped(&reason))
}
