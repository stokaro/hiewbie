//! The host supplies names and file-backed ranges. Look up only the
//! additional ELF64 fields needed to connect those ranges to CUDA records.

use hiewbie_document_view::{Source, Span};

pub const PROGBITS: u32 = 1;
pub const SYMTAB: u32 = 2;
pub const STRTAB: u32 = 3;
pub const RELA: u32 = 4;
pub const NOBITS: u32 = 8;
pub const REL: u32 = 9;
pub const CUDA_INFO: u32 = 0x7000_0000;

pub struct Section<'a> {
    pub name: &'a str,
    pub index: usize,
    pub kind: u32,
    pub flags: u64,
    pub address: u64,
    pub link: usize,
    pub info: usize,
    pub stride: u64,
    pub span: Option<Span>,
    pub size: u64,
}

impl Section<'_> {
    pub fn code(&self) -> bool {
        self.kind == PROGBITS
            && self.flags & 4 != 0
            && (self.name == ".text" || self.name.starts_with(".text."))
    }
}

// These readers operate on fixed-size headers and records after the size check.
pub fn word(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

pub fn dword(bytes: &[u8], at: usize) -> u32 {
    u32::from(word(bytes, at)) | (u32::from(word(bytes, at + 2)) << 16)
}

pub fn qword(bytes: &[u8], at: usize) -> u64 {
    u64::from(dword(bytes, at)) | (u64::from(dword(bytes, at + 4)) << 32)
}

pub fn sections<'a>(doc: &impl Source, header: &[u8], image: &'a str) -> Option<Vec<Section<'a>>> {
    if !image.lines().any(|line| line == "format ELF64") || word(header, 58) != 64 {
        return None;
    }
    let count = u64::from(word(header, 60));
    if !(2..=2048).contains(&count) {
        return None;
    }
    let table = doc.document().slice(qword(header, 40), count * 64)?;
    let records = doc.bytes(table, 2048 * 64)?;
    let mut places = image.lines().filter_map(|s| s.strip_prefix("section "));
    let mut sections = Vec::new();
    for (index, record) in records.as_chunks::<64>().0.iter().enumerate() {
        let kind = dword(record, 4);
        if kind == 0 {
            continue;
        }
        let mut fields = places.next()?.splitn(5, ' ');
        let offset: u64 = fields.next()?.parse().ok()?;
        let file_len: u64 = fields.next()?.parse().ok()?;
        let va = fields.next()?;
        let size: u64 = fields.next()?.parse().ok()?;
        let name = fields.next()?;
        let flags = qword(record, 8);
        let address = qword(record, 16);
        if offset != qword(record, 24)
            || size != qword(record, 32)
            || (flags & 2 != 0 && va.parse::<u64>().ok()? != address)
        {
            return None;
        }
        let span = if kind != NOBITS && file_len == size && flags & 0x800 == 0 {
            doc.document().slice(offset, size)
        } else {
            None
        };
        sections.push(Section {
            index,
            name,
            kind,
            flags,
            address,
            span,
            size,
            link: dword(record, 40) as usize,
            info: dword(record, 44) as usize,
            stride: qword(record, 56),
        });
    }
    places.next().is_none().then_some(sections)
}

pub fn section<'a>(sections: &'a [Section<'a>], index: usize) -> Option<&'a Section<'a>> {
    sections
        .binary_search_by_key(&index, |s| s.index)
        .ok()
        .map(|pos| &sections[pos])
}

/// Only combinations seen on the reference images. In ABI 8 sm_90a and
/// sm_90 share e_flags; the accelerator target is in .nv.compat instead.
pub fn target(doc: &impl Source, header: &[u8], sections: &[Section<'_>]) -> Option<&'static str> {
    match (header[7], header[8], dword(header, 48)) {
        (0x33, 7, 0x0050_0550) => Some("sm_80"),
        (0x33, 7, 0x005a_055a) => Some("sm_90"),
        (0x33, 7, 0x005a_0d5a) => Some("sm_90a"),
        (0x41, 8, 0x0600_5004) => Some("sm_80"),
        (0x41, 8, 0x0600_5a04) => {
            let mut compat = sections.iter().filter(|s| s.name == ".nv.compat");
            let s = compat.next()?;
            if s.kind != 0x7000_0086 || compat.next().is_some() {
                return None;
            }
            let bytes = doc.bytes(s.span?, 4096)?;
            match bytes.as_slice() {
                [
                    2,
                    9,
                    accelerator,
                    0,
                    2,
                    2,
                    1,
                    0,
                    3,
                    7,
                    1,
                    1,
                    2,
                    3,
                    0,
                    0,
                    4,
                    11,
                    8,
                    0,
                    _,
                    _,
                    _,
                    _,
                    _,
                    _,
                    _,
                    _,
                ] => match accelerator {
                    0 => Some("sm_90"),
                    1 => Some("sm_90a"),
                    _ => None,
                },
                _ => None,
            }
        }
        _ => None,
    }
}
