//! Delayed and bound imports are independent PE directories.

use super::{
    Directory, ImportSource, LE, MAX_SYMBOLS, PeImportDescriptor, PeImportKind, RVA_END, Reader,
    Symbol, SymbolKind, SymbolTable, SymbolTarget, Thunks, directory_offset, map, name,
    parse_thunks, thunk, u16_at, u32_at,
};
use crate::ByteSource;
use crate::formats::{BinaryFormat, Executable, FormatError};

#[derive(Clone, Copy, Debug)]
pub(super) enum AddressDomain {
    Rva,
    Va32,
}

impl AddressDomain {
    pub(super) fn rva(
        self,
        reader: &Reader<'_, impl ByteSource>,
        image: &Executable,
        value: u64,
        provenance: u64,
    ) -> Result<u64, FormatError> {
        if value == 0 {
            return Ok(0);
        }
        match self {
            Self::Rva => Ok(value),
            Self::Va32 => value
                .checked_sub(image.image_base.map_or(RVA_END, |base| base.get()))
                .filter(|rva| *rva != 0 && *rva < RVA_END)
                .ok_or_else(|| {
                    reader.invalid(
                        "legacy PE delay VA is outside the preferred image",
                        provenance,
                    )
                }),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct DelayImport {
    pub(super) lookup: u64,
    pub(super) iat: u64,
    pub(super) domain: AddressDomain,
    pub(super) library: u64,
    bound: u64,
    unload: u64,
}

impl DelayImport {
    pub(super) fn decode<S: ByteSource>(
        reader: &Reader<'_, S>,
        image: &Executable,
        words: &[u8],
        at: u64,
        width: u64,
    ) -> Result<Self, FormatError> {
        let domain = match u32_at(words, 0, LE) {
            1 => AddressDomain::Rva,
            0 if image.format == BinaryFormat::Pe32 => AddressDomain::Va32,
            0 => return Err(reader.invalid("legacy VA-form delay descriptor in PE32+", at)),
            _ => {
                return Err(reader.invalid("reserved attributes in PE delay import descriptor", at));
            }
        };
        let rva = |field| {
            domain.rva(
                reader,
                image,
                u64::from(u32_at(words, field, LE)),
                at + field as u64,
            )
        };
        let (library, handle, iat, lookup, bound, unload) =
            (rva(4)?, rva(8)?, rva(12)?, rva(16)?, rva(20)?, rva(24)?);
        if iat == 0 || lookup == 0 {
            return Err(reader.invalid("PE delay import descriptor lacks an INT or IAT", at + 12));
        }
        if handle != 0 {
            // A module handle may live in the loader's zero-filled data.
            let address = super::address(reader, image, handle)?.get();
            if !image.regions.iter().any(|region| {
                address
                    .checked_sub(region.address.get())
                    .is_some_and(|delta| {
                        delta < region.memory_size && width <= region.memory_size - delta
                    })
            }) {
                return Err(
                    reader.invalid("PE delay module handle is outside image memory", at + 8)
                );
            }
        }
        Ok(Self {
            lookup,
            iat,
            domain,
            library,
            bound,
            unload,
        })
    }

    pub(super) fn optional_terminators<S: ByteSource>(
        self,
        reader: &Reader<'_, S>,
        image: &Executable,
        width: u64,
        entries: u64,
        descriptors: std::ops::Range<u64>,
    ) -> Result<[Option<u64>; 2], FormatError> {
        let size = (entries + 1) * width;
        let mut spans = [None; 4];
        for (index, rva) in [self.lookup, self.iat, self.bound, self.unload]
            .into_iter()
            .enumerate()
        {
            if rva == 0 {
                continue;
            }
            let at = map(reader, image, rva, size)?;
            if at < descriptors.end && descriptors.start < at + size {
                return Err(reader.invalid("PE delay thunk table overlaps its descriptors", at));
            }
            if spans[..index]
                .iter()
                .flatten()
                .any(|other| at < *other + size && *other < at + size)
            {
                return Err(reader.invalid("overlapping PE delay thunk tables", at));
            }
            spans[index] = Some(at);
        }
        Ok([spans[2], spans[3]].map(|offset| offset.map(|at| at + entries * width)))
    }
}

pub(super) fn delay<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    table: &mut SymbolTable,
    directory: Directory,
    width: u64,
) -> Result<(), FormatError> {
    let start = directory_offset(reader, image, directory, 32)?;
    for index in 0..=MAX_SYMBOLS {
        let delta = index as u64 * 32;
        let at = start + delta;
        if directory.size.saturating_sub(delta) < 32 {
            return Err(reader.invalid("unterminated PE delay import directory", at));
        }
        let words = reader.read::<32>(at)?;
        if words.iter().all(|byte| *byte == 0) {
            return Ok(());
        }
        if index == MAX_SYMBOLS {
            break;
        }
        let imports = DelayImport::decode(reader, image, &words, at, width)?;
        let DelayImport {
            lookup,
            iat,
            domain,
            library,
            bound,
            unload,
        } = imports;
        let library = name(reader, image, library, RVA_END)?;
        let first = table.entries.len();
        let hints = parse_thunks(
            reader,
            image,
            table,
            Thunks {
                lookup,
                iat,
                width,
                library: &library,
                source: ImportSource::Delay { domain },
            },
        )?;
        for at in imports
            .optional_terminators(
                reader,
                image,
                width,
                hints.len() as u64,
                start..start + directory.size,
            )?
            .into_iter()
            .flatten()
        {
            if thunk(reader, at, width)? != 0 {
                return Err(reader.invalid("PE optional delay IAT lacks a terminator", at));
            }
        }
        let timestamp = u32_at(&words, 28, LE);
        let symbols = first..table.entries.len();
        dependency(
            reader,
            table,
            at,
            32,
            library.clone(),
            format!(
                "delay-load DLL descriptor; INT RVA 0x{lookup:X}; IAT RVA 0x{iat:X}; optional bound/unload IAT RVAs 0x{bound:X}/0x{unload:X}; timestamp 0x{timestamp:08X}"
            ),
        )?;
        reader.push_pe_import_descriptor(
            table,
            PeImportDescriptor {
                kind: PeImportKind::Delay,
                name: library,
                record: reader.range(at, 32)?,
                symbols,
                hints,
            },
        )?;
    }
    Err(FormatError::Limit {
        resource: "PE delay descriptors",
        limit: MAX_SYMBOLS,
    })
}

struct BoundRecord {
    at: u64,
    name: u64,
    timestamp: u32,
    forwarder_of: Option<usize>,
}

pub(super) fn bound<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    output: &mut SymbolTable,
    directory: Directory,
) -> Result<(), FormatError> {
    let start = directory_offset(reader, image, directory, 8)?;
    let end = start + directory.size;
    let mut records = Vec::new();
    let mut cursor = start;
    let names_start = loop {
        if end - cursor < 8 {
            return Err(reader.invalid("unterminated PE bound-import descriptors", cursor));
        }
        let raw = reader.read::<8>(cursor)?;
        if raw == [0; 8] {
            break cursor + 8;
        }
        let forwarders = usize::from(u16_at(&raw, 6, LE));
        if forwarders + 1 > MAX_SYMBOLS - records.len() {
            return Err(FormatError::Limit {
                resource: "PE bound import records",
                limit: MAX_SYMBOLS,
            });
        }
        let parent = records.len();
        records.push(record(&raw, cursor, None));
        cursor += 8;
        for _ in 0..forwarders {
            if end - cursor < 8 {
                return Err(reader.invalid("truncated PE bound-forwarder records", cursor));
            }
            let raw = reader.read::<8>(cursor)?;
            if u16_at(&raw, 6, LE) != 0 {
                return Err(reader.invalid("nonzero reserved PE bound-forwarder field", cursor + 6));
            }
            records.push(record(&raw, cursor, Some(parent)));
            cursor += 8;
        }
    };
    // Names are offsets relative to the start of this directory. They may
    // legally be shared; none may reinterpret the descriptor/forwarder array.
    let mut names = Vec::with_capacity(records.len());
    for item in &records {
        let name_at = start + item.name;
        if name_at < names_start || name_at >= end {
            return Err(reader.invalid(
                "PE bound library name overlaps records or exceeds its table",
                item.at + 4,
            ));
        }
        let name = reader.c_string(name_at, end)?;
        if name.is_empty() {
            return Err(reader.invalid("empty PE bound library name", name_at));
        }
        reader.retain_text(name.len())?;
        names.push(name);
    }
    for (item, name) in records.iter().zip(&names) {
        let owner = item
            .forwarder_of
            .map_or_else(String::new, |index| format!(" from {}", names[index]));
        let kind = if item.forwarder_of.is_some() {
            "bound forwarder"
        } else {
            "bound DLL"
        };
        dependency(
            reader,
            output,
            item.at,
            8,
            name.clone(),
            format!(
                "{kind}{owner}; timestamp 0x{:08X}; no runtime symbol address",
                item.timestamp
            ),
        )?;
    }
    Ok(())
}

fn record(raw: &[u8; 8], at: u64, forwarder_of: Option<usize>) -> BoundRecord {
    BoundRecord {
        at,
        name: u64::from(u16_at(raw, 4, LE)),
        timestamp: u32_at(raw, 0, LE),
        forwarder_of,
    }
}

pub(super) fn dependency<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    output: &mut SymbolTable,
    at: u64,
    length: u64,
    name: String,
    detail: String,
) -> Result<(), FormatError> {
    let record = reader.range(at, length)?;
    reader.push(
        output,
        Symbol {
            name,
            label: false,
            kind: SymbolKind::Dependency,
            library: None,
            ordinal: None,
            target: SymbolTarget::Unavailable,
            record,
            size: None,
            detail,
        },
    )
}
