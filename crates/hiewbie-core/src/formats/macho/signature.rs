//! Checked Mach-O signature locations and contiguous CodeDirectory coverage.

use crate::ByteSource;

use super::super::{
    Endian, Executable, FormatError, ImageSignature, Reader, StructureRecord, StructureStatus,
    u32_at, u64_at,
};

const MAX_INDEX_ENTRIES: u64 = 64;

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    at: u64,
    commands_end: u64,
    record: &mut StructureRecord,
    index: usize,
) -> Result<(), FormatError> {
    let duplicate = image.signature.is_some();
    let mut blob = None;
    let mut coverage = None;
    if record.record.len == 16 {
        let command = reader.read::<16>(at)?;
        let offset = u64::from(u32_at(&command, 8, image.endian));
        let size = u64::from(u32_at(&command, 12, image.endian));
        reader.field(
            image,
            format!("Command[{index}].FileOffset"),
            offset,
            at + 8,
            4,
        )?;
        reader.field(
            image,
            format!("Command[{index}].FileSize"),
            size,
            at + 12,
            4,
        )?;
        if !duplicate && offset >= commands_end && size >= 12 {
            blob = reader.range(offset, size).ok();
            if blob.is_some()
                && let Some(limit) = code_limit(reader, offset, size)?
                && (commands_end..=offset).contains(&limit)
            {
                coverage = Some(reader.range(0, limit)?);
            }
        }
    }
    record.target = blob;
    if let Some(range) = coverage {
        record.detail = format!(
            "Embedded signature; declared code coverage FO 0x{:X}+0x{:X}; validity unverified",
            range.offset.get(),
            range.len,
        );
    } else {
        record.status = StructureStatus::Unsupported;
        record.detail = if duplicate {
            "Duplicate LC_CODE_SIGNATURE; coverage unavailable".into()
        } else {
            "Signature declared; checked contiguous code coverage unavailable".into()
        };
    }
    image.signature = Some(ImageSignature::MachO {
        command: record.record,
        blob,
        coverage,
    });
    Ok(())
}

fn code_limit<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    at: u64,
    available: u64,
) -> Result<Option<u64>, FormatError> {
    let header = reader.read::<12>(at)?;
    let total = be32(&header, 4);
    let count = be32(&header, 8);
    if be32(&header, 0) != 0xfade_0cc0
        || count == 0
        || count > MAX_INDEX_ENTRIES
        || total > available
        || 12 + count * 8 > total
    {
        return Ok(None);
    }
    let index_end = 12 + count * 8;
    let mut limit = None;
    let mut primary = false;
    for i in 0..count {
        let index = reader.read::<8>(at + 12 + i * 8)?;
        let slot = be32(&index, 0);
        if slot != 0 && !(0x1000..0x1005).contains(&slot) {
            continue;
        }
        if slot == 0 && std::mem::replace(&mut primary, true) {
            return Ok(None);
        }
        let relative = be32(&index, 4);
        if relative < index_end || relative + 44 > total {
            return Ok(None);
        }
        let Some(candidate) = directory_limit(reader, at + relative, total - relative)? else {
            return Ok(None);
        };
        if limit.is_some_and(|value| value != candidate) {
            return Ok(None);
        }
        limit = Some(candidate);
    }
    Ok(if primary { limit } else { None })
}

fn directory_limit<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    at: u64,
    available: u64,
) -> Result<Option<u64>, FormatError> {
    let header = reader.read::<44>(at)?;
    let size = be32(&header, 4);
    let version = be32(&header, 8);
    let header_size = match version {
        0x2_0600.. => 108,
        0x2_0500.. => 96,
        0x2_0400.. => 88,
        0x2_0300.. => 64,
        0x2_0200.. => 52,
        0x2_0100.. => 48,
        _ => 44,
    };
    let hash_offset = be32(&header, 16);
    let slots = be32(&header, 28);
    let hash_size = u64::from(header[36]);
    let page_shift = header[39];
    if be32(&header, 0) != 0xfade_0c02
        || version < 0x2_0001
        || size > available
        || size < header_size
        || hash_size == 0
        || page_shift > 31
        || hash_offset < header_size
        || hash_offset + slots * hash_size > size
    {
        return Ok(None);
    }
    if version >= 0x2_0100 && be32(&reader.read::<4>(at + 44)?, 0) != 0 {
        return Ok(None);
    }
    let mut limit = be32(&header, 32);
    if version >= 0x2_0300 && limit == 0 {
        limit = u64_at(&reader.read::<8>(at + 56)?, 0, Endian::Big);
    }
    let expected = if page_shift == 0 {
        1
    } else {
        limit.div_ceil(1_u64 << page_shift)
    };
    Ok((limit != 0 && slots == expected).then_some(limit))
}

fn be32(bytes: &[u8], at: usize) -> u64 {
    u64::from(u32_at(bytes, at, Endian::Big))
}
