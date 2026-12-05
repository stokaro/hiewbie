//! PE resource names and directory links are relative to the directory root.
//! Payload locations use RVAs and are validated independently.

use crate::ByteSource;
use crate::formats::{
    Endian, Executable, FileRange, FormatError, MAX_FORMAT_RECORDS, MAX_FORMAT_TEXT_BYTES,
    PeResource, PeResourceId, Reader, StructureKind, StructureRecord, StructureStatus, u16_at,
};

use super::{describe_target, le32, relative, rva_span};

const MAX_NAME_UNITS: usize = 64;
const LEVELS: [&str; 3] = ["type", "name", "language"];
const FLAG: u64 = 1 << 31;
const RT_STRING: u32 = 6;
const STRINGS_PER_BLOCK: u16 = 16;
const MAX_STRING_PAYLOAD_BYTES: u64 = 64 * 1024;
const MAX_STRING_ROWS: usize = 512;

#[derive(Default)]
struct StringBudget {
    bytes: u64,
    rows: usize,
}

struct Tree {
    start: u64,
    len: u64,
    strings: StringBudget,
}

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    span: FileRange,
) -> Result<(), FormatError> {
    Tree {
        start: relative(reader, span),
        len: span.len,
        strings: StringBudget::default(),
    }
    .directory(reader, image, "", &mut vec![0], [None; LEVELS.len()])
}

impl Tree {
    fn at<S: ByteSource>(
        &self,
        reader: &Reader<'_, S>,
        offset: u64,
        size: u64,
    ) -> Result<u64, FormatError> {
        if offset > self.len || size > self.len - offset {
            return Err(reader.invalid("resource metadata exceeds its directory range", self.start));
        }
        Ok(self.start + offset)
    }

    fn directory<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &mut Executable,
        prefix: &str,
        ancestors: &mut Vec<u64>,
        keys: [Option<&PeResourceId>; LEVELS.len()],
    ) -> Result<(), FormatError> {
        let offset = *ancestors.last().expect("root directory is always present");
        let at = self.at(reader, offset, 16)?;
        let header = reader.read::<16>(at)?;
        let named = usize::from(u16_at(&header, 12, Endian::Little));
        let ids = usize::from(u16_at(&header, 14, Endian::Little));
        let count = named + ids;
        let entries = self.at(reader, offset + 16, 0)?;
        reader.table(entries, count, 8)?;
        self.at(reader, offset + 16, count as u64 * 8)?;

        for index in 0..count {
            let entry = entries + index as u64 * 8;
            let fields = reader.read::<8>(entry)?;
            let identity = le32(&fields, 0);
            let destination = le32(&fields, 4);
            if (identity & FLAG != 0) != (index < named) {
                return Err(
                    reader.invalid("resource name and integer entry counts disagree", entry)
                );
            }
            let depth = ancestors.len() - 1;
            let mut keys = keys;
            let identity = if identity & FLAG == 0 {
                PeResourceId::Number(identity as u32)
            } else {
                PeResourceId::Name(self.name(reader, identity & !FLAG)?)
            };
            keys[depth] = Some(&identity);
            let level = LEVELS[depth];
            let path = format!("{prefix}{level} {identity}");
            let directory = destination & FLAG != 0;
            let second = destination & !FLAG;
            let target = self.at(reader, second, 16)?;
            let cycle = directory && ancestors.contains(&second);
            let too_deep = directory && ancestors.len() == LEVELS.len();
            let detail = match (directory, cycle, too_deep) {
                (true, true, _) => "cyclic directory link",
                (true, _, true) => "subdirectory beyond type/name/language depth",
                (true, _, _) => "child directory header",
                (false, _, _) => "resource data entry",
            };
            reader.record(
                image,
                StructureRecord {
                    name: format!("PE.Resource {path}"),
                    kind: StructureKind::Resource,
                    record: reader.range(entry, 8)?,
                    target: Some(reader.range(target, 16)?),
                    status: if cycle || too_deep {
                        StructureStatus::Unsupported
                    } else {
                        StructureStatus::Interpreted
                    },
                    detail: detail.into(),
                },
            )?;
            if cycle {
                return Err(reader.invalid("resource directory contains a cycle", entry + 4));
            }
            if too_deep {
                return Err(reader.invalid("resource directory exceeds three levels", entry + 4));
            }
            if directory {
                ancestors.push(second);
                self.directory(reader, image, &format!("{path} / "), ancestors, keys)?;
                ancestors.pop();
            } else {
                self.payload(reader, image, target, &path, keys)?;
            }
        }
        Ok(())
    }

    fn name<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        offset: u64,
    ) -> Result<String, FormatError> {
        let at = self.at(reader, offset, 2)?;
        let units = usize::from(u16_at(&reader.read::<2>(at)?, 0, Endian::Little));
        if units > MAX_NAME_UNITS {
            return Err(FormatError::Limit {
                resource: "resource UTF-16 name units",
                limit: MAX_NAME_UNITS,
            });
        }
        self.at(reader, offset + 2, units as u64 * 2)?;
        let mut bytes = [0; MAX_NAME_UNITS * 2];
        reader.read_into(at + 2, &mut bytes[..units * 2])?;
        let mut value = [0; MAX_NAME_UNITS];
        for (i, word) in value[..units].iter_mut().enumerate() {
            *word = u16_at(&bytes, i * 2, Endian::Little);
        }
        String::from_utf16(&value[..units])
            .map_err(|_| reader.invalid("resource name contains invalid UTF-16", at + 2))
    }

    fn payload<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &mut Executable,
        at: u64,
        path: &str,
        keys: [Option<&PeResourceId>; LEVELS.len()],
    ) -> Result<(), FormatError> {
        let data = reader.read::<16>(at)?;
        let rva = le32(&data, 0);
        let size = le32(&data, 4);
        let code_page = le32(&data, 8);
        let mut detail = format!("payload RVA 0x{rva:X}; size 0x{size:X}; code page {code_page}");
        let mapped = if size == 0 {
            Ok(None)
        } else {
            rva_span(reader, image, rva, size).map(Some)
        };
        let (status, target) = describe_target(&mut detail, mapped);
        let index = image.records.len();
        reader.record(
            image,
            StructureRecord {
                name: format!("PE.ResourceData {path}"),
                kind: StructureKind::ResourceData,
                record: reader.range(at, 16)?,
                target,
                status,
                detail,
            },
        )?;
        if let [Some(kind), name, language] = keys {
            image.pe_resources.push(PeResource {
                record_index: index,
                kind: kind.clone(),
                name: name.cloned(),
                language: language.cloned(),
                size: size as u32,
            });
        }
        if let (Some(PeResourceId::Number(RT_STRING)), Some(target)) = (keys[0], target) {
            let problem = match keys {
                [
                    _,
                    Some(PeResourceId::Number(block)),
                    Some(PeResourceId::Number(language)),
                ] if (1..=4096).contains(block) && *language <= u32::from(u16::MAX) => {
                    match self.string_block(reader, image, target, *block as u16, *language as u16)
                    {
                        Ok(()) => None,
                        Err(error @ (FormatError::Invalid { .. } | FormatError::Limit { .. })) => {
                            Some(error.to_string())
                        }
                        Err(error) => return Err(error),
                    }
                }
                _ => Some("invalid RT_STRING block or language identifier".into()),
            };
            if let Some(problem) = problem {
                let row = &mut image.records[index];
                row.status = StructureStatus::Unsupported;
                row.detail.push_str("; ");
                row.detail.push_str(&problem);
            }
        }
        Ok(())
    }

    fn string_block<S: ByteSource>(
        &mut self,
        reader: &mut Reader<'_, S>,
        image: &mut Executable,
        target: FileRange,
        block: u16,
        language: u16,
    ) -> Result<(), FormatError> {
        if STRINGS_PER_BLOCK as usize > MAX_STRING_ROWS - self.strings.rows
            || STRINGS_PER_BLOCK as usize > MAX_FORMAT_RECORDS - image.records.len()
        {
            return Err(FormatError::Limit {
                resource: "PE string resource rows",
                limit: MAX_STRING_ROWS,
            });
        }
        if target.len > MAX_STRING_PAYLOAD_BYTES - self.strings.bytes {
            return Err(FormatError::Limit {
                resource: "PE string resource payload bytes",
                limit: MAX_STRING_PAYLOAD_BYTES as usize,
            });
        }
        self.strings.bytes += target.len;
        let base = relative(reader, target);
        let mut payload = vec![0; target.len as usize];
        reader.read_into(base, &mut payload)?;
        let mut cursor = 0;
        for slot in 0..STRINGS_PER_BLOCK {
            let length = payload.get(cursor..cursor + 2).ok_or_else(|| {
                reader.invalid("truncated RT_STRING length", base + cursor as u64)
            })?;
            let units = usize::from(u16_at(length, 0, Endian::Little));
            let first_unit = cursor + 2;
            let end = first_unit + units * 2;
            let bytes = payload.get(first_unit..end).ok_or_else(|| {
                reader.invalid("truncated RT_STRING value", base + first_unit as u64)
            })?;
            let (status, detail) = string_value(bytes);
            let id = (block - 1) * STRINGS_PER_BLOCK + slot;
            let target = (status == StructureStatus::Interpreted && units != 0)
                .then(|| reader.range(base + first_unit as u64, (units * 2) as u64))
                .transpose()?;
            reader.record(
                image,
                StructureRecord {
                    name: format!("PE.ResourceString ID {id} / language #{language}"),
                    kind: StructureKind::ResourceString { id, language },
                    record: reader.range(base + cursor as u64, (end - cursor) as u64)?,
                    target,
                    status,
                    detail,
                },
            )?;
            self.strings.rows += 1;
            cursor = end;
        }
        if cursor != payload.len() {
            return Err(reader.invalid("extra bytes after RT_STRING slots", base + cursor as u64));
        }
        Ok(())
    }
}

fn string_value(bytes: &[u8]) -> (StructureStatus, String) {
    let (words, _) = bytes.as_chunks::<2>();
    let words = words.iter().copied().map(u16::from_le_bytes);
    let mut value = String::new();
    for scalar in char::decode_utf16(words) {
        let Ok(scalar) = scalar else {
            return (StructureStatus::Unsupported, "Invalid UTF-16".into());
        };
        if value.len() + scalar.len_utf8() > MAX_FORMAT_TEXT_BYTES {
            return (
                StructureStatus::Unsupported,
                "PE string exceeds the text limit".into(),
            );
        }
        value.push(scalar);
    }
    (StructureStatus::Interpreted, value)
}
