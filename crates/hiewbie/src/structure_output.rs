//! Complete, paged output of the same bounded records used by the terminal.

use std::io::{self, Write};

use hiewbie_core::formats::{BinaryFormat, Executable};
use hiewbie_core::{ByteSource, Editor, FileOffset};

use crate::terminal::escaped_text;

pub(crate) const PAGE_SIZE: usize = 64;

pub(crate) fn page_arguments(image: &Executable, flags: &str, page: usize) -> String {
    let mut args = format!("{flags} {page}");
    if let Some(slice) = image.selected_slice {
        args.push_str(&format!(" --slice {slice}"));
    }
    if image.format == BinaryFormat::Com {
        args.push_str(" --dos-com");
    }
    args
}

pub(crate) fn page_bounds(count: usize, page: usize, category: &str) -> io::Result<(usize, usize)> {
    let start = page
        .checked_mul(PAGE_SIZE)
        .ok_or_else(|| io::Error::other(format!("{category} page index is too large")))?;
    let pages = count.div_ceil(PAGE_SIZE).max(1);
    if page >= pages {
        return Err(io::Error::other(format!(
            "{category} page {page} is unavailable ({pages} pages)"
        )));
    }
    Ok((start, pages))
}

pub(crate) fn write<S: ByteSource>(
    editor: &mut Editor<S>,
    page: usize,
    output: &mut impl Write,
) -> io::Result<()> {
    editor.refresh_analysis();
    let image = editor.executable().ok_or_else(|| {
        io::Error::other(format!(
            "{}; use --dump for raw bytes",
            editor
                .analysis_problem()
                .unwrap_or("no executable metadata is available")
        ))
    })?;
    let (start, pages) = page_bounds(image.records.len(), page, "structure")?;
    writeln!(
        output,
        "Format: {}; machine {}; generation {}",
        image.format, image.machine, image.generation
    )?;
    writeln!(
        output,
        "Image: FO {:016X}+{:X}; selected slice {:?}",
        image.slice.offset.get(),
        image.slice.len,
        image.selected_slice
    )?;
    writeln!(
        output,
        "Structure records ({}); page {page} of {pages} (zero-based, {PAGE_SIZE} per page):",
        image.records.len()
    )?;
    for (index, record) in image.records.iter().enumerate().skip(start).take(PAGE_SIZE) {
        writeln!(
            output,
            "  [{index}] {} | {} | {}",
            record.kind,
            record.status,
            escaped_text(&record.name)
        )?;
        writeln!(
            output,
            "    Record: FO {:016X}+{:X}",
            record.record.offset.get(),
            record.record.len
        )?;
        match (record.target, record.target_point()) {
            (Some(target), _) if target.len > 0 => writeln!(
                output,
                "    Target: FO {:016X}+{:X}",
                target.offset.get(),
                target.len
            )?,
            (_, Some(point)) => {
                writeln!(output, "    Target: FO {:016X} (address only)", point.get())?
            }
            _ if image.logical_target(index).is_none() => writeln!(
                output,
                "    Target: unavailable (metadata record remains inspectable)"
            )?,
            _ => {}
        }
        for (label, location) in [
            ("record", image.logical_record(index)),
            ("target", image.logical_target(index)),
        ] {
            let Some(logical) = location else {
                continue;
            };
            if image
                .linear_range_at_record(index, label == "record")
                .is_some()
            {
                let kind = crate::logical_output::Kind::LinearRange {
                    source: label == "record",
                };
                writeln!(
                    output,
                    "    Logical {label}: {} {index} P{}+{:X}+{:X}",
                    kind.flag(),
                    logical.section,
                    logical.offset.get(),
                    logical.len,
                )?;
            } else if let Some(kind) = crate::logical_output::Kind::for_format(image.format) {
                writeln!(
                    output,
                    "    Logical {label}: {} {} L+{:X}+{:X}",
                    kind.flag(),
                    logical.section,
                    logical.offset.get(),
                    logical.len
                )?;
            }
        }
        writeln!(output, "    Detail: {}", escaped_text(&record.detail))?;
    }
    if image.records.is_empty() {
        writeln!(output, "  <no structure records exposed for this image>")?;
    }
    if page + 1 < pages {
        writeln!(
            output,
            "Next: {}",
            page_arguments(image, "--structures --structure-page", page + 1)
        )?;
    }
    writeln!(output, "Coverage notes ({}):", image.notes.len())?;
    for note in &image.notes {
        writeln!(output, "  {}", escaped_text(note))?;
    }
    writeln!(
        output,
        "Scope: metadata, checked file spans, and logical byte locations. No relocation, repair, loading, or execution is performed."
    )
}

pub(crate) fn write_ranges<S: ByteSource>(
    editor: &mut Editor<S>,
    page: usize,
    output: &mut impl Write,
) -> io::Result<()> {
    editor.refresh_analysis();
    let image = editor.executable().ok_or_else(|| {
        io::Error::other(format!(
            "{}; use --dump for raw bytes",
            editor
                .analysis_problem()
                .unwrap_or("no executable layout is available")
        ))
    })?;
    let layout = image.file_layout().map_err(io::Error::other)?;
    let rows = layout.ranges();
    let (start, pages) = page_bounds(rows.len(), page, "range")?;
    writeln!(
        output,
        "Format: {}; image FO {:016X}+{:X}; selected slice {:?}",
        image.format,
        image.slice.offset.get(),
        image.slice.len,
        image.selected_slice
    )?;
    writeln!(
        output,
        "Image ranges ({}); page {page} of {pages} (zero-based, {PAGE_SIZE} per page):",
        rows.len()
    )?;
    if layout.inventory_incomplete() {
        writeln!(
            output,
            "File range inventory incomplete. Unclassified bytes stay raw."
        )?;
    }
    for (index, row) in rows.iter().enumerate().skip(start).take(PAGE_SIZE) {
        writeln!(output, "  [{index}] {row}")?;
    }
    if page + 1 < pages {
        writeln!(
            output,
            "Next: {}",
            page_arguments(image, "--ranges --range-page", page + 1)
        )?;
    }
    Ok(())
}

pub(crate) fn write_range_bytes<S: ByteSource>(
    editor: &mut Editor<S>,
    index: usize,
    output: &mut impl Write,
) -> io::Result<()> {
    let snapshot = editor.file_layout_snapshot().map_err(io::Error::other)?;
    let range = snapshot
        .checked_file_range(editor, index)
        .map_err(|error| io::Error::other(format!("image range {index}: {error}")))?;
    let end = range.end().map_err(io::Error::other)?.get();
    const CHUNK_SIZE: usize = 64 * 1024;
    let mut buffer = [0; CHUNK_SIZE];
    for offset in (range.offset.get()..end).step_by(CHUNK_SIZE) {
        let length = (end - offset).min(CHUNK_SIZE as u64) as usize;
        let bytes = &mut buffer[..length];
        let read = editor
            .document_mut()
            .read_at(FileOffset::new(offset), bytes)
            .map_err(io::Error::other)?;
        if read != length {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the image range ended while reading its bytes",
            ));
        }
        output.write_all(bytes)?;
    }
    output.flush()
}
