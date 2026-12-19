//! NetWare/x86 version 4 headers, with code-relative entry mapping.

use std::ops::Range;

use super::{
    BinaryFormat, Endian, Executable, FileRange, FormatError, Machine, Reader, Region,
    StructureKind, StructureRecord, StructureStatus, VirtualAddress, image, u32_at,
};
use crate::{ByteSource, FileOffset};

mod auxiliary;
mod inspect;
mod shared;
mod tables;

pub(super) use inspect::inspect;

const SIGNATURE: [u8; 24] = *b"NetWare Loadable Module\x1a";
const HEADER_SIZE: usize = 130;
const NAME_OFFSET: usize = 28;
const CODE: usize = 42;
const DATA: usize = 50;
const BSS: usize = 58;
const CUSTOM: usize = 62;
const START: usize = 110;
const EXIT: usize = 114;
const CHECK_UNLOAD: usize = 118;
const MODULE_TYPE: usize = 122;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NetWareHeader {
    pub module_name: String,
    pub description: String,
    pub screen_name: String,
    pub thread_name: String,
    pub product_version: Option<NetWareVersion>,
    pub libraries: Vec<String>,
    pub(crate) symbols: Vec<crate::symbols::Symbol>,
    pub code: Option<FileRange>,
    pub data: Option<FileRange>,
    pub custom: Option<FileRange>,
    pub exit: Option<FileOffset>,
    pub unload: Option<FileOffset>,
    pub bss_size: u32,
    fixup_tables_complete: bool,
    fixup_writes: Vec<Range<u64>>,
    shared_sections: tables::Sections,
    shared_fixups_incomplete: bool,
}

impl NetWareHeader {
    pub(crate) fn file_reference_range(&self, cursor: FileOffset) -> Option<FileRange> {
        [
            self.data,
            self.shared_sections.code,
            self.shared_sections.data,
        ]
        .into_iter()
        .flatten()
        .find(|range| range.contains(cursor))
    }

    pub(crate) fn file_references_incomplete(&self, target: FileOffset, host: bool) -> bool {
        if self.data.is_some_and(|range| range.contains(target)) {
            host
        } else {
            self.shared_fixups_incomplete
        }
    }
}

impl Executable {
    /// Resolve a stored near branch only when the loader leaves its bytes intact.
    pub(crate) fn netware_direct_target(
        &self,
        instruction: FileRange,
        target: VirtualAddress,
    ) -> Option<VirtualAddress> {
        let module = self.netware.as_ref()?;
        if !module.fixup_tables_complete {
            return None;
        }
        if overlaps(&module.fixup_writes, instruction) {
            return None;
        }
        let offset = self.va_to_file(target).ok()?;
        (self.file_to_va(offset) == Ok(target)).then_some(target)
    }
}

/// The six numeric words stored in a NetWare product version record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NetWareVersion {
    pub major: u32,
    pub minor: u32,
    pub revision: u32,
    pub year: u32,
    pub month: u32,
    pub day: u32,
}

pub(super) fn has_signature<S: ByteSource>(
    reader: &mut Reader<'_, S>,
) -> Result<bool, FormatError> {
    Ok(reader.slice.len >= SIGNATURE.len() as u64 && reader.read::<24>(0)? == SIGNATURE)
}

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
) -> Result<Executable, FormatError> {
    let bytes = reader.read::<HEADER_SIZE>(0)?;
    let word = |offset| u32_at(&bytes, offset, Endian::Little);
    if word(24) == 0x84 {
        return Err(FormatError::Unsupported(
            "packed NetWare version 4 payload is opaque",
        ));
    }
    if word(24) != 4 {
        return Err(FormatError::Unsupported(
            "NetWare fixed header version other than 4",
        ));
    }
    let format = match word(MODULE_TYPE) {
        0 => BinaryFormat::Nlm,
        1 => BinaryFormat::Lan,
        2 => BinaryFormat::Dsk,
        _ => {
            return Err(FormatError::Unsupported(
                "NetWare module type outside generic, LAN and disk",
            ));
        }
    };
    let name = module_name(&bytes).ok_or_else(|| {
        reader.invalid(
            "invalid NetWare module name length or terminator",
            NAME_OFFSET as u64,
        )
    })?;
    let module_name = String::from_utf8_lossy(name).into_owned();
    let (stack, description) = read_text(reader, HEADER_SIZE as u64, 127)?;
    let (thread, screen_name) = read_text(reader, stack + 13, 71)?;
    let (header_end, thread_name) = read_text(reader, thread, 71)?;
    let code = payload_range(reader, header_end, CODE, word(CODE), word(CODE + 4))?;
    let data = payload_range(reader, header_end, DATA, word(DATA), word(DATA + 4))?;
    let custom = payload_range(reader, header_end, CUSTOM, word(CUSTOM), word(CUSTOM + 4))?;
    let mut ranges = [code, data, custom]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    ranges.sort_unstable_by_key(|range| range.offset);
    for pair in ranges.windows(2) {
        if pair[0].offset.get() + pair[0].len > pair[1].offset.get() {
            return Err(reader.invalid("overlapping NetWare payload ranges", pair[1].offset.get()));
        }
    }
    let code_target = |relative: u32| {
        code.filter(|range| u64::from(relative) < range.len)
            .and_then(|range| range.offset.get().checked_add(u64::from(relative)))
            .map(FileOffset::new)
    };
    let start = word(START);
    let entry = code_target(start);
    let exit = code_target(word(EXIT));
    let bss_size = word(BSS);
    let mut result = image(reader, generation, format, Machine::X86, Endian::Little, 32);
    result.netware = Some(NetWareHeader {
        module_name,
        description,
        screen_name,
        thread_name,
        product_version: None,
        libraries: Vec::new(),
        symbols: Vec::new(),
        code,
        data,
        custom,
        exit,
        unload: (word(CHECK_UNLOAD) != 0)
            .then(|| code_target(word(CHECK_UNLOAD)))
            .flatten(),
        bss_size,
        fixup_tables_complete: false,
        fixup_writes: Vec::new(),
        shared_sections: tables::Sections::default(),
        shared_fixups_incomplete: false,
    });
    result.entry = entry.map(|_| VirtualAddress::new(u64::from(start)));
    if let Some(code) = code {
        reader.region(
            &mut result,
            Region {
                name: "NetWare code".into(),
                file: code,
                address: VirtualAddress::new(0),
                memory_size: code.len,
                readable: true,
                writable: false,
                executable: true,
                header: reader.range(CODE as u64, 8)?,
            },
        )?;
    }
    for (at, name) in [
        (24, "Version"),
        (28, "ModuleNameLength"),
        (CODE, "CodeOffset"),
        (46, "CodeSize"),
        (DATA, "DataOffset"),
        (54, "DataSize"),
        (BSS, "UninitializedDataSize"),
        (CUSTOM, "CustomOffset"),
        (66, "CustomSize"),
        (70, "DependencyOffset"),
        (74, "DependencyCount"),
        (78, "FixupOffset"),
        (82, "FixupCount"),
        (86, "ExternalReferenceOffset"),
        (90, "ExternalReferenceCount"),
        (94, "PublicOffset"),
        (98, "PublicCount"),
        (102, "DebugOffset"),
        (106, "DebugCount"),
        (START, "EntryCodeOffset"),
        (EXIT, "ExitCodeOffset"),
        (CHECK_UNLOAD, "CheckUnloadCodeOffset"),
        (MODULE_TYPE, "ModuleType"),
        (126, "Flags"),
    ] {
        let (value, width) = if at == NAME_OFFSET {
            (u64::from(bytes[at]), 1)
        } else {
            (u64::from(word(at)), 4)
        };
        reader.field(
            &mut result,
            format!("NetWare.{name}"),
            value,
            at as u64,
            width,
        )?;
    }
    let stack_size = u32::from_le_bytes(reader.read::<4>(stack)?);
    reader.field(
        &mut result,
        "NetWare.StackSize",
        u64::from(stack_size),
        stack,
        4,
    )?;
    for (at, name, target) in [
        (CODE, "Code bytes", code),
        (DATA, "Initialized data", data),
        (CUSTOM, "Custom data", custom),
    ] {
        reader.record(
            &mut result,
            StructureRecord {
                name: name.into(),
                kind: StructureKind::Section,
                record: reader.range(at as u64, 8)?,
                target,
                status: StructureStatus::Interpreted,
                detail: if target.is_some() {
                    "File-backed payload"
                } else {
                    "Empty payload"
                }
                .into(),
            },
        )?;
    }
    if bss_size != 0 {
        result
            .file_inventory
            .netware_bss(u64::from(word(DATA + 4)), u64::from(bss_size));
        reader.record(
            &mut result,
            StructureRecord {
                name: "Uninitialized data".into(),
                kind: StructureKind::Section,
                record: reader.range(BSS as u64, 4)?,
                target: None,
                status: StructureStatus::Interpreted,
                detail: format!("{bss_size:X} bytes allocated by the loader"),
            },
        )?;
    }
    for (at, name) in [
        (START, "Entry"),
        (EXIT, "Exit"),
        (CHECK_UNLOAD, "Check unload"),
    ] {
        let relative = word(at);
        if at == CHECK_UNLOAD && relative == 0 {
            continue;
        }
        let target = code_target(relative).map(|offset| FileRange { offset, len: 1 });
        reader.record(
            &mut result,
            StructureRecord {
                name: name.into(),
                kind: StructureKind::EntryPoint,
                record: reader.range(at as u64, 4)?,
                target,
                status: StructureStatus::Interpreted,
                detail: format!(
                    "Code-relative {relative:X}{}",
                    if target.is_none() {
                        " outside backed code"
                    } else {
                        ""
                    }
                ),
            },
        )?;
    }
    reader.note(
        &mut result,
        "Code addresses are relative to the code payload. Data and custom bytes use file offsets.",
    )?;
    let directories = [70, 78, 86, 94, 102].map(|at| (word(at), word(at + 4)));
    let auxiliary_end = directories
        .iter()
        .filter(|&&(_, count)| count != 0)
        .map(|&(offset, _)| u64::from(offset))
        .chain(ranges.iter().map(|range| range.offset.get()))
        .filter(|&offset| offset >= header_end)
        .fold(reader.slice.len, u64::min);
    let auxiliary = auxiliary::inspect(reader, &mut result, header_end, auxiliary_end)?;
    result
        .file_inventory
        .claim_independent(reader.range(0, auxiliary.end));
    for payload in [data, custom]
        .into_iter()
        .flatten()
        .chain(auxiliary.payloads.iter().copied())
    {
        result.file_inventory.claim_independent(Ok(payload));
    }
    let table_spans = tables::inspect(
        reader,
        &mut result,
        tables::Scope {
            header_end,
            payloads: &ranges,
            directories,
            sections: tables::Sections { code, data },
            shared: false,
        },
    )?;
    let (complete, unbacked) =
        tables::fixup_status(&table_spans, directories[1].1, directories[2].1);
    let (writes, incomplete) = finish_fixups(
        &mut result,
        0,
        tables::Sections { code, data },
        complete,
        unbacked,
    );
    if let Some(module) = &mut result.netware {
        module.fixup_tables_complete = complete;
        module.fixup_writes = writes;
    }
    result.pointer_relocations_incomplete = incomplete;
    if auxiliary.ambiguous_shared {
        result.file_inventory.incomplete = true;
        reader.note(
            &mut result,
            "NetWare duplicate shared-loader descriptors remain raw.",
        )?;
    } else if let Some(shared) = auxiliary.shared {
        ranges.extend(auxiliary.payloads);
        for ((start, count), table) in directories.into_iter().zip(table_spans) {
            if count != 0
                && let Some(boundary) = table
                    .consumed
                    .or_else(|| reader.range(u64::from(start), 1).ok())
            {
                ranges.push(boundary);
            }
        }
        match shared.inspect(reader, &mut result, auxiliary.end, &ranges) {
            Ok(()) => {}
            Err(error @ FormatError::Document(_)) => return Err(error),
            Err(error) => {
                result.file_inventory.incomplete = true;
                reader.note(&mut result, format!("NetWare shared loader: {error}"))?;
            }
        }
    }
    reader.note(
        &mut result,
        "Packed NetWare payloads remain outside the checked loader layouts.",
    )?;
    Ok(result)
}

fn finish_fixups(
    image: &mut Executable,
    first_relocation: usize,
    sections: tables::Sections,
    tables_complete: bool,
    unbacked_write: bool,
) -> (Vec<Range<u64>>, bool) {
    let mut known_writes = Vec::new();
    let mut conflicts = Vec::new();
    if tables_complete {
        // Both the local and the import tables can write the same bytes.
        let mut writes: Vec<_> = image.pointer_relocations[first_relocation..]
            .iter()
            .filter_map(|entry| {
                let end = entry.source.end().ok()?;
                Some(entry.source.offset.get()..end.get())
            })
            .collect();
        writes.sort_unstable_by_key(|range| (range.start, range.end));
        let mut writes = writes.into_iter().peekable();
        while let Some(mut group) = writes.next() {
            let mut conflict = false;
            while let Some(next) = writes.next_if(|next| next.start < group.end) {
                group.end = group.end.max(next.end);
                conflict = true;
            }
            if conflict {
                conflicts.push(group.clone());
            }
            known_writes.push(group);
        }
        if !conflicts.is_empty() {
            let mut index = 0;
            image.pointer_relocations.retain(|entry| {
                let keep = index < first_relocation || !overlaps(&conflicts, entry.source);
                index += 1;
                keep
            });
        }
    } else {
        image.pointer_relocations.truncate(first_relocation);
    }

    // A destination row has its source in the payload. The separate table
    // rows remain navigable to their raw sites even when the target is unknown.
    for row in &mut image.records {
        if row.kind == StructureKind::Relocation
            && row.target.is_some()
            && [sections.code, sections.data]
                .into_iter()
                .flatten()
                .any(|payload| payload.contains(row.record.offset))
            && (!tables_complete || overlaps(&conflicts, row.record))
        {
            row.target = None;
            row.status = StructureStatus::Unsupported;
            row.detail.push_str(if tables_complete {
                "; overlapping NetWare loader writes"
            } else {
                "; incomplete NetWare fixup or import table"
            });
        }
    }
    (
        known_writes,
        unbacked_write || !tables_complete || !conflicts.is_empty(),
    )
}

fn overlaps(writes: &[Range<u64>], source: FileRange) -> bool {
    let start = source.offset.get();
    let Ok(end) = source.end() else {
        return true;
    };
    let index = writes.partition_point(|entry| entry.end <= start);
    writes
        .get(index)
        .is_some_and(|entry| entry.start < end.get())
}

fn module_name(bytes: &[u8; HEADER_SIZE]) -> Option<&[u8]> {
    let start = NAME_OFFSET + 1;
    let len = usize::from(bytes[NAME_OFFSET]);
    if !(1..=12).contains(&len) || bytes[start + len] != 0 {
        return None;
    }
    let name = &bytes[start..start + len];
    (!name.contains(&0)).then_some(name)
}

// The variable header uses counted, NUL-terminated strings. The stack size,
// reserved word and five legacy thread-name bytes separate the text fields.
fn read_text<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    start: u64,
    max: usize,
) -> Result<(u64, String), FormatError> {
    let count = usize::from(reader.read::<1>(start)?[0]);
    if count > max {
        return Err(reader.invalid("NetWare header text exceeds its field limit", start));
    }
    let mut text = [0; 128];
    reader.read_into(start + 1, &mut text[..=count])?;
    if text[count] != 0 || text[..count].contains(&0) {
        return Err(reader.invalid("invalid NetWare header text terminator", start));
    }
    Ok((
        start + count as u64 + 2,
        String::from_utf8_lossy(&text[..count]).into_owned(),
    ))
}

fn payload_range<S: ByteSource>(
    reader: &Reader<'_, S>,
    header_end: u64,
    at: usize,
    start: u32,
    len: u32,
) -> Result<Option<FileRange>, FormatError> {
    if len == 0 {
        return Ok(None);
    }
    if u64::from(start) < header_end {
        return Err(reader.invalid("NetWare payload starts inside the header", at as u64));
    }
    reader.range(u64::from(start), u64::from(len)).map(Some)
}
