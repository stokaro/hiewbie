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

/// A section of code and the offsets in it that relocations change. Their type
/// is one that no machine has.
#[derive(Clone, Copy)]
pub struct Section<'a> {
    pub name: &'a str,
    pub code: &'a [u8],
    pub relocated: &'a [u64],
}

/// A relocation against symbol `symbol`, counted from one. Without an addend
/// the instruction holds it.
#[derive(Clone, Copy)]
pub struct Relocation {
    /// Index in the list of sections.
    pub section: usize,
    pub site: u64,
    pub kind: u32,
    pub symbol: u32,
    pub addend: Option<i64>,
}

/// A symbol with the section number that the file stores: the first section of
/// the list has the number 1, and 0 means another file.
#[derive(Clone, Copy)]
pub struct Symbol<'a> {
    pub name: &'a [u8],
    pub kind: u8,
    pub other: u8,
    pub section: u16,
    pub value: u64,
}

const NO_SUCH_TYPE: u32 = 0xff;

pub fn elf_object(object: Object, sections: &[Section<'_>]) -> Vec<u8> {
    linked_object(object, sections, &[], &[])
}

/// An object file with symbols, whose relocations a linker can process.
pub fn linked_object(
    object: Object,
    sections: &[Section<'_>],
    relocations: &[Relocation],
    symbols: &[Symbol<'_>],
) -> Vec<u8> {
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
    // Name, type, flags, offset, size, link, information and entry size.
    let mut rows = vec![[0; 8]];
    for section in sections {
        let row = [
            names.len() as u64,
            1,
            6,
            body.len() as u64,
            section.code.len() as u64,
            0,
            0,
            0,
        ];
        names.extend(section.name.bytes().chain([0]));
        body.extend(section.code);
        rows.push(row);
    }
    let entries: Vec<Vec<Relocation>> = sections
        .iter()
        .enumerate()
        .map(|(index, section)| {
            let unknown = section.relocated.iter().map(|&site| Relocation {
                section: index,
                site,
                kind: NO_SUCH_TYPE,
                symbol: 0,
                addend: None,
            });
            let own = relocations.iter().filter(|entry| entry.section == index);
            unknown.chain(own.copied()).collect()
        })
        .collect();
    let tables = entries.iter().filter(|entries| !entries.is_empty()).count();
    let symbol_table = (rows.len() + tables) as u64;
    for (index, (section, entries)) in sections.iter().zip(&entries).enumerate() {
        if entries.is_empty() {
            continue;
        }
        let start = body.len() as u64;
        let explicit = entries.iter().any(|entry| entry.addend.is_some());
        for entry in entries {
            put(&mut body, long, entry.site);
            let (symbol, kind) = (u64::from(entry.symbol), u64::from(entry.kind));
            match (wide, machine) {
                // A 64-bit MIPS file stores four bytes in place of the type.
                (true, 8) => {
                    put(&mut body, 4, symbol);
                    body.extend(entry.kind.to_be_bytes());
                }
                (true, _) => put(&mut body, 8, symbol << 32 | kind),
                (false, _) => put(&mut body, 4, symbol << 8 | kind),
            }
            if explicit {
                put(&mut body, long, entry.addend.unwrap_or_default() as u64);
            }
        }
        let (kind, name) = if explicit { (4, ".rela") } else { (9, ".rel") };
        let row = [
            names.len() as u64,
            kind,
            0,
            start,
            body.len() as u64 - start,
            if symbols.is_empty() { 0 } else { symbol_table },
            index as u64 + 1,
            (if explicit { 3 } else { 2 }) * long as u64,
        ];
        names.extend(format!("{name}{}\0", section.name).bytes());
        rows.push(row);
    }
    if !symbols.is_empty() {
        let start = body.len() as u64;
        let size = if wide { 24 } else { 16 };
        body.resize(body.len() + size, 0);
        for symbol in symbols {
            put(&mut body, 4, names.len() as u64);
            if !wide {
                put(&mut body, 4, symbol.value);
                put(&mut body, 4, 0);
            }
            body.extend([symbol.kind, symbol.other]);
            put(&mut body, 2, symbol.section.into());
            if wide {
                put(&mut body, 8, symbol.value);
                put(&mut body, 8, 0);
            }
            names.extend(symbol.name);
            names.push(0);
        }
        let size = size as u64;
        let length = body.len() as u64 - start;
        let name = names.len() as u64;
        rows.push([name, 2, 0, start, length, symbol_table + 1, 1, size]);
        names.extend(b".symtab\0");
    }
    let table_name = names.len() as u64;
    names.extend(b".strtab\0");
    let strings = (body.len() as u64, names.len() as u64);
    rows.push([table_name, 3, 0, strings.0, strings.1, 0, 0, 0]);
    body.extend(names);
    body.resize(body.len().next_multiple_of(8), 0);
    let table = body.len() as u64;
    let count = rows.len() as u64;
    for [name, kind, flags, offset, size, link, info, entry] in rows {
        put(&mut body, 4, name);
        put(&mut body, 4, kind);
        for value in [flags, 0, offset, size] {
            put(&mut body, long, value);
        }
        put(&mut body, 4, link);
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
