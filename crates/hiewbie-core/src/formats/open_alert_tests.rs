//! HIEW 8.63's alerts on opening a damaged file and on Enter in a universal
//! member table (UX register HDR-08 and the entries after it). Each case
//! repeats a measured HIEW condition from `docs/reference/hiew-8.63.md`.

use super::{OpenAlert, OpenAlertSubject, open_alerts, universal_member_alert};
use crate::{Document, MemorySource};

fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put64(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

fn alerts(bytes: &[u8]) -> Vec<OpenAlert> {
    open_alerts(&mut Document::new(MemorySource::new(bytes.to_vec()))).unwrap()
}

fn messages(bytes: &[u8]) -> Vec<String> {
    alerts(bytes)
        .into_iter()
        .map(|alert| alert.message)
        .collect()
}

const OPTIONAL: usize = 0x98;
/// The data directories of [`pe64`].
const DIRECTORIES: usize = OPTIONAL + 112;
/// The file offset of RVA 1000h, the start of `.text`.
const TEXT: usize = 0x200;

/// A PE32+ of 800h bytes with one section, `.text` at RVA 1000h, stored at
/// 200h with a raw size of 500h. `FileAlignment` 200h rounds the raw size up
/// to 600h, so RVAs 1000h to 15FFh map.
fn pe64() -> Vec<u8> {
    let mut bytes = vec![0; 0x800];
    bytes[..2].copy_from_slice(b"MZ");
    put32(&mut bytes, 0x3c, 0x80);
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    put16(&mut bytes, 0x84, 0x8664);
    put16(&mut bytes, 0x86, 1);
    put16(&mut bytes, 0x94, 0xf0);
    put16(&mut bytes, OPTIONAL, 0x20b);
    put32(&mut bytes, OPTIONAL + 36, 0x200);
    put32(&mut bytes, OPTIONAL + 60, 0x200);
    put32(&mut bytes, OPTIONAL + 108, 16);
    let section = OPTIONAL + 0xf0;
    bytes[section..section + 5].copy_from_slice(b".text");
    put32(&mut bytes, section + 8, 0x600);
    put32(&mut bytes, section + 12, 0x1000);
    put32(&mut bytes, section + 16, 0x500);
    put32(&mut bytes, section + 20, 0x200);
    bytes
}

fn directory(bytes: &mut [u8], index: usize, rva: u32, size: u32) {
    put32(bytes, DIRECTORIES + 8 * index, rva);
    put32(bytes, DIRECTORIES + 8 * index + 4, size);
}

/// [`pe64`] with one import descriptor at RVA 1340h, its name at 1380h, a
/// lookup table at 13A0h and an address table at 13C0h, each with one thunk
/// and a zero after it, and a hint and name at 13E0h.
fn imports(lookup: u32, address: u32, lookup_thunk: u64, address_thunk: u64) -> Vec<u8> {
    let mut bytes = pe64();
    let descriptor = TEXT + 0x340;
    put32(&mut bytes, descriptor, lookup);
    put32(&mut bytes, descriptor + 12, 0x1380);
    put32(&mut bytes, descriptor + 16, address);
    bytes[TEXT + 0x380..TEXT + 0x386].copy_from_slice(b"A.DLL\0");
    put64(&mut bytes, TEXT + 0x3a0, lookup_thunk);
    put64(&mut bytes, TEXT + 0x3c0, address_thunk);
    bytes[TEXT + 0x3e2..TEXT + 0x3e5].copy_from_slice(b"Fn\0");
    directory(&mut bytes, 1, 0x1340, 0x28);
    bytes
}

#[test]
fn a_pe_without_damage_opens_without_an_alert() {
    assert_eq!(messages(&pe64()), Vec::<String>::new());
    assert_eq!(
        messages(&imports(0x13a0, 0x13c0, 0x13e0, 0x13e0)),
        Vec::<String>::new()
    );
}

#[test]
fn an_unknown_optional_header_magic_is_the_only_pe_alert() {
    // Cut before the magic, HIEW reads it as zero; a cut after its low byte
    // shows that byte. Nothing else is checked after this alert.
    for (cut, expected) in [(OPTIONAL, "0000"), (OPTIONAL + 1, "000B")] {
        let mut bytes = pe64();
        put16(&mut bytes, OPTIONAL, 0x10b);
        bytes.truncate(cut);
        assert_eq!(
            messages(&bytes),
            [format!("Unknow header magic: {expected}")]
        );
    }
    let mut bytes = pe64();
    put16(&mut bytes, OPTIONAL, 0x10c);
    directory(&mut bytes, 9, 0x9000, 0x28);
    let all = alerts(&bytes);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].message, "Unknow header magic: 010C");
    assert_eq!(all[0].subject, OpenAlertSubject::Header);
    assert_eq!(all[0].progress, None);
    // A signature cut after `PE` reads as `PE\0\0`.
    let mut cut = pe64();
    cut.truncate(0x82);
    assert_eq!(messages(&cut), ["Unknow header magic: 0000"]);
    // Without the signature the file is no PE for HIEW.
    let mut other = pe64();
    other[0x80] = b'X';
    assert_eq!(messages(&other), Vec::<String>::new());
}

#[test]
fn tls_alerts_when_its_rva_maps_to_no_stored_byte() {
    let tls = |rva: u32, size: u32, change: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = pe64();
        directory(&mut bytes, 9, rva, size);
        change(&mut bytes);
        alerts(&bytes)
    };
    let none = |_: &mut Vec<u8>| {};
    let error = tls(0x9000, 0x28, &none);
    assert_eq!(error.len(), 1);
    assert_eq!(error[0].message, "Tls: Read error");
    assert_eq!(error[0].subject, OpenAlertSubject::Tls);
    assert_eq!(error[0].progress, None);
    // A size of zero declares nothing; the RVA alone is not read.
    assert!(tls(0x9000, 0, &none).is_empty());
    // The raw size rounded up to FileAlignment bounds the section; the
    // directory may end past the end of the file.
    assert!(tls(0x15ff, 0x28, &none).is_empty());
    assert_eq!(tls(0x1600, 0x28, &none).len(), 1);
    // The virtual size plays no part.
    let small = |bytes: &mut Vec<u8>| put32(bytes, OPTIONAL + 0xf0 + 8, 0x10);
    assert!(tls(0x1290, 0x28, &small).is_empty());
    // An RVA below SizeOfHeaders is its own file offset.
    assert!(tls(0x100, 0x28, &none).is_empty());
    // FileAlignment 0 rounds as 200h.
    let raw = |size: u32| {
        move |bytes: &mut Vec<u8>| {
            put32(bytes, OPTIONAL + 36, 0);
            put32(bytes, OPTIONAL + 0xf0 + 16, size);
        }
    };
    assert_eq!(tls(0x1290, 0x28, &raw(0x80)).len(), 1);
    assert!(tls(0x1290, 0x28, &raw(0x290)).is_empty());
    // The raw pointer rounds down to FileAlignment, and an RVA that maps
    // past the end of the file maps nothing.
    let past = |bytes: &mut Vec<u8>| put32(bytes, OPTIONAL + 0xf0 + 20, 0x701);
    assert!(tls(0x11ff, 0x28, &past).is_empty());
    assert_eq!(tls(0x1200, 0x28, &past).len(), 1);
    // A directory that NumberOfRvaAndSizes leaves out is not read.
    let fewer = |bytes: &mut Vec<u8>| put32(bytes, OPTIONAL + 108, 9);
    assert!(tls(0x9000, 0x28, &fewer).is_empty());
}

#[test]
fn the_last_section_that_starts_below_an_rva_maps_it() {
    // HIEW takes the last section in table order whose RVA is not above
    // the target, even when an earlier one holds it.
    let mut bytes = pe64();
    put16(&mut bytes, 0x86, 2);
    let second = OPTIONAL + 0xf0 + 40;
    put32(&mut bytes, second + 12, 0x2000);
    put32(&mut bytes, second + 16, 0x100);
    put32(&mut bytes, second + 20, 0x700);
    directory(&mut bytes, 9, 0x2010, 0x28);
    assert!(alerts(&bytes).is_empty());
    // Swap the rows: `.text` comes last and does not reach 2010h.
    let first = OPTIONAL + 0xf0;
    let (head, tail) = bytes.split_at_mut(second);
    head[first..second].swap_with_slice(&mut tail[..40]);
    assert_eq!(messages(&bytes), ["Tls: Read error"]);
}

#[test]
fn imports_alert_on_an_unmapped_table_list_or_name() {
    let invalid = vec!["Import: Invalid data".to_owned()];
    let mut unmapped = pe64();
    directory(&mut unmapped, 1, 0x9000, 0x28);
    let alert = alerts(&unmapped);
    assert_eq!(alert.len(), 1);
    assert_eq!(alert[0].progress, Some("Preparing import..."));
    assert_eq!(alert[0].subject, OpenAlertSubject::Import);
    // The size plays no part, and an RVA of zero declares nothing.
    directory(&mut unmapped, 1, 0x9000, 0);
    assert_eq!(messages(&unmapped), invalid);
    directory(&mut unmapped, 1, 0, 0x28);
    assert!(alerts(&unmapped).is_empty());
    // Names come from the lookup table when it maps, so a bound address
    // table plays no part.
    assert!(messages(&imports(0x13a0, 0x13c0, 0x13e0, 0x9000)).is_empty());
    assert!(messages(&imports(0x13a0, 0x13c0, 0x13e0, 0x1_4000_13e0)).is_empty());
    assert!(messages(&imports(0x13a0, 0x9000, 0x13e0, 0)).is_empty());
    assert!(messages(&imports(0x13a0, 0, 0x13e0, 0)).is_empty());
    assert_eq!(messages(&imports(0x13a0, 0x13c0, 0x9000, 0x13e0)), invalid);
    // Without a lookup table that maps, the address table must map.
    assert!(messages(&imports(0x9000, 0x13c0, 0, 0x13e0)).is_empty());
    assert_eq!(messages(&imports(0x9000, 0x13c0, 0, 0x9000)), invalid);
    assert_eq!(messages(&imports(0, 0x9000, 0, 0)), invalid);
    assert_eq!(messages(&imports(0x9000, 0, 0, 0)), invalid);
    assert_eq!(messages(&imports(0, 0, 0, 0)), invalid);
    // An ordinal names nothing; a hint and name may end past the end of
    // the file but must start inside the section.
    assert!(messages(&imports(0x13a0, 0x13c0, 1 << 63 | 0x9000, 0)).is_empty());
    assert!(messages(&imports(0x13a0, 0x13c0, 0x15ff, 0)).is_empty());
    assert_eq!(messages(&imports(0x13a0, 0x13c0, 0x1600, 0)), invalid);
    // A descriptor without a name ends the table.
    let mut end = imports(0x13a0, 0x13c0, 0x13e0, 0);
    put32(&mut end, TEXT + 0x340 + 12, 0);
    put32(&mut end, TEXT + 0x340 + 16, 0x9000);
    assert!(messages(&end).is_empty());
    // The second descriptor is checked too.
    let mut second = imports(0x13a0, 0x13c0, 0x13e0, 0);
    put32(&mut second, TEXT + 0x354 + 12, 0x1380);
    put32(&mut second, TEXT + 0x354 + 16, 0x9000);
    assert_eq!(messages(&second), invalid);
}

#[test]
fn pe32_import_thunks_take_the_32_bit_ordinal_bit() {
    let mut bytes = imports(0x13a0, 0x13c0, 0, 0);
    put16(&mut bytes, OPTIONAL, 0x10b);
    put16(&mut bytes, 0x94, 0xe0);
    // The PE32 directories start 16 bytes earlier, and the section table
    // 16 bytes earlier too.
    let section = bytes[OPTIONAL + 0xf0..OPTIONAL + 0xf0 + 40].to_vec();
    bytes[OPTIONAL + 0xe0..OPTIONAL + 0xe0 + 40].copy_from_slice(&section);
    put32(&mut bytes, OPTIONAL + 92, 16);
    put32(&mut bytes, OPTIONAL + 96 + 8, 0x1340);
    put32(&mut bytes, OPTIONAL + 96 + 12, 0x28);
    for (thunk, expected) in [(0x8000_9000, 0), (0x9000, 1), (0x13e0, 0)] {
        put32(&mut bytes, TEXT + 0x3a0, thunk);
        assert_eq!(alerts(&bytes).len(), expected, "thunk {thunk:X}");
    }
}

/// The resource root of [`resources`] and [`nested`] in the file.
const RESOURCES: usize = TEXT + 0x100;

/// [`pe64`] with a resource root at RVA 1100h (file 300h) holding `ids`
/// entries that point to data entries at `target` from the root.
fn resources(ids: u16, target: u32) -> Vec<u8> {
    let mut bytes = pe64();
    let root = RESOURCES;
    put16(&mut bytes, root + 14, ids);
    for index in 0..usize::from(ids) {
        put32(&mut bytes, root + 16 + 8 * index, index as u32 + 1);
        put32(&mut bytes, root + 20 + 8 * index, target);
    }
    directory(&mut bytes, 2, 0x1100, 0xa0);
    bytes
}

#[test]
fn resource_read_errors_count_each_entry_that_starts_past_the_end() {
    assert!(alerts(&resources(3, 0x80)).is_empty());
    // One error shows `Read error`; more add their count.
    let one = alerts(&resources(1, 0x500));
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].message, "Read error");
    assert_eq!(one[0].progress, Some("Preparing resource..."));
    assert_eq!(one[0].subject, OpenAlertSubject::Resource);
    let three = alerts(&resources(3, 0x500));
    assert_eq!(
        three
            .iter()
            .map(|alert| alert.message.as_str())
            .collect::<Vec<_>>(),
        ["Read error", "Read errors: 3"]
    );
    assert!(
        three
            .iter()
            .all(|alert| alert.progress == Some("Preparing resource..."))
    );
    // A data entry may end past the end of the file.
    assert!(alerts(&resources(1, 0x4ff)).is_empty());
    // A root that maps nothing is one error; a size of zero declares none.
    let mut unmapped = pe64();
    directory(&mut unmapped, 2, 0x9000, 0xa0);
    assert_eq!(messages(&unmapped), ["Read error"]);
    directory(&mut unmapped, 2, 0x9000, 0);
    assert!(alerts(&unmapped).is_empty());
    // A directory needs its header and all its entries stored.
    let mut cut = resources(2, 0x80);
    put32(&mut cut, TEXT + 0x100 + 20, 0x8000_04f8);
    assert_eq!(messages(&cut), ["Read error"]);
    put32(&mut cut, TEXT + 0x100 + 20, 0x8000_04f0);
    assert!(alerts(&cut).is_empty());
    put16(&mut cut, TEXT + 0x100 + 0x4f0 + 14, 1);
    assert_eq!(messages(&cut), ["Read error"]);
    // A name that starts past the end of the file is an error too.
    let mut name = resources(1, 0x80);
    put32(&mut name, TEXT + 0x100 + 16, 0x8000_0500);
    assert_eq!(messages(&name), ["Read error"]);
}

/// [`pe64`] with a resource tree of `depth` directories from the root at
/// RVA 1100h (file 300h), each 30h after the one whose first entry names it.
/// The deepest one's first entry is a data entry at F0h.
fn nested(depth: usize) -> Vec<u8> {
    let mut bytes = pe64();
    for level in 0..depth {
        let at = RESOURCES + 0x30 * level;
        put16(&mut bytes, at + 14, 1);
        put32(&mut bytes, at + 16, 1);
        let target = if level + 1 == depth {
            0xf0
        } else {
            0x8000_0000 | (0x30 * (level as u32 + 1))
        };
        put32(&mut bytes, at + 20, target);
    }
    directory(&mut bytes, 2, 0x1100, 0xa0);
    bytes
}

/// Give the directory at `relative` from the root these entry targets.
fn entries(bytes: &mut [u8], relative: usize, targets: &[u32]) {
    let at = RESOURCES + relative;
    put16(bytes, at + 14, targets.len() as u16);
    for (index, target) in targets.iter().enumerate() {
        put32(bytes, at + 16 + 8 * index, index as u32 + 1);
        put32(bytes, at + 20 + 8 * index, *target);
    }
}

#[test]
fn a_fourth_resource_level_alerts_once_without_a_read_error() {
    assert!(alerts(&nested(3)).is_empty());
    let extra = alerts(&nested(4));
    assert_eq!(extra.len(), 1);
    assert_eq!(extra[0].message, "??? Extra level");
    assert_eq!(extra[0].progress, Some("Preparing resource..."));
    assert_eq!(extra[0].subject, OpenAlertSubject::Resource);
    // HIEW does not walk into it: a fifth level, or two entries that reach
    // the fourth, alert once.
    assert_eq!(messages(&nested(5)), ["??? Extra level"]);
    let mut twice = nested(4);
    entries(&mut twice, 0x60, &[0x8000_0090, 0x8000_0090]);
    assert_eq!(messages(&twice), ["??? Extra level"]);
    // It comes in the order of the walk, and `Read errors: N` does not
    // count it.
    let mut bytes = nested(4);
    entries(&mut bytes, 0, &[0x8000_0030, 0x500]);
    assert_eq!(messages(&bytes), ["??? Extra level", "Read error"]);
    entries(&mut bytes, 0, &[0x500, 0x8000_0030]);
    assert_eq!(messages(&bytes), ["Read error", "??? Extra level"]);
    entries(&mut bytes, 0, &[0x8000_0030, 0x500, 0x500]);
    assert_eq!(
        messages(&bytes),
        ["??? Extra level", "Read error", "Read errors: 2"]
    );
    // A fourth level past the end of the file is a read error instead.
    let mut past = nested(4);
    entries(&mut past, 0x60, &[0x8000_1000]);
    assert_eq!(messages(&past), ["Read error"]);
    entries(&mut past, 0x60, &[0x8000_1000, 0x8000_1000]);
    assert_eq!(messages(&past), ["Read error", "Read errors: 2"]);
}

#[test]
fn pe_alerts_come_in_hiews_order() {
    let mut bytes = pe64();
    for index in [1, 2, 9] {
        directory(&mut bytes, index, 0x9000, 0x28);
    }
    assert_eq!(
        messages(&bytes),
        ["Import: Invalid data", "Read error", "Tls: Read error"]
    );
    // `Sections count strange` comes first.
    put32(&mut bytes, OPTIONAL + 60, 0x100);
    assert_eq!(
        messages(&bytes),
        [
            "Sections count strange",
            "Import: Invalid data",
            "Read error",
            "Tls: Read error"
        ]
    );
}

/// A little-endian ELF64 relocatable file of 400h bytes whose section table
/// at 300h holds a null section, a RELA section for section 1 that links the
/// symbol table 2, and the string table 3.
fn elf64() -> Vec<u8> {
    let mut bytes = vec![0; 0x400];
    bytes[..4].copy_from_slice(b"\x7fELF");
    bytes[4] = 2;
    bytes[5] = 1;
    bytes[6] = 1;
    put16(&mut bytes, 16, 1);
    put16(&mut bytes, 18, 0x3e);
    put64(&mut bytes, 0x28, 0x300);
    put16(&mut bytes, 0x3a, 0x40);
    put16(&mut bytes, 0x3c, 4);
    let row = |index: usize| 0x300 + 0x40 * index;
    for (index, kind, offset, size, link, info) in [
        (1, 4, 0x200, 0x18, 2, 1),
        (2, 2, 0x240, 0x30, 3, 1),
        (3, 3, 0x280, 0x10, 0, 0),
    ] {
        put32(&mut bytes, row(index) + 4, kind);
        put64(&mut bytes, row(index) + 0x18, offset);
        put64(&mut bytes, row(index) + 0x20, size);
        put32(&mut bytes, row(index) + 0x28, link);
        put32(&mut bytes, row(index) + 0x2c, info);
    }
    bytes
}

fn elf_section(bytes: &mut [u8], index: usize, field: usize, value: u64) {
    put64(bytes, 0x300 + 0x40 * index + field, value);
}

#[test]
fn elf_symbol_sections_that_fail_to_load_alert() {
    assert!(alerts(&elf64()).is_empty());
    let failed = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = elf64();
        change(&mut bytes);
        messages(&bytes)
    };
    // The symbol table starts past the end of the file.
    let past = failed(&|bytes| elf_section(bytes, 2, 0x18, 0x1_0000));
    assert_eq!(past, ["Symbol section 2 load failed"]);
    let all = {
        let mut bytes = elf64();
        elf_section(&mut bytes, 2, 0x18, 0x1_0000);
        alerts(&bytes)
    };
    assert_eq!(all[0].subject, OpenAlertSubject::Symbols);
    // A symbol table that ends past the end of the file still loads.
    assert!(failed(&|bytes| elf_section(bytes, 2, 0x20, 0x1000)).is_empty());
    // A buffer of the size plus two over 16 MiB is out of memory first.
    assert_eq!(
        failed(&|bytes| elf_section(bytes, 2, 0x20, 0x100_0000)),
        ["SymTbl: not enough memory", "Symbol section 2 load failed"]
    );
    assert!(failed(&|bytes| elf_section(bytes, 2, 0x20, 0xff_fffe)).is_empty());
    assert_eq!(
        failed(&|bytes| elf_section(bytes, 3, 0x20, 0x7fff_ffff)),
        ["StrTbl: not enough memory", "Symbol section 2 load failed"]
    );
    // Only the low 32 bits of the size count.
    assert!(failed(&|bytes| elf_section(bytes, 2, 0x20, 0x1_0000_0030)).is_empty());
    // A string table that fails names the symbol table.
    assert_eq!(
        failed(&|bytes| elf_section(bytes, 3, 0x20, 0)),
        ["Symbol section 2 load failed"]
    );
    // A link out of range, and an empty relocation section, which links
    // section 0.
    assert_eq!(
        failed(&|bytes| put32(bytes, 0x340 + 0x28, 9)),
        ["Symbol section 9 load failed"]
    );
    assert_eq!(
        failed(&|bytes| elf_section(bytes, 1, 0x20, 0)),
        ["Symbol section 0 load failed"]
    );
    // A relocation section without a target section loads nothing.
    assert!(
        failed(&|bytes| {
            put32(bytes, 0x340 + 0x2c, 0);
            elf_section(bytes, 2, 0x18, 0x1_0000);
        })
        .is_empty()
    );
    // A section header past the end of the file reads as zero.
    let mut cut = elf64();
    cut.truncate(0x380);
    assert_eq!(messages(&cut), ["Symbol section 2 load failed"]);
    // HIEW does not read a big-endian file as ELF.
    assert!(
        failed(&|bytes| {
            bytes[5] = 2;
            elf_section(bytes, 2, 0x18, 0x1_0000);
        })
        .is_empty()
    );
}

#[test]
fn an_elf_section_entry_size_other_than_its_class_alerts_alone() {
    // Its symbol table starts past the end of the file, which alerts too.
    let damaged = |size: u16| {
        let mut bytes = elf64();
        elf_section(&mut bytes, 2, 0x18, 0x1_0000);
        put16(&mut bytes, 0x3a, size);
        bytes
    };
    for size in [0x28, 0x3f, 0x41, 0x80, 0xffff] {
        let all = alerts(&damaged(size));
        assert_eq!(all.len(), 1, "{size:#x}");
        assert_eq!(all[0].message, "Invalid shentsize");
        assert_eq!(all[0].subject, OpenAlertSubject::Sections);
        assert_eq!(all[0].progress, None);
    }
    // Whatever the section count and table offset.
    let mut bytes = damaged(0x80);
    put16(&mut bytes, 0x3c, 0);
    assert_eq!(messages(&bytes), ["Invalid shentsize"]);
    put64(&mut bytes, 0x28, 0);
    assert_eq!(messages(&bytes), ["Invalid shentsize"]);
    put64(&mut bytes, 0x28, 0x1_0000);
    assert_eq!(messages(&bytes), ["Invalid shentsize"]);
    // Zero stands for 40h.
    assert_eq!(messages(&damaged(0)), ["Symbol section 2 load failed"]);
    // The program header entry size passes at zero and 38h.
    let mut both = damaged(0x80);
    put16(&mut both, 0x36, 0x38);
    assert_eq!(messages(&both), ["Invalid shentsize"]);
    // An ELF32 takes 28h and 20h.
    let mut narrow = elf32();
    assert_eq!(messages(&narrow), ["Symbol section 2 load failed"]);
    for size in [0x27, 0x29, 0x40] {
        put16(&mut narrow, 0x2e, size);
        assert_eq!(messages(&narrow), ["Invalid shentsize"], "{size:#x}");
    }
    put16(&mut narrow, 0x2a, 0x20);
    assert_eq!(messages(&narrow), ["Invalid shentsize"]);
    put16(&mut narrow, 0x2e, 0);
    assert_eq!(messages(&narrow), ["Symbol section 2 load failed"]);
}

#[test]
fn an_elf_program_entry_size_other_than_its_class_alerts_first_and_alone() {
    // Its section entry size and its symbol table would alert too.
    let damaged = |size: u16| {
        let mut bytes = elf64();
        elf_section(&mut bytes, 2, 0x18, 0x1_0000);
        put16(&mut bytes, 0x3a, 0x80);
        put16(&mut bytes, 0x36, size);
        bytes
    };
    for size in [0x20, 0x37, 0x39, 0x40] {
        let all = alerts(&damaged(size));
        assert_eq!(all.len(), 1, "{size:#x}");
        assert_eq!(all[0].message, "Invalid phentsize");
        assert_eq!(all[0].subject, OpenAlertSubject::Header);
        assert_eq!(all[0].progress, None);
    }
    // Whatever the program header count.
    let mut bytes = damaged(0x20);
    put64(&mut bytes, 0x20, 0x40);
    put16(&mut bytes, 0x38, 1);
    assert_eq!(messages(&bytes), ["Invalid phentsize"]);
    // Zero passes, also with a program header.
    put16(&mut bytes, 0x36, 0);
    assert_eq!(messages(&bytes), ["Invalid shentsize"]);
    // An ELF32 takes 20h.
    let mut narrow = elf32();
    for size in [0x1f, 0x21, 0x38] {
        put16(&mut narrow, 0x2a, size);
        assert_eq!(messages(&narrow), ["Invalid phentsize"], "{size:#x}");
    }
    put16(&mut narrow, 0x2a, 0);
    assert_eq!(messages(&narrow), ["Symbol section 2 load failed"]);
}

/// A little-endian ELF32 of 300h bytes whose section table at 200h holds a
/// null section, a REL section for section 1 that links the symbol table 2,
/// and that symbol table, whose string table is the empty section 0.
fn elf32() -> Vec<u8> {
    let mut bytes = vec![0; 0x300];
    bytes[..4].copy_from_slice(b"\x7fELF");
    bytes[4] = 1;
    bytes[5] = 1;
    put32(&mut bytes, 0x20, 0x200);
    put16(&mut bytes, 0x2e, 0x28);
    put16(&mut bytes, 0x30, 3);
    let row = |index: usize| 0x200 + 0x28 * index;
    put32(&mut bytes, row(1) + 4, 9);
    put32(&mut bytes, row(1) + 0x10, 0x100);
    put32(&mut bytes, row(1) + 0x14, 0x10);
    put32(&mut bytes, row(1) + 0x18, 2);
    put32(&mut bytes, row(1) + 0x1c, 1);
    put32(&mut bytes, row(2) + 4, 2);
    put32(&mut bytes, row(2) + 0x10, 0x120);
    put32(&mut bytes, row(2) + 0x14, 0x20);
    bytes
}

#[test]
fn elf32_symbol_sections_take_32_bit_rows() {
    let mut bytes = elf32();
    // The string table is section 0, which is empty.
    assert_eq!(messages(&bytes), ["Symbol section 2 load failed"]);
    // Section 2 as its own string table.
    put32(&mut bytes, 0x200 + 0x28 * 2 + 0x18, 2);
    assert!(alerts(&bytes).is_empty());
}

#[test]
fn an_ne_segment_table_past_the_end_alerts() {
    let ne = |len: usize, count: u16| {
        let mut bytes = vec![0; len];
        bytes[..2].copy_from_slice(b"MZ");
        put32(&mut bytes, 0x3c, 0x80);
        bytes[0x80..0x82].copy_from_slice(b"NE");
        put16(&mut bytes, 0x80 + 0x1c, count);
        put16(&mut bytes, 0x80 + 0x22, 0x40);
        messages(&bytes)
    };
    // The last row of two starts at C8h.
    assert!(ne(0xc9, 2).is_empty());
    assert_eq!(ne(0xc8, 2), ["Segment table: Read error"]);
    assert!(ne(0xc8, 0).is_empty());
}

/// A little-endian 64-bit Mach-O with `count` load commands in `size`
/// bytes; the commands take their sizes from `commands`.
fn macho(count: u32, size: u32, commands: &[u32]) -> Vec<u8> {
    let mut bytes = vec![0; 0x200];
    bytes[..4].copy_from_slice(&[0xcf, 0xfa, 0xed, 0xfe]);
    put32(&mut bytes, 4, 0x0100_0007);
    put32(&mut bytes, 16, count);
    put32(&mut bytes, 20, size);
    let mut at = 0x20;
    for &command in commands {
        put32(&mut bytes, at, 0x19);
        put32(&mut bytes, at + 4, command);
        at += command as usize;
    }
    bytes
}

#[test]
fn macho_load_commands_alert_past_sizeofcmds_and_on_a_large_buffer() {
    assert!(alerts(&macho(2, 0x30, &[0x18, 0x18])).is_empty());
    assert_eq!(
        messages(&macho(2, 0x30, &[0x18, 0x20])),
        ["LC index 1 out sizeofcmds"]
    );
    // A command of size zero ends the walk, and so does one whose header
    // does not fit in sizeofcmds.
    assert!(alerts(&macho(3, 0x30, &[0x18, 0])).is_empty());
    assert!(alerts(&macho(3, 0x1c, &[0x18, 0x100])).is_empty());
    // HIEW does not compare sizeofcmds with the file.
    assert!(alerts(&macho(1, 0x1_0000, &[0x18])).is_empty());
    assert_eq!(
        messages(&macho(1, 0xff_ffff, &[0x18])),
        ["LoadCommands not enough memory"]
    );
    assert!(alerts(&macho(1, 0xff_fffe, &[0x18])).is_empty());
    // FFFFFFFEh wraps to an empty buffer.
    assert_eq!(
        messages(&macho(1, 0xffff_fffe, &[0x18])),
        ["LC index 0 out sizeofcmds"]
    );
    // A 32-bit header is 1Ch bytes.
    let mut thin = macho(2, 0x30, &[]);
    thin[0] = 0xce;
    put32(&mut thin, 0x1c + 4, 0x18);
    put32(&mut thin, 0x1c + 0x18 + 4, 0x20);
    assert_eq!(messages(&thin), ["LC index 1 out sizeofcmds"]);
    // A big-endian header was not measured.
    let mut big = macho(2, 0x30, &[0x18, 0x20]);
    big[..4].copy_from_slice(&[0xfe, 0xed, 0xfa, 0xcf]);
    assert!(alerts(&big).is_empty());
}

/// A universal Mach-O of 3000h bytes with two members at 1000h and 2000h,
/// each a little-endian 64-bit x86-64 header without load commands.
fn universal() -> Vec<u8> {
    let mut bytes = vec![0; 0x3000];
    bytes[..4].copy_from_slice(&[0xca, 0xfe, 0xba, 0xbe]);
    bytes[4..8].copy_from_slice(&2u32.to_be_bytes());
    for (index, offset) in [(0, 0x1000u32), (1, 0x2000)] {
        let row = 8 + 20 * index;
        bytes[row..row + 4].copy_from_slice(&0x0100_0007u32.to_be_bytes());
        bytes[row + 8..row + 12].copy_from_slice(&offset.to_be_bytes());
        bytes[row + 12..row + 16].copy_from_slice(&0x800u32.to_be_bytes());
        bytes[row + 16..row + 20].copy_from_slice(&12u32.to_be_bytes());
        let at = offset as usize;
        bytes[at..at + 4].copy_from_slice(&[0xcf, 0xfa, 0xed, 0xfe]);
        put32(&mut bytes, at + 4, 0x0100_0007);
    }
    bytes
}

fn member(bytes: &[u8], index: usize) -> Option<String> {
    universal_member_alert(&mut Document::new(MemorySource::new(bytes.to_vec())), index)
        .unwrap()
        .map(|alert| alert.message)
}

#[test]
fn a_universal_member_table_too_large_for_hiews_buffer_alerts_on_open() {
    assert!(alerts(&universal()).is_empty());
    for (count, expected) in [
        (0xc_cccc, false),
        (0xc_cccd, true),
        (0x7fff_ffff, true),
        (0xffff_fffe, true),
    ] {
        let mut bytes = universal();
        bytes[4..8].copy_from_slice(&u32::to_be_bytes(count));
        assert_eq!(
            messages(&bytes) == ["FatArch: not enough memory"],
            expected,
            "count {count:X}"
        );
    }
    // A Java class file shares the magic; its minor and major versions are
    // no member count.
    let mut java = vec![
        0xca, 0xfe, 0xba, 0xbe, 0x00, 0x0d, 0x00, 0x34, 0x00, 0x10, 0x0a,
    ];
    java.resize(0x40, 0);
    assert!(alerts(&java).is_empty());
}

#[test]
fn enter_on_a_universal_member_alerts_only_on_damage() {
    let bytes = universal();
    assert_eq!(member(&bytes, 0), None);
    assert_eq!(member(&bytes, 1), None);
    assert_eq!(member(&bytes, 2), None);
    let at = |offset: u32| {
        let mut bytes = universal();
        bytes[8 + 8..8 + 12].copy_from_slice(&offset.to_be_bytes());
        member(&bytes, 0)
    };
    // HIEW needs 80h bytes after the member's offset; its size plays no
    // part.
    assert_eq!(at(0x2f80), Some("Offset out file".to_owned()));
    assert_eq!(at(0x1_0000), Some("Offset out file".to_owned()));
    assert_eq!(
        at(0x2f7f),
        Some("Macho magic 00000000 is not support".to_owned())
    );
    assert_eq!(
        at(0x2001),
        Some("Macho magic 07FEEDFA is not support".to_owned())
    );
    assert_eq!(
        at(0),
        Some("Macho magic BEBAFECA is not support".to_owned())
    );
    // A big-endian member and any CPU that hiewbie reads show no alert,
    // unlike in HIEW (MACHO-04).
    let mut big = universal();
    big[0x1000..0x1004].copy_from_slice(&[0xfe, 0xed, 0xfa, 0xcf]);
    assert_eq!(member(&big, 0), None);
    let mut arm = universal();
    put32(&mut arm, 0x1004, 0x0100_000c);
    assert_eq!(member(&arm, 0), None);
    // The member's load commands follow the rule of a thin file.
    let mut commands = universal();
    put32(&mut commands, 0x1000 + 20, 0xff_ffff);
    assert_eq!(
        member(&commands, 0),
        Some("LoadCommands not enough memory".to_owned())
    );
}
