//! Independent intervals from the generated format headers for FMT-014.
//! Both frontends must expose the same bytes and refuse the same virtual rows.

use super::{dos, elf, linear, macho, macho_images, ne, netware, pe, te};
use hiewbie_core::{
    FileOffset,
    formats::{AddressError, Executable, VirtualAddress},
};
use std::ops::Range;

pub struct Case {
    pub name: &'static str,
    pub bytes: Vec<u8>,
    pub member: Option<usize>,
    pub incomplete: bool,
    pub rows: Vec<Row>,
}

pub struct Row {
    pub label: String,
    pub stored: Option<Range<usize>>,
    // Before, first, last and after. None denotes a file byte with no VA.
    addresses: [Option<u64>; 4],
}

fn file(span: Range<usize>, kind: &str) -> Row {
    Row {
        label: format!("FO {:016X}+{:X}  {kind}", span.start, span.len()),
        stored: Some(span),
        addresses: [None; 4],
    }
}

impl Row {
    fn mapped(mut self, addresses: [Option<u64>; 4]) -> Self {
        self.addresses = addresses;
        self
    }

    pub fn check_edges(&self, image: &Executable) {
        let Some(span) = &self.stored else { return };
        let offsets = [span.start - 1, span.start, span.end - 1, span.end];
        for (offset, address) in offsets.into_iter().zip(self.addresses) {
            let at = FileOffset::new(offset as u64);
            let expected = address
                .map(VirtualAddress::new)
                .ok_or(AddressError::Unmapped);
            assert_eq!(
                image.file_to_va(at),
                expected,
                "{} at {offset:X}",
                self.label
            );
            if let Ok(va) = expected {
                assert_eq!(image.va_to_file(va), Ok(at), "{}", self.label);
            }
        }
    }
}

fn memory(label: &str) -> Row {
    Row {
        label: label.to_owned(),
        stored: None,
        addresses: [None; 4],
    }
}

pub fn cases() -> Vec<Case> {
    let image = |name, bytes, rows| Case {
        name,
        bytes,
        member: None,
        incomplete: false,
        rows,
    };
    let mut cases = Vec::new();
    for machine in [0x14c, 0x8664] {
        // Section starts at 200, with 480 mapped and 500 stored bytes.
        // The certificate directory gives a file offset independent of the RVA.
        cases.push(image(
            "PE",
            pe::file_tail_sample(machine),
            vec![
                file(0x680..0x700, "Stored padding").mapped([Some(0x40147f), None, None, None]),
                file(0x764..0x780, "PE overlay (unclaimed)"),
                file(0x780..0x7a0, "PE file metadata"),
                file(0x7ce..0x800, "PE overlay (unclaimed)"),
            ],
        ));
    }
    let mut damaged = pe::file_tail_sample(0x8664);
    pe::dword(&mut damaged, 0x7c2, u32::MAX);
    cases.push(Case {
        incomplete: true,
        ..image(
            "PE damaged string table",
            damaged,
            vec![
                file(0x780..0x7a0, "PE file metadata"),
                file(0x7c6..0x800, "Outside load map"),
            ],
        )
    });
    // PT_LOAD stores 300 bytes of 1000. The TLS NOBITS section starts at
    // VA 400900. Its declared section offset 900 cannot extend the file.
    cases.push(image(
        "ELF",
        elf::file_tail_sample(64, false),
        vec![
            file(0x780..0x840, "Unclaimed image tail"),
            memory("VA 0000000000400300+D00  Zero-fill in region 0 (no file bytes)"),
        ],
    ));
    cases.push(image(
        "Mach-O SG_HIGHVM",
        high_vm(),
        vec![
            file(0x400..0x500, "Load-backed bytes").mapped([
                None,
                Some(0x1200),
                Some(0x12ff),
                None,
            ]),
            memory("VA 0000000000001000+200  Zero-fill in region 0 (no file bytes)"),
        ],
    ));
    // LC_FILESET_ENTRY points to a nested header. Only the verified outer
    // payload is classified. The bytes after it must remain exportable.
    let cpu = 0x0100_0007;
    let mut fileset = macho_images::file_tail_sample(cpu, false);
    macho_images::put32(&mut fileset, 12, 0xc, false);
    let mut command = [0; 40];
    macho_images::put32(&mut command, 0, 0x8000_0035, false);
    macho_images::put32(&mut command, 4, 40, false);
    macho_images::put64(&mut command, 16, 0x800, false);
    macho_images::put32(&mut command, 24, 32, false);
    command[32..37].copy_from_slice(b"child");
    macho_images::append_command(&mut fileset, cpu, false, &command);
    fileset.extend_from_slice(&macho::unknown_commands(0));
    let end = fileset.len();
    cases.push(Case {
        incomplete: true,
        ..image(
            "Mach-O fileset",
            fileset,
            vec![
                file(0x7b0..0x7c0, "Declared file data outside load map"),
                file(0x7c0..end, "Outside load map"),
            ],
        )
    });
    // The thin members contain unknown load commands. Container claims
    // remain usable even when the member inventory is incomplete.
    for member in [0, 1] {
        cases.push(Case {
            member: Some(member),
            incomplete: true,
            ..image(
                "universal Mach-O",
                macho::fat_container_ranges_sample(),
                vec![
                    file(0x200..0x300, "Universal Mach-O member gap"),
                    file(0x400..0x40b, "Unclaimed universal Mach-O tail"),
                ],
            )
        });
    }
    cases.push(image(
        "DOS",
        dos::mz(),
        vec![
            file(0x140..0x150, "DOS overlay").mapped([Some(0xff), None, None, None]),
            memory("DOS load +0100+300  Minimum allocation (no file bytes)"),
        ],
    ));
    // Original raw section offset 2000 less the stripped header bias F8.
    cases.push(image(
        "TE",
        te::te64(),
        vec![
            file(0x1f08..0x2108, "Load-backed bytes").mapped([
                None,
                Some(0x1_4000_2000),
                Some(0x1_4000_21ff),
                None,
            ]),
            memory("VA 0000000140002200+40  Zero-fill in region 2 (no file bytes)"),
        ],
    ));
    let declared = "Declared file data outside load map";
    cases.push(image(
        "NE",
        ne::with_iterated(false),
        vec![
            file(0x320..0x32b, declared),
            file(0x32b..0x400, "Unclaimed image tail"),
        ],
    ));
    let mut le = linear::sample(false);
    linear::dword(&mut le, linear::OBJECTS, 0x2020);
    cases.push(image(
        "LE",
        le,
        vec![file(0x420..0x1400, "Stored padding").mapped([
            Some(0x1201f),
            None,
            None,
            Some(0x10000),
        ])],
    ));
    cases.push(image(
        "LX",
        linear::lx_packed(true),
        vec![file(0x1400..0x140a, declared).mapped([Some(0x12fff), None, None, None])],
    ));
    cases.push(image(
        "NetWare",
        netware::netware(0),
        vec![
            file(0x142..0x14a, declared),
            memory("NetWare data +00000010+30  Uninitialized (no file bytes)"),
        ],
    ));
    cases
}

/// Member one has 70 short segments separated by four-byte gaps.
pub fn paged_fat() -> Vec<u8> {
    let segments = 70_usize;
    let mut thin = macho::unknown_commands(0);
    thin.resize(0x1600, 0);
    let mut word = |at, value: u32| thin[at..at + 4].copy_from_slice(&value.to_le_bytes());
    word(16, segments as u32);
    word(20, (segments * 56) as u32);
    for index in 0..segments {
        let at = 28 + index * 56;
        for (relative, value) in [
            (0, 1),
            (4, 56),
            (24, 0x1000 + index as u32 * 0x100),
            (28, 4),
            (32, 0x1200 + index as u32 * 8),
            (36, 4),
            (40, 5),
            (44, 5),
        ] {
            word(at + relative, value);
        }
    }
    thin[0x12f8..0x12fc].copy_from_slice(b"next");
    let mut fat = macho::fat_records();
    fat[40..44].copy_from_slice(&(thin.len() as u32).to_be_bytes());
    fat.truncate(0x200);
    fat.extend_from_slice(&thin);
    fat
}

pub fn high_vm() -> Vec<u8> {
    let cpu = 0x0100_0007;
    let mut high = macho_images::unix_thread(cpu, false, false);
    macho_images::segment_mapping(&mut high, cpu, false, 0x1000, 0x300, 0x400, 0x100, 1);
    let pc = macho_images::header_size(cpu) + macho_images::segment_size(cpu) + 16 + 128;
    macho_images::put64(&mut high, pc, 0x1208, false);
    high
}
