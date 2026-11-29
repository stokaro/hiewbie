//! Original ELF records and independent RFC 1950 / RFC 8878 stored blocks.

pub const DATA: usize = 0x180;
pub const NAMES: usize = 0x240;
pub const STRINGS: usize = 0x320;
pub const SYMBOLS: usize = 0x3a0;
pub const REL: usize = 0x4a0;
pub const SECTIONS: usize = 0x600;
pub const BYTES: &[u8] = b"ELF DATA\x11\x22\x33\x44 Section-offset bytes from a decoded view";

pub fn put(bytes: &mut [u8], at: usize, len: usize, value: u64, big: bool) {
    let word = if big {
        value.to_be_bytes()
    } else {
        value.to_le_bytes()
    };
    bytes[at..at + len].copy_from_slice(if big { &word[8 - len..] } else { &word[..len] });
}

/// RFC 1950 wrapper with a single uncompressed final DEFLATE block.
pub fn zlib(data: &[u8]) -> Vec<u8> {
    let len = u16::try_from(data.len()).unwrap();
    let mut output = vec![0x78, 0x01, 0x01];
    output.extend_from_slice(&len.to_le_bytes());
    output.extend_from_slice(&(!len).to_le_bytes());
    output.extend_from_slice(data);
    let (low, high) = data.iter().fold((1_u32, 0_u32), |(low, high), byte| {
        let low = (low + u32::from(*byte)) % 65_521;
        (low, (high + low) % 65_521)
    });
    output.extend_from_slice(&((high << 16) | low).to_be_bytes());
    output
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
