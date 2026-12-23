//! Bounded, escaped symbol output for scripts and non-terminal inspection.

use std::io::{self, Write};

use hiewbie_core::symbols::{SymbolKind, SymbolTarget};
use hiewbie_core::{ByteSource, Editor};

use crate::terminal::escaped_text;

const MAX_OUTPUT_SYMBOLS: usize = 64;

pub(crate) fn write<S: ByteSource>(
    editor: &mut Editor<S>,
    kind: Option<SymbolKind>,
    output: &mut impl Write,
) -> io::Result<()> {
    editor.refresh_symbols();
    let table = editor.symbols().ok_or_else(|| {
        io::Error::other(
            editor
                .symbol_problem()
                .unwrap_or("symbol tables are unavailable"),
        )
    })?;
    let image = editor
        .executable()
        .ok_or_else(|| io::Error::other("executable metadata is unavailable"))?;
    writeln!(
        output,
        "Format: {}; machine {}; generation {}",
        image.format, image.machine, table.generation
    )?;
    writeln!(
        output,
        "Image: FO {:016X}+{:X}",
        table.slice.offset.get(),
        table.slice.len
    )?;
    if let Some(index) = image.selected_slice {
        writeln!(
            output,
            "Selected slice: {index} of {} (zero-based)",
            image.slices.len()
        )?;
    }
    if !table.dependencies.is_empty() {
        let dependencies = &table.dependencies;
        writeln!(
            output,
            "Declared DT_NEEDED dependencies ({}):",
            dependencies.len()
        )?;
        for (ordinal, dependency) in dependencies.iter().enumerate().take(MAX_OUTPUT_SYMBOLS) {
            writeln!(
                output,
                "  [{ordinal}] {}; record FO {:016X}+{:X}",
                escaped_text(&dependency.name),
                dependency.record.offset.get(),
                dependency.record.len,
            )?;
        }
        if dependencies.len() > MAX_OUTPUT_SYMBOLS {
            writeln!(
                output,
                "  ... {} additional dependencies omitted",
                dependencies.len() - MAX_OUTPUT_SYMBOLS
            )?;
        }
    }
    let count = table
        .entries
        .iter()
        .filter(|symbol| symbol.kind.matches_view(kind))
        .count();
    let category = match kind {
        Some(SymbolKind::Import) => "imports",
        Some(SymbolKind::Export) => "exports",
        _ => "symbols",
    };
    writeln!(output, "Parsed {category} ({count}):")?;
    let mut auxiliary_remaining = MAX_OUTPUT_SYMBOLS;
    let mut auxiliary_omitted = 0;
    for (index, symbol) in table
        .entries
        .iter()
        .enumerate()
        .filter(|(_, symbol)| symbol.kind.matches_view(kind))
        .take(MAX_OUTPUT_SYMBOLS)
    {
        writeln!(
            output,
            "  [{index}] {} {}",
            symbol.kind,
            escaped_text(&symbol.name)
        )?;
        if let Some(library) = &symbol.library {
            writeln!(output, "    Library: {}", escaped_text(library))?;
        }
        if let Some(ordinal) = symbol.ordinal {
            writeln!(output, "    Ordinal: {ordinal}")?;
        }
        if let Some(size) = symbol.size {
            writeln!(output, "    Declared size: {size}")?;
        }
        write!(output, "    Target: ")?;
        match symbol.target {
            SymbolTarget::Virtual(address) | SymbolTarget::State { address, .. } => {
                write!(output, "VA {:016X}", address.get())?
            }
            SymbolTarget::Arm(address) => write!(output, "ARM VA {:016X}", address.get())?,
            SymbolTarget::Thumb(address) => write!(output, "Thumb VA {:016X}", address.get())?,
            SymbolTarget::ArmFile(offset) => write!(output, "ARM FO {:016X}", offset.get())?,
            SymbolTarget::ThumbFile(offset) => write!(output, "Thumb FO {:016X}", offset.get())?,
            SymbolTarget::File(offset) | SymbolTarget::StateFile { offset, .. } => {
                write!(output, "FO {:016X}", offset.get())?
            }
            SymbolTarget::ImportSlot(address) => write!(
                output,
                "pointer slot VA {:016X} (not resolved external code)",
                address.get()
            )?,
            SymbolTarget::PeExportForwarder(_) => write!(output, "external export unresolved")?,
            SymbolTarget::Unavailable => write!(output, "unavailable")?,
        }
        match symbol.target.file_offset(image) {
            Ok(offset) => writeln!(output, "; file FO {:016X}", offset.get())?,
            Err(_) => writeln!(output, "; no unambiguous file-backed target")?,
        }
        writeln!(
            output,
            "    Record: FO {:016X}+{:X}; {}",
            symbol.record.offset.get(),
            symbol.record.len,
            escaped_text(&symbol.detail)
        )?;
        if let SymbolTarget::PeExportForwarder(source) = symbol.target {
            writeln!(
                output,
                "    Forwarder string: FO {:016X}+{:X}",
                source.offset.get(),
                source.len,
            )?;
        }
        let auxiliaries = table.coff_auxiliaries(index);
        let shown = auxiliary_remaining.min(auxiliaries.len());
        for (index, row) in auxiliaries.iter().take(shown).enumerate() {
            writeln!(
                output,
                "    Auxiliary [{}] FO {:016X}+{:X}; {}",
                index + 1,
                row.record.offset.get(),
                row.record.len,
                escaped_text(&row.detail)
            )?;
        }
        auxiliary_remaining -= shown;
        auxiliary_omitted += auxiliaries.len() - shown;
    }
    if auxiliary_omitted != 0 {
        writeln!(
            output,
            "  ... {auxiliary_omitted} additional COFF auxiliary records omitted"
        )?;
    }
    if count > MAX_OUTPUT_SYMBOLS {
        writeln!(
            output,
            "  ... {} additional {category} omitted",
            count - MAX_OUTPUT_SYMBOLS
        )?;
    }
    if count == 0 {
        writeln!(output, "  <no entries in the parsed tables>")?;
    }
    writeln!(output, "Coverage notes ({}):", table.notes.len())?;
    for note in &table.notes {
        writeln!(output, "  {}", escaped_text(note))?;
    }
    writeln!(
        output,
        "Scope: these parsed tables do not establish a complete loader import/export inventory. Records expose metadata bytes; no structural repair is performed."
    )
}
