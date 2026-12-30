//! Optional CUBIN browser. F8 and the ELF loader stay with hiewbie.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod records;
mod sections;

use hiewbie_document_view::{Index, Source};
use sections::{CUDA_INFO, NOBITS, REL, RELA, Section, dword, word};
use std::collections::BTreeMap;

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    hiewbie_document_view::analyze(browse)
}

fn browse(doc: &impl Source, image: &str) -> Index {
    let mut view = Index::default();
    doc.progress("Checking the CUDA image");
    if let Err(message) = inspect(doc, image, &mut view) {
        view.note(message);
    }
    view
}

fn inspect(doc: &impl Source, image: &str, view: &mut Index) -> Result<(), &'static str> {
    let header = doc
        .document()
        .slice(0, 64)
        .and_then(|span| doc.bytes(span, 64))
        .ok_or("Incomplete ELF header. Inspect the bytes in Hex.")?;
    if &header[..4] != b"\x7fELF" || header[4..7] != [2, 1, 1] {
        return Err("Expected little-endian ELF64. Use F8 or Hex.");
    }
    let kind = word(&header, 16);
    if word(&header, 18) != 190 {
        return Err("This ELF does not declare EM_CUDA (190). Use F8 for the header.");
    }
    let raw = format!(
        "ELF64 LE  EM_CUDA=190  type={kind}  ABI={}  flags={:08X}",
        header[8],
        dword(&header, 48)
    );
    view.row(doc.document().slice(0, 64), &raw);
    if !matches!(kind, 1 | 2) || word(&header, 52) != 64 {
        return Err("Unsupported CUDA ELF header. Use F8 or Hex.");
    }
    let sections = sections::sections(doc, &header, image)
        .ok_or("Incomplete or unsupported ELF section table. Use F8 or Hex.")?;
    let target = sections::target(doc, &header, &sections)
        .ok_or("Unverified CUDA target. Use F8 for the ELF records.")?;
    view.note(&format!(
        "{target}  {}  OS ABI={:02X}",
        if kind == 1 { "ET_REL" } else { "ET_EXEC" },
        header[7]
    ));
    doc.progress("Connecting functions to file bytes");
    let mut budget = records::Budget::default();
    let symbols = records::symbols(doc, &sections, kind, &mut budget, view);
    let mut linked: BTreeMap<usize, Vec<&Section>> = BTreeMap::new();
    for s in &sections {
        if s.info != 0
            && (matches!(s.kind, REL | RELA | CUDA_INFO)
                || s.name.starts_with(".nv.constant")
                || s.name.starts_with(".nv.shared"))
        {
            linked.entry(s.info).or_default().push(s);
        }
    }
    for code in sections.iter().filter(|s| s.code()) {
        view.code(code.span, &format!("{}  {} bytes", code.name, code.size));
        if let Some(functions) = symbols.get(&code.index) {
            for symbol in functions {
                view.code(
                    symbol.code,
                    &format!("  {}  {}  {} bytes", symbol.role, symbol.name, symbol.len),
                );
                view.row(
                    Some(symbol.record),
                    &format!(
                        "    Symbol {}  st_other={:02X}  {}",
                        symbol.index, symbol.other, symbol.name
                    ),
                );
                if symbol.code.is_none() {
                    view.note("    Unavailable code range");
                }
            }
        } else {
            view.note("  No verified function symbol");
        }
        for &s in linked.get(&code.index).into_iter().flatten() {
            if s.kind == NOBITS {
                view.note(&format!("  {}  {} bytes in memory only", s.name, s.size));
            } else if s.size != 0 {
                view.row(s.span, &format!("  {}  {} bytes", s.name, s.size));
            }
        }
    }
    for s in &sections {
        if s.name == ".nv.info"
            || s.name == ".nv.compat"
            || (s.name.starts_with(".nv.constant") && s.info == 0)
        {
            view.row(s.span, &format!("{}  {} bytes", s.name, s.size));
        }
    }
    doc.progress("Reading CUDA metadata and relocations");
    for s in &sections {
        if s.kind == CUDA_INFO && (s.name == ".nv.info" || s.name.starts_with(".nv.info.")) {
            records::attributes(doc, s, &mut budget, view);
        } else if matches!(s.kind, REL | RELA)
            && s.size != 0
            && sections::section(&sections, s.info).is_some_and(Section::code)
        {
            records::relocations(doc, s, &mut budget, view);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
