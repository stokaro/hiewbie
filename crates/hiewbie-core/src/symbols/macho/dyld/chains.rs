use super::{
    Checkpoint, Data, MAX_IMPORT_TEXT_BYTES, Segment, library, preferred_base, read_part, row,
    signed_bits,
};
use crate::file_text;
use crate::formats::{
    Endian, Executable, FormatError, Machine, PointerRelocation, RelocatedValue, VirtualAddress,
};
use crate::symbols::macho::Metadata;
use crate::symbols::{
    MAX_SYMBOL_NAME_BYTES, MAX_SYMBOLS, Reader, Symbol, SymbolKind, SymbolTable, SymbolTarget,
    u16_at, u32_at, u64_at,
};
use crate::{ByteSource, MAX_READ_BYTES};
use flate2::{Decompress, FlushDecompress, Status};
use std::collections::BTreeMap;

mod firmware;
mod threaded;
pub(super) use firmware::{FirmwareLoad, parse_firmware};
pub(super) use threaded::Threaded;

const COMMON_HEADER_SIZE: usize = 28;
const STARTS_HEADER_SIZE: usize = 22;
const ZLIB_SYMBOLS_FORMAT: u32 = 1;

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    metadata: &Metadata,
    data: Data<'_>,
    output: &mut SymbolTable,
) -> Result<(), FormatError> {
    let mut load = ChainLoad::default();
    loop {
        let mut budget = MAX_READ_BYTES;
        if load.step(reader, image, metadata, data, output, &mut budget)? {
            return Ok(());
        }
    }
}

impl Plan {
    fn read<S: ByteSource>(
        reader: &Reader<'_, S>,
        endian: Endian,
        data: Data<'_>,
    ) -> Result<Self, FormatError> {
        let mut cursor = data.cursor(0);
        let header = cursor.take(COMMON_HEADER_SIZE, reader)?;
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
        let imports = ImportTable {
            offset: imports_offset,
            strings: symbols_offset,
            count,
            format: field(20),
            symbols_format: field(24),
        };
        let import_width = imports.width(reader, data)?;
        Ok(Self {
            starts,
            starts_end,
            imports,
            import_width,
        })
    }
}

#[derive(Debug)]
struct Import {
    name: Option<String>,
    name_offset: u64,
    library: Option<String>,
    ordinal: Option<u64>,
    weak: bool,
    addend: i64,
    record: u64,
    width: u64,
    record_problem: Option<FormatError>,
}

impl Import {
    fn emit<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        output: &mut SymbolTable,
        label: &str,
        index: usize,
    ) -> Result<(), FormatError> {
        let mut entry = row(
            reader,
            SymbolKind::Import,
            self.label(index),
            self.record,
            self.width,
            format!(
                "{label}; import table entry {index}; addend {}; runtime value unavailable",
                self.addend
            ),
        )?;
        self.describe(&mut entry);
        reader.push(output, entry)
    }

    fn label(&self, index: usize) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| format!("Import #{index}"))
    }

    fn describe(&self, entry: &mut Symbol) {
        entry.label = self.name.is_none();
        if let Some(problem) = &self.record_problem {
            entry.detail.push_str(&format!("; {problem}"));
            return;
        }
        entry.library.clone_from(&self.library);
        entry.ordinal = self.ordinal;
        if self.weak {
            entry.detail.push_str("; weak import");
        }
        if self.name.is_none() {
            entry.detail.push_str(&format!(
                "; name unavailable at symbol-pool index 0x{:X}",
                self.name_offset
            ));
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ImportTable {
    offset: usize,
    strings: usize,
    count: usize,
    format: u32,
    symbols_format: u32,
}

impl ImportTable {
    fn width<S: ByteSource>(
        self,
        reader: &Reader<'_, S>,
        data: Data<'_>,
    ) -> Result<usize, FormatError> {
        if self.count == 0 {
            return Ok(0);
        }
        if self.count > MAX_SYMBOLS {
            return Err(FormatError::Limit {
                resource: "Mach-O chained imports",
                limit: MAX_SYMBOLS,
            });
        }
        let width = match self.format {
            1 => 4,
            2 => 8,
            3 => 16,
            _ => {
                return Err(
                    reader.invalid("unsupported Mach-O chained import format", data.offset + 20)
                );
            }
        };
        let end = self.offset + self.count * width;
        if self.offset < COMMON_HEADER_SIZE || end > self.strings {
            return Err(reader.invalid(
                "Mach-O chained imports overlap another table",
                data.at(self.offset),
            ));
        }
        Ok(width)
    }
}

fn read_import<S: ByteSource>(
    reader: &Reader<'_, S>,
    endian: Endian,
    metadata: &Metadata,
    data: Data<'_>,
    plan: Plan,
    index: usize,
    expanded_names: Option<&[u8]>,
) -> Result<(Import, Option<FormatError>), FormatError> {
    let table = plan.imports;
    let width = plan.import_width;
    let mut cursor = data.cursor(table.offset + index * width);
    let record = cursor.at();
    let bytes = cursor.take(width, reader)?;
    let (bits, weak, name_offset, addend, ordinal_width, reserved) = if width == 16 {
        let word = u64_at(bytes, 0, endian);
        (
            word & 0xffff,
            word & 0x1_0000 != 0,
            word >> 32,
            u64_at(bytes, 8, endian) as i64,
            16,
            (word >> 17) & 0x7fff != 0,
        )
    } else {
        let word = u64::from(u32_at(bytes, 0, endian));
        let addend = if width == 8 {
            i64::from(u32_at(bytes, 4, endian) as i32)
        } else {
            0
        };
        (word & 0xff, word & 0x100 != 0, word >> 9, addend, 8, false)
    };
    let raw_ordinal = if bits >= (1 << ordinal_width) - 15 {
        signed_bits(bits, ordinal_width)
    } else {
        bits as i64
    };
    // The table already established this record's width. Keep its index and
    // span when the descriptor cannot identify a library or a trusted name.
    let library = if reserved {
        Err(reader.invalid("reserved Mach-O chained import bits are nonzero", record))
    } else {
        library(reader, metadata, raw_ordinal, record)
    };
    let (library, ordinal, record_problem) = match library {
        Ok((library, ordinal)) => (Some(library.to_owned()), ordinal, None),
        Err(problem) => (None, None, Some(problem)),
    };
    let name = match (
        record_problem.is_none(),
        table.symbols_format,
        expanded_names,
    ) {
        (true, 0, _) => Some(read_import_name(
            reader,
            data,
            table.strings,
            name_offset,
            record,
        )),
        (true, ZLIB_SYMBOLS_FORMAT, Some(pool)) => {
            Some(expanded_import_name(reader, pool, name_offset, record))
        }
        _ => None,
    };
    let (name, name_problem) = match name {
        Some(Ok(name)) => (Some(name), None),
        Some(Err(error)) => (None, Some(error)),
        None => (None, None),
    };
    Ok((
        Import {
            name,
            name_offset,
            library,
            ordinal,
            weak,
            addend,
            record,
            width: width as u64,
            record_problem,
        },
        name_problem,
    ))
}

fn read_import_name<S: ByteSource>(
    reader: &Reader<'_, S>,
    data: Data<'_>,
    strings: usize,
    name_offset: u64,
    record: u64,
) -> Result<String, FormatError> {
    let offset = usize::try_from(name_offset)
        .ok()
        .and_then(|offset| strings.checked_add(offset))
        .filter(|offset| *offset < data.bytes.len())
        .ok_or_else(|| reader.invalid("Mach-O chained import name index is invalid", record))?;
    let name = data.cursor(offset).name(reader)?;
    if name.is_empty() {
        return Err(reader.invalid("empty Mach-O chained import name", data.at(offset)));
    }
    Ok(file_text(name))
}

fn expanded_import_name(
    reader: &Reader<'_, impl ByteSource>,
    pool: &[u8],
    index: u64,
    record: u64,
) -> Result<String, FormatError> {
    let tail = usize::try_from(index)
        .ok()
        .and_then(|offset| pool.get(offset..))
        .filter(|tail| !tail.is_empty())
        .ok_or_else(|| reader.invalid("Mach-O expanded symbol name index is invalid", record))?;
    let len = tail
        .iter()
        .take(MAX_SYMBOL_NAME_BYTES + 1)
        .position(|&byte| byte == 0)
        .ok_or_else(|| {
            reader.invalid(
                "overlong or unterminated Mach-O expanded symbol name",
                record,
            )
        })?;
    if len == 0 {
        return Err(reader.invalid("empty Mach-O expanded symbol name", record));
    }
    Ok(file_text(&tail[..len]))
}

struct Layout<'a> {
    image: &'a Executable,
    metadata: &'a Metadata,
    imports: &'a [Import],
}

#[derive(Debug, Default)]
pub(super) struct ChainLoad {
    plan: Option<Plan>,
    imports: Vec<Import>,
    expanded_names: Option<Vec<u8>>,
    import_text: usize,
    expanded_name_text: usize,
    reported_name_problem: bool,
    reported_record_problem: bool,
    starts: Option<Starts>,
    spans: BTreeMap<usize, usize>,
    segment: usize,
    active: Option<ActiveSegment>,
    emitted_imports: usize,
}

#[derive(Clone, Copy, Debug)]
struct Plan {
    starts: usize,
    starts_end: usize,
    imports: ImportTable,
    import_width: usize,
}

#[derive(Clone, Copy, Debug)]
struct Starts {
    index_end: usize,
    count: usize,
}

#[derive(Debug)]
struct ActiveSegment {
    range: std::ops::Range<usize>,
    checkpoint: Checkpoint,
    load: SegmentLoad,
}

impl ChainLoad {
    pub(super) fn step<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &Executable,
        metadata: &Metadata,
        data: Data<'_>,
        output: &mut SymbolTable,
        budget: &mut usize,
    ) -> Result<bool, FormatError> {
        let plan = match self.plan {
            Some(plan) => plan,
            None => {
                let plan = Plan::read(reader, image.endian, data)?;
                if plan.imports.symbols_format != 0 && output.dyld_reference_sources.is_none() {
                    self.expanded_names = inspect_name_pool(reader, data, plan.imports, output)?;
                }
                self.plan = Some(plan);
                plan
            }
        };
        for _ in 0..128 {
            if self.imports.len() < plan.imports.count {
                let index = self.imports.len();
                let (mut import, mut name_problem) = read_import(
                    reader,
                    image.endian,
                    metadata,
                    data,
                    plan,
                    index,
                    self.expanded_names.as_deref(),
                )?;
                let name_len = import.name.as_ref().map_or(0, String::len);
                self.import_text += import.library.as_ref().map_or(0, String::len);
                if !self.reported_record_problem
                    && let Some(problem) = &import.record_problem
                {
                    reader.note(output, &format!("{}: {problem}", data.label))?;
                    self.reported_record_problem = true;
                }
                if plan.imports.symbols_format == ZLIB_SYMBOLS_FORMAT {
                    if self.expanded_name_text + name_len > MAX_IMPORT_TEXT_BYTES {
                        import.name = None;
                        name_problem = Some(FormatError::Limit {
                            resource: "Mach-O expanded import name text",
                            limit: MAX_IMPORT_TEXT_BYTES,
                        });
                        // Keep subsequent encoded name offsets and raw slots.
                        self.expanded_names = None;
                    } else {
                        self.expanded_name_text += name_len;
                    }
                } else {
                    self.import_text += name_len;
                }
                if !self.reported_name_problem
                    && let Some(problem) = name_problem
                {
                    reader.note(output, &format!("{}: {problem}", data.label))?;
                    self.reported_name_problem = true;
                }
                if self.import_text > MAX_IMPORT_TEXT_BYTES {
                    return Err(FormatError::Limit {
                        resource: "Mach-O chained import name text",
                        limit: MAX_IMPORT_TEXT_BYTES,
                    });
                }
                self.imports.push(import);
                continue;
            }
            let starts_data = Data {
                bytes: &data.bytes[..plan.starts_end],
                ..data
            };
            let starts = match self.starts {
                Some(starts) => starts,
                None => {
                    self.expanded_names = None;
                    let mut cursor = starts_data.cursor(plan.starts);
                    let count = u32_at(cursor.take(4, reader)?, 0, image.endian) as usize;
                    if count > metadata.segments.len() {
                        return Err(reader.invalid(
                            "Mach-O chained starts segment count is invalid",
                            data.at(plan.starts),
                        ));
                    }
                    cursor.take(count * 4, reader)?;
                    let starts = Starts {
                        index_end: cursor.pos,
                        count,
                    };
                    self.starts = Some(starts);
                    starts
                }
            };
            let layout = Layout {
                image,
                metadata,
                imports: &self.imports,
            };
            if let Some(active) = &mut self.active {
                let info = Data {
                    bytes: &data.bytes[active.range.clone()],
                    offset: data.at(active.range.start),
                    ..data
                };
                match active
                    .load
                    .advance(reader, &layout, self.segment, info, output, budget)
                {
                    Ok(false) if *budget == 0 => return Ok(false),
                    Ok(false) => {}
                    Ok(true) => {
                        self.active = None;
                        self.segment += 1;
                    }
                    Err(error) => {
                        if let Some(active) = self.active.take() {
                            segment_failed(
                                reader,
                                output,
                                data.label,
                                self.segment,
                                active.checkpoint,
                                error,
                            )?;
                        }
                        self.segment += 1;
                    }
                }
            } else if self.segment < starts.count {
                let Some(range) = segment_span(
                    reader,
                    image.endian,
                    starts_data,
                    plan.starts,
                    starts,
                    self.segment,
                    &mut self.spans,
                )?
                else {
                    self.segment += 1;
                    continue;
                };
                let info = Data {
                    bytes: &data.bytes[range.clone()],
                    offset: data.at(range.start),
                    ..data
                };
                let checkpoint = Checkpoint::new(reader, output);
                match SegmentLoad::new(reader, &layout, self.segment, info, output) {
                    Ok(Some(load)) => {
                        self.active = Some(ActiveSegment {
                            range,
                            checkpoint,
                            load,
                        })
                    }
                    Ok(None) => self.segment += 1,
                    Err(error) => {
                        segment_failed(
                            reader,
                            output,
                            data.label,
                            self.segment,
                            checkpoint,
                            error,
                        )?;
                        self.segment += 1;
                    }
                }
            } else if let Some(import) = self.imports.get(self.emitted_imports) {
                import.emit(reader, output, data.label, self.emitted_imports)?;
                self.emitted_imports += 1;
            } else {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn inspect_name_pool<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    data: Data<'_>,
    table: ImportTable,
    output: &mut SymbolTable,
) -> Result<Option<Vec<u8>>, FormatError> {
    let encoding = table.symbols_format;
    let expanded = match encoding {
        ZLIB_SYMBOLS_FORMAT => inflate_names(reader, data, table.strings),
        _ => Err(reader.invalid(
            "unsupported Mach-O chained symbol pool encoding",
            data.at(24),
        )),
    };
    let (name, detail, expanded) = match expanded {
        Ok(expanded) => (
            "Zlib chained symbol pool",
            format!(
                "decoded {} bytes; import names use decoded offsets",
                expanded.len()
            ),
            Some(expanded),
        ),
        Err(problem) => {
            reader.note(output, &format!("{}: {problem} ({encoding})", data.label))?;
            (
                "Opaque chained symbol pool",
                format!("symbol name encoding {encoding}; stored payload"),
                None,
            )
        }
    };
    // The compressed storage has one physical range. An individual name
    // has a decoded offset, never fabricated file bytes inside that range.
    if table.strings != 0 && table.strings < data.bytes.len() {
        let entry = row(
            reader,
            SymbolKind::Fixup,
            name.into(),
            data.at(table.strings),
            (data.bytes.len() - table.strings) as u64,
            format!("{}; {detail}", data.label),
        )?;
        reader.push(output, entry)?;
    }
    Ok(expanded)
}

fn inflate_names(
    reader: &Reader<'_, impl ByteSource>,
    data: Data<'_>,
    strings: usize,
) -> Result<Vec<u8>, FormatError> {
    let at = data.at(strings);
    let source = data
        .bytes
        .get(strings..)
        .filter(|input| strings != 0 && !input.is_empty())
        .ok_or_else(|| reader.invalid("missing Mach-O zlib symbol pool", at))?;
    let mut codec = Decompress::new(true);
    let mut expanded = Vec::new();
    let mut buffer = [0; MAX_READ_BYTES];
    loop {
        let start = codec.total_in() as usize;
        let end = (start + MAX_READ_BYTES).min(source.len());
        let bound = (MAX_IMPORT_TEXT_BYTES - expanded.len() + 1).min(buffer.len());
        let status = codec
            .decompress(
                &source[start..end],
                &mut buffer[..bound],
                FlushDecompress::None,
            )
            .map_err(|_| reader.invalid("corrupt Mach-O zlib symbol pool or checksum", at))?;
        let written = codec.total_out() as usize - expanded.len();
        if written > MAX_IMPORT_TEXT_BYTES - expanded.len() {
            return Err(FormatError::Limit {
                resource: "Mach-O expanded symbol pool bytes",
                limit: MAX_IMPORT_TEXT_BYTES,
            });
        }
        expanded.extend_from_slice(&buffer[..written]);
        let consumed = codec.total_in() as usize;
        if status == Status::StreamEnd {
            if consumed != source.len() {
                return Err(reader.invalid("trailing bytes in Mach-O zlib symbol pool", at));
            }
            return Ok(expanded);
        }
        if consumed == start && written == 0 {
            return Err(reader.invalid("truncated Mach-O zlib symbol pool", at));
        }
    }
}

fn segment_failed<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    output: &mut SymbolTable,
    label: &str,
    segment: usize,
    checkpoint: Checkpoint,
    error: FormatError,
) -> Result<(), FormatError> {
    checkpoint.fail(reader, output, &format!("{label} segment {segment}"), error)?;
    if let Some(sources) = &mut output.dyld_reference_sources {
        sources.incomplete = true;
        sources.stored_bindings_incomplete = true;
    }
    Ok(())
}

fn segment_span<S: ByteSource>(
    reader: &Reader<'_, S>,
    endian: Endian,
    data: Data<'_>,
    base: usize,
    starts: Starts,
    number: usize,
    spans: &mut BTreeMap<usize, usize>,
) -> Result<Option<std::ops::Range<usize>>, FormatError> {
    let index = base + 4 + number * 4;
    let relative = u32_at(data.bytes, index, endian) as usize;
    if relative == 0 {
        return Ok(None);
    }
    let offset = base
        .checked_add(relative)
        .filter(|offset| *offset >= starts.index_end)
        .ok_or_else(|| {
            reader.invalid("invalid Mach-O chained segment-info offset", data.at(index))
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
        return Err(reader.invalid("overlapping Mach-O chained segment starts", data.at(offset)));
    }
    spans.insert(offset, end);
    Ok(Some(offset..end))
}

#[derive(Debug)]
struct SegmentLoad {
    format: u16,
    size: u64,
    base: u64,
    max_valid_pointer: u64,
    page_count: usize,
    page: usize,
    overflow: Option<usize>,
    overflow_used: std::collections::BTreeSet<usize>,
    visited: BTreeMap<u64, u64>,
    walk: Option<Walk>,
}

#[derive(Debug)]
struct Walk {
    in_page: u64,
    origin: u64,
    // Preserve the checked mapping and visit marker while a word is partial.
    location: Option<(VirtualAddress, u64)>,
    bytes: [u8; 8],
    filled: usize,
}

impl SegmentLoad {
    fn new<S: ByteSource>(
        reader: &mut Reader<'_, S>,
        layout: &Layout<'_>,
        number: usize,
        info: Data<'_>,
        output: &mut SymbolTable,
    ) -> Result<Option<Self>, FormatError> {
        let endian = layout.image.endian;
        let segment = &layout.metadata.segments[number];
        let bytes = info.bytes;
        let size = u64::from(u16_at(bytes, 4, endian));
        let format = u16_at(bytes, 6, endian);
        let base = preferred_base(reader, layout.metadata, info.offset)?;
        let segment_offset = u64_at(bytes, 8, endian);
        let max_valid_pointer = u64::from(u32_at(bytes, 16, endian));
        let page_count = usize::from(u16_at(bytes, 20, endian));
        let entries = (bytes.len() - STARTS_HEADER_SIZE) / 2;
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
        if !(1..=14).contains(&format)
            || matches!(format, 3..=5) != (layout.image.bitness == 32)
            || (matches!(format, 7 | 8 | 10 | 13 | 14) && layout.image.machine != Machine::Aarch64)
            || (format == 11 && layout.image.machine != Machine::X86_64)
            || endian != Endian::Little
        {
            if let Some(sources) = &mut output.dyld_reference_sources {
                sources.incomplete = true;
                sources.stored_bindings_incomplete = true;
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
            reader.push(output, entry)?;
            return Ok(None);
        }
        Ok(Some(Self {
            format,
            size,
            base,
            max_valid_pointer,
            page_count,
            page: 0,
            overflow: None,
            overflow_used: Default::default(),
            visited: Default::default(),
            walk: None,
        }))
    }

    fn advance<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        layout: &Layout<'_>,
        number: usize,
        info: Data<'_>,
        output: &mut SymbolTable,
        budget: &mut usize,
    ) -> Result<bool, FormatError> {
        if self.page == self.page_count {
            return Ok(true);
        }
        if let Some(walk) = &mut self.walk {
            let pages = Pages {
                chain: Chain {
                    layout,
                    label: info.label,
                    format: self.format,
                    base: self.base,
                    max_valid_pointer: self.max_valid_pointer,
                },
                segment: &layout.metadata.segments[number],
                size: self.size,
            };
            let page_offset = self.page as u64 * self.size;
            if walk.advance(
                reader,
                &pages,
                page_offset,
                &mut self.visited,
                output,
                budget,
            )? {
                self.walk = None;
                if self.overflow.is_none() {
                    self.next_page();
                }
            }
        } else {
            let values = &info.bytes[STARTS_HEADER_SIZE..];
            let endian = layout.image.endian;
            let index = if let Some(overflow) = self.overflow {
                if overflow < self.page_count
                    || overflow >= values.len() / 2
                    || !self.overflow_used.insert(overflow)
                {
                    return Err(reader.invalid(
                        "invalid or repeated Mach-O chained overflow start",
                        info.at(STARTS_HEADER_SIZE + self.page * 2),
                    ));
                }
                overflow
            } else {
                self.page
            };
            let value = u16_at(values, index * 2, endian);
            if self.overflow.is_some() {
                self.overflow = (value & 0x8000 == 0).then_some(index + 1);
            } else if value == 0xffff {
                self.next_page();
                return Ok(false);
            } else if value & 0x8000 != 0 {
                self.overflow = Some(usize::from(value & 0x7fff));
                return Ok(false);
            }
            self.walk = Some(Walk {
                in_page: u64::from(value & 0x7fff),
                origin: info.at(STARTS_HEADER_SIZE + index * 2),
                location: None,
                bytes: [0; 8],
                filled: 0,
            });
        }
        Ok(false)
    }

    fn next_page(&mut self) {
        self.page += 1;
        self.visited.clear();
    }
}

impl Walk {
    fn advance<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        pages: &Pages<'_>,
        page_offset: u64,
        visited: &mut BTreeMap<u64, u64>,
        output: &mut SymbolTable,
        budget: &mut usize,
    ) -> Result<bool, FormatError> {
        let width = if matches!(pages.chain.format, 3..=5) {
            4
        } else {
            8
        };
        let stride = match pages.chain.format {
            1 | 9 | 12 | 13 => 8,
            11 => 1,
            _ => 4,
        };
        let (slot, file) = if let Some(location) = self.location {
            location
        } else {
            let in_page = self.in_page;
            if !in_page.is_multiple_of(stride) || in_page > pages.size - width {
                return Err(reader.invalid(
                    "Mach-O chained pointer is unaligned or crosses its page",
                    self.origin,
                ));
            }
            if visited
                .range(..in_page + width)
                .next_back()
                .is_some_and(|(_, end)| *end > in_page)
            {
                return Err(reader.invalid(
                    "overlapping or repeated Mach-O chained pointer",
                    self.origin,
                ));
            }
            let location = pages.segment.pointer(
                pages.chain.layout.image,
                reader,
                page_offset + in_page,
                width,
                self.origin,
            )?;
            visited.insert(in_page, in_page + width);
            self.location = Some(location);
            location
        };
        if !read_part(
            reader,
            file,
            &mut self.bytes[..width as usize],
            &mut self.filled,
            budget,
        )? {
            return Ok(false);
        }
        let word = if width == 4 {
            u64::from(u32_at(&self.bytes, 0, Endian::Little))
        } else {
            u64::from_le_bytes(self.bytes)
        };
        let pointer = decode(reader, pages.chain.format, word, file)?;
        pages
            .chain
            .emit(reader, word, pointer, (slot, file, width), output)?;
        if pointer.next == 0 {
            return Ok(true);
        }
        self.in_page += u64::from(pointer.next) * stride;
        self.origin = file;
        self.location = None;
        Ok(false)
    }
}

struct Pages<'a> {
    chain: Chain<'a>,
    segment: &'a Segment,
    size: u64,
}

struct Chain<'a> {
    layout: &'a Layout<'a>,
    label: &'a str,
    format: u16,
    base: u64,
    max_valid_pointer: u64,
}

impl Chain<'_> {
    fn preferred_rebase<S: ByteSource>(
        &self,
        reader: &Reader<'_, S>,
        target: u64,
        origin: RebaseBase,
        at: u64,
    ) -> Result<(VirtualAddress, Option<u64>), FormatError> {
        let image = self.layout.image;
        let (base, segment) = match origin {
            RebaseBase::Absolute => (0, None),
            RebaseBase::Image => (self.base, None),
            RebaseBase::Segment(index) => {
                let segment = self.layout.metadata.segments.get(index).ok_or_else(|| {
                    reader.invalid("Mach-O chained rebase target segment index is invalid", at)
                })?;
                if target > segment.memory_size {
                    return Err(reader.invalid(
                        "Mach-O chained rebase target offset exceeds its segment",
                        at,
                    ));
                }
                (segment.address, Some(segment))
            }
        };
        let address = base
            .checked_add(target)
            .map(VirtualAddress::new)
            .ok_or_else(|| reader.invalid("Mach-O chained rebase target overflows", at))?;
        let file = if let Some(segment) = segment {
            // Validate backing within the named segment, including when a
            // one-past-end address lies in a different mapped segment.
            segment
                .pointer(image, reader, target, 1, at)
                .ok()
                .map(|(_, file)| file)
        } else {
            reader.va(image, address, 1).ok()
        };
        Ok((address, file))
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
            self.label,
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
                    import.label(index),
                    at,
                    width,
                    detail,
                )?;
                import.describe(&mut entry);
                entry.target = SymbolTarget::ImportSlot(slot);
                entry
            }
            Value::CacheRebase {
                offset,
                level,
                high_byte,
            } => {
                if let Some(level) = level {
                    detail.push_str(&format!(
                        "; kernel-cache level {level}, offset 0x{offset:X}"
                    ));
                } else {
                    detail.push_str(&format!("; shared-cache offset 0x{offset:X}"));
                }
                if let Some(high_byte) = high_byte {
                    detail.push_str(&format!("; high byte 0x{high_byte:02X}"));
                }
                detail.push_str("; external cache base required");
                let entry = row(
                    reader,
                    SymbolKind::Fixup,
                    "Cache rebase".to_owned(),
                    at,
                    width,
                    detail,
                )?;
                if let Some(sources) = &mut output.dyld_reference_sources {
                    // Reserve the stored span against conflicting local rebases.
                    sources.pointers.push(PointerRelocation {
                        source: entry.record,
                        record: entry.record,
                        value: RelocatedValue::RuntimeDependent,
                    });
                }
                entry
            }
            Value::Rebase { target, base, top } => {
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
                    if let RebaseBase::Segment(index) = base {
                        detail.push_str(&format!("; segment {index}, offset 0x{target:X}"));
                    }
                    let (address, file) = self.preferred_rebase(reader, target, base, at)?;
                    detail.push_str(&format!("; preferred rebase target 0x{:X}; high byte 0x{top:02X}; runtime value unavailable", address.get()));
                    let image = self.layout.image;
                    if top == 0
                        && let Some(file) = file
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
        base: RebaseBase,
        top: u64,
    },
    CacheRebase {
        offset: u64,
        level: Option<u64>,
        high_byte: Option<u64>,
    },
}

#[derive(Clone, Copy)]
enum RebaseBase {
    Absolute,
    Image,
    Segment(usize),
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
    let auth = if word >> 63 == 0 {
        None
    } else {
        match format {
            1 | 7..=12 | 14 => Some(Authentication {
                diversity: word >> 32 & 0xffff,
                address_diversity: word >> 48 & 1 != 0,
                key: word >> 49 & 3,
            }),
            13 => Some(Authentication {
                diversity: word >> 34 & 0xffff,
                address_diversity: word >> 50 & 1 != 0,
                key: (word >> 51 & 1) * 2, // IA or DA.
            }),
            _ => None,
        }
    };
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
                    base: RebaseBase::Absolute,
                    top: 0,
                }
            };
            (word >> 26 & 0x1f, value)
        }
        4 => (
            word >> 30,
            Value::CacheRebase {
                offset: word & ((1 << 30) - 1),
                level: None,
                high_byte: None,
            },
        ),
        5 => (
            word >> 26,
            Value::Rebase {
                target: word & 0x3ff_ffff,
                base: RebaseBase::Absolute,
                top: 0,
            },
        ),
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
                    base: if format == 6 {
                        RebaseBase::Image
                    } else {
                        RebaseBase::Absolute
                    },
                    top: word >> 36 & 0xff,
                }
            };
            (word >> 51 & 0xfff, value)
        }
        8 | 11 => (
            word >> 51 & 0xfff,
            Value::CacheRebase {
                offset: word & ((1 << 30) - 1),
                level: Some(word >> 30 & 3),
                high_byte: None,
            },
        ),
        13 => (
            word >> 52 & 0x7ff,
            Value::CacheRebase {
                offset: word & ((1 << 34) - 1),
                level: None,
                high_byte: auth.is_none().then_some(word >> 34 & 0xff),
            },
        ),
        14 => {
            if auth.is_none() && word >> 32 & 0x7_ffff != 0 {
                return Err(reserved());
            }
            (
                word >> 51 & 0xfff,
                Value::Rebase {
                    target: word & 0x0fff_ffff,
                    base: RebaseBase::Segment((word >> 28 & 0xf) as usize),
                    top: 0,
                },
            )
        }
        _ => {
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
                    base: RebaseBase::Image,
                    top: 0,
                }
            } else {
                Value::Rebase {
                    target: word & ((1 << 43) - 1),
                    base: if matches!(format, 1 | 10) {
                        RebaseBase::Absolute
                    } else {
                        RebaseBase::Image
                    },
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
