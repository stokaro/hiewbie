//! AArch64 PE exception metadata from the on-disk .pdata and .xdata layouts.

use super::{
    FileRange, Reader, StructureKind, StructureRecord, describe_target, le32, relative, rva_span,
};
use crate::ByteSource;
use crate::formats::{Executable, FormatError, PeException, PeExceptionKind, Rva};

const ENTRY_BYTES: u64 = 8;

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    directory: FileRange,
    directory_rva: u64,
) -> Result<(), FormatError> {
    let start = relative(reader, directory);
    if !directory.len.is_multiple_of(ENTRY_BYTES) || !directory_rva.is_multiple_of(4) {
        return Err(reader.invalid("invalid AArch64 PE runtime-function table extent", start));
    }
    let count = (directory.len / ENTRY_BYTES) as usize;
    reader.table(start, count, ENTRY_BYTES)?;
    let mut previous = 0;
    for index in 0..count {
        let at = start + index as u64 * ENTRY_BYTES;
        let fields = reader.read::<8>(at)?;
        let begin = le32(&fields, 0);
        let unwind = le32(&fields, 4);
        let tag = unwind & 3;
        if begin <= previous || !begin.is_multiple_of(4) {
            return Err(reader.invalid("invalid or unsorted AArch64 PE function start", at));
        }
        previous = begin;
        let mut detail = format!("function start RVA 0x{begin:X}");
        let source = reader.range(at, ENTRY_BYTES)?;
        if tag == 3 {
            let parent = unwind & !3;
            detail.push_str(&format!("; jump island links to .pdata RVA 0x{parent:X}"));
            let target = match parent.checked_sub(directory_rva) {
                Some(delta)
                    if delta.is_multiple_of(ENTRY_BYTES)
                        && delta < directory.len
                        && delta != index as u64 * ENTRY_BYTES =>
                {
                    rva_span(reader, image, parent, ENTRY_BYTES).map(Some)
                }
                _ => Err("parent RVA must reference a different record in this table"),
            };
            reader.record(
                image,
                row(
                    format!("PE.Exception.Link[{index}]"),
                    source,
                    target,
                    detail,
                ),
            )?;
            image.pe_exceptions.push(PeException {
                kind: PeExceptionKind::Link,
                record_index: image.records.len() - 1,
                unwind_index: None,
                begin: Some(Rva::new(begin)),
                end: None,
                unwind: None,
                handler: None,
            });
            continue;
        }

        let mut handler = None;
        let (length, metadata) = if tag == 0 {
            detail.push_str(&format!("; .xdata RVA 0x{unwind:X}"));
            match xdata(reader, image, directory, unwind, index, at + 4) {
                Ok((length, row, stored)) => {
                    handler = stored;
                    (length, Some(row))
                }
                Err(error @ FormatError::Invalid { .. }) => {
                    detail.push_str(&format!("; {error}"));
                    (0, None)
                }
                Err(error) => return Err(error),
            }
        } else {
            let length = ((unwind >> 2) & 0x7ff) * 4;
            let reg_f = (unwind >> 13) & 7;
            let fp = if reg_f == 0 { 0 } else { reg_f + 1 };
            let int = (unwind >> 16) & 0xf;
            let home = (unwind >> 20) & 1;
            let chain = (unwind >> 21) & 3;
            let frame = (unwind >> 23) * 16;
            let kind = if tag == 1 {
                "packed unwind"
            } else {
                "packed fragment"
            };
            detail.push_str(&format!(
                "; {kind}; {fp} FP registers; {int} integer registers; argument home {home}; frame chain {chain}; stack frame {frame} bytes"
            ));
            (length, None)
        };
        detail.push_str(&format!("; stored function length {length} bytes"));
        let target = if length == 0 {
            Err("no supported nonempty function span")
        } else {
            rva_span(reader, image, begin, length).map(Some)
        };
        reader.record(
            image,
            row(
                format!("PE.Exception.Function[{index}]"),
                source,
                target,
                detail,
            ),
        )?;
        let mut entry = PeException {
            kind: PeExceptionKind::Function,
            record_index: image.records.len() - 1,
            unwind_index: None,
            begin: Some(Rva::new(begin)),
            end: (length != 0).then(|| Rva::new(begin + length)),
            unwind: (tag == 0).then(|| Rva::new(unwind)),
            handler: handler.map(Rva::new),
        };
        if let Some(metadata) = metadata {
            reader.record(image, metadata)?;
            entry.unwind_index = Some(image.records.len() - 1);
        }
        image.pe_exceptions.push(entry);
    }
    Ok(())
}

fn xdata<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    directory: FileRange,
    rva: u64,
    index: usize,
    reference: u64,
) -> Result<(u64, StructureRecord, Option<u64>), FormatError> {
    let span = |reader: &Reader<'_, S>, size| {
        let mapped = rva_span(reader, image, rva, size)?;
        if mapped.offset.get() < directory.offset.get() + directory.len
            && directory.offset.get() < mapped.offset.get() + mapped.len
        {
            return Err(".xdata overlaps its .pdata directory");
        }
        Ok(mapped)
    };
    if rva == 0 {
        return Err(reader.invalid("missing AArch64 PE .xdata RVA", reference));
    }
    let header_span = span(reader, 4).map_err(|reason| reader.invalid(reason, reference))?;
    let start = relative(reader, header_span);
    let header = le32(&reader.read::<4>(start)?, 0);
    let length = (header & 0x3_ffff) * 4;
    let version = (header >> 18) & 3;
    let name = format!("PE.Exception.Unwind[{index}]");
    let mut detail = format!("AArch64 .xdata RVA 0x{rva:X}; version {version}");
    if version != 0 || length == 0 {
        let error = if version == 0 {
            "zero function length"
        } else {
            "unsupported .xdata version"
        };
        return Ok((0, row(name, header_span, Err(error), detail), None));
    }
    let has_handler = header & (1 << 20) != 0;
    let packed_epilog = header & (1 << 21) != 0;
    let mut epilog = (header >> 22) & 31;
    let mut words = header >> 27;
    let mut header_source = header_span;
    if epilog == 0 && words == 0 {
        header_source = match span(reader, 8) {
            Ok(mapped) => mapped,
            Err(reason) => return Ok((length, row(name, header_span, Err(reason), detail), None)),
        };
        let extension = le32(&reader.read::<4>(start + 4)?, 0);
        if extension >> 24 != 0 {
            let error = "reserved bits in .xdata extension are nonzero";
            return Ok((length, row(name, header_source, Err(error), detail), None));
        }
        epilog = extension & 0xffff;
        words = extension >> 16;
    }

    let scopes = if packed_epilog { 0 } else { epilog };
    let handler_at = header_source.len + (scopes + words) * 4;
    let source = match span(reader, handler_at + u64::from(has_handler) * 4) {
        Ok(mapped) => mapped,
        Err(reason) => return Ok((length, row(name, header_source, Err(reason), detail), None)),
    };
    if packed_epilog {
        detail.push_str(&format!("; packed epilog at unwind-code byte {epilog}"));
    } else {
        detail.push_str(&format!("; {scopes} epilog scope words"));
    }
    detail.push_str(&format!("; {words} unwind-code words; raw unwind payload"));
    let mut stored_handler = None;
    let target = if packed_epilog && epilog >= words * 4 {
        Err("packed epilog index exceeds unwind-code bytes")
    } else if has_handler {
        let handler = le32(&reader.read::<4>(start + handler_at)?, 0);
        stored_handler = Some(handler);
        detail.push_str(&format!(
            "; handler RVA 0x{handler:X}; language data remains raw"
        ));
        if handler == 0 || !handler.is_multiple_of(4) {
            Err("invalid AArch64 exception handler RVA")
        } else {
            rva_span(reader, image, handler, 4).map(Some)
        }
    } else {
        Ok(None)
    };
    Ok((length, row(name, source, target, detail), stored_handler))
}

fn row(
    name: String,
    source: FileRange,
    target: Result<Option<FileRange>, &'static str>,
    mut detail: String,
) -> StructureRecord {
    let (status, target) = describe_target(&mut detail, target);
    StructureRecord {
        name,
        kind: StructureKind::Unwind,
        record: source,
        target,
        status,
        detail,
    }
}
