//! Checked starts and stored pointers for the non-page-based firmware chains.

use super::{
    BTreeMap, Chain, Data, Endian, Executable, FormatError, Layout, MAX_READ_BYTES, MAX_SYMBOLS,
    Machine, Metadata, Reader, SymbolKind, SymbolTable, SymbolTarget, Value, VirtualAddress,
    decode, read_part, row, u32_at,
};
use crate::ByteSource;
use crate::formats::macho::dyld::FirmwareStarts;

const HEADER_SIZE: usize = 8;
const STRIDE: u64 = 4;

pub(in crate::symbols::macho::dyld) fn parse_firmware<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    metadata: &Metadata,
    starts: FirmwareStarts,
    data: Data<'_>,
    output: &mut SymbolTable,
) -> Result<(), FormatError> {
    let mut load = FirmwareLoad::new(starts);
    loop {
        let mut budget = MAX_READ_BYTES;
        if load.step(reader, image, metadata, data, output, &mut budget)? {
            return Ok(());
        }
    }
}

#[derive(Debug)]
pub(in crate::symbols::macho::dyld) struct FirmwareLoad {
    starts: FirmwareStarts,
    plan: Option<Plan>,
    next_start: usize,
    word: Option<Word>,
    visited: BTreeMap<u64, u64>,
}

#[derive(Clone, Copy, Debug)]
struct Plan {
    format: u16,
    width: u64,
    count: usize,
}

#[derive(Debug)]
struct Word {
    offset: u64,
    address: VirtualAddress,
    file: u64,
    segment: usize,
    bytes: [u8; 8],
    filled: usize,
}

impl FirmwareLoad {
    pub(in crate::symbols::macho::dyld) fn new(starts: FirmwareStarts) -> Self {
        Self {
            starts,
            plan: None,
            next_start: 0,
            word: None,
            visited: BTreeMap::new(),
        }
    }

    pub(in crate::symbols::macho::dyld) fn step<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &Executable,
        metadata: &Metadata,
        data: Data<'_>,
        output: &mut SymbolTable,
        budget: &mut usize,
    ) -> Result<bool, FormatError> {
        let plan = if let Some(plan) = self.plan {
            plan
        } else {
            let plan = Plan::read(reader, image, data)?;
            let units = if self.starts.vm_offsets {
                "virtual"
            } else {
                "file"
            };
            reader.push(
                output,
                row(
                    reader,
                    SymbolKind::Fixup,
                    "Firmware chain starts".into(),
                    data.offset,
                    HEADER_SIZE as u64,
                    format!(
                        "format {}; {} {units} offsets relative to __TEXT",
                        plan.format, plan.count
                    ),
                )?,
            )?;
            self.plan = Some(plan);
            plan
        };
        if let Some(word) = &mut self.word {
            if !read_part(
                reader,
                word.file,
                &mut word.bytes[..plan.width as usize],
                &mut word.filled,
                budget,
            )? {
                return Ok(false);
            }
            let encoded = u64::from_le_bytes(word.bytes);
            let pointer = decode(reader, plan.format, encoded, word.file)?;
            if matches!(pointer.value, Value::Bind { .. }) {
                return Err(
                    reader.invalid("Mach-O firmware chain has no bind ordinal table", word.file)
                );
            }
            let layout = Layout {
                image,
                metadata,
                imports: &[],
            };
            Chain {
                layout: &layout,
                label: data.label,
                format: plan.format,
                base: self.starts.text_vm,
                max_valid_pointer: 0,
            }
            .emit(
                reader,
                encoded,
                pointer,
                (word.address, word.file, plan.width),
                output,
            )?;
            let source = word.file;
            let offset = word
                .offset
                .checked_add(u64::from(pointer.next) * STRIDE)
                .ok_or_else(|| reader.invalid("Mach-O firmware chain offset overflows", source))?;
            let segment = word.segment;
            self.word = if pointer.next == 0 {
                None
            } else {
                let next = self.checked_word(reader, &layout, data, plan, offset, source)?;
                if self.starts.vm_offsets && next.segment != segment {
                    return Err(
                        reader.invalid("Mach-O firmware virtual chain crosses a segment", source)
                    );
                }
                Some(next)
            };
            return Ok(false);
        }
        if self.next_start == plan.count {
            return Ok(true);
        }
        let index = HEADER_SIZE + self.next_start * 4;
        let offset = u64::from(u32_at(data.bytes, index, Endian::Little));
        let source = data.at(index);
        let layout = Layout {
            image,
            metadata,
            imports: &[],
        };
        let word = self.checked_word(reader, &layout, data, plan, offset, source)?;
        let mut start = row(
            reader,
            SymbolKind::Fixup,
            format!("Firmware chain start {}", self.next_start + 1),
            source,
            4,
            format!(
                "stored offset 0x{offset:X}; slot VA 0x{:X}",
                word.address.get()
            ),
        )?;
        start.target = SymbolTarget::File(reader.range(word.file, plan.width)?.offset);
        reader.push(output, start)?;
        self.word = Some(word);
        self.next_start += 1;
        Ok(false)
    }

    fn checked_word<S: ByteSource>(
        &mut self,
        reader: &Reader<'_, S>,
        layout: &Layout<'_>,
        data: Data<'_>,
        plan: Plan,
        offset: u64,
        source: u64,
    ) -> Result<Word, FormatError> {
        let invalid = || {
            reader.invalid(
                "Mach-O firmware chain slot is unaligned, ambiguous, or lacks file backing",
                source,
            )
        };
        let file = if self.starts.vm_offsets {
            let va = self
                .starts
                .text_vm
                .checked_add(offset)
                .ok_or_else(invalid)?;
            reader
                .va(layout.image, VirtualAddress::new(va), plan.width)
                .map_err(|_| invalid())?
        } else {
            self.starts
                .text_file
                .checked_add(offset)
                .ok_or_else(invalid)?
        };
        let end = file.checked_add(plan.width).ok_or_else(invalid)?;
        let mut touching = layout
            .metadata
            .segments
            .iter()
            .enumerate()
            .filter(|(_, segment)| {
                segment.file_size != 0
                    && segment.file < end
                    && file < segment.file.saturating_add(segment.file_size)
            });
        let (segment, owner) = touching
            .next()
            .filter(|_| touching.next().is_none())
            .ok_or_else(invalid)?;
        let relative = file
            .checked_sub(owner.file)
            .and_then(|offset| offset.checked_add(owner.backing))
            .ok_or_else(invalid)?;
        let (address, checked) =
            owner.pointer(layout.image, reader, relative, plan.width, source)?;
        if file != checked || !file.is_multiple_of(STRIDE) || !address.get().is_multiple_of(STRIDE)
        {
            return Err(invalid());
        }
        if (file < data.at(data.bytes.len()) && data.offset < end)
            || self
                .visited
                .range(..end)
                .next_back()
                .is_some_and(|(_, prev_end)| *prev_end > file)
        {
            return Err(
                reader.invalid("overlapping or repeated Mach-O firmware chain slot", source)
            );
        }
        self.visited.insert(file, end);
        Ok(Word {
            offset,
            address,
            file,
            segment,
            bytes: [0; 8],
            filled: 0,
        })
    }
}

impl Plan {
    fn read<S: ByteSource>(
        reader: &Reader<'_, S>,
        image: &Executable,
        data: Data<'_>,
    ) -> Result<Self, FormatError> {
        if data.bytes.len() < HEADER_SIZE || image.endian != Endian::Little {
            return Err(reader.invalid(
                "unsupported Mach-O firmware chain header or byte order",
                data.offset,
            ));
        }
        let format = u32_at(data.bytes, 0, Endian::Little);
        let width = match (format, image.bitness, image.machine) {
            (5, 32, Machine::Arm | Machine::X86) => 4,
            (6, 64, Machine::Aarch64 | Machine::X86_64) | (7, 64, Machine::Aarch64) => 8,
            _ => {
                return Err(reader.invalid(
                    "unsupported Mach-O firmware chained pointer format",
                    data.offset,
                ));
            }
        };
        let count = u32_at(data.bytes, 4, Endian::Little) as usize;
        if count > MAX_SYMBOLS || count > (data.bytes.len() - HEADER_SIZE) / 4 {
            return Err(reader.invalid("invalid Mach-O firmware chain start count", data.at(4)));
        }
        Ok(Self {
            format: format as u16,
            width,
            count,
        })
    }
}
