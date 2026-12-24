//! ELF programs, libraries, object files and core files.

use super::Summary;
use crate::document::{ByteSource, Document};
use crate::formats::Executable;
use crate::formats::elf::identity::{Identity, Linking, Note, Sections, hex};
use crate::symbols;

pub(super) fn kind(image: &Executable) -> Option<String> {
    Some(match image.header_value("ELF.Type")? {
        1 => "object file".into(),
        2 => "program".into(),
        3 if image.is_elf_program() => "position-independent program".into(),
        3 if image.inspection.is_some() => "shared object".into(),
        3 => "shared library".into(),
        4 => "core file".into(),
        other => format!("type 0x{other:X}"),
    })
}

pub(super) fn describe<S: ByteSource>(
    summary: &mut Summary,
    document: &mut Document<S>,
    image: &Executable,
) {
    let identity = image.elf_identity(document);
    let identity = summary.part("Link details", identity).flatten();
    let notes = identity.as_ref().map_or(&[][..], |found| &found.notes);
    let required = notes.iter().find_map(|note| match note {
        Note::System(name) => Some(name.clone()),
        _ => None,
    });
    let system = required.or_else(|| image.header_value("ELF.OsAbi").map(system));
    if let Some(system) = system {
        summary.text("system", "System", system);
    }
    let entry = image.header_value("ELF.Entry");
    summary.address("entry", "Entry", entry.filter(|&entry| entry != 0));
    summary.code_entry(image);
    for (key, label, field) in [
        ("sections", "Sections", "ELF.SectionHeaderCount"),
        ("segments", "Segments", "ELF.ProgramHeaderCount"),
    ] {
        summary.number(key, label, image.header_value(field));
    }
    if let Some(identity) = &identity {
        linking(summary, identity);
    }
    let libraries = symbols::inspect_elf_libraries(document, image);
    if let Some(libraries) = summary.part("Libraries", libraries) {
        summary.list("libraries", "Libraries", libraries);
    }
}

fn linking(summary: &mut Summary, identity: &Identity) {
    let linking = match identity.linking {
        Some(Linking::Dynamic) => "dynamic",
        Some(Linking::Static) => "static",
        Some(Linking::StaticPie) => "static, position-independent",
        Some(Linking::Unknown) | None => "",
    };
    summary.text("linking", "Linking", linking);
    if let Some(interpreter) = &identity.interpreter {
        summary.text("interpreter", "Interpreter", interpreter);
    }
    if let Sections::Read {
        symbols,
        debug_info,
    } = identity.sections
    {
        if debug_info {
            summary.text("debug", "Debug", "DWARF");
        }
        let symbols = if symbols { "present" } else { "stripped" };
        summary.text("symbol_table", "Symbol table", symbols);
    }
    for note in &identity.notes {
        match note {
            Note::BuildId(id) => summary.text("build_id", "Build ID", hex(id)),
            Note::GoBuildId(id) => summary.text("go_build_id", "Go build ID", id),
            Note::System(_) => {}
        }
    }
}

/// The system that the identification bytes name.
fn system(value: u64) -> String {
    match value {
        0 => "System V",
        1 => "HP-UX",
        2 => "NetBSD",
        3 => "GNU/Linux",
        4 => "GNU/Hurd",
        6 => "Solaris",
        7 => "AIX",
        8 => "IRIX",
        9 => "FreeBSD",
        10 => "Tru64 UNIX",
        11 => "Novell Modesto",
        12 => "OpenBSD",
        13 => "OpenVMS",
        14 => "HP NonStop Kernel",
        15 => "AROS",
        16 => "FenixOS",
        17 => "CloudABI",
        64 => "ARM EABI",
        65 => "ARM FDPIC",
        97 => "ARM",
        255 => "standalone",
        other => return format!("ABI {other}"),
    }
    .into()
}
