//! File-backed dyld records. Neither binding nor rebasing is executed.

mod binds;
mod chains;
mod exports;
mod indirect;
mod rebase;
mod reference_load;

pub(crate) use reference_load::MachReferenceLoad;

use super::Metadata;
use crate::ByteSource;
use crate::formats::macho::dyld::{Kind, Payload};
use crate::formats::{Executable, FormatError, VirtualAddress};
use crate::symbols::{
    MAX_SYMBOL_NAME_BYTES, Reader, Symbol, SymbolKind, SymbolTable, SymbolTarget,
};

const MAX_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;
/// The import names of chained fixups, which can be stored compressed.
const MAX_IMPORT_TEXT_BYTES: usize = 512 * 1024;

#[derive(Debug)]
pub(super) struct Segment {
    pub(super) address: u64,
    pub(super) memory_size: u64,
    pub(super) file: u64,
    pub(super) file_size: u64,
    pub(super) backing: u64,
    pub(super) initial_protection: u32,
}

impl Segment {
    fn pointer(
        &self,
        image: &Executable,
        reader: &Reader<'_, impl ByteSource>,
        offset: u64,
        width: u64,
        source: u64,
    ) -> Result<(VirtualAddress, u64), FormatError> {
        let invalid = || {
            reader.invalid(
                "Mach-O dyld pointer is not uniquely file-backed in its segment",
                source,
            )
        };
        let address = VirtualAddress::new(self.address.checked_add(offset).ok_or_else(invalid)?);
        let file_delta = offset.checked_sub(self.backing).ok_or_else(invalid)?;
        if offset > self.memory_size
            || width > self.memory_size - offset
            || file_delta > self.file_size
            || width > self.file_size - file_delta
        {
            return Err(invalid());
        }
        let offset = self.file.checked_add(file_delta).ok_or_else(invalid)?;
        if reader.va(image, address, width).ok() != Some(offset) {
            return Err(invalid());
        }
        Ok((address, offset))
    }
}

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    metadata: &Metadata,
    result: &mut SymbolTable,
) -> Result<(), FormatError> {
    for payload in &image.mach_o_dyld.payloads {
        let label = payload.name();
        preserve_independent(reader, result, &label, |reader, output| {
            let length = payload.length as usize;
            if length > MAX_PAYLOAD_BYTES {
                return Err(FormatError::Limit {
                    resource: "Mach-O dyld payload bytes",
                    limit: MAX_PAYLOAD_BYTES,
                });
            }
            let bytes = reader.bytes(payload.offset, length)?;
            let data = Data {
                bytes: &bytes,
                offset: payload.offset,
                label: &label,
            };
            parse_payload(reader, image, metadata, *payload, data, output)
        })?;
    }
    parse_indirect(reader, image, metadata, result)
}

fn parse_payload<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    metadata: &Metadata,
    payload: Payload,
    data: Data<'_>,
    output: &mut SymbolTable,
) -> Result<(), FormatError> {
    match payload.kind {
        Kind::Rebase => rebase::parse(reader, image, metadata, data, output),
        Kind::Exports => exports::parse(reader, image, metadata, data, output),
        Kind::Bind | Kind::LazyBind | Kind::WeakBind => {
            binds::parse(reader, image, metadata, payload, data, output)
        }
        Kind::Chains => chains::parse(reader, image, metadata, data, output),
        Kind::FirmwareChains(starts) => {
            chains::parse_firmware(reader, image, metadata, starts, data, output)
        }
    }
}

fn parse_indirect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    metadata: &Metadata,
    result: &mut SymbolTable,
) -> Result<(), FormatError> {
    if let Some((offset, count)) = metadata.indirect {
        preserve_independent(
            reader,
            result,
            "LC_DYSYMTAB indirect symbols",
            |reader, output| indirect::parse(reader, image, metadata, offset, count, output),
        )?;
    }
    Ok(())
}

#[derive(Debug)]
struct Checkpoint {
    entries: usize,
    notes: usize,
    text: usize,
    pointers: usize,
}

impl Checkpoint {
    fn new<S: ByteSource>(reader: &Reader<'_, S>, output: &SymbolTable) -> Self {
        Self {
            entries: output.entries.len(),
            notes: output.notes.len(),
            text: reader.text_bytes,
            pointers: output
                .dyld_reference_sources
                .as_ref()
                .map_or(0, |sources| sources.pointers.len()),
        }
    }

    fn fail<S: ByteSource>(
        self,
        reader: &mut Reader<'_, S>,
        output: &mut SymbolTable,
        label: &str,
        error: FormatError,
    ) -> Result<(), FormatError> {
        if let Some(sources) = &mut output.dyld_reference_sources {
            if matches!(error, FormatError::Document(_)) {
                return Err(error);
            }
            sources.pointers.truncate(self.pointers);
        }
        output.entries.truncate(self.entries);
        output.notes.truncate(self.notes);
        reader.text_bytes = self.text;
        reader.note(output, &format!("{label}: {error}"))
    }
}

fn preserve_independent<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    output: &mut SymbolTable,
    label: &str,
    parse: impl FnOnce(&mut Reader<'_, S>, &mut SymbolTable) -> Result<(), FormatError>,
) -> Result<bool, FormatError> {
    let checkpoint = Checkpoint::new(reader, output);
    if let Err(error) = parse(reader, output) {
        checkpoint.fail(reader, output, label, error)?;
        return Ok(false);
    }
    Ok(true)
}

fn preferred_base(
    reader: &Reader<'_, impl ByteSource>,
    metadata: &Metadata,
    at: u64,
) -> Result<u64, FormatError> {
    let mut candidates = metadata
        .segments
        .iter()
        .filter(|segment| segment.file == 0 && segment.file_size != 0 && segment.backing == 0);
    let base = candidates.next().filter(|_| candidates.next().is_none());
    base.map(|segment| segment.address)
        .ok_or_else(|| reader.invalid("Mach-O dyld image base is absent or ambiguous", at))
}

fn library<'a>(
    reader: &Reader<'_, impl ByteSource>,
    metadata: &'a Metadata,
    ordinal: i64,
    at: u64,
) -> Result<(&'a str, Option<u64>), FormatError> {
    let special = match ordinal {
        0 => "<self>",
        -1 => "<main executable>",
        -2 => "<flat lookup>",
        -3 => "<weak lookup>",
        value if value > 0 => {
            return usize::try_from(value - 1)
                .ok()
                .and_then(|index| metadata.libraries.get(index))
                .map(|library| (library.as_str(), Some(value as u64)))
                .ok_or_else(|| reader.invalid("Mach-O dyld library ordinal is invalid", at));
        }
        _ => return Err(reader.invalid("Mach-O dyld special library ordinal is invalid", at)),
    };
    Ok((special, None))
}

#[derive(Clone, Copy)]
struct Data<'a> {
    bytes: &'a [u8],
    offset: u64,
    label: &'a str,
}

impl<'a> Data<'a> {
    fn cursor(self, pos: usize) -> Cursor<'a> {
        Cursor { data: self, pos }
    }

    fn at(self, index: usize) -> u64 {
        self.offset + index as u64
    }
}

struct Cursor<'a> {
    data: Data<'a>,
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn at(&self) -> u64 {
        self.data.at(self.pos)
    }

    fn take(
        &mut self,
        length: usize,
        reader: &Reader<'_, impl ByteSource>,
    ) -> Result<&'a [u8], FormatError> {
        let end = self
            .pos
            .checked_add(length)
            .filter(|end| *end <= self.data.bytes.len())
            .ok_or_else(|| reader.invalid("truncated Mach-O dyld record", self.at()))?;
        let bytes = &self.data.bytes[self.pos..end];
        self.pos = end;
        Ok(bytes)
    }

    fn byte(&mut self, reader: &Reader<'_, impl ByteSource>) -> Result<u8, FormatError> {
        Ok(self.take(1, reader)?[0])
    }

    fn uleb(&mut self, reader: &Reader<'_, impl ByteSource>) -> Result<u64, FormatError> {
        self.leb(reader, false)
    }

    fn sleb(&mut self, reader: &Reader<'_, impl ByteSource>) -> Result<i64, FormatError> {
        self.leb(reader, true).map(|value| value as i64)
    }

    fn leb(
        &mut self,
        reader: &Reader<'_, impl ByteSource>,
        signed: bool,
    ) -> Result<u64, FormatError> {
        let start = self.at();
        let mut value = 0;
        for shift in (0..=63).step_by(7) {
            let byte = self.byte(reader)?;
            let bits = u64::from(byte & 0x7f);
            if shift == 63
                && (if signed {
                    bits != 0 && bits != 0x7f
                } else {
                    bits > 1
                })
            {
                break;
            }
            value |= bits << shift;
            if byte & 0x80 == 0 {
                if signed && shift < 63 && byte & 0x40 != 0 {
                    value |= u64::MAX << (shift + 7);
                }
                return Ok(value);
            }
        }
        Err(reader.invalid("oversized Mach-O dyld LEB128 value", start))
    }

    fn name(&mut self, reader: &Reader<'_, impl ByteSource>) -> Result<&'a [u8], FormatError> {
        let start = self.at();
        let remaining = &self.data.bytes[self.pos.min(self.data.bytes.len())..];
        let length = remaining
            .iter()
            .take(MAX_SYMBOL_NAME_BYTES + 1)
            .position(|byte| *byte == 0)
            .ok_or_else(|| reader.invalid("overlong or unterminated Mach-O dyld name", start))?;
        self.pos += length + 1;
        Ok(&remaining[..length])
    }
}

fn row(
    reader: &Reader<'_, impl ByteSource>,
    kind: SymbolKind,
    name: String,
    offset: u64,
    length: u64,
    detail: String,
) -> Result<Symbol, FormatError> {
    Ok(Symbol {
        name,
        label: kind == SymbolKind::Fixup,
        kind,
        library: None,
        ordinal: None,
        target: SymbolTarget::Unavailable,
        record: reader.range(offset, length)?,
        size: None,
        detail,
    })
}

fn read_part<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    at: u64,
    bytes: &mut [u8],
    filled: &mut usize,
    budget: &mut usize,
) -> Result<bool, FormatError> {
    let count = (bytes.len() - *filled).min(*budget);
    if count == 0 {
        return Ok(false);
    }
    let end = *filled + count;
    reader.read_into(at + *filled as u64, &mut bytes[*filled..end])?;
    *budget -= count;
    if end == bytes.len() {
        *filled = 0;
        Ok(true)
    } else {
        *filled = end;
        Ok(false)
    }
}

fn signed_bits(value: u64, width: u32) -> i64 {
    ((value << (64 - width)) as i64) >> (64 - width)
}
