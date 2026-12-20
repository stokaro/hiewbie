//! Cheap presence checks for the PE summary. Symbol names and navigation
//! targets stay lazy. A declared extent alone does not establish a row.

use super::super::PeSymbolRows;
use super::{Directory, le32, relative, rva_span, va_span};
use crate::formats::{Executable, FormatError, MAX_FORMAT_ENTRIES, Reader};
use crate::{ByteSource, Document};
use std::sync::atomic::AtomicBool;

impl Executable {
    /// F8 has its own read budget. Opening a PE or visiting Code must not
    /// read any of these tables simply to prepare the header's footer.
    pub(crate) fn inspect_pe_symbol_rows<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        canceled: Option<&AtomicBool>,
    ) -> Result<PeSymbolRows, FormatError> {
        if self.generation == u64::MAX || self.generation != document.generation() {
            return Err(FormatError::Unsupported(
                "PE summary from stale executable metadata",
            ));
        }
        let reader = &mut Reader {
            document,
            slice: self.slice,
            read_bytes: 0,
            canceled,
        };
        Ok(PeSymbolRows {
            imports: has_imports(reader, self, self.pe_imports.ordinary, false)?
                || has_imports(reader, self, self.pe_imports.delay, true)?,
            exports: has_exports(reader, self, self.pe_exports)?,
        })
    }
}

fn has_imports<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    directory: Directory,
    delay: bool,
) -> Result<bool, FormatError> {
    if directory.rva == 0 {
        return Ok(false);
    }
    let stride = if delay { 32 } else { 20 };
    let width = u64::from(image.bitness / 8);
    for index in 0..MAX_FORMAT_ENTRIES as u64 {
        // A missing size still leaves a checked, terminated prefix to inspect.
        let end = (index + 1) * stride;
        if directory.size != 0 && end > directory.size {
            break;
        }
        let Ok(prefix) = rva_span(reader, image, directory.rva, end) else {
            break;
        };
        let at = relative(reader, prefix) + end - stride;
        let lookup = if delay {
            let raw = reader.read::<32>(at)?;
            if le32(&raw, 4) == 0 {
                break;
            }
            let pointer = le32(&raw, 16);
            match le32(&raw, 0) {
                1 if pointer != 0 => rva_span(reader, image, pointer, width),
                0 if image.bitness == 32 && pointer != 0 => va_span(reader, image, pointer, width),
                _ => continue,
            }
        } else {
            let raw = reader.read::<20>(at)?;
            if le32(&raw, 12) == 0 {
                break;
            }
            // Prefer a stored OriginalFirstThunk. If absent, HIEW checks
            // FirstThunk. A separate IAT directory never creates a DLL.
            let Some(span) = [le32(&raw, 0), le32(&raw, 16)]
                .into_iter()
                .filter(|&rva| rva != 0)
                .find_map(|rva| rva_span(reader, image, rva, width).ok())
            else {
                continue;
            };
            Ok(span)
        };
        if let Ok(span) = lookup {
            let mut slot = [0; 8];
            reader.read_into(relative(reader, span), &mut slot[..width as usize])?;
            if slot != [0; 8] {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn has_exports<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    directory: Directory,
) -> Result<bool, FormatError> {
    if directory.rva == 0 || (directory.size != 0 && directory.size < 40) {
        return Ok(false);
    }
    let Ok(header) = rva_span(reader, image, directory.rva, 40) else {
        return Ok(false);
    };
    let raw = reader.read::<40>(relative(reader, header))?;
    let count = le32(&raw, 20).min(MAX_FORMAT_ENTRIES as u64);
    let functions = le32(&raw, 28);
    if count == 0 || functions == 0 {
        return Ok(false);
    }
    let Ok(entries) = rva_span(reader, image, functions, count * 4) else {
        return Ok(false);
    };
    // Empty address-table slots are holes, even when a name refers to one.
    let mut buffer = [0; 256];
    let mut position = 0;
    while position < entries.len {
        let n = (entries.len - position).min(buffer.len() as u64) as usize;
        reader.read_into(relative(reader, entries) + position, &mut buffer[..n])?;
        if buffer[..n].iter().any(|&byte| byte != 0) {
            return Ok(true);
        }
        position += n as u64;
    }
    Ok(false)
}
