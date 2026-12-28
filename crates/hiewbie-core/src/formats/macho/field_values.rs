//! Inspector readings for the stored fields described by the Mach-O parser.
//! Field values use the constants in the Apple SDK's mach-o/loader.h,
//! mach/machine.h and mach/vm_prot.h.

use super::super::{
    Endian, Executable, FileOffset, HeaderFieldView, StructureRecord, VirtualAddress,
};
use super::{commands::section_type_name, inline_metadata::version};

pub fn cpu_name(cpu: u32) -> Option<&'static str> {
    Some(match cpu {
        6 => "MC680x0",
        7 => "X86",
        10 => "MC98000",
        11 => "HPPA",
        12 => "ARM",
        13 => "MC88000",
        14 => "SPARC",
        15 => "I860",
        18 => "POWERPC",
        0x0100_0007 => "X86_64",
        0x0100_000c => "ARM64",
        0x0100_0012 => "POWERPC64",
        0x0200_000c => "ARM64_32",
        _ => return None,
    })
}

const HEADER_FLAGS: [&str; 32] = [
    "NOUNDEFS",
    "INCRLINK",
    "DYLDLINK",
    "BINDATLOAD",
    "PREBOUND",
    "SPLIT_SEGS",
    "LAZY_INIT",
    "TWOLEVEL",
    "FORCE_FLAT",
    "NOMULTIDEFS",
    "NOFIXPREBINDING",
    "PREBINDABLE",
    "ALLMODSBOUND",
    "SUBSECTIONS_VIA_SYMBOLS",
    "CANONICAL",
    "WEAK_DEFINES",
    "BINDS_TO_WEAK",
    "ALLOW_STACK_EXECUTION",
    "ROOT_SAFE",
    "SETUID_SAFE",
    "NO_REEXPORTED_DYLIBS",
    "PIE",
    "DEAD_STRIPPABLE_DYLIB",
    "HAS_TLV_DESCRIPTORS",
    "NO_HEAP_EXECUTION",
    "APP_EXTENSION_SAFE",
    "NLIST_OUTOFSYNC_WITH_DYLDINFO",
    "SIM_SUPPORT",
    "IMPLICIT_PAGEZERO",
    "",
    "",
    "DYLIB_IN_CACHE",
];

const SEGMENT_FLAGS: [&str; 5] = [
    "HIGHVM",
    "FVMLIB",
    "NORELOC",
    "PROTECTED_VERSION_1",
    "READ_ONLY",
];

const SECTION_ATTRIBUTES: [(u32, &str); 10] = [
    (0x8000_0000, "PURE_INSTRUCTIONS"),
    (0x4000_0000, "NO_TOC"),
    (0x2000_0000, "STRIP_STATIC_SYMS"),
    (0x1000_0000, "NO_DEAD_STRIP"),
    (0x0800_0000, "LIVE_SUPPORT"),
    (0x0400_0000, "SELF_MODIFYING_CODE"),
    (0x0200_0000, "DEBUG"),
    (0x400, "SOME_INSTRUCTIONS"),
    (0x200, "EXT_RELOC"),
    (0x100, "LOC_RELOC"),
];

const FILE_TYPES: [&str; 15] = [
    "",
    "MH_OBJECT",
    "MH_EXECUTE",
    "MH_FVMLIB",
    "MH_CORE",
    "MH_PRELOAD",
    "MH_DYLIB",
    "MH_DYLINKER",
    "MH_BUNDLE",
    "MH_DYLIB_STUB",
    "MH_DSYM",
    "MH_KEXT_BUNDLE",
    "MH_FILESET",
    "MH_GPU_EXECUTE",
    "MH_GPU_DYLIB",
];

const PLATFORMS: [&str; 25] = [
    "",
    "macOS",
    "iOS",
    "tvOS",
    "watchOS",
    "bridgeOS",
    "Mac Catalyst",
    "iOS simulator",
    "tvOS simulator",
    "watchOS simulator",
    "DriverKit",
    "visionOS",
    "visionOS simulator",
    "firmware",
    "sepOS",
    "macOS ExclaveCore",
    "macOS ExclaveKit",
    "iOS ExclaveCore",
    "iOS ExclaveKit",
    "tvOS ExclaveCore",
    "tvOS ExclaveKit",
    "watchOS ExclaveCore",
    "watchOS ExclaveKit",
    "visionOS ExclaveCore",
    "visionOS ExclaveKit",
];

fn bit_names(value: u32, names: &[&str]) -> String {
    let active = names
        .iter()
        .enumerate()
        .filter(|&(bit, name)| !name.is_empty() && value & (1 << bit) != 0)
        .map(|(_, name)| *name)
        .collect::<Vec<_>>();
    if value == 0 {
        "No flags".into()
    } else {
        active.join(" ")
    }
}

fn subtype(cpu: u32, value: u32) -> Option<&'static str> {
    Some(match (cpu, value & 0x00ff_ffff) {
        (7, 3) => "I386_ALL",
        (0x0100_0007, 3) => "X86_64_ALL",
        (0x0100_0007, 8) => "X86_64_H (Haswell)",
        (12, 0) => "ARM_ALL",
        (12, 5) => "ARMv4T",
        (12, 6) => "ARMv6",
        (12, 7) => "ARMv5TEJ",
        (12, 8) => "ARM XScale",
        (12, 9) => "ARMv7",
        (12, 10) => "ARMv7F",
        (12, 11) => "ARMv7S",
        (12, 12) => "ARMv7K",
        (12, 13) => "ARMv8",
        (0x0100_000c, 0) => "ARM64_ALL",
        (0x0100_000c, 1) => "ARM64_V8",
        (0x0100_000c, 2) => "ARM64E",
        (0x0200_000c, 0) => "ARM64_32_ALL",
        (0x0200_000c, 1) => "ARM64_32_V8",
        (18 | 0x0100_0012, 0) => "POWERPC_ALL",
        _ => return None,
    })
}

pub(crate) fn describe(image: &Executable, field: &str, value: u64) -> Option<String> {
    let (group, leaf) = field.rsplit_once('.')?;
    let word = || u32::try_from(value).ok();
    let variant = |names: &[&'static str]| {
        names
            .get(usize::try_from(value).ok()?)
            .filter(|name| !name.is_empty())
            .copied()
    };
    let text = match leaf {
        "Magic" if group == "MachO" => match image.endian {
            Endian::Little => format!("Mach-O {}, little-endian", image.bitness),
            Endian::Big => format!("Mach-O {}, big-endian", image.bitness),
        },
        "Magic" if group == "Fat" => match value {
            0xcafe_babe => "Mach-O universal (32-bit directory)".into(),
            0xcafe_babf => "Mach-O universal (64-bit directory)".into(),
            _ => return None,
        },
        "CpuType" => match word()? {
            0x0100_000c => "ARM64 (AArch64)".into(),
            cpu => cpu_name(cpu)?.into(),
        },
        "CpuSubtype" => {
            let cpu = image.header_value(&format!("{group}.CpuType"))?;
            subtype(u32::try_from(cpu).ok()?, word()?)?.into()
        }
        "FileType" => variant(&FILE_TYPES)?.into(),
        "Flags" if group == "MachO" => bit_names(word()?, &HEADER_FLAGS),
        "Flags" if group.starts_with("Segment[") => bit_names(word()?, &SEGMENT_FLAGS),
        "Flags" if group.contains("Section[") => {
            let value = word()?;
            let kind = value & 0xff;
            let mut labels = vec![section_type_name(kind).unwrap_or("Unknown section type")];
            labels.extend(
                SECTION_ATTRIBUTES
                    .iter()
                    .filter(|(bit, _)| value & bit != 0)
                    .map(|(_, name)| *name),
            );
            labels.join(" ")
        }
        "InitialProtection" | "MaxProtection" => bit_names(word()?, &["read", "write", "execute"]),
        "UseFlags" => bit_names(
            word()?,
            &["WEAK_LINK", "REEXPORT", "UPWARD", "DELAYED_INIT"],
        ),
        "Alignment" => format!("{} bytes (2^{value})", 1_u64.checked_shl(word()?)?),
        "CurrentVersion" | "CompatibilityVersion" | "MinimumOS" | "SDK" | "Version" => {
            version(word()?)
        }
        "SourceVersion" => format!(
            "{}.{}.{}.{}.{}",
            value >> 40,
            (value >> 30) & 1023,
            (value >> 20) & 1023,
            (value >> 10) & 1023,
            value & 1023
        ),
        "Platform" => variant(&PLATFORMS)?.into(),
        "Kind" if group.contains(".Tool[") => match value {
            1 => "Clang".into(),
            2 => "Swift".into(),
            3 => "ld".into(),
            4 => "LLD".into(),
            _ => return None,
        },
        "CPSR" if group.contains(".Thread[") => if value & 0x20 == 0 {
            "ARM execution state"
        } else {
            "Thumb execution state"
        }
        .into(),
        "Count" if group.contains(".Thread[") => format!("{value} 32-bit words"),
        "Timestamp" => format!("{value} seconds since Unix epoch"),
        "Size" | "MemorySize" | "FileSize" | "StackSize" | "CommandBytes" | "StringBytes"
        | "TableBytes" => {
            format!("{value} bytes")
        }
        _ if leaf.ends_with("Count") => format!("{value} entries"),
        _ if leaf.ends_with("Index") => format!("Index {value}"),
        "StringOffset" if group.starts_with("Command[") => "Offset in load command".into(),
        _ if leaf.ends_with("Offset") => "File offset".into(),
        "Address" | "VirtualAddress" | "PC" => "Virtual address".into(),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

/// Resolve only fields whose stored coordinate system is known. Command and
/// slice offsets use their own origins, and a VM address must map uniquely.
pub(crate) fn target(
    image: &Executable,
    field: HeaderFieldView<'_>,
    command: Option<&StructureRecord>,
    value: u64,
) -> Option<FileOffset> {
    let (group, leaf) = field.name.rsplit_once('.')?;
    let slice = image.slice;
    match (group, leaf) {
        (_, "Address" | "VirtualAddress" | "PC") => {
            let address = VirtualAddress::new(value);
            let offset = image.unique_va_to_file(address).ok()?;
            slice.contains(offset).then_some(offset)
        }
        ("Main", "EntryOffset") => Some(command?.target?.offset),
        (group, "Offset") if group.starts_with("Fat[") => {
            let ordinal = group
                .strip_prefix("Fat[")?
                .strip_suffix(']')?
                .parse::<usize>()
                .ok()?;
            Some(image.slices.get(ordinal)?.file.offset)
        }
        (group, "StringOffset") if group.starts_with("Command[") => {
            let record = command?;
            let target = record.target?;
            (target
                .offset
                .get()
                .checked_sub(record.record.offset.get())?
                == value)
                .then_some(target.offset)
        }
        (group, "FileOffset") if group.contains("Section[") || group.starts_with("Command[") => {
            // These records already distinguish zero-fill or invalid backing.
            if group.starts_with("Command[") && !group.contains("Section[") {
                return Some(command?.target?.offset);
            }
            let ordinal = group
                .rsplit("Section[")
                .next()?
                .strip_suffix(']')?
                .parse::<usize>()
                .ok()?;
            let section = image.macho_sections().get(ordinal.checked_sub(1)?)?;
            let record = image.records.get(section.record)?;
            record
                .record
                .contains(field.range.offset)
                .then_some(record.target?.offset)
        }
        (group, "FileOffset") if group.starts_with("Segment[") => {
            let offset = FileOffset::new(slice.offset.get().checked_add(value)?);
            (slice.contains(offset) && command?.target?.offset == offset).then_some(offset)
        }
        (_, leaf) if leaf.ends_with("Offset") && value != 0 => {
            let offset = FileOffset::new(slice.offset.get().checked_add(value)?);
            slice.contains(offset).then_some(offset)
        }
        _ => None,
    }
}
