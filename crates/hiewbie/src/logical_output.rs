use std::io::{self, Write};

use hiewbie_core::formats::{
    BinaryFormat, LinearRangeBacking, LinearRangeOrigin, LinearRangePart, compressed::LogicalOffset,
};
use hiewbie_core::{ByteSource, Editor};

const ROW_BYTES: usize = 16;
const PAGE_BYTES: usize = 16 * ROW_BYTES;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    ElfSection,
    LePage,
    LxPage,
    NeSegment,
    LinearRange { source: bool },
}

impl Kind {
    pub(crate) fn for_format(format: BinaryFormat) -> Option<Self> {
        match format {
            BinaryFormat::Elf32 | BinaryFormat::Elf64 => Some(Self::ElfSection),
            BinaryFormat::Le => Some(Self::LePage),
            BinaryFormat::Lx => Some(Self::LxPage),
            BinaryFormat::Ne => Some(Self::NeSegment),
            _ => None,
        }
    }

    pub(crate) const fn flag(self) -> &'static str {
        match self {
            Self::ElfSection => "--elf-section",
            Self::LePage => "--le-page",
            Self::LxPage => "--lx-page",
            Self::NeSegment => "--ne-segment",
            Self::LinearRange { source: false } => "--linear-range",
            Self::LinearRange { source: true } => "--linear-source-range",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::ElfSection => "ELF section",
            Self::LePage => "LE page",
            Self::LxPage => "LX page",
            Self::NeSegment => "NE segment",
            Self::LinearRange { .. } => "LE/LX logical range",
        }
    }
}

pub(crate) fn write<S: ByteSource>(
    editor: &mut Editor<S>,
    index: usize,
    page: usize,
    kind: Kind,
    output: &mut impl Write,
) -> io::Result<()> {
    editor.refresh_analysis();
    if let Kind::LinearRange { source } = kind {
        return write_linear_range(editor, index, page, source, output);
    }
    let label = kind.label();
    let reference = editor
        .executable()
        .filter(|image| Kind::for_format(image.format) == Some(kind))
        .and_then(|image| image.compressed_section_ref(index))
        .ok_or_else(|| {
            io::Error::other(format!("no checked compressed data for {label} {index}"))
        })?;
    let mut job = editor
        .start_compressed_section(reference)
        .map_err(io::Error::other)?;
    let decoded = loop {
        if let Some(decoded) = editor
            .step_compressed_section(&mut job)
            .map_err(io::Error::other)?
        {
            break decoded;
        }
    };
    let at = page
        .checked_mul(PAGE_BYTES)
        .filter(|&at| at < decoded.len() || (at == 0 && decoded.is_empty()))
        .ok_or_else(|| io::Error::other("decoded output page is out of range"))?;
    let source = decoded.source();
    writeln!(
        output,
        "{label} [{}], read-only logical bytes ({})",
        source.index, source.encoding
    )?;
    if kind == Kind::NeSegment {
        writeln!(
            output,
            "Source segment descriptor FO {:016X}+{:X}, packed bytes FO {:016X}+{:X}",
            source.section_header.offset.get(),
            source.section_header.len,
            source.payload.offset.get(),
            source.payload.len,
        )?;
    } else {
        let (container, header) = if matches!(kind, Kind::LePage | Kind::LxPage) {
            ("object record", "page map record")
        } else {
            ("section header", "compression header")
        };
        writeln!(
            output,
            "Source {container} FO {:016X}+{:X}, {header} FO {:016X}+{:X}, payload FO {:016X}+{:X}",
            source.section_header.offset.get(),
            source.section_header.len,
            source.compression_header.offset.get(),
            source.compression_header.len,
            source.payload.offset.get(),
            source.payload.len,
        )?;
    }
    let count = PAGE_BYTES.min(decoded.len() - at);
    writeln!(
        output,
        "Logical page {page} of {}",
        decoded.len().div_ceil(PAGE_BYTES).max(1)
    )?;
    let bytes = decoded
        .read(LogicalOffset::new(at as u64), count)
        .ok_or_else(|| io::Error::other("decoded range is unavailable"))?;
    write_rows(output, 'L', at, bytes)
}

fn write_linear_range<S: ByteSource>(
    editor: &mut Editor<S>,
    index: usize,
    page: usize,
    source: bool,
    output: &mut impl Write,
) -> io::Result<()> {
    let reference = editor
        .executable()
        .and_then(|image| image.linear_range_at_record(index, source))
        .ok_or_else(|| {
            io::Error::other(format!("no checked logical page range for record {index}"))
        })?;
    let mut job = editor
        .start_linear_range(reference)
        .map_err(io::Error::other)?;
    let view = loop {
        if let Some(view) = editor
            .step_linear_range(&mut job)
            .map_err(io::Error::other)?
        {
            break view;
        }
    };
    let start = page
        .checked_mul(PAGE_BYTES)
        .filter(|&start| start < view.len())
        .ok_or_else(|| io::Error::other("decoded output page is out of range"))?;
    let end = (start + PAGE_BYTES).min(view.len());
    let location = view.location();
    writeln!(
        output,
        "LE/LX logical range for record [{index}], read-only"
    )?;
    writeln!(
        output,
        "Page {} +{:X}, {:X} bytes",
        location.section,
        location.offset.get(),
        location.len
    )?;
    writeln!(
        output,
        "Logical page {page} of {}",
        view.len().div_ceil(PAGE_BYTES)
    )?;
    for part in view
        .parts()
        .iter()
        .filter(|part| part.offset < end && start < part.offset + part.len)
    {
        writeln!(output, "{}", range_provenance(*part))?;
    }
    let bytes = view
        .read(start, end - start)
        .ok_or_else(|| io::Error::other("decoded range is unavailable"))?;
    write_rows(output, 'R', start, bytes)
}

fn write_rows(output: &mut impl Write, prefix: char, start: usize, bytes: &[u8]) -> io::Result<()> {
    for (row, bytes) in bytes.chunks(ROW_BYTES).enumerate() {
        write!(output, "{prefix} +{:08X}  ", start + row * ROW_BYTES)?;
        for byte in bytes {
            write!(output, "{byte:02X} ")?;
        }
        writeln!(output)?;
    }
    Ok(())
}

pub(crate) fn range_provenance(part: LinearRangePart) -> String {
    let backing = match part.backing {
        LinearRangeBacking::Stored(span) => {
            format!("stored FO {:X}+{:X}", span.offset.get(), span.len)
        }
        LinearRangeBacking::Packed(section) => format!(
            "{} FO {:X}+{:X}",
            section.encoding,
            section.payload.offset.get(),
            section.payload.len
        ),
        LinearRangeBacking::ZeroFill => "zero-fill".into(),
    };
    match part.origin {
        LinearRangeOrigin::Page {
            number,
            offset,
            record,
        } => format!(
            "P{number} +{offset:X}+{:X}  map FO {:X}+{:X}  {backing}",
            part.len,
            record.offset.get(),
            record.len
        ),
        LinearRangeOrigin::ZeroTail { offset, object } => format!(
            "Object +{offset:X}+{:X}  record FO {:X}+{:X}  {backing}",
            part.len,
            object.offset.get(),
            object.len
        ),
    }
}
