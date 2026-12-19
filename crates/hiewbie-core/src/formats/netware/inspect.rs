//! The tolerant reading of a NetWare header that strict parsing refused (UX
//! register HDR-05, #1037).

use super::super::{
    BinaryFormat, Endian, Executable, FormatError, HeaderInspection, Machine, Reader, image,
};
use super::{CODE, CUSTOM, DATA, HEADER_SIZE, MODULE_TYPE, NAME_OFFSET, START};
use crate::{ByteSource, FileOffset};

/// The fixed header after the signature: name, offset and length. The
/// module name holds up to 12 bytes and its terminator.
const FIXED_FIELDS: [(&str, u64, usize); 25] = [
    ("Version", 24, 4),
    ("ModuleNameLength", NAME_OFFSET as u64, 1),
    ("ModuleName", NAME_OFFSET as u64 + 1, 13),
    ("CodeOffset", CODE as u64, 4),
    ("CodeSize", CODE as u64 + 4, 4),
    ("DataOffset", DATA as u64, 4),
    ("DataSize", DATA as u64 + 4, 4),
    ("UninitializedDataSize", 58, 4),
    ("CustomOffset", CUSTOM as u64, 4),
    ("CustomSize", CUSTOM as u64 + 4, 4),
    ("DependencyOffset", 70, 4),
    ("DependencyCount", 74, 4),
    ("FixupOffset", 78, 4),
    ("FixupCount", 82, 4),
    ("ExternalReferenceOffset", 86, 4),
    ("ExternalReferenceCount", 90, 4),
    ("PublicOffset", 94, 4),
    ("PublicCount", 98, 4),
    ("DebugOffset", 102, 4),
    ("DebugCount", 106, 4),
    ("EntryCodeOffset", START as u64, 4),
    ("ExitCodeOffset", 114, 4),
    ("CheckUnloadCodeOffset", 118, 4),
    ("ModuleType", MODULE_TYPE as u64, 4),
    ("Flags", 126, 4),
];

/// The counted texts of the variable header, with their longest length.
const DESCRIPTION: (&str, usize) = ("Description", 127);
const SCREEN_NAME: (&str, usize) = ("ScreenName", 71);
const THREAD_NAME: (&str, usize) = ("ThreadName", 71);

/// The stack size, a reserved word and five bytes of an old thread name
/// separate the description from the screen name.
const STACK_FIELDS: u64 = 13;

/// The header version that strict parsing reads, and the one of a packed
/// module.
const VERSION: u64 = 4;
const PACKED: u64 = 0x84;

/// Read the NetWare header as the file stores it, after strict parsing
/// refused the image with `problem` (UX register HDR-05). Each stored value
/// is checked on its own; a byte past the end of the file stays unknown.
pub(in crate::formats) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
    problem: &str,
) -> Result<Executable, FormatError> {
    let mut inspection = HeaderInspection::new(problem);
    let bytes = reader.stored(0, HEADER_SIZE)?;
    inspection.add_in("NetWare.", 0, &bytes, &FIXED_FIELDS, Endian::Little);
    check_fixed(&mut inspection);
    let header_end = variable_header(reader, &mut inspection)?;
    if let Some(end) = header_end {
        product_version(reader, &mut inspection, end)?;
    }
    check_payloads(&mut inspection, header_end, reader.slice.len);
    inspection.entry_problem = entry(&mut inspection);
    let format = match inspection.valid("NetWare.ModuleType") {
        Some(1) => BinaryFormat::Lan,
        Some(2) => BinaryFormat::Dsk,
        _ => BinaryFormat::Nlm,
    };
    let mut result = image(reader, generation, format, Machine::X86, Endian::Little, 32);
    result.inspection = Some(Box::new(inspection));
    Ok(result)
}

/// The checks of strict parsing on the fixed header's own values.
fn check_fixed(inspection: &mut HeaderInspection) {
    match inspection.valid("NetWare.Version") {
        Some(VERSION) | None => {}
        Some(PACKED) => inspection.reject(
            "NetWare.Version",
            "marks a packed module, whose payload is opaque",
        ),
        Some(_) => inspection.reject("NetWare.Version", "is not version 4"),
    }
    if inspection
        .valid("NetWare.ModuleType")
        .is_some_and(|kind| kind > 2)
    {
        inspection.reject("NetWare.ModuleType", "is not a generic, LAN or disk module");
    }
    let Some(length) = inspection.valid("NetWare.ModuleNameLength") else {
        return;
    };
    if !(1..=12).contains(&length) {
        inspection.reject("NetWare.ModuleNameLength", "is not 1 to 12");
        return;
    }
    let Some(name) = inspection.field("NetWare.ModuleName") else {
        return;
    };
    let length = length as usize;
    let text = &name.bytes[..length];
    let terminator = name.bytes[length];
    if text.contains(&Some(0)) || terminator.is_some_and(|byte| byte != 0) {
        inspection.reject(
            "NetWare.ModuleName",
            "does not end with a zero after its length",
        );
    }
}

/// Read the counted texts and the stack size of the variable header. The
/// header ends after the thread name, when every count is stored.
fn variable_header<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    inspection: &mut HeaderInspection,
) -> Result<Option<u64>, FormatError> {
    let Some(stack) = text(reader, inspection, HEADER_SIZE as u64, DESCRIPTION)? else {
        return Ok(None);
    };
    let bytes = reader.stored(stack, 4)?;
    inspection.add_in(
        "NetWare.",
        stack,
        &bytes,
        &[("StackSize", 0, 4)],
        Endian::Little,
    );
    let Some(thread) = text(reader, inspection, stack + STACK_FIELDS, SCREEN_NAME)? else {
        return Ok(None);
    };
    text(reader, inspection, thread, THREAD_NAME)
}

/// Read the counted text at `start`: its length byte, then its bytes and
/// terminator. Gives where the next field starts, when the length is stored.
fn text<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    inspection: &mut HeaderInspection,
    start: u64,
    (name, limit): (&str, usize),
) -> Result<Option<u64>, FormatError> {
    let count = reader.stored(start, 1)?;
    let length = format!("NetWare.{name}Length");
    inspection.add_in("", start, &count, &[(&length, 0, 1)], Endian::Little);
    let Some(count) = count[0].map(usize::from) else {
        return Ok(None);
    };
    let bytes = reader.stored(start + 1, count + 1)?;
    let text = format!("NetWare.{name}");
    inspection.add_in(
        "",
        start + 1,
        &bytes,
        &[(&text, 0, count + 1)],
        Endian::Little,
    );
    if count > limit {
        // The fields after an invalid length have no known position.
        inspection.reject(&length, "exceeds its field limit");
        return Ok(None);
    }
    if bytes.iter().all(Option::is_some)
        && (bytes[count] != Some(0) || bytes[..count].contains(&Some(0)))
    {
        inspection.reject(&text, "does not end with a zero after its length");
    }
    Ok(Some(start + count as u64 + 2))
}

/// The product version record, when one starts right after the header.
fn product_version<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    inspection: &mut HeaderInspection,
    at: u64,
) -> Result<(), FormatError> {
    const STAMP: [u8; 8] = *b"VeRsIoN#";
    const FIELDS: [(&str, u64, usize); 6] = [
        ("Major", 8, 4),
        ("Minor", 12, 4),
        ("Revision", 16, 4),
        ("Year", 20, 4),
        ("Month", 24, 4),
        ("Day", 28, 4),
    ];
    let bytes = reader.stored(at, 32)?;
    if bytes[..8].iter().copied().ne(STAMP.map(Some)) {
        return Ok(());
    }
    inspection.add_in(
        "NetWare.ProductVersion.",
        at,
        &bytes,
        &FIELDS,
        Endian::Little,
    );
    Ok(())
}

/// The code, data and custom payloads lie after the header, inside the
/// file and apart from each other.
fn check_payloads(inspection: &mut HeaderInspection, header_end: Option<u64>, stored: u64) {
    // Without the whole variable header, the fixed header is the least that
    // a payload must follow.
    let header_end = header_end.unwrap_or(HEADER_SIZE as u64);
    let mut placed = Vec::new();
    for payload in ["Code", "Data", "Custom"] {
        let offset = format!("NetWare.{payload}Offset");
        let size = format!("NetWare.{payload}Size");
        let (Some(start), Some(len @ 1..)) = (inspection.valid(&offset), inspection.valid(&size))
        else {
            continue;
        };
        if start < header_end {
            inspection.reject(&offset, "starts inside the header");
        } else if start + len > stored {
            inspection.reject(&size, "ends past the end of the file");
        } else {
            placed.push((start, start + len, offset));
        }
    }
    placed.sort_unstable();
    for pair in placed.windows(2) {
        if pair[0].1 > pair[1].0 {
            inspection.reject(&pair[1].2, "overlaps another payload");
        }
    }
}

/// The start procedure, inside the stored code.
fn entry(inspection: &mut HeaderInspection) -> Option<&'static str> {
    // The start procedure of a packed module lies in its opaque payload, and
    // another version may place it elsewhere (UX register H21-07).
    match inspection
        .field("NetWare.Version")
        .and_then(|field| field.value())
    {
        Some(VERSION) => {}
        Some(PACKED) => return Some("The start procedure of a packed module is not stored"),
        Some(_) => return Some("Only a version 4 header has a checked start procedure"),
        None => return Some("The header version is not stored"),
    }
    let Some(relative) = inspection.valid("NetWare.EntryCodeOffset") else {
        return Some("The start offset is not stored or not valid");
    };
    let (Some(code), Some(size)) = (
        inspection.valid("NetWare.CodeOffset"),
        inspection.valid("NetWare.CodeSize"),
    ) else {
        return Some("The code offset or size is not stored or not valid");
    };
    if size == 0 {
        return Some("The module has no code");
    }
    if relative >= size {
        return Some("The start procedure is past the end of the code");
    }
    // A valid payload ends inside the file, so the sum does not overflow.
    inspection.entry = Some(FileOffset::new(code + relative));
    None
}
