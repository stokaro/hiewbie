use super::{Data, Segment, library, preferred_base, row, signed_bits};
use crate::ByteSource;
use crate::formats::{
    Endian, Executable, FormatError, Machine, PointerRelocation, RelocatedValue, VirtualAddress,
};
use crate::symbols::macho::Metadata;
use crate::symbols::{
    MAX_SYMBOLS, Reader, Symbol, SymbolKind, SymbolTable, SymbolTarget, u16_at, u32_at, u64_at,
};
use std::collections::BTreeMap;

const COMMON_HEADER_SIZE: usize = 28;
const STARTS_HEADER_SIZE: usize = 22;

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    metadata: &Metadata,
    data: Data<'_>,
    output: &mut SymbolTable,
) -> Result<(), FormatError> {
    let mut cursor = data.cursor(0);
    let header = cursor.take(COMMON_HEADER_SIZE, reader)?;
    let endian = image.endian;
    let field = |offset| u32_at(header, offset, endian);
    if field(0) != 0 {
        return Err(reader.invalid("unsupported Mach-O chained fixups version", data.offset));
    }
    let starts = field(4) as usize;
    let imports_offset = field(8) as usize;
    let symbols_offset = field(12) as usize;
    let count = field(16) as usize;
    if starts < COMMON_HEADER_SIZE
        || starts >= data.bytes.len()
        || [imports_offset, symbols_offset]
            .iter()
            .any(|offset| *offset != 0 && (*offset < starts || *offset > data.bytes.len()))
        || (imports_offset != 0 && symbols_offset != 0 && imports_offset > symbols_offset)
    {
        return Err(reader.invalid(
            "invalid Mach-O chained fixups table offsets",
            data.offset + 4,
        ));
    }
    let starts_end = [imports_offset, symbols_offset]
        .into_iter()
        .filter(|offset| *offset != 0)
        .min()
        .unwrap_or(data.bytes.len());
    let starts_data = Data {
        bytes: &data.bytes[..starts_end],
        ..data
    };
    let imports = imports(
        reader,
        endian,
        metadata,
        data,
        ImportTable {
            offset: imports_offset,
            strings: symbols_offset,
            count,
            format: field(20),
            symbols_format: field(24),
        },
    )?;
    let layout = Layout {
        image,
        metadata,
        imports: &imports,
    };
    parse_starts(reader, &layout, starts_data, starts, output)?;
    for (index, import) in imports.iter().enumerate() {
        let mut entry = row(
            reader,
            SymbolKind::Import,
            import.name.clone(),
            import.record,
            import.width,
            format!(
                "{}; import table entry {index}; addend {}; runtime value unavailable",
                data.label, import.addend
            ),
        )?;
        import.describe(&mut entry);
        reader.push(output, entry)?;
    }
    Ok(())
}

struct Import {
    name: String,
    library: String,
    ordinal: Option<u64>,
    weak: bool,
    addend: i64,
    record: u64,
    width: u64,
}

impl Import {
    fn describe(&self, entry: &mut Symbol) {
        entry.library = Some(self.library.clone());
        entry.ordinal = self.ordinal;
        if self.weak {
            entry.detail.push_str("; weak import");
        }
    }
}

struct ImportTable {
    offset: usize,
    strings: usize,
    count: usize,
    format: u32,
    symbols_format: u32,
}

fn imports(
    reader: &Reader<'_, impl ByteSource>,
    endian: Endian,
    metadata: &Metadata,
    data: Data<'_>,
    table: ImportTable,
) -> Result<Vec<Import>, FormatError> {
    if table.count == 0 {
        return Ok(Vec::new());
    }
    if table.count > MAX_SYMBOLS {
        return Err(FormatError::Limit {
            resource: "Mach-O chained imports",
            limit: MAX_SYMBOLS,
        });
    }
    let width = match table.format {
        1 => 4,
        2 => 8,
        3 => 16,
        _ => {
            return Err(
                reader.invalid("unsupported Mach-O chained import format", data.offset + 20)
            );
        }
    };
    if table.symbols_format != 0 {
        return Err(reader.invalid(
            "unsupported Mach-O chained symbol pool encoding",
            data.offset + 24,
        ));
    }
    let end = table.offset + table.count * width;
    if table.offset < COMMON_HEADER_SIZE || end > table.strings {
        return Err(reader.invalid(
            "Mach-O chained imports overlap another table",
            data.at(table.offset),
        ));
    }
    let mut cursor = data.cursor(table.offset);
    let mut names = Vec::with_capacity(table.count);
    let mut text_bytes = 0;
    for _ in 0..table.count {
        let record = cursor.at();
        let bytes = cursor.take(width, reader)?;
        let (bits, weak, offset, addend, ordinal_width) = if width == 16 {
            let word = u64_at(bytes, 0, endian);
            if (word >> 17) & 0x7fff != 0 {
                return Err(
                    reader.invalid("reserved Mach-O chained import bits are nonzero", record)
                );
            }
            (
                word & 0xffff,
                word & 0x1_0000 != 0,
                word >> 32,
                u64_at(bytes, 8, endian) as i64,
                16,
            )
        } else {
            let word = u64::from(u32_at(bytes, 0, endian));
            let addend = if width == 8 {
                i64::from(u32_at(bytes, 4, endian) as i32)
            } else {
                0
            };
            (word & 0xff, word & 0x100 != 0, word >> 9, addend, 8)
        };
        let raw_ordinal = if bits >= (1 << ordinal_width) - 15 {
            signed_bits(bits, ordinal_width)
        } else {
            bits as i64
        };
        let (library, ordinal) = library(reader, metadata, raw_ordinal, record)?;
        let offset = usize::try_from(offset)
            .ok()
            .and_then(|offset| table.strings.checked_add(offset))
            .filter(|offset| *offset < data.bytes.len())
            .ok_or_else(|| reader.invalid("Mach-O chained import name index is invalid", record))?;
        let name = data.cursor(offset).name(reader)?;
        if name.is_empty() {
            return Err(reader.invalid("empty Mach-O chained import name", data.at(offset)));
        }
        let name = String::from_utf8_lossy(name).into_owned();
        // Repeated name offsets can otherwise amplify the bounded pool.
        text_bytes += name.len() + library.len();
        if text_bytes > super::MAX_PAYLOAD_BYTES {
            return Err(FormatError::Limit {
                resource: "Mach-O chained import name text",
                limit: super::MAX_PAYLOAD_BYTES,
            });
        }
        names.push(Import {
            name,
            library: library.to_owned(),
            ordinal,
            weak,
            addend,
            record,
            width: width as u64,
        });
    }
    Ok(names)
}

struct Layout<'a> {
    image: &'a Executable,
    metadata: &'a Metadata,
    imports: &'a [Import],
}

fn parse_starts<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    layout: &Layout<'_>,
    data: Data<'_>,
    starts: usize,
    output: &mut SymbolTable,
) -> Result<(), FormatError> {
    let endian = layout.image.endian;
    let mut cursor = data.cursor(starts);
    let count = u32_at(cursor.take(4, reader)?, 0, endian) as usize;
    if count > layout.metadata.segments.len() {
        return Err(reader.invalid(
            "Mach-O chained starts segment count is invalid",
            data.at(starts),
        ));
    }
    let index = cursor.take(count * 4, reader)?;
    let index_end = cursor.pos;
    let mut spans = BTreeMap::new();
    for (number, segment) in layout.metadata.segments[..count].iter().enumerate() {
        let relative = u32_at(index, number * 4, endian) as usize;
        if relative == 0 {
            continue;
        }
        let offset = starts
            .checked_add(relative)
            .filter(|offset| *offset >= index_end)
            .ok_or_else(|| {
                reader.invalid(
                    "invalid Mach-O chained segment-info offset",
                    data.at(starts + 4 + number * 4),
                )
            })?;
        let mut cursor = data.cursor(offset);
        let size = u32_at(cursor.take(4, reader)?, 0, endian) as usize;
        if size < STARTS_HEADER_SIZE || !size.is_multiple_of(2) {
            return Err(reader.invalid("invalid Mach-O chained segment-info size", data.at(offset)));
        }
        cursor.take(size - 4, reader)?;
        let end = cursor.pos;
        if spans
            .range(..=offset)
            .next_back()
            .is_some_and(|(_, previous_end)| *previous_end > offset)
            || spans.range(offset..end).next().is_some()
        {
            return Err(
                reader.invalid("overlapping Mach-O chained segment starts", data.at(offset))
            );
        }
        spans.insert(offset, end);
        let info = Data {
            bytes: &data.bytes[offset..end],
            offset: data.at(offset),
            label: data.label,
        };
        super::preserve_independent(
            reader,
            output,
            &format!("{} segment {number}", data.label),
            |reader, output| parse_segment(reader, layout, segment, info, output),
        )?;
    }
    Ok(())
}

struct Pages<'a> {
    layout: &'a Layout<'a>,
    segment: &'a Segment,
    info: Data<'a>,
    format: u16,
    size: u64,
    base: u64,
    max_valid_pointer: u64,
}

fn parse_segment<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    layout: &Layout<'_>,
    segment: &Segment,
    info: Data<'_>,
    output: &mut SymbolTable,
) -> Result<(), FormatError> {
    let endian = layout.image.endian;
    let bytes = info.bytes;
    let size = u64::from(u16_at(bytes, 4, endian));
    let format = u16_at(bytes, 6, endian);
    let base = preferred_base(reader, layout.metadata, info.offset)?;
    let segment_offset = u64_at(bytes, 8, endian);
    let max_valid_pointer = u64::from(u32_at(bytes, 16, endian));
    let page_count = usize::from(u16_at(bytes, 20, endian));
    let values = &bytes[STARTS_HEADER_SIZE..];
    let entries = values.len() / 2;
    if !matches!(size, 0x1000 | 0x4000)
        || page_count > entries
        || base.checked_add(segment_offset) != Some(segment.address)
        || page_count as u64 > segment.memory_size.div_ceil(size)
    {
        return Err(reader.invalid(
            "invalid Mach-O chained segment page geometry",
            info.offset + 4,
        ));
    }
    if !matches!(format, 1 | 2 | 3 | 6 | 9 | 12)
        || (format == 3) != (layout.image.bitness == 32)
        || endian != Endian::Little
    {
        if let Some(sources) = &mut output.dyld_reference_sources {
            sources.incomplete = true;
        }
        let mut entry = row(
            reader,
            SymbolKind::Fixup,
            format!("Pointer format {format}"),
            info.offset,
            bytes.len() as u64,
            format!(
                "{}; unsupported pointer encoding or image byte order/width; no inferred slots",
                info.label
            ),
        )?;
        entry.detail.push_str(&format!("; {page_count} pages"));
        return reader.push(output, entry);
    }
    let pages = Pages {
        layout,
        segment,
        info,
        format,
        size,
        base,
        max_valid_pointer,
    };
    let mut overflow_used = vec![false; entries];
    for page in 0..page_count {
        let value = u16_at(values, page * 2, endian);
        if value == 0xffff {
            continue;
        }
        let mut visited = BTreeMap::new();
        let page_offset = page as u64 * size;
        if value & 0x8000 == 0 {
            pages.walk(reader, (page_offset, value, page), &mut visited, output)?;
            continue;
        }
        let mut index = usize::from(value & 0x7fff);
        loop {
            if index < page_count
                || index >= entries
                || std::mem::replace(&mut overflow_used[index], true)
            {
                return Err(reader.invalid(
                    "invalid or repeated Mach-O chained overflow start",
                    info.at(STARTS_HEADER_SIZE + page * 2),
                ));
            }
            let entry = u16_at(values, index * 2, endian);
            pages.walk(
                reader,
                (page_offset, entry & 0x7fff, index),
                &mut visited,
                output,
            )?;
            if entry & 0x8000 != 0 {
                break;
            }
            index += 1;
        }
    }
    Ok(())
}

impl Pages<'_> {
    fn walk<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        start: (u64, u16, usize),
        visited: &mut BTreeMap<u64, u64>,
        output: &mut SymbolTable,
    ) -> Result<(), FormatError> {
        let (page_offset, start, index) = start;
        let mut in_page = u64::from(start);
        let width = if self.format == 3 { 4 } else { 8 };
        let stride = if matches!(self.format, 1 | 9 | 12) {
            8
        } else {
            4
        };
        let mut origin = self.info.at(STARTS_HEADER_SIZE + index * 2);
        loop {
            if in_page % stride != 0 || in_page > self.size - width {
                return Err(reader.invalid(
                    "Mach-O chained pointer is unaligned or crosses its page",
                    origin,
                ));
            }
            if visited
                .range(..in_page + width)
                .next_back()
                .is_some_and(|(_, end)| *end > in_page)
            {
                return Err(
                    reader.invalid("overlapping or repeated Mach-O chained pointer", origin)
                );
            }
            visited.insert(in_page, in_page + width);
            let (slot, file) = self.segment.pointer(
                self.layout.image,
                reader,
                page_offset + in_page,
                width,
                origin,
            )?;
            let word = if width == 4 {
                u64::from(u32::from_le_bytes(reader.read::<4>(file)?))
            } else {
                u64::from_le_bytes(reader.read::<8>(file)?)
            };
            let pointer = decode(reader, self.format, word, file)?;
            self.emit(reader, word, pointer, (slot, file, width), output)?;
            if pointer.next == 0 {
                return Ok(());
            }
            in_page += u64::from(pointer.next) * stride;
            origin = file;
        }
    }

    fn emit<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        word: u64,
        pointer: Pointer,
        location: (VirtualAddress, u64, u64),
        output: &mut SymbolTable,
    ) -> Result<(), FormatError> {
        let (slot, at, width) = location;
        let mut detail = format!(
            "{}; format {}; slot 0x{:X}; encoded 0x{word:X}",
            self.info.label,
            self.format,
            slot.get()
        );
        if let Some(auth) = pointer.auth {
            detail.push_str(&format!(
                "; authenticated key {}, diversity 0x{:04X}, address diversity {}",
                auth.key, auth.diversity, auth.address_diversity
            ));
        }
        let mut entry = match pointer.value {
            Value::Bind { index, addend } => {
                let import = self.layout.imports.get(index).ok_or_else(|| {
                    reader.invalid("Mach-O chained bind import ordinal is invalid", at)
                })?;
                detail.push_str(&format!("; import {index}; table addend {}; pointer addend {addend}; runtime value unavailable", import.addend));
                let mut entry = row(
                    reader,
                    SymbolKind::Import,
                    import.name.clone(),
                    at,
                    width,
                    detail,
                )?;
                import.describe(&mut entry);
                entry.target = SymbolTarget::ImportSlot(slot);
                entry
            }
            Value::Rebase {
                target,
                relative,
                top,
            } => {
                let nonpointer = self.format == 3
                    && self.max_valid_pointer != 0
                    && target > self.max_valid_pointer;
                let mut target_to_follow = SymbolTarget::Unavailable;
                let mut reference = None;
                let name = if nonpointer {
                    let bias = ((1 << 26) + self.max_valid_pointer) / 2;
                    let value = (target as u32).wrapping_sub(bias as u32);
                    detail.push_str(&format!("; 32-bit non-pointer value 0x{value:X}"));
                    "Non-pointer"
                } else {
                    let address = if relative {
                        self.base.checked_add(target)
                    } else {
                        Some(target)
                    }
                    .ok_or_else(|| reader.invalid("Mach-O chained rebase target overflows", at))?;
                    let address = VirtualAddress::new(address);
                    detail.push_str(&format!("; preferred rebase target 0x{:X}; high byte 0x{top:02X}; runtime value unavailable", address.get()));
                    let image = self.layout.image;
                    if top == 0
                        && let Ok(file) = reader.va(image, address, 1)
                    {
                        if pointer.auth.is_none() {
                            target_to_follow = SymbolTarget::Virtual(address);
                            reference = Some(RelocatedValue::Preferred(address));
                        } else if output.dyld_reference_sources.is_some()
                            && image.machine == Machine::Aarch64
                            && image.file_to_va(reader.range(file, 1)?.offset) == Ok(address)
                        {
                            // Authentication changes the runtime pointer. The
                            // local target offset still names preferred file bytes.
                            reference = Some(RelocatedValue::AuthenticatedPreferred(address));
                        }
                    }
                    "Rebase"
                };
                let mut entry = row(
                    reader,
                    SymbolKind::Fixup,
                    name.to_owned(),
                    at,
                    width,
                    detail,
                )?;
                entry.target = target_to_follow;
                if let Some(value) = reference
                    && let Some(sources) = &mut output.dyld_reference_sources
                {
                    sources.pointers.push(PointerRelocation {
                        source: entry.record,
                        record: entry.record,
                        value,
                    });
                }
                entry
            }
        };
        if pointer.next != 0 {
            entry
                .detail
                .push_str(&format!("; next delta units {}", pointer.next));
        }
        reader.push(output, entry)
    }
}

#[derive(Clone, Copy)]
struct Pointer {
    next: u16,
    value: Value,
    auth: Option<Authentication>,
}

#[derive(Clone, Copy)]
enum Value {
    Bind {
        index: usize,
        addend: i64,
    },
    Rebase {
        target: u64,
        relative: bool,
        top: u64,
    },
}

#[derive(Clone, Copy)]
struct Authentication {
    diversity: u64,
    address_diversity: bool,
    key: u64,
}

fn decode(
    reader: &Reader<'_, impl ByteSource>,
    format: u16,
    word: u64,
    at: u64,
) -> Result<Pointer, FormatError> {
    let mut auth = None;
    let reserved = || reader.invalid("reserved Mach-O chained pointer bits are nonzero", at);
    let (next, value) = match format {
        3 => {
            let value = if word >> 31 != 0 {
                Value::Bind {
                    index: (word & 0xf_ffff) as usize,
                    addend: (word >> 20 & 0x3f) as i64,
                }
            } else {
                Value::Rebase {
                    target: word & 0x3ff_ffff,
                    relative: false,
                    top: 0,
                }
            };
            (word >> 26 & 0x1f, value)
        }
        2 | 6 => {
            let value = if word >> 63 != 0 {
                if word >> 32 & 0x7_ffff != 0 {
                    return Err(reserved());
                }
                Value::Bind {
                    index: (word & 0xff_ffff) as usize,
                    addend: (word >> 24 & 0xff) as i64,
                }
            } else {
                if word >> 44 & 0x7f != 0 {
                    return Err(reserved());
                }
                Value::Rebase {
                    target: word & ((1 << 36) - 1),
                    relative: format == 6,
                    top: word >> 36 & 0xff,
                }
            };
            (word >> 51 & 0xfff, value)
        }
        _ => {
            if word >> 63 != 0 {
                auth = Some(Authentication {
                    diversity: word >> 32 & 0xffff,
                    address_diversity: word >> 48 & 1 != 0,
                    key: word >> 49 & 3,
                });
            }
            let value = if word >> 62 & 1 != 0 {
                let mask = if format == 12 { 0xff_ffff } else { 0xffff };
                if word & 0xffff_ffff & !mask != 0 {
                    return Err(reserved());
                }
                let addend = if auth.is_none() {
                    signed_bits(word >> 32 & 0x7_ffff, 19)
                } else {
                    0
                };
                Value::Bind {
                    index: (word & mask) as usize,
                    addend,
                }
            } else if auth.is_some() {
                Value::Rebase {
                    target: word & 0xffff_ffff,
                    relative: true,
                    top: 0,
                }
            } else {
                Value::Rebase {
                    target: word & ((1 << 43) - 1),
                    relative: format != 1,
                    top: word >> 43 & 0xff,
                }
            };
            (word >> 51 & 0x7ff, value)
        }
    };
    Ok(Pointer {
        next: next as u16,
        value,
        auth,
    })
}
