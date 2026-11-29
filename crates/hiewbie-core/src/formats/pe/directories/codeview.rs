use super::{FileRange, Reader, StructureStatus, relative};
use crate::ByteSource;
use crate::formats::{Endian, FormatError, u16_at, u32_at};

const MAX_PATH_BYTES: usize = 512;
const MAX_DISPLAY_BYTES: usize = 512;

pub(super) fn describe<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    span: FileRange,
    detail: &mut String,
) -> Result<StructureStatus, FormatError> {
    let start = relative(reader, span);
    if span.len < 4 {
        detail.push_str("; truncated CodeView signature");
        return Ok(StructureStatus::Unsupported);
    }
    let signature = reader.read::<4>(start)?;
    let prefix = match &signature {
        b"RSDS" => 24,
        b"NB10" => 16,
        _ => {
            detail.push_str(&format!("; unknown CodeView signature {:02X?}", signature));
            return Ok(StructureStatus::Unsupported);
        }
    };
    if span.len <= prefix {
        detail.push_str("; truncated CodeView reference or missing path");
        return Ok(StructureStatus::Unsupported);
    }
    let mut fields = [0; 24];
    reader.read_into(start, &mut fields[..prefix as usize])?;
    let length = (span.len - prefix).min((MAX_PATH_BYTES + 1) as u64) as usize;
    let mut path = [0; MAX_PATH_BYTES + 1];
    reader.read_into(start + prefix, &mut path[..length])?;
    let Some(end) = path[..length].iter().position(|byte| *byte == 0) else {
        detail.push_str("; unterminated CodeView path or path exceeds 512 bytes");
        return Ok(StructureStatus::Unsupported);
    };
    if end == 0 {
        detail.push_str("; empty CodeView path");
        return Ok(StructureStatus::Unsupported);
    }
    let path = String::from_utf8_lossy(&path[..end]);
    let mut end = path.len().min(MAX_DISPLAY_BYTES);
    while !path.is_char_boundary(end) {
        end -= 1;
    }
    let word = |at| u32_at(&fields, at, Endian::Little);
    let half = |at| u16_at(&fields, at, Endian::Little);
    if prefix == 24 {
        detail.push_str(&format!(
            "; CodeView RSDS GUID {:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}; age {}",
            word(4), half(8), half(10), fields[12], fields[13], fields[14], fields[15], fields[16], fields[17], fields[18], fields[19], word(20)
        ));
    } else {
        detail.push_str(&format!(
            "; CodeView NB10 offset 0x{:X}; signature 0x{:08X}; age {}",
            word(4),
            word(8),
            word(12)
        ));
    }
    detail.push_str(&format!("; external PDB path {}", &path[..end]));
    if end < path.len() {
        detail.push('…');
    }
    detail.push_str("; external symbols not loaded");
    Ok(StructureStatus::Interpreted)
}
