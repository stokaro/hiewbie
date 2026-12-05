//! Optional NetWare/x86 metadata between the variable header and stored data.

use super::shared::Shared;
use super::{
    ByteSource, Endian, Executable, FileRange, FormatError, NetWareVersion, Reader, StructureKind,
    StructureRecord, StructureStatus, u32_at,
};

const MAX_HEADERS: usize = 32;
const EXTENDED_FIELDS: [&str; 29] = [
    "LanguageId",
    "MessageOffset",
    "MessageLength",
    "MessageCount",
    "HelpOffset",
    "HelpLength",
    "RpcDataOffset",
    "RpcDataLength",
    "SharedCodeOffset",
    "SharedCodeLength",
    "SharedDataOffset",
    "SharedDataLength",
    "SharedFixupOffset",
    "SharedFixupCount",
    "SharedImportOffset",
    "SharedImportCount",
    "SharedPublicOffset",
    "SharedPublicCount",
    "SharedDebugOffset",
    "SharedDebugCount",
    "SharedInitializationOffset",
    "SharedExitOffset",
    "ProductId",
    "Reserved0",
    "Reserved1",
    "Reserved2",
    "Reserved3",
    "Reserved4",
    "Reserved5",
];

pub(super) struct Inspection {
    pub(super) end: u64,
    pub(super) shared: Option<Shared>,
    pub(super) payloads: Vec<FileRange>,
    pub(super) ambiguous_shared: bool,
}

impl Inspection {
    fn claim_payload(
        &mut self,
        reader: &Reader<'_, impl ByteSource>,
        image: &mut Executable,
        start: u64,
        length: u64,
        header_end: u64,
    ) {
        if length == 0 {
            return;
        }
        if start >= header_end
            && let Ok(span) = reader.range(start, length)
        {
            self.payloads.push(span);
        } else {
            image.file_inventory.incomplete = true;
        }
    }
}

pub(super) fn inspect(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    mut at: u64,
    end: u64,
) -> Result<Inspection, FormatError> {
    let mut inspection = Inspection {
        end: at,
        shared: None,
        payloads: Vec::new(),
        ambiguous_shared: false,
    };
    for _ in 0..MAX_HEADERS {
        let available = end - at;
        if available < 8 {
            return Ok(inspection);
        }
        let stamp = reader.read::<8>(at)?;
        let (name, stamp_size, parsed) = match &stamp {
            b"VeRsIoN#" => ("ProductVersion", 8, version(reader, image, at, available)),
            b"CoPyRiGh" if available >= 10 && reader.read::<2>(at + 8)? == *b"T=" => {
                ("Copyright", 10, copyright(reader, image, at, available))
            }
            b"MeSsAgEs" => (
                "Extended",
                8,
                extended(reader, image, at, available, &mut inspection),
            ),
            b"CuStHeAd" => (
                "CustomHeader",
                8,
                custom(reader, image, at, available, &mut inspection),
            ),
            _ => return Ok(inspection),
        };
        let (length, status, detail) = match parsed {
            Ok((length, detail)) => (length, StructureStatus::Interpreted, detail),
            Err(error @ FormatError::Document(_)) => return Err(error),
            Err(error) => (stamp_size, StructureStatus::Unsupported, error.to_string()),
        };
        reader.record(
            image,
            StructureRecord {
                name: format!("NetWare.{name}"),
                kind: StructureKind::Header,
                record: reader.range(at, length)?,
                target: None,
                status,
                detail,
            },
        )?;
        at += length;
        inspection.end = at;
        if status == StructureStatus::Unsupported {
            image.file_inventory.incomplete = true;
            return Ok(inspection);
        }
    }
    image.file_inventory.incomplete = true;
    reader.note(image, "NetWare auxiliary header count capped at 32.")?;
    Ok(inspection)
}

fn check_length(
    reader: &Reader<'_, impl ByteSource>,
    at: u64,
    length: u64,
    available: u64,
) -> Result<(), FormatError> {
    if length <= available {
        Ok(())
    } else {
        Err(reader.invalid("NetWare auxiliary header crosses its data boundary", at))
    }
}

fn version(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    at: u64,
    available: u64,
) -> Result<(u64, String), FormatError> {
    const LENGTH: u64 = 32;
    check_length(reader, at, LENGTH, available)?;
    let fields = reader.read::<24>(at + 8)?;
    let word = |index: usize| u32_at(&fields, index * 4, Endian::Little);
    let version = NetWareVersion {
        major: word(0),
        minor: word(1),
        revision: word(2),
        year: word(3),
        month: word(4),
        day: word(5),
    };
    for (index, name) in ["Major", "Minor", "Revision", "Year", "Month", "Day"]
        .into_iter()
        .enumerate()
    {
        reader.field(
            image,
            format!("NetWare.ProductVersion.{name}"),
            u64::from(word(index)),
            at + 8 + index as u64 * 4,
            4,
        )?;
    }
    if let Some(module) = &mut image.netware {
        module.product_version.get_or_insert(version);
    }
    Ok((
        LENGTH,
        format!(
            "{}.{}.{} {:04}-{:02}-{:02}",
            version.major,
            version.minor,
            version.revision,
            version.year,
            version.month,
            version.day
        ),
    ))
}

fn copyright(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    at: u64,
    available: u64,
) -> Result<(u64, String), FormatError> {
    check_length(reader, at, 12, available)?;
    let count = usize::from(reader.read::<1>(at + 10)?[0]);
    let length = 12 + count as u64;
    check_length(reader, at, length, available)?;
    let mut bytes = [0; 256];
    reader.read_into(at + 11, &mut bytes[..=count])?;
    if bytes[count] != 0 || bytes[..count].contains(&0) {
        return Err(reader.invalid("invalid NetWare copyright terminator", at + 11));
    }
    reader.field(image, "NetWare.Copyright.Length", count as u64, at + 10, 1)?;
    Ok((
        length,
        String::from_utf8_lossy(&bytes[..count]).into_owned(),
    ))
}

fn extended(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    at: u64,
    available: u64,
    inspection: &mut Inspection,
) -> Result<(u64, String), FormatError> {
    const LENGTH: u64 = 8 + 4 * EXTENDED_FIELDS.len() as u64;
    check_length(reader, at, LENGTH, available)?;
    let fields = reader.read::<{ EXTENDED_FIELDS.len() * 4 }>(at + 8)?;
    let word = |index: usize| u32_at(&fields, index * 4, Endian::Little);
    for (index, name) in EXTENDED_FIELDS.into_iter().enumerate() {
        reader.field(
            image,
            format!("NetWare.Extended.{name}"),
            u64::from(word(index)),
            at + 8 + index as u64 * 4,
            4,
        )?;
    }
    if let Some(shared) = Shared::from_fields(at, word) {
        inspection.ambiguous_shared |= inspection.shared.replace(shared).is_some();
    }
    for index in [1, 4, 6] {
        inspection.claim_payload(
            reader,
            image,
            u64::from(word(index)),
            u64::from(word(index + 1)),
            at + LENGTH,
        );
    }
    Ok((LENGTH, "Message and shared-loader metadata".into()))
}

fn custom(
    reader: &mut Reader<'_, impl ByteSource>,
    image: &mut Executable,
    at: u64,
    available: u64,
    inspection: &mut Inspection,
) -> Result<(u64, String), FormatError> {
    check_length(reader, at, 12, available)?;
    let body = u64::from(u32::from_le_bytes(reader.read(at + 8)?));
    let length = 12 + body;
    check_length(reader, at, length, available)?;
    reader.field(image, "NetWare.CustomHeader.Length", body, at + 8, 4)?;
    let mut payload = [0; 2];
    for (index, name) in ["DataOffset", "DataLength"].into_iter().enumerate() {
        let width = (index as u64 + 1) * 4;
        if body >= width {
            let offset = at + 8 + width;
            let value = u64::from(u32::from_le_bytes(reader.read(offset)?));
            payload[index] = value;
            reader.field(
                image,
                format!("NetWare.CustomHeader.{name}"),
                value,
                offset,
                4,
            )?;
        }
    }
    inspection.claim_payload(reader, image, payload[0], payload[1], at + length);
    let detail = if body >= 16 {
        let stamp = reader.read::<8>(at + 20)?;
        format!("Vendor data stamp {}", String::from_utf8_lossy(&stamp))
    } else {
        "Vendor metadata".to_owned()
    };
    Ok((length, detail))
}
