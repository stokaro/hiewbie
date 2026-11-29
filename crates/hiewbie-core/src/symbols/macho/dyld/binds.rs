use super::{Data, Kind, library, row, signed_bits};
use crate::ByteSource;
use crate::formats::{Executable, FormatError};
use crate::symbols::macho::Metadata;
use crate::symbols::{MAX_SYMBOLS, Reader, SymbolKind, SymbolTable, SymbolTarget};

struct State<'a> {
    name: Option<&'a [u8]>,
    ordinal: i64,
    flags: u8,
    segment: Option<usize>,
    offset: u64,
    addend: i64,
    pointer_type: u8,
}

impl State<'_> {
    fn new(kind: Kind) -> Self {
        Self {
            name: None,
            ordinal: if kind == Kind::WeakBind { -3 } else { 0 },
            flags: 0,
            segment: None,
            offset: 0,
            addend: 0,
            pointer_type: 1,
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
    kind: Kind,
    data: Data<'_>,
    output: &mut SymbolTable,
) -> Result<(), FormatError> {
    let stream = Stream {
        image,
        metadata,
        data,
    };
    let mut cursor = data.cursor(0);
    let pointer_width = u64::from(image.bitness / 8);
    let mut state = State::new(kind);
    let mut done = false;
    while cursor.pos < data.bytes.len() {
        let at = cursor.at();
        let opcode = cursor.byte(reader)?;
        let immediate = opcode & 0xf;
        done = false;
        let (count, skip) = match opcode & 0xf0 {
            0 if immediate == 0 => {
                if kind != Kind::LazyBind {
                    if data.bytes[cursor.pos..].iter().any(|byte| *byte != 0) {
                        return Err(
                            reader.invalid("nonzero bytes after Mach-O bind DONE", cursor.at())
                        );
                    }
                    return Ok(());
                }
                state = State::new(kind);
                done = true;
                continue;
            }
            0x10 | 0x20 | 0x30 => {
                state.ordinal = match opcode & 0xf0 {
                    0x10 => i64::from(immediate),
                    0x20 => i64::try_from(cursor.uleb(reader)?)
                        .map_err(|_| reader.invalid("Mach-O bind library ordinal overflows", at))?,
                    _ => signed_bits(u64::from(immediate), 4).min(0),
                };
                if opcode & 0xf0 == 0x30 && (1..=7).contains(&immediate) {
                    return Err(reader.invalid("Mach-O special bind ordinal is reserved", at));
                }
                library(reader, metadata, state.ordinal, at)?;
                continue;
            }
            0x40 => {
                let name = cursor.name(reader)?;
                if name.is_empty() {
                    return Err(reader.invalid("empty Mach-O bind symbol name", at));
                }
                state.name = Some(name);
                state.flags = immediate;
                continue;
            }
            0x50 => {
                if !matches!(immediate, 1..=3) {
                    return Err(reader.invalid("unsupported Mach-O bind pointer type", at));
                }
                state.pointer_type = immediate;
                continue;
            }
            0x60 => {
                state.addend = cursor.sleb(reader)?;
                continue;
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
                state.segment = Some(index);
                state.offset = offset;
                continue;
            }
            0x80 => {
                if state.segment.is_none() {
                    return Err(reader.invalid("Mach-O bind address change has no segment", at));
                }
                state.advance(cursor.uleb(reader)?, reader, at)?;
                continue;
            }
            0x90 => (1, 0),
            0xa0 => (1, cursor.uleb(reader)?),
            0xb0 => (1, u64::from(immediate) * pointer_width),
            0xc0 => (cursor.uleb(reader)?, cursor.uleb(reader)?),
            0xd0 => return Err(reader.invalid("unsupported Mach-O threaded bind encoding", at)),
            _ => return Err(reader.invalid("invalid Mach-O bind opcode", at)),
        };
        if count > MAX_SYMBOLS.saturating_sub(output.entries.len()) as u64 {
            return Err(FormatError::Limit {
                resource: "Mach-O bind records",
                limit: MAX_SYMBOLS,
            });
        }
        let stride = pointer_width
            .checked_add(skip)
            .ok_or_else(|| reader.invalid("Mach-O bind stride overflows", at))?;
        for _ in 0..count {
            stream.bind(reader, &state, at, cursor.at() - at, output)?;
            state.advance(stride, reader, at)?;
        }
    }
    if !done {
        return Err(reader.invalid("unterminated Mach-O bind stream", cursor.at()));
    }
    Ok(())
}

impl Stream<'_> {
    fn bind<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        state: &State<'_>,
        at: u64,
        length: u64,
        output: &mut SymbolTable,
    ) -> Result<(), FormatError> {
        let name = state
            .name
            .ok_or_else(|| reader.invalid("Mach-O bind lacks a symbol name", at))?;
        let index = state
            .segment
            .ok_or_else(|| reader.invalid("Mach-O bind lacks a segment", at))?;
        let (library, ordinal) = library(reader, self.metadata, state.ordinal, at)?;
        let (width, type_name) = match state.pointer_type {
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
        if state.pointer_type == 1 {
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
