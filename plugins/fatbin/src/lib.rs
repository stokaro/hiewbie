//! A fatbin index over HXE document ranges. No magic search in an enclosing file.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod codec;
#[cfg(target_arch = "wasm32")]
mod guest;
mod records;
#[cfg(test)]
mod tests;

use hiewbie_document_view::{Index, Source, Span};
use records::Entry;

const MAGIC: [u8; 4] = 0xba55_ed50_u32.to_le_bytes();
const MAX_SECTIONS: usize = 128;
const MAX_RECORDS: usize = 2048;
const MAX_STEPS: usize = 4096;
const MAX_HEADER: u64 = 4096;
const HELP: &str = "Enter stored bytes  x extract  n/p page";

#[derive(Default)]
struct Catalog {
    view: Index,
    entries: Vec<(usize, Entry)>,
    steps: usize,
}

fn index(doc: &impl Source, facts: &str) -> Catalog {
    let mut list = Catalog::default();
    doc.progress("Checking CUDA container ranges");
    let file = doc.document();
    if file.slice(0, 4).and_then(|r| doc.bytes(r, 4)).as_deref() == Some(&MAGIC) {
        list.container(doc, file);
    } else if facts
        .lines()
        .any(|s| matches!(s, "format ELF32" | "format ELF64"))
    {
        match sections(file, facts) {
            Ok(ranges) => {
                for (range, wrapper) in ranges {
                    if wrapper {
                        list.view
                            .row(Some(range), ".nvFatBinSegment  registration data only");
                    } else {
                        list.container(doc, range);
                    }
                }
            }
            Err(reason) => list.view.note(reason),
        }
    }
    if list.view.rows.is_empty() {
        list.view
            .note("No CUDA fatbin or file-backed .nv_fatbin section");
    }
    list.view.message = HELP.into();
    list
}

/// The ELF host owns section names and ranges. Reject ambiguous aliases before
/// displaying any member, including aliases with the registration wrapper.
fn sections(file: Span, facts: &str) -> Result<Vec<(Span, bool)>, &'static str> {
    let mut ranges = Vec::new();
    for row in facts.lines().filter_map(|s| s.strip_prefix("section ")) {
        let mut fields = row.splitn(5, ' ');
        let offset = fields.next().and_then(|s| s.parse::<u64>().ok());
        let length = fields.next().and_then(|s| s.parse::<u64>().ok());
        let _address = fields.next();
        let size = fields.next().and_then(|s| s.parse::<u64>().ok());
        let wrapper = match fields.next() {
            Some(".nvFatBinSegment") => true,
            Some(".nv_fatbin") => false,
            _ => continue,
        };
        if ranges.len() >= MAX_SECTIONS {
            return Err("Too many CUDA sections");
        }
        let Some(range) = offset.zip(length).and_then(|(at, len)| file.slice(at, len)) else {
            return Err("CUDA section is not file-backed");
        };
        if size != length || !range.offset.is_multiple_of(8) {
            return Err("Invalid CUDA section size or alignment");
        }
        ranges.push((range, wrapper));
    }
    ranges.sort_unstable_by_key(|(span, _)| span.offset);
    if ranges.windows(2).any(|pair| {
        let first = pair[0].0;
        first.len > pair[1].0.offset - first.offset
    }) {
        return Err("Overlapping CUDA sections");
    }
    Ok(ranges)
}

impl Catalog {
    // All steps consume a header, a member or eight bytes of padding.
    fn step(&mut self) -> bool {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            self.view.note("Container work limit reached");
            return false;
        }
        true
    }

    fn container(&mut self, doc: &impl Source, area: Span) {
        let mut pos = 0;
        while pos < area.len && self.step() {
            let Some(prefix) = area.slice(pos, 8).and_then(|s| doc.bytes(s, 8)) else {
                self.remainder(area, pos, "Incomplete CUDA header");
                return;
            };
            if prefix == [0; 8] {
                pos += 8;
                continue;
            }
            if prefix[..4] != MAGIC {
                self.remainder(area, pos, "Missing CUDA fatbin signature");
                return;
            }
            let size = area.slice(pos + 8, 8).and_then(|r| doc.bytes(r, 8));
            let version = u16::from_le_bytes([prefix[4], prefix[5]]);
            let head = u64::from(u16::from_le_bytes([prefix[6], prefix[7]]));
            let data = size.and_then(|b| b.try_into().ok()).map(u64::from_le_bytes);
            let Some(record) = data
                .and_then(|n| head.checked_add(n))
                .and_then(|len| area.slice(pos, len))
                .filter(|s| head >= 16 && head.is_multiple_of(8) && s.len.is_multiple_of(8))
            else {
                self.remainder(area, pos, "Invalid fatbin header or size");
                return;
            };
            if version != 1 || head != 16 {
                self.view.row(
                    Some(record),
                    &format!("Unknown fatbin version {version} or header size {head}"),
                );
            } else if record.len == head {
                self.view.row(Some(record), "Empty CUDA fatbin");
            } else {
                self.entries_in(doc, record, head);
            }
            pos += record.len;
        }
    }

    fn remainder(&mut self, area: Span, pos: u64, message: &str) {
        self.view.row(area.slice(pos, area.len - pos), message);
    }

    fn entries_in(&mut self, doc: &impl Source, record: Span, mut pos: u64) {
        while pos < record.len && self.step() {
            if self.entries.len() >= MAX_RECORDS {
                self.remainder(record, pos, "Image limit reached");
                return;
            }
            let Some(raw) = record
                .slice(pos, (record.len - pos).min(64))
                .and_then(|s| doc.bytes(s, 64))
            else {
                self.remainder(record, pos, "Cannot read CUDA image header");
                return;
            };
            let Some((entry, advance)) = Entry::parse(record, pos, &raw) else {
                self.remainder(record, pos, "Invalid image size or alignment");
                return;
            };
            self.entries.push((self.view.rows.len(), entry));
            self.view.row(Some(entry.storage), &entry.describe());
            pos += advance;
        }
    }
}
