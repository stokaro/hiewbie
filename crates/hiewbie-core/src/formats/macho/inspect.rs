//! The tolerant reading of a thin Mach-O header that strict parsing refused
//! (UX register HDR-05, #1037).

use super::super::{
    BinaryFormat, Endian, Executable, FormatError, HeaderInspection, MAX_FORMAT_ENTRIES, Machine,
    Reader, image,
};
use super::machine;
use crate::{ByteSource, FileOffset};

const LC_SEGMENT: u64 = 1;
const LC_UNIXTHREAD: u64 = 5;
const LC_SEGMENT_64: u64 = 0x19;
const LC_MAIN: u64 = 0x8000_0028;
/// Section types that have no file data: zero fill, 4 GiB zero fill and
/// thread-local zero fill.
const ZERO_FILL: [u64; 3] = [1, 0xc, 0x12];

/// The `mach_header` fields, with `reserved` in the 64-bit header.
const HEADER_FIELDS: [(&str, u64, usize); 8] = [
    ("MachO.Magic", 0, 4),
    ("MachO.CpuType", 4, 4),
    ("MachO.CpuSubtype", 8, 4),
    ("MachO.FileType", 12, 4),
    ("MachO.CommandCount", 16, 4),
    ("MachO.CommandBytes", 20, 4),
    ("MachO.Flags", 24, 4),
    ("MachO.Reserved", 28, 4),
];

/// A load command's type and size.
const COMMAND_FIELDS: [(&str, u64, usize); 2] = [("Type", 0, 4), ("Size", 4, 4)];

/// The `LC_MAIN` fields after the command header.
const MAIN_FIELDS: [(&str, u64, usize); 2] = [("EntryOffset", 8, 8), ("StackSize", 16, 8)];

/// The fields of a segment command, its size and the size of one section
/// header after it.
fn segment_layout(wide: bool) -> ([(&'static str, u64, usize); 9], u64, u64) {
    if wide {
        (
            [
                ("Name", 8, 16),
                ("Address", 24, 8),
                ("MemorySize", 32, 8),
                ("Offset", 40, 8),
                ("FileSize", 48, 8),
                ("MaxProtection", 56, 4),
                ("Protection", 60, 4),
                ("SectionCount", 64, 4),
                ("Flags", 68, 4),
            ],
            72,
            80,
        )
    } else {
        (
            [
                ("Name", 8, 16),
                ("Address", 24, 4),
                ("MemorySize", 28, 4),
                ("Offset", 32, 4),
                ("FileSize", 36, 4),
                ("MaxProtection", 40, 4),
                ("Protection", 44, 4),
                ("SectionCount", 48, 4),
                ("Flags", 52, 4),
            ],
            56,
            68,
        )
    }
}

/// The fields of a section header that SecTbl and its flags show.
fn section_layout(wide: bool) -> [(&'static str, u64, usize); 6] {
    let word = if wide { 8 } else { 4 };
    let at = |narrow: u64, wide_at: u64| if wide { wide_at } else { narrow };
    [
        ("Name", 0, 16),
        ("Address", 32, word),
        ("Size", at(36, 40), word),
        ("Offset", at(40, 48), 4),
        ("Alignment", at(44, 52), 4),
        ("Flags", at(56, 64), 4),
    ]
}

/// Read the Mach-O header, its load commands, segments and sections as the
/// file stores them, after strict parsing refused the image with `problem`
/// (UX register HDR-05). Each stored value is checked on its own; a byte
/// past the end of the file stays unknown.
pub(in crate::formats) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
    magic: [u8; 4],
    problem: &str,
) -> Result<Executable, FormatError> {
    let stored = reader.slice.len;
    let endian = if magic[0] == 0xfe {
        Endian::Big
    } else {
        Endian::Little
    };
    let wide = matches!(magic, [0xcf, 0xfa, 0xed, 0xfe] | [0xfe, 0xed, 0xfa, 0xcf]);
    let header_size: u64 = if wide { 32 } else { 28 };
    let mut inspection = HeaderInspection::new(problem);
    let bytes = reader.stored(0, header_size as usize)?;
    let fields = if wide {
        &HEADER_FIELDS[..]
    } else {
        &HEADER_FIELDS[..7]
    };
    inspection.add_in("", 0, &bytes, fields, endian);
    let cpu = inspection.valid("MachO.CpuType");
    if let Some(cpu) = cpu
        && matches!(
            (machine(cpu as u32), wide),
            (Machine::X86_64 | Machine::Aarch64, false) | (Machine::X86 | Machine::Arm, true)
        )
    {
        inspection.reject("MachO.CpuType", "disagrees with the header width");
    }
    if inspection
        .valid("MachO.CommandCount")
        .is_some_and(|count| count > MAX_FORMAT_ENTRIES as u64)
    {
        inspection.reject("MachO.CommandCount", "exceeds the load command limit");
    }
    if inspection
        .valid("MachO.CommandBytes")
        .is_some_and(|size| size > stored.saturating_sub(header_size))
    {
        inspection.reject(
            "MachO.CommandBytes",
            "the load commands end past the end of the file",
        );
    }
    let commands = Commands {
        // The stored values, valid or not: the walk stops at the end of the
        // file in any case.
        count: stored_value(&inspection, "MachO.CommandCount"),
        end: stored_value(&inspection, "MachO.CommandBytes").map(|size| header_size + size),
        start: header_size,
        alignment: if wide { 8 } else { 4 },
        endian,
    };
    let walk = commands.walk(reader, &mut inspection)?;
    inspection.entry_problem = entry(&mut inspection, &walk, stored);
    let (format, bitness) = if wide {
        (BinaryFormat::MachO64, 64)
    } else {
        (BinaryFormat::MachO32, 32)
    };
    let machine = cpu.map_or(Machine::Other(0), |cpu| machine(cpu as u32));
    let mut result = image(reader, generation, format, machine, endian, bitness);
    result.inspection = Some(Box::new(inspection));
    Ok(result)
}

/// A field's value when every byte is stored, whether or not it passes its
/// check.
fn stored_value(inspection: &HeaderInspection, name: &str) -> Option<u64> {
    inspection.field(name).and_then(|field| field.value())
}

/// Where the load commands are, from the header.
struct Commands {
    count: Option<u64>,
    end: Option<u64>,
    start: u64,
    alignment: u64,
    endian: Endian,
}

/// What the walk over the load commands found.
#[derive(Default)]
struct Walk {
    /// Whether an `LC_MAIN` command was found; its fields are read only
    /// when its size is right.
    main: bool,
    /// Whether an `LC_UNIXTHREAD` command was found.
    thread: bool,
    /// Whether every declared command was read.
    complete: bool,
    segments: u64,
}

impl Commands {
    /// Read the load commands that the file stores, in order, until one
    /// cannot be read or its size gives no next command.
    fn walk<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        inspection: &mut HeaderInspection,
    ) -> Result<Walk, FormatError> {
        let mut walk = Walk::default();
        let (Some(count), Some(end)) = (self.count, self.end) else {
            return Ok(walk);
        };
        let mut sections = 0;
        let mut at = self.start;
        let limit = count.min(MAX_FORMAT_ENTRIES as u64);
        for index in 0..limit {
            if end.saturating_sub(at) < 8 {
                inspection.reject(
                    "MachO.CommandCount",
                    "declares more commands than the load command bytes hold",
                );
                return Ok(walk);
            }
            let prefix = format!("Command[{index}].");
            let bytes = reader.stored(at, 8)?;
            inspection.add_in(&prefix, at, &bytes, &COMMAND_FIELDS, self.endian);
            let size_name = format!("{prefix}Size");
            let (Some(kind), Some(size)) = (
                inspection.valid(&format!("{prefix}Type")),
                inspection.valid(&size_name),
            ) else {
                return Ok(walk);
            };
            if size < 8 || size % self.alignment != 0 || size > end - at {
                inspection.reject(
                    &size_name,
                    "is smaller than 8, misaligned or past the load commands",
                );
                return Ok(walk);
            }
            match kind {
                LC_SEGMENT | LC_SEGMENT_64 if size < segment_layout(kind == LC_SEGMENT_64).1 => {
                    inspection.reject(&size_name, "is smaller than a segment command");
                }
                LC_SEGMENT | LC_SEGMENT_64 if walk.segments < MAX_FORMAT_ENTRIES as u64 => {
                    let wide = kind == LC_SEGMENT_64;
                    self.segment(reader, inspection, at, size, wide, &mut walk, &mut sections)?;
                }
                LC_MAIN if !walk.main => {
                    walk.main = true;
                    if size == 24 {
                        let bytes = reader.stored(at, 24)?;
                        inspection.add_in("Main.", at, &bytes, &MAIN_FIELDS, self.endian);
                    } else {
                        inspection.reject(&size_name, "is not the 24 bytes of LC_MAIN");
                    }
                }
                LC_UNIXTHREAD => walk.thread = true,
                _ => {}
            }
            at += size;
        }
        walk.complete = limit == count;
        Ok(walk)
    }

    /// Read a segment command of `size` bytes at `at` and the section
    /// headers that fit in it.
    #[expect(
        clippy::too_many_arguments,
        reason = "The segment needs its place, its width and both running counts"
    )]
    fn segment<S: ByteSource>(
        &self,
        reader: &mut Reader<'_, S>,
        inspection: &mut HeaderInspection,
        at: u64,
        size: u64,
        wide: bool,
        walk: &mut Walk,
        sections: &mut u64,
    ) -> Result<(), FormatError> {
        let stored = reader.slice.len;
        let (layout, minimum, section_size) = segment_layout(wide);
        let prefix = format!("Segment[{}].", walk.segments);
        walk.segments += 1;
        let bytes = reader.stored(at, minimum as usize)?;
        inspection.add_in(&prefix, at, &bytes, &layout, self.endian);
        let name = |field: &str| format!("{prefix}{field}");
        if let (Some(offset), Some(length)) = (
            inspection.valid(&name("Offset")),
            inspection.valid(&name("FileSize")),
        ) && offset.checked_add(length).is_none_or(|end| end > stored)
        {
            inspection.reject(
                &name("FileSize"),
                "the segment ends past the end of the file",
            );
        }
        let room = (size - minimum) / section_size;
        let Some(count) = stored_value(inspection, &name("SectionCount")) else {
            return Ok(());
        };
        if count > room {
            inspection.reject(
                &name("SectionCount"),
                "the sections do not fit in the command",
            );
        }
        let layout = section_layout(wide);
        for index in 0..count.min(room) {
            if *sections >= MAX_FORMAT_ENTRIES as u64 {
                break;
            }
            let start = at + minimum + index * section_size;
            let prefix = format!("Section[{sections}].");
            *sections += 1;
            let bytes = reader.stored(start, section_size as usize)?;
            inspection.add_in(&prefix, start, &bytes, &layout, self.endian);
            let name = |field: &str| format!("{prefix}{field}");
            let kind = inspection.valid(&name("Flags")).map(|flags| flags & 0xff);
            if let (Some(kind), Some(offset), Some(length)) = (
                kind,
                inspection.valid(&name("Offset")),
                inspection.valid(&name("Size")),
            ) && !ZERO_FILL.contains(&kind)
                && length != 0
                && offset.checked_add(length).is_none_or(|end| end > stored)
            {
                inspection.reject(&name("Size"), "the section ends past the end of the file");
            }
        }
        Ok(())
    }
}

/// The entry offset of an `LC_MAIN` command, which counts from the start of
/// the only `__TEXT` segment; that segment must start the file.
fn entry(inspection: &mut HeaderInspection, walk: &Walk, stored: u64) -> Option<&'static str> {
    if !walk.main {
        return Some(if walk.thread {
            "An LC_UNIXTHREAD entry needs the checked image"
        } else if walk.complete {
            "The image declares no LC_MAIN entry"
        } else {
            "The load commands that locate the entry are not stored or not valid"
        });
    }
    let Some(offset) = inspection.valid("Main.EntryOffset") else {
        return Some("The LC_MAIN entry is not stored or not valid");
    };
    let mut text = (0..walk.segments).filter(|index| {
        inspection
            .field(&format!("Segment[{index}].Name"))
            .is_some_and(|field| {
                let name: Vec<_> = field
                    .bytes
                    .iter()
                    .take_while(|byte| **byte != Some(0))
                    .copied()
                    .collect();
                name == b"__TEXT".map(Some)
            })
    });
    let segment = match (text.next(), text.next()) {
        (Some(segment), None) => segment,
        _ => return Some("The __TEXT segment that maps the entry is not stored or not valid"),
    };
    // A __TEXT that ends past the end of the file still places an entry in
    // the bytes that the file stores.
    let field = |name: &str| stored_value(inspection, &format!("Segment[{segment}].{name}"));
    match (field("Offset"), field("FileSize")) {
        (Some(0), Some(length)) if offset < length && offset < stored => {
            inspection.entry = Some(FileOffset::new(offset));
            None
        }
        (Some(0), Some(_)) => Some("The entry point is in no stored __TEXT bytes"),
        _ => Some("The __TEXT segment that maps the entry is not stored or not valid"),
    }
}
