//! Generated Mach-O object files.

/// A Mach-O object file for x86-64 or AArch64 with the sections `__text` at
/// address 0 and `__other` behind it. The relocations are pairs of words, and
/// the symbols have a name, a type, a section and a value.
#[allow(dead_code, reason = "each user of the file has one of the builders")]
pub fn macho_object(
    machine: u32,
    sections: [&[u8]; 2],
    relocations: [&[[u32; 2]]; 2],
    symbols: &[(&[u8], u8, u8, u64)],
) -> Vec<u8> {
    const COMMANDS: usize = 72 + 2 * 80 + 24;
    let word = |image: &mut Vec<u8>, value: u32| image.extend(value.to_le_bytes());
    let long = |image: &mut Vec<u8>, value: u64| image.extend(value.to_le_bytes());
    let code = 32 + COMMANDS;
    let size = sections[0].len() + sections[1].len();
    let table = (code + size).next_multiple_of(8);
    let counts = relocations.map(<[_]>::len);
    let symbol_table = table + 8 * (counts[0] + counts[1]);
    let strings = symbol_table + 16 * symbols.len();
    let mut text = vec![0];
    let mut image = Vec::new();
    for value in [0xfeed_facf, machine, 0, 1, 2, COMMANDS as u32, 0, 0] {
        word(&mut image, value);
    }
    word(&mut image, 0x19);
    word(&mut image, 72 + 2 * 80);
    image.resize(image.len() + 16, 0);
    for value in [0, size, code, size] {
        long(&mut image, value as u64);
    }
    for value in [7, 7, 2, 0] {
        word(&mut image, value);
    }
    let mut address = 0;
    for (index, name) in ["__text", "__other"].into_iter().enumerate() {
        for name in [name, "__TEXT"] {
            image.extend(name.bytes());
            image.resize(image.len() + 16 - name.len(), 0);
        }
        long(&mut image, address as u64);
        long(&mut image, sections[index].len() as u64);
        let entries = table + 8 * if index == 0 { 0 } else { counts[0] };
        for value in [code + address, 0, entries, counts[index]] {
            word(&mut image, value as u32);
        }
        for value in [0x8000_0400, 0, 0, 0] {
            word(&mut image, value);
        }
        address += sections[index].len();
    }
    let symbols_at = image.len();
    image.resize(symbols_at + 24, 0);
    image.extend(sections.concat());
    image.resize(table, 0);
    for value in relocations.concat().concat() {
        word(&mut image, value);
    }
    for &(name, kind, section, value) in symbols {
        word(&mut image, text.len() as u32);
        image.extend([kind, section, 0, 0]);
        long(&mut image, value);
        text.extend(name);
        text.push(0);
    }
    let descriptor = [2, 24, symbol_table, symbols.len(), strings, text.len()];
    for (index, value) in descriptor.into_iter().enumerate() {
        let at = symbols_at + 4 * index;
        image[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
    }
    image.extend(text);
    image
}

/// Where the code of [`macho32_object`] starts.
#[allow(dead_code, reason = "each user of the file has one of the builders")]
pub const MACHO32_CODE: u64 = 28 + 56 + 68 + 24;

/// A 32-bit Mach-O object in either byte order with one section at address 0.
/// A symbol has a name, a type, a section and a value.
#[allow(dead_code, reason = "each user of the file has one of the builders")]
pub fn macho32_object(
    machine: u32,
    big: bool,
    code: &[u8],
    relocations: &[[u32; 2]],
    symbols: &[(&[u8], u8, u8, u32)],
) -> Vec<u8> {
    let words = |image: &mut Vec<u8>, values: &[u32]| {
        for value in values {
            image.extend(if big {
                value.to_be_bytes()
            } else {
                value.to_le_bytes()
            });
        }
    };
    let start = MACHO32_CODE as u32;
    let size = code.len() as u32;
    let table = start + size;
    let symbol_table = table + 8 * relocations.len() as u32;
    let strings = symbol_table + 12 * symbols.len() as u32;
    let mut text = vec![0];
    let mut entries = Vec::new();
    for &(name, kind, section, value) in symbols {
        words(&mut entries, &[text.len() as u32]);
        entries.extend([kind, section, 0, 0]);
        words(&mut entries, &[value]);
        text.extend(name);
        text.push(0);
    }
    let mut image = Vec::new();
    words(&mut image, &[0xfeed_face, machine, 0, 1, 2, start - 28, 0]);
    words(&mut image, &[1, 56 + 68]);
    image.extend([0; 16]);
    words(&mut image, &[0, size, start, size, 7, 7, 1, 0]);
    image.extend(b"__text\0\0\0\0\0\0\0\0\0\0__TEXT\0\0\0\0\0\0\0\0\0\0");
    let count = relocations.len() as u32;
    words(
        &mut image,
        &[0, size, start, 0, table, count, 0x8000_0400, 0, 0],
    );
    let (count, length) = (symbols.len() as u32, text.len() as u32);
    words(&mut image, &[2, 24, symbol_table, count, strings, length]);
    image.extend(code);
    words(&mut image, &relocations.concat());
    image.extend(entries);
    image.extend(text);
    image
}
