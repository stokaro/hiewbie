//! Optional linear executable directories. Malformed metadata does not hide the page map.

use std::collections::BTreeMap;

use super::*;

mod fixups;

struct LocalEntry {
    object: u64,
    offset: u64,
    target: Option<FileRange>,
    logical: Option<LogicalLocation>,
}

fn record_targeted(
    reader: &Reader<'_, impl ByteSource>,
    image: &mut Executable,
    record: StructureRecord,
    logical: Option<LogicalLocation>,
) -> Result<(), FormatError> {
    let index = image.records.len();
    reader.record(image, record)?;
    if let Some(target) = logical {
        image.logical_targets.insert(index, target);
    }
    Ok(())
}

struct Table {
    start: u64,
    end: u64,
}

impl Table {
    fn check<S: ByteSource>(
        &self,
        reader: &Reader<'_, S>,
        at: u64,
        len: u64,
    ) -> Result<(), FormatError> {
        if at < self.start || at > self.end || len > self.end - at {
            return Err(reader.invalid("linear executable record exceeds its table", at));
        }
        Ok(())
    }

    fn read<const N: usize>(
        &self,
        reader: &mut Reader<'_, impl ByteSource>,
        at: u64,
    ) -> Result<[u8; N], FormatError> {
        self.check(reader, at, N as u64)?;
        reader.read::<N>(at)
    }

    fn text(
        &self,
        reader: &mut Reader<'_, impl ByteSource>,
        at: u64,
        len: usize,
    ) -> Result<String, FormatError> {
        self.check(reader, at, len as u64)?;
        let mut bytes = [0; 255];
        reader.read_into(at, &mut bytes[..len])?;
        Ok(crate::formats::name(&bytes[..len]))
    }
}

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    header: &Header,
    objects: &[Object],
    loader: std::ops::Range<u64>,
) -> Result<(), FormatError> {
    let mut entries = BTreeMap::new();
    if header.get(0x5c) != 0 {
        let result = loader_table(reader, header, 0x5c, &loader)
            .and_then(|table| entry_table(reader, image, &table, objects, &mut entries));
        note_problem(reader, image, "entry table", result)?;
    }
    if header.get(0x54) != 0 {
        let result = loader_table(reader, header, 0x50, &loader)
            .and_then(|table| resources(reader, image, &table, objects, header.get(0x54)));
        note_problem(reader, image, "resource table", result)?;
    }
    if header.get(0x58) != 0 {
        let result = loader_table(reader, header, 0x58, &loader)
            .and_then(|table| names(reader, image, &table, true, &entries));
        note_problem(reader, image, "resident names", result)?;
    }
    if header.get(0x8c) != 0 {
        let start = header.get(0x88);
        let len = header.get(0x8c);
        let result = if start < header.base + HEADER_SIZE as u64 {
            Err(reader.invalid("invalid nonresident name offset", start))
        } else {
            reader.range(start, len).and_then(|range| {
                image.file_inventory.claim_independent(Ok(range));
                names(
                    reader,
                    image,
                    &Table {
                        start,
                        end: start + len,
                    },
                    false,
                    &entries,
                )
            })
        };
        note_problem(reader, image, "nonresident names", result)?;
    }
    if header.get(0x9c) != 0 {
        let start = header.get(0x98);
        let result = if start < header.base + HEADER_SIZE as u64 {
            Err(reader.invalid("invalid debug information offset", start))
        } else {
            reader.range(start, header.get(0x9c)).map(|range| {
                image.file_inventory.claim_independent(Ok(range));
            })
        };
        note_problem(reader, image, "debug information", result)?;
    }
    if header.get(0x30) != 0 {
        let start = header.relative(0x68);
        let result = if header.get(0x68) < HEADER_SIZE as u64 {
            Err(reader.invalid("invalid fixup section offset", start))
        } else {
            reader.range(start, header.get(0x30)).map(|range| {
                image.file_inventory.claim_independent(Ok(range));
            })
        };
        note_problem(reader, image, "fixup storage", result)?;
    }
    if header.get(0x68) != 0 || header.get(0x70) != 0 || header.get(0x78) != 0 {
        let result = imports(reader, image, header, loader.end);
        note_problem(reader, image, "import names", result)?;
    }
    if header.get(0x6c) != 0 {
        let result = fixups::inspect(reader, image, header, objects, &entries, loader.end);
        image.linear_fixups.incomplete |= result.is_err();
        note_problem(reader, image, "fixups", result)?;
    } else if header.get(0x30) != 0 || header.get(0x68) != 0 {
        image.linear_fixups.incomplete = true;
    }
    Ok(())
}

fn note_problem<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    table: &str,
    result: Result<(), FormatError>,
) -> Result<(), FormatError> {
    match result {
        Ok(()) => Ok(()),
        Err(error @ FormatError::Document(_)) => Err(error),
        Err(error) => {
            image.file_inventory.incomplete = true;
            reader.note(image, format!("Linear executable {table}: {error}"))
        }
    }
}

fn loader_table(
    reader: &Reader<'_, impl ByteSource>,
    header: &Header,
    field: usize,
    loader: &std::ops::Range<u64>,
) -> Result<Table, FormatError> {
    let start = header.relative(field);
    if header.get(field) == 0 || !loader.contains(&start) {
        return Err(reader.invalid(
            "optional linear executable table is outside the loader",
            start,
        ));
    }
    let end = [0x50, 0x58, 0x5c, 0x60]
        .into_iter()
        .filter(|&offset| header.get(offset) != 0)
        .map(|offset| header.relative(offset))
        .filter(|offset| *offset > start)
        .fold(loader.end, u64::min);
    Ok(Table { start, end })
}

fn entry_table(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    table: &Table,
    objects: &[Object],
    entries: &mut BTreeMap<u64, LocalEntry>,
) -> Result<(), FormatError> {
    let mut at = table.start;
    let mut ordinal = 1u64;
    let format = image.format;
    loop {
        let [count] = table.read::<1>(reader, at)?;
        if count == 0 {
            return Ok(());
        }
        let [kind] = table.read::<1>(reader, at + 1)?;
        let next = ordinal + u64::from(count);
        if next > 65536 {
            return Err(reader.invalid("linear executable entry ordinal exceeds 16 bits", at));
        }
        if kind == 0 {
            ordinal = next;
            at += 2;
            continue;
        }
        let size = match kind {
            1 => 3,
            2 | 3 => 5,
            4 => 7,
            _ => {
                return Err(
                    reader.invalid("unsupported linear executable entry bundle kind", at + 1)
                );
            }
        };
        let object_id = u64::from(word(&table.read::<2>(reader, at + 2)?, 0));
        at += 4;
        for ordinal in ordinal..next {
            table.check(reader, at, size)?;
            let record = reader.range(at, size)?;
            let mut row = [0; 7];
            reader.read_into(at, &mut row[..size as usize])?;
            let entry_index = image.records.len();

            let (target, logical, detail, status, forwarder) = if kind == 4 {
                let module = word(&row, 1);
                let procedure = u32_at(&row, 3, Endian::Little);
                let domain = if row[0] & 1 != 0 {
                    "ordinal"
                } else {
                    "name offset"
                };
                (
                    None,
                    None,
                    format!(
                        "Unresolved forwarder to import module {module}, {domain} {procedure:X}"
                    ),
                    StructureStatus::Unsupported,
                    Some(LinearForwarder { module, procedure }),
                )
            } else {
                let offset = if kind == 3 {
                    dword(&row, 1)
                } else {
                    u64::from(word(&row, 1))
                };
                let object = object_id
                    .checked_sub(1)
                    .and_then(|index| objects.get(index as usize));
                let target = object.and_then(|object| checked_target(image, object, offset, 1));
                let logical = object.and_then(|object| logical_target(image, object, offset, 1));
                entries.insert(
                    ordinal,
                    LocalEntry {
                        object: object_id,
                        offset,
                        target,
                        logical,
                    },
                );
                (
                    target,
                    logical,
                    format!("entry type {kind}, object {object_id}:{offset:X}"),
                    StructureStatus::Interpreted,
                    None,
                )
            };
            record_targeted(
                reader,
                image,
                StructureRecord {
                    name: format!("{format}.Entry[{ordinal}]"),
                    kind: StructureKind::EntryPoint,
                    record,
                    target,
                    status,
                    detail,
                },
                logical,
            )?;
            // The legacy export list tests the low bit for every bundle.
            // A by-name forwarder still retains its full structure record.
            if row[0] & 1 != 0 {
                image.linear_exports.push(LinearExport {
                    ordinal: ordinal as u16,
                    name: String::new(),
                    resident: false,
                    record_index: entry_index,
                    forwarder,
                });
            }
            at += size;
        }
        ordinal = next;
    }
}

fn names(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    table: &Table,
    resident: bool,
    entries: &BTreeMap<u64, LocalEntry>,
) -> Result<(), FormatError> {
    let mut at = table.start;
    let format = image.format;
    let label = if resident {
        "ResidentName"
    } else {
        "NonresidentName"
    };
    loop {
        let [len] = table.read::<1>(reader, at)?;
        if len == 0 {
            return Ok(());
        }
        let text = table.text(reader, at + 1, usize::from(len))?;
        let ordinal = word(&table.read::<2>(reader, at + 1 + u64::from(len))?, 0);
        let size = u64::from(len) + 3;
        let entry = entries.get(&u64::from(ordinal));
        record_targeted(
            reader,
            image,
            StructureRecord {
                name: format!("{format}.{label} {text}"),
                kind: StructureKind::Name,
                record: reader.range(at, size)?,
                target: entry.and_then(|entry| entry.target),
                status: StructureStatus::Interpreted,
                detail: format!("entry ordinal {ordinal}"),
            },
            entry.and_then(|entry| entry.logical),
        )?;
        // The resident table is read first. Preserve the first name shown for
        // each ordinal while retaining all aliases as independent records.
        if let Ok(index) = image
            .linear_exports
            .binary_search_by_key(&ordinal, |entry| entry.ordinal)
            && image.linear_exports[index].name.is_empty()
        {
            let export = &mut image.linear_exports[index];
            export.name = text;
            export.resident = resident;
            if !export.name.trim().is_empty()
                && let Some(target) = entry.and_then(|entry| entry.target)
            {
                // The first resident name takes priority over nonresident aliases.
                image
                    .linear_export_names
                    .entry(target.offset)
                    .or_insert(index);
            }
        }
        at += size;
    }
}

fn resources(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    table: &Table,
    objects: &[Object],
    count: u64,
) -> Result<(), FormatError> {
    table.check(reader, table.start, count * 14)?;
    let format = image.format;
    for index in 0..count {
        let at = table.start + 14 * index;
        let row = table.read::<14>(reader, at)?;
        let kind = word(&row, 0);
        let id = word(&row, 2);
        let len = dword(&row, 4);
        let object_id = word(&row, 8);
        let delta = dword(&row, 10);
        let object = object_id
            .checked_sub(1)
            .and_then(|index| objects.get(usize::from(index)));
        let target = object.and_then(|object| checked_target(image, object, delta, len));
        let logical = object
            .filter(|_| target.is_none())
            .and_then(|object| logical_target(image, object, delta, len));
        record_targeted(
            reader,
            image,
            StructureRecord {
                name: format!("{format}.Resource[{index}] type {kind} ID {id}"),
                kind: StructureKind::Resource,
                record: reader.range(at, 14)?,
                target,
                status: StructureStatus::Interpreted,
                detail: format!(
                    "object {object_id}:{delta:X}, size {len:X}; target requires contiguous stored bytes or a checked logical range"
                ),
            },
            logical,
        )?;
    }
    Ok(())
}

fn imports(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    header: &Header,
    loader_end: u64,
) -> Result<(), FormatError> {
    let format = image.format;
    let fixup = header.relative(0x68);
    let modules = header.relative(0x70);
    let procedures = header.relative(0x78);
    let end = fixup + header.get(0x30);
    if header.get(0x68) == 0
        || header.get(0x70) == 0
        || header.get(0x78) == 0
        || fixup < loader_end
        || fixup > modules
        || modules > procedures
        || procedures > end
    {
        return Err(reader.invalid("invalid linear executable import table bounds", modules));
    }
    reader.range(fixup, end - fixup)?;
    let table = Table {
        start: modules,
        end: procedures,
    };
    let mut at = modules;
    for index in 1..=header.get(0x74) {
        let [len] = table.read::<1>(reader, at)?;
        if len == 0 {
            return Err(reader.invalid("empty linear executable module import", at));
        }
        let name = table.text(reader, at + 1, usize::from(len))?;
        let record_index = image.records.len();
        reader.record(
            image,
            StructureRecord {
                name: format!("{format}.ImportModule[{index}] {name}"),
                kind: StructureKind::Import,
                record: reader.range(at, 1 + u64::from(len))?,
                target: None,
                status: StructureStatus::Interpreted,
                detail: "external module".into(),
            },
        )?;
        image
            .linear_import_modules
            .push(super::LinearImportModule { name, record_index });
        at += 1 + u64::from(len);
    }
    let end = if header.get(0x7c) == 0 {
        end
    } else {
        let checksums = header.relative(0x7c);
        if !(procedures..=end).contains(&checksums) {
            return Err(reader.invalid("invalid linear executable page checksum offset", checksums));
        }
        checksums
    };
    let table = Table {
        start: procedures,
        end,
    };
    at = procedures;
    if at < end {
        if table.read::<1>(reader, at)? != [0] {
            return Err(reader.invalid("missing linear executable null procedure name", at));
        }
        at += 1;
    }
    for _ in 0..MAX_FORMAT_ENTRIES {
        if at == end {
            return Ok(());
        }
        let [flags] = table.read::<1>(reader, at)?;
        let len = flags & 0x7f;
        let size = 1 + u64::from(len);
        if len != 0 {
            let text = table.text(reader, at + 1, usize::from(len))?;
            reader.record(
                image,
                StructureRecord {
                    name: format!("{format}.ImportProcedure[{:X}] {text}", at - procedures),
                    kind: StructureKind::Import,
                    record: reader.range(at, size)?,
                    target: None,
                    status: StructureStatus::Interpreted,
                    detail: "external procedure name".into(),
                },
            )?;
        }
        at += size;
    }
    if at == end {
        Ok(())
    } else {
        Err(FormatError::Limit {
            resource: "linear import procedure names",
            limit: MAX_FORMAT_ENTRIES,
        })
    }
}
