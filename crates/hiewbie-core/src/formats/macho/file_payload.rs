//! Common Mach-O file payload descriptors from Apple's `loader.h`.

use super::super::{Executable, FormatError, Reader, StructureRecord, u32_at, u64_at};
use crate::ByteSource;

pub(super) fn describe<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    record: &mut StructureRecord,
    at: u64,
    kind: u32,
) -> Result<(), FormatError> {
    let (name, width, multiplier) = match kind {
        0x3 => ("LC_SYMSEG", 16, 1),
        0x16 => ("LC_TWOLEVEL_HINTS", 16, 4),
        0x1e => ("LC_SEGMENT_SPLIT_INFO", 16, 1),
        0x21 => ("LC_ENCRYPTION_INFO", 20, 1),
        0x26 => ("LC_FUNCTION_STARTS", 16, 1),
        0x29 => ("LC_DATA_IN_CODE", 16, 1),
        0x2b => ("LC_DYLIB_CODE_SIGN_DRS", 16, 1),
        0x2c => ("LC_ENCRYPTION_INFO_64", 24, 1),
        0x2e => ("LC_LINKER_OPTIMIZATION_HINT", 16, 1),
        0x31 => ("LC_NOTE", 40, 1),
        // These commands contain their metadata within the command range.
        0x6..=0xa
        | 0xc..=0x15
        | 0x17
        | 0x1a
        | 0x1b
        | 0x20
        | 0x24
        | 0x25
        | 0x27
        | 0x2a
        | 0x2d
        | 0x2f
        | 0x30
        | 0x32
        | 0x8000_0018
        | 0x8000_001c
        | 0x8000_001f
        | 0x8000_0023 => return Ok(()),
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
    let (offset, length) = if kind == 0x31 {
        (u64_at(&bytes, 24, endian), u64_at(&bytes, 32, endian))
    } else {
        (
            u64::from(u32_at(&bytes, 8, endian)),
            u64::from(u32_at(&bytes, 12, endian)) * multiplier,
        )
    };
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
