//! The instruction set plugins of `plugins/`: their packed modules decode the
//! known-answer vectors of GNU objdump, and the header of a file selects the
//! decoder and its profile.

use std::sync::Arc;

use hiewbie_core::extensions::Artifact;
use hiewbie_core::formats::VirtualAddress;
use hiewbie_core::instructions::{ContributedName, CpuProfile, DecodeMode, DecodeStatus};
use hiewbie_core::raw_detection::RawDetection;
use hiewbie_core::{Command, Document, Editor, FileOffset, MemorySource, ViewMode};

use super::machine::{load, open, profile, texts};
use super::*;

#[path = "../../../../tests/fixtures/isa_images.rs"]
mod images;

use images::{ELF_CODE, ELF_OFFSET, Header, PE_CODE, PE_OFFSET, TE_CODE, TE_OFFSET};

const RISCV: &[u8] = include_bytes!("../../../../plugins/riscv/riscv.hxe");

fn plugin(bytes: &[u8]) -> Arc<Plugin> {
    let Descriptor::Analysis(manifest) = Artifact::parse(bytes).unwrap().descriptor else {
        panic!("expected a plugin");
    };
    Arc::new(Plugin::load(bytes, &manifest).unwrap())
}

/// An editor in Code on raw `bytes` at `base`, with a named decoder and
/// profile of the plugin.
fn raw(plugin: &Arc<Plugin>, bytes: Vec<u8>, base: u64, cpu: &str) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    load(&mut editor, vec![plugin.clone()]);
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(base)))
        .unwrap();
    let architecture = &editor.contributed_architectures()[0];
    let mode = DecodeMode::Contributed(architecture.name);
    let cpu = architecture
        .profiles
        .iter()
        .find(|declared| declared.name.local() == cpu)
        .map(|declared| CpuProfile::Contributed(declared.name))
        .unwrap();
    editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
    editor.dispatch(Command::SetCpuProfile(Some(cpu))).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}

/// The vectors of one CPU profile: its name, the bytes of all its rows, and
/// the hexadecimal bytes and text of each.
type Vectors<'a> = (&'a str, Vec<u8>, Vec<(&'a str, &'a str)>);

/// Decode the vectors of `tests/fixtures/<isa>-decode.tsv` in one file for
/// each profile. Returns how many there are.
fn vectors(module: &[u8], table: &str) -> usize {
    let plugin = plugin(module);
    let mut profiles: Vec<Vectors<'_>> = Vec::new();
    for line in table.lines().filter(|line| !line.starts_with('#')) {
        let mut fields = line.split('\t');
        let (cpu, hex, text) = (
            fields.next().unwrap(),
            fields.next().unwrap(),
            fields.next().unwrap(),
        );
        if profiles.last().is_none_or(|(last, ..)| *last != cpu) {
            profiles.push((cpu, Vec::new(), Vec::new()));
        }
        let (_, bytes, rows) = profiles.last_mut().unwrap();
        for at in (0..hex.len()).step_by(2) {
            bytes.push(u8::from_str_radix(&hex[at..at + 2], 16).unwrap());
        }
        rows.push((hex, text));
    }
    let mut count = 0;
    for (cpu, bytes, expected) in profiles {
        let mut editor = raw(&plugin, bytes, 0x10000, cpu);
        let mut address = 0x10000;
        for expected in expected.chunks(250) {
            let start = FileOffset::new(address - 0x10000);
            editor.dispatch(Command::Goto(start)).unwrap();
            let rows = editor.code_rows(expected.len()).unwrap();
            assert_eq!(rows.len(), expected.len());
            for (row, (hex, text)) in rows.iter().zip(expected) {
                let place = format!("{cpu} {address:x}: {hex} {text}");
                assert_eq!(row.instruction.address.get(), address, "{place}");
                assert_eq!(row.instruction.length * 2, hex.len(), "{place}");
                if *text == "?" {
                    assert_eq!(row.instruction.status, DecodeStatus::Unknown, "{place}");
                } else {
                    assert_eq!(row.instruction.display_text().to_string(), *text, "{place}");
                }
                address += row.instruction.length as u64;
                count += 1;
            }
        }
    }
    count
}

/// Rows of `code` with their addresses, from a short listing.
fn rows(code: u64, listing: &[(u64, &str)]) -> Vec<(u64, String)> {
    let listing = listing.iter().map(|(at, text)| {
        let text = match text.split_once('@') {
            Some((start, target)) => {
                let target = u64::from_str_radix(target, 16).unwrap();
                format!("{start}{:#x}", code + target)
            }
            None => (*text).to_owned(),
        };
        (code + at, text)
    });
    listing.collect()
}

fn unknown(bytes: &str) -> String {
    format!("db {bytes} ; unknown to the extension")
}

#[test]
fn riscv_instructions_have_the_text_of_objdump() {
    let table = include_str!("../../../../tests/fixtures/riscv-decode.tsv");
    assert!(vectors(RISCV, table) > 2500);
}

#[test]
fn a_riscv_header_selects_the_profile() {
    let wide = [
        (0x00, "jal @c"),
        (0x04, "beqz a0,@0"),
        (0x08, "li a0,5"),
        (0x0a, "ret"),
        (0x0c, "addi sp,sp,-16"),
        (0x10, "ld a5,8(sp)"),
        (0x14, "ecall"),
        (0x18, "j @0"),
    ];
    let ld = unknown("0x83, 0x37, 0x81, 0x00");
    let mut narrow = wide;
    narrow[5].1 = &ld;
    let (li, ret) = (unknown("0x15, 0x45"), unknown("0x82, 0x80"));
    let mut plain = wide;
    (plain[2].1, plain[3].1) = (&li, &ret);
    let elf = |wide, flags| {
        let header = Header {
            machine: images::EM_RISCV,
            wide,
            big: false,
            flags,
        };
        images::elf(header, &images::RISCV)
    };
    let pe = |machine, wide| images::pe(machine, wide, &images::RISCV);
    let te = images::te(images::PE_RISCV64, &images::RISCV);
    for (image, offset, code, cpu, listing) in [
        (elf(true, 5), ELF_OFFSET, ELF_CODE, "rv64gc", &wide),
        (elf(false, 1), ELF_OFFSET, ELF_CODE, "rv32gc", &narrow),
        (elf(true, 4), ELF_OFFSET, ELF_CODE, "rv64g", &plain),
        (elf(false, 0), ELF_OFFSET, ELF_CODE, "rv32g", &{
            let mut rows = plain;
            rows[5].1 = &ld;
            rows
        }),
        (
            pe(images::PE_RISCV64, true),
            PE_OFFSET,
            PE_CODE,
            "rv64gc",
            &wide,
        ),
        (
            pe(images::PE_RISCV32, false),
            PE_OFFSET,
            PE_CODE,
            "rv32gc",
            &narrow,
        ),
        (te, TE_OFFSET, TE_CODE, "rv64gc", &wide),
    ] {
        let mut editor = open(image.clone(), vec![plugin(RISCV)], offset);
        assert!(
            editor.machine_decoder().is_some(),
            "{cpu} at {code:x}: {:?}",
            editor
                .executable()
                .map(|image| (image.format, image.machine))
        );
        assert_eq!(
            texts(&mut editor, listing.len()),
            rows(code, listing),
            "{cpu}"
        );
        assert_eq!(profile(&editor), Some(cpu));
        // Without the plugin the file shows its raw bytes.
        let mut plain = open(image, Vec::new(), offset);
        assert_eq!(plain.decode_context().mode, None);
        assert!(plain.code_rows(4).is_err());
    }
}

#[test]
fn a_riscv_instruction_at_the_end_of_the_file_is_truncated() {
    let plugin = plugin(RISCV);
    for (bytes, length) in [
        (&[0x13][..], 1),
        (&[0x13, 0x01, 0x01], 3),
        // The start of a 48-bit and of a 176-bit encoding.
        (&[0x1f, 0, 0, 0, 0], 5),
        (
            &[
                0x7f, 0x60, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17,
            ],
            19,
        ),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0, "rv64gc");
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].instruction.status, DecodeStatus::Truncated);
        assert_eq!(rows[0].instruction.length, length);
    }
}

#[test]
fn detected_raw_riscv_code_uses_the_loaded_decoder() {
    for (bytes, cpu, first) in [
        (
            &include_bytes!("../../../../tests/fixtures/raw_code/riscv64-c.bin")[..],
            "rv64gc",
            "rv64",
        ),
        (
            &include_bytes!("../../../../tests/fixtures/raw_code/riscv32-c.bin")[..],
            "rv32gc",
            "rv32",
        ),
    ] {
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false);
        editor.set_raw_detection(RawDetection::STANDARD).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.refresh_analysis();
        let found = editor.raw_candidate().unwrap();
        assert_eq!(found.architecture.decode_mode(), None, "{first}");
        // Without the plugin the raw default applies, as before.
        assert_eq!(editor.automatic_decode_mode(), Some(DecodeMode::X86_32));

        load(&mut editor, vec![plugin(RISCV)]);
        let name = ContributedName::parse_architecture("riscv.riscv").unwrap();
        assert_eq!(
            editor.automatic_decode_mode(),
            Some(DecodeMode::Contributed(name))
        );
        assert_eq!(profile(&editor), Some(cpu));
        let rows = editor.code_rows(20).unwrap();
        assert!(
            rows.iter()
                .all(|row| row.instruction.status == DecodeStatus::Decoded),
            "{first}"
        );
        // An explicit choice wins, and Auto returns to the detected one.
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
            .unwrap();
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_64));
        editor.dispatch(Command::SetDecodeMode(None)).unwrap();
        assert_eq!(
            editor.decode_context().mode,
            Some(DecodeMode::Contributed(name))
        );
        // The detection may also run after the plugins are loaded.
        editor.set_raw_detection(RawDetection::default()).unwrap();
        assert_eq!(editor.automatic_decode_mode(), Some(DecodeMode::X86_32));
        editor.set_raw_detection(RawDetection::STANDARD).unwrap();
        assert_eq!(profile(&editor), Some(cpu));
    }
}
