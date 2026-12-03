use super::{Data, row};
use crate::ByteSource;
use crate::MAX_READ_BYTES;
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
    let mut load = RebaseLoad::default();
    loop {
        let mut budget = MAX_READ_BYTES;
        if load.step(reader, image, metadata, data, output, &mut budget)? {
            return Ok(());
        }
    }
}

#[derive(Debug)]
struct Run {
    count: u64,
    stride: u64,
    width: u64,
    at: u64,
    record_size: u64,
    type_name: &'static str,
}

#[derive(Debug, Default)]
pub(super) struct RebaseLoad {
    cursor: usize,
    segment: Option<usize>,
    offset: u64,
    kind: u8,
    run: Option<Run>,
    stored: [u8; 8],
    filled: usize,
    padding: Option<u64>,
}

impl RebaseLoad {
    pub(super) fn step<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &Executable,
        metadata: &Metadata,
        data: Data<'_>,
        output: &mut SymbolTable,
        budget: &mut usize,
    ) -> Result<bool, FormatError> {
        for _ in 0..128 {
            if let Some(run) = &mut self.run {
                if *budget == 0 {
                    return Ok(false);
                }
                let owner = self
                    .segment
                    .and_then(|index| metadata.segments.get(index))
                    .ok_or_else(|| reader.invalid("Mach-O rebase lacks a segment", run.at))?;
                let (slot, file) = owner.pointer(image, reader, self.offset, run.width, run.at)?;
                let width = run.width as usize;
                let count = (*budget).min(width - self.filled);
                let end = self.filled + count;
                reader.read_into(
                    file + self.filled as u64,
                    &mut self.stored[self.filled..end],
                )?;
                *budget -= count;
                self.filled = end;
                if end < width {
                    return Ok(false);
                }
                let value = if width == 8 {
                    u64_at(&self.stored, 0, image.endian)
                } else {
                    u64::from(u32_at(&self.stored, 0, image.endian))
                };
                let mut entry = row(
                    reader,
                    SymbolKind::Fixup,
                    "Rebase".into(),
                    run.at,
                    run.record_size,
                    format!(
                        "{}; {} 0x{:X}; stored value 0x{value:X}; runtime value unavailable",
                        data.label,
                        run.type_name,
                        slot.get()
                    ),
                )?;
                let address = VirtualAddress::new(value);
                if self.kind == 1 && reader.va(image, address, 1).is_ok() {
                    entry.target = SymbolTarget::Virtual(address);
                    if let Some(sources) = &mut output.dyld_reference_sources {
                        sources.pointers.push(PointerRelocation {
                            source: reader.range(file, run.width)?,
                            record: entry.record,
                            value: RelocatedValue::Stored,
                        });
                    }
                }
                reader.push(output, entry)?;
                self.offset = self
                    .offset
                    .checked_add(run.stride)
                    .ok_or_else(|| reader.invalid("Mach-O rebase offset overflows", run.at))?;
                self.filled = 0;
                run.count -= 1;
                if run.count == 0 {
                    self.run = None;
                }
            } else if self.cursor == data.bytes.len() {
                // Apple ld can finish the declared stream without appending DONE.
                return Ok(true);
            } else if let Some(at) = self.padding {
                let end = (self.cursor + 128).min(data.bytes.len());
                if data.bytes[self.cursor..end].iter().any(|byte| *byte != 0) {
                    return Err(reader.invalid("nonzero bytes after Mach-O rebase DONE", at));
                }
                self.cursor = end;
            } else {
                self.opcode(
                    reader,
                    u64::from(image.bitness / 8),
                    metadata,
                    data,
                    output.entries.len(),
                )?;
            }
        }
        Ok(false)
    }

    fn opcode<S: ByteSource>(
        &mut self,
        reader: &Reader<'_, S>,
        pointer: u64,
        metadata: &Metadata,
        data: Data<'_>,
        entries: usize,
    ) -> Result<(), FormatError> {
        let mut cursor = data.cursor(self.cursor);
        let at = cursor.at();
        let opcode = cursor.byte(reader)?;
        let immediate = opcode & 0xf;
        let overflow = || reader.invalid("Mach-O rebase offset overflows", at);
        let run = match opcode & 0xf0 {
            0 if immediate == 0 => {
                self.padding = Some(cursor.at());
                None
            }
            0x10 => {
                if !matches!(immediate, 1..=3) {
                    return Err(reader.invalid("unsupported Mach-O rebase type", at));
                }
                self.kind = immediate;
                None
            }
            0x20 => {
                let index = usize::from(immediate);
                let owner = metadata
                    .segments
                    .get(index)
                    .ok_or_else(|| reader.invalid("Mach-O rebase segment index is invalid", at))?;
                let offset = cursor.uleb(reader)?;
                if offset > owner.memory_size {
                    return Err(reader.invalid("Mach-O rebase offset is outside its segment", at));
                }
                self.offset = offset;
                self.segment = Some(index);
                None
            }
            0x30 | 0x40 => {
                if self.segment.is_none() {
                    return Err(reader.invalid("Mach-O rebase address change has no segment", at));
                }
                let delta = if opcode & 0xf0 == 0x30 {
                    cursor.uleb(reader)?
                } else {
                    u64::from(immediate) * pointer
                };
                self.offset = self.offset.checked_add(delta).ok_or_else(overflow)?;
                None
            }
            0x50 => Some((u64::from(immediate), 0)),
            0x60 => Some((cursor.uleb(reader)?, 0)),
            0x70 => Some((1, cursor.uleb(reader)?)),
            0x80 => Some((cursor.uleb(reader)?, cursor.uleb(reader)?)),
            _ => return Err(reader.invalid("invalid Mach-O rebase opcode", at)),
        };
        self.cursor = cursor.pos;
        if let Some((count, skip)) = run {
            if count > MAX_SYMBOLS.saturating_sub(entries) as u64 {
                return Err(FormatError::Limit {
                    resource: "Mach-O rebase records",
                    limit: MAX_SYMBOLS,
                });
            }
            let stride = pointer.checked_add(skip).ok_or_else(overflow)?;
            if self.segment.is_none() {
                return Err(reader.invalid("Mach-O rebase lacks a segment", at));
            }
            let (width, type_name) = match self.kind {
                1 => (pointer, "pointer slot"),
                2 => (4, "text absolute32 field"),
                3 => (4, "text pcrel32 field"),
                _ => return Err(reader.invalid("Mach-O rebase lacks a type", at)),
            };
            if count != 0 {
                self.run = Some(Run {
                    count,
                    stride,
                    width,
                    at,
                    record_size: cursor.at() - at,
                    type_name,
                });
            }
        }
        Ok(())
    }
}
