use super::{
    Endian, Executable, FatSlice, FileRange, FormatError, HeaderField, MAX_FAT_SLICES,
    MAX_FORMAT_ENTRIES, MAX_FORMAT_NOTES, MAX_FORMAT_RECORDS, Machine, Reader, u32_at, u64_at,
};
use crate::ByteSource;

impl Executable {
    /// Segment commands kept as structure records, in command order.
    pub fn macho_segments(&self) -> &[super::MachOSegment] {
        &self.macho_segments
    }

    /// Section headers kept as structure records, in table order.
    pub fn macho_sections(&self) -> &[super::MachOSection] {
        &self.macho_sections
    }
}

// Eight fixed header fields and at most ten fields per command or section
// record. The unique LC_DYSYMTAB contributes ten more. A thread command
// retains at most one known PC state within its ten fields. Each additional
// retained state contributes a note and two fields. Relocations can stage
// two words per entry before publishing records. Inline previews are last
// and have their own field and read budgets.
pub(super) const MAX_FIELDS: usize = 8
    + 10 * MAX_FORMAT_RECORDS
    + 10
    + 2 * MAX_FORMAT_NOTES
    + 2 * MAX_FORMAT_ENTRIES
    + inline_metadata::MAX_FIELDS;

mod signature;

pub(super) fn is_thin(magic: [u8; 4]) -> bool {
    matches!(
        magic,
        [0xce, 0xfa, 0xed, 0xfe]
            | [0xcf, 0xfa, 0xed, 0xfe]
            | [0xfe, 0xed, 0xfa, 0xce]
            | [0xfe, 0xed, 0xfa, 0xcf]
    )
}

pub(super) fn is_fat(magic: [u8; 4]) -> bool {
    matches!(
        magic,
        [0xca, 0xfe, 0xba, 0xbe]
            | [0xbe, 0xba, 0xfe, 0xca]
            | [0xca, 0xfe, 0xba, 0xbf]
            | [0xbf, 0xba, 0xfe, 0xca]
    )
}

/// The major versions of a Java class file: 45 (JDK 1.0) to 70 (Java 26)
/// so far, with room for later releases.
const JAVA_MAJOR: std::ops::RangeInclusive<u16> = 45..=255;

/// The constant pool tags of a Java class file.
const JAVA_TAGS: [u8; 17] = [1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 15, 16, 17, 18, 19, 20];

/// Whether a file that starts with `CAFEBABE` is a Java class file rather
/// than a universal Mach-O; both use the magic. A class file stores its
/// major version where a universal file's member count ends, and its
/// constant pool count and first tag where the first member's CPU type is.
/// A CPU type stores zero at the tag's place and no tag is zero, so a stored
/// member row never reads as a class file, whatever the member count (UX
/// register MACHO-03). HIEW 8.63 instead takes a member count of nine or
/// more whose first member ends past the end of the file for a class file.
pub(super) fn is_java_class<S: ByteSource>(
    reader: &mut Reader<'_, S>,
) -> Result<bool, FormatError> {
    let bytes = reader.stored(0, 11)?;
    if bytes[..4] != [Some(0xca), Some(0xfe), Some(0xba), Some(0xbe)] {
        return Ok(false);
    }
    let word = |at: usize| Some(u16::from_be_bytes([bytes[at]?, bytes[at + 1]?]));
    let Some(major) = word(6) else {
        return Ok(false);
    };
    Ok(JAVA_MAJOR.contains(&major)
        && word(8) != Some(0)
        && bytes[10].is_none_or(|tag| JAVA_TAGS.contains(&tag)))
}

fn machine(cpu: u32) -> Machine {
    match cpu {
        7 => Machine::X86,
        0x0100_0007 => Machine::X86_64,
        12 => Machine::Arm,
        0x0100_000c => Machine::Aarch64,
        value => Machine::Other(value),
    }
}

mod commands;
mod data_in_code;
pub(crate) mod dyld;
mod dysymtab;
pub(crate) mod field_values;
mod file_payload;
mod inline_metadata;
mod inspect;
pub(crate) mod relocations;
mod threads;

pub(super) use commands::parse;
pub(super) use inspect::{inspect, inspect_fat};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct FatContainer {
    pub(super) file: FileRange,
    pub(super) directory: FileRange,
}

pub(super) fn parse_fat<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    requested: Option<usize>,
    generation: u64,
) -> Result<Executable, FormatError> {
    let header = reader.read::<8>(0)?;
    let endian = if header[0] == 0xca {
        Endian::Big
    } else {
        Endian::Little
    };
    let fat64 = header[..4] == [0xca, 0xfe, 0xba, 0xbf] || header[..4] == [0xbf, 0xba, 0xfe, 0xca];
    let count = u32_at(&header, 4, endian) as usize;
    if count == 0 {
        return Err(reader.invalid("universal Mach-O contains no slices", 4));
    }
    if count > MAX_FAT_SLICES {
        return Err(FormatError::Limit {
            resource: "Mach-O slices",
            limit: MAX_FAT_SLICES,
        });
    }
    let entry_size = if fat64 { 32 } else { 20 };
    reader.table(8, count, entry_size)?;
    let table_end = 8 + count as u64 * entry_size;
    let container = FatContainer {
        file: reader.slice,
        directory: reader.range(0, table_end)?,
    };
    let mut slices: Vec<FatSlice> = Vec::with_capacity(count);
    let mut fields = vec![HeaderField {
        name: "Fat.SliceCount".into(),
        value: count as u64,
        range: reader.range(4, 4)?,
    }];
    for index in 0..count {
        let at = 8 + index as u64 * entry_size;
        let mut bytes = [0; 32];
        if fat64 {
            bytes = reader.read::<32>(at)?;
        } else {
            bytes[..20].copy_from_slice(&reader.read::<20>(at)?);
        }
        let cpu = u32_at(&bytes, 0, endian);
        let cpu_subtype = u32_at(&bytes, 4, endian);
        let (offset, size, alignment) = if fat64 {
            (
                u64_at(&bytes, 8, endian),
                u64_at(&bytes, 16, endian),
                u32_at(&bytes, 24, endian),
            )
        } else {
            (
                u64::from(u32_at(&bytes, 8, endian)),
                u64::from(u32_at(&bytes, 12, endian)),
                u32_at(&bytes, 16, endian),
            )
        };
        let alignment_bytes = 1_u64
            .checked_shl(alignment)
            .ok_or_else(|| reader.invalid("fat Mach-O alignment exponent is too large", at))?;
        if offset < table_end || offset % alignment_bytes != 0 || size == 0 {
            return Err(reader.invalid(
                "fat Mach-O slice overlaps its table, is empty, or is misaligned",
                at,
            ));
        }
        let file = reader.range(offset, size)?;
        let end = file
            .end()
            .map_err(|_| reader.invalid("fat Mach-O slice range overflow", at))?;
        if slices
            .iter()
            .any(|slice| slice.file.contains(file.offset) || file.contains(slice.file.offset))
        {
            return Err(reader.invalid("fat Mach-O slices overlap", at));
        }
        debug_assert!(end.get() <= reader.document.len());
        slices.push(FatSlice {
            index,
            machine: machine(cpu),
            cpu_type: cpu,
            cpu_subtype,
            file,
            alignment: alignment_bytes,
        });
        for (label, value, relative, width) in [
            ("CpuType", u64::from(cpu), 0, 4),
            ("CpuSubtype", u64::from(cpu_subtype), 4, 4),
            ("Offset", offset, 8, if fat64 { 8 } else { 4 }),
            (
                "Size",
                size,
                if fat64 { 16 } else { 12 },
                if fat64 { 8 } else { 4 },
            ),
            (
                "Alignment",
                u64::from(alignment),
                if fat64 { 24 } else { 16 },
                4,
            ),
        ] {
            fields.push(HeaderField {
                name: format!("Fat[{index}].{label}"),
                value,
                range: reader.range(at + relative, width)?,
            });
        }
        if fat64 {
            fields.push(HeaderField {
                name: format!("Fat[{index}].Reserved"),
                value: u64::from(u32_at(&bytes, 28, endian)),
                range: reader.range(at + 28, 4)?,
            });
        }
    }
    fields.push(HeaderField {
        name: "Fat.Magic".into(),
        value: u64::from(u32_at(&header, 0, endian)),
        range: reader.range(0, 4)?,
    });
    let index = requested.unwrap_or(0);
    let slice = slices.get(index).ok_or(FormatError::InvalidSlice {
        requested: index,
        count,
    })?;
    let (index, mut result) = match parse_fat_member(reader, slice, generation) {
        Ok(image) => (index, image),
        Err(error @ (FormatError::Invalid { .. } | FormatError::Unsupported(_)))
            if requested.is_none() =>
        {
            recover_fat_member(reader, &slices[1..], generation, error)?
        }
        Err(error) => return Err(error),
    };
    result.selected_slice = Some(index);
    result.slices = slices;
    result.fat_container = Some(container);
    result.add_decode_header("Mach-O universal header", Ok(container.directory));
    // The thin reader bounded its own fields. The already checked universal
    // directory adds at most six fields per slice plus its magic and count.
    result.fields.extend(fields);
    Ok(result)
}

fn recover_fat_member<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    remaining: &[FatSlice],
    generation: u64,
    first_error: FormatError,
) -> Result<(usize, Executable), FormatError> {
    let mut skipped = vec![format!("universal Mach-O member 0 skipped: {first_error}")];
    for slice in remaining {
        match parse_fat_member(reader, slice, generation) {
            Ok(mut image) => {
                let available_notes = MAX_FORMAT_NOTES.saturating_sub(image.notes.len());
                image
                    .notes
                    .extend(skipped.into_iter().take(available_notes));
                return Ok((slice.index, image));
            }
            Err(error @ (FormatError::Invalid { .. } | FormatError::Unsupported(_))) => {
                skipped.push(format!(
                    "universal Mach-O member {} skipped: {error}",
                    slice.index
                ));
            }
            Err(error) => return Err(error),
        }
    }
    Err(first_error)
}

fn parse_fat_member<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    slice: &FatSlice,
    generation: u64,
) -> Result<Executable, FormatError> {
    reader.slice = slice.file;
    let magic = reader.magic()?;
    if !is_thin(magic) {
        return Err(FormatError::Unsupported(
            "non-Mach-O or nested-fat universal members",
        ));
    }
    let result = parse(reader, magic, generation)?;
    let member = reader.read::<12>(0)?;
    if u32_at(&member, 4, result.endian) != slice.cpu_type
        || u32_at(&member, 8, result.endian) != slice.cpu_subtype
    {
        return Err(reader.invalid(
            "fat Mach-O CPU metadata differs from the selected member",
            4,
        ));
    }
    Ok(result)
}
