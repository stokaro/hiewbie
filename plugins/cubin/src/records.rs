use crate::sections::{RELA, STRTAB, SYMTAB, Section, dword, qword, section, word};
use hiewbie_document_view::{Index, Source, Span};
use std::collections::BTreeMap;

pub struct Symbol {
    pub index: usize,
    pub role: &'static str,
    pub name: String,
    pub record: Span,
    pub code: Option<Span>,
    pub len: u64,
    pub other: u8,
}

#[derive(Default)]
pub struct Budget {
    read: usize,
    records: usize,
}

impl Budget {
    fn table(
        &mut self,
        doc: &impl Source,
        section: &Section,
        max: usize,
    ) -> Option<(Span, Vec<u8>)> {
        let span = section.span?;
        let limit = max.min(2 * 1024 * 1024 - self.read);
        let bytes = doc.bytes(span, limit)?;
        self.read += bytes.len();
        Some((span, bytes))
    }

    fn record(&mut self) -> bool {
        self.records += 1;
        self.records <= 16384
    }
}

pub fn symbols(
    doc: &impl Source,
    sections: &[Section],
    kind: u16,
    budget: &mut Budget,
    view: &mut Index,
) -> BTreeMap<usize, Vec<Symbol>> {
    let mut groups = BTreeMap::new();
    for table in sections.iter().filter(|s| s.kind == SYMTAB) {
        if table.stride != 24 || !table.size.is_multiple_of(24) {
            view.note("Invalid ELF64 symbol stride");
            continue;
        }
        let Some((span, entries)) = budget.table(doc, table, 24 * 16384) else {
            view.note("Symbol table incomplete or over budget");
            continue;
        };
        let strings = section(sections, table.link)
            .filter(|s| s.kind == STRTAB)
            .and_then(|s| budget.table(doc, s, 1024 * 1024));
        for (index, entry) in entries.as_chunks::<24>().0.iter().enumerate() {
            if !budget.record() {
                view.note("Symbol and record limit reached");
                return groups;
            }
            if entry[4] & 15 != 2 {
                continue;
            } // STT_FUNC
            let Some(s) = section(sections, word(entry, 6) as usize).filter(|s| s.code()) else {
                continue;
            };
            let name = strings
                .as_ref()
                .and_then(|(_, data)| data.get(dword(entry, 0) as usize..))
                .and_then(symbol_name)
                .unwrap_or_else(|| format!("<unnamed #{index}>"));
            let Some(record) = span.slice((index * 24) as u64, 24) else {
                continue;
            };
            let len = qword(entry, 16);
            let value = qword(entry, 8);
            let start = if kind == 1 {
                Some(value)
            } else {
                value.checked_sub(s.address)
            };
            let code = start.and_then(|at| s.span?.slice(at, len));
            let other = entry[5];
            let role = match other & !3 {
                0x10 => "Kernel",
                0 => "Device function",
                _ => "Function",
            };
            groups.entry(s.index).or_insert_with(Vec::new).push(Symbol {
                name,
                index,
                record,
                code,
                len,
                role,
                other,
            });
        }
    }
    groups
}

fn symbol_name(data: &[u8]) -> Option<String> {
    let end = data.iter().take(257).position(|b| *b == 0)?;
    if end == 0 {
        return None;
    }
    let mut name = String::new();
    for &byte in &data[..end] {
        if byte.is_ascii_graphic() && byte != b'\\' {
            name.push(char::from(byte));
        } else {
            use std::fmt::Write;
            let _ = write!(name, "\\x{byte:02X}");
        }
        if name.len() > 120 {
            break;
        }
    }
    Some(name)
}

/// Preserve unknown attributes. Only the four observed record layouts give
/// evidence for the next boundary. An error stops just this metadata stream.
pub fn attributes(doc: &impl Source, s: &Section, budget: &mut Budget, view: &mut Index) {
    let Some((span, bytes)) = budget.table(doc, s, 256 * 1024) else {
        view.note(&format!("{}  incomplete or over budget", s.name));
        return;
    };
    let mut at = 0;
    while at < bytes.len() {
        if !budget.record() {
            view.note("CUDA record limit reached");
            break;
        }
        let part = &bytes[at..];
        let size = match part {
            [1..=3, _, _, _, ..] => 4,
            [4, _, _, _, ..] => 4 + usize::from(word(part, 2)),
            _ => 0,
        };
        let Some(range) = span.slice(at as u64, size as u64) else {
            view.row(
                span.slice(at as u64, part.len() as u64),
                &format!("{}  incomplete or unknown attribute", s.name),
            );
            break;
        };
        view.row(
            Some(range),
            &format!(
                "  {}  attribute {:02X}  format {}  {} bytes",
                s.name, part[1], part[0], size
            ),
        );
        at += size;
    }
}

pub fn relocations(doc: &impl Source, s: &Section, budget: &mut Budget, view: &mut Index) {
    let stride = if s.kind == RELA { 24 } else { 16 };
    if s.stride != stride || !s.size.is_multiple_of(stride) {
        view.note("Invalid relocation stride");
        return;
    }
    let Some((span, bytes)) = budget.table(doc, s, 256 * 1024) else {
        view.note("Relocation table incomplete or over budget");
        return;
    };
    for (i, entry) in bytes.chunks_exact(stride as usize).enumerate() {
        if !budget.record() {
            view.note("Relocation record limit reached");
            break;
        }
        // r_offset is not necessarily a file offset. Open the source record.
        view.row(
            span.slice(i as u64 * stride, stride),
            &format!(
                "  {}[{i}]  r_offset={:X}  type={}  symbol #{}",
                s.name,
                qword(entry, 0),
                dword(entry, 8),
                dword(entry, 12)
            ),
        );
    }
}
