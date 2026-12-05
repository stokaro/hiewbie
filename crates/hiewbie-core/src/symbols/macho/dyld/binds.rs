use super::chains::Threaded;
use super::{Data, Kind, library, row, signed_bits};
use crate::formats::macho::dyld::Payload;
use crate::formats::{Executable, FormatError};
use crate::symbols::macho::Metadata;
use crate::symbols::{MAX_SYMBOLS, Reader, SymbolKind, SymbolTable, SymbolTarget};
use crate::{ByteSource, MAX_READ_BYTES};
use std::ops::Range;

#[derive(Debug)]
struct State {
    name: Option<Range<usize>>,
    ordinal: i64,
    ordinal_set: bool,
    flags: u8,
    segment: Option<usize>,
    offset: u64,
    addend: i64,
    pointer_type: Option<u8>,
}

impl State {
    fn new(kind: Kind) -> Self {
        Self {
            name: None,
            ordinal: if kind == Kind::WeakBind { -3 } else { 0 },
            ordinal_set: false,
            flags: 0,
            segment: None,
            offset: 0,
            addend: 0,
            pointer_type: None,
        }
    }

    fn advance(
        &mut self,
        delta: u64,
        reader: &Reader<'_, impl ByteSource>,
        at: u64,
    ) -> Result<(), FormatError> {
        self.offset = self
            .offset
            .checked_add(delta)
            .ok_or_else(|| reader.invalid("Mach-O bind segment offset overflows", at))?;
        Ok(())
    }
}

struct Stream<'a> {
    image: &'a Executable,
    metadata: &'a Metadata,
    data: Data<'a>,
}

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    metadata: &Metadata,
    payload: Payload,
    data: Data<'_>,
    output: &mut SymbolTable,
) -> Result<(), FormatError> {
    let mut load = BindLoad::new(payload, image);
    loop {
        let mut budget = MAX_READ_BYTES;
        if load.step(reader, image, metadata, data, output, &mut budget)? {
            return Ok(());
        }
    }
}

#[derive(Debug)]
struct Run {
    left: u64,
    stride: u64,
    at: u64,
    length: u64,
}

#[derive(Debug)]
pub(super) struct BindLoad {
    cursor: usize,
    kind: Kind,
    state: State,
    done: bool,
    padding: Option<u64>,
    run: Option<Run>,
    permits_threaded: bool,
    has_classic_actions: bool,
    threaded: Option<Box<Threaded>>,
}

impl BindLoad {
    pub(super) fn new(payload: Payload, image: &Executable) -> Self {
        let kind = payload.kind;
        Self {
            cursor: 0,
            kind,
            state: State::new(kind),
            done: false,
            padding: None,
            run: None,
            permits_threaded: image.mach_o_dyld.permits_threaded(payload),
            has_classic_actions: false,
            threaded: None,
        }
    }

    pub(super) fn step<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &Executable,
        metadata: &Metadata,
        data: Data<'_>,
        output: &mut SymbolTable,
        budget: &mut usize,
    ) -> Result<bool, FormatError> {
        let stream = Stream {
            image,
            metadata,
            data,
        };
        for _ in 0..128 {
            if let Some(run) = &mut self.run {
                stream.bind(reader, &self.state, run.at, run.length, output)?;
                self.state.advance(run.stride, reader, run.at)?;
                run.left -= 1;
                if run.left == 0 {
                    self.run = None;
                }
            } else if self.cursor == data.bytes.len() {
                if self.done || self.padding.is_some() {
                    if let Some(threaded) = &mut self.threaded {
                        return threaded.step(reader, image, metadata, data.label, output, budget);
                    }
                    return Ok(true);
                }
                return Err(reader.invalid("unterminated Mach-O bind stream", data.at(self.cursor)));
            } else if let Some(at) = self.padding {
                let end = (self.cursor + 128).min(data.bytes.len());
                if data.bytes[self.cursor..end].iter().any(|byte| *byte != 0) {
                    return Err(reader.invalid("nonzero bytes after Mach-O bind DONE", at));
                }
                self.cursor = end;
            } else {
                self.opcode(reader, &stream, output.entries.len())?;
            }
        }
        Ok(false)
    }

    fn opcode<S: ByteSource>(
        &mut self,
        reader: &Reader<'_, S>,
        stream: &Stream<'_>,
        entries: usize,
    ) -> Result<(), FormatError> {
        let metadata = stream.metadata;
        let mut cursor = stream.data.cursor(self.cursor);
        let at = cursor.at();
        let pointer_width = u64::from(stream.image.bitness / 8);
        let opcode = cursor.byte(reader)?;
        let immediate = opcode & 0xf;
        self.done = false;
        let family = opcode & 0xf0;
        if matches!(family, 0x80 | 0xa0..=0xc0) || (family == 0x90 && self.threaded.is_none()) {
            if self.threaded.is_some() {
                return Err(reader.invalid("classic action in Mach-O threaded bind stream", at));
            }
            self.has_classic_actions = true;
        }
        let run = match family {
            0 if immediate == 0 => {
                if self.kind != Kind::LazyBind {
                    self.padding = Some(cursor.at());
                } else {
                    self.state = State::new(self.kind);
                    self.done = true;
                }
                None
            }
            0x10 | 0x20 | 0x30 => {
                self.state.ordinal = match opcode & 0xf0 {
                    0x10 => i64::from(immediate),
                    0x20 => i64::try_from(cursor.uleb(reader)?)
                        .map_err(|_| reader.invalid("Mach-O bind library ordinal overflows", at))?,
                    _ => signed_bits(u64::from(immediate), 4).min(0),
                };
                if opcode & 0xf0 == 0x30 && (1..=7).contains(&immediate) {
                    return Err(reader.invalid("Mach-O special bind ordinal is reserved", at));
                }
                library(reader, metadata, self.state.ordinal, at)?;
                self.state.ordinal_set = true;
                None
            }
            0x40 => {
                let start = cursor.pos;
                if cursor.name(reader)?.is_empty() {
                    return Err(reader.invalid("empty Mach-O bind symbol name", at));
                }
                self.state.name = Some(start..cursor.pos - 1);
                self.state.flags = immediate;
                None
            }
            0x50 => {
                if !matches!(immediate, 1..=3) {
                    return Err(reader.invalid("unsupported Mach-O bind pointer type", at));
                }
                self.state.pointer_type = Some(immediate);
                None
            }
            0x60 => {
                self.state.addend = cursor.sleb(reader)?;
                None
            }
            0x70 => {
                let offset = cursor.uleb(reader)?;
                let index = usize::from(immediate);
                let segment = metadata
                    .segments
                    .get(index)
                    .ok_or_else(|| reader.invalid("Mach-O bind segment index is invalid", at))?;
                if offset > segment.memory_size {
                    return Err(reader.invalid("Mach-O bind offset is outside its segment", at));
                }
                self.state.segment = Some(index);
                self.state.offset = offset;
                None
            }
            0x80 => {
                if self.state.segment.is_none() {
                    return Err(reader.invalid("Mach-O bind address change has no segment", at));
                }
                self.state.advance(cursor.uleb(reader)?, reader, at)?;
                None
            }
            0x90 => {
                if let Some(threaded) = &mut self.threaded {
                    if !self.state.ordinal_set || self.state.pointer_type != Some(1) {
                        return Err(reader.invalid(
                            "Mach-O threaded bind target lacks an explicit ordinal or pointer type",
                            at,
                        ));
                    }
                    let name = stream.name(reader, &self.state, at)?;
                    let library = library(reader, metadata, self.state.ordinal, at)?;
                    threaded.add_target(
                        reader,
                        name,
                        library,
                        self.state.flags & 1 != 0,
                        self.state.addend,
                        at,
                    )?;
                    None
                } else {
                    Some((1, 0))
                }
            }
            0xa0 => Some((1, cursor.uleb(reader)?)),
            0xb0 => Some((1, u64::from(immediate) * pointer_width)),
            0xc0 => Some((cursor.uleb(reader)?, cursor.uleb(reader)?)),
            0xd0 => {
                if !self.permits_threaded || self.has_classic_actions {
                    return Err(reader.invalid("unsupported Mach-O threaded bind encoding", at));
                }
                match (immediate, &mut self.threaded) {
                    (0, slot @ None) => {
                        let capacity = cursor.uleb(reader)?;
                        if capacity > MAX_SYMBOLS as u64 {
                            return Err(FormatError::Limit {
                                resource: "Mach-O threaded bind targets",
                                limit: MAX_SYMBOLS,
                            });
                        }
                        *slot = Some(Box::new(Threaded::new(capacity as usize)));
                    }
                    (1, Some(threaded)) => {
                        let segment = self.state.segment.ok_or_else(|| {
                            reader.invalid("Mach-O threaded bind start lacks a segment", at)
                        })?;
                        threaded.add_start(reader, metadata, segment, self.state.offset, at)?;
                    }
                    _ => return Err(reader.invalid("invalid Mach-O threaded bind opcode", at)),
                }
                None
            }
            _ => return Err(reader.invalid("invalid Mach-O bind opcode", at)),
        };
        self.cursor = cursor.pos;
        if let Some((count, skip)) = run {
            if count > MAX_SYMBOLS.saturating_sub(entries) as u64 {
                return Err(FormatError::Limit {
                    resource: "Mach-O bind records",
                    limit: MAX_SYMBOLS,
                });
            }
            let stride = pointer_width
                .checked_add(skip)
                .ok_or_else(|| reader.invalid("Mach-O bind stride overflows", at))?;
            if count != 0 {
                self.run = Some(Run {
                    left: count,
                    stride,
                    at,
                    length: cursor.at() - at,
                });
            }
        }
        Ok(())
    }
}

impl<'a> Stream<'a> {
    fn name<S: ByteSource>(
        &self,
        reader: &Reader<'_, S>,
        state: &State,
        at: u64,
    ) -> Result<&'a [u8], FormatError> {
        state
            .name
            .clone()
            .map(|name| &self.data.bytes[name])
            .ok_or_else(|| reader.invalid("Mach-O bind lacks a symbol name", at))
    }

    fn bind<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        state: &State,
        at: u64,
        length: u64,
        output: &mut SymbolTable,
    ) -> Result<(), FormatError> {
        let name = self.name(reader, state, at)?;
        let index = state
            .segment
            .ok_or_else(|| reader.invalid("Mach-O bind lacks a segment", at))?;
        let (library, ordinal) = library(reader, self.metadata, state.ordinal, at)?;
        let pointer_type = state.pointer_type.unwrap_or(1);
        let (width, type_name) = match pointer_type {
            1 => (u64::from(self.image.bitness / 8), "pointer slot"),
            2 => (4, "text absolute32 field"),
            _ => (4, "text pcrel32 field"),
        };
        let (address, _) =
            self.metadata.segments[index].pointer(self.image, reader, state.offset, width, at)?;
        let mut entry = row(
            reader,
            SymbolKind::Import,
            String::from_utf8_lossy(name).into_owned(),
            at,
            length,
            format!(
                "{}; {type_name} 0x{:X}; addend {}; runtime value unavailable",
                self.data.label,
                address.get(),
                state.addend
            ),
        )?;
        entry.library = Some(library.to_owned());
        entry.ordinal = ordinal;
        if pointer_type == 1 {
            entry.target = SymbolTarget::ImportSlot(address);
        }
        if state.flags & 1 != 0 {
            entry.detail.push_str("; weak import");
        }
        if state.flags & 8 != 0 {
            entry.detail.push_str("; non-weak definition");
        }
        reader.push(output, entry)
    }
}
