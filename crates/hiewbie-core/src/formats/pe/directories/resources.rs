//! PE resource names and directory links are relative to the directory root.
//! Payload locations use RVAs and are validated independently.

use crate::ByteSource;
use crate::formats::{
    Endian, Executable, FileRange, FormatError, Reader, StructureKind, StructureRecord,
    StructureStatus, u16_at,
};

use super::{describe_target, le32, relative, rva_span};

const MAX_NAME_UNITS: usize = 64;
const LEVELS: [&str; 3] = ["type", "name", "language"];
const FLAG: u64 = 1 << 31;

struct Tree {
    start: u64,
    len: u64,
}

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    span: FileRange,
) -> Result<(), FormatError> {
    Tree {
        start: relative(reader, span),
        len: span.len,
    }
    .directory(reader, image, "", &mut vec![0])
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
        &self,
        reader: &mut Reader<'_, S>,
        image: &mut Executable,
        prefix: &str,
        ancestors: &mut Vec<u64>,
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
            let identity = if identity & FLAG == 0 {
                format!("#{identity}")
            } else {
                self.name(reader, identity & !FLAG)?
            };
            let level = LEVELS[ancestors.len() - 1];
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
                self.directory(reader, image, &format!("{path} / "), ancestors)?;
                ancestors.pop();
            } else {
                self.payload(reader, image, target, &path)?;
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
        let name = String::from_utf16(&value[..units])
            .map_err(|_| reader.invalid("resource name contains invalid UTF-16", at + 2))?;
        Ok(format!("\"{name}\""))
    }

    fn payload<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        image: &mut Executable,
        at: u64,
        path: &str,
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
        Ok(())
    }
}
