//! Static PE TLS metadata: directory VAs, file template, and stored callback pointers.

use super::{
    FileRange, Reader, StructureKind, StructureRecord, describe_target, relative, va_span,
};
use crate::ByteSource;
use crate::formats::{Endian, Executable, FormatError, Machine, u32_at, u64_at};

const LE: Endian = Endian::Little;
pub(super) const MAX_CALLBACKS: usize = 256;

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    directory: FileRange,
) -> Result<(), FormatError> {
    let start = relative(reader, directory);
    let pointer_width = u64::from(image.bitness / 8);
    let size = 4 * pointer_width + 8;
    if directory.len < size {
        return Err(reader.invalid("truncated PE TLS directory", start));
    }
    let mut fields = [0; 40];
    reader.read_into(start, &mut fields[..size as usize])?;
    let pointer = |index| value(&fields, index * pointer_width as usize, pointer_width);
    let template_start = pointer(0);
    let template_end = pointer(1);
    let index = pointer(2);
    let callbacks = pointer(3);
    if index == 0 {
        return Err(reader.invalid("missing PE TLS index VA", start + 2 * pointer_width));
    }
    let zero_fill = u32_at(&fields, (4 * pointer_width) as usize, LE);
    let characteristics = u32_at(&fields, (4 * pointer_width + 4) as usize, LE);

    let template = match template_end.checked_sub(template_start) {
        Some(0) => Ok(None),
        Some(length) => va_span(reader, image, template_start, length).map(Some),
        None => Err("TLS template end precedes its start"),
    };
    record(
        reader,
        image,
        "PE.TLS.Template".into(),
        reader.range(start, 2 * pointer_width)?,
        template,
        format!("preferred VA 0x{template_start:X}..0x{template_end:X}"),
    )?;
    record(
        reader,
        image,
        "PE.TLS.Storage".into(),
        reader.range(start + 4 * pointer_width, 8)?,
        Ok(None),
        format!("{zero_fill} zero-fill bytes; characteristics 0x{characteristics:08X}"),
    )?;
    let index_storage = va_span(reader, image, index, 4).map(Some);
    record(
        reader,
        image,
        "PE.TLS.Index".into(),
        reader.range(start + 2 * pointer_width, pointer_width)?,
        index_storage,
        format!("preferred VA 0x{index:X}; loader-written DWORD index"),
    )?;
    let callback_slot = if callbacks == 0 {
        Ok(None)
    } else {
        va_span(reader, image, callbacks, pointer_width).map(Some)
    };
    record(
        reader,
        image,
        "PE.TLS.CallbackArray".into(),
        reader.range(start + 3 * pointer_width, pointer_width)?,
        callback_slot,
        format!("preferred VA 0x{callbacks:X}; null-terminated array of stored callback pointers"),
    )?;
    if matches!(callback_slot, Ok(Some(_))) {
        callback_records(reader, image, directory, callbacks, pointer_width)?;
    }
    Ok(())
}

fn callback_records<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    directory: FileRange,
    base: u64,
    width: u64,
) -> Result<(), FormatError> {
    for index in 0..=MAX_CALLBACKS {
        let slot = index as u64 * width;
        let array = va_span(reader, image, base, slot + width)
            .map_err(|reason| reader.invalid(reason, relative(reader, directory) + 3 * width))?;
        // Check the entire array prefix before following words into another
        // mapping or reinterpreting the directory itself as callback storage.
        let start = relative(reader, array);
        let directory_start = relative(reader, directory);
        if start < directory_start + directory.len && directory_start < start + array.len {
            return Err(reader.invalid("PE TLS callback array overlaps its directory", start));
        }
        let at = start + slot;
        let mut bytes = [0; 8];
        reader.read_into(at, &mut bytes[..width as usize])?;
        let stored = value(&bytes, 0, width);
        if stored == 0 {
            return Ok(());
        }
        if index == MAX_CALLBACKS {
            return Err(FormatError::Limit {
                resource: "PE TLS callbacks",
                limit: MAX_CALLBACKS,
            });
        }
        let thumb = matches!(image.machine, Machine::Arm | Machine::Thumb) && stored & 1 != 0;
        let address = if thumb { stored & !1 } else { stored };
        let mut detail = format!("stored callback VA 0x{stored:X}; runtime load state unavailable");
        if thumb {
            detail.push_str("; Thumb state bit");
        }
        let target = va_span(reader, image, address, 1).map(Some);
        let (status, target) = describe_target(&mut detail, target);
        reader.record(
            image,
            StructureRecord {
                name: format!("PE.TLS.Callback[{index}]"),
                kind: StructureKind::TlsCallback,
                record: reader.range(at, width)?,
                target,
                status,
                detail,
            },
        )?;
    }
    Ok(())
}

fn record(
    reader: &Reader<'_, impl ByteSource>,
    image: &mut Executable,
    name: String,
    source: FileRange,
    target: Result<Option<FileRange>, &'static str>,
    mut detail: String,
) -> Result<(), FormatError> {
    let (status, target) = describe_target(&mut detail, target);
    reader.record(
        image,
        StructureRecord {
            name,
            kind: StructureKind::ThreadLocal,
            record: source,
            target,
            status,
            detail,
        },
    )
}

fn value(bytes: &[u8], at: usize, width: u64) -> u64 {
    if width == 8 {
        u64_at(bytes, at, LE)
    } else {
        u64::from(u32_at(bytes, at, LE))
    }
}
