//! Thin Mach-O images and the members of universal files.

use super::{Summary, c_string, read};
use crate::document::{ByteSource, Document};
use crate::formats::{Executable, ImageSignature, Machine, StructureKind, StructureRecord};

/// The longest path that a load command is read for.
const MAX_PATH_BYTES: usize = 1024;

pub(super) fn members(summary: &mut Summary, image: &Executable, index: usize) {
    let members = image.slices.iter().map(|slice| {
        let machine = match slice.machine {
            Machine::Other(_) => format!("CPU 0x{:X}", slice.cpu_type),
            machine => machine.to_string(),
        };
        format!(
            "{machine} (0x{:X}, {} bytes)",
            slice.file.offset.get(),
            slice.file.len
        )
    });
    summary.list("slices", "Slices", members.collect());
    summary.number("slice", "Slice shown", Some(index as u64));
}

pub(super) fn kind(image: &Executable) -> Option<String> {
    Some(match image.header_value("MachO.FileType")? {
        1 => "object file".into(),
        2 => "program".into(),
        3 => "fixed-address shared library".into(),
        4 => "core file".into(),
        5 => "preloaded program".into(),
        6 => "dynamic library".into(),
        7 => "dynamic linker".into(),
        8 => "bundle".into(),
        9 => "dynamic library stub".into(),
        10 => "debug symbols".into(),
        11 => "kernel extension".into(),
        12 => "file set".into(),
        other => format!("type 0x{other:X}"),
    })
}

pub(super) fn describe<S: ByteSource>(
    summary: &mut Summary,
    document: &mut Document<S>,
    image: &Executable,
) {
    let commands = || image.records.iter().filter_map(command);
    let find = |name| commands().find(|command| command.name == name);
    if let Some(system) = commands().find_map(|command| system(image, &command)) {
        summary.text("system", "System", system);
    }
    summary.address("entry", "Entry", image.entry.map(|entry| entry.get()));
    if image.inspection.is_none() {
        for (key, label, count) in [
            ("sections", "Sections", image.macho_sections().len()),
            ("segments", "Segments", image.macho_segments().len()),
        ] {
            summary.number(key, label, Some(count as u64));
        }
    }
    let mut path = |command: Command<'_>| {
        let range = command.record.target?;
        read(document, range, MAX_PATH_BYTES).map(|bytes| c_string(&bytes))
    };
    if let Some(linker) = find("LC_LOAD_DYLINKER").and_then(&mut path) {
        summary.text("interpreter", "Interpreter", linker);
    }
    let libraries = commands()
        .filter(|command| {
            matches!(
                command.name,
                "LC_LOAD_DYLIB"
                    | "LC_LOAD_WEAK_DYLIB"
                    | "LC_REEXPORT_DYLIB"
                    | "LC_LAZY_LOAD_DYLIB"
                    | "LC_LOAD_UPWARD_DYLIB"
            )
        })
        .filter_map(&mut path)
        .collect();
    if image
        .macho_sections()
        .iter()
        .any(|section| section.segment == "__DWARF" && section.name == "__debug_info")
    {
        summary.text("debug", "Debug", "DWARF");
    }
    if let Some(id) = find("LC_UUID")
        .and_then(|command| command.record.target)
        .and_then(|range| read(document, range, 16))
        .filter(|id| id.len() == 16)
    {
        let id = crate::formats::elf::identity::hex(&id).to_uppercase();
        let parts = [&id[..8], &id[8..12], &id[12..16], &id[16..20], &id[20..]];
        summary.text("build_id", "Build ID", parts.join("-"));
    }
    if let Some(ImageSignature::MachO { blob, .. }) = image.signature {
        summary.text(
            "signature",
            "Signature",
            match blob {
                Some(blob) => format!("code signature of {} bytes, not verified", blob.len),
                None => "code signature outside the file".into(),
            },
        );
    }
    summary.list("libraries", "Libraries", libraries);
}

#[derive(Clone, Copy)]
struct Command<'a> {
    /// What the names of its header fields start with.
    prefix: &'a str,
    name: &'a str,
    record: &'a StructureRecord,
}

fn command(record: &StructureRecord) -> Option<Command<'_>> {
    if record.kind != StructureKind::LoadCommand {
        return None;
    }
    let (prefix, name) = record.name.split_once(' ')?;
    Some(Command {
        prefix,
        name,
        record,
    })
}

/// The platform and the lowest version that one load command asks for.
fn system(image: &Executable, command: &Command<'_>) -> Option<String> {
    let field = |name| image.header_value(&format!("{}.{name}", command.prefix));
    let platform = match command.name {
        "LC_VERSION_MIN_MACOSX" => "macOS".into(),
        "LC_VERSION_MIN_IPHONEOS" => "iOS".into(),
        "LC_VERSION_MIN_TVOS" => "tvOS".into(),
        "LC_VERSION_MIN_WATCHOS" => "watchOS".into(),
        "LC_BUILD_VERSION" => platform(field("Platform")?),
        _ => return None,
    };
    let minimum = version(field("MinimumOS")?);
    let kit = field("SDK").filter(|&kit| kit != 0).map(version);
    let kit = kit.map_or_else(String::new, |kit| format!(", SDK {kit}"));
    Some(format!("{platform} {minimum}{kit}"))
}

fn platform(value: u64) -> String {
    match value {
        1 => "macOS",
        2 => "iOS",
        3 => "tvOS",
        4 => "watchOS",
        5 => "bridgeOS",
        6 => "Mac Catalyst",
        7 => "iOS Simulator",
        8 => "tvOS Simulator",
        9 => "watchOS Simulator",
        10 => "DriverKit",
        11 => "visionOS",
        12 => "visionOS Simulator",
        other => return format!("platform {other}"),
    }
    .into()
}

/// Two or three parts: a patch level of zero is not written.
fn version(value: u64) -> String {
    let (major, minor, patch) = (value >> 16, value >> 8 & 0xff, value & 0xff);
    match patch {
        0 => format!("{major}.{minor}"),
        _ => format!("{major}.{minor}.{patch}"),
    }
}
