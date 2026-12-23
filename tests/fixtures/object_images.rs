//! Generated relocatable ELF files: sections of code without segments, as a
//! compiler writes them.

/// Where the first section starts. The next ones follow without a gap.
pub const FIRST_SECTION: u64 = 0x40;

#[derive(Clone, Copy)]
pub struct Object {
    pub machine: u16,
    pub wide: bool,
    pub big: bool,
    pub flags: u32,
}

/// A section of code and the offsets in it that relocations change.
#[derive(Clone, Copy)]
pub struct Section<'a> {
    pub name: &'a str,
    pub code: &'a [u8],
    pub relocated: &'a [u64],
}

pub fn elf_object(object: Object, sections: &[Section<'_>]) -> Vec<u8> {
    let Object {
        machine,
        wide,
        big,
        flags,
    } = object;
    let put = |image: &mut Vec<u8>, size: usize, value: u64| {
        let bytes = value.to_le_bytes();
        if big {
            image.extend(bytes[..size].iter().rev());
        } else {
            image.extend(&bytes[..size]);
        }
    };
    let long = if wide { 8 } else { 4 };
    let mut names = vec![0];
    let mut body = vec![0; FIRST_SECTION as usize];
    // Name, type, flags, offset, size, information and entry size.
    let mut rows = vec![[0; 7]];
    for section in sections {
        let row = [
            names.len() as u64,
            1,
            6,
            body.len() as u64,
            section.code.len() as u64,
            0,
            0,
        ];
        names.extend(section.name.bytes().chain([0]));
        body.extend(section.code);
        rows.push(row);
    }
    for (index, section) in sections.iter().enumerate() {
        if section.relocated.is_empty() {
            continue;
        }
        let start = body.len() as u64;
        for &site in section.relocated {
            put(&mut body, long, site);
            put(&mut body, long, 0);
        }
        let row = [
            names.len() as u64,
            9,
            0,
            start,
            body.len() as u64 - start,
            index as u64 + 1,
            2 * long as u64,
        ];
        names.extend(format!(".rel{}\0", section.name).bytes());
        rows.push(row);
    }
    let table_name = names.len() as u64;
    names.extend(b".strtab\0");
    let strings = (body.len() as u64, names.len() as u64);
    rows.push([table_name, 3, 0, strings.0, strings.1, 0, 0]);
    body.extend(names);
    body.resize(body.len().next_multiple_of(8), 0);
    let table = body.len() as u64;
    let count = rows.len() as u64;
    for [name, kind, flags, offset, size, info, entry] in rows {
        put(&mut body, 4, name);
        put(&mut body, 4, kind);
        for value in [flags, 0, offset, size] {
            put(&mut body, long, value);
        }
        put(&mut body, 4, 0);
        put(&mut body, 4, info);
        put(&mut body, long, u64::from(kind != 0));
        put(&mut body, long, entry);
    }
    let class = 1 + u8::from(wide);
    let mut header = vec![0x7f, b'E', b'L', b'F', class, 1 + u8::from(big), 1];
    header.resize(16, 0);
    let (header_size, row_size) = if wide { (64, 64) } else { (52, 40) };
    put(&mut header, 2, 1);
    put(&mut header, 2, machine.into());
    put(&mut header, 4, 1);
    for value in [0, 0, table] {
        put(&mut header, long, value);
    }
    put(&mut header, 4, flags.into());
    for value in [header_size, 0, 0, row_size, count, count - 1] {
        put(&mut header, 2, value);
    }
    body[..header.len()].copy_from_slice(&header);
    body
}
