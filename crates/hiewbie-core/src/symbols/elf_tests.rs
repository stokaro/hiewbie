//! Generated integer-field fixtures; no executable samples or third-party code.

use std::sync::Arc;

use super::*;
use crate::instructions::{
    ContributedArchitecture, ContributedInstruction, ContributedName, ContributedStatus,
    DecodeMode, DecodeRequest, Decoders, MachineBinding, MachineFormat,
};
use crate::{Command, Document, Editor, FileOffset, MemorySource, formats, symbols};

const BASE: u64 = 0x40_0000;
const TEXT: usize = 0x200;
const STRINGS: usize = 0x400;
const SYMBOLS: usize = 0xc00;
const SECTIONS: usize = 0x1000;

#[derive(Clone, Copy)]
struct Spec<'a> {
    name: &'a [u8],
    value: u64,
    size: u64,
    info: u8,
    other: u8,
    section: u16,
}

fn put16(bytes: &mut [u8], at: usize, value: u16, endian: Endian) {
    bytes[at..at + 2].copy_from_slice(&match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    });
}

fn put32(bytes: &mut [u8], at: usize, value: u32, endian: Endian) {
    bytes[at..at + 4].copy_from_slice(&match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    });
}

fn put64(bytes: &mut [u8], at: usize, value: u64, endian: Endian) {
    bytes[at..at + 8].copy_from_slice(&match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    });
}

struct Fixture {
    bytes: Vec<u8>,
    bits: u8,
    endian: Endian,
}

impl Fixture {
    fn section(&self, index: usize) -> usize {
        SECTIONS + index * if self.bits == 64 { 64 } else { 40 }
    }

    fn entry_size(&self) -> usize {
        if self.bits == 64 { 24 } else { 16 }
    }

    fn entry(&self, index: usize) -> usize {
        SYMBOLS + index * self.entry_size()
    }

    fn section_word(&mut self, index: usize, at32: usize, at64: usize, value: u64) {
        let at = self.section(index);
        if self.bits == 64 {
            put64(&mut self.bytes, at + at64, value, self.endian);
        } else {
            put32(&mut self.bytes, at + at32, value as u32, self.endian);
        }
    }

    fn section_u32(&mut self, index: usize, at32: usize, at64: usize, value: u32) {
        let at = self.section(index) + if self.bits == 64 { at64 } else { at32 };
        put32(&mut self.bytes, at, value, self.endian);
    }

    fn symbol_name(&mut self, index: usize, value: u32) {
        let at = self.entry(index);
        put32(&mut self.bytes, at, value, self.endian);
    }

    fn symbol_section(&mut self, index: usize, value: u16) {
        let at = self.entry(index) + if self.bits == 64 { 6 } else { 14 };
        put16(&mut self.bytes, at, value, self.endian);
    }

    fn inspect(self) -> Result<(Executable, SymbolTable), FormatError> {
        let mut document = Document::new(MemorySource::new(self.bytes));
        let image = formats::inspect(&mut document, None)?.expect("ELF fixture recognized");
        let table = symbols::inspect(&mut document, &image)?;
        Ok((image, table))
    }
}

fn base_specs() -> Vec<Spec<'static>> {
    vec![
        Spec {
            name: b"local",
            value: BASE + TEXT as u64,
            size: 4,
            info: 2,
            other: 0,
            section: 1,
        },
        Spec {
            name: b"puts",
            value: 0,
            size: 0,
            info: 0x12,
            other: 0,
            section: 0,
        },
        Spec {
            name: b"start",
            value: BASE + TEXT as u64 + 8,
            size: 8,
            info: 0x12,
            other: 0,
            section: 1,
        },
        Spec {
            name: b"weak",
            value: BASE + TEXT as u64 + 16,
            size: 8,
            info: 0x22,
            other: 0,
            section: 1,
        },
        Spec {
            name: b"hidden",
            value: BASE + TEXT as u64 + 24,
            size: 8,
            info: 0x12,
            other: 2,
            section: 1,
        },
        Spec {
            name: b"protected",
            value: BASE + TEXT as u64 + 32,
            size: 8,
            info: 0x12,
            other: 3,
            section: 1,
        },
        Spec {
            name: b"tls",
            value: 40,
            size: 4,
            info: 0x16,
            other: 0,
            section: 1,
        },
        Spec {
            name: b"bss",
            value: BASE + 0x280,
            size: 4,
            info: 0x11,
            other: 0,
            section: 2,
        },
    ]
}

fn build_fixture(bits: u8, endian: Endian, dynamic: bool, specs: &[Spec<'_>]) -> Fixture {
    let mut fixture = Fixture {
        bytes: vec![0; 0x1400],
        bits,
        endian,
    };
    fixture.bytes[..4].copy_from_slice(b"\x7fELF");
    fixture.bytes[4] = if bits == 64 { 2 } else { 1 };
    fixture.bytes[5] = if endian == Endian::Little { 1 } else { 2 };
    fixture.bytes[6] = 1;
    put16(&mut fixture.bytes, 16, 2, endian);
    put16(
        &mut fixture.bytes,
        18,
        if bits == 64 { 62 } else { 3 },
        endian,
    );
    put32(&mut fixture.bytes, 20, 1, endian);
    let program = if bits == 64 { 64 } else { 52 };
    if bits == 64 {
        put64(&mut fixture.bytes, 24, BASE + TEXT as u64, endian);
        put64(&mut fixture.bytes, 32, program as u64, endian);
        put64(&mut fixture.bytes, 40, SECTIONS as u64, endian);
        put16(&mut fixture.bytes, 52, 64, endian);
        put16(&mut fixture.bytes, 54, 56, endian);
        put16(&mut fixture.bytes, 56, 1, endian);
        put16(&mut fixture.bytes, 58, 64, endian);
        put16(&mut fixture.bytes, 60, 5, endian);
        put32(&mut fixture.bytes, program, 1, endian);
        put32(&mut fixture.bytes, program + 4, 5, endian);
        put64(&mut fixture.bytes, program + 16, BASE, endian);
        put64(&mut fixture.bytes, program + 32, 0x280, endian);
        put64(&mut fixture.bytes, program + 40, 0x300, endian);
        put64(&mut fixture.bytes, program + 48, 0x1000, endian);
    } else {
        put32(&mut fixture.bytes, 24, BASE as u32 + TEXT as u32, endian);
        put32(&mut fixture.bytes, 28, program as u32, endian);
        put32(&mut fixture.bytes, 32, SECTIONS as u32, endian);
        put16(&mut fixture.bytes, 40, 52, endian);
        put16(&mut fixture.bytes, 42, 32, endian);
        put16(&mut fixture.bytes, 44, 1, endian);
        put16(&mut fixture.bytes, 46, 40, endian);
        put16(&mut fixture.bytes, 48, 5, endian);
        put32(&mut fixture.bytes, program, 1, endian);
        put32(&mut fixture.bytes, program + 8, BASE as u32, endian);
        put32(&mut fixture.bytes, program + 16, 0x280, endian);
        put32(&mut fixture.bytes, program + 20, 0x300, endian);
        put32(&mut fixture.bytes, program + 24, 5, endian);
        put32(&mut fixture.bytes, program + 28, 0x1000, endian);
    }
    fixture.bytes[TEXT..TEXT + 0x80].fill(0x90);
    fixture.section_u32(1, 4, 4, 1);
    fixture.section_word(1, 8, 8, SHF_ALLOC | 4);
    fixture.section_word(1, 12, 16, BASE + TEXT as u64);
    fixture.section_word(1, 16, 24, TEXT as u64);
    fixture.section_word(1, 20, 32, 0x80);
    fixture.section_u32(2, 4, 4, SHT_NOBITS);
    fixture.section_word(2, 8, 8, SHF_ALLOC | 1);
    fixture.section_word(2, 12, 16, BASE + 0x280);
    fixture.section_word(2, 16, 24, 0x280);
    fixture.section_word(2, 20, 32, 0x80);
    fixture.section_u32(3, 4, 4, SHT_STRTAB);
    fixture.section_word(3, 16, 24, STRINGS as u64);
    fixture.section_u32(4, 4, 4, if dynamic { SHT_DYNSYM } else { SHT_SYMTAB });
    fixture.section_word(4, 16, 24, SYMBOLS as u64);
    let entry_size = fixture.entry_size();
    fixture.section_word(4, 20, 32, ((specs.len() + 1) * entry_size) as u64);
    fixture.section_word(4, 36, 56, entry_size as u64);
    fixture.section_u32(4, 24, 40, 3);
    fixture.section_u32(
        4,
        28,
        44,
        1 + specs.iter().take_while(|spec| spec.info >> 4 == 0).count() as u32,
    );
    let mut next_string = 1;
    for (index, spec) in specs.iter().enumerate() {
        let name = if spec.name.is_empty() {
            0
        } else {
            next_string as u32
        };
        if !spec.name.is_empty() {
            let start = STRINGS + next_string;
            fixture.bytes[start..start + spec.name.len()].copy_from_slice(spec.name);
            next_string += spec.name.len() + 1;
        }
        let at = fixture.entry(index + 1);
        put32(&mut fixture.bytes, at, name, endian);
        if bits == 64 {
            fixture.bytes[at + 4] = spec.info;
            fixture.bytes[at + 5] = spec.other;
            put16(&mut fixture.bytes, at + 6, spec.section, endian);
            put64(&mut fixture.bytes, at + 8, spec.value, endian);
            put64(&mut fixture.bytes, at + 16, spec.size, endian);
        } else {
            put32(&mut fixture.bytes, at + 4, spec.value as u32, endian);
            put32(&mut fixture.bytes, at + 8, spec.size as u32, endian);
            fixture.bytes[at + 12] = spec.info;
            fixture.bytes[at + 13] = spec.other;
            put16(&mut fixture.bytes, at + 14, spec.section, endian);
        }
    }
    fixture.section_word(3, 20, 32, next_string as u64);
    fixture
}

fn named<'a>(table: &'a SymbolTable, name: &str) -> &'a Symbol {
    table
        .entries
        .iter()
        .find(|symbol| symbol.name == name)
        .expect("named fixture symbol")
}

#[test]
fn elf_widths_orders_and_table_kinds_preserve_symbol_semantics() {
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            for dynamic in [false, true] {
                let fixture = build_fixture(bits, endian, dynamic, &base_specs());
                let entry_size = fixture.entry_size() as u64;
                let (image, table) = fixture.inspect().unwrap();
                assert_eq!(table.entries.len(), 8);
                assert_eq!(named(&table, "local").kind, SymbolKind::Defined);
                assert_eq!(named(&table, "puts").kind, SymbolKind::Import);
                assert_eq!(named(&table, "puts").target, SymbolTarget::Unavailable);
                for name in ["start", "weak", "protected", "tls", "bss"] {
                    assert_eq!(
                        named(&table, name).kind,
                        if dynamic {
                            SymbolKind::Export
                        } else {
                            SymbolKind::Defined
                        }
                    );
                }
                assert_eq!(named(&table, "hidden").kind, SymbolKind::Defined);
                assert_eq!(named(&table, "tls").target, SymbolTarget::Unavailable);
                assert_eq!(named(&table, "bss").target, SymbolTarget::Unavailable);
                assert!(named(&table, "tls").detail.contains("TLS offset"));
                assert!(named(&table, "bss").detail.contains("zero-fill"));
                let start = named(&table, "start");
                assert_eq!(
                    start.target,
                    SymbolTarget::Virtual(VirtualAddress::new(BASE + TEXT as u64 + 8))
                );
                assert_eq!(
                    start.target.file_offset(&image).unwrap(),
                    FileOffset::new(TEXT as u64 + 8)
                );
                assert_eq!(
                    start.record.offset,
                    FileOffset::new(SYMBOLS as u64 + 3 * entry_size)
                );
                assert_eq!(start.record.len, entry_size);
                assert_eq!(start.size, Some(8));
                assert!(
                    table
                        .notes
                        .iter()
                        .any(|note| note.contains("library bindings"))
                );
            }
        }
    }
}

#[test]
fn relocatable_symbols_use_section_offsets_and_special_values_have_no_target() {
    let specs = [
        Spec {
            name: b"file.c",
            value: 0,
            size: 0,
            info: 4,
            other: 0,
            section: SHN_ABS,
        },
        Spec {
            name: b"relative",
            value: 8,
            size: 4,
            info: 0x12,
            other: 0,
            section: 1,
        },
        Spec {
            name: b"absolute",
            value: BASE + TEXT as u64,
            size: 0,
            info: 0x10,
            other: 0,
            section: SHN_ABS,
        },
        Spec {
            name: b"common",
            value: 16,
            size: 8,
            info: 0x15,
            other: 0,
            section: SHN_COMMON,
        },
        Spec {
            name: b"tls",
            value: 8,
            size: 4,
            info: 0x16,
            other: 0,
            section: 1,
        },
        Spec {
            name: b"end",
            value: 0x80,
            size: 0,
            info: 0x10,
            other: 0,
            section: 1,
        },
        Spec {
            name: b"oversized",
            value: 0x7c,
            size: 8,
            info: 0x11,
            other: 0,
            section: 1,
        },
    ];
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            let mut fixture = build_fixture(bits, endian, false, &specs);
            put16(&mut fixture.bytes, 16, 1, endian);
            put16(
                &mut fixture.bytes,
                if bits == 64 { 56 } else { 44 },
                0,
                endian,
            );
            let (_, table) = fixture.inspect().unwrap();
            assert_eq!(
                named(&table, "relative").target,
                SymbolTarget::File(FileOffset::new(TEXT as u64 + 8))
            );
            for name in ["file.c", "absolute", "common", "tls", "end", "oversized"] {
                assert_eq!(
                    named(&table, name).target,
                    SymbolTarget::Unavailable,
                    "{name}"
                );
            }
            assert!(named(&table, "common").detail.contains("alignment"));
        }
    }
}

#[test]
fn thumb_function_state_is_separate_from_file_address() {
    let mut specs = base_specs();
    specs[2].value |= 1;
    for endian in [Endian::Little, Endian::Big] {
        let mut fixture = build_fixture(32, endian, true, &specs);
        put16(&mut fixture.bytes, 18, 40, endian);
        let (image, table) = fixture.inspect().unwrap();
        let start = named(&table, "start");
        assert_eq!(
            start.target,
            SymbolTarget::Thumb(VirtualAddress::new(BASE + TEXT as u64 + 9))
        );
        assert_eq!(
            start.target.file_offset(&image).unwrap(),
            FileOffset::new(TEXT as u64 + 8)
        );
    }
    specs[2].value = 9;
    let mut fixture = build_fixture(32, Endian::Little, false, &specs);
    put16(&mut fixture.bytes, 18, 40, Endian::Little);
    put16(&mut fixture.bytes, 16, 1, Endian::Little);
    let (_, table) = fixture.inspect().unwrap();
    assert_eq!(
        named(&table, "start").target,
        SymbolTarget::ThumbFile(FileOffset::new(TEXT as u64 + 8))
    );
    assert!(named(&table, "start").detail.contains("Thumb"));
}

/// Decoders of an instruction set with a second state, as MIPS and MIPS16.
struct States(Vec<ContributedArchitecture>);

impl States {
    fn new() -> Self {
        let name = |id: &str| ContributedName::parse_architecture(id).unwrap();
        let architecture = |index, id: &str, alignment| ContributedArchitecture {
            name: name(id),
            title: id.into(),
            version: 2,
            index,
            longest: 4,
            alignment,
            address_bits: 32,
            profiles: Vec::new(),
            machines: Vec::new(),
            odd: Vec::new(),
            elf_code: None,
            bundle: None,
            context: None,
            config: None,
            unit: 1,
            pointer_unit: 1,
            even: None,
        };
        let mut wide = architecture(0, "mips.mips", 4);
        wide.odd = vec![name("mips.mips16")];
        wide.machines = vec![MachineBinding {
            format: MachineFormat::Elf,
            machine: 8,
            profile: None,
        }];
        let mut short = architecture(1, "mips.mips16", 2);
        short.even = Some(wide.name);
        Self(vec![wide, short])
    }
}

impl Decoders for States {
    fn architectures(&self) -> &[ContributedArchitecture] {
        &self.0
    }

    fn decode(&self, request: &DecodeRequest<'_>) -> Result<Vec<ContributedInstruction>, String> {
        let length = usize::from(request.architecture.alignment);
        let instructions = request.bytes.chunks_exact(length).take(request.count);
        Ok(instructions
            .map(|_| ContributedInstruction {
                length,
                status: ContributedStatus::Decoded,
                text: "nop".into(),
                delay_slot: None,
                operands: Vec::new(),
                targets: Vec::new(),
            })
            .collect())
    }
}

#[test]
fn mips_function_symbols_carry_the_instruction_state_of_st_other() {
    const MIPS16: u8 = 0xf0;
    const MICROMIPS: u8 = 0x80;
    let address = |offset: u64| VirtualAddress::new(BASE + TEXT as u64 + offset);
    for endian in [Endian::Little, Endian::Big] {
        // The values of `.dynsym` have the state bit, those of `.symtab` not.
        for (dynamic, bit) in [(false, 0), (true, 1), (false, 1)] {
            for (other, detail) in [
                (MIPS16, "MIPS16 function address"),
                (MICROMIPS, "microMIPS function address"),
                (MICROMIPS | 2, "microMIPS function address"),
            ] {
                let mut specs = base_specs();
                specs[2].value |= bit;
                specs[2].other = other;
                let mut fixture = build_fixture(32, endian, dynamic, &specs);
                put16(&mut fixture.bytes, 18, 8, endian);
                let (image, table) = fixture.inspect().unwrap();
                let start = named(&table, "start");
                assert_eq!(
                    start.target,
                    SymbolTarget::State {
                        address: address(8),
                        odd: true
                    }
                );
                assert_eq!(
                    start.target.file_offset(&image).unwrap(),
                    FileOffset::new(TEXT as u64 + 8)
                );
                assert!(start.detail.contains(detail), "{}", start.detail);
                assert_eq!(
                    named(&table, "weak").target,
                    SymbolTarget::State {
                        address: address(16),
                        odd: false
                    }
                );
            }
        }
    }
    // Other machines use the bits of st_other in other ways.
    let mut specs = base_specs();
    specs[2].other = MIPS16;
    let mut fixture = build_fixture(32, Endian::Big, false, &specs);
    put16(&mut fixture.bytes, 18, 20, Endian::Big);
    let (_, table) = fixture.inspect().unwrap();
    assert_eq!(
        named(&table, "start").target,
        SymbolTarget::Virtual(address(8))
    );
}

#[test]
fn mips_symbol_navigation_uses_the_decoder_of_the_function() {
    let mode = |id| DecodeMode::Contributed(ContributedName::parse_architecture(id).unwrap());
    let (wide, short) = (mode("mips.mips"), mode("mips.mips16"));
    for relocatable in [false, true] {
        let mut specs = base_specs();
        specs[2].other = 0xf0;
        if relocatable {
            (specs[2].value, specs[3].value) = (8, 16);
        }
        let mut fixture = build_fixture(32, Endian::Big, false, &specs);
        put16(&mut fixture.bytes, 18, 8, Endian::Big);
        if relocatable {
            put16(&mut fixture.bytes, 16, 1, Endian::Big);
            put16(&mut fixture.bytes, 44, 0, Endian::Big);
        }
        let mut editor = navigation_editor(fixture);
        editor.set_decoders(Some(Arc::new(States::new())));
        editor.refresh_analysis();
        assert_eq!(editor.decode_context().mode, Some(wide));
        follow_symbol(&mut editor, "start");
        assert_eq!(editor.cursor(), FileOffset::new(TEXT as u64 + 8));
        assert_eq!(editor.decode_context().mode, Some(short));
        assert_eq!(editor.code_rows(1).unwrap()[0].instruction.length, 2);
        follow_symbol(&mut editor, "weak");
        assert_eq!(editor.cursor(), FileOffset::new(TEXT as u64 + 16));
        assert_eq!(editor.decode_context().mode, Some(wide));
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.decode_context().mode, Some(short));
        // An explicit choice wins, as for ARM and Thumb.
        editor.dispatch(Command::SetDecodeMode(Some(wide))).unwrap();
        follow_symbol(&mut editor, "start");
        assert_eq!(editor.decode_context().mode, Some(wide));
    }
}

/// A PowerPC64 file whose text section has the name `section`.
fn powerpc64_fixture(endian: Endian, dynamic: bool, section: &'static [u8], other: u8) -> Fixture {
    let mut specs = base_specs();
    specs[0].name = section;
    specs[2].other = other;
    let mut fixture = build_fixture(64, endian, dynamic, &specs);
    put16(&mut fixture.bytes, 18, 21, endian);
    // The symbol names also serve as section names. The first one is at 1.
    put16(&mut fixture.bytes, 62, 3, endian);
    fixture.section_u32(1, 0, 0, 1);
    fixture.section_u32(1, 4, 4, 1);
    fixture
}

#[test]
fn powerpc64_function_descriptors_open_in_hex() {
    use crate::ViewMode;
    for endian in [Endian::Little, Endian::Big] {
        for (section, mode) in [(b".opd", ViewMode::Hex), (b".txt", ViewMode::Code)] {
            let mut editor = navigation_editor(powerpc64_fixture(endian, false, section, 0));
            let open_code = |editor: &mut Editor<MemorySource>| {
                editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
                editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            };
            open_code(&mut editor);
            editor.dispatch(Command::GotoEntry).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(TEXT as u64));
            assert_eq!(editor.mode(), mode);
            open_code(&mut editor);
            follow_symbol(&mut editor, "start");
            assert_eq!(editor.cursor(), FileOffset::new(TEXT as u64 + 8));
            assert_eq!(editor.mode(), mode);
            // Goto with the name leads to the same place.
            open_code(&mut editor);
            editor.goto_expression("start").unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(TEXT as u64 + 8));
            assert_eq!(editor.mode(), mode);
            editor.dispatch(Command::ReturnNavigation).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(0));
            assert_eq!(editor.mode(), ViewMode::Code);
            let index = symbol_index(&mut editor, "start");
            let detail = &editor.symbols().unwrap().entries[index].detail;
            assert_eq!(
                detail.contains("function descriptor"),
                mode == ViewMode::Hex,
                "{detail}"
            );
        }
        // Without section headers a segment that is not executable is data.
        for (flags, mode) in [(6, ViewMode::Hex), (5, ViewMode::Code)] {
            let mut fixture = powerpc64_fixture(endian, false, b".txt", 0);
            put32(&mut fixture.bytes, 64 + 4, flags, endian);
            put64(&mut fixture.bytes, 40, 0, endian);
            put16(&mut fixture.bytes, 60, 0, endian);
            put16(&mut fixture.bytes, 62, 0, endian);
            let mut editor = navigation_editor(fixture);
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            editor.dispatch(Command::GotoEntry).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(TEXT as u64));
            assert_eq!(editor.mode(), mode);
        }
    }
    // Only PowerPC64 has descriptors in `.opd`.
    let mut fixture = powerpc64_fixture(Endian::Little, false, b".opd", 0);
    put16(&mut fixture.bytes, 18, 62, Endian::Little);
    let mut editor = navigation_editor(fixture);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.mode(), ViewMode::Code);
}

#[test]
fn powerpc64_symbols_name_the_local_entry_point() {
    let start = BASE + TEXT as u64 + 8;
    for (other, distance) in [
        (0x00, None),
        (0x20, None),
        (0x40, Some(4)),
        (0x60, Some(8)),
        (0xc0, Some(64)),
        (0xe0, None),
    ] {
        for dynamic in [false, true] {
            let fixture = powerpc64_fixture(Endian::Little, dynamic, b".txt", other);
            let (_, table) = fixture.inspect().unwrap();
            let symbol = named(&table, "start");
            // The symbol still leads to its global entry point.
            assert_eq!(
                symbol.target,
                SymbolTarget::Virtual(VirtualAddress::new(start))
            );
            let detail = &symbol.detail;
            match distance {
                Some(distance) => {
                    let text = format!("local entry point 0x{:X} (+{distance})", start + distance);
                    assert!(detail.ends_with(&text), "{detail}");
                    assert!(detail.contains("; default; "), "{detail}");
                }
                None => assert!(!detail.contains("local entry"), "{detail}"),
            }
            let unknown = matches!(other, 0x20 | 0xe0);
            assert_eq!(detail.contains("other 0x"), unknown, "{detail}");
        }
    }
}

#[test]
fn relocatable_arm_function_navigation_keeps_the_symbol_instruction_mode() {
    for endian in [Endian::Little, Endian::Big] {
        let mut specs = base_specs();
        specs[2].value = 9;
        specs[3].value = 16;
        specs[4].value = 26; // Unaligned ARM symbol remains a byte target.
        let mut fixture = build_fixture(32, endian, false, &specs);
        put16(&mut fixture.bytes, 18, 40, endian);
        put16(&mut fixture.bytes, 16, 1, endian);
        put16(&mut fixture.bytes, 44, 0, endian);
        put16(&mut fixture.bytes, TEXT + 8, 0x207f, endian); // movs r0, #127
        put32(&mut fixture.bytes, TEXT + 16, 0xe3a0_0003, endian); // mov r0, #3

        let mut editor = Editor::new(Document::new(MemorySource::new(fixture.bytes)), false);
        editor.refresh_symbols();
        let symbol = editor
            .symbols()
            .unwrap()
            .entries
            .iter()
            .position(|entry| entry.name == "start")
            .unwrap();
        editor.dispatch(Command::GotoSymbol(symbol)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(TEXT as u64 + 8));
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
        let row = &editor.code_rows(1).unwrap()[0];
        assert_eq!(row.mode, Some(DecodeMode::Thumb));
        assert!(row.instruction.text.starts_with("movs r0,"));
        assert_eq!(row.instruction.length, 2);

        let table = editor.symbols().unwrap();
        let arm = table
            .entries
            .iter()
            .position(|entry| entry.name == "weak")
            .unwrap();
        assert_eq!(
            named(table, "weak").target,
            SymbolTarget::ArmFile(FileOffset::new(TEXT as u64 + 16))
        );
        assert_eq!(
            named(table, "hidden").target,
            SymbolTarget::File(FileOffset::new(TEXT as u64 + 26))
        );
        editor.dispatch(Command::GotoSymbol(arm)).unwrap();
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
        assert_eq!(editor.code_rows(1).unwrap()[0].instruction.length, 4);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(TEXT as u64 + 8));
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));

        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::Arm)))
            .unwrap();
        editor.dispatch(Command::GotoSymbol(symbol)).unwrap();
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
    }
}

#[test]
fn undefined_nonzero_value_never_becomes_a_file_target() {
    let mut specs = base_specs();
    specs[1].value = BASE + TEXT as u64;
    specs[1].info = 0x22;
    let (_, table) = build_fixture(64, Endian::Little, true, &specs)
        .inspect()
        .unwrap();
    assert_eq!(named(&table, "puts").kind, SymbolKind::Import);
    assert_eq!(named(&table, "puts").target, SymbolTarget::Unavailable);
}

#[test]
fn mismatched_nonallocated_and_reserved_sections_do_not_fake_a_mapping() {
    for change in 0..4 {
        let mut fixture = build_fixture(64, Endian::Little, true, &base_specs());
        match change {
            0 => fixture.section_word(1, 16, 24, TEXT as u64 + 1),
            1 => fixture.section_word(1, 8, 8, 0),
            2 => fixture.symbol_section(3, 0xff10),
            _ => fixture.section_word(1, 8, 8, SHF_ALLOC | SHF_COMPRESSED),
        }
        let (_, table) = fixture.inspect().unwrap();
        assert_eq!(named(&table, "start").target, SymbolTarget::Unavailable);
    }
}

fn legacy_symbol_fixture(bits: u8, big: bool) -> Vec<u8> {
    use crate::elf_structure_fixtures as structures;

    let mut bytes = structures::legacy_compressed(bits, big);
    let stride = if bits == 64 { 24 } else { 16 };
    for (index, section, value) in [(1, 1, 16), (4, 2, 8)] {
        let at = structures::SYMBOLS + index * stride;
        if bits == 64 {
            structures::put16(&mut bytes, at + 6, section, big);
            structures::put64(&mut bytes, at + 8, value, big);
        } else {
            structures::put16(&mut bytes, at + 14, section, big);
            structures::put32(&mut bytes, at + 4, value as u32, big);
        }
    }
    bytes
}

#[test]
fn legacy_compressed_symbol_targets_are_unavailable_without_losing_records() {
    use crate::elf_structure_fixtures as structures;

    for bits in [32, 64] {
        for big in [false, true] {
            for corrupt_header in [false, true] {
                let mut bytes = legacy_symbol_fixture(bits, big);
                if corrupt_header {
                    bytes[structures::TEXT..structures::TEXT + 4].fill(0);
                }
                let mut document = Document::new(MemorySource::new(bytes));
                let image = formats::inspect(&mut document, None).unwrap().unwrap();
                let table = symbols::inspect(&mut document, &image).unwrap();
                let target = named(&table, "target");
                assert_eq!(target.target, SymbolTarget::Unavailable);
                assert!(target.detail.contains("GNU .zdebug compressed section"));
                let stride = if bits == 64 { 24 } else { 16 };
                assert_eq!(
                    target.record.offset,
                    FileOffset::new((structures::SYMBOLS + stride) as u64)
                );
                assert_eq!(target.record.len, stride as u64);
                assert_eq!(
                    named(&table, "common").target,
                    SymbolTarget::File(FileOffset::new(0x288))
                );
            }
        }
    }
}

#[test]
fn unavailable_section_names_suppress_only_affected_symbol_targets() {
    use crate::elf_structure_fixtures as structures;

    for bits in [32, 64] {
        for big in [false, true] {
            for missing_table in [false, true] {
                let mut bytes = legacy_symbol_fixture(bits, big);
                if missing_table {
                    let at = if bits == 64 { 62 } else { 50 };
                    structures::put16(&mut bytes, at, 0, big);
                    // An explicitly unnamed section has no .zdebug prefix and
                    // does not depend on the optional section-name table.
                    structures::section_u32(&mut bytes, bits, big, 2, 0, 0, 0);
                } else {
                    structures::section_u32(&mut bytes, bits, big, 1, 0, 0, u32::MAX);
                }
                let mut document = Document::new(MemorySource::new(bytes));
                let image = formats::inspect(&mut document, None).unwrap().unwrap();
                let table = symbols::inspect(&mut document, &image).unwrap();
                assert_eq!(named(&table, "target").target, SymbolTarget::Unavailable);
                assert!(
                    named(&table, "target")
                        .detail
                        .contains("section-name metadata unavailable")
                );
                assert_eq!(
                    named(&table, "common").target,
                    SymbolTarget::File(FileOffset::new(0x288))
                );
            }
        }
    }
}

#[test]
fn malformed_symbol_tables_do_not_break_header_or_raw_access() {
    for case in 0..6 {
        let mut fixture = build_fixture(64, Endian::Little, true, &base_specs());
        match case {
            0 => fixture.section_word(4, 36, 56, 0),
            1 => fixture.section_word(4, 20, 32, 25),
            2 => fixture.section_u32(4, 24, 40, 99),
            3 => fixture.section_u32(4, 24, 40, 1),
            4 => fixture.section_word(3, 16, 24, u64::MAX),
            _ => fixture.section_word(4, 16, 24, 0x13f0),
        }
        let mut document = Document::new(MemorySource::new(fixture.bytes));
        let image = formats::inspect(&mut document, None).unwrap().unwrap();
        assert!(
            symbols::inspect(&mut document, &image).is_err(),
            "case {case}"
        );
        assert_eq!(
            image.va_to_file(image.entry.unwrap()).unwrap(),
            FileOffset::new(TEXT as u64)
        );
        assert!(formats::inspect(&mut document, None).unwrap().is_some());
        let mut raw = [0; 1];
        assert_eq!(
            document
                .read_at(FileOffset::new(TEXT as u64), &mut raw)
                .unwrap(),
            1
        );
        assert_eq!(raw, [0x90]);
        assert_eq!(document.generation(), 0);
    }
}

#[test]
fn one_damaged_entry_keeps_the_other_symbols_of_the_table() {
    let (_, intact) = build_fixture(64, Endian::Little, true, &base_specs())
        .inspect()
        .unwrap();
    // Entry zero is reserved, so entry 3 is the third symbol.
    let start = 2;
    assert_eq!(intact.entries[start].name, "start");
    for (case, note) in [
        (0, "whose name cannot be read"),
        (1, ""),
        (2, "first non-local symbol is out of range"),
        (3, "first non-local symbol is out of range"),
        (4, "reserved ELF symbol zero"),
        (5, "Local ELF symbols disagree"),
        (6, ""),
        (7, "whose name cannot be read"),
    ] {
        let mut fixture = build_fixture(64, Endian::Little, true, &base_specs());
        let strings_size = u64_at(&fixture.bytes, fixture.section(3) + 32, Endian::Little) as usize;
        match case {
            0 => fixture.symbol_name(3, u32::MAX),
            1 => fixture.symbol_section(3, 99),
            2 => fixture.section_u32(4, 28, 44, 99),
            3 => fixture.section_u32(4, 28, 44, 0),
            4 => fixture.symbol_name(0, 1),
            5 => fixture.section_u32(4, 28, 44, 1),
            6 => fixture.bytes[STRINGS] = b'x',
            _ => fixture.bytes[STRINGS + strings_size - 1] = b'x',
        }
        let (_, table) = fixture.inspect().unwrap();
        assert_eq!(table.entries.len(), intact.entries.len(), "case {case}");
        assert_eq!(table.elf_rows().len(), intact.elf_rows().len());
        assert!(
            table.notes.iter().any(|existing| existing.contains(note)),
            "case {case}: {:?}",
            table.notes
        );
        let damaged = match case {
            0 | 1 => Some(start),
            7 => Some(intact.entries.len() - 1),
            _ => None,
        };
        for (index, (row, expected)) in table.entries.iter().zip(&intact.entries).enumerate() {
            if Some(index) != damaged {
                assert_eq!((&row.name, row.target), (&expected.name, expected.target));
                continue;
            }
            if case == 1 {
                assert_eq!(row.name, "start");
                assert_eq!(row.target, SymbolTarget::Unavailable);
            } else {
                assert_eq!(row.name, "*BADPTR*");
                assert_eq!(row.target, expected.target);
                assert!(row.detail.contains("name unavailable"), "{}", row.detail);
            }
            let stored = table
                .elf_rows()
                .iter()
                .find(|stored| stored.symbol == Some(index))
                .unwrap();
            assert_eq!(stored.name, row.name);
        }
    }
}

#[test]
fn name_limits_and_substring_indices_follow_bounded_string_table_rules() {
    for length in [
        super::super::MAX_SYMBOL_NAME_BYTES,
        super::super::MAX_SYMBOL_NAME_BYTES + 1,
    ] {
        let name = vec![b'x'; length];
        let specs = [Spec {
            name: b"moved",
            value: BASE + TEXT as u64,
            size: 1,
            info: 0x11,
            other: 0,
            section: 1,
        }];
        let mut fixture = build_fixture(64, Endian::Little, false, &specs);
        let strings = fixture.bytes.len() as u64;
        fixture.bytes.push(0);
        fixture.bytes.extend_from_slice(&name);
        fixture.bytes.push(0);
        fixture.section_word(3, 16, 24, strings);
        fixture.section_word(3, 20, 32, length as u64 + 2);
        let result = fixture.inspect();
        if length == super::super::MAX_SYMBOL_NAME_BYTES {
            assert_eq!(result.unwrap().1.entries[0].name.as_bytes(), name);
        } else {
            let shown = &result.unwrap().1.entries[0].name;
            assert_eq!(shown.len(), super::super::MAX_SYMBOL_NAME_BYTES);
            assert!(shown.ends_with("xx..."));
        }
    }
    let mut fixture = build_fixture(64, Endian::Little, false, &base_specs());
    fixture.symbol_name(1, 3);
    let (_, table) = fixture.inspect().unwrap();
    assert_eq!(table.entries[0].name, "cal");
}

#[test]
fn non_utf8_and_control_bytes_are_visible_in_the_name() {
    let specs = [Spec {
        name: b"bad\xff\n\x1b[31m",
        value: BASE + TEXT as u64,
        size: 1,
        info: 0x11,
        other: 0,
        section: 1,
    }];
    let (_, table) = build_fixture(64, Endian::Little, false, &specs)
        .inspect()
        .unwrap();
    assert_eq!(table.entries[0].name, r"bad\xFF\x0A\x1B[31m");
}

#[test]
fn count_limit_is_checked_before_symbol_allocation_or_table_read() {
    let mut fixture = build_fixture(64, Endian::Little, true, &base_specs());
    fixture.section_word(4, 20, 32, (MAX_SYMBOLS as u64 + 1) * 24);
    assert!(matches!(
        fixture.inspect(),
        Err(FormatError::Limit {
            resource: "ELF symbol records",
            limit: MAX_SYMBOLS
        })
    ));
}

#[test]
fn record_limit_is_shared_across_symbol_tables_including_unnamed_entries() {
    let mut fixture = build_fixture(64, Endian::Little, false, &[]);
    put16(&mut fixture.bytes, 60, 6, Endian::Little);
    let first_header = fixture.section(4);
    let second_header = fixture.section(5);
    fixture
        .bytes
        .copy_within(first_header..first_header + 64, second_header);
    fixture.bytes.resize(0x2000 + MAX_SYMBOLS * 24, 0);
    fixture.section_word(4, 16, 24, 0x2000);
    fixture.section_word(4, 20, 32, MAX_SYMBOLS as u64 * 24);
    fixture.section_u32(4, 28, 44, MAX_SYMBOLS as u32);
    fixture.section_word(5, 16, 24, 0x2000);
    assert!(matches!(
        fixture.inspect(),
        Err(FormatError::Limit {
            resource: "ELF symbol records",
            limit: MAX_SYMBOLS
        })
    ));
}

#[test]
fn orphaned_extended_symbol_indices_and_compressed_tables_have_distinct_errors() {
    let mut fixture = build_fixture(64, Endian::Little, true, &base_specs());
    fixture.symbol_section(3, SHN_XINDEX);
    let (_, table) = fixture.inspect().unwrap();
    let start = named(&table, "start");
    assert_eq!(start.target, SymbolTarget::Unavailable);
    assert!(
        start
            .detail
            .contains("missing or invalid ELF extended symbol section index")
    );
    assert_ne!(named(&table, "local").target, SymbolTarget::Unavailable);
    for index in [3, 4] {
        let mut fixture = build_fixture(64, Endian::Little, true, &base_specs());
        fixture.section_word(index, 8, 8, SHF_COMPRESSED);
        let (_, table) = fixture.inspect().unwrap();
        assert!(table.entries.is_empty());
        assert!(
            table
                .notes
                .iter()
                .any(|note| note.contains("ELF symbol section 4 unavailable"))
        );
    }
}

// A real extended index can have the same numeric value as the 16-bit ABS
// sentinel. Only the directly encoded symbol uses special-section semantics.
fn extended_fixture(bits: u8, endian: Endian, relocatable: bool) -> Fixture {
    let value = if relocatable {
        8
    } else {
        BASE + TEXT as u64 + 8
    };
    let specs = [
        Spec {
            name: b"extended",
            value,
            size: 4,
            info: 0x12,
            other: 0,
            section: SHN_XINDEX,
        },
        Spec {
            name: b"absolute",
            value,
            size: 4,
            info: 0x11,
            other: 0,
            section: SHN_ABS,
        },
    ];
    let mut fixture = build_fixture(bits, endian, false, &specs);
    let target = usize::from(SHN_ABS);
    let names = target + 1;
    let stride = fixture.section(1) - fixture.section(0);
    fixture.bytes.resize(fixture.section(names + 1), 0);
    let original = fixture.section(1);
    let extended = fixture.section(target);
    fixture
        .bytes
        .copy_within(original..original + stride, extended);
    fixture.bytes[original..original + stride].fill(0);
    if relocatable {
        put16(&mut fixture.bytes, 16, 1, endian);
        fixture.section_word(target, 12, 16, 0);
        fixture.bytes[24..if bits == 64 { 40 } else { 32 }].fill(0);
        put16(
            &mut fixture.bytes,
            if bits == 64 { 56 } else { 44 },
            0,
            endian,
        );
    }
    let names_bytes = b"\0.text\0.shstrtab\0";
    fixture.bytes[0x800..0x800 + names_bytes.len()].copy_from_slice(names_bytes);
    fixture.section_u32(target, 0, 0, 1);
    fixture.section_u32(names, 0, 0, 7);
    fixture.section_u32(names, 4, 4, SHT_STRTAB);
    fixture.section_word(names, 16, 24, 0x800);
    fixture.section_word(names, 20, 32, names_bytes.len() as u64);
    let count_at = if bits == 64 { 60 } else { 48 };
    put16(&mut fixture.bytes, count_at, 0, endian);
    put16(&mut fixture.bytes, count_at + 2, SHN_XINDEX, endian);
    fixture.section_word(0, 20, 32, (names + 1) as u64);
    fixture.section_u32(0, 24, 40, names as u32);
    fixture.section_u32(5, 4, 4, SHT_SYMTAB_SHNDX);
    fixture.section_u32(5, 24, 40, 4);
    fixture.section_word(5, 16, 24, 0xf00);
    fixture.section_word(5, 20, 32, 12);
    fixture.section_word(5, 36, 56, 4);
    put32(&mut fixture.bytes, 0xf04, target as u32, endian);
    fixture
}

#[test]
fn elf_extended_counts_and_symbol_indices_resolve_in_all_profiles() {
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            for relocatable in [false, true] {
                let fixture = extended_fixture(bits, endian, relocatable);
                let record = fixture.entry(1) as u64;
                let (image, table) = fixture.inspect().unwrap();
                for (suffix, value, offset, len) in [
                    (
                        "SectionHeaderCount",
                        u64::from(SHN_ABS) + 2,
                        if bits == 64 { 32 } else { 20 },
                        u64::from(bits / 8),
                    ),
                    (
                        "SectionNameIndex",
                        u64::from(SHN_ABS) + 1,
                        if bits == 64 { 40 } else { 24 },
                        4,
                    ),
                ] {
                    let field = image
                        .fields
                        .iter()
                        .find(|field| field.name.strip_prefix("ELF.") == Some(suffix))
                        .unwrap();
                    assert_eq!(field.value, value);
                    assert_eq!(field.range.offset.get(), (SECTIONS + offset) as u64);
                    assert_eq!(field.range.len, len);
                }
                let expected = if relocatable {
                    SymbolTarget::File(FileOffset::new(TEXT as u64 + 8))
                } else {
                    SymbolTarget::Virtual(VirtualAddress::new(BASE + TEXT as u64 + 8))
                };
                assert_eq!(
                    named(&table, "extended").record.offset,
                    FileOffset::new(record)
                );
                assert_eq!(named(&table, "extended").target, expected);
                assert_eq!(named(&table, "absolute").target, SymbolTarget::Unavailable);
                assert!(named(&table, "absolute").detail.contains("absolute value"));
            }
        }
    }
}

#[test]
fn elf_malformed_extended_index_tables_preserve_valid_header_mappings() {
    for (mutation, expected) in [
        (0, "ELF index table must link to a symbol table"),
        (1, "duplicate ELF symbol section index table"),
        (2, "ELF index table must contain one word per symbol"),
        (3, "missing or invalid ELF extended symbol section index"),
        (4, "ELF index table has a value for a non-extended symbol"),
    ] {
        let mut fixture = extended_fixture(64, Endian::Big, false);
        match mutation {
            0 => fixture.section_u32(5, 24, 40, 5),
            1 => {
                let at = fixture.section(5);
                fixture.bytes.copy_within(at..at + 64, at + 64);
            }
            2 => fixture.section_word(5, 20, 32, 8),
            3 => put32(&mut fixture.bytes, 0xf04, u32::MAX, Endian::Big),
            _ => put32(&mut fixture.bytes, 0xf08, u32::from(SHN_ABS), Endian::Big),
        }
        let mut document = Document::new(MemorySource::new(fixture.bytes));
        let image = formats::inspect(&mut document, None).unwrap().unwrap();
        assert_eq!(
            image.va_to_file(VirtualAddress::new(BASE + TEXT as u64)),
            Ok(FileOffset::new(TEXT as u64))
        );
        match (mutation, symbols::inspect(&mut document, &image)) {
            // The index of one symbol costs only the place of that symbol.
            (3 | 4, Ok(table)) => {
                let name = if mutation == 3 {
                    "extended"
                } else {
                    "absolute"
                };
                assert_eq!(named(&table, name).target, SymbolTarget::Unavailable);
                assert!(named(&table, name).detail.contains(expected));
            }
            (0..=2, Err(FormatError::Invalid { message, .. })) => assert_eq!(message, expected),
            (_, result) => panic!("mutation {mutation}: {result:?}"),
        }
    }
}

#[test]
fn sectionless_and_versioned_images_report_coverage_instead_of_false_completeness() {
    let mut fixture = build_fixture(64, Endian::Little, true, &base_specs());
    put64(&mut fixture.bytes, 40, 0, Endian::Little);
    put16(&mut fixture.bytes, 60, 0, Endian::Little);
    let (_, table) = fixture.inspect().unwrap();
    assert!(table.entries.is_empty());
    assert!(table.notes.iter().any(|note| note.contains("PT_DYNAMIC")));
    let mut fixture = build_fixture(64, Endian::Little, true, &base_specs());
    put16(&mut fixture.bytes, 60, 6, Endian::Little);
    fixture.section_u32(5, 4, 4, 0x6fff_ffff);
    let (_, table) = fixture.inspect().unwrap();
    assert!(
        table
            .notes
            .iter()
            .any(|note| note.contains("different unresolved symbol versions"))
    );
}

#[test]
fn padded_entries_use_declared_stride_without_reading_padding_as_symbols() {
    let specs = [Spec {
        name: b"padded",
        value: BASE + TEXT as u64,
        size: 4,
        info: 0x12,
        other: 0,
        section: 1,
    }];
    for bits in [32, 64] {
        let mut fixture = build_fixture(bits, Endian::Little, false, &specs);
        let normal = fixture.entry_size();
        let stride = normal + 8;
        fixture
            .bytes
            .copy_within(SYMBOLS + normal..SYMBOLS + normal * 2, SYMBOLS + stride);
        fixture.bytes[SYMBOLS + normal..SYMBOLS + stride].fill(0xff);
        fixture.section_word(4, 20, 32, (2 * stride) as u64);
        fixture.section_word(4, 36, 56, stride as u64);
        let (_, table) = fixture.inspect().unwrap();
        assert_eq!(table.entries.len(), 1);
        assert_eq!(table.entries[0].name, "padded");
        assert_eq!(
            table.entries[0].record.offset,
            FileOffset::new((SYMBOLS + stride) as u64)
        );
        assert_eq!(table.entries[0].record.len, normal as u64);
    }
}

/// The section headers with another distance between them, and empty headers
/// after the last one.
fn with_section_table(fixture: &mut Fixture, stride: usize, count: usize) {
    let wide = fixture.bits == 64;
    let (size, fields) = if wide { (64, 58) } else { (40, 46) };
    let old = u16_at(&fixture.bytes, fields + 2, fixture.endian);
    let at = fixture.bytes.len().next_multiple_of(8);
    fixture.bytes.resize(at + stride * count, 0);
    for index in 0..usize::from(old) {
        let header = fixture.section(index);
        fixture
            .bytes
            .copy_within(header..header + size, at + index * stride);
        fixture.bytes[at + index * stride + size..at + (index + 1) * stride].fill(0xff);
    }
    if wide {
        put64(&mut fixture.bytes, 40, at as u64, fixture.endian);
    } else {
        put32(&mut fixture.bytes, 32, at as u32, fixture.endian);
    }
    for (field, value) in [(fields, stride), (fields + 2, count)] {
        put16(&mut fixture.bytes, field, value as u16, fixture.endian);
    }
}

#[test]
fn symbols_do_not_depend_on_the_layout_of_the_section_table() {
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            let build = || build_fixture(bits, endian, false, &base_specs());
            let (_, expected) = build().inspect().unwrap();
            assert!(!expected.entries.is_empty());
            // The last two are larger than one block, with and without padding.
            for (padding, count) in [(24, 12), (0, 5000), (24, 5000)] {
                let mut fixture = build();
                let stride = padding + if bits == 64 { 64 } else { 40 };
                with_section_table(&mut fixture, stride, count);
                let (_, table) = fixture.inspect().unwrap();
                assert_eq!(table.entries, expected.entries, "{bits} {stride} {count}");
            }
        }
    }
}

#[test]
fn a_widely_padded_section_table_costs_only_its_headers() {
    use std::{cell::Cell, io, rc::Rc};

    const TABLE: u64 = 0x10000;
    /// The fixture with its section headers `stride` bytes apart.
    struct Sparse {
        bytes: Vec<u8>,
        stride: u64,
        count: u64,
        read: Rc<Cell<usize>>,
    }
    impl ByteSource for Sparse {
        fn len(&self) -> u64 {
            TABLE + self.count * self.stride
        }

        fn read_at(&mut self, at: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            self.read.set(self.read.get() + out.len());
            for (at, byte) in (at.get()..).zip(&mut *out) {
                let index = at.checked_sub(TABLE).map_or(at, |at| {
                    let (section, within) = (at / self.stride, at % self.stride);
                    if section < 5 && within < 64 {
                        SECTIONS as u64 + section * 64 + within
                    } else {
                        u64::MAX
                    }
                });
                *byte = usize::try_from(index)
                    .ok()
                    .and_then(|index| self.bytes.get(index))
                    .copied()
                    .unwrap_or(0);
            }
            Ok(out.len())
        }
    }
    // Below and above the count from which small padding is read too. The last
    // table is larger than all that the reader may take.
    for (stride, count) in [(8481, 600), (8481, 8481), (4096, 0xfeff_u16)] {
        let mut bytes = build_fixture(64, Endian::Little, false, &base_specs()).bytes;
        put64(&mut bytes, 40, TABLE, Endian::Little);
        put16(&mut bytes, 58, stride, Endian::Little);
        put16(&mut bytes, 60, count, Endian::Little);
        let read = Rc::new(Cell::new(0));
        let mut document = Document::new(Sparse {
            bytes,
            stride: stride.into(),
            count: count.into(),
            read: read.clone(),
        });
        let image = formats::inspect(&mut document, None).unwrap().unwrap();
        read.set(0);
        let table = symbols::inspect(&mut document, &image).unwrap();
        assert_eq!(named(&table, "start").size, Some(8));
        let headers = usize::from(count) * 64;
        assert!(read.get() < headers + 0x4000, "{count}: {}", read.get());
    }
}

fn arm_navigation_fixture(thumb_entry: bool) -> Fixture {
    let specs = [
        Spec {
            name: b"arm_fn",
            value: BASE + TEXT as u64,
            size: 4,
            info: 0x12,
            other: 0,
            section: 1,
        },
        Spec {
            name: b"thumb_fn",
            value: BASE + TEXT as u64 + 9,
            size: 4,
            info: 0x12,
            other: 0,
            section: 1,
        },
        Spec {
            name: b"data",
            value: BASE + TEXT as u64 + 32,
            size: 4,
            info: 0x11,
            other: 0,
            section: 1,
        },
        Spec {
            name: b"missing",
            value: 0,
            size: 0,
            info: 0x12,
            other: 0,
            section: 0,
        },
    ];
    let mut fixture = build_fixture(32, Endian::Little, true, &specs);
    put16(&mut fixture.bytes, 18, 40, Endian::Little);
    put32(
        &mut fixture.bytes,
        24,
        BASE as u32 + TEXT as u32 + if thumb_entry { 9 } else { 0 },
        Endian::Little,
    );
    put32(&mut fixture.bytes, TEXT, 0xe1a0_0000, Endian::Little);
    fixture.bytes[TEXT + 8..TEXT + 12].copy_from_slice(&[0, 0xbf, 0x70, 0x47]);
    fixture
}

fn navigation_editor(fixture: Fixture) -> Editor<MemorySource> {
    Editor::new(Document::new(MemorySource::new(fixture.bytes)), false)
}

fn symbol_index(editor: &mut Editor<MemorySource>, name: &str) -> usize {
    editor.refresh_symbols();
    editor
        .symbols()
        .unwrap()
        .entries
        .iter()
        .position(|symbol| symbol.name == name)
        .unwrap()
}

fn follow_symbol(editor: &mut Editor<MemorySource>, name: &str) {
    let index = symbol_index(editor, name);
    editor.dispatch(Command::GotoSymbol(index)).unwrap();
}

#[test]
fn symbol_navigation_switches_arm_and_thumb_without_creating_user_overrides() {
    for thumb_entry in [false, true] {
        let mut editor = navigation_editor(arm_navigation_fixture(thumb_entry));
        follow_symbol(&mut editor, "thumb_fn");
        assert_eq!(editor.cursor().get(), TEXT as u64 + 8);
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
        assert!(!editor.decode_context().overridden);
        editor.dispatch(Command::MoveCode(1)).unwrap();
        assert_eq!(editor.cursor().get(), TEXT as u64 + 10);
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
        editor.dispatch(Command::Move(-2)).unwrap();
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
        follow_symbol(&mut editor, "arm_fn");
        assert_eq!(editor.cursor().get(), TEXT as u64);
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
        assert!(!editor.decode_context().overridden);
        let arm = named(editor.symbols().unwrap(), "arm_fn");
        assert_eq!(
            arm.target,
            SymbolTarget::Arm(VirtualAddress::new(BASE + TEXT as u64))
        );
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(
            editor.cursor().get(),
            TEXT as u64 + if thumb_entry { 8 } else { 0 }
        );
        assert_eq!(
            editor.decode_context().mode,
            Some(if thumb_entry {
                DecodeMode::Thumb
            } else {
                DecodeMode::Arm
            })
        );
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn explicit_decoder_mode_wins_over_symbol_hints_and_auto_clears_the_hint() {
    for mode in [DecodeMode::Arm, DecodeMode::Thumb, DecodeMode::X86_64] {
        let mut editor = navigation_editor(arm_navigation_fixture(false));
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        for name in ["thumb_fn", "arm_fn"] {
            follow_symbol(&mut editor, name);
            assert_eq!(editor.decode_context().mode, Some(mode));
            assert!(editor.decode_context().overridden);
        }
        follow_symbol(&mut editor, "thumb_fn");
        editor.dispatch(Command::SetDecodeMode(None)).unwrap();
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
        assert!(!editor.decode_context().overridden);
        editor
            .dispatch(Command::SetEndian(Some(Endian::Big)))
            .unwrap();
        follow_symbol(&mut editor, "thumb_fn");
        assert_eq!(editor.decode_context().endian, Endian::Big);
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
    }
}

#[test]
fn successful_untyped_symbol_and_absolute_navigation_clear_only_the_hint() {
    for command in [
        Command::Goto(FileOffset::new(TEXT as u64)),
        Command::GotoVirtual(VirtualAddress::new(BASE + TEXT as u64)),
        Command::GotoEntry,
        Command::GotoRegion(0),
        Command::GotoSymbol(2),
        Command::GotoSymbolRecord(1),
        Command::SetDecodeMode(None),
    ] {
        let mut editor = navigation_editor(arm_navigation_fixture(false));
        follow_symbol(&mut editor, "thumb_fn");
        editor.dispatch(command).unwrap();
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
        assert!(!editor.decode_context().overridden);
    }
}

#[test]
fn failed_navigation_preserves_symbol_hint_cursor_and_explicit_override() {
    for explicit in [None, Some(DecodeMode::X86_64)] {
        let mut fixture = arm_navigation_fixture(false);
        put32(&mut fixture.bytes, 24, 0xdead_0000, Endian::Little);
        let mut editor = navigation_editor(fixture);
        editor.dispatch(Command::SetDecodeMode(explicit)).unwrap();
        follow_symbol(&mut editor, "thumb_fn");
        let cursor = editor.cursor();
        let context = editor.decode_context();
        for command in [
            Command::GotoSymbol(3),
            Command::GotoSymbol(usize::MAX),
            Command::GotoSymbolRecord(usize::MAX),
            Command::GotoVirtual(VirtualAddress::new(u64::MAX)),
            Command::GotoRegion(usize::MAX),
            Command::GotoEntry,
            Command::SelectSlice(0),
            Command::FollowBranch(0),
            Command::ReturnBranch,
        ] {
            assert!(editor.dispatch(command).is_err());
            assert_eq!(editor.cursor(), cursor);
            assert_eq!(editor.decode_context(), context);
        }
    }
}

#[test]
fn logical_generation_and_raw_invalidation_discard_symbol_hints() {
    let mut editor = navigation_editor(arm_navigation_fixture(false));
    editor.dispatch(Command::BeginEdit).unwrap();
    follow_symbol(&mut editor, "thumb_fn");
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x300), b"x")
        .unwrap();
    assert_eq!(editor.decode_context().mode, None);
    editor.refresh_analysis();
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
    assert!(editor.symbols().is_none());
    follow_symbol(&mut editor, "thumb_fn");
    editor.dispatch(Command::Undo).unwrap();
    editor.refresh_analysis();
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
    follow_symbol(&mut editor, "thumb_fn");
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor.refresh_analysis();
    assert_eq!(editor.decode_context().mode, None);
    editor.dispatch(Command::SetRaw(false)).unwrap();
    editor.refresh_analysis();
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
    follow_symbol(&mut editor, "thumb_fn");
    editor.complete_save(MemorySource::new(arm_navigation_fixture(false).bytes));
    editor.refresh_analysis();
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
}

#[test]
fn branch_return_restores_automatic_symbol_mode_without_turning_it_into_override() {
    for start_mode in [DecodeMode::Arm, DecodeMode::Thumb] {
        let mut fixture = arm_navigation_fixture(start_mode == DecodeMode::Arm);
        let (name, destination, exchanged) = if start_mode == DecodeMode::Arm {
            put32(&mut fixture.bytes, TEXT, 0xfa00_0000, Endian::Little);
            ("arm_fn", TEXT + 8, DecodeMode::Thumb)
        } else {
            fixture.bytes[TEXT + 8..TEXT + 12].copy_from_slice(&[0, 0xf0, 0, 0xe8]);
            put32(&mut fixture.bytes, TEXT + 12, 0xe1a0_0000, Endian::Little);
            ("thumb_fn", TEXT + 12, DecodeMode::Arm)
        };
        let mut editor = navigation_editor(fixture);
        follow_symbol(&mut editor, name);
        let source = editor.cursor();
        let before = editor.decode_context();
        editor.code_rows(1).unwrap();
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor().get(), destination as u64);
        assert_eq!(editor.decode_context().mode, Some(exchanged));
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), source);
        assert_eq!(editor.decode_context(), before);
        assert!(!editor.decode_context().overridden);
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.decode_context().mode, Some(exchanged));
    }
}

#[test]
fn same_isa_branch_keeps_hint_and_changed_generation_prevents_hint_resurrection() {
    let mut fixture = arm_navigation_fixture(true);
    put32(&mut fixture.bytes, TEXT, 0xea00_0000, Endian::Little);
    put32(&mut fixture.bytes, TEXT + 8, 0xe1a0_0000, Endian::Little);
    let mut editor = navigation_editor(fixture);
    follow_symbol(&mut editor, "arm_fn");
    editor.code_rows(1).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
    assert!(!editor.decode_context().overridden);
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
    assert!(!editor.decode_context().overridden);
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x300), b"x")
        .unwrap();
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
    assert!(!editor.decode_context().overridden);
}

#[test]
fn every_symbol_target_requires_the_mapped_byte_to_remain_inside_the_slice() {
    let (mut image, _) = arm_navigation_fixture(false).inspect().unwrap();
    let address = VirtualAddress::new(BASE + TEXT as u64);
    let targets = [
        SymbolTarget::Virtual(address),
        SymbolTarget::Arm(address),
        SymbolTarget::Thumb(VirtualAddress::new(address.get() | 1)),
        SymbolTarget::ImportSlot(address),
        SymbolTarget::File(FileOffset::new(TEXT as u64)),
    ];
    for target in targets {
        assert_eq!(
            target.file_offset(&image).unwrap(),
            FileOffset::new(TEXT as u64)
        );
    }
    image.slice.len = TEXT as u64;
    for target in targets {
        assert_eq!(
            target.file_offset(&image),
            Err(formats::AddressError::Unmapped)
        );
    }
    image.slice.offset = FileOffset::new(TEXT as u64 + 1);
    image.slice.len = 0x100;
    for target in targets {
        assert_eq!(
            target.file_offset(&image),
            Err(formats::AddressError::Unmapped)
        );
    }
}

#[test]
fn navigation_return_restores_symbol_state_when_the_file_offset_is_unchanged() {
    let mut editor = navigation_editor(arm_navigation_fixture(false));
    editor.refresh_analysis();
    let thumb = FileOffset::new(TEXT as u64 + 8);
    editor.dispatch(Command::Goto(thumb)).unwrap();
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
    follow_symbol(&mut editor, "thumb_fn");
    assert_eq!(editor.cursor(), thumb);
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));

    assert!(matches!(
        editor.dispatch(Command::ReturnNavigation).unwrap(),
        crate::Effect::RestoreNavigation(_)
    ));
    assert_eq!(editor.cursor(), thumb);
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
    assert!(!editor.decode_context().overridden);
    assert!(!editor.document().is_dirty());
}

#[path = "elf_dynamic_tests.rs"]
mod dynamic;

#[test]
fn every_stored_elf_symbol_entry_has_a_symtab_row() {
    use crate::elf_structure_fixtures as structures;

    for bits in [32, 64] {
        for big in [false, true] {
            for file_type in [1, 2] {
                let bytes = structures::elf(bits, big, file_type);
                let mut document = Document::new(MemorySource::new(bytes));
                let image = formats::inspect(&mut document, None).unwrap().unwrap();
                let table = symbols::inspect(&mut document, &image).unwrap();
                let rows = table.elf_rows();
                // HIEW 8.63 SymTbl lists all five entries of section 4, the null one too.
                assert_eq!(
                    rows.iter()
                        .map(|row| (row.table, row.index, row.name.as_str()))
                        .collect::<Vec<_>>(),
                    [
                        (4, 0, ""),
                        (4, 1, "target"),
                        (4, 2, "tls"),
                        (4, 3, "absolute"),
                        (4, 4, "common"),
                    ],
                    "ELF{bits} big={big} type {file_type}"
                );
                assert_eq!(rows[0].symbol, None);
                assert_eq!((rows[3].section, rows[3].value), (0xfff1, 0x1234));
                assert_eq!((rows[2].binding, rows[2].kind), (1, 6));
                let stride = if bits == 64 { 24 } else { 16 };
                for row in rows {
                    let at = structures::SYMBOLS + row.index as usize * stride;
                    assert_eq!(row.record.offset, FileOffset::new(at as u64));
                    if let Some(symbol) = row.symbol {
                        assert_eq!(table.entries[symbol].name, row.name);
                        assert_eq!(table.entries[symbol].record, row.record);
                    }
                }
            }
        }
    }
}
