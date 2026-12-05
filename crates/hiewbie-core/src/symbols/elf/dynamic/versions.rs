//! GNU version indices and declared version requirements.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::{ByteSource, FormatError, Loader, Reader, Strings, u16_at, u32_at};
use crate::formats::elf::dynamic::{DT_VERDEF, DT_VERDEFNUM, DT_VERNEED, DT_VERNEEDNUM, DT_VERSYM};

const MAX_VERSION_RECORDS: usize = 4096;

struct Version {
    name: String,
    requirement: Option<String>,
    record: u64,
}

#[derive(Default)]
pub(super) struct Versions {
    indices: Vec<u16>,
    records: BTreeMap<u16, Version>,
}

impl Versions {
    /// Returns true when an index has no matching version record.
    pub(super) fn annotate(&self, index: usize, detail: &mut String) -> bool {
        let Some(&value) = self.indices.get(index) else {
            return false;
        };
        let version_index = value & 0x7fff;
        if version_index < 2 {
            return false;
        }
        let Some(version) = self.records.get(&version_index) else {
            let _ = write!(detail, "; unresolved ELF version index {version_index}");
            return true;
        };
        let visibility = if value & 0x8000 != 0 { ", hidden" } else { "" };
        if let Some(file) = &version.requirement {
            let _ = write!(
                detail,
                "; requires {} from declared {} (version index {version_index}{visibility}, FO {:016X}); runtime provider unresolved",
                version.name, file, version.record,
            );
        } else {
            let _ = write!(
                detail,
                "; defines {} (version index {version_index}{visibility}, FO {:016X})",
                version.name, version.record,
            );
        }
        false
    }
}

pub(super) fn read<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &mut Reader<'_, S>,
    strings: Strings,
    symbols: usize,
) -> Result<Versions, FormatError> {
    let mut versions = Versions::default();
    let endian = loader.image.endian;
    let Some(address) = loader.get(DT_VERSYM) else {
        if [DT_VERDEF, DT_VERDEFNUM, DT_VERNEED, DT_VERNEEDNUM]
            .iter()
            .any(|&tag| loader.get(tag).is_some())
        {
            return Err(reader.invalid("ELF version records have no DT_VERSYM", 0));
        }
        return Ok(versions);
    };
    let bytes = symbols * 2;
    let at = loader.table_at(reader, address, bytes as u64)?;
    let bytes = reader.bytes(at, bytes)?;
    let (words, _) = bytes.as_chunks::<2>();
    versions.indices = words.iter().map(|word| u16_at(word, 0, endian)).collect();
    let mut remaining = MAX_VERSION_RECORDS;
    for (table_tag, count_tag, dependency, width, aux_width) in [
        (DT_VERDEF, DT_VERDEFNUM, false, 20, 8),
        (DT_VERNEED, DT_VERNEEDNUM, true, 16, 16),
    ] {
        let (start, count) = match (loader.get(table_tag), loader.get(count_tag)) {
            (None, None) => continue,
            (Some(start), Some(count)) if count != 0 => (start, count),
            _ => return Err(reader.invalid("incomplete ELF version table address/count tags", 0)),
        };
        charge(count, &mut remaining)?;
        let mut offset = 0_u64;
        for row in 0..count {
            let at = read_at(loader, reader, start, offset, width)?;
            let mut header = [0; 20];
            reader.read_into(at, &mut header[..width])?;
            if u16_at(&header, 0, endian) != 1 {
                return Err(reader.invalid("unsupported ELF version record revision", at));
            }
            let (index, num, aux, next, library) = if dependency {
                (
                    0,
                    u16_at(&header, 2, endian),
                    u32_at(&header, 8, endian),
                    u32_at(&header, 12, endian),
                    Some(strings.get(reader, u64::from(u32_at(&header, 4, endian)), at)?),
                )
            } else {
                (
                    u16_at(&header, 4, endian),
                    u16_at(&header, 6, endian),
                    u32_at(&header, 12, endian),
                    u32_at(&header, 16, endian),
                    None,
                )
            };
            if num == 0 || u64::from(aux) < width as u64 {
                return Err(reader.invalid("invalid ELF version auxiliary count or offset", at));
            }
            charge(u64::from(num), &mut remaining)?;
            let end = next_offset(reader, at, offset, next, width, row + 1 == count)?;
            let mut child = offset + u64::from(aux);
            for item in 0..num {
                if end.is_some_and(|end| child + aux_width as u64 > end) {
                    return Err(
                        reader.invalid("ELF version auxiliaries overlap the next record", at)
                    );
                }
                let child_at = read_at(loader, reader, start, child, aux_width)?;
                let mut record = [0; 16];
                reader.read_into(child_at, &mut record[..aux_width])?;
                let (id, name_at, next_at) = if dependency {
                    (u16_at(&record, 6, endian) & 0x7fff, 8, 12)
                } else {
                    (index, 0, 4)
                };
                let name = strings.get(
                    reader,
                    u64::from(u32_at(&record, name_at, endian)),
                    child_at,
                )?;
                if name.is_empty() {
                    return Err(reader.invalid("empty ELF version name", child_at));
                }
                if dependency || item == 0 {
                    if id == 0 || id > 0x7fff || (dependency && id < 2) {
                        return Err(reader.invalid("invalid ELF version identifier", child_at));
                    }
                    if library.as_ref().is_some_and(String::is_empty) {
                        return Err(reader.invalid("empty ELF version requirement filename", at));
                    }
                    reader.retain_text(name.len() + library.as_ref().map_or(0, String::len))?;
                    let record = reader.range(if dependency { child_at } else { at }, 1)?;
                    if versions
                        .records
                        .insert(
                            id,
                            Version {
                                name,
                                requirement: library.clone(),
                                record: record.offset.get(),
                            },
                        )
                        .is_some()
                    {
                        return Err(reader.invalid("duplicate ELF version identifier", child_at));
                    }
                }
                if let Some(next) = next_offset(
                    reader,
                    child_at,
                    child,
                    u32_at(&record, next_at, endian),
                    aux_width,
                    item + 1 == num,
                )? {
                    child = next;
                }
            }
            if let Some(end) = end {
                offset = end;
            }
        }
    }
    Ok(versions)
}

fn charge(count: u64, remaining: &mut usize) -> Result<(), FormatError> {
    if count > *remaining as u64 {
        return Err(FormatError::Limit {
            resource: "ELF version records and auxiliaries",
            limit: MAX_VERSION_RECORDS,
        });
    }
    *remaining -= count as usize;
    Ok(())
}

fn next_offset<S: ByteSource>(
    reader: &Reader<'_, S>,
    at: u64,
    offset: u64,
    next: u32,
    width: usize,
    last: bool,
) -> Result<Option<u64>, FormatError> {
    match (last, next as u64) {
        (true, 0) => Ok(None),
        (false, step) if step >= width as u64 => Ok(Some(offset + step)),
        _ => Err(reader.invalid("invalid ELF version list link or terminator", at)),
    }
}

fn read_at<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &Reader<'_, S>,
    start: u64,
    offset: u64,
    width: usize,
) -> Result<u64, FormatError> {
    // Offsets are sums of at most MAX_VERSION_RECORDS 32-bit distances.
    let at = loader.table_at(reader, start, offset + width as u64)?;
    Ok(at + offset)
}
