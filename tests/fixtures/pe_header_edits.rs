//! Generate the PE images for the #889 header and section table edits.
//!
//! `sections-32.exe` and `sections-64.exe` hold three sections, nonzero
//! COFF, DLL and section flags, and zeroed header space for more section
//! headers.
//! `machine-*.exe` reuse the PE32 or PE32+ layout with another COFF machine.

#![allow(dead_code)]

pub const PE: usize = 0x80;
pub const OPTIONAL: usize = PE + 24;
pub const HEADERS: u32 = 0x400;
pub const FILE_ALIGNMENT: u32 = 0x200;
pub const SECTION_ALIGNMENT: u32 = 0x1000;
pub const FILE_LEN: usize = 0xa00;

/// Name, virtual size, RVA, raw size, raw offset and flags of a section.
pub type Section = (&'static [u8], u32, u32, u32, u32, u32);

pub const SECTIONS: [Section; 3] = [
    (b".text", 0x180, 0x1000, 0x200, 0x400, 0x6000_0020),
    (b".data", 0x84, 0x2000, 0x200, 0x600, 0xc000_0040),
    (b".rsrc", 0x40, 0x3000, 0x200, 0x800, 0x4000_0040),
];

pub fn section_table(bits: u8) -> usize {
    OPTIONAL + if bits == 64 { 240 } else { 224 }
}

/// A PE32 (`bits` 32) or PE32+ (`bits` 64) image for `machine`.
pub fn image(bits: u8, machine: u16) -> Vec<u8> {
    let wide = bits == 64;
    let mut bytes = vec![0; FILE_LEN];
    bytes[..2].copy_from_slice(b"MZ");
    dword(&mut bytes, 0x3c, PE as u32);
    bytes[PE..PE + 4].copy_from_slice(b"PE\0\0");
    word(&mut bytes, PE + 4, machine);
    word(&mut bytes, PE + 6, SECTIONS.len() as u16);
    dword(&mut bytes, PE + 8, 0x5f5e_1000);
    word(&mut bytes, PE + 20, if wide { 240 } else { 224 });
    // Executable, line numbers stripped, large address aware and 32-bit.
    word(&mut bytes, PE + 22, if wide { 0x0022 } else { 0x0103 });
    word(&mut bytes, OPTIONAL, if wide { 0x20b } else { 0x10b });
    bytes[OPTIONAL + 2] = 14;
    bytes[OPTIONAL + 3] = 20;
    dword(&mut bytes, OPTIONAL + 4, 0x200);
    dword(&mut bytes, OPTIONAL + 8, 0x400);
    dword(&mut bytes, OPTIONAL + 16, 0x1010);
    dword(&mut bytes, OPTIONAL + 20, 0x1000);
    if wide {
        qword(&mut bytes, OPTIONAL + 24, 0x1_4000_0000);
    } else {
        dword(&mut bytes, OPTIONAL + 24, 0x2000);
        dword(&mut bytes, OPTIONAL + 28, 0x40_0000);
    }
    dword(&mut bytes, OPTIONAL + 32, SECTION_ALIGNMENT);
    dword(&mut bytes, OPTIONAL + 36, FILE_ALIGNMENT);
    word(&mut bytes, OPTIONAL + 40, 6);
    word(&mut bytes, OPTIONAL + 48, 6);
    dword(&mut bytes, OPTIONAL + 56, 0x4000);
    dword(&mut bytes, OPTIONAL + 60, HEADERS);
    word(&mut bytes, OPTIONAL + 68, 3);
    // Dynamic base, NX compatible and terminal server aware.
    word(&mut bytes, OPTIONAL + 70, 0x8140);
    let sizes = OPTIONAL + 72;
    let width = if wide { 8 } else { 4 };
    for (index, value) in [0x10_0000_u64, 0x1000, 0x10_0000, 0x1000]
        .into_iter()
        .enumerate()
    {
        let at = sizes + index * width;
        bytes[at..at + width].copy_from_slice(&value.to_le_bytes()[..width]);
    }
    let count = sizes + 4 * width + 4;
    dword(&mut bytes, count, 16);
    let table = section_table(bits);
    for (index, (name, virtual_size, rva, raw_size, raw_offset, flags)) in
        SECTIONS.into_iter().enumerate()
    {
        let at = table + index * 40;
        bytes[at..at + name.len()].copy_from_slice(name);
        dword(&mut bytes, at + 8, virtual_size);
        dword(&mut bytes, at + 12, rva);
        dword(&mut bytes, at + 16, raw_size);
        dword(&mut bytes, at + 20, raw_offset);
        dword(&mut bytes, at + 36, flags);
    }
    bytes[0x400..0x580].fill(0x90);
    bytes[0x410] = 0xc3;
    bytes[0x600..0x604].copy_from_slice(b"DATA");
    bytes[0x800..0x804].copy_from_slice(b"RSRC");
    bytes
}

pub fn word(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

pub fn dword(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

pub fn qword(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

/// Every generated file name with its bytes.
pub fn files() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("sections-32.exe", image(32, 0x14c)),
        ("sections-64.exe", image(64, 0x8664)),
        ("machine-1c4.exe", image(32, 0x1c4)),
        ("machine-aa64.exe", image(64, 0xaa64)),
        ("machine-200.exe", image(64, 0x200)),
    ]
}

#[cfg(not(test))]
fn main() -> std::io::Result<()> {
    let output = std::env::args_os()
        .nth(1)
        .ok_or_else(|| std::io::Error::other("usage: pe_header_edits OUTPUT_DIRECTORY"))?;
    let output = std::path::PathBuf::from(output);
    std::fs::create_dir_all(&output)?;
    for (name, bytes) in files() {
        std::fs::write(output.join(name), bytes)?;
    }
    Ok(())
}
