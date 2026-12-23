//! MZ programs and the 16-bit and mixed formats that follow an MZ header.

use super::{Summary, Value};
use crate::formats::{BinaryFormat, Executable};

pub(super) fn kind(image: &Executable) -> Option<String> {
    let kind = if image.format == BinaryFormat::Ne {
        match image.header_value("NE.Flags")? & 0x8000 {
            0 => "program",
            _ => "dynamic library",
        }
    } else {
        match image.header_value(&linear(image, "Flags"))? & 0x3_8000 {
            0 => "program",
            0x8000 | 0x1_8000 => "dynamic library",
            0x2_0000 => "physical device driver",
            0x2_8000 => "virtual device driver",
            _ => return None,
        }
    };
    Some(kind.into())
}

/// The name of a field in the header after the MZ header.
fn linear(image: &Executable, field: &str) -> String {
    format!("{}.{field}", image.format)
}

pub(super) fn describe(summary: &mut Summary, image: &Executable) {
    if let Some(dos) = image.dos {
        summary.text("entry", "Entry", dos.entry.to_string());
        summary.text("stack", "Stack", dos.stack.to_string());
        summary.add("load_module", "Load module", Value::Range(dos.load));
    }
    let paragraphs = image.header_value("DOS.e_cparhdr");
    summary.number(
        "header_size",
        "Header size",
        paragraphs.map(|size| size * 16),
    );
    summary.number(
        "relocations",
        "Relocations",
        image.header_value("DOS.e_crlc"),
    );
    new_header(summary, image);
}

/// The place of the header that the MZ header points to.
pub(super) fn new_header(summary: &mut Summary, image: &Executable) {
    summary.address(
        "new_header",
        "New header",
        image.header_value("DOS.e_lfanew"),
    );
}

pub(super) fn describe_ne(summary: &mut Summary, image: &Executable) {
    let target = image.header_value("NE.TargetOS");
    let version = image
        .header_value("NE.ExpectedVersion")
        .filter(|&version| version != 0)
        .map_or_else(String::new, |version| {
            format!(" {}.{:02}", version >> 8, version & 0xff)
        });
    if let Some(system) = target.and_then(system) {
        summary.text("system", "System", format!("{system}{version}"));
    }
    if let Some(ne) = image.ne {
        for (key, label, address) in [("entry", "Entry", ne.entry), ("stack", "Stack", ne.stack)] {
            if let Some(address) = address {
                summary.text(key, label, address.to_string());
            }
        }
    }
    let segments = image.header_value("NE.SegmentCount");
    summary.number("segments", "Segments", segments);
    new_header(summary, image);
    summary.list("libraries", "Libraries", image.ne_modules().to_vec());
}

pub(super) fn describe_linear(summary: &mut Summary, image: &Executable) {
    let target = image.header_value(&linear(image, "TargetOS"));
    if let Some(system) = target.and_then(system) {
        summary.text("system", "System", system);
    }
    summary.address("entry", "Entry", image.entry.map(|entry| entry.get()));
    let objects = image.header_value(&linear(image, "ObjectCount"));
    summary.number("objects", "Objects", objects);
    new_header(summary, image);
    let modules = image.linear_import_modules();
    let modules = modules.iter().map(|module| module.name.clone()).collect();
    summary.list("libraries", "Libraries", modules);
}

fn system(target: u64) -> Option<&'static str> {
    Some(match target {
        1 => "OS/2",
        2 => "Windows",
        3 => "European MS-DOS 4",
        4 => "Windows 386",
        5 => "Borland Operating System Services",
        _ => return None,
    })
}

pub(super) fn describe_netware(summary: &mut Summary, image: &Executable) {
    summary.text("system", "System", "NetWare");
    summary.address("entry", "Entry", image.entry.map(|entry| entry.get()));
    let Some(module) = &image.netware else {
        return;
    };
    for (key, label, text) in [
        ("name", "Name", &module.module_name),
        ("description", "Description", &module.description),
    ] {
        summary.text(key, label, text);
    }
    if let Some(version) = module.product_version {
        summary.text(
            "product_version",
            "Product version",
            format!(
                "{}.{}.{}, {}-{:02}-{:02}",
                version.major,
                version.minor,
                version.revision,
                version.year,
                version.month,
                version.day
            ),
        );
    }
    summary.list("libraries", "Libraries", module.libraries.clone());
}
