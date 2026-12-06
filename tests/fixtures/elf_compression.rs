//! Original ELF records and independent RFC 1950 / RFC 8878 stored blocks.

pub const DATA: usize = 0x180;
pub const NAMES: usize = 0x240;
pub const STRINGS: usize = 0x320;
pub const SYMBOLS: usize = 0x3a0;
pub const REL: usize = 0x4a0;
#[allow(dead_code)]
pub const EXTENDED: usize = 0x540;
pub const SECTIONS: usize = 0x600;
#[allow(dead_code)]
pub const LARGE_NAMES: usize = 0x1000;
const READ_STEP_BYTES: usize = 64 * 1024;
pub const BYTES: &[u8] = b"ELF DATA\x11\x22\x33\x44 Section-offset bytes from a decoded view";

pub fn put(bytes: &mut [u8], at: usize, len: usize, value: u64, big: bool) {
    let word = if big {
        value.to_be_bytes()
    } else {
        value.to_le_bytes()
    };
    bytes[at..at + len].copy_from_slice(if big { &word[8 - len..] } else { &word[..len] });
}

/// RFC 1950 wrapper with bounded uncompressed DEFLATE blocks.
pub fn zlib(data: &[u8]) -> Vec<u8> {
    let mut output = vec![0x78, 0x01];
    if data.is_empty() {
        output.extend_from_slice(&[1, 0, 0, 0xff, 0xff]);
    }
    for (index, chunk) in data.chunks(usize::from(u16::MAX)).enumerate() {
        let final_block = (index + 1) * usize::from(u16::MAX) >= data.len();
        output.push(u8::from(final_block));
        let len = chunk.len() as u16;
        output.extend_from_slice(&len.to_le_bytes());
        output.extend_from_slice(&(!len).to_le_bytes());
        output.extend_from_slice(chunk);
    }
    let (low, high) = data.iter().fold((1_u32, 0_u32), |(low, high), byte| {
        let low = (low + u32::from(*byte)) % 65_521;
        (low, (high + low) % 65_521)
    });
    output.extend_from_slice(&((high << 16) | low).to_be_bytes());
    output
}

/// Move the compressed section-name table to a payload that needs three
/// bounded reads before any decoded table can be published.
#[allow(dead_code)]
pub fn elf_with_multistep_names() -> Vec<u8> {
    let mut bytes = elf(64, false, Encoding::Zlib, true);
    let mut names = b"\0.debug_info_\0.shstrtab\0.strtab\0.symtab\0.rel.debug_info\0".to_vec();
    names.resize(2 * READ_STEP_BYTES + 17, b'x');
    let header = header_len(64, Encoding::Zlib);
    let payload = zlib(&names);
    bytes.resize(LARGE_NAMES + header + payload.len(), 0);
    put(&mut bytes, LARGE_NAMES, 4, 1, false);
    put(&mut bytes, LARGE_NAMES + 8, 8, names.len() as u64, false);
    put(&mut bytes, LARGE_NAMES + 16, 8, 1, false);
    bytes[LARGE_NAMES + header..LARGE_NAMES + header + payload.len()].copy_from_slice(&payload);
    let names_header = section(64, 2);
    put(&mut bytes, names_header + 24, 8, LARGE_NAMES as u64, false);
    put(
        &mut bytes,
        names_header + 32,
        8,
        (header + payload.len()) as u64,
        false,
    );
    bytes
}

/// RFC 8878 single-segment frame with one raw final block.
pub fn zstd(data: &[u8]) -> Vec<u8> {
    let len = u8::try_from(data.len()).unwrap();
    let mut output = vec![0x28, 0xb5, 0x2f, 0xfd, 0x20, len];
    output.extend_from_slice(&(u32::from(len) << 3 | 1).to_le_bytes()[..3]);
    output.extend_from_slice(data);
    output
}

#[derive(Clone, Copy)]
pub enum Encoding {
    Zlib,
    Zstd,
    Gnu,
}

pub fn header_len(bits: u8, encoding: Encoding) -> usize {
    if bits == 32 || matches!(encoding, Encoding::Gnu) {
        12
    } else {
        24
    }
}

pub fn section(bits: u8, index: usize) -> usize {
    SECTIONS + index * if bits == 64 { 64 } else { 40 }
}

fn blob(
    bytes: &mut [u8],
    at: usize,
    bits: u8,
    big: bool,
    encoding: Encoding,
    data: &[u8],
) -> usize {
    let header = header_len(bits, encoding);
    let payload = match encoding {
        Encoding::Zlib | Encoding::Gnu => zlib(data),
        Encoding::Zstd => zstd(data),
    };
    if matches!(encoding, Encoding::Gnu) {
        bytes[at..at + 4].copy_from_slice(b"ZLIB");
        put(bytes, at + 4, 8, data.len() as u64, true);
    } else {
        let num = if matches!(encoding, Encoding::Zlib) {
            1
        } else {
            2
        };
        put(bytes, at, 4, num, big);
        let word = usize::from(bits / 8);
        put(bytes, at + word, word, data.len() as u64, big);
        put(bytes, at + 2 * word, word, 1, big);
    }
    bytes[at + header..at + header + payload.len()].copy_from_slice(&payload);
    header + payload.len()
}

pub fn elf(bits: u8, big: bool, encoding: Encoding, metadata: bool) -> Vec<u8> {
    let mut bytes = vec![0; 0x880];
    let word = usize::from(bits / 8);
    let width = if bits == 64 { 64 } else { 40 };
    let header = if bits == 64 { 64 } else { 52 };
    let section_count = if metadata { 6 } else { 3 };
    bytes[..7].copy_from_slice(&[
        0x7f,
        b'E',
        b'L',
        b'F',
        if bits == 64 { 2 } else { 1 },
        if big { 2 } else { 1 },
        1,
    ]);
    put(&mut bytes, 16, 2, 1, big);
    put(&mut bytes, 18, 2, if bits == 64 { 62 } else { 3 }, big);
    put(&mut bytes, 20, 4, 1, big);
    put(&mut bytes, 24 + 2 * word, word, SECTIONS as u64, big);
    put(&mut bytes, header - 12, 2, header as u64, big);
    put(&mut bytes, header - 6, 2, width as u64, big);
    put(&mut bytes, header - 4, 2, section_count, big);
    put(&mut bytes, header - 2, 2, 2, big);

    let names = if matches!(encoding, Encoding::Gnu) {
        b"\0.zdebug_info\0.shstrtab\0.strtab\0.symtab\0.rel.debug_info\0".as_slice()
    } else {
        b"\0.debug_info_\0.shstrtab\0.strtab\0.symtab\0.rel.debug_info\0".as_slice()
    };
    let name_positions: Vec<_> = names
        .split_inclusive(|&b| b == 0)
        .scan(0_usize, |at, row| {
            let start = *at;
            *at += row.len();
            Some(start as u64)
        })
        .collect();
    let first_len = blob(&mut bytes, DATA, bits, big, encoding, BYTES);
    let names_len = if metadata {
        blob(&mut bytes, NAMES, bits, big, Encoding::Zlib, names)
    } else {
        bytes[NAMES..NAMES + names.len()].copy_from_slice(names);
        names.len()
    };
    let compressed = 0x800;
    let mut rows = vec![
        (
            1,
            if matches!(encoding, Encoding::Gnu) {
                0
            } else {
                compressed | 2
            },
            DATA,
            first_len,
            0,
            0,
            0,
        ),
        (
            3,
            if metadata { compressed } else { 0 },
            NAMES,
            names_len,
            0,
            0,
            0,
        ),
    ];
    if metadata {
        let strings_len = blob(
            &mut bytes,
            STRINGS,
            bits,
            big,
            Encoding::Zstd,
            b"\0sample\0",
        );
        let sym_width = if bits == 64 { 24 } else { 16 };
        let mut symbols = vec![0; 2 * sym_width];
        put(&mut symbols, sym_width, 4, 1, big);
        if bits == 64 {
            symbols[sym_width + 4] = 0x11;
            put(&mut symbols, sym_width + 6, 2, 1, big);
            put(&mut symbols, sym_width + 8, 8, 8, big);
            put(&mut symbols, sym_width + 16, 8, 4, big);
        } else {
            put(&mut symbols, sym_width + 4, 4, 8, big);
            put(&mut symbols, sym_width + 8, 4, 4, big);
            symbols[sym_width + 12] = 0x11;
            put(&mut symbols, sym_width + 14, 2, 1, big);
        }
        let symbols_len = blob(&mut bytes, SYMBOLS, bits, big, Encoding::Zlib, &symbols);
        let mut relocation = vec![0; 2 * word];
        put(&mut relocation, 0, word, 8, big);
        put(
            &mut relocation,
            word,
            word,
            if bits == 64 {
                (1 << 32) | 10
            } else {
                (1 << 8) | 1
            },
            big,
        );
        let rel_len = blob(&mut bytes, REL, bits, big, Encoding::Zstd, &relocation);
        rows.extend([
            (3, compressed, STRINGS, strings_len, 0, 0, 0),
            (2, compressed, SYMBOLS, symbols_len, 3, 1, sym_width),
            (9, compressed, REL, rel_len, 4, 1, 2 * word),
        ]);
    }
    for (index, (kind, flags, offset, len, link, info, stride)) in rows.into_iter().enumerate() {
        let at = section(bits, index + 1);
        put(&mut bytes, at, 4, name_positions[index + 1], big);
        put(&mut bytes, at + 4, 4, kind, big);
        put(&mut bytes, at + 8, word, flags, big);
        put(&mut bytes, at + 8 + 2 * word, word, offset as u64, big);
        put(&mut bytes, at + 8 + 3 * word, word, len as u64, big);
        let link_at = at + if bits == 64 { 40 } else { 24 };
        put(&mut bytes, link_at, 4, link, big);
        put(&mut bytes, link_at + 4, 4, info, big);
        put(&mut bytes, link_at + 8, word, 1, big);
        put(&mut bytes, link_at + 8 + word, word, stride as u64, big);
    }
    bytes
}

/// Add a compressed `SHT_SYMTAB_SHNDX` table and make the non-null symbol use it.
#[allow(dead_code)]
pub fn elf_with_extended_symbol_index(bits: u8, big: bool) -> Vec<u8> {
    let mut bytes = elf(bits, big, Encoding::Zlib, true);
    let word = usize::from(bits / 8);
    let header = if bits == 64 { 64 } else { 52 };
    let sym_width = if bits == 64 { 24 } else { 16 };
    let section_count = 0xff01_usize;
    let section_width = if bits == 64 { 64 } else { 40 };
    bytes.resize(SECTIONS + section_count * section_width, 0);

    let mut symbols = vec![0; 2 * sym_width];
    put(&mut symbols, sym_width, 4, 1, big);
    if bits == 64 {
        symbols[sym_width + 4] = 0x11;
        put(&mut symbols, sym_width + 6, 2, 0xffff, big);
        put(&mut symbols, sym_width + 8, 8, 8, big);
        put(&mut symbols, sym_width + 16, 8, 4, big);
    } else {
        put(&mut symbols, sym_width + 4, 4, 8, big);
        put(&mut symbols, sym_width + 8, 4, 4, big);
        symbols[sym_width + 12] = 0x11;
        put(&mut symbols, sym_width + 14, 2, 0xffff, big);
    }
    let symbols_len = blob(&mut bytes, SYMBOLS, bits, big, Encoding::Zlib, &symbols);
    let symbol_header = section(bits, 4);
    put(
        &mut bytes,
        symbol_header + 8 + 3 * word,
        word,
        symbols_len as u64,
        big,
    );

    let mut indices = vec![0; 8];
    put(&mut indices, 4, 4, 0xff00, big);
    let indices_len = blob(&mut bytes, EXTENDED, bits, big, Encoding::Zstd, &indices);
    // ELF extended numbering stores the real section count and name-table
    // index in section zero. This also makes 0xff00 a valid extended symbol
    // section index rather than a reserved pseudo-index.
    put(&mut bytes, header - 4, 2, 0, big);
    put(&mut bytes, header - 2, 2, 0xffff, big);
    let zero = section(bits, 0);
    put(
        &mut bytes,
        zero + 8 + 3 * word,
        word,
        section_count as u64,
        big,
    );
    let zero_link = zero + if bits == 64 { 40 } else { 24 };
    put(&mut bytes, zero_link, 4, 2, big);
    let at = section(bits, 6);
    put(&mut bytes, at + 4, 4, 18, big);
    put(&mut bytes, at + 8, word, 0x800, big);
    put(&mut bytes, at + 8 + 2 * word, word, EXTENDED as u64, big);
    put(&mut bytes, at + 8 + 3 * word, word, indices_len as u64, big);
    let link_at = at + if bits == 64 { 40 } else { 24 };
    put(&mut bytes, link_at, 4, 4, big);
    put(&mut bytes, link_at + 8, word, 4, big);
    put(&mut bytes, link_at + 8 + word, word, 4, big);
    bytes
}
