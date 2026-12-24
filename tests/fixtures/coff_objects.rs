//! Generated COFF object files, in the ordinary form and in the `/bigobj` form
//! that MSVC, LLVM and binutils write for many sections.

/// A section. `data` may be empty for one like `.bss`, whose header holds a
/// size alone.
#[derive(Clone, Copy)]
pub struct CoffSection<'a> {
    pub name: &'a [u8],
    pub data: &'a [u8],
    pub size: u32,
    pub flags: u32,
    pub relocations: &'a [CoffRelocation],
}

/// The offset in the section, the symbol counted from zero, and the type.
pub type CoffRelocation = (u32, u32, u16);

#[derive(Clone, Copy)]
pub struct CoffSymbol<'a> {
    pub name: &'a [u8],
    pub value: u32,
    /// Counted from one. Zero means another file.
    pub section: i16,
    pub kind: u16,
    pub class: u8,
}

pub const CODE: u32 = 0x6050_0020;
pub const DATA: u32 = 0xc030_0040;
pub const ZERO_DATA: u32 = 0xc030_0080;

pub const fn code_section<'a>(
    name: &'a [u8],
    data: &'a [u8],
    relocations: &'a [CoffRelocation],
) -> CoffSection<'a> {
    CoffSection {
        name,
        data,
        size: data.len() as u32,
        flags: CODE,
        relocations,
    }
}

/// An external symbol. A function has the type 20h.
pub const fn external_symbol(name: &[u8], section: i16, value: u32) -> CoffSymbol<'_> {
    CoffSymbol {
        name,
        value,
        section,
        kind: 0x20,
        class: 2,
    }
}

/// Where the bytes of the first section start. The next ones follow without a
/// gap.
pub const fn first_section(big: bool, sections: usize) -> u64 {
    (if big { 56 } else { 20 }) + 40 * sections as u64
}

pub fn coff_object(
    machine: u16,
    big: bool,
    sections: &[CoffSection<'_>],
    symbols: &[CoffSymbol<'_>],
) -> Vec<u8> {
    let half = |image: &mut Vec<u8>, value: u16| image.extend(value.to_le_bytes());
    let word = |image: &mut Vec<u8>, value: u32| image.extend(value.to_le_bytes());
    let mut strings = vec![0; 4];
    let mut place = |name: &[u8]| {
        let at = strings.len() as u32;
        strings.extend(name);
        strings.push(0);
        at
    };
    let mut table = Vec::new();
    let mut body = Vec::new();
    let start = first_section(big, sections.len()) as u32;
    let data: usize = sections.iter().map(|section| section.data.len()).sum();
    let mut relocations = Vec::new();
    for section in sections {
        let name = if section.name.len() > 8 {
            format!("/{}", place(section.name)).into_bytes()
        } else {
            section.name.to_vec()
        };
        table.extend(&name);
        table.resize(table.len() + 8 - name.len(), 0);
        let pointer = |stored: bool, at: usize| if stored { start + at as u32 } else { 0 };
        let entries = section.relocations;
        for value in [
            0,
            0,
            section.size,
            pointer(!section.data.is_empty(), body.len()),
            pointer(!entries.is_empty(), data + relocations.len()),
            0,
        ] {
            word(&mut table, value);
        }
        half(&mut table, entries.len() as u16);
        half(&mut table, 0);
        word(&mut table, section.flags);
        body.extend(section.data);
        for &(site, symbol, kind) in entries {
            word(&mut relocations, site);
            word(&mut relocations, symbol);
            half(&mut relocations, kind);
        }
    }
    let mut entries = Vec::new();
    for symbol in symbols {
        if symbol.name.len() > 8 {
            word(&mut entries, 0);
            let at = place(symbol.name);
            word(&mut entries, at);
        } else {
            entries.extend(symbol.name);
            entries.resize(entries.len() + 8 - symbol.name.len(), 0);
        }
        word(&mut entries, symbol.value);
        if big {
            word(&mut entries, i32::from(symbol.section) as u32);
        } else {
            half(&mut entries, symbol.section as u16);
        }
        half(&mut entries, symbol.kind);
        entries.extend([symbol.class, 0]);
    }
    let size = strings.len() as u32;
    strings[..4].copy_from_slice(&size.to_le_bytes());
    let symbol_table = if symbols.is_empty() {
        0
    } else {
        start + (body.len() + relocations.len()) as u32
    };
    let mut image = Vec::new();
    if big {
        for value in [0, 0xffff, 2, machine] {
            half(&mut image, value);
        }
        word(&mut image, 0);
        image.extend([
            0xc7, 0xa1, 0xba, 0xd1, 0xee, 0xba, 0xa9, 0x4b, 0xaf, 0x20, 0xfa, 0xf6, 0x6a, 0xa4,
            0xdc, 0xb8,
        ]);
        for value in [0, 0, 0, 0, sections.len() as u32] {
            word(&mut image, value);
        }
    } else {
        half(&mut image, machine);
        half(&mut image, sections.len() as u16);
        word(&mut image, 0);
    }
    word(&mut image, symbol_table);
    word(&mut image, symbols.len() as u32);
    if !big {
        word(&mut image, 0);
    }
    for part in [table, body, relocations] {
        image.extend(part);
    }
    if !symbols.is_empty() {
        image.extend(entries);
        image.extend(strings);
    }
    image
}
