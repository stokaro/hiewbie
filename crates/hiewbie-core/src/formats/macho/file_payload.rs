//! Common Mach-O file payload descriptors from Apple's `loader.h`.

use super::super::{Executable, FormatError, Reader, StructureRecord, u32_at, u64_at};
use crate::ByteSource;

pub(super) fn describe<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    record: &mut StructureRecord,
    at: u64,
    kind: u32,
    index: usize,
) -> Result<(), FormatError> {
    let (name, width, multiplier) = match kind {
        0x3 => ("LC_SYMSEG", 16, 1),
        0x16 => ("LC_TWOLEVEL_HINTS", 16, 4),
        0x1e => ("LC_SEGMENT_SPLIT_INFO", 16, 1),
        0x21 => ("LC_ENCRYPTION_INFO", 20, 1),
        0x26 => ("LC_FUNCTION_STARTS", 16, 1),
        0x2b => ("LC_DYLIB_CODE_SIGN_DRS", 16, 1),
        0x2c => ("LC_ENCRYPTION_INFO_64", 24, 1),
        0x2e => ("LC_LINKER_OPTIMIZATION_HINT", 16, 1),
        0x31 => ("LC_NOTE", 40, 1),
        // These commands contain their metadata within the command range.
        0x6..=0xa | 0x10..=0x11 | 0x17 | 0x1a | 0x2d => return Ok(()),
        _ => {
            if kind == 0x8000_0035 {
                record.name.push_str(" LC_FILESET_ENTRY");
                record.detail = "Nested fileset image stays raw".into();
            }
            image.file_inventory.incomplete = true;
            return Ok(());
        }
    };
    record.name.push_str(&format!(" {name}"));
    if record.record.len != width {
        image.file_inventory.incomplete = true;
        record.detail = format!("Invalid {name} size. The command bytes remain available.");
        return Ok(());
    }
    let mut bytes = [0; 40];
    reader.read_into(at, &mut bytes[..width as usize])?;
    let endian = image.endian;
    let prefix = format!("Command[{index}]");
    let (offset, count, field_start, field_width) = if kind == 0x31 {
        let mut owner = [0; 16];
        owner.copy_from_slice(&bytes[8..24]);
        reader.raw_header_field(image, format!("{prefix}.DataOwner"), owner, at + 8)?;
        (
            u64_at(&bytes, 24, endian),
            u64_at(&bytes, 32, endian),
            24,
            8,
        )
    } else {
        (
            u64::from(u32_at(&bytes, 8, endian)),
            u64::from(u32_at(&bytes, 12, endian)),
            8,
            4,
        )
    };
    let size_name = if kind == 0x16 {
        "HintCount"
    } else {
        "FileSize"
    };
    let mut field = |name, value, relative, width| {
        reader.field(
            image,
            format!("{prefix}.{name}"),
            value,
            at + relative,
            width,
        )
    };
    field("FileOffset", offset, field_start, field_width)?;
    field(size_name, count, field_start + field_width, field_width)?;
    if matches!(kind, 0x21 | 0x2c) {
        field("EncryptionId", u64::from(u32_at(&bytes, 16, endian)), 16, 4)?;
    }
    if kind == 0x2c {
        field("Padding", u64::from(u32_at(&bytes, 20, endian)), 20, 4)?;
    }
    let length = count * multiplier;
    record.detail =
        format!("Declared file offset 0x{offset:X} and length 0x{length:X}. Payload remains raw.");
    if length != 0 {
        let range = reader.range(offset, length);
        if let Err(error) = &range {
            record
                .detail
                .push_str(&format!(" Payload unavailable ({error})."));
        }
        record.target = range.as_ref().ok().copied();
        image.file_inventory.claim(range);
    }
    Ok(())
}
