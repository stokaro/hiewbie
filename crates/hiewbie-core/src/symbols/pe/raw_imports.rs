//! The ordinary and delay import tables as stored rows.
//!
//! The descriptor decoders and address checks are those of the symbol view.
//! This reading keeps the rows before a damaged place, and it never derives a
//! name from a bound address.

use super::loader::{AddressDomain, DelayImport};
use super::{Directory, LE, MAX_SYMBOLS, OrdinaryImport, RVA_END, Reader, map, name, thunk};
use crate::ByteSource;
use crate::formats::{BinaryFormat, Executable, FileRange, FormatError, Rva};
use crate::symbols::{
    PeImportKind, PeRawImport, PeRawImportCell, PeRawImportEntry, u16_at, u32_at,
};

/// The tables that one descriptor refers to.
struct Tables {
    library: u64,
    lookup: u64,
    iat: u64,
    domain: AddressDomain,
    /// The descriptor stores only bound addresses.
    bound_only: bool,
}

/// Split off the errors that describe the stored bytes, so that the reading
/// can go on. Read failures and limits end it.
fn stored<T>(result: Result<T, FormatError>) -> Result<Result<T, String>, FormatError> {
    match result {
        Ok(value) => Ok(Ok(value)),
        Err(error @ (FormatError::Invalid { .. } | FormatError::InvalidValue { .. })) => {
            Ok(Err(error.to_string()))
        }
        Err(error) => Err(error),
    }
}

fn push(rows: &mut Vec<PeRawImport>, row: PeRawImport) -> Result<(), FormatError> {
    if rows.len() >= MAX_SYMBOLS {
        return Err(FormatError::Limit {
            resource: "PE raw import rows",
            limit: MAX_SYMBOLS,
        });
    }
    rows.push(row);
    Ok(())
}

pub(in crate::symbols) fn read<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
) -> Result<Vec<PeRawImport>, FormatError> {
    let mut rows = Vec::new();
    for (kind, directory) in [
        (PeImportKind::Ordinary, image.pe_imports.ordinary),
        (PeImportKind::Delay, image.pe_imports.delay),
    ] {
        if !directory.present() {
            continue;
        }
        match read_directory(reader, image, kind, directory, &mut rows) {
            Ok(()) => {}
            Err(error @ (FormatError::Invalid { .. } | FormatError::InvalidValue { .. })) => {
                push(&mut rows, PeRawImport::Problem(error.to_string()))?;
            }
            // The rows before the limit stay, and the last row says why the
            // list ends.
            Err(error @ FormatError::Limit { .. }) => {
                rows.push(PeRawImport::Problem(error.to_string()));
                return Ok(rows);
            }
            Err(error) => return Err(error),
        }
    }
    Ok(rows)
}

fn read_directory<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    kind: PeImportKind,
    directory: Directory,
    rows: &mut Vec<PeRawImport>,
) -> Result<(), FormatError> {
    let size: u64 = match kind {
        PeImportKind::Ordinary => 20,
        PeImportKind::Delay => 32,
    };
    let width = if image.format == BinaryFormat::Pe64 {
        8
    } else {
        4
    };
    for index in 0.. {
        let relative = index as u64 * size;
        let at = map(reader, image, directory.rva + relative, size)?;
        // A zero-size directory still has a readable table.
        if directory.size != 0 && directory.size.saturating_sub(relative) < size {
            return Err(reader.invalid("unterminated PE import directory", at));
        }
        let raw = reader.bytes(at, size as usize)?;
        if raw.iter().all(|byte| *byte == 0) {
            break;
        }
        let words: Vec<u32> = (0..raw.len())
            .step_by(4)
            .map(|field| u32_at(&raw, field, LE))
            .collect();
        let tables = match kind {
            PeImportKind::Ordinary => {
                let stored = OrdinaryImport::decode(&raw);
                Ok(Tables {
                    library: stored.library,
                    lookup: stored.lookup,
                    iat: stored.iat,
                    domain: AddressDomain::Rva,
                    bound_only: stored.lookup == 0 && stored.timestamp != 0,
                })
            }
            PeImportKind::Delay => stored(DelayImport::decode(reader, image, &raw, at, width))?
                .map(|stored| Tables {
                    library: stored.library,
                    lookup: stored.lookup,
                    iat: stored.iat,
                    domain: stored.domain,
                    bound_only: false,
                }),
        };
        let library = match &tables {
            Ok(tables) => Some(library_name(reader, image, tables.library)?),
            Err(_) => None,
        };
        let (name, problem) = match library {
            Some(Ok(name)) => (Some(name), None),
            Some(Err(problem)) => (None, Some(problem)),
            None => (None, None),
        };
        push(
            rows,
            PeRawImport::Descriptor {
                kind,
                index,
                record: reader.range(at, size)?,
                words,
                name,
            },
        )?;
        if let Some(problem) = problem {
            push(rows, PeRawImport::Problem(problem))?;
        }
        match tables {
            Ok(tables) => read_slots(reader, image, &tables, width, rows)?,
            Err(problem) => push(rows, PeRawImport::Problem(problem))?,
        }
    }
    Ok(())
}

type Named = (String, FileRange);

fn library_name<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    rva: u64,
) -> Result<Result<Named, String>, FormatError> {
    let text = match stored(name(reader, image, rva, RVA_END))? {
        Ok(text) => text,
        Err(problem) => return Ok(Err(problem)),
    };
    reader.retain_text(text.len())?;
    let at = map(reader, image, rva, 1)?;
    Ok(Ok((text, reader.range(at, 1)?)))
}

fn cell<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    rva: u64,
    width: u64,
) -> Result<Result<PeRawImportCell, String>, FormatError> {
    let at = match stored(map(reader, image, rva, width))? {
        Ok(at) => at,
        Err(problem) => return Ok(Err(problem)),
    };
    Ok(Ok(PeRawImportCell {
        rva: Rva::new(rva),
        record: reader.range(at, width)?,
        value: thunk(reader, at, width)?,
    }))
}

fn read_slots<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    tables: &Tables,
    width: u64,
    rows: &mut Vec<PeRawImport>,
) -> Result<(), FormatError> {
    if tables.lookup == 0 && tables.iat == 0 {
        return push(
            rows,
            PeRawImport::Problem("The descriptor has no lookup table and no IAT".into()),
        );
    }
    for index in 0.. {
        let delta = index as u64 * width;
        let mut read = |table: u64| {
            (table != 0)
                .then(|| cell(reader, image, table + delta, width))
                .transpose()
        };
        let lookup = read(tables.lookup)?;
        let address = read(tables.iat)?;
        // The unbound IAT repeats the lookup entries when that table is absent.
        let source = match lookup.as_ref().or(address.as_ref()) {
            Some(Ok(cell)) => *cell,
            Some(Err(problem)) => {
                return push(
                    rows,
                    PeRawImport::Problem(format!("Slot {index}: {problem}")),
                );
            }
            None => return Ok(()),
        };
        let address = address.and_then(Result::ok);
        if source.value == 0 {
            if let Some(extra) = address.filter(|cell| cell.value != 0) {
                push(
                    rows,
                    PeRawImport::Problem(format!(
                        "Slot {index}: the lookup table ends, the IAT stores {:X}",
                        extra.value
                    )),
                )?;
            }
            return Ok(());
        }
        let entry = if tables.bound_only {
            PeRawImportEntry::Unnamed("bound address, no lookup table".into())
        } else {
            entry(reader, image, tables.domain, source, width)?
        };
        push(
            rows,
            PeRawImport::Slot {
                index,
                lookup: lookup.and_then(Result::ok),
                address,
                entry,
            },
        )?;
    }
    Ok(())
}

fn entry<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    domain: AddressDomain,
    source: PeRawImportCell,
    width: u64,
) -> Result<PeRawImportEntry, FormatError> {
    let ordinal_flag = 1u64 << (width * 8 - 1);
    let value = source.value;
    if value & ordinal_flag != 0 {
        return Ok(match u16::try_from(value & !ordinal_flag) {
            Ok(ordinal) => PeRawImportEntry::Ordinal(ordinal),
            Err(_) => PeRawImportEntry::Unnamed("reserved bits in the ordinal".into()),
        });
    }
    let provenance = source.record.offset.get() - reader.slice.offset.get();
    let rva = match stored(domain.rva(reader, image, value, provenance))? {
        Ok(rva) => rva,
        Err(problem) => return Ok(PeRawImportEntry::Unnamed(problem)),
    };
    let at = match stored(map(reader, image, rva, 2))? {
        Ok(at) => at,
        Err(_) => {
            return Ok(PeRawImportEntry::Unnamed(
                "the entry is not the RVA of a name".into(),
            ));
        }
    };
    let hint = u16_at(&reader.read::<2>(at)?, 0, LE);
    Ok(match stored(name(reader, image, rva + 2, RVA_END))? {
        Ok(name) => {
            reader.retain_text(name.len())?;
            PeRawImportEntry::Name {
                hint,
                name,
                record: reader.range(at, 2)?,
            }
        }
        Err(problem) => PeRawImportEntry::Unnamed(problem),
    })
}
