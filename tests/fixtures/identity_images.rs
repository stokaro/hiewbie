//! Generated images that carry the marks of their build: version strings,
//! PDB references, .NET headers, notes and link details.

#![allow(dead_code, reason = "shared fixtures")]

fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put(bytes: &mut [u8], at: usize, value: &[u8]) {
    bytes[at..at + value.len()].copy_from_slice(value);
}

/// The address of the `.rdata` section and its place in the file.
const DATA_RVA: u32 = 0x2000;
const DATA: usize = 0x600;
const DATA_SIZE: usize = 0x800;
/// The first byte after the sections.
pub const PE_END: usize = DATA + DATA_SIZE;

/// The place in the file of an RVA in `.rdata`.
fn data(rva: u32) -> usize {
    DATA + (rva - DATA_RVA) as usize
}

/// A Windows program with two imports, a PDB reference and a version
/// resource. The 32-bit image is a .NET assembly.
pub fn pe(bits: u8) -> Vec<u8> {
    let wide = bits == 64;
    let mut bytes = vec![0; PE_END];
    put(&mut bytes, 0, b"MZ");
    put16(&mut bytes, 0x18, 0x40);
    put32(&mut bytes, 0x3c, 0x80);
    put(&mut bytes, 0x80, b"PE\0\0");
    let optional = 0x98;
    let optional_size = if wide { 240 } else { 224 };
    put16(&mut bytes, 0x84, if wide { 0x8664 } else { 0x14c });
    put16(&mut bytes, 0x86, 2);
    put32(&mut bytes, 0x88, 1_700_000_000);
    put16(&mut bytes, 0x94, optional_size as u16);
    put16(&mut bytes, 0x96, 0x22);
    put16(&mut bytes, optional, if wide { 0x20b } else { 0x10b });
    put32(&mut bytes, optional + 16, 0x1000);
    if wide {
        put(&mut bytes, optional + 24, &0x1_4000_0000_u64.to_le_bytes());
    } else {
        put32(&mut bytes, optional + 28, 0x40_0000);
    }
    for (at, value) in [(32, 0x1000), (36, 0x200), (56, 0x3000), (60, 0x400)] {
        put32(&mut bytes, optional + at, value);
    }
    for (at, value) in [(40, 6), (48, 6), (50, 1), (68, 3)] {
        put16(&mut bytes, optional + at, value);
    }
    let directories = optional + if wide { 112 } else { 96 };
    put32(&mut bytes, directories - 4, 16);
    let sections = optional + optional_size;
    for (index, (name, rva, at, size, flags)) in [
        (&b".text"[..], 0x1000, 0x400, 0x200, 0x6000_0020),
        (
            b".rdata",
            DATA_RVA,
            DATA as u32,
            DATA_SIZE as u32,
            0x4000_0040,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let header = sections + index * 40;
        put(&mut bytes, header, name);
        for (field, value) in [(8, size), (12, rva), (16, size), (20, at), (36, flags)] {
            put32(&mut bytes, header + field, value);
        }
    }
    let directory = |bytes: &mut [u8], index: usize, rva: u32, size: u32| {
        put32(bytes, directories + index * 8, rva);
        put32(bytes, directories + index * 8 + 4, size);
    };

    // One library with a named and a numbered function.
    directory(&mut bytes, 1, DATA_RVA, 40);
    for (at, value) in [(0, 0x2040), (12, 0x2080), (16, 0x2060)] {
        put32(&mut bytes, DATA + at, value);
    }
    let width = if wide { 8 } else { 4 };
    for table in [0x2040, 0x2060] {
        put32(&mut bytes, data(table), 0x2090);
        put32(&mut bytes, data(table) + width, 7);
        bytes[data(table) + 2 * width - 1] = 0x80;
    }
    put(&mut bytes, data(0x2080), b"KERNEL32.dll\0");
    put(&mut bytes, data(0x2090), b"\0\0ExitProcess\0");

    directory(&mut bytes, 6, 0x20c0, 28);
    let path = b"C:\\build\\sample.pdb\0";
    let reference = 24 + path.len() as u32;
    for (at, value) in [
        (12, 2),
        (16, reference),
        (20, 0x2100),
        (24, data(0x2100) as u32),
    ] {
        put32(&mut bytes, data(0x20c0) + at, value);
    }
    put(&mut bytes, data(0x2100), b"RSDS");
    let guid: Vec<u8> = (1..=16).collect();
    put(&mut bytes, data(0x2104), &guid);
    put32(&mut bytes, data(0x2114), 3);
    put(&mut bytes, data(0x2118), path);

    // Type 16, name 1, language 409h.
    let version = version_resource();
    directory(&mut bytes, 2, 0x2200, 0x58 + version.len() as u32);
    for (level, (id, next)) in [(16, 0x8000_0018), (1, 0x8000_0030), (0x409, 0x48)]
        .into_iter()
        .enumerate()
    {
        let table = data(0x2200) + level * 0x18;
        put16(&mut bytes, table + 14, 1);
        put32(&mut bytes, table + 16, id);
        put32(&mut bytes, table + 20, next);
    }
    put32(&mut bytes, data(0x2248), 0x2258);
    put32(&mut bytes, data(0x224c), version.len() as u32);
    put(&mut bytes, data(0x2258), &version);

    if !wide {
        directory(&mut bytes, 14, 0x2700, 72);
        put32(&mut bytes, data(0x2700), 72);
        put16(&mut bytes, data(0x2704), 2);
        put16(&mut bytes, data(0x2706), 5);
        for (at, value) in [(8, 0x2760), (12, 0x20), (16, 9)] {
            put32(&mut bytes, data(0x2700) + at, value);
        }
        put(
            &mut bytes,
            data(0x2760),
            b"BSJB\x01\0\x01\0\0\0\0\0\x0c\0\0\0v4.0.30319\0\0",
        );
    }
    bytes
}

/// The same image with bytes after the sections and a certificate table.
pub fn signed_pe_with_overlay(bits: u8) -> Vec<u8> {
    let mut bytes = pe(bits);
    bytes.extend(b"installer data..");
    let certificates = bytes.len() as u32;
    bytes.extend(24_u32.to_le_bytes());
    bytes.extend([0, 2, 2, 0]);
    bytes.extend([0x30; 16]);
    let directory = 0x98 + if bits == 64 { 112 } else { 96 } + 4 * 8;
    put32(&mut bytes, directory, certificates);
    put32(&mut bytes, directory + 4, 24);
    bytes
}

/// A block of a version resource as resource compilers write it.
fn block(key: &str, value: &[u8], text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = vec![0; 6];
    bytes.extend(key.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    bytes.extend(value);
    for child in children {
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        bytes.extend(child);
    }
    let size = bytes.len() as u16;
    put16(&mut bytes, 0, size);
    put16(&mut bytes, 2, value.len() as u16 / if text { 2 } else { 1 });
    put16(&mut bytes, 4, u16::from(text));
    bytes
}

pub fn version_resource() -> Vec<u8> {
    let mut fixed = vec![0; 52];
    put32(&mut fixed, 0, 0xfeef_04bd);
    for (at, value) in [
        (8, 2),
        (10, 1),
        (12, 4),
        (14, 3),
        (16, 6),
        (18, 5),
        (20, 8),
        (22, 7),
    ] {
        put16(&mut fixed, at, value);
    }
    let strings: Vec<Vec<u8>> = [
        ("CompanyName", "Beispiel & Söhne"),
        ("FileDescription", "Sample program"),
        ("FileVersion", "1.2.3.4 (release)"),
        ("LegalCopyright", ""),
        ("OriginalFilename", "sample.exe"),
        ("ProductName", "Sample"),
    ]
    .into_iter()
    .map(|(key, value)| {
        let value: Vec<u8> = value
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        block(key, &value, true, &[])
    })
    .collect();
    let table = block("040904b0", &[], true, &strings);
    let translation = block("Translation", &[9, 4, 0xb0, 4], false, &[]);
    block(
        "VS_VERSION_INFO",
        &fixed,
        false,
        &[
            block("StringFileInfo", &[], true, &[table]),
            block("VarFileInfo", &[], true, &[translation]),
        ],
    )
}

/// A 64-bit ELF file. The default is a static program without sections.
#[derive(Clone, Copy, Default)]
pub struct Elf<'a> {
    pub big: bool,
    pub object: bool,
    pub shared: bool,
    pub interpreter: Option<&'a str>,
    /// Gives the file a dynamic table, even without libraries.
    pub libraries: Option<&'a [&'a str]>,
    /// Sets the flag that marks a position-independent program.
    pub pie: bool,
    /// Owner, type and content.
    pub notes: &'a [(&'a str, u32, &'a [u8])],
    pub sections: bool,
    pub debug_info: bool,
    pub symbols: bool,
}

impl Elf<'_> {
    fn half(&self, value: u16) -> [u8; 2] {
        if self.big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    }

    pub fn word(&self, value: u32) -> [u8; 4] {
        if self.big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    }

    fn long(&self, value: u64) -> [u8; 8] {
        if self.big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    }

    pub fn image(&self) -> Vec<u8> {
        const HEADER: usize = 64;
        const PROGRAM: usize = 56;
        let base: u64 = if self.shared { 0 } else { 0x40_0000 };
        let mut parts: Vec<(&str, u32, u32, Vec<u8>)> = Vec::new();
        if let Some(name) = self.interpreter {
            parts.push((".interp", 1, 3, [name.as_bytes(), b"\0"].concat()));
        }
        for (name, kind, content) in self.notes {
            let mut note = Vec::new();
            note.extend(self.word(name.len() as u32 + 1));
            note.extend(self.word(content.len() as u32));
            note.extend(self.word(*kind));
            note.extend([name.as_bytes(), b"\0"].concat());
            note.resize(note.len().next_multiple_of(4), 0);
            note.extend(*content);
            note.resize(note.len().next_multiple_of(4), 0);
            parts.push((".note", 7, 4, note));
        }
        let mut strings = vec![0];
        let mut tags: Vec<(u64, u64)> = Vec::new();
        for name in self.libraries.unwrap_or_default() {
            tags.push((1, strings.len() as u64));
            strings.extend(name.as_bytes());
            strings.push(0);
        }
        let count = if self.object {
            0
        } else {
            1 + parts.len() + usize::from(self.libraries.is_some())
        };
        let mut bytes = vec![0; HEADER + count * PROGRAM];
        let mut rows: Vec<(&str, u32, u32, u64, u64)> = Vec::new();
        let mut place = |bytes: &mut Vec<u8>, name, section, segment, content: &[u8]| {
            bytes.resize(bytes.len().next_multiple_of(8), 0);
            let at = bytes.len() as u64;
            bytes.extend(content);
            rows.push((name, section, segment, at, content.len() as u64));
            at
        };
        for (name, section, segment, content) in &parts {
            place(&mut bytes, name, *section, *segment, content);
        }
        if self.libraries.is_some() {
            let at = place(&mut bytes, ".dynstr", 3, 0, &strings);
            tags.extend([(5, base + at), (10, strings.len() as u64)]);
            if self.pie {
                tags.push((0x6fff_fffb, 0x0800_0000));
            }
            tags.push((0, 0));
            let table: Vec<u8> = tags
                .iter()
                .flat_map(|&(tag, value)| [self.long(tag), self.long(value)].concat())
                .collect();
            place(&mut bytes, ".dynamic", 6, 2, &table);
        }
        if self.debug_info {
            place(&mut bytes, ".debug_info", 1, 0, &[0; 16]);
        }
        if self.symbols {
            place(&mut bytes, ".symtab", 2, 0, &[0; 24]);
        }
        let end = bytes.len() as u64;

        let mut segments = vec![(1, 0, end)];
        segments.extend(
            rows.iter()
                .filter(|row| row.2 != 0)
                .map(|row| (row.2, row.3, row.4)),
        );
        for (index, (kind, at, size)) in segments.into_iter().take(count).enumerate() {
            let mut header = Vec::new();
            header.extend(self.word(kind));
            header.extend(self.word(5));
            for value in [at, base + at, base + at, size, size, 4] {
                header.extend(self.long(value));
            }
            put(&mut bytes, HEADER + index * PROGRAM, &header);
        }

        let (mut table, mut section_count) = (0, 0);
        if self.sections {
            let mut names = vec![0];
            let mut headers = vec![0; 64];
            rows.push((".shstrtab", 3, 0, end, 0));
            for (name, kind, _, at, size) in &rows {
                let mut header = Vec::new();
                header.extend(self.word(names.len() as u32));
                header.extend(self.word(*kind));
                let entry_size = if *kind == 2 { 24 } else { 0 };
                for value in [0, 0, *at, *size] {
                    header.extend(self.long(value));
                }
                header.extend(self.word(if *kind == 2 { rows.len() as u32 } else { 0 }));
                header.extend(self.word(0));
                header.extend(self.long(1));
                header.extend(self.long(entry_size));
                headers.extend(header);
                names.extend(name.as_bytes());
                names.push(0);
            }
            let last = headers.len() - 64;
            put(&mut headers, last + 32, &self.long(names.len() as u64));
            bytes.extend(&names);
            bytes.resize(bytes.len().next_multiple_of(8), 0);
            table = bytes.len() as u64;
            section_count = headers.len() as u16 / 64;
            bytes.extend(headers);
        }

        put(&mut bytes, 0, b"\x7fELF\x02");
        bytes[5] = if self.big { 2 } else { 1 };
        bytes[6] = 1;
        let kind = match (self.object, self.shared) {
            (true, _) => 1,
            (_, true) => 3,
            _ => 2,
        };
        let machine = if self.big { 21 } else { 62 };
        for (at, value) in [
            (16, kind),
            (18, machine),
            (52, HEADER as u16),
            (54, PROGRAM as u16),
            (56, count as u16),
            (58, 64),
            (60, section_count),
            (62, section_count.saturating_sub(1)),
        ] {
            put(&mut bytes, at, &self.half(value));
        }
        put(&mut bytes, 20, &self.word(1));
        let entry = if self.object { 0 } else { base + 0x40 };
        let programs = if count == 0 { 0 } else { HEADER as u64 };
        for (at, value) in [(24, entry), (32, programs), (40, table)] {
            put(&mut bytes, at, &self.long(value));
        }
        bytes
    }
}
