use super::{Data, row};
use crate::ByteSource;
use crate::formats::{Executable, FormatError, PointerRelocation, RelocatedValue, VirtualAddress};
use crate::symbols::macho::Metadata;
use crate::symbols::{MAX_SYMBOLS, Reader, SymbolKind, SymbolTable, SymbolTarget, u32_at, u64_at};

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    metadata: &Metadata,
    data: Data<'_>,
    output: &mut SymbolTable,
) -> Result<(), FormatError> {
    let mut cursor = data.cursor(0);
    let pointer = u64::from(image.bitness / 8);
    let mut segment = None;
    let mut offset = 0u64;
    let mut kind = 0;
    while cursor.pos < data.bytes.len() {
        let at = cursor.at();
        let opcode = cursor.byte(reader)?;
        let immediate = opcode & 0xf;
        let overflow = || reader.invalid("Mach-O rebase offset overflows", at);
        let (count, skip) = match opcode & 0xf0 {
            0 if immediate == 0 => {
                if data.bytes[cursor.pos..].iter().any(|byte| *byte != 0) {
                    return Err(
                        reader.invalid("nonzero bytes after Mach-O rebase DONE", cursor.at())
                    );
                }
                return Ok(());
            }
            0x10 => {
                if !matches!(immediate, 1..=3) {
                    return Err(reader.invalid("unsupported Mach-O rebase type", at));
                }
                kind = immediate;
                continue;
            }
            0x20 => {
                let index = usize::from(immediate);
                let owner = metadata
                    .segments
                    .get(index)
                    .ok_or_else(|| reader.invalid("Mach-O rebase segment index is invalid", at))?;
                offset = cursor.uleb(reader)?;
                if offset > owner.memory_size {
                    return Err(reader.invalid("Mach-O rebase offset is outside its segment", at));
                }
                segment = Some(owner);
                continue;
            }
            0x30 | 0x40 => {
                if segment.is_none() {
                    return Err(reader.invalid("Mach-O rebase address change has no segment", at));
                }
                let delta = if opcode & 0xf0 == 0x30 {
                    cursor.uleb(reader)?
                } else {
                    u64::from(immediate) * pointer
                };
                offset = offset.checked_add(delta).ok_or_else(overflow)?;
                continue;
            }
            0x50 => (u64::from(immediate), 0),
            0x60 => (cursor.uleb(reader)?, 0),
            0x70 => (1, cursor.uleb(reader)?),
            0x80 => (cursor.uleb(reader)?, cursor.uleb(reader)?),
            _ => return Err(reader.invalid("invalid Mach-O rebase opcode", at)),
        };
        if count > MAX_SYMBOLS.saturating_sub(output.entries.len()) as u64 {
            return Err(FormatError::Limit {
                resource: "Mach-O rebase records",
                limit: MAX_SYMBOLS,
            });
        }
        let stride = pointer.checked_add(skip).ok_or_else(overflow)?;
        let owner = segment.ok_or_else(|| reader.invalid("Mach-O rebase lacks a segment", at))?;
        let (width, type_name) = match kind {
            1 => (pointer, "pointer slot"),
            2 => (4, "text absolute32 field"),
            3 => (4, "text pcrel32 field"),
            _ => return Err(reader.invalid("Mach-O rebase lacks a type", at)),
        };
        for _ in 0..count {
            let (slot, file) = owner.pointer(image, reader, offset, width, at)?;
            let value = if width == 8 {
                u64_at(&reader.read::<8>(file)?, 0, image.endian)
            } else {
                u64::from(u32_at(&reader.read::<4>(file)?, 0, image.endian))
            };
            let mut entry = row(
                reader,
                SymbolKind::Fixup,
                "Rebase".into(),
                at,
                cursor.at() - at,
                format!(
                    "{}; {type_name} 0x{:X}; stored value 0x{value:X}; runtime value unavailable",
                    data.label,
                    slot.get()
                ),
            )?;
            if kind == 1 {
                let address = VirtualAddress::new(value);
                if reader.va(image, address, 1).is_ok() {
                    entry.target = SymbolTarget::Virtual(address);
                    if let Some(sources) = &mut output.dyld_reference_sources {
                        sources.pointers.push(PointerRelocation {
                            source: reader.range(file, width)?,
                            record: entry.record,
                            value: RelocatedValue::Stored,
                        });
                    }
                }
            }
            reader.push(output, entry)?;
            offset = offset
                .checked_add(stride)
                .ok_or_else(|| reader.invalid("Mach-O rebase offset overflows", at))?;
        }
    }
    // The load command declares the stream length. Apple ld can end it at
    // the last complete opcode without appending DONE.
    Ok(())
}
