use std::io::{self, Write};

use hiewbie_core::formats::compressed::LogicalOffset;
use hiewbie_core::{ByteSource, Editor};

const ROW_BYTES: usize = 16;
const PAGE_BYTES: usize = 16 * ROW_BYTES;

pub(crate) fn write<S: ByteSource>(
    editor: &mut Editor<S>,
    index: usize,
    page: usize,
    output: &mut impl Write,
) -> io::Result<()> {
    editor.refresh_analysis();
    let reference = editor
        .executable()
        .and_then(|image| image.compressed_section_ref(index))
        .ok_or_else(|| io::Error::other("no checked compression header for this ELF section"))?;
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
        .ok_or_else(|| io::Error::other("logical ELF section page is out of range"))?;
    let source = decoded.source();
    writeln!(
        output,
        "ELF section [{}], read-only logical bytes ({})",
        source.index, source.encoding
    )?;
    writeln!(
        output,
        "Source section header FO {:016X}+{:X}, compression header FO {:016X}+{:X}, payload FO {:016X}+{:X}",
        source.section_header.offset.get(),
        source.section_header.len,
        source.compression_header.offset.get(),
        source.compression_header.len,
        source.payload.offset.get(),
        source.payload.len,
    )?;
    let count = PAGE_BYTES.min(decoded.len() - at);
    writeln!(
        output,
        "Logical page {page} of {}",
        decoded.len().div_ceil(PAGE_BYTES).max(1)
    )?;
    let bytes = decoded
        .read(LogicalOffset::new(at as u64), count)
        .ok_or_else(|| io::Error::other("logical ELF range is unavailable"))?;
    for (row, bytes) in bytes.chunks(ROW_BYTES).enumerate() {
        write!(output, "L +{:08X}  ", at + row * ROW_BYTES)?;
        for byte in bytes {
            write!(output, "{byte:02X} ")?;
        }
        writeln!(output)?;
    }
    Ok(())
}
