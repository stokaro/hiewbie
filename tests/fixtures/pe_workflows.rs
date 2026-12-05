//! Generate paired PE32 and PE32+ fixtures for the four H21 table workflows.

#[path = "pe_directories.rs"]
#[allow(
    dead_code,
    reason = "The shared fixture module supplies other PE scenarios"
)]
mod directories;
#[path = "pe_loader.rs"]
mod loader;
use loader::{dword, rva, word};

fn fixture(bits: u8, machine: u16) -> Vec<u8> {
    let mut bytes = loader::image(bits, false);
    bytes.resize(0x1320, 0);
    let table = 0x98 + if bits == 64 { 112 } else { 96 };
    let section = table + 16 * 8;
    dword(&mut bytes, section + 8, 0x1000);
    dword(&mut bytes, section + 16, 0x1000);
    for (index, address, length) in [
        (0, rva(0xb00), 0x100),
        (1, rva(0xa00), 40),
        (2, rva(0xc00), 0xa0),
        (4, 0x1300, 16),
        (8, rva(0x240), 0),
        (12, rva(0xa60), u32::from(bits / 4)),
    ] {
        dword(&mut bytes, table + index * 8, address);
        dword(&mut bytes, table + index * 8 + 4, length);
    }
    for (field, at) in [
        (0xa00, 0xa40),
        (0xa0c, 0xa80),
        (0xa10, 0xa60),
        (0xa40, 0xaa0),
        (0xa60, 0xaa0),
    ] {
        dword(&mut bytes, field, rva(at));
    }
    bytes[0xa80..0xa89].copy_from_slice(b"demo.dll\0");
    bytes[0xaa2..0xaab].copy_from_slice(b"external\0");
    for (field, value) in [
        (0xb0c, rva(0xb80)),
        (0xb10, 1),
        (0xb14, 2),
        (0xb18, 1),
        (0xb1c, rva(0xb40)),
        (0xb20, rva(0xb50)),
        (0xb24, rva(0xb58)),
        (0xb40, rva(0x240)),
        (0xb44, rva(0xb90)),
        (0xb50, rva(0xb60)),
    ] {
        dword(&mut bytes, field, value);
    }
    bytes[0xb60..0xb6d].copy_from_slice(b"entry_symbol\0");
    bytes[0xb80..0xb87].copy_from_slice(b"sample\0");
    bytes[0xb90..0xb9e].copy_from_slice(b"other.forward\0");
    bytes[0xc00..0xca0].copy_from_slice(&directories::sample(machine)[0x300..0x3a0]);
    dword(&mut bytes, 0xc60, rva(0xd00));
    dword(&mut bytes, 0xc70, rva(0xd04));
    bytes[0xd00..0xd06].copy_from_slice(b"DATAAB");
    bytes[0x12f0..0x12f7].copy_from_slice(b"overlay");
    dword(&mut bytes, 0x1300, 12);
    word(&mut bytes, 0x1304, 0x200);
    word(&mut bytes, 0x1306, 2);
    bytes[0x1308..0x130c].copy_from_slice(b"CERT");
    bytes
}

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
    Ok(())
}
