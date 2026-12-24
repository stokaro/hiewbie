//! PE and TE images.

use std::collections::BTreeSet;

use super::{Summary, c_string, read, utc};
use crate::document::{ByteSource, Document};
use crate::formats::{DebugEntry, Executable, FileRange, ImageSignature};
use crate::offset::FileOffset;
use crate::symbols::{self, PeRawImport};

pub(super) fn kind(image: &Executable) -> Option<String> {
    let library = image.header_value("COFF.Characteristics")? & 0x2000 != 0;
    let system = image.header_value("Optional.Subsystem");
    Some(match (library, system) {
        (true, _) => "dynamic library".into(),
        (_, Some(1)) => "driver or native program".into(),
        _ => "program".into(),
    })
}

pub(super) fn describe<S: ByteSource>(
    summary: &mut Summary,
    document: &mut Document<S>,
    image: &Executable,
) {
    let value = |name| image.header_value(name);
    if let Some(system) = value("Optional.Subsystem") {
        let version = value("Optional.MajorSubsystemVersion")
            .zip(value("Optional.MinorSubsystemVersion"))
            .map_or_else(String::new, |(major, minor)| format!(" {major}.{minor}"));
        summary.text(
            "system",
            "System",
            format!("{}{version}", subsystem(system)),
        );
    }
    let base = value("Optional.ImageBase");
    let entry = value("Optional.AddressOfEntryPoint").filter(|&entry| entry != 0);
    let entry = entry.and_then(|entry| base?.checked_add(entry));
    summary.address("entry", "Entry", entry);
    summary.code_entry(image);
    summary.address("image_base", "Image base", base);
    summary.number("sections", "Sections", value("COFF.NumberOfSections"));
    super::dos::new_header(summary, image);
    timestamp(summary, image);
    debug(summary, document, image);
    signature(summary, image);
    if image.inspection.is_some() {
        return;
    }
    imports(summary, document, image);
    let clr = image.pe_clr(document);
    if let Some(clr) = summary.part(".NET header", clr).flatten() {
        summary.text("dotnet", ".NET", clr.describe());
    }
    version(summary, document, image);
}

pub(super) fn describe_te<S: ByteSource>(
    summary: &mut Summary,
    document: &mut Document<S>,
    image: &Executable,
) {
    if let Some(system) = image.header_value("TE.Subsystem") {
        summary.text("system", "System", subsystem(system));
    }
    summary.address("entry", "Entry", image.entry.map(|entry| entry.get()));
    summary.code_entry(image);
    summary.address(
        "image_base",
        "Image base",
        image.header_value("TE.ImageBase"),
    );
    summary.number(
        "sections",
        "Sections",
        image.header_value("TE.NumberOfSections"),
    );
    debug(summary, document, image);
}

pub(super) fn describe_object(summary: &mut Summary, image: &Executable) {
    summary.number(
        "sections",
        "Sections",
        image.header_value("COFF.NumberOfSections"),
    );
    timestamp(summary, image);
    let names = image.pe_sections().iter().map(|section| &section.name);
    if names.clone().any(|name| name == ".debug_info") {
        summary.text("debug", "Debug", "DWARF");
    } else if names.clone().any(|name| name.starts_with(".debug$")) {
        summary.text("debug", "Debug", "CodeView");
    }
}

fn subsystem(value: u64) -> String {
    match value {
        1 => "native",
        2 => "Windows GUI",
        3 => "Windows console",
        5 => "OS/2 console",
        7 => "POSIX console",
        8 => "native Windows 9x driver",
        9 => "Windows CE GUI",
        10 => "EFI application",
        11 => "EFI boot service driver",
        12 => "EFI runtime driver",
        13 => "EFI ROM",
        14 => "Xbox",
        16 => "Windows boot application",
        other => return format!("subsystem {other}"),
    }
    .into()
}

fn timestamp(summary: &mut Summary, image: &Executable) {
    let Some(stamp) = image
        .header_value("COFF.TimeDateStamp")
        .and_then(|stamp| u32::try_from(stamp).ok())
        .filter(|&stamp| stamp != 0)
    else {
        return;
    };
    let reproducible = image
        .debug_entries
        .iter()
        .any(|entry| entry.kind == DebugEntry::REPRODUCIBLE);
    let text = if reproducible {
        format!("0x{stamp:08X}, a hash of the content and not a time")
    } else {
        utc(stamp)
    };
    summary.text("timestamp", "Time stamp", text);
}

fn debug<S: ByteSource>(summary: &mut Summary, document: &mut Document<S>, image: &Executable) {
    let pdb = image.pdb(document);
    let pdb = summary.part("PDB reference", pdb).flatten();
    let mut debug = Vec::new();
    if let Some(pdb) = &pdb {
        debug.push(format!("PDB {}", pdb.path));
    }
    if has_dwarf(document, image) {
        debug.push("DWARF".into());
    }
    summary.list("debug", "Debug", debug);
    if let Some(pdb) = pdb {
        let id = format!("{}, age {}", pdb.identifier(), pdb.age);
        summary.text("build_id", "Build ID", id);
    }
}

/// Whether there is a `.debug_info` section. A name of more than eight bytes
/// is in the string table after the COFF symbols, and the header has its place.
fn has_dwarf<S: ByteSource>(document: &mut Document<S>, image: &Executable) -> bool {
    const NAME: &str = ".debug_info";
    let value = |name| image.header_value(name).filter(|&value| value != 0);
    let Some(strings) = value("COFF.PointerToSymbolTable")
        .zip(value("COFF.NumberOfSymbols").or(Some(0)))
        .and_then(|(table, count)| table.checked_add(count.checked_mul(18)?))
    else {
        return false;
    };
    image.pe_sections().iter().any(|section| {
        let offset = section.name.strip_prefix('/');
        let range = offset
            .and_then(|offset| offset.parse::<u32>().ok())
            .and_then(|offset| strings.checked_add(offset.into()))
            .map(|offset| FileRange {
                offset: FileOffset::new(offset),
                len: NAME.len() as u64 + 1,
            });
        range
            .and_then(|range| read(document, range, NAME.len() + 1))
            .is_some_and(|name| c_string(&name) == NAME)
    })
}

fn signature(summary: &mut Summary, image: &Executable) {
    let Some(ImageSignature::Pe {
        certificates: Some(table),
        ..
    }) = image.signature
    else {
        return;
    };
    summary.text(
        "signature",
        "Signature",
        format!("certificate table of {} bytes, not verified", table.len),
    );
}

fn imports<S: ByteSource>(summary: &mut Summary, document: &mut Document<S>, image: &Executable) {
    let rows = symbols::inspect_pe_raw_imports(document, image);
    let Some(rows) = summary.part("Imports", rows) else {
        return;
    };
    let mut functions = 0;
    let mut libraries = Vec::new();
    let mut known = BTreeSet::new();
    for row in rows {
        match row {
            PeRawImport::Descriptor {
                name: Some((name, _)),
                ..
            } => {
                // An import and a delay import can share a library.
                if known.insert(name.clone()) {
                    libraries.push(name);
                }
            }
            PeRawImport::Descriptor { .. } => {}
            PeRawImport::Slot { .. } => functions += 1,
            PeRawImport::Problem(problem) => summary.note(format!("Imports: {problem}")),
        }
    }
    if functions != 0 {
        summary.number("imports", "Imports", Some(functions));
    }
    summary.list("libraries", "Libraries", libraries);
}

fn version<S: ByteSource>(summary: &mut Summary, document: &mut Document<S>, image: &Executable) {
    let version = image.pe_version(document);
    let Some(version) = summary.part("Version resource", version).flatten() else {
        return;
    };
    for (key, label, name, number) in [
        ("company", "Company", "CompanyName", None),
        ("product", "Product", "ProductName", None),
        ("description", "Description", "FileDescription", None),
        ("file_version", "File version", "FileVersion", Some(0)),
        (
            "product_version",
            "Product version",
            "ProductVersion",
            Some(1),
        ),
        ("original_name", "Original name", "OriginalFilename", None),
        ("copyright", "Copyright", "LegalCopyright", None),
    ] {
        let number = number
            .and_then(|index: usize| version.numbers.map(|numbers| numbers[index]))
            .map(|parts| parts.map(|part| part.to_string()).join("."));
        let text = version.string(name).map(|text| text.trim().to_owned());
        if let Some(text) = text.filter(|text| !text.is_empty()).or(number) {
            summary.text(key, label, text);
        }
    }
}
