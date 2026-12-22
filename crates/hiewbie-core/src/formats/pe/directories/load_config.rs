//! Bounded inspection of the size-versioned PE load configuration prefix.

use super::{describe_target, le32, relative, rva_span, va_span};
use crate::ByteSource;
use crate::formats::{
    Endian, Executable, FileRange, FormatError, Machine, PeException, PeExceptionKind, Reader, Rva,
    StructureKind, StructureRecord, StructureStatus, u16_at, u64_at,
};

const LE: Endian = Endian::Little;
const MAX_TABLE_ENTRIES: u64 = 256;
const PE32_PREFIX: usize = 196;
const PE32_PLUS_PREFIX: usize = 328;
const MAX_TABLE_STRIDE: usize = 4 + 15;

#[derive(Clone, Copy)]
enum FieldType {
    Word,
    Dword,
    PointerSized,
    PointerCell,
    CodeAddress,
    MetadataAddress,
    LockPrefixTable,
    Reserved,
    Integrity,
    Table(Table),
}

#[derive(Clone, Copy)]
enum Table {
    SafeSeh,
    GuardFunctions,
    AddressTakenIat,
    LongJumpTargets,
    EhContinuations,
}

impl Table {
    fn entry_name(self) -> &'static str {
        match self {
            Self::SafeSeh => "SafeSEH",
            Self::GuardFunctions => "GuardFunction",
            Self::AddressTakenIat => "AddressTakenIat",
            Self::LongJumpTargets => "GuardLongJumpTarget",
            Self::EhContinuations => "GuardEHContinuation",
        }
    }

    fn stride(self, guard_flags: Option<u64>) -> Result<u64, &'static str> {
        match self {
            Self::SafeSeh | Self::EhContinuations => Ok(4),
            Self::GuardFunctions | Self::AddressTakenIat | Self::LongJumpTargets => {
                let flags = guard_flags.ok_or("GuardFlags is outside the available prefix")?;
                Ok(4 + (flags >> 28))
            }
        }
    }

    fn presence_flag(self) -> Option<u64> {
        match self {
            Self::LongJumpTargets => Some(0x0001_0000),
            Self::EhContinuations => Some(0x0040_0000),
            _ => None,
        }
    }
}

use FieldType::{
    CodeAddress, Dword, Integrity, LockPrefixTable, MetadataAddress, PointerCell, PointerSized,
    Reserved, Word,
};
use Table::{AddressTakenIat, EhContinuations, GuardFunctions, LongJumpTargets, SafeSeh};

// Name, PE32 offset, PE32+ offset, interpretation. Addresses that refer to
// loader-written cells remain storage ranges. Their contents are not followed.
const FIELDS: &[(&str, usize, usize, FieldType)] = &[
    ("Size", 0, 0, Dword),
    ("TimeDateStamp", 4, 4, Dword),
    ("MajorVersion", 8, 8, Word),
    ("MinorVersion", 10, 10, Word),
    ("GlobalFlagsClear", 12, 12, Dword),
    ("GlobalFlagsSet", 16, 16, Dword),
    ("CriticalSectionDefaultTimeout", 20, 20, Dword),
    ("DeCommitFreeBlockThreshold", 24, 24, PointerSized),
    ("DeCommitTotalFreeThreshold", 28, 32, PointerSized),
    ("LockPrefixTable", 32, 40, LockPrefixTable),
    ("MaximumAllocationSize", 36, 48, PointerSized),
    ("VirtualMemoryThreshold", 40, 56, PointerSized),
    ("ProcessAffinityMask", 48, 64, PointerSized),
    ("ProcessHeapFlags", 44, 72, Dword),
    ("CSDVersion", 52, 76, Word),
    ("DependentLoadFlags", 54, 78, Word),
    ("EditList", 56, 80, Reserved),
    ("SecurityCookie", 60, 88, PointerCell),
    ("SEHandlerTable", 64, 96, FieldType::Table(SafeSeh)),
    ("SEHandlerCount", 68, 104, PointerSized),
    ("GuardCFCheckFunctionPointer", 72, 112, PointerCell),
    ("GuardCFDispatchFunctionPointer", 76, 120, PointerCell),
    (
        "GuardCFFunctionTable",
        80,
        128,
        FieldType::Table(GuardFunctions),
    ),
    ("GuardCFFunctionCount", 84, 136, PointerSized),
    ("GuardFlags", 88, 144, Dword),
    ("CodeIntegrity", 92, 148, Integrity),
    (
        "GuardAddressTakenIatEntryTable",
        104,
        160,
        FieldType::Table(AddressTakenIat),
    ),
    ("GuardAddressTakenIatEntryCount", 108, 168, PointerSized),
    (
        "GuardLongJumpTargetTable",
        112,
        176,
        FieldType::Table(LongJumpTargets),
    ),
    ("GuardLongJumpTargetCount", 116, 184, PointerSized),
    ("DynamicValueRelocTable", 120, 192, MetadataAddress),
    ("CHPEMetadataPointer", 124, 200, MetadataAddress),
    ("GuardRFFailureRoutine", 128, 208, CodeAddress),
    (
        "GuardRFFailureRoutineFunctionPointer",
        132,
        216,
        PointerCell,
    ),
    ("DynamicValueRelocTableOffset", 136, 224, Dword),
    ("DynamicValueRelocTableSection", 140, 228, Word),
    ("Reserved2", 142, 230, Word),
    (
        "GuardRFVerifyStackPointerFunctionPointer",
        144,
        232,
        PointerCell,
    ),
    ("HotPatchTableOffset", 148, 240, Dword),
    ("Reserved3", 152, 244, Dword),
    ("EnclaveConfigurationPointer", 156, 248, MetadataAddress),
    ("VolatileMetadataPointer", 160, 256, MetadataAddress),
    (
        "GuardEHContinuationTable",
        164,
        264,
        FieldType::Table(EhContinuations),
    ),
    ("GuardEHContinuationCount", 168, 272, PointerSized),
    ("GuardXFGCheckFunctionPointer", 172, 280, PointerCell),
    ("GuardXFGDispatchFunctionPointer", 176, 288, PointerCell),
    (
        "GuardXFGTableDispatchFunctionPointer",
        180,
        296,
        PointerCell,
    ),
    (
        "CastGuardOsDeterminedFailureMode",
        184,
        304,
        MetadataAddress,
    ),
    ("GuardMemcpyFunctionPointer", 188, 312, PointerCell),
    ("UmaFunctionPointers", 192, 320, MetadataAddress),
];

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    directory: FileRange,
) -> Result<(), FormatError> {
    let start = relative(reader, directory);
    if directory.len < 4 {
        return Err(reader.invalid("truncated PE load configuration size", start));
    }
    let declared = le32(&reader.read::<4>(start)?, 0);
    if !(4..=directory.len).contains(&declared) {
        return Err(reader.invalid("PE load configuration size exceeds its valid range", start));
    }
    let wide = image.bitness == 64;
    let pointer_width = if wide { 8 } else { 4 };
    let prefix_len = if wide { PE32_PLUS_PREFIX } else { PE32_PREFIX };
    let mut buffer = [0; PE32_PLUS_PREFIX];
    let bytes = &mut buffer[..prefix_len.min(declared as usize)];
    reader.read_into(start, bytes)?;
    let flags_at = if wide { 144 } else { 88 };
    let guard_flags = bytes
        .get(flags_at..flags_at + 4)
        .map(|field| le32(field, 0));
    let mut complete = 0;
    for &(name, pe32, pe64, kind) in FIELDS {
        let at = if wide { pe64 } else { pe32 };
        let width = match kind {
            Word => 2,
            Dword => 4,
            Integrity => 12,
            _ => pointer_width,
        };
        let end = at + width;
        let Some(field) = bytes.get(at..end) else {
            // The common field order follows PE32+. The two process fields
            // appear in the opposite order in PE32.
            continue;
        };
        complete = complete.max(end);
        let source = reader.range(start + at as u64, width as u64)?;
        let (value, mut detail) = if matches!(kind, Integrity) {
            let flags = u16_at(field, 0, LE);
            let catalog = u16_at(field, 2, LE);
            let offset = le32(field, 4);
            let reserved = le32(field, 8);
            (
                0,
                format!(
                    "flags 0x{flags:04X}; catalog 0x{catalog:04X}; catalog offset 0x{offset:X}; reserved 0x{reserved:X}"
                ),
            )
        } else {
            let value = integer(field);
            (value, format!("0x{value:X}"))
        };
        let mut entries = None;
        let mapped = match kind {
            PointerCell | LockPrefixTable if value != 0 => {
                detail.push_str("; preferred VA of a storage cell");
                if matches!(kind, LockPrefixTable) && image.machine != Machine::X86 {
                    Err("lock-prefix table is x86-only")
                } else {
                    va_span(reader, image, value, pointer_width as u64).map(Some)
                }
            }
            CodeAddress if value != 0 => {
                detail.push_str("; preferred VA of the declared routine");
                va_span(reader, image, value, 1)
                    .and_then(|span| code_target(image, span))
                    .map(Some)
            }
            MetadataAddress if value != 0 => {
                detail.push_str("; preferred VA");
                Err("payload layout is retained as a raw field")
            }
            FieldType::Table(table) => {
                let count = bytes.get(end..end + pointer_width).map(integer);
                let empty = value == 0 && count == Some(0);
                if let Some(flag) = table.presence_flag() {
                    if guard_flags.is_some_and(|flags| flags & flag == 0) {
                        detail.push_str("; table not declared by GuardFlags");
                    } else if empty {
                        detail.push_str("; declared empty table");
                    }
                }
                let stride = if value == 0 && count.unwrap_or(0) == 0 {
                    Ok(4)
                } else {
                    table.stride(guard_flags)
                };
                stride.and_then(|stride| {
                    let span = table_span(reader, image, directory, value, count, stride, table)?;
                    if let Some(span) = span {
                        let count = span.len / stride;
                        detail.push_str(&format!(
                            "; preferred VA; {count} entries of {stride} bytes"
                        ));
                        if count <= MAX_TABLE_ENTRIES {
                            entries = Some((table, span, stride));
                        } else {
                            detail.push_str(&format!(
                                "; raw table exceeds {MAX_TABLE_ENTRIES}-entry interpretation limit"
                            ));
                        }
                    }
                    Ok(span)
                })
            }
            Reserved if value != 0 => Err("payload layout is retained as a raw field"),
            _ => Ok(None),
        };
        let (mut status, target) = describe_target(&mut detail, mapped);
        if matches!(kind, FieldType::Table(_)) && target.is_some() && entries.is_none() {
            status = StructureStatus::Unsupported;
        }
        record(reader, image, name, source, target, status, detail)?;
        if let Some((table, span, stride)) = entries {
            table_entries(reader, image, span, stride, table, pointer_width as u64)?;
        }
    }

    for (name, from, to) in [
        ("RawLayoutTail", complete as u64, declared),
        ("RawDirectoryTail", declared, directory.len),
    ] {
        if from < to {
            let source = reader.range(start + from, to - from)?;
            record(
                reader,
                image,
                name,
                source,
                Some(source),
                StructureStatus::Unsupported,
                format!("{} bytes outside the decoded versioned fields", source.len),
            )?;
        }
    }
    Ok(())
}

fn table_span(
    reader: &Reader<'_, impl ByteSource>,
    image: &Executable,
    directory: FileRange,
    address: u64,
    count: Option<u64>,
    stride: u64,
    table: Table,
) -> Result<Option<FileRange>, &'static str> {
    if address == 0 && count.unwrap_or(0) == 0 {
        return Ok(None);
    }
    if matches!(table, SafeSeh) && image.machine != Machine::X86 {
        return Err("SafeSEH table is x86-only");
    }
    let count = count.ok_or("table count is outside the available prefix")?;
    if address == 0 || count == 0 {
        return Err("table VA and count must both be present");
    }
    let len = count
        .checked_mul(stride)
        .ok_or("table byte count overflows")?;
    let span = va_span(reader, image, address, len)?;
    if span.offset.get() < directory.offset.get() + directory.len
        && directory.offset.get() < span.offset.get() + span.len
    {
        return Err("load configuration table overlaps its own directory");
    }
    Ok(Some(span))
}

fn table_entries<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    table: FileRange,
    stride: u64,
    kind: Table,
    pointer_width: u64,
) -> Result<(), FormatError> {
    let target_width = if matches!(kind, AddressTakenIat) {
        pointer_width
    } else {
        1
    };
    let start = relative(reader, table);
    let mut previous = None;
    for index in 0..table.len / stride {
        let at = start + index * stride;
        let mut bytes = [0; MAX_TABLE_STRIDE];
        let entry = &mut bytes[..stride as usize];
        reader.read_into(at, entry)?;
        let rva = le32(entry, 0);
        let mut detail = format!("RVA 0x{rva:X}");
        match kind {
            AddressTakenIat => detail.push_str("; import address storage"),
            GuardFunctions => detail.push_str("; declared Guard CF target"),
            SafeSeh => detail.push_str("; declared SafeSEH handler"),
            LongJumpTargets => detail.push_str("; declared long-jump target"),
            EhContinuations => detail.push_str("; declared EH continuation"),
        }
        if stride > 4 {
            let metadata = if matches!(kind, LongJumpTargets) {
                "reserved"
            } else {
                "unparsed"
            };
            detail.push_str(&format!("; {} {metadata} metadata bytes", stride - 4));
        }
        let out_of_order = previous.is_some_and(|value| rva <= value);
        if out_of_order {
            detail.push_str("; RVA is out of strictly ascending order");
        }
        previous = Some(rva);
        let new_code_table = matches!(kind, LongJumpTargets | EhContinuations);
        let mapped = if rva == 0 {
            Err("table entry has a zero RVA")
        } else if matches!(kind, LongJumpTargets) && entry[4..].iter().any(|&byte| byte != 0) {
            Err("reserved metadata must be zero")
        } else if new_code_table && out_of_order {
            Err("target is unavailable for an unordered entry")
        } else {
            rva_span(reader, image, rva, target_width)
                .and_then(|span| {
                    if new_code_table {
                        code_target(image, span)
                    } else {
                        Ok(span)
                    }
                })
                .map(Some)
        };
        let (status, target) = describe_target(&mut detail, mapped);
        record(
            reader,
            image,
            &format!("{}[{index}]", kind.entry_name()),
            reader.range(at, stride)?,
            target,
            status,
            detail,
        )?;
        if matches!(kind, SafeSeh) {
            image.pe_exceptions.push(PeException {
                kind: PeExceptionKind::SafeSeh,
                record_index: image.records.len() - 1,
                unwind_index: None,
                begin: None,
                end: None,
                unwind: None,
                handler: Some(Rva::new(rva)),
            });
        }
    }
    Ok(())
}

fn code_target(image: &Executable, span: FileRange) -> Result<FileRange, &'static str> {
    let executable = image.regions.iter().any(|region| {
        region.executable
            && region.file.contains(span.offset)
            && span.offset.get() - region.file.offset.get() < region.memory_size
    });
    executable
        .then_some(span)
        .ok_or("target is outside executable regions")
}

fn record(
    reader: &Reader<'_, impl ByteSource>,
    image: &mut Executable,
    name: &str,
    source: FileRange,
    target: Option<FileRange>,
    status: StructureStatus,
    detail: String,
) -> Result<(), FormatError> {
    reader.record(
        image,
        StructureRecord {
            name: format!("PE.LoadConfig.{name}"),
            kind: StructureKind::LoadConfiguration,
            record: source,
            target,
            status,
            detail,
        },
    )
}

fn integer(bytes: &[u8]) -> u64 {
    match bytes.len() {
        2 => u64::from(u16_at(bytes, 0, LE)),
        4 => le32(bytes, 0),
        8 => u64_at(bytes, 0, LE),
        _ => unreachable!("load configuration integer has a fixed width"),
    }
}
