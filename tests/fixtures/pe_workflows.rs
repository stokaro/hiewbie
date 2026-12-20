//! Generate paired PE32 and PE32+ fixtures for the four H21 table workflows
//! and the #889 header edits, machine names and #1093 summary keys.

#[path = "pe_directories.rs"]
#[allow(
    dead_code,
    reason = "The shared fixture module supplies other PE scenarios"
)]
mod directories;
#[path = "pe_header_edits.rs"]
mod header_edits;
#[path = "pe_loader.rs"]
mod loader;
mod pe_workflow_image;
use loader::{dword, rva};
use pe_workflow_image::fixture;

fn exports_sort_sample(bits: u8, machine: u16, named_forwarder: bool) -> Vec<u8> {
    let mut bytes = fixture(bits, machine);
    loader::add_export_order_case(&mut bytes, bits, 0xb00, named_forwarder);
    bytes
}

fn imports_sort_sample(bits: u8, machine: u16) -> Vec<u8> {
    let mut bytes = fixture(bits, machine);
    let directory = 0x98 + if bits == 64 { 112 } else { 96 };
    dword(&mut bytes, directory + 12, 60);
    for (field, target) in [
        (0xa14, 0xac0),
        (0xa20, 0xab0),
        (0xa24, 0xae0),
        (0xac0, 0xad0),
        (0xae0, 0xad0),
    ] {
        dword(&mut bytes, field, rva(target));
    }
    bytes[0xab0..0xab8].copy_from_slice(b"alp.dll\0");
    bytes[0xad2..0xadb].copy_from_slice(b"aardvark\0");
    bytes
}

fn imports_reference_sample(bits: u8, machine: u16, leading_load: bool) -> Vec<u8> {
    let mut bytes = imports_sort_sample(bits, machine);
    // Keep the delayed slot's call at 0x240 between two different ordinary slots.
    // The later jump gives the first slot a second reference for continuation.
    let load = leading_load.then_some((0x210, 0xae0, [0x8b, 0x05]));
    for (at, slot, opcode) in [
        (0x224, 0xae0, [0xff, 0x15]),
        (0x264, 0xa60, [0xff, 0x15]),
        (0x280, 0xae0, [0xff, 0x25]),
    ]
    .into_iter()
    .chain(load)
    {
        bytes[at..at + 2].copy_from_slice(&opcode);
        let operand = if bits == 64 {
            (slot - at - 6) as u32
        } else {
            loader::BASE as u32 + rva(slot)
        };
        dword(&mut bytes, at + 2, operand);
    }
    dword(&mut bytes, 0x98 + 16, rva(0x264));
    bytes
}

fn main() -> std::io::Result<()> {
    let output = std::env::args_os()
        .nth(1)
        .ok_or_else(|| std::io::Error::other("usage: pe_workflows OUTPUT_DIRECTORY"))?;
    let output = std::path::PathBuf::from(output);
    std::fs::create_dir_all(&output)?;
    for (bits, machine) in [(32, 0x14c), (64, 0x8664)] {
        for (case, bytes) in directories::summary_tables(bits) {
            std::fs::write(output.join(format!("summary-{case}-{bits}.exe")), bytes)?;
        }
        std::fs::write(
            output.join(format!("coverage-{bits}.exe")),
            fixture(bits, machine),
        )?;
        std::fs::write(
            output.join(format!("resource-store-{bits}.exe")),
            directories::resource_store_sample(machine),
        )?;
        std::fs::write(
            output.join(format!("exports-sort-{bits}.exe")),
            exports_sort_sample(bits, machine, false),
        )?;
        std::fs::write(
            output.join(format!("exports-named-{bits}.exe")),
            exports_sort_sample(bits, machine, true),
        )?;
        std::fs::write(
            output.join(format!("exports-unavailable-{bits}.exe")),
            loader::with_unterminated_forwarder(bits),
        )?;
        std::fs::write(
            output.join(format!("imports-sort-{bits}.exe")),
            imports_sort_sample(bits, machine),
        )?;
        std::fs::write(
            output.join(format!("imports-refany-{bits}.exe")),
            imports_reference_sample(bits, machine, false),
        )?;
        std::fs::write(
            output.join(format!("imports-refany-mov-{bits}.exe")),
            imports_reference_sample(bits, machine, true),
        )?;
    }
    for (name, bytes) in header_edits::files() {
        std::fs::write(output.join(name), bytes)?;
    }
    Ok(())
}
