use std::io::{self, Write};

use hiewbie_core::formats::{BinaryFormat, compressed::LogicalOffset};
use hiewbie_core::{ByteSource, Editor};

const ROW_BYTES: usize = 16;
const PAGE_BYTES: usize = 16 * ROW_BYTES;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    ElfSection,
    LxPage,
    NeSegment,
}

impl Kind {
    pub(crate) fn for_format(format: BinaryFormat) -> Option<Self> {
        match format {
            BinaryFormat::Elf32 | BinaryFormat::Elf64 => Some(Self::ElfSection),
            BinaryFormat::Lx => Some(Self::LxPage),
            BinaryFormat::Ne => Some(Self::NeSegment),
            _ => None,
        }
    }

    pub(crate) const fn flag(self) -> &'static str {
        match self {
            Self::ElfSection => "--elf-section",
            Self::LxPage => "--lx-page",
            Self::NeSegment => "--ne-segment",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::ElfSection => "ELF section",
            Self::LxPage => "LX page",
            Self::NeSegment => "NE segment",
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
        let (container, header) = if kind == Kind::LxPage {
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
    for (row, bytes) in bytes.chunks(ROW_BYTES).enumerate() {
        write!(output, "L +{:08X}  ", at + row * ROW_BYTES)?;
        for byte in bytes {
            write!(output, "{byte:02X} ")?;
        }
        writeln!(output)?;
    }
    Ok(())
}
