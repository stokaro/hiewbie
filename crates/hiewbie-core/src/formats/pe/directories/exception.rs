//! AMD64 PE runtime-function and stored unwind records. No unwind execution.

use super::{
    FileRange, Reader, StructureKind, StructureRecord, StructureStatus, describe_target, le32,
    relative, rva_span,
};
use crate::ByteSource;
use crate::formats::{Executable, FormatError, PeException, PeExceptionKind, Rva};

const RUNTIME_FUNCTION_BYTES: u64 = 12;

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    span: FileRange,
) -> Result<(), FormatError> {
    let start = relative(reader, span);
    if !span.len.is_multiple_of(RUNTIME_FUNCTION_BYTES) || !start.is_multiple_of(4) {
        return Err(reader.invalid("invalid AMD64 PE runtime-function table extent", start));
    }
    let count = (span.len / RUNTIME_FUNCTION_BYTES) as usize;
    reader.table(start, count, RUNTIME_FUNCTION_BYTES)?;
    let mut previous_end = 0;
    for index in 0..count {
        let at = start + index as u64 * RUNTIME_FUNCTION_BYTES;
        let fields = reader.read::<12>(at)?;
        let begin = le32(&fields, 0);
        let end = le32(&fields, 4);
        let unwind = le32(&fields, 8);
        if begin == 0 || end <= begin || begin < previous_end {
            return Err(
                reader.invalid("invalid or overlapping AMD64 PE runtime-function range", at)
            );
        }
        previous_end = end;
        let mut detail = format!("function RVA 0x{begin:X}..0x{end:X}; unwind RVA 0x{unwind:X}");
        let (status, target) = describe_target(
            &mut detail,
            rva_span(reader, image, begin, end - begin).map(Some),
        );
        reader.record(
            image,
            StructureRecord {
                name: format!("PE.Exception.Function[{index}]"),
                kind: StructureKind::Unwind,
                record: reader.range(at, RUNTIME_FUNCTION_BYTES)?,
                target,
                status,
                detail,
            },
        )?;
        let mut row = PeException {
            kind: PeExceptionKind::Function,
            record_index: image.records.len() - 1,
            unwind_index: None,
            begin: Some(Rva::new(begin)),
            end: Some(Rva::new(end)),
            unwind: Some(Rva::new(unwind)),
            handler: None,
        };
        let unwound = unwind_record(reader, image, unwind, index, at + 8);
        if let Ok(handler) = unwound {
            row.unwind_index = Some(image.records.len() - 1);
            row.handler = handler.map(Rva::new);
        }
        image.pe_exceptions.push(row);
        if let Err(error) = unwound {
            if !matches!(error, FormatError::Invalid { .. }) {
                return Err(error);
            }
            reader.record(
                image,
                StructureRecord {
                    name: format!("PE.Exception.UnwindReference[{index}]"),
                    kind: StructureKind::Unwind,
                    record: reader.range(at + 8, 4)?,
                    target: None,
                    status: StructureStatus::Unsupported,
                    detail: format!("unwind RVA 0x{unwind:X}; {error}"),
                },
            )?;
        }
    }
    Ok(())
}

/// Record the unwind information at `rva` and return its handler RVA.
fn unwind_record<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    rva: u64,
    index: usize,
    reference: u64,
) -> Result<Option<u64>, FormatError> {
    let span = |reader: &Reader<'_, S>, size| {
        rva_span(reader, image, rva, size).map_err(|reason| reader.invalid(reason, reference))
    };
    let source = span(reader, 4)?;
    let at = relative(reader, source);
    if rva == 0 || !rva.is_multiple_of(4) {
        return Err(reader.invalid("invalid AMD64 PE unwind RVA alignment", at));
    }
    let header = reader.read::<4>(at)?;
    let version = header[0] & 7;
    let flags = header[0] >> 3;
    let slots = u64::from(header[2]);
    let mut detail = format!("RVA 0x{rva:X}; version {version}; flags 0x{flags:X}");
    let known_layout = matches!(version, 1 | 2) && flags <= 4;
    let mut stored_handler = None;
    let (source, target, status) = if known_layout {
        detail.push_str(&format!(
            "; prolog {} bytes; {slots} unwind slots; frame register {}; scaled frame offset {}",
            header[1],
            header[3] & 0x0f,
            (header[3] >> 4) * 16
        ));
        let codes_end = 4 + slots.div_ceil(2) * 4;
        let result = match flags {
            4 => {
                let source = span(reader, codes_end + RUNTIME_FUNCTION_BYTES)?;
                let raw = reader.read::<12>(at + codes_end)?;
                let chained_begin = le32(&raw, 0);
                let chained_end = le32(&raw, 4);
                let chained_info = le32(&raw, 8);
                detail.push_str(&format!("; chained function RVA 0x{chained_begin:X}..0x{chained_end:X}; chained unwind RVA 0x{chained_info:X}"));
                let link = if chained_begin != 0
                    && chained_end > chained_begin
                    && chained_info != 0
                    && chained_info != rva
                    && chained_info.is_multiple_of(4)
                {
                    rva_span(reader, image, chained_info, 4).map(Some)
                } else {
                    Err("invalid chained runtime-function fields")
                };
                (source, link)
            }
            1..=3 => {
                let source = span(reader, codes_end + 4)?;
                let handler = le32(&reader.read::<4>(at + codes_end)?, 0);
                stored_handler = Some(handler);
                detail.push_str(&format!(
                    "; handler RVA 0x{handler:X}; language-specific data remains raw"
                ));
                let link = if handler == 0 {
                    Err("missing unwind handler RVA")
                } else {
                    rva_span(reader, image, handler, 1).map(Some)
                };
                (source, link)
            }
            _ => (span(reader, codes_end)?, Ok(None)),
        };
        let (status, target) = describe_target(&mut detail, result.1);
        (result.0, target, status)
    } else {
        detail.push_str("; unsupported unwind layout");
        (source, None, StructureStatus::Unsupported)
    };
    reader.record(
        image,
        StructureRecord {
            name: format!("PE.Exception.Unwind[{index}]"),
            kind: StructureKind::Unwind,
            record: source,
            target,
            status,
            detail,
        },
    )?;
    Ok(stored_handler)
}
