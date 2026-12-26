//! The instruction set plugins of `plugins/`: their packed modules decode the
//! known-answer vectors of other tools, and the header of a file selects the
//! decoder and its profile.

use std::sync::Arc;

use hiewbie_core::assembly::AssemblyError;
use hiewbie_core::extensions::Artifact;
use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{
    AddressOperand, ArmRevision, AssembleRequest, AssemblyReply, ContributedName,
    ContributedStatus, CpuProfile, DecodeMode, DecodeRequest, DecodeStatus, Decoders, DelaySlot,
};
use hiewbie_core::raw_detection::RawDetection;
use hiewbie_core::{
    AssemblyPadding, AssemblySpan, Command, Document, Editor, Error, FileOffset, MemorySource,
    ReferenceListProgress, ViewMode,
};

use super::machine::{load, open, profile, references, texts};
use super::*;

#[path = "../../../../tests/fixtures/avr_images.rs"]
mod avr_images;
#[path = "../../../../tests/fixtures/isa_images.rs"]
mod images;
#[path = "../../../../tests/fixtures/macho_images.rs"]
mod macho;
#[path = "../../../../tests/fixtures/macho_objects.rs"]
mod macho_objects;
#[path = "../../../../tests/fixtures/object_images.rs"]
mod objects;
/// The decoder of `plugins/pic`, compiled for the host so that the test of
/// every word needs no module call for each.
#[path = "../../../../plugins/pic/src/decode.rs"]
mod pic_decode;
/// The same for `plugins/xtensa`.
#[path = "../../../../plugins/xtensa/src/decode.rs"]
#[allow(dead_code, reason = "the module exports the rest")]
mod xtensa_decode;

use images::{ELF_CODE, ELF_OFFSET, Header, PE_CODE, PE_OFFSET, TE_CODE, TE_OFFSET};

const AVR: &[u8] = include_bytes!("../../../../plugins/avr/avr.hxe");
const LOONGARCH: &[u8] = include_bytes!("../../../../plugins/loongarch/loongarch.hxe");
const MIPS: &[u8] = include_bytes!("../../../../plugins/mips/mips.hxe");
const PPC: &[u8] = include_bytes!("../../../../plugins/ppc/ppc.hxe");
const RISCV: &[u8] = include_bytes!("../../../../plugins/riscv/riscv.hxe");
const SPARC: &[u8] = include_bytes!("../../../../plugins/sparc/sparc.hxe");
const S390: &[u8] = include_bytes!("../../../../plugins/s390/s390.hxe");
const EBPF: &[u8] = include_bytes!("../../../../plugins/ebpf/ebpf.hxe");
const EBC: &[u8] = include_bytes!("../../../../plugins/ebc/ebc.hxe");
const MOS6502: &[u8] = include_bytes!("../../../../plugins/mos6502/mos6502.hxe");
const GAMEBOY: &[u8] = include_bytes!("../../../../plugins/gameboy/gameboy.hxe");
const GBA: &[u8] = include_bytes!("../../../../plugins/gba/gba.hxe");
const IA64: &[u8] = include_bytes!("../../../../plugins/ia64/ia64.hxe");
const SUPERH: &[u8] = include_bytes!("../../../../plugins/superh/superh.hxe");
const W65816: &[u8] = include_bytes!("../../../../plugins/w65816/w65816.hxe");
const Z80: &[u8] = include_bytes!("../../../../plugins/z80/z80.hxe");
const MSP430: &[u8] = include_bytes!("../../../../plugins/msp430/msp430.hxe");
const CHIP8: &[u8] = include_bytes!("../../../../plugins/chip8/chip8.hxe");
const COSMAC: &[u8] = include_bytes!("../../../../plugins/cosmac/cosmac.hxe");
const TMS9900: &[u8] = include_bytes!("../../../../plugins/tms9900/tms9900.hxe");
const M6809: &[u8] = include_bytes!("../../../../plugins/m6809/m6809.hxe");
const MCS51: &[u8] = include_bytes!("../../../../plugins/mcs51/mcs51.hxe");
const PIC: &[u8] = include_bytes!("../../../../plugins/pic/pic.hxe");
const HUC6280: &[u8] = include_bytes!("../../../../plugins/huc6280/huc6280.hxe");
const PDP11: &[u8] = include_bytes!("../../../../plugins/pdp11/pdp11.hxe");
const ALPHA: &[u8] = include_bytes!("../../../../plugins/alpha/alpha.hxe");
const M68K: &[u8] = include_bytes!("../../../../plugins/m68k/m68k.hxe");
const XTENSA: &[u8] = include_bytes!("../../../../plugins/xtensa/xtensa.hxe");

fn plugin(bytes: &[u8]) -> Arc<Plugin> {
    let Descriptor::Analysis(manifest) = Artifact::parse(bytes).unwrap().descriptor else {
        panic!("expected a plugin");
    };
    Arc::new(Plugin::load(bytes, &manifest).unwrap())
}

/// An editor in Code on raw `bytes` at `base`, with a profile of the plugin's
/// first decoder, or with `decoder.profile`. `-` is a decoder without profiles.
fn raw(plugin: &Arc<Plugin>, bytes: Vec<u8>, base: u64, cpu: &str) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    load(&mut editor, vec![plugin.clone()]);
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(base)))
        .unwrap();
    let architectures = editor.contributed_architectures();
    let (decoder, cpu) = cpu
        .split_once('.')
        .unwrap_or((architectures[0].name.local(), cpu));
    let architecture = architectures
        .iter()
        .find(|loaded| loaded.name.local() == decoder)
        .unwrap();
    let mode = DecodeMode::Contributed(architecture.name);
    let cpu = architecture
        .profiles
        .iter()
        .find(|declared| declared.name.local() == cpu)
        .map(|declared| CpuProfile::Contributed(declared.name));
    assert_eq!(cpu.is_none(), architecture.profiles.is_empty());
    editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
    editor.dispatch(Command::SetCpuProfile(cpu)).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}

/// The vectors of one CPU profile: its name, the bytes of all its rows, and
/// the hexadecimal bytes and text of each.
type Vectors<'a> = (&'a str, Vec<u8>, Vec<(&'a str, &'a str)>);

/// Decode the vectors of `tests/fixtures/<isa>-decode.tsv` in one file for
/// each profile. Returns how many there are.
fn vectors(module: &[u8], table: &str) -> usize {
    vectors_at(0x10000, module, table)
}

/// The same with the first address of each file.
fn vectors_at(base: u64, module: &[u8], table: &str) -> usize {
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
        let mut editor = raw(&plugin, bytes, base, cpu);
        let mut address = base;
        for expected in expected.chunks(250) {
            let start = FileOffset::new(address - base);
            editor.dispatch(Command::Goto(start)).unwrap();
            let rows = editor.code_rows(expected.len()).unwrap();
            assert_eq!(rows.len(), expected.len());
            for (row, (hex, text)) in rows.iter().zip(expected) {
                let place = format!("{cpu} {address:x}: {hex} {text}");
                assert_eq!(row.instruction.address.get(), address, "{place}");
                assert_eq!(row.instruction.length * 2, hex.len(), "{place}");
                if *text == "?" {
                    let mark = row.instruction.status.mark();
                    assert!(matches!(mark, Some("#UNK" | "#UD")), "{place}: {mark:?}");
                } else {
                    // A comment of the plugin is not in the table.
                    let (shown, _) = row
                        .instruction
                        .text
                        .split_once(" ; ")
                        .unwrap_or((&row.instruction.text, ""));
                    assert_eq!(shown, *text, "{place}");
                }
                address += row.instruction.length as u64;
                count += 1;
            }
        }
    }
    count
}

/// The branches, calls, skips and data operands of the packed module, from the
/// last column of a table. `unit` is the number of bytes at one address of the
/// table. A profile is the name of the `cpu=` line, behind the one of its
/// decoder when the plugin has several. Returns how many targets there are.
fn targets_at(base: u64, unit: u64, module: &[u8], table: &str) -> usize {
    let plugin = plugin(module);
    // The bytes of a profile, and the place and the targets of each row.
    let mut profiles: Vec<(&str, Vec<u8>, Vec<_>)> = Vec::new();
    for line in table.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<_> = line.split('\t').collect();
        let [profile, hex, _, targets] = fields[..] else {
            panic!("{line}");
        };
        if profiles.last().is_none_or(|(last, ..)| *last != profile) {
            profiles.push((profile, Vec::new(), Vec::new()));
        }
        let (_, bytes, rows) = profiles.last_mut().unwrap();
        rows.push((bytes.len(), targets));
        for at in (0..hex.len()).step_by(2) {
            bytes.push(u8::from_str_radix(&hex[at..at + 2], 16).unwrap());
        }
    }
    let mut checked = 0;
    for (profile, bytes, rows) in profiles {
        let (decoder, cpu) = profile.split_once('.').unwrap_or(("", profile));
        let architecture = plugin
            .architectures()
            .iter()
            .find(|loaded| decoder.is_empty() || loaded.name.local() == decoder)
            .unwrap();
        let cpu = architecture
            .profiles
            .iter()
            .position(|declared| declared.name.local() == cpu);
        assert!(cpu.is_some(), "{profile}");
        for (at, expected) in rows {
            let request = DecodeRequest {
                architecture,
                profile: cpu,
                address: VirtualAddress::new(base + at as u64),
                before: &[],
                bytes: &bytes[at..bytes.len().min(at + 16)],
                endian: Endian::Little,
                count: 1,
                records: None,
            };
            let instruction = plugin
                .decode(&request, || Duration::ZERO)
                .unwrap()
                .remove(0);
            let targets: Vec<_> = instruction
                .targets
                .iter()
                .map(|target| {
                    let address = target.address.get() / unit;
                    // The table of a processor with addresses of bytes has
                    // them in hexadecimal.
                    if unit == 1 {
                        format!("{}:{address:x}", target.kind.name())
                    } else {
                        format!("{}:{address}", target.kind.name())
                    }
                })
                .collect();
            assert_eq!(targets.join(","), expected, "{profile} {at:x}");
            checked += targets.len();
        }
    }
    checked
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

/// `text` in a delay slot.
macro_rules! slot {
    ($text:literal) => {
        concat!($text, " ; delay slot")
    };
}

#[test]
fn a_slot_that_needs_a_taken_branch_is_conditional() {
    use DelaySlot::{Always, Conditional};
    let mips = |cpu, word: u32| (MIPS, cpu, word.to_le_bytes().to_vec(), vec![0; 4]);
    let sparc = |cpu, word: u32| (SPARC, cpu, word.to_be_bytes().to_vec(), vec![1, 0, 0, 0]);
    let superh = |cpu, word: u16| (SUPERH, cpu, word.to_le_bytes().to_vec(), vec![9, 0]);
    for ((module, cpu, branch, nop), name, slot) in [
        (mips("mips32r2", 0x1109_0001), "beq ", Some(Always)),
        (mips("mips32r2", 0x5109_0001), "beql ", Some(Conditional)),
        (mips("mips2", 0x5509_0001), "bnel ", Some(Conditional)),
        (mips("mips32r2", 0x0512_0001), "bltzall ", Some(Conditional)),
        (mips("mips4", 0x4502_0001), "bc1fl ", Some(Conditional)),
        // Release 6 removed them, and its compact branches have no slot.
        (mips("mips32r6", 0x5109_0001), "#UNK", None),
        (mips("mips32r6", 0xc800_0001), "bc ", None),
        (mips("mips32r6", 0x1109_0001), "beq ", Some(Always)),
        (sparc("v8", 0x1280_0002), "bne ", Some(Always)),
        (sparc("v8", 0x3280_0002), "bne,a ", Some(Conditional)),
        (sparc("v9", 0x3280_0002), "bne,a ", Some(Conditional)),
        (sparc("v9", 0x22ca_0002), "brz,a", Some(Conditional)),
        // A branch that is always taken never runs an annulled slot.
        (sparc("v8", 0x3080_0002), "b,a ", None),
        (sparc("v8", 0x1080_0002), "b ", Some(Always)),
        (superh("sh4", 0x8d01), "bt.s ", Some(Always)),
        (superh("sh4", 0x8901), "bt ", None),
    ] {
        let start = branch.len() as u64;
        let bytes = [branch, nop.clone(), nop].concat();
        let mut editor = raw(&plugin(module), bytes, 0x1000, cpu);
        let shown = editor.code_rows(3).unwrap();
        let slots: Vec<_> = shown.iter().map(|row| row.instruction.delay_slot).collect();
        let text = &shown[0].instruction.text;
        assert!(text.starts_with(name), "{cpu} {name}: {text}");
        assert_eq!(slots, [None, slot, None], "{cpu} {name}");
        let comment = slot.map_or(String::new(), |slot| format!(" ; {}", slot.comment()));
        let text = shown[1].instruction.display_text();
        assert_eq!(text, format!("nop{comment}"), "{cpu} {name}");
        // The branch is above the first row.
        editor
            .dispatch(Command::Goto(FileOffset::new(start)))
            .unwrap();
        let shown = editor.code_rows(1).unwrap();
        assert_eq!(shown[0].instruction.delay_slot, slot, "{cpu} {name}");
    }
}

#[test]
fn bytes_that_are_not_an_instruction_have_the_mark_of_their_reason() {
    let lddw = [0x18, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0];
    let template = [6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    for (module, cpu, bytes, mark, length) in [
        // What the architecture itself leaves undefined.
        (PPC, "ppc32", &[0, 0, 0, 0][..], "#UD", 4),
        (S390, "z15", &[0, 0], "#UD", 2),
        (SUPERH, "sh4", &[0xfd, 0xff], "#UD", 2),
        (IA64, "ia64.itanium", &template, "#UD", 16),
        (EBPF, "v4", &lddw, "#UD", 8),
        (MIPS, "mips64r6", &[0, 0, 0, 0x74], "#UD", 4),
        (GAMEBOY, "-", &[0xd3, 2], "#UD", 1),
        (M68K, "68000", &[0xa0, 0], "#UD", 2),
        (M68K, "68040", &[0xfe, 0], "#UD", 2),
        // BLX of ARMv5T in A32 and Thumb code.
        (GBA, "arm.-", &[0x33, 0xff, 0x2f, 0xe1], "#UD", 4),
        (GBA, "thumb.-", &[0x98, 0x47], "#UD", 2),
        (MOS6502, "6502", &[0x80, 2], "#UD", 1),
        (MOS6502, "65c02", &[0x44, 2], "#UD", 2),
        (HUC6280, "huc6280", &[0x1b, 2], "#UD", 1),
        // What only the decoder does not know.
        (PPC, "ppc32", &[4, 0, 0, 0], "#UNK", 4),
        (S390, "z15", &[0xff, 0, 0, 0, 0, 0], "#UNK", 6),
        (SUPERH, "sh4", &[0, 0], "#UNK", 2),
        (MIPS, "mips32r2", &[0, 0, 0, 0xfc], "#UNK", 4),
        (SPARC, "v8", &[0, 0x40, 0, 0], "#UNK", 4),
        (RISCV, "rv64gc", &[0x0b, 0, 0, 0], "#UNK", 4),
        (LOONGARCH, "la64", &[0, 0, 0, 0], "#UNK", 4),
        (ALPHA, "ev6", &[0, 0, 0, 4], "#UNK", 4),
        (EBPF, "v4", &[0xff, 0, 0, 0, 0, 0, 0, 0], "#UNK", 8),
        (EBC, "vm1", &[0x27, 0], "#UNK", 2),
        (M68K, "68000", &[0x49, 0xc0], "#UNK", 2),
        (XTENSA, "esp8266", &[0x36, 0x41, 0], "#UNK", 3),
        (XTENSA, "esp32s3", &[0xee, 0xc5, 0xef, 0xfc], "#UNK", 4),
        // An instruction without all of its bytes.
        (PPC, "ppc32", &[0x38, 0x60, 0], "#TRUNC", 3),
        (S390, "z15", &[0xe3], "#TRUNC", 1),
        (SUPERH, "sh4", &[9], "#TRUNC", 1),
        (MIPS, "mips32r2", &[0, 0], "#TRUNC", 2),
        (SPARC, "v8", &[1, 0], "#TRUNC", 2),
        (RISCV, "rv64gc", &[0x13, 0], "#TRUNC", 2),
        (LOONGARCH, "la64", &[0, 0], "#TRUNC", 2),
        (ALPHA, "ev6", &[0, 0], "#TRUNC", 2),
        (EBPF, "v4", &[0x95, 0], "#TRUNC", 2),
        (EBC, "vm1", &[4], "#TRUNC", 1),
        (XTENSA, "esp32", &[0x36, 0x41], "#TRUNC", 2),
        (XTENSA, "esp32s3", &[0x2e, 8, 0xcd], "#TRUNC", 3),
        (GAMEBOY, "-", &[0xc3, 0], "#TRUNC", 2),
        (GBA, "arm.-", &[0x2e, 0, 0], "#TRUNC", 3),
        (GBA, "thumb.-", &[0, 0xf0], "#TRUNC", 2),
        (GAMEBOY, "-", &[0xcb], "#TRUNC", 1),
        (MOS6502, "6502", &[0x4c, 0], "#TRUNC", 2),
        // A block transfer without the last byte of its length.
        (
            HUC6280,
            "huc6280",
            &[0x73, 0, 0x20, 0, 0x30, 0x10],
            "#TRUNC",
            6,
        ),
        (IA64, "ia64.itanium", &[0, 0, 0], "#TRUNC", 3),
        (M68K, "68000", &[0x4e], "#TRUNC", 1),
        (M68K, "68000", &[0x4e, 0xb9, 0], "#TRUNC", 3),
        // JMP R0, MUL outside the profile, which keeps its length, and CIS.
        (PDP11, "all", &[0x40, 0], "#UD", 2),
        (PDP11, "base", &[0x17, 0x70, 2, 0], "#UD", 4),
        (PDP11, "all", &[0x10, 0x7c], "#UNK", 2),
        // MED and XFC of the 11/60, FP11 maintenance, and a reserved word.
        (PDP11, "all", &[0x80, 0x7d], "#UNK", 2),
        (PDP11, "all", &[0xc0, 0x7d], "#UNK", 2),
        (PDP11, "all", &[0x03, 0xf0], "#UNK", 2),
        (PDP11, "all", &[0x00, 0x7c], "#UD", 2),
        (PDP11, "all", &[0x87], "#TRUNC", 1),
        (PDP11, "all", &[0xc0, 0x15], "#TRUNC", 2),
    ] {
        let mut editor = raw(&plugin(module), bytes.to_vec(), 0, cpu);
        let row = editor.code_rows(1).unwrap().remove(0).instruction;
        let place = format!("{cpu} {bytes:02x?}");
        // A reason of the plugin follows the mark.
        let (shown, _) = row.text.split_once(" ; ").unwrap_or((&row.text, ""));
        assert_eq!((shown, row.length), (mark, length), "{place}");
        assert_eq!(row.status.mark(), Some(mark), "{place}");
        // The mark has room next to the longest opcode at 80 columns.
        assert!(2 * row.length + mark.len() <= 40, "{place}");
    }
}

/// The row of bytes that the decoder does not know.
const UNKNOWN: &str = "#UNK";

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
    let ld = UNKNOWN.to_owned();
    let mut narrow = wide;
    narrow[5].1 = &ld;
    let (li, ret) = (UNKNOWN.to_owned(), UNKNOWN.to_owned());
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

/// The local name of the decoder in use.
fn decoder(editor: &Editor<MemorySource>) -> String {
    match editor.decode_context().mode {
        Some(DecodeMode::Contributed(name)) => name.local().to_owned(),
        mode => format!("{mode:?}"),
    }
}

/// A 32-bit big-endian ELF file of the o32 ABI.
fn mips_elf(entry: u64, flags: u32, code: &[u8]) -> Vec<u8> {
    let header = Header {
        machine: images::EM_MIPS,
        wide: false,
        big: true,
        flags,
    };
    images::elf_at(header, entry, code)
}

const EF_MIPS_ARCH_32R2: u32 = 0x7000_1000;
const EF_MIPS_MICROMIPS: u32 = 0x0200_0000;

#[test]
fn mips_instructions_have_the_text_of_objdump() {
    let table = include_str!("../../../../tests/fixtures/mips-decode.tsv");
    assert!(vectors(MIPS, table) > 10_000);
}

#[test]
fn a_mips_header_selects_the_profile_and_the_byte_order() {
    let wide = [
        (0x00, "jal @1c"),
        (0x04, slot!("li a0,5")),
        (0x08, "beqz v0,@0"),
        (0x0c, slot!("lw a1,8(sp)")),
        (0x10, "ld a2,16(sp)"),
        (0x14, "jr ra"),
        (0x18, slot!("nop")),
        (0x1c, "addiu sp,sp,-32"),
        (0x20, "j @0"),
        (0x24, slot!("sw ra,28(sp)")),
    ];
    let little = images::swapped(&images::MIPS, 4);
    // The architecture level of the ELF flags, the class and the n32 flag.
    for (flags, class, cpu) in [
        (0x0000_0000, false, "mips1"),
        (0x1000_0000, false, "mips2"),
        (0x2000_0000, true, "mips3"),
        (0x2000_0020, false, "mips3"),
        (0x2000_0000, false, "mips3o32"),
        (0x3000_0000, true, "mips4"),
        (0x3000_0000, false, "mips4o32"),
        (0x4000_0000, true, "mips5"),
        (0x5000_0000, false, "mips32"),
        (0x6000_0000, true, "mips64"),
        (0x7000_0000, false, "mips32r2"),
        (0x8000_0000, true, "mips64r2"),
        (0x9000_0000, false, "mips32r6"),
        (0xa000_0000, true, "mips64r6"),
    ] {
        for (machine, big) in [
            (images::EM_MIPS, true),
            (images::EM_MIPS, false),
            (images::EM_MIPS_RS3_LE, false),
        ] {
            let header = Header {
                machine,
                wide: class,
                big,
                flags,
            };
            let code = if big { &images::MIPS[..] } else { &little };
            let image = images::elf(header, code);
            let mut editor = open(image.clone(), vec![plugin(MIPS)], ELF_OFFSET);
            assert_eq!(profile(&editor), Some(cpu), "{flags:x}");
            let ld = UNKNOWN.to_owned();
            let mut listing = wide;
            if cpu == "mips2" {
                // The opcode was one of coprocessor 3 before MIPS III.
                listing[4].1 = "ldc3 $6,16(sp)";
            } else if cpu == "mips1" || cpu.starts_with("mips32") {
                listing[4].1 = &ld;
            }
            // Release 6 has JALR with the zero register in place of JR.
            let jr = UNKNOWN.to_owned();
            if cpu.ends_with("r6") {
                (listing[5].1, listing[6].1) = (&jr, "nop");
            }
            assert_eq!(
                texts(&mut editor, listing.len()),
                rows(ELF_CODE, &listing),
                "{cpu}, big {big}"
            );
            // Without the plugin the file shows its raw bytes.
            let mut plain = open(image, Vec::new(), ELF_OFFSET);
            assert_eq!(plain.decode_context().mode, None);
            assert!(plain.code_rows(4).is_err());
        }
    }
}

#[test]
fn a_mips_pe_image_selects_the_profile_of_its_machine() {
    for (machine, cpu) in images::PE_MIPS {
        let mut code = images::swapped(&images::MIPS, 4);
        // The two jumps of the fixture have the addresses of the ELF file.
        for (at, target) in [(0x00, 0x1c), (0x20, 0x00)] {
            let index = ((PE_CODE + target) >> 2) as u32;
            let opcode = u32::from(code[at + 3]) << 24;
            code[at..at + 4].copy_from_slice(&(opcode | index).to_le_bytes());
        }
        let image = images::pe(machine, false, &code);
        let mut editor = open(image, vec![plugin(MIPS)], PE_OFFSET);
        assert_eq!(profile(&editor), Some(cpu), "{machine:x}");
        assert_eq!(decoder(&editor), "mips");
        let shown = texts(&mut editor, 5);
        assert_eq!(shown[0], (PE_CODE, "jal 0x40101c".to_owned()));
        assert_eq!(shown[2], (PE_CODE + 8, "beqz v0,0x401000".to_owned()));
        assert_eq!(shown[4].1 == "ld a2,16(sp)", cpu != "mips1", "{cpu}");
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor().get(), PE_OFFSET + 0x1c);

        // An odd entry point is one of MIPS16 code.
        let mut code = images::MIPS16[images::MIPS16_FUNCTION as usize..].to_vec();
        code = images::swapped(&code, 2);
        let mut image = images::pe(machine, false, &code);
        image[0x68] |= 1;
        let mut editor = open(image, vec![plugin(MIPS)], PE_OFFSET);
        assert_eq!(decoder(&editor), "mips16");
        let shown = texts(&mut editor, 2);
        assert_eq!(shown[0], (PE_CODE, "addiu sp,-32".to_owned()));
        assert_eq!(shown[1], (PE_CODE + 2, "beqz v0,0x401000".to_owned()));
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor().get(), PE_OFFSET);
    }
}

#[test]
fn release_6_gives_old_mips_encodings_another_meaning() {
    let words = [0x2043_0002, 0x0085_1018, 0x7443_0010];
    let code: Vec<u8> = words
        .iter()
        .flat_map(|word: &u32| word.to_le_bytes())
        .collect();
    for (cpu, expected) in [
        ("mips32r2", ["addi v1,v0,2", UNKNOWN, "jalx 0x10c0040"]),
        ("mips32r6", ["beqc v0,v1,0x1000c", UNKNOWN, UNKNOWN]),
        (
            "mips64r6",
            ["beqc v0,v1,0x1000c", UNKNOWN, "daui v1,v0,0x10"],
        ),
    ] {
        let mut editor = raw(&plugin(MIPS), code.clone(), 0x10000, cpu);
        for ((_, text), expected) in texts(&mut editor, 3).iter().zip(expected) {
            assert!(text.starts_with(expected), "{cpu}: {text}");
        }
        // The compact branch has no delay slot.
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows[1].instruction.delay_slot, None, "{cpu}");
    }
}

#[test]
fn a_mips_jump_with_exchange_switches_the_decoder_and_back() {
    let mips = [
        (0x00, "jalx @10"),
        (0x04, slot!("nop")),
        (0x08, "beqz v0,@0"),
        (0x0c, slot!("nop")),
    ];
    // The branches of MIPS16e have no delay slot, only its jumps.
    let short = [
        (0x10, "addiu sp,-32"),
        (0x12, "beqz v0,@10"),
        (0x14, "lw a0,8(sp)"),
        (0x16, "jal @10"),
        (0x1a, slot!("nop")),
        (0x1c, "jalx @0"),
        (0x20, slot!("nop")),
        (0x22, "jr ra"),
        (0x24, slot!("nop")),
    ];
    let function = ELF_OFFSET + images::MIPS16_FUNCTION;
    let image = mips_elf(ELF_CODE, EF_MIPS_ARCH_32R2, &images::MIPS16);
    // Once with the decoder of the header, once with an explicit one.
    for explicit in [false, true] {
        let mut editor = open(image.clone(), vec![plugin(MIPS)], ELF_OFFSET);
        if explicit {
            let mode = editor.decode_context().mode;
            editor.dispatch(Command::SetDecodeMode(mode)).unwrap();
        }
        assert_eq!(decoder(&editor), "mips");
        assert_eq!(texts(&mut editor, 4), rows(ELF_CODE, &mips));
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor().get(), function);
        assert_eq!(decoder(&editor), "mips16");
        assert_eq!(texts(&mut editor, 9), rows(ELF_CODE, &short));
        // A call inside the function keeps the mode, and JALX leaves it.
        let numbers: Vec<Option<usize>> = editor
            .code_rows(9)
            .unwrap()
            .iter()
            .map(|row| row.branch_number)
            .collect();
        editor
            .dispatch(Command::FollowBranch(numbers[3].unwrap()))
            .unwrap();
        assert_eq!(editor.cursor().get(), function);
        assert_eq!(decoder(&editor), "mips16");
        let _ = editor.code_rows(9).unwrap();
        editor
            .dispatch(Command::FollowBranch(numbers[5].unwrap()))
            .unwrap();
        assert_eq!(editor.cursor().get(), ELF_OFFSET);
        assert_eq!(decoder(&editor), "mips");
        for (cursor, name) in [
            (function, "mips16"),
            (function, "mips16"),
            (ELF_OFFSET, "mips"),
        ] {
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(editor.cursor().get(), cursor);
            assert_eq!(decoder(&editor), name);
        }
    }
}

#[test]
fn a_reference_search_finds_calls_of_a_mips16_function() {
    let function = ELF_OFFSET + images::MIPS16_FUNCTION;
    let image = mips_elf(ELF_CODE, EF_MIPS_ARCH_32R2, &images::MIPS16);
    let mut editor = open(image, vec![plugin(MIPS)], function);
    // The 32-bit code calls it with JALX.
    let hit = |at: u64, bytes| (ELF_OFFSET + at, "Branch".to_owned(), bytes);
    assert_eq!(references(&mut editor, 4096), [hit(0x00, 4)]);
    let name = ContributedName::parse_architecture("mips.mips16").unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::Contributed(name))))
        .unwrap();
    assert_eq!(references(&mut editor, 4096), [hit(0x12, 2), hit(0x16, 4)]);
}

#[test]
fn an_odd_mips_entry_point_opens_its_instruction_mode() {
    let flags = EF_MIPS_ARCH_32R2 | EF_MIPS_MICROMIPS;
    let image = mips_elf(ELF_CODE | 1, flags, &images::MICROMIPS);
    let mut editor = open(image, vec![plugin(MIPS)], 0);
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.cursor().get(), ELF_OFFSET);
    assert_eq!(decoder(&editor), "micromips");
    assert_eq!(profile(&editor), Some("32"));
    let listing = [
        (0x00, "addiu sp,sp,-32"),
        (0x02, "beqz v0,@0"),
        (0x04, slot!("nop")),
        (0x06, "jal @0"),
        (0x0a, slot!("nop")),
        (0x0e, "bnezc a0,@0"),
        (0x12, "jr ra"),
        (0x14, slot!("nop")),
    ];
    assert_eq!(texts(&mut editor, 8), rows(ELF_CODE, &listing));
    // Each slot is also known at the top of the screen.
    for (at, text) in listing {
        editor
            .dispatch(Command::Goto(FileOffset::new(ELF_OFFSET + at)))
            .unwrap();
        assert_eq!(texts(&mut editor, 1), rows(ELF_CODE, &[(at, text)]));
    }

    // The same code without the flag is one of MIPS16.
    let image = mips_elf(ELF_CODE | 1, EF_MIPS_ARCH_32R2, &images::MICROMIPS);
    let editor = open(image, vec![plugin(MIPS)], ELF_OFFSET);
    assert_eq!(decoder(&editor), "mips16");
}

#[test]
fn a_mips_instruction_at_the_end_of_the_file_is_truncated() {
    let plugin = plugin(MIPS);
    for (cpu, bytes) in [
        ("mips.mips32r2", &[0x05, 0x00, 0x04][..]),
        // One byte, a jump, a prefix, and a 32-bit microMIPS instruction.
        ("mips16.32", &[0x00]),
        ("mips16.32", &[0x00, 0x18]),
        ("mips16.32", &[0x00, 0xf0, 0x00]),
        ("micromips.32", &[0x00]),
        ("micromips.32", &[0x00, 0x00, 0x00]),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0, cpu);
        editor
            .dispatch(Command::SetEndian(Some(Endian::Little)))
            .unwrap();
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows.len(), 1, "{cpu} {bytes:x?}");
        assert_eq!(rows[0].instruction.status, DecodeStatus::Truncated);
        assert_eq!(rows[0].instruction.length, bytes.len());
    }
}

#[test]
fn powerpc_instructions_have_the_text_of_objdump() {
    let table = include_str!("../../../../tests/fixtures/ppc-decode.tsv");
    assert!(vectors(PPC, table) > 14_000);
}

/// The listing of [`images::PPC`] with a profile.
fn ppc_rows(code: u64, cpu: &str) -> Vec<(u64, String)> {
    let mut listing = vec![
        (0x00, "bl @14"),
        (0x04, "cmpwi r3,0"),
        (0x08, "beq @0"),
        (0x0c, "ld r4,8(r1)"),
        (0x10, "blr"),
        (0x14, "stwu r1,-16(r1)"),
        (0x18, "mflr r0"),
        (0x1c, "vxor v2,v2,v2"),
        (0x20, "b @0"),
    ];
    if matches!(cpu, "ppc32" | "g4") {
        listing[3].1 = UNKNOWN;
    }
    if cpu == "ppc32" {
        listing[7].1 = UNKNOWN;
    }
    if cpu == "power10" {
        listing.push((0x24, "pli r3,1"));
    } else {
        listing.extend([(0x24, UNKNOWN), (0x28, "li r3,1")]);
    }
    rows(code, &listing)
}

#[test]
fn a_powerpc_header_selects_the_profile_and_the_byte_order() {
    let little = images::swapped(&images::PPC, 4);
    let code = |big| if big { &images::PPC[..] } else { &little };
    let mut files = Vec::new();
    for (machine, wide, big, flags, cpu) in [
        (images::EM_PPC, false, true, 0, "g4"),
        (images::EM_PPC, false, false, 0, "g4"),
        // The first and the second version of the 64-bit ABI.
        (images::EM_PPC64, true, true, 1, "power10"),
        (images::EM_PPC64, true, false, 2, "power10"),
    ] {
        let header = Header {
            machine,
            wide,
            big,
            flags,
        };
        let image = images::elf(header, code(big));
        files.push((image, ELF_OFFSET, ELF_CODE, cpu));
    }
    for machine in images::PE_PPC {
        let image = images::pe(machine, false, &little);
        files.push((image, PE_OFFSET, PE_CODE, "ppc32"));
    }
    for (kind, subtype, cpu) in [
        // All, the 601, the 750, the 7400, the 7450 and the 970.
        (images::CPU_TYPE_PPC, 0, "g4"),
        (images::CPU_TYPE_PPC, 1, "ppc32"),
        (images::CPU_TYPE_PPC, 9, "ppc32"),
        (images::CPU_TYPE_PPC, 10, "g4"),
        (images::CPU_TYPE_PPC, 11, "g4"),
        (images::CPU_TYPE_PPC, 100, "ppc64"),
        (images::CPU_TYPE_PPC64, 0, "ppc64"),
        (images::CPU_TYPE_PPC64, 100, "ppc64"),
        // The upper byte has other marks.
        (images::CPU_TYPE_PPC64, 0x8000_0064, "ppc64"),
    ] {
        let mut image = macho::unix_thread(kind, true, false);
        image[8..12].copy_from_slice(&u32::to_be_bytes(subtype));
        image[macho::ENTRY..macho::ENTRY + images::PPC.len()].copy_from_slice(&images::PPC);
        files.push((image, macho::ENTRY as u64, 0x1500, cpu));
    }
    for (image, offset, address, cpu) in files {
        // The entry point, which `LC_UNIXTHREAD` gives in a Mach-O file.
        let mut editor = open(image.clone(), vec![plugin(PPC)], 0);
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor().get(), offset);
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(decoder(&editor), "ppc");
        assert_eq!(profile(&editor), Some(cpu));
        let expected = ppc_rows(address, cpu);
        assert_eq!(texts(&mut editor, expected.len()), expected, "{cpu}");
        // Follow the call and return.
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor().get(), offset + images::PPC_FUNCTION);
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor().get(), offset);
        // Without the plugin the file shows its raw bytes.
        let mut plain = open(image, Vec::new(), offset);
        assert_eq!(plain.decode_context().mode, None);
        assert!(plain.code_rows(4).is_err());
    }
}

#[test]
fn a_reference_search_finds_powerpc_calls_and_branches() {
    let header = Header {
        machine: images::EM_PPC,
        wide: false,
        big: true,
        flags: 0,
    };
    let image = images::elf(header, &images::PPC);
    let hit = |at: u64| (ELF_OFFSET + at, "Branch".to_owned(), 4);
    for (target, expected) in [
        (images::PPC_FUNCTION, vec![hit(0x00)]),
        (0, vec![hit(0x08), hit(0x20)]),
    ] {
        let mut editor = open(image.clone(), vec![plugin(PPC)], ELF_OFFSET + target);
        assert_eq!(references(&mut editor, 4096), expected);
    }
}

#[test]
fn a_powerpc_instruction_at_the_end_of_the_file_is_truncated() {
    let plugin = plugin(PPC);
    for (cpu, bytes) in [
        ("ppc32", &[0x00, 0x00, 0x60][..]),
        ("power10", &[0x00]),
        // A prefix, and one with a part of its instruction.
        ("power10", &[0x00, 0x00, 0x00, 0x06]),
        ("power10", &[0x00, 0x00, 0x00, 0x06, 0x01, 0x00, 0x60]),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0, cpu);
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows.len(), 1, "{cpu} {bytes:x?}");
        assert_eq!(rows[0].instruction.status, DecodeStatus::Truncated);
        assert_eq!(rows[0].instruction.length, bytes.len());
    }
}

#[test]
fn a_prefixed_powerpc_instruction_does_not_cross_64_bytes() {
    let plugin = plugin(PPC);
    let mut bytes = vec![0; 0x38];
    for _ in 0..2 {
        bytes.extend([0x00, 0x00, 0x00, 0x06, 0x01, 0x00, 0x60, 0x38]);
    }
    let mut editor = raw(&plugin, bytes.clone(), 0, "power10");
    editor
        .dispatch(Command::Goto(FileOffset::new(0x38)))
        .unwrap();
    let shown = texts(&mut editor, 2);
    assert_eq!(shown[0], (0x38, "pli r3,1".to_owned()));
    assert_eq!(shown[1], (0x40, "pli r3,1".to_owned()));
    bytes.drain(..4);
    let mut editor = raw(&plugin, bytes, 0, "power10");
    editor
        .dispatch(Command::Goto(FileOffset::new(0x3c)))
        .unwrap();
    let shown = texts(&mut editor, 2);
    assert_eq!(shown[0], (0x3c, "#UD".to_owned()));
    assert_eq!(shown[1], (0x40, "li r3,1".to_owned()));
}

#[test]
fn loongarch_instructions_have_the_text_of_objdump() {
    let table = include_str!("../../../../tests/fixtures/loongarch-decode.tsv");
    assert!(vectors(LOONGARCH, table) > 1900);
}

#[test]
fn a_loongarch_header_selects_the_profile() {
    let wide = [
        (0x00, "bl @18"),
        (0x04, "beqz $a0,@0"),
        (0x08, "addi.w $a0,$a0,5"),
        (0x0c, "ld.w $a1,$sp,8"),
        (0x10, "add.d $a0,$a0,$a1"),
        (0x14, "ret"),
        (0x18, "addi.w $sp,$sp,-16"),
        (0x1c, "st.w $ra,$sp,12"),
        (0x20, "bne $a0,$a1,@0"),
        (0x24, "lu12i.w $t0,74565"),
        (0x28, "jirl $ra,$t0,1656"),
        (0x2c, "b @0"),
    ];
    let add = UNKNOWN.to_owned();
    let mut narrow = wide;
    narrow[4].1 = &add;
    let elf = |wide| {
        let header = Header {
            machine: images::EM_LOONGARCH,
            wide,
            big: false,
            flags: 0x43,
        };
        images::elf(header, &images::LOONGARCH)
    };
    let pe = |machine, wide| images::pe(machine, wide, &images::LOONGARCH);
    let te = |machine| images::te(machine, &images::LOONGARCH);
    let (la32, la64) = (images::PE_LOONGARCH32, images::PE_LOONGARCH64);
    for (image, offset, code, cpu, listing) in [
        (elf(true), ELF_OFFSET, ELF_CODE, "la64", &wide),
        (elf(false), ELF_OFFSET, ELF_CODE, "la32", &narrow),
        (pe(la64, true), PE_OFFSET, PE_CODE, "la64", &wide),
        (pe(la32, false), PE_OFFSET, PE_CODE, "la32", &narrow),
        (te(la64), TE_OFFSET, TE_CODE, "la64", &wide),
        (te(la32), TE_OFFSET, TE_CODE, "la32", &narrow),
    ] {
        let mut editor = open(image.clone(), vec![plugin(LOONGARCH)], offset);
        assert_eq!(
            texts(&mut editor, listing.len()),
            rows(code, listing),
            "{cpu} at {code:x}"
        );
        assert_eq!(profile(&editor), Some(cpu));
        // Without the plugin the file shows its raw bytes.
        let mut plain = open(image, Vec::new(), offset);
        assert_eq!(plain.decode_context().mode, None);
        assert!(plain.code_rows(4).is_err());
    }

    let header = Header {
        machine: images::EM_LOONGARCH,
        wide: true,
        big: false,
        flags: 0x43,
    };
    let image = images::elf(header, &images::LOONGARCH);
    let mut editor = open(image, vec![plugin(LOONGARCH)], ELF_OFFSET);
    let hits: Vec<u64> = references(&mut editor, 4096)
        .into_iter()
        .map(|(offset, ..)| offset - ELF_OFFSET)
        .collect();
    assert_eq!(hits, [0x04, 0x20, 0x2c]);
    let function = FileOffset::new(ELF_OFFSET + images::LOONGARCH_FUNCTION);
    editor.dispatch(Command::Goto(function)).unwrap();
    assert_eq!(
        references(&mut editor, 4096),
        [(ELF_OFFSET, "Branch".to_owned(), 4)]
    );
}

#[test]
fn loongarch_shows_the_end_of_a_file_and_the_instructions_of_extensions_as_bytes() {
    let plugin = plugin(LOONGARCH);
    for bytes in [&[0x00][..], &[0x00, 0x18, 0x00]] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0, "la64");
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].instruction.status, DecodeStatus::Truncated);
        assert_eq!(rows[0].instruction.length, bytes.len());
    }
    // LSX `vadd.b`, LASX `xvadd.b`, LVZ `hvcl` and LBT `x86inc.b`.
    let words = [0x700a_0000u32, 0x740a_0000, 0x002b_8000, 0x0000_8000];
    let bytes = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    let mut editor = raw(&plugin, bytes, 0, "la64");
    let rows = editor.code_rows(4).unwrap();
    assert!(
        rows.iter()
            .all(|row| row.instruction.status == DecodeStatus::Unknown)
    );
}

#[test]
fn sparc_instructions_have_the_text_of_objdump() {
    let table = include_str!("../../../../tests/fixtures/sparc-decode.tsv");
    assert!(vectors(SPARC, table) > 4500);
}

fn sparc_rows(address: u64, cpu: &str) -> Vec<(u64, String)> {
    let listing = [
        (0x00, "call @28"),
        (0x04, slot!("mov 5,%o0")),
        (0x08, "cmp %o0,%l0"),
        (0x0c, "bne,a @0"),
        (0x10, "inc %o0 ; delay slot (conditional)"),
        (0x14, "be @28"),
        (0x18, slot!("nop")),
        // The annul bit of a branch that is always taken removes the slot.
        (0x1c, "b,a @0"),
        (0x20, "sethi %hi(0x12345400),%g1"),
        (0x24, "ld [ %g1 + 0x278 ],%o1"),
        (0x28, "save %sp,-96,%sp"),
        (0x2c, "st %i0,[ %fp + -4 ]"),
        (0x30, "fadds %f0,%f1,%f2"),
        (
            0x34,
            if cpu == "v8" {
                UNKNOWN
            } else {
                "mulx %i0,%i1,%i0"
            },
        ),
        (0x38, "ret"),
        (0x3c, slot!("restore")),
    ];
    rows(address, &listing)
}

#[test]
fn a_sparc_header_selects_the_profile() {
    let mut files = Vec::new();
    for (machine, wide, cpu) in [
        (images::EM_SPARC, false, "v8"),
        (images::EM_SPARC32PLUS, false, "v8plus"),
        (images::EM_SPARCV9, true, "v9"),
    ] {
        let header = Header {
            machine,
            wide,
            big: true,
            flags: 0,
        };
        let image = images::elf(header, &images::SPARC);
        files.push((image, ELF_OFFSET, ELF_CODE, cpu));
    }
    // NeXTSTEP.
    let mut image = macho::unix_thread(images::CPU_TYPE_SPARC, true, false);
    image[macho::ENTRY..macho::ENTRY + images::SPARC.len()].copy_from_slice(&images::SPARC);
    files.push((image, macho::ENTRY as u64, 0x1500, "v8"));
    for (image, offset, address, cpu) in files {
        let mut editor = open(image.clone(), vec![plugin(SPARC)], 0);
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor().get(), offset);
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(profile(&editor), Some(cpu));
        let expected = sparc_rows(address, cpu);
        assert_eq!(texts(&mut editor, expected.len()), expected, "{cpu}");
        // Follow the call and return.
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor().get(), offset + images::SPARC_FUNCTION);
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor().get(), offset);
        // Without the plugin the file shows its raw bytes.
        let mut plain = open(image, Vec::new(), offset);
        assert_eq!(plain.decode_context().mode, None);
        assert!(plain.code_rows(4).is_err());
    }
}

#[test]
fn a_reference_search_finds_sparc_calls_and_branches() {
    let header = Header {
        machine: images::EM_SPARC,
        wide: false,
        big: true,
        flags: 0,
    };
    let image = images::elf(header, &images::SPARC);
    let hit = |at: u64| (ELF_OFFSET + at, "Branch".to_owned(), 4);
    for (target, expected) in [
        (0, vec![hit(0x0c), hit(0x1c)]),
        (images::SPARC_FUNCTION, vec![hit(0x00), hit(0x14)]),
    ] {
        let mut editor = open(image.clone(), vec![plugin(SPARC)], ELF_OFFSET + target);
        assert_eq!(references(&mut editor, 4096), expected);
    }
}

#[test]
fn a_sparc_delay_slot_depends_on_the_annul_bit() {
    let plugin = plugin(SPARC);
    let nop = 0x0100_0000u32;
    let (always, taken) = (Some(DelaySlot::Always), Some(DelaySlot::Conditional));
    // The branch, and the delay slot of the next instruction for V8 and V9.
    for (word, v8, v9) in [
        (0x4000_0002, always, always), // call
        (0x81c3_e008, always, always), // retl
        (0x81cf_e008, always, always), // rett, return
        (0x1080_0002, always, always), // b
        (0x3080_0002, None, None),     // b,a
        (0x0080_0002, always, always), // bn
        (0x2080_0002, None, None),     // bn,a
        (0x0280_0002, always, always), // be
        (0x2280_0002, taken, taken),   // be,a
        (0x1180_0002, always, always), // fb
        (0x3180_0002, None, None),     // fb,a
        (0x3380_0002, taken, taken),   // fbe,a
        (0x3068_0002, None, None),     // b,a %xcc
        (0x2268_0002, None, taken),    // be,a %xcc
        (0x02c8_4002, None, always),   // brz
        (0x3148_0002, None, None),     // fb,a %fcc0
        (0x11c0_0002, always, None),   // cb
        (0x31c0_0002, None, None),     // cb,a
        (0x91d0_2008, None, None),     // ta
    ] {
        for (cpu, expected) in [("v8", v8), ("v9", v9)] {
            let bytes = [word, nop].map(u32::to_be_bytes).concat();
            let mut editor = raw(&plugin, bytes, 0x10000, cpu);
            let rows = editor.code_rows(2).unwrap();
            assert_eq!(rows[1].instruction.delay_slot, expected, "{cpu} {word:08x}");
        }
    }
}

#[test]
fn a_sparc_instruction_at_the_end_of_the_file_is_truncated() {
    let plugin = plugin(SPARC);
    for bytes in [&[0x01][..], &[0x01, 0x00, 0x00]] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0, "v9");
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].instruction.status, DecodeStatus::Truncated);
        assert_eq!(rows[0].instruction.length, bytes.len());
    }
}

#[test]
fn s390_instructions_have_the_text_of_objdump() {
    let table = include_str!("../../../../tests/fixtures/s390-decode.tsv");
    assert!(vectors(S390, table) > 10_000);
}

fn s390_rows(address: u64, cpu: &str) -> Vec<(u64, String)> {
    let (lgr, lg) = (UNKNOWN.to_owned(), UNKNOWN.to_owned());
    let esa = cpu == "esa";
    let listing = [
        (0x00, "lhi %r2,10"),
        (0x04, "brasl %r14,@24"),
        (0x0a, "ltr %r2,%r2"),
        (0x0c, "je @24"),
        (0x10, "jne @0"),
        (0x14, if esa { &lgr } else { "lgr %r3,%r2" }),
        (0x18, "la %r1,8(%r2,%r3)"),
        (0x1c, "basr %r14,%r1"),
        (0x1e, "j @0"),
        (0x22, "nopr %r7"),
        (0x24, "stm %r6,%r15,24(%r15)"),
        (0x28, if esa { &lg } else { "lg %r4,160(%r15)" }),
        (0x2e, "mvc 0(16,%r2),8(%r4)"),
        (0x34, "ar %r2,%r3"),
        (0x36, "brct %r4,@34"),
        (0x3a, "br %r14"),
    ];
    rows(address, &listing)
}

#[test]
fn an_s390_header_selects_the_profile() {
    // The class of the file, its flags and the profile. Flag 1 says that a
    // 32-bit program uses the 64-bit registers of z/Architecture.
    for (wide, flags, cpu) in [(false, 0, "esa"), (false, 1, "z17"), (true, 0, "z17")] {
        let header = Header {
            machine: images::EM_S390,
            wide,
            big: true,
            flags,
        };
        let image = images::elf(header, &images::S390);
        let mut editor = open(image.clone(), vec![plugin(S390)], 0);
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor().get(), ELF_OFFSET);
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(profile(&editor), Some(cpu));
        let expected = s390_rows(ELF_CODE, cpu);
        assert_eq!(texts(&mut editor, expected.len()), expected, "{cpu}");
        // Follow the call and return.
        editor
            .dispatch(Command::Goto(FileOffset::new(ELF_OFFSET + 4)))
            .unwrap();
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor().get(), ELF_OFFSET + images::S390_FUNCTION);
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor().get(), ELF_OFFSET + 4);
        // Without the plugin the file shows its raw bytes.
        let mut plain = open(image, Vec::new(), ELF_OFFSET);
        assert_eq!(plain.decode_context().mode, None);
        assert!(plain.code_rows(4).is_err());
    }
}

#[test]
fn a_reference_search_finds_s390_calls_and_branches() {
    let header = Header {
        machine: images::EM_S390,
        wide: true,
        big: true,
        flags: 0,
    };
    let image = images::elf(header, &images::S390);
    let hit = |at: u64, length| (ELF_OFFSET + at, "Branch".to_owned(), length);
    for (target, expected) in [
        (0, vec![hit(0x10, 4), hit(0x1e, 4)]),
        (images::S390_FUNCTION, vec![hit(0x04, 6), hit(0x0c, 4)]),
        (0x34, vec![hit(0x36, 4)]),
    ] {
        let mut editor = open(image.clone(), vec![plugin(S390)], ELF_OFFSET + target);
        assert_eq!(references(&mut editor, 4096), expected);
    }
}

#[test]
fn an_s390_address_wraps_at_31_bits_in_esa_390() {
    let plugin = plugin(S390);
    // A branch by -2 halfwords, a load by -1 and a load with a distance that
    // only later processors have.
    let bytes = vec![
        0xa7, 0xf4, 0xff, 0xfe, 0xc0, 0x10, 0xff, 0xff, 0xff, 0xfd, 0xe3, 0x10, 0x20, 0x00, 0x01,
        0x1e,
    ];
    for (cpu, branch, address) in [
        (
            "z900",
            "j 0xfffffffffffffffc",
            "larl %r1,0xfffffffffffffffe",
        ),
        ("esa", "j 0x7ffffffc", "larl %r1,0x7ffffffe"),
    ] {
        let mut editor = raw(&plugin, bytes.clone(), 0, cpu);
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[0].instruction.text, branch);
        assert_eq!(rows[1].instruction.text, address);
        assert_eq!(rows[2].instruction.status, DecodeStatus::Unknown);
    }
    let mut editor = raw(&plugin, bytes, 0, "z990");
    let rows = editor.code_rows(3).unwrap();
    assert_eq!(rows[2].instruction.text, "lrv %r1,4096(%r2)");
}

#[test]
fn an_s390_instruction_at_the_end_of_the_file_is_truncated() {
    let plugin = plugin(S390);
    for bytes in [&[0xc0][..], &[0xa7, 0x28], &[0xc0, 0xe5, 0x00, 0x00, 0x00]] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0, "z17");
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].instruction.status, DecodeStatus::Truncated);
        assert_eq!(rows[0].instruction.length, bytes.len());
    }
}

const EBPF_VECTORS: &str = include_str!("../../../../tests/fixtures/ebpf-decode.tsv");

#[test]
fn ebpf_instructions_have_the_text_of_objdump() {
    assert!(vectors(EBPF, EBPF_VECTORS) > 2000);
}

fn ebpf_header(big: bool) -> Header {
    Header {
        machine: images::EM_BPF,
        wide: true,
        big,
        flags: 0,
    }
}

#[test]
fn big_endian_ebpf_has_the_same_instructions() {
    // The known instructions of version 4, which a header selects.
    let rows = EBPF_VECTORS.lines().filter_map(|line| {
        let (hex, text) = line.strip_prefix("v4\t")?.split_once('\t')?;
        (text != "?").then_some((hex, text))
    });
    let (mut code, mut expected) = (Vec::new(), Vec::new());
    for (hex, text) in rows {
        // The text of a jump depends on its place in the file.
        if !["goto", "call", "code_addr"]
            .iter()
            .any(|name| text.contains(name))
        {
            expected.push((code.len() as u64, text));
            let bytes = (0..hex.len()).step_by(2);
            code.extend(bytes.map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap()));
        }
    }
    assert!(expected.len() > 300);
    let image = images::elf(ebpf_header(true), &images::ebpf_big(&code));
    let mut editor = open(image, vec![plugin(EBPF)], ELF_OFFSET);
    for expected in expected.chunks(200) {
        let start = FileOffset::new(ELF_OFFSET + expected[0].0);
        editor.dispatch(Command::Goto(start)).unwrap();
        let expected: Vec<_> = expected
            .iter()
            .map(|(at, text)| (ELF_CODE + at, (*text).to_owned()))
            .collect();
        assert_eq!(texts(&mut editor, expected.len()), expected);
    }
}

fn ebpf_rows(address: u64) -> Vec<(u64, String)> {
    let listing = [
        (0x00, "r6 = r1"),
        (0x08, "r1 = map_by_fd(0x3)"),
        (0x18, "w2 = *(u32 *)(r6 + 0x4)"),
        (0x20, "if r2 == 0x0 goto @48"),
        (0x28, "call 0x1"),
        (0x30, "call @58"),
        (0x38, "r0 s/= 0x3"),
        (0x40, "goto @18"),
        (0x48, "r0 = 0x0"),
        (0x50, "exit"),
        (0x58, "r0 = 0x1122334455667788 ll"),
        (0x68, "*(u64 *)(r10 - 0x8) = r0"),
        (0x70, "r0 = atomic_fetch_add((u64 *)(r10 - 0x8), r0)"),
        (0x78, "exit"),
    ];
    rows(address, &listing)
}

#[test]
fn an_ebpf_header_selects_the_byte_order() {
    for big in [false, true] {
        let code = if big {
            images::ebpf_big(&images::EBPF)
        } else {
            images::EBPF.to_vec()
        };
        let image = images::elf(ebpf_header(big), &code);
        let mut editor = open(image.clone(), vec![plugin(EBPF)], 0);
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor().get(), ELF_OFFSET);
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(profile(&editor), Some("v4"));
        let expected = ebpf_rows(ELF_CODE);
        assert_eq!(texts(&mut editor, expected.len()), expected);
        // Follow the jump and the call, and return. The call of a helper
        // function between them is not a target.
        for (label, target) in [(1, 0x48), (2, images::EBPF_FUNCTION)] {
            editor.dispatch(Command::FollowBranch(label)).unwrap();
            assert_eq!(editor.cursor().get(), ELF_OFFSET + target);
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(editor.cursor().get(), ELF_OFFSET);
            editor.code_rows(expected.len()).unwrap();
        }
        // Without the plugin the file shows its raw bytes.
        let mut plain = open(image, Vec::new(), ELF_OFFSET);
        assert_eq!(plain.decode_context().mode, None);
        assert!(plain.code_rows(4).is_err());
    }
}

/// An object file with a program in each of two sections. A relocation names
/// the map of the first one, and one of the second its function.
fn ebpf_object(big: bool) -> (Vec<u8>, [u64; 2]) {
    let code = if big {
        images::ebpf_big(&images::EBPF)
    } else {
        images::EBPF.to_vec()
    };
    let object = objects::Object {
        machine: images::EM_BPF,
        wide: true,
        big,
        flags: 0,
    };
    let section = |name, relocated| objects::Section {
        name,
        code: &code,
        relocated,
    };
    let sections = [section("xdp", &[0x08]), section("tc", &[0x30])];
    let first = objects::FIRST_SECTION;
    let starts = [first, first + code.len() as u64];
    (objects::elf_object(object, &sections), starts)
}

#[test]
fn each_program_of_an_ebpf_object_opens_in_code() {
    for big in [false, true] {
        let (image, starts) = ebpf_object(big);
        for (index, start) in starts.into_iter().enumerate() {
            let mut editor = open(image.clone(), vec![plugin(EBPF)], start);
            assert_eq!(profile(&editor), Some("v4"));
            let expected = ebpf_rows(start);
            assert_eq!(texts(&mut editor, expected.len()), expected);
            // Jumps and calls stay in their section. The relocation of a call
            // gives another target than its bytes.
            let targets: &[u64] = [&[0x48, 0x58, 0x18][..], &[0x48, 0x18]][index];
            for (number, target) in (1..).zip(targets) {
                editor.dispatch(Command::FollowBranch(number)).unwrap();
                assert_eq!(editor.cursor().get(), start + target);
                assert_eq!(editor.mode(), ViewMode::Code);
                editor.dispatch(Command::ReturnBranch).unwrap();
                assert_eq!(editor.cursor().get(), start);
                let _ = editor.code_rows(expected.len()).unwrap();
            }
            let rows = editor.code_rows(expected.len()).unwrap();
            let marked: Vec<u64> = rows
                .iter()
                .filter(|row| row.branch_outside_file)
                .map(|row| row.offset.get() - start)
                .collect();
            assert_eq!(marked, [&[][..], &[0x30]][index]);
        }
    }
}

/// An object file for one machine: the code of `.text`, and the relocations of
/// its branches as `(site, type, symbol, addend)`. The symbol 1 is in another
/// file, 2 starts the second section and 3 is the first section.
struct Linked {
    plugin: &'static [u8],
    machine: u16,
    wide: bool,
    big: bool,
    flags: u32,
    code: &'static [u8],
    /// Bits of the symbol 2 for the processor.
    other: u8,
    relocations: &'static [(u64, u32, u32, Option<i64>)],
    /// The rows with a branch: a name, or the offset in the second section.
    branches: &'static [Result<u64, &'static str>],
}

/// The code comes from LLVM 23, GNU as 2.44 and, for the 68000 family, GNU as
/// 2.42 for a call of another file and calls of a second section. `ld.lld` and
/// GNU ld give the same targets.
const LINKED: [Linked; 16] = [
    Linked {
        plugin: RISCV,
        machine: images::EM_RISCV,
        wide: true,
        big: false,
        flags: 0,
        // jal far; jal near; j near
        code: &[0xef, 0, 0, 0, 0xef, 0, 0, 0, 0x6f, 0, 0, 0],
        other: 0,
        relocations: &[
            (0, 17, 1, Some(0)),
            (4, 17, 2, Some(0)),
            (4, 51, 0, Some(0)),
            (8, 17, 2, Some(4)),
        ],
        branches: &[Err("far"), Ok(0), Ok(4)],
    },
    Linked {
        plugin: PPC,
        machine: images::EM_PPC64,
        wide: true,
        big: false,
        flags: 2,
        // bl far; nop; bl near; b near, behind the code that sets the TOC
        code: &[1, 0, 0, 0x48, 0, 0, 0, 0x60, 1, 0, 0, 0x48, 0, 0, 0, 0x48],
        other: 0x60,
        relocations: &[
            (0, 10, 1, Some(0)),
            (8, 10, 2, Some(0)),
            (12, 10, 2, Some(0)),
        ],
        branches: &[Err("far"), Ok(8), Ok(8)],
    },
    Linked {
        plugin: MIPS,
        machine: images::EM_MIPS,
        wide: false,
        big: true,
        flags: 0x7000_1005,
        // jal far; nop; jal near; nop
        code: &[0x0c, 0, 0, 0, 0, 0, 0, 0, 0x0c, 0, 0, 0, 0, 0, 0, 0],
        other: 0,
        relocations: &[(0, 4, 1, None), (8, 4, 2, None)],
        branches: &[Err("far"), Ok(0)],
    },
    Linked {
        plugin: MIPS,
        machine: images::EM_MIPS,
        wide: true,
        big: false,
        flags: 0x8000_0007,
        // jal far; nop; jal near+4; nop
        code: &[0, 0, 0, 0x0c, 0, 0, 0, 0, 0, 0, 0, 0x0c, 0, 0, 0, 0],
        other: 0,
        relocations: &[(0, 4, 1, Some(0)), (8, 4, 2, Some(4))],
        branches: &[Err("far"), Ok(4)],
    },
    // #1431: the field of `jal far-4` is negative, and a call of a microMIPS
    // or a MIPS16 function changes the decoder.
    Linked {
        plugin: MIPS,
        machine: images::EM_MIPS,
        wide: false,
        big: true,
        flags: 0x7000_1005,
        // jal far-4; nop; jal near; nop
        code: &[
            0x0f, 0xff, 0xff, 0xff, 0, 0, 0, 0, 0x0c, 0, 0, 0, 0, 0, 0, 0,
        ],
        other: 0x80,
        relocations: &[(0, 4, 1, None), (8, 4, 2, None)],
        branches: &[Err("far-4"), Err("")],
    },
    Linked {
        plugin: MIPS,
        machine: images::EM_MIPS,
        wide: true,
        big: false,
        flags: 0x8000_0007,
        code: &[0, 0, 0, 0x0c, 0, 0, 0, 0],
        other: 0xf2,
        relocations: &[(0, 4, 2, Some(0))],
        branches: &[Err("")],
    },
    Linked {
        plugin: SPARC,
        machine: images::EM_SPARCV9,
        wide: true,
        big: true,
        flags: 0,
        // call far; nop; call near; nop
        code: &[0x40, 0, 0, 0, 1, 0, 0, 0, 0x40, 0, 0, 0, 1, 0, 0, 0],
        other: 0,
        relocations: &[(0, 7, 1, Some(0)), (8, 7, 2, Some(0))],
        branches: &[Err("far"), Ok(0)],
    },
    Linked {
        plugin: S390,
        machine: images::EM_S390,
        wide: true,
        big: true,
        flags: 0,
        // brasl %r14,far; brasl %r14,near
        code: &[0xc0, 0xe5, 0, 0, 0, 0, 0xc0, 0xe5, 0, 0, 0, 0],
        other: 0,
        relocations: &[(2, 19, 1, Some(2)), (8, 19, 2, Some(2))],
        branches: &[Err("far"), Ok(0)],
    },
    Linked {
        plugin: LOONGARCH,
        machine: images::EM_LOONGARCH,
        wide: true,
        big: false,
        flags: 0x43,
        // bl far; bl near
        code: &[0, 0, 0, 0x54, 0, 0, 0, 0x54],
        other: 0,
        relocations: &[(0, 66, 1, Some(0)), (4, 66, 2, Some(0))],
        branches: &[Err("far"), Ok(0)],
    },
    Linked {
        plugin: EBPF,
        machine: images::EM_BPF,
        wide: true,
        big: false,
        flags: 0,
        // call far; call near; call 1, which stays in the section
        code: &[
            0x85, 0x10, 0, 0, 0xff, 0xff, 0xff, 0xff, 0x85, 0x10, 0, 0, 0xff, 0xff, 0xff, 0xff,
        ],
        other: 0,
        relocations: &[(0, 10, 1, None), (8, 10, 2, None)],
        branches: &[Err("far"), Ok(0)],
    },
    Linked {
        plugin: ALPHA,
        machine: images::EM_ALPHA,
        wide: true,
        big: false,
        flags: 0,
        // bsr far; bsr near; br near+8; bsr near !samegp
        code: &[
            0, 0, 0x40, 0xd3, 0, 0, 0x40, 0xd3, 0, 0, 0xe0, 0xc3, 0, 0, 0x40, 0xd3,
        ],
        other: 0x88,
        relocations: &[
            (0, 7, 1, Some(0)),
            (4, 7, 2, Some(0)),
            (8, 7, 2, Some(8)),
            (12, 28, 2, Some(0)),
        ],
        branches: &[Err("far"), Ok(0), Ok(8), Ok(8)],
    },
    // #1431: the same mark on a hidden function, and one without the mark.
    Linked {
        plugin: ALPHA,
        machine: images::EM_ALPHA,
        wide: true,
        big: false,
        flags: 0,
        code: &[0, 0, 0x40, 0xd3],
        other: 0x8a,
        relocations: &[(0, 28, 2, Some(0))],
        branches: &[Ok(8)],
    },
    Linked {
        plugin: ALPHA,
        machine: images::EM_ALPHA,
        wide: true,
        big: false,
        flags: 0,
        code: &[0, 0, 0x40, 0xd3],
        other: 0x82,
        relocations: &[(0, 28, 2, Some(0))],
        branches: &[Ok(0)],
    },
    Linked {
        plugin: SUPERH,
        machine: images::EM_SH,
        wide: false,
        big: false,
        flags: 9,
        // bsr near; nop; bra near+4; nop; bt with a target in this section and
        // one with an unknown symbol
        code: &[
            0xfe, 0xbf, 9, 0, 0xfe, 0xaf, 9, 0, 0xfc, 0x89, 0xfc, 0x89, 9, 0,
        ],
        other: 0,
        relocations: &[
            (0, 30, 0, Some(0)),
            (0, 4, 2, Some(-4)),
            (4, 4, 2, Some(0)),
            (8, 3, 3, Some(0)),
            (10, 3, 2, Some(0)),
        ],
        branches: &[Ok(0), Ok(4), Err("first+4"), Err("")],
    },
    Linked {
        plugin: IA64,
        machine: images::EM_IA_64,
        wide: true,
        big: false,
        flags: 0x10,
        // {.mib; br.call b0=far}, {.mbb; (p6) br near; br near},
        // {.mlx; brl.call b0=near}
        code: &[
            0x11, 0, 0, 0, 1, 0, 0, 0, 0, 2, 0, 0, 8, 0, 0, 0x50, 0x13, 0, 0, 0, 1, 0x80, 1, 0, 0,
            0, 0x20, 0, 0x30, 0, 0, 0x40, 5, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 8, 0, 0, 0xd0,
        ],
        other: 0,
        relocations: &[
            (2, 0x49, 1, Some(0)),
            (0x11, 0x49, 2, Some(0)),
            (0x12, 0x49, 2, Some(0x10)),
            (0x21, 0x48, 2, Some(0)),
        ],
        branches: &[Err("far"), Ok(0), Ok(0x10), Ok(0)],
    },
    Linked {
        plugin: M68K,
        machine: images::EM_68K,
        wide: false,
        big: true,
        flags: 0,
        // jsr far; jsr near+4; bsr.w far; bsr.w near; jsr (near,pc);
        // jsr (near,pc) with 32 bits; bra.l near; bne.w near; jsr near.w;
        // fdbeq d0,near; jmp to 4 bytes into its own section
        code: &[
            0x4e, 0xb9, 0, 0, 0, 0, 0x4e, 0xb9, 0, 0, 0, 0, 0x61, 0, 0, 0, 0x61, 0, 0, 0, 0x4e,
            0xba, 0, 0, 0x4e, 0xbb, 0x01, 0x70, 0, 0, 0, 0, 0x60, 0xff, 0, 0, 0, 0, 0x66, 0, 0, 0,
            0x4e, 0xb8, 0, 0, 0xf2, 0x48, 0, 1, 0, 0, 0x4e, 0xf9, 0, 0, 0, 0,
        ],
        other: 0,
        relocations: &[
            (2, 1, 1, Some(0)),
            (8, 1, 2, Some(4)),
            (14, 5, 1, Some(0)),
            (18, 5, 2, Some(0)),
            (22, 5, 2, Some(0)),
            // The addend of a displacement behind an extension word.
            (28, 4, 2, Some(2)),
            (34, 4, 2, Some(0)),
            (40, 5, 2, Some(0)),
            (44, 2, 2, Some(0)),
            (50, 5, 2, Some(0)),
            (54, 1, 3, Some(4)),
        ],
        branches: &[
            Err("far"),
            Ok(4),
            Err("far"),
            Ok(0),
            Ok(0),
            Ok(0),
            Ok(0),
            Ok(0),
            Ok(0),
            Ok(0),
            Err("first+4"),
        ],
    },
];

#[test]
fn branches_of_every_machine_follow_the_relocations_of_an_object_file() {
    for linked in &LINKED {
        let object = objects::Object {
            machine: linked.machine,
            wide: linked.wide,
            big: linked.big,
            flags: linked.flags,
        };
        let section = |name, code| objects::Section {
            name,
            code,
            relocated: &[],
        };
        let near = [0; 0x20];
        let sections = [section(".text", linked.code), section(".text.near", &near)];
        let relocations: Vec<_> = linked
            .relocations
            .iter()
            .map(|&(site, kind, symbol, addend)| objects::Relocation {
                section: 0,
                site,
                kind,
                symbol,
                addend,
            })
            .collect();
        let symbol = |name, kind, other, section| objects::Symbol {
            name,
            kind,
            other,
            section,
            value: 0,
        };
        let symbols = [
            symbol(b"far", 0x10, 0, 0),
            symbol(b"near", 0x12, linked.other, 2),
            symbol(b"", 3, 0, 1),
        ];
        let image = objects::linked_object(object, &sections, &relocations, &symbols);
        let start = objects::FIRST_SECTION;
        let second = start + linked.code.len() as u64;
        let mut editor = open(image, vec![plugin(linked.plugin)], start);
        let rows = editor.code_rows(16).unwrap();
        let mut shown = Vec::new();
        for row in rows.iter().take_while(|row| row.offset.get() < second) {
            let Some(target) = row.instruction.direct_branch else {
                continue;
            };
            let text = row.linked_text();
            let target = target.address.get();
            shown.push(match (&row.external_branch, row.branch_number) {
                (Some(name), None) => {
                    assert!(text.contains(&**name), "{text}");
                    Err(name.to_string())
                }
                (None, Some(_)) => {
                    // Motorola syntax has `$` where the others have `0x`.
                    let written = [format!("{target:#x}"), format!("${target:x}")];
                    assert!(written.iter().any(|hex| text.contains(hex)), "{text}");
                    target
                        .checked_sub(second)
                        .ok_or(format!("first+{:X}", target - start))
                }
                (None, None) => {
                    assert!(row.branch_outside_file);
                    Err(String::new())
                }
                (Some(_), Some(_)) => panic!("{row:?}"),
            });
        }
        let expected: Vec<_> = linked
            .branches
            .iter()
            .map(|branch| branch.map_err(str::to_owned))
            .collect();
        assert_eq!(shown, expected, "machine {}", linked.machine);
        // A search for references uses the same targets.
        let callers: Vec<u64> = rows
            .iter()
            .filter(|row| row.branch_number.is_some())
            .filter(|row| row.instruction.direct_branch.unwrap().address.get() == second)
            .map(|row| row.offset.get())
            .collect();
        editor
            .dispatch(Command::Goto(FileOffset::new(second)))
            .unwrap();
        let found = references(&mut editor, 4096);
        let found: Vec<u64> = found.into_iter().map(|(at, _, _)| at).collect();
        assert_eq!(found, callers, "machine {}", linked.machine);
        // #1430: it says what it looked for.
        let query = editor.reference_list().unwrap().query();
        assert_eq!(query.classes(), "Branch");
        assert_eq!(query.destination_label(), format!("file offset {second:X}"));
    }
}

/// #1362: a branch of a Mach-O object with an unknown relocation, or to an
/// address without a byte in the file, has no key.
#[test]
fn a_macho_branch_without_a_known_target_is_marked() {
    // bl 1008; bl 9000; bl 100C with PPC_RELOC_BR24; blr
    let code = [0x4800_0009_u32, 0x4800_7ffd, 0x4800_0005, 0x4e80_0020];
    let code: Vec<u8> = code.iter().flat_map(|word| word.to_be_bytes()).collect();
    let mut image = macho::object(images::CPU_TYPE_PPC64, true, &[[8, 0x0000_01c3]]);
    image[macho::CONTENT..][..code.len()].copy_from_slice(&code);
    let start = macho::CONTENT as u64;
    let mut editor = open(image, vec![plugin(PPC)], start);
    let rows = editor.code_rows(3).unwrap();
    let shown: Vec<_> = rows
        .iter()
        .map(|row| {
            let target = row.instruction.direct_branch.unwrap().address.get();
            (target, row.branch_number, row.branch_outside_file)
        })
        .collect();
    assert_eq!(
        shown,
        [
            (0x1008, Some(1), false),
            (0x9000, None, true),
            (0x100c, None, true),
        ]
    );
    assert!(rows.iter().all(|row| row.branch_virtual_address.is_none()));
    assert!(editor.dispatch(Command::FollowBranch(2)).is_err());
}

/// #1351: the relocations of a big-endian Mach-O object of the 68000 family.
#[test]
fn a_m68k_macho_object_uses_its_relocations() {
    #[rustfmt::skip]
    let code = [
        0x4e, 0xb9, 0, 0, 0, 0,       // 00 jsr _far
        0x61, 0xff, 0, 0, 0, 0,       // 06 bsr.l _far+8, whose field holds 8-8
        0x61, 0x00, 0xff, 0xf2,       // 0c bsr.w _near, whose field holds 0-14
        0x4e, 0xb9, 0, 0, 0, 0x22,    // 10 jsr to the section
        0x4e, 0xf9, 0, 0, 0, 0,       // 16 jmp with a difference of sections
        0x61, 0, 0, 0,                // 1c bsr.w with an unknown relocation
        0x4e, 0x71,                   // 20 nop
        0x4e, 0x75,                   // 22 rts
    ];
    // The symbol, whether the field is relative, its length and whether the
    // symbol has a name. The type is GENERIC_RELOC_VANILLA.
    let link = |symbol: u32, relative: u32, length: u32, named: u32| {
        symbol << 8 | relative << 7 | length << 5 | named << 4
    };
    let relocations = [
        [0x1e, link(0, 1, 1, 1) | 9],
        // A scattered GENERIC_RELOC_SECTDIFF and its pair.
        [0xa200_0018, 0x22],
        [0xa100_0000, 0],
        [0x12, link(1, 0, 2, 0)],
        [0x0e, link(1, 1, 1, 1)],
        [0x08, link(0, 1, 2, 1)],
        [0x02, link(0, 0, 2, 1)],
    ];
    let symbols: [(&[u8], u8, u8, u32); 2] = [(b"_far", 1, 0, 0), (b"_near", 0x0f, 1, 0x22)];
    let image = macho_objects::macho32_object(
        images::CPU_TYPE_MC680X0,
        true,
        &code,
        &relocations,
        &symbols,
    );
    let start = macho_objects::MACHO32_CODE;
    let mut editor = open(image, vec![plugin(M68K)], start);
    assert_eq!(profile(&editor), Some("68040"));
    let rows = editor.code_rows(8).unwrap();
    let shown: Vec<_> = rows
        .iter()
        .filter(|row| row.instruction.direct_branch.is_some())
        .map(|row| {
            let target = row.instruction.direct_branch.unwrap().address.get();
            let key = row.branch_number.map(|key| (key, target));
            (row.offset.get() - start, key, row.external_branch.clone())
        })
        .collect();
    assert_eq!(
        shown,
        [
            (0x00, None, Some("_far".into())),
            (0x06, None, Some("_far+8".into())),
            (0x0c, Some((1, 0x22)), None),
            (0x10, Some((1, 0x22)), None),
            (0x16, None, None),
            (0x1c, None, None),
        ]
    );
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor().get(), start + 0x22);
}

#[test]
fn a_reference_search_finds_ebpf_calls_and_jumps() {
    let image = images::elf(ebpf_header(false), &images::EBPF);
    let hit = |at: u64| (ELF_OFFSET + at, "Branch".to_owned(), 8);
    for (target, expected) in [
        (0x18, vec![hit(0x40)]),
        (0x48, vec![hit(0x20)]),
        (images::EBPF_FUNCTION, vec![hit(0x30)]),
    ] {
        let mut editor = open(image.clone(), vec![plugin(EBPF)], ELF_OFFSET + target);
        assert_eq!(references(&mut editor, 4096), expected);
    }
}

#[test]
fn an_ebpf_instruction_of_16_bytes_steps_as_one_and_can_be_truncated() {
    let plugin = plugin(EBPF);
    let long = [
        0x18, 0x01, 0, 0, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0, 0x7f, 0, 0, 0,
    ];
    let bytes = [&long[..], &[0x95, 0, 0, 0, 0, 0, 0, 0]].concat();
    let mut editor = raw(&plugin, bytes, 0, "v1");
    let rows = editor.code_rows(2).unwrap();
    assert_eq!(rows[0].instruction.text, "r1 = 0x7fffffffff ll");
    assert_eq!(rows[0].instruction.length, 16);
    assert_eq!(rows[1].instruction.address.get(), 16);
    assert_eq!(rows[1].instruction.text, "exit");
    // An unknown kind of data has 16 bytes too. Without the zeros of the
    // second half it is not such an instruction.
    for (kind, zero, status, length) in [
        (0x71, 0, DecodeStatus::Unknown, 16),
        (0x01, 1, DecodeStatus::InvalidEncoding, 8),
    ] {
        let mut bytes = long.to_vec();
        (bytes[1], bytes[8]) = (kind, zero);
        let rows = raw(&plugin, bytes, 0, "v4").code_rows(1).unwrap();
        assert_eq!(rows[0].instruction.status, status);
        assert_eq!(rows[0].instruction.length, length);
    }
    for length in [1, 7, 8, 15] {
        let mut editor = raw(&plugin, long[..length].to_vec(), 0, "v4");
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].instruction.status, DecodeStatus::Truncated);
        assert_eq!(rows[0].instruction.length, length);
    }
}

#[test]
fn alpha_instructions_have_the_text_of_objdump() {
    let table = include_str!("../../../../tests/fixtures/alpha-decode.tsv");
    assert!(vectors(ALPHA, table) > 1_700);
}

#[test]
fn an_alpha_header_opens_the_file_in_code() {
    let listing = [
        (0x00, "lda sp,-16(sp)"),
        (0x04, "stq ra,0(sp)"),
        (0x08, "bsr ra,@30"),
        (0x0c, "beq v0,@0"),
        (0x10, "addl v0,0x5,t0"),
        (0x14, "sextb t0,t1"),
        (0x18, "ctpop t1,t2"),
        (0x1c, "sqrtt $f1,$f2"),
        (0x20, "jsr ra,(t12),@0"),
        (0x24, "br @0"),
        (0x28, "callsys"),
        (0x2c, "unop"),
        (0x30, "ldah gp,4096(t12)"),
        (0x34, "ldt $f10,8(a0)"),
        (0x38, "addt/su $f10,$f11,$f0"),
        (0x3c, "fbne $f0,@30"),
        (0x40, "cmovne t0,t1,v0"),
        (0x44, "mb"),
        (0x48, "ret"),
        (0x4c, "nop"),
    ];
    let elf = |machine| {
        let header = Header {
            machine,
            wide: true,
            big: false,
            flags: 0,
        };
        images::elf(header, &images::ALPHA)
    };
    let pe = |machine, wide| images::pe(machine, wide, &images::ALPHA);
    for (image, offset, code) in [
        (elf(images::EM_ALPHA), ELF_OFFSET, ELF_CODE),
        (elf(images::EM_ALPHA_ASSIGNED), ELF_OFFSET, ELF_CODE),
        (pe(images::PE_ALPHA, false), PE_OFFSET, PE_CODE),
        (pe(images::PE_ALPHA64, true), PE_OFFSET, PE_CODE),
    ] {
        let mut editor = open(image.clone(), vec![plugin(ALPHA)], 0);
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor().get(), offset);
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(profile(&editor), Some("ev67"));
        assert_eq!(texts(&mut editor, listing.len()), rows(code, &listing));
        // Follow the call and the first branch, and return.
        for (from, target) in [(0x08, images::ALPHA_FUNCTION), (0x0c, 0)] {
            let from = offset + from;
            editor
                .dispatch(Command::Goto(FileOffset::new(from)))
                .unwrap();
            let _ = editor.code_rows(1).unwrap();
            editor.dispatch(Command::FollowBranch(1)).unwrap();
            assert_eq!(editor.cursor().get(), offset + target);
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(editor.cursor().get(), from);
        }
        // Without the plugin the file shows its raw bytes.
        let mut plain = open(image, Vec::new(), offset);
        assert_eq!(plain.decode_context().mode, None);
        assert!(plain.code_rows(4).is_err());
    }
}

#[test]
fn a_reference_search_finds_alpha_calls_and_branches() {
    let header = Header {
        machine: images::EM_ALPHA,
        wide: true,
        big: false,
        flags: 0,
    };
    let image = images::elf(header, &images::ALPHA);
    let hit = |at: u64| (ELF_OFFSET + at, "Branch".to_owned(), 4);
    // The address in `jsr` is only a hint for the processor.
    for (target, expected) in [
        (0, vec![hit(0x0c), hit(0x24)]),
        (images::ALPHA_FUNCTION, vec![hit(0x08), hit(0x3c)]),
    ] {
        let mut editor = open(image.clone(), vec![plugin(ALPHA)], ELF_OFFSET + target);
        assert_eq!(references(&mut editor, 4096), expected);
    }
}

#[test]
fn an_alpha_processor_lacks_the_extensions_of_later_ones() {
    let plugin = plugin(ALPHA);
    // sextb, ctpop and sqrtt of the sample and `perr t0,t1,t2`.
    let words = [0x73e1_0002u32, 0x73e2_0603, 0x53e1_1562, 0x7022_0623];
    let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    for (cpu, known) in [
        ("ev4", [false; 4]),
        ("ev56", [true, false, false, false]),
        ("pca56", [true, false, false, true]),
        ("ev6", [true, false, true, true]),
        ("ev67", [true; 4]),
    ] {
        let mut editor = raw(&plugin, bytes.clone(), 0, cpu);
        let rows = editor.code_rows(4).unwrap();
        let decoded: Vec<bool> = rows
            .iter()
            .map(|row| row.instruction.status == DecodeStatus::Decoded)
            .collect();
        assert_eq!(decoded, known, "{cpu}");
    }
}

#[test]
fn an_alpha_word_with_reserved_bits_or_a_missing_byte_shows_as_bytes() {
    let plugin = plugin(ALPHA);
    // `addq t0,t1,t2` with bit 13, which objdump ignores.
    let mut editor = raw(&plugin, vec![0x03, 0x24, 0x22, 0x40], 0, "ev67");
    let rows = editor.code_rows(1).unwrap();
    assert_eq!(rows[0].instruction.status, DecodeStatus::Unknown);
    for bytes in [&[0x03][..], &[0x03, 0x04, 0x22]] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0, "ev67");
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].instruction.status, DecodeStatus::Truncated);
        assert_eq!(rows[0].instruction.length, bytes.len());
    }
}

#[test]
fn superh_instructions_have_the_text_of_objdump() {
    let table = include_str!("../../../../tests/fixtures/superh-decode.tsv");
    assert!(vectors(SUPERH, table) > 2_800);
}

fn superh_elf(flags: u32, big: bool, code: &[u8]) -> Vec<u8> {
    let header = Header {
        machine: images::EM_SH,
        wide: false,
        big,
        flags,
    };
    images::elf(header, code)
}

/// The rows of [`images::SUPERH`] in front of the address of a function.
const SUPERH_LISTING: [(u64, &str); 18] = [
    (0x00, "sts.l pr,@-r15"),
    (0x02, "mov.l ^24,r1"),
    (0x04, "jsr @r1"),
    (0x06, slot!("mov #5,r4")),
    (0x08, "tst r0,r0"),
    (0x0a, "bt.s ^1c"),
    (0x0c, slot!("add #-4,r15")),
    (0x0e, "bsr ^28"),
    (0x10, slot!("mov r0,r4")),
    (0x12, "fmov @r4+,fr2"),
    (0x14, "fsca fpul,dr4"),
    (0x16, "movua.l @r4+,r0"),
    (0x18, "bra ^0"),
    (0x1a, slot!("stc.l r3_bank,@-r2")),
    (0x1c, "lds.l @r15+,pr"),
    (0x1e, "rts"),
    (0x20, slot!("add #4,r15")),
    (0x22, "nop"),
];

/// The rows of a SuperH listing, where `^` and digits are an address.
fn superh_rows(code: u64, listing: &[(u64, &str)]) -> Vec<(u64, String)> {
    let listing = listing.iter().map(|(at, text)| {
        let text = match text.split_once('^') {
            Some((start, rest)) => {
                let (digits, end) = rest.split_at(rest.find(',').unwrap_or(rest.len()));
                let target = u64::from_str_radix(digits, 16).unwrap();
                format!("{start}{:#x}{end}", code + target)
            }
            None => (*text).to_owned(),
        };
        (code + at, text)
    });
    listing.collect()
}

#[test]
fn a_superh_header_opens_the_file_in_code() {
    let little = &images::SUPERH[..];
    let big: Vec<u8> = little
        .chunks(2)
        .flat_map(|unit| [unit[1], unit[0]])
        .collect();
    for (image, offset, code) in [
        (
            superh_elf(images::EF_SH4A, false, little),
            ELF_OFFSET,
            ELF_CODE,
        ),
        (
            superh_elf(images::EF_SH4A, true, &big),
            ELF_OFFSET,
            ELF_CODE,
        ),
    ] {
        let mut editor = open(image.clone(), vec![plugin(SUPERH)], 0);
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor().get(), offset);
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(profile(&editor), Some("sh4a"));
        let listing = superh_rows(code, &SUPERH_LISTING);
        assert_eq!(texts(&mut editor, listing.len()), listing);
        // Follow the conditional branch and the call, and return.
        for (from, target) in [(0x0a, 0x1c), (0x0e, images::SUPERH_FUNCTION)] {
            let from = offset + from;
            editor
                .dispatch(Command::Goto(FileOffset::new(from)))
                .unwrap();
            let _ = editor.code_rows(1).unwrap();
            editor.dispatch(Command::FollowBranch(1)).unwrap();
            assert_eq!(editor.cursor().get(), offset + target);
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(editor.cursor().get(), from);
        }
        // Without the plugin the file shows its raw bytes.
        let mut plain = open(image, Vec::new(), offset);
        assert_eq!(plain.decode_context().mode, None);
        assert!(plain.code_rows(4).is_err());
    }
}

#[test]
fn a_superh_header_selects_the_processor() {
    let code = &images::SUPERH;
    for (flags, expected) in [
        (0, "sh4a"),
        (1, "sh1"),
        (2, "sh2"),
        (3, "sh3"),
        (4, "shdsp"),
        (images::EF_SH3_DSP, "sh3dsp"),
        (6, "sh3dsp"),
        (8, "sh3e"),
        (images::EF_SH4, "sh4"),
        (11, "sh2e"),
        (images::EF_SH4A, "sh4a"),
        (images::EF_SH2A, "sh2a"),
        // Processors without some units, and code for two of them.
        (16, "sh4"),
        (17, "sh4a"),
        (18, "sh4"),
        (19, "sh2a"),
        (20, "sh3"),
        (21, "sh4"),
        (22, "sh3"),
        (23, "sh4"),
        (24, "sh3e"),
        // Position-independent code for FDPIC systems.
        (0x8100 | images::EF_SH4, "sh4"),
    ] {
        let image = superh_elf(flags, false, code);
        let editor = open(image, vec![plugin(SUPERH)], ELF_OFFSET);
        assert_eq!(profile(&editor), Some(expected), "{flags:#x}");
    }
    // SHmedia code of the SH-5 stays raw.
    let image = superh_elf(images::EF_SH5, false, code);
    let mut editor = open(image, vec![plugin(SUPERH)], ELF_OFFSET);
    assert_eq!(editor.decode_context().mode, None);
    assert!(editor.code_rows(4).is_err());
    for (machine, expected) in [
        (0x1a2, Some("sh3")),
        (0x1a3, Some("sh3dsp")),
        (0x1a4, Some("sh3e")),
        (images::PE_SH4, Some("sh4")),
        (0x1a8, None),
    ] {
        let image = images::pe(machine, false, code);
        let editor = open(image, vec![plugin(SUPERH)], PE_OFFSET);
        assert_eq!(profile(&editor), expected, "{machine:#x}");
    }
}

#[test]
fn superh_instructions_of_4_bytes_step_as_one() {
    let listing = [
        (0x00, "movi20 #-74565,r1"),
        (0x04, "mov.l r1,@(4092,r15)"),
        (0x08, "bld.b #3,@(17,r2)"),
        // This call has no delay slot.
        (0x0c, "jsr/n @r1"),
        (0x0e, "divu r0,r3"),
        (0x10, "bra ^0"),
        (0x12, slot!("bclr #7,r3")),
        (0x14, "movml.l r14,@-r15"),
        (0x16, "nop"),
    ];
    let image = superh_elf(images::EF_SH2A, true, &images::SUPERH_2A);
    let mut editor = open(image, vec![plugin(SUPERH)], ELF_OFFSET);
    assert_eq!(
        texts(&mut editor, listing.len()),
        superh_rows(ELF_CODE, &listing)
    );
    let listing = [
        (0x00, "ldrs ^6"),
        (0x02, "ldre ^a"),
        (0x04, "setrc #16"),
        (
            0x06,
            "padd x0,m0,a0 pmuls x1,y1,m0 movx.w @r4+,x0 movy.w @r6+r9,y1",
        ),
        (0x0a, "dct pshl a0,y0,a1"),
        (0x0e, "movs.l a0,@r2+"),
        (0x10, "rts"),
        (0x12, slot!("nopx nopy")),
    ];
    let image = superh_elf(images::EF_SH3_DSP, false, &images::SUPERH_DSP);
    let mut editor = open(image, vec![plugin(SUPERH)], ELF_OFFSET);
    assert_eq!(
        texts(&mut editor, listing.len()),
        superh_rows(ELF_CODE, &listing)
    );
}

#[test]
fn a_superh_literal_in_a_delay_slot_has_no_address() {
    // `bra` with `mov.l` and `mova` with `mov.w` behind it, on both sides of
    // the slot. There the program counter is already that of the target.
    let mut code = vec![0x0a, 0xa0, 0x03, 0xd1, 0x02, 0xc7, 0x01, 0x92];
    code.resize(0x1c, 0);
    let mut editor = raw(&plugin(SUPERH), code, 0x1000, "sh3");
    let rows = editor.code_rows(4).unwrap();
    let decoded: Vec<(&str, Option<DelaySlot>, bool)> = rows
        .iter()
        .map(|row| {
            let instruction = &row.instruction;
            (
                instruction.text.as_str(),
                instruction.delay_slot,
                instruction.direct_branch.is_some() || instruction.address_operand.is_some(),
            )
        })
        .collect();
    assert_eq!(
        decoded,
        [
            ("bra 0x1018", None, true),
            ("mov.l @(12,pc),r1", Some(DelaySlot::Always), false),
            ("mova 0x1010,r0", None, true),
            ("mov.w 0x100c,r2", None, true),
        ]
    );
}

#[test]
fn a_reference_search_finds_superh_calls_and_literals() {
    let image = superh_elf(images::EF_SH4A, false, &images::SUPERH);
    let hit = |at: u64, class: &str| (ELF_OFFSET + at, class.to_owned(), 2);
    for (target, expected) in [
        (0, vec![hit(0x18, "Branch")]),
        (
            images::SUPERH_FUNCTION,
            vec![hit(0x0e, "Branch"), hit(0x2e, "Branch")],
        ),
        (images::SUPERH_LITERAL, vec![hit(0x02, "Memory")]),
    ] {
        let mut editor = open(image.clone(), vec![plugin(SUPERH)], ELF_OFFSET + target);
        assert_eq!(references(&mut editor, 4096), expected);
    }
}

#[test]
fn an_unknown_or_cut_superh_instruction_shows_as_bytes() {
    let plugin = plugin(SUPERH);
    for (cpu, bytes, status) in [
        // `movua.l` came with the SH-4A, `movs.w` needs a register that exists.
        ("sh4", &[0xe9, 0x44][..], DecodeStatus::Unknown),
        ("sh3dsp", &[0x04, 0xf4], DecodeStatus::Unknown),
        // A bit instruction of the SH-2A that does not exist.
        ("sh2a", &[0x39, 0x32, 0x11, 0x70], DecodeStatus::Unknown),
        ("sh4a", &[0x09], DecodeStatus::Truncated),
        ("sh2a", &[0xe0, 0x01], DecodeStatus::Truncated),
        ("sh2a", &[0xe0, 0x01, 0xbb], DecodeStatus::Truncated),
        ("sh3dsp", &[0x4b, 0xf8], DecodeStatus::Truncated),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0, cpu);
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows.len(), 1, "{cpu} {bytes:x?}");
        assert_eq!(rows[0].instruction.status, status, "{cpu} {bytes:x?}");
        assert_eq!(rows[0].instruction.length, bytes.len());
    }
}

#[test]
fn efi_byte_code_has_the_text_of_the_specification() {
    let table = include_str!("../../../../tests/fixtures/ebc-decode.tsv");
    assert!(vectors(EBC, table) > 1300);
}

#[test]
fn an_efi_byte_code_header_opens_the_file_in_code() {
    let listing = [
        (0x00, "MOVqw R0,R0(-2,-128)"),
        (0x04, "MOVRELw R1,@40"),
        (0x08, "CALL32 @2c"),
        (0x0e, "CMPI64weq R7,0x0"),
        (0x12, "JMP8cs @28"),
        (0x14, "MOVqq AT R1(+1,+8),AT R2(-1,-16)"),
        (0x26, "RET"),
        (0x28, "JMP8 @26"),
        (0x2a, "BREAK 3"),
        (0x2c, "ADD64 R7,R1(+16)"),
        (0x30, "CALL32EXa AT R1(+3,+24)"),
        (0x36, "JMP32a @0"),
        (0x3c, "RET"),
    ];
    let pe = |wide| images::pe(images::PE_EBC, wide, &images::EBC);
    for (image, offset, code) in [
        (pe(true), PE_OFFSET, PE_CODE),
        (pe(false), PE_OFFSET, PE_CODE),
        (images::te(images::PE_EBC, &images::EBC), TE_OFFSET, TE_CODE),
    ] {
        let mut editor = open(image.clone(), vec![plugin(EBC)], 0);
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor().get(), offset);
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(profile(&editor), Some("vm1"));
        let expected: Vec<(u64, String)> = rows(code, &listing)
            .into_iter()
            .map(|(address, text)| (address, text.replace("AT ", "@")))
            .collect();
        assert_eq!(texts(&mut editor, listing.len()), expected);
        // Follow the call and a jump, and return.
        for (from, target) in [(0x08, images::EBC_FUNCTION), (0x12, 0x28), (0x36, 0)] {
            let from = offset + from;
            editor
                .dispatch(Command::Goto(FileOffset::new(from)))
                .unwrap();
            let _ = editor.code_rows(1).unwrap();
            editor.dispatch(Command::FollowBranch(1)).unwrap();
            assert_eq!(editor.cursor().get(), offset + target);
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(editor.cursor().get(), from);
        }
        // Without the plugin the file shows its raw bytes.
        let mut plain = open(image, Vec::new(), offset);
        assert_eq!(plain.decode_context().mode, None);
        assert!(plain.code_rows(4).is_err());
    }
}

#[test]
fn a_reference_search_finds_efi_byte_code_calls_jumps_and_data() {
    let image = images::pe(images::PE_EBC, true, &images::EBC);
    let hit = |at: u64, kind: &str, length| (PE_OFFSET + at, kind.to_owned(), length);
    for (target, expected) in [
        (0, vec![hit(0x36, "Branch", 6)]),
        (0x26, vec![hit(0x28, "Branch", 2)]),
        (images::EBC_FUNCTION, vec![hit(0x08, "Branch", 6)]),
        (images::EBC_STRING, vec![hit(0x04, "Memory", 4)]),
    ] {
        let mut editor = open(image.clone(), vec![plugin(EBC)], PE_OFFSET + target);
        assert_eq!(references(&mut editor, 4096), expected, "{target:x}");
    }
}

#[test]
fn an_efi_byte_code_instruction_of_18_bytes_steps_as_one() {
    let plugin = plugin(EBC);
    let mut editor = raw(&plugin, images::EBC.to_vec(), 0, "vm1");
    let long = FileOffset::new(0x14);
    editor.dispatch(Command::Goto(long)).unwrap();
    assert_eq!(editor.code_rows(1).unwrap()[0].instruction.length, 18);
    editor.dispatch(Command::MoveCode(1)).unwrap();
    assert_eq!(editor.cursor().get(), 0x26);
    editor.dispatch(Command::MoveCode(-1)).unwrap();
    assert_eq!(editor.cursor(), long);
}

#[test]
fn an_unknown_or_cut_efi_byte_code_instruction_shows_as_bytes() {
    let plugin = plugin(EBC);
    let long = &images::EBC[0x14..0x26];
    for (bytes, status) in [
        // A reserved opcode, an index for a direct operand and an index with
        // more bits for the natural units than it has.
        (&[0x27, 0x00][..], DecodeStatus::Unknown),
        (&[0x9d, 0x21, 0x00, 0x00], DecodeStatus::Unknown),
        (&[0x8c, 0xa1, 0x00, 0x70], DecodeStatus::Unknown),
        (&[0x04], DecodeStatus::Truncated),
        (&[0x8c, 0xa1, 0x00], DecodeStatus::Truncated),
        (&long[..17], DecodeStatus::Truncated),
        (&long[..2], DecodeStatus::Truncated),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0, "vm1");
        let rows = editor.code_rows(1).unwrap();
        assert_eq!(rows[0].instruction.status, status, "{bytes:x?}");
        let length = match status {
            DecodeStatus::Unknown => 2,
            _ => bytes.len(),
        };
        assert_eq!(rows[0].instruction.length, length, "{bytes:x?}");
    }
}

#[test]
fn mos_6502_instructions_have_the_text_of_da65() {
    let table = include_str!("../../../../tests/fixtures/mos6502-decode.tsv");
    assert_eq!(vectors_at(0x800, MOS6502, table), 2998);
}

#[test]
fn a_raw_6502_image_has_the_addresses_of_its_base() {
    // JSR to the instruction behind the loop at 0803h, and two jumps out of
    // the image.
    let code = [
        0x20, 6, 8, 0xd0, 0xfe, 0xea, 0xa9, 0, 0x4c, 0, 0xc0, 0x6c, 0, 8,
    ];
    let mut editor = raw(&plugin(MOS6502), code.to_vec(), 0x800, "6502");
    let expected = [
        (0x800, "JSR $0806"),
        (0x803, "BNE $0803"),
        (0x805, "NOP"),
        (0x806, "LDA #$00"),
        (0x808, "JMP $C000"),
        (0x80b, "JMP ($0800)"),
    ];
    let expected = expected.map(|(address, text)| (address, text.to_owned()));
    assert_eq!(texts(&mut editor, 6), expected);
    for (from, target) in [(0, 6), (3, 3)] {
        editor
            .dispatch(Command::Goto(FileOffset::new(from)))
            .unwrap();
        let _ = editor.code_rows(1).unwrap();
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor().get(), target);
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor().get(), from);
    }
    // The image has no byte at C000h.
    editor.dispatch(Command::Goto(FileOffset::new(8))).unwrap();
    let _ = editor.code_rows(1).unwrap();
    assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
    assert_eq!(editor.cursor().get(), 8);
}

#[test]
fn an_opcode_of_the_6502_family_depends_on_the_profile() {
    let plugin = plugin(MOS6502);
    let bra = [0x80, 2, 0xea, 0xea, 0xea];
    let bbr = [0x0f, 0x12, 5, 0xea, 0xea];
    for (cpu, bytes, text, length) in [
        ("6502", bra, "#UD ; undocumented", 1),
        ("6502x", bra, "NOP #$02 ; undocumented", 2),
        ("65c02", bra, "BRA $0804", 2),
        ("r65c02", bra, "BRA $0804", 2),
        ("6502x", bbr, "SLO $0512 ; ASL+ORA", 3),
        ("65c02", bbr, "#UD ; reserved NOP", 1),
        ("r65c02", bbr, "BBR0 $12,$0808", 3),
        ("w65c02s", bbr, "BBR0 $12,$0808", 3),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0x800, cpu);
        let row = editor.code_rows(1).unwrap().remove(0).instruction;
        assert_eq!(row.display_text(), text, "{cpu}");
        assert_eq!(row.length, length, "{cpu}");
    }
}

#[test]
fn a_6502_image_that_ends_at_the_last_address_stops_there() {
    let code = vec![0xea, 0xd0, 0xfd, 0x20];
    let mut editor = raw(&plugin(MOS6502), code, 0xfffc, "65c02");
    let expected = [(0xfffc, "NOP"), (0xfffd, "BNE $FFFC"), (0xffff, "#TRUNC")];
    let expected = expected.map(|(address, text)| (address, text.to_owned()));
    assert_eq!(texts(&mut editor, 9), expected);
}

#[test]
fn a_reference_search_finds_6502_calls_branches_and_data() {
    let code = vec![
        0x20, 6, 8, 0xd0, 1, 0xea, 0x60, 0x4c, 6, 8, 0x0f, 0x12, 0xf9,
    ];
    let hit = |at: u64, length| (at, "Branch".to_owned(), length);
    let mut editor = raw(&plugin(MOS6502), code, 0x800, "r65c02");
    editor.dispatch(Command::Goto(FileOffset::new(6))).unwrap();
    let found = vec![hit(0, 3), hit(3, 2), hit(7, 3), hit(10, 3)];
    assert_eq!(references(&mut editor, 4096), found);
    let code = vec![0xad, 6, 8, 0x8d, 6, 8, 0];
    let mut editor = raw(&plugin(MOS6502), code, 0x800, "6502");
    editor.dispatch(Command::Goto(FileOffset::new(6))).unwrap();
    let hit = |at: u64| (at, "Memory".to_owned(), 3);
    assert_eq!(references(&mut editor, 4096), vec![hit(0), hit(3)]);
}

#[test]
fn sm83_instructions_have_the_text_of_objdump() {
    let table = include_str!("../../../../tests/fixtures/sm83-decode.tsv");
    assert_eq!(vectors_at(0x150, GAMEBOY, table), 596);
}

#[test]
fn a_raw_game_boy_image_has_the_addresses_of_its_base() {
    // A bank without a cartridge header: CALL, JR back, RST and JP (HL).
    let code = [0xcd, 5, 0x40, 0x18, 0xfe, 0xc9, 0xff, 0xe9, 0xc3, 0, 0xc0];
    let mut editor = raw(&plugin(GAMEBOY), code.to_vec(), 0x4000, "-");
    let expected = [
        (0x4000, "CALL $4005"),
        (0x4003, "JR $4003"),
        (0x4005, "RET"),
        (0x4006, "RST $38"),
        (0x4007, "JP (HL)"),
        (0x4008, "JP $C000"),
    ];
    let expected = expected.map(|(address, text)| (address, text.to_owned()));
    assert_eq!(texts(&mut editor, 6), expected);
    let _ = editor.code_rows(1).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor().get(), 5);
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor().get(), 0);
    // The image has no byte at 0038h, at HL or at C000h.
    for at in [6, 7, 8] {
        editor.dispatch(Command::Goto(FileOffset::new(at))).unwrap();
        let _ = editor.code_rows(1).unwrap();
        assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
        assert_eq!(editor.cursor().get(), at);
    }
}

#[test]
fn z80_and_8080_instructions_have_the_text_of_other_disassemblers() {
    let table = include_str!("../../../../tests/fixtures/z80-decode.tsv");
    assert_eq!(vectors_at(0x800, Z80, table), 8900);
}

#[test]
fn a_raw_z80_image_has_the_addresses_of_its_base() {
    let follow = |editor: &mut Editor<MemorySource>, from: u64| {
        editor
            .dispatch(Command::Goto(FileOffset::new(from)))
            .unwrap();
        let _ = editor.code_rows(1).unwrap();
        let followed = editor.dispatch(Command::FollowBranch(1)).is_ok();
        let target = editor.cursor().get();
        if followed {
            editor.dispatch(Command::ReturnBranch).unwrap();
        }
        assert_eq!(editor.cursor().get(), from);
        followed.then_some(target)
    };
    // The base 0 of a ROM: a relative jump over two bytes to a loop, and a
    // restart, whose target is in the image too.
    let rom = vec![0x18, 2, 0, 0, 0x10, 0xfe, 0xc7, 0xe9];
    let mut editor = raw(&plugin(Z80), rom, 0, "z80");
    let expected = [
        (0, "JR 0004h"),
        (2, "NOP"),
        (3, "NOP"),
        (4, "DJNZ 0004h"),
        (6, "RST 00h"),
        (7, "JP (HL)"),
    ];
    let expected = expected.map(|(address, text)| (address, text.to_owned()));
    assert_eq!(texts(&mut editor, 6), expected);
    for (from, target) in [(0, Some(4)), (4, Some(4)), (6, Some(0)), (7, None)] {
        assert_eq!(follow(&mut editor, from), target, "{from}");
    }
    // The base 0100h of a CP/M program. 1234h is outside the image.
    let program = vec![0xc3, 5, 1, 0, 0, 0xcd, 0x34, 0x12, 0x3a, 4, 1];
    let mut editor = raw(&plugin(Z80), program, 0x100, "z80");
    let expected = [
        (0x100, "JP 0105h"),
        (0x103, "NOP"),
        (0x104, "NOP"),
        (0x105, "CALL 1234h"),
        (0x108, "LD A,(0104h)"),
    ];
    let expected = expected.map(|(address, text)| (address, text.to_owned()));
    assert_eq!(texts(&mut editor, 5), expected);
    for (from, target) in [(0, Some(5)), (5, None)] {
        assert_eq!(follow(&mut editor, from), target, "{from}");
    }
}

#[test]
fn an_opcode_of_the_z80_and_8080_depends_on_the_profile() {
    let plugin = plugin(Z80);
    for (cpu, bytes, text, length) in [
        ("z80", &[0x3a, 0, 0x20][..], "LD A,(2000h)", 3),
        ("8080.8080", &[0x3a, 0, 0x20], "LDA 2000h", 3),
        ("z80", &[0x20, 0], "JR NZ,0802h", 2),
        ("8080.8080", &[0x20, 0], "#UD ; undocumented", 1),
        ("8080.8080x", &[0x20, 0], "NOP ; undocumented", 1),
        ("8080.8085", &[0x20, 0], "RIM", 1),
        ("8080.8085", &[0x30, 0], "SIM", 1),
        ("8080.8080", &[0xdd, 5, 8, 0], "#UD ; undocumented", 3),
        (
            "8080.8080x",
            &[0xdd, 5, 8, 0],
            "CALL 0805h ; undocumented",
            3,
        ),
        ("8080.8085", &[0xdd, 5, 8, 0], "#UD ; undocumented", 3),
        (
            "8080.8085x",
            &[0xdd, 5, 8, 0],
            "JNK 0805h ; undocumented, if K=0",
            3,
        ),
        ("z80", &[0xdd, 0x7c], "#UD ; undocumented", 2),
        ("z80x", &[0xdd, 0x7c], "LD A,IXH ; undocumented", 2),
        // The rest of the instruction decodes without the prefix.
        (
            "z80x",
            &[0xdd, 0xdd, 0x7c],
            "#UD ; prefix without effect",
            1,
        ),
        ("z80", &[0xfd, 0x41], "#UD ; prefix without effect", 1),
        ("z80x", &[0xed, 0x77, 0], "#UD ; acts as two NOPs", 2),
        // Behind ED a prefix is an opcode, so it takes no operand.
        ("z80", &[0xed, 0xcb, 0x7c], "#UD ; acts as two NOPs", 2),
        (
            "z80",
            &[0xed, 0xdd, 0x21, 0x34, 0x12],
            "#UD ; acts as two NOPs",
            2,
        ),
        ("z80x", &[0xed, 0xed, 0x44], "#UD ; acts as two NOPs", 2),
        (
            "z80x",
            &[0xed, 0xfd, 0x21, 0x34, 0x12],
            "#UD ; acts as two NOPs",
            2,
        ),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0x800, cpu);
        let row = editor.code_rows(1).unwrap().remove(0).instruction;
        assert_eq!(row.display_text(), text, "{cpu} {bytes:x?}");
        assert_eq!(row.length, length, "{cpu} {bytes:x?}");
    }
}

/// The manual does not have these instructions, so the row says what they do.
#[test]
fn an_undocumented_8085_instruction_says_what_it_does() {
    let plugin = plugin(Z80);
    for (bytes, text, comment) in [
        (&[0x08][..], "DSUB", "HL=HL-BC"),
        (&[0x10], "ARHL", "HL=HL/2 signed"),
        (&[0x18], "RDEL", "rotate CY:DE left"),
        (&[0x28, 5], "LDHI 05h", "DE=HL+n"),
        (&[0x38, 5], "LDSI 05h", "DE=SP+n"),
        (&[0xcb], "RSTV", "0040h if V=1"),
        (&[0xd9], "SHLX", "(DE)=HL"),
        (&[0xdd, 5, 8], "JNK 0805h", "if K=0"),
        (&[0xed], "LHLX", "HL=(DE)"),
        (&[0xfd, 5, 8], "JK 0805h", "if K=1"),
    ] {
        for (cpu, expected) in [
            ("8080.8085x", format!("{text} ; undocumented, {comment}")),
            ("8080.8085", "#UD ; undocumented".to_owned()),
        ] {
            let mut editor = raw(&plugin, bytes.to_vec(), 0x800, cpu);
            let row = editor.code_rows(1).unwrap().remove(0).instruction;
            assert_eq!(row.display_text(), expected, "{cpu} {bytes:x?}");
            assert_eq!(row.length, bytes.len(), "{cpu} {bytes:x?}");
        }
    }
}

#[test]
fn a_cut_z80_or_8080_instruction_shows_as_bytes() {
    let plugin = plugin(Z80);
    for (cpu, bytes) in [
        ("z80", &[0xdd, 0xcb, 5][..]),
        ("z80", &[0xdd, 0xcb]),
        ("z80", &[0xdd]),
        ("z80", &[0xed]),
        ("z80", &[0xcb]),
        ("z80", &[0xdd, 0x36, 5]),
        ("z80", &[0xfd, 0x22, 5]),
        ("z80", &[0xed, 0x43, 5]),
        ("z80", &[0x18]),
        ("8080.8080", &[0x3a, 0]),
        ("8080.8080", &[0xcb, 0]),
        ("8080.8085", &[0x38]),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0x800, cpu);
        let row = editor.code_rows(1).unwrap().remove(0).instruction;
        assert_eq!(row.status, DecodeStatus::Truncated, "{cpu} {bytes:x?}");
        assert_eq!(row.length, bytes.len(), "{cpu} {bytes:x?}");
    }
    // A prefix has no effect on the opcode behind it, also when that is cut.
    let mut editor = raw(&plugin, vec![0xdd, 0x3e], 0x800, "z80");
    let rows = editor.code_rows(2).unwrap();
    let statuses: Vec<_> = rows.iter().map(|row| row.instruction.status).collect();
    assert_eq!(
        statuses,
        [DecodeStatus::InvalidEncoding, DecodeStatus::Truncated]
    );
}

#[test]
fn huc6280_instructions_have_the_text_of_da65_and_mame() {
    let table = include_str!("../../../../tests/fixtures/huc6280-decode.tsv");
    assert_eq!(vectors_at(0xe000, HUC6280, table), 636);
}

#[test]
fn the_65c02_profile_of_the_huc6280_plugin_reads_like_the_mos6502_plugin() {
    let table: String = include_str!("../../../../tests/fixtures/mos6502-decode.tsv")
        .lines()
        .filter(|line| line.starts_with("65c02\t"))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_eq!(vectors_at(0x800, HUC6280, &table), 570);
}

#[test]
fn the_instructions_of_the_huc6280_depend_on_the_profile() {
    let plugin = plugin(HUC6280);
    let shown = |cpu, code: &[u8]| {
        let mut editor = raw(&plugin, code.to_vec(), 0xe000, cpu);
        let row = editor.code_rows(1).unwrap().remove(0).instruction;
        (row.display_text().to_string(), row.length)
    };
    // One TII from 2000h to 3000h with the length 10h.
    let tii = [0x73, 0, 0x20, 0, 0x30, 0x10, 0];
    assert_eq!(shown("huc6280", &tii), ("TII $2000,$3000,$0010".into(), 7));
    let tam = [0x53, 1, 0, 0xea];
    assert_eq!(shown("huc6280", &tam), ("TAM #$01".into(), 2));
    // A 65C02 has nothing at 53h, and reads the next byte as an opcode.
    assert_eq!(shown("65c02", &tam), ("#UD ; reserved NOP".into(), 1));
    let mut editor = raw(&plugin, tam.to_vec(), 0xe000, "65c02");
    let rows = texts(&mut editor, 2);
    assert_eq!(rows[1], (0xe001, "ORA ($00,X)".into()));
}

#[test]
fn keys_of_huc6280_rows_follow_code_and_open_data() {
    // BSR and two block transfers, the second one with both ends in the
    // image, then a JSR out of the image.
    let code = [
        0x44, 0x0e, // BSR $E010
        0x73, 0x10, 0xe0, 0x00, 0x30, 0x10, 0x00, // TII $E010,$3000,$0010
        0x73, 0x10, 0xe0, 0x12, 0xe0, 0x04, 0x00, // TII $E010,$E012,$0004
        0x60, // RTS
        0x20, 0x00, 0xc0, // JSR $C000
    ];
    let mut editor = raw(&plugin(HUC6280), code.to_vec(), 0xe000, "huc6280");
    let rows = editor.code_rows(5).unwrap();
    // The number of the key of each row and of its second address.
    let keys: Vec<_> = rows
        .iter()
        .map(|row| (row.branch_number, row.pointer.map(|pointer| pointer.number)))
        .collect();
    assert_eq!(
        keys,
        [
            (Some(1), None),
            (Some(2), None),
            // Both transfers read the same bytes.
            (Some(2), Some(3)),
            (None, None),
            // The image has no byte at C000h.
            (None, None),
        ]
    );
    // The row of BSR, of the two block transfers, and the second key of the
    // last one. The keys are numbered from the top row of the screen.
    for (from, key, target, mode) in [
        (0, 1, 0x10, ViewMode::Code),
        (2, 1, 0x10, ViewMode::Hex),
        (9, 1, 0x10, ViewMode::Hex),
        (9, 2, 0x12, ViewMode::Hex),
    ] {
        editor
            .dispatch(Command::Goto(FileOffset::new(from)))
            .unwrap();
        let _ = editor.code_rows(1).unwrap();
        editor.dispatch(Command::FollowBranch(key)).unwrap();
        assert_eq!((editor.cursor().get(), editor.mode()), (target, mode));
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(
            (editor.cursor().get(), editor.mode()),
            (from, ViewMode::Code)
        );
    }
    editor.dispatch(Command::Goto(FileOffset::new(17))).unwrap();
    let _ = editor.code_rows(1).unwrap();
    assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
    assert_eq!(editor.cursor().get(), 17);
}

#[test]
fn a_huc6280_row_keys_the_address_that_has_bytes_in_the_file() {
    // TII $3000,$E000,$0001: only the destination is in the image.
    let code = [0x73, 0x00, 0x30, 0x00, 0xe0, 0x01, 0x00];
    let mut editor = raw(&plugin(HUC6280), code.to_vec(), 0xe000, "huc6280");
    let row = editor.code_rows(1).unwrap().remove(0);
    assert_eq!(
        (row.branch_number, row.pointer.map(|pointer| pointer.number)),
        (Some(1), None)
    );
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!((editor.cursor().get(), editor.mode()), (0, ViewMode::Hex));
}

#[test]
fn both_addresses_of_data_of_an_msp430_move_have_a_key() {
    // MOV &0200h,&0202h, and two words of data further on.
    let mut image = vec![0x92, 0x42, 0x00, 0x02, 0x02, 0x02];
    image.resize(0x204, 0);
    let mut editor = raw(&plugin(MSP430), image, 0, "msp430");
    let row = editor.code_rows(1).unwrap().remove(0);
    assert_eq!(row.instruction.text, "MOV &0200h,&0202h");
    assert_eq!(
        (row.branch_number, row.pointer.map(|pointer| pointer.number)),
        (Some(1), Some(2))
    );
    for (key, target) in [(1, 0x200), (2, 0x202)] {
        editor.dispatch(Command::FollowBranch(key)).unwrap();
        assert_eq!(
            (editor.cursor().get(), editor.mode()),
            (target, ViewMode::Hex)
        );
        editor.dispatch(Command::ReturnBranch).unwrap();
        let _ = editor.code_rows(1).unwrap();
    }
}

#[test]
fn a_reference_search_finds_huc6280_calls_and_both_ends_of_a_block_transfer() {
    // BSR, JSR and BRA to the last RTS.
    let code = vec![0x44, 6, 0x20, 8, 0xe0, 0x80, 1, 0x60, 0x60];
    let plugin = plugin(HUC6280);
    let mut editor = raw(&plugin, code, 0xe000, "huc6280");
    editor.dispatch(Command::Goto(FileOffset::new(8))).unwrap();
    let hit = |at: u64, length| (at, "Branch".to_owned(), length);
    assert_eq!(
        references(&mut editor, 4096),
        vec![hit(0, 2), hit(2, 3), hit(5, 2)]
    );
    // The source, the destination and the length of a block transfer, TST and
    // LDA all have E020h; a length is not an address.
    let mut code = vec![
        0x73, 0x20, 0xe0, 0x00, 0x20, 1, 0, 0x73, 0x00, 0x20, 0x20, 0xe0, 1, 0, 0x73, 0x00, 0x20,
        0x00, 0x30, 0x20, 0xe0, 0x93, 1, 0x20, 0xe0, 0xad, 0x20, 0xe0, 0x60,
    ];
    code.resize(0x20, 0xea);
    code.push(0);
    let mut editor = raw(&plugin, code, 0xe000, "huc6280");
    editor
        .dispatch(Command::Goto(FileOffset::new(0x20)))
        .unwrap();
    let hit = |at: u64, length| (at, "Memory".to_owned(), length);
    assert_eq!(
        references(&mut editor, 4096),
        vec![hit(0, 7), hit(7, 7), hit(21, 4), hit(25, 3)]
    );
}

#[test]
fn a_reference_search_finds_z80_calls_branches_and_data() {
    let hit = |at: u64, kind: &str, length| (at, kind.to_owned(), length);
    let code = vec![
        0xcd, 6, 1, 0x28, 1, 0, 0xc9, 0xc3, 6, 1, 0xdd, 0x22, 6, 1, 0x10, 0xf6,
    ];
    let mut editor = raw(&plugin(Z80), code, 0x100, "z80");
    editor.dispatch(Command::Goto(FileOffset::new(6))).unwrap();
    let found = vec![
        hit(0, "Branch", 3),
        hit(3, "Branch", 2),
        hit(7, "Branch", 3),
        hit(10, "Memory", 4),
        hit(14, "Branch", 2),
    ];
    assert_eq!(references(&mut editor, 4096), found);
}

/// `e_machine` of the MSP430.
const EM_MSP430: u16 = 105;

/// Where the flash of a small MSP430 starts.
const MSP430_FLASH: u64 = 0xc000;

/// A 32-bit little-endian ELF file of the MSP430 whose code is in the flash.
/// Its flags name the processor.
fn msp430_elf(flags: u32, code: &[u8]) -> Vec<u8> {
    let header = Header {
        machine: EM_MSP430,
        wide: false,
        big: false,
        flags,
    };
    let mut image = images::elf_at(header, MSP430_FLASH, code);
    // The program header: the segment is the code alone, at the address of the
    // flash and on a word.
    let (offset, length) = (ELF_OFFSET as u32, code.len() as u32);
    let flash = MSP430_FLASH as u32;
    for (at, value) in [
        (56, offset),
        (60, flash),
        (64, flash),
        (68, length),
        (72, length),
        (80, 2),
    ] {
        image[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    image
}

/// Where the key of the row at `from` leads, or `None` for a row without one.
/// The return leads back.
fn followed(editor: &mut Editor<MemorySource>, from: u64) -> Option<u64> {
    editor
        .dispatch(Command::Goto(FileOffset::new(from)))
        .unwrap();
    let _ = editor.code_rows(1).unwrap();
    let followed = editor.dispatch(Command::FollowBranch(1)).is_ok();
    let target = editor.cursor().get();
    if followed {
        editor.dispatch(Command::ReturnBranch).unwrap();
    }
    assert_eq!(editor.cursor().get(), from);
    followed.then_some(target)
}

/// The rows of a listing with the address of each.
fn listing(rows: &[(u64, &str)]) -> Vec<(u64, String)> {
    rows.iter()
        .map(|&(address, text)| (address, text.to_owned()))
        .collect()
}

#[test]
fn msp430_instructions_have_the_text_of_the_reference_table() {
    let table = include_str!("../../../../tests/fixtures/msp430-decode.tsv");
    assert_eq!(vectors_at(0x1000, MSP430, table), 6147);
}

#[test]
fn a_return_a_call_and_a_jump_to_itself_of_the_msp430() {
    let code = [0x30, 0x41, 0xb0, 0x12, 0x00, 0xc0, 0xff, 0x3f];
    let plugin = plugin(MSP430);
    for cpu in ["msp430", "msp430x"] {
        let mut editor = raw(&plugin, code.to_vec(), MSP430_FLASH, cpu);
        let expected = [
            (0xc000, "RET"),
            (0xc002, "CALL #0C000h"),
            (0xc006, "JMP 0C006h"),
        ];
        assert_eq!(texts(&mut editor, 3), listing(&expected), "{cpu}");
        for (from, target) in [(0, None), (2, Some(0)), (6, Some(6))] {
            assert_eq!(followed(&mut editor, from), target, "{cpu} {from}");
        }
    }
}

#[test]
fn an_msp430x_instruction_is_unknown_to_the_msp430() {
    let plugin = plugin(MSP430);
    for (bytes, text) in [
        (&[0xb0, 0x13, 0x20, 0xc0][..], "CALLA #0C020h"),
        (&[0x85, 0x01, 0x45, 0x23], "MOVA #12345h,R5"),
        (&[0x10, 0x01], "RETA"),
        (&[0x2f, 0x14], "PUSHM.A #3,R15"),
        (&[0x2d, 0x16], "POPM.A #3,R15"),
        (&[0x55, 0x01], "RRAM #1,R5"),
        (&[0x43, 0x18, 0x05, 0x11], "RPT #4 { RRAX R5"),
        (
            &[0x40, 0x18, 0x92, 0x42, 0x00, 0x02, 0x02, 0x02],
            "MOVX &0200h,&0202h",
        ),
    ] {
        let row = |cpu: &str| {
            let mut editor = raw(&plugin, bytes.to_vec(), MSP430_FLASH, cpu);
            let mut rows = editor.code_rows(2).unwrap();
            assert_eq!(rows.len(), 1, "{cpu} {bytes:x?}");
            rows.remove(0).instruction
        };
        let extended = row("msp430x");
        assert_eq!(extended.status, DecodeStatus::Decoded, "{text}");
        assert_eq!(extended.display_text(), text);
        assert_eq!(extended.length, bytes.len(), "{text}");
        // The MSP430 has the same length for it, so the code behind it stays
        // in step.
        let base = row("msp430");
        assert_eq!(base.status, DecodeStatus::Unknown, "{text}");
        assert_eq!(base.display_text(), "#UNK ; MSP430X", "{text}");
        assert_eq!(base.length, bytes.len(), "{text}");
    }
    // Without a selected processor the plugin has the MSP430.
    let mut editor = raw(&plugin, vec![0x10, 0x01], MSP430_FLASH, "msp430x");
    editor.dispatch(Command::SetCpuProfile(None)).unwrap();
    assert_eq!(texts(&mut editor, 1)[0].1, "#UNK ; MSP430X");
}

#[test]
fn only_registers_and_zero_repeat_an_msp430x_instruction() {
    // The same extension word for a count of 4, for a count in R6 and with the
    // carry as 0, in front of `ADD` and `PUSH`. The constants from 1 on have
    // another addressing mode than a register, and the processor then runs the
    // instruction once.
    let plugin = plugin(MSP430);
    let row = |extension: u16, word: u16| {
        let bytes = [extension.to_le_bytes(), word.to_le_bytes()].concat();
        let mut editor = raw(&plugin, bytes, MSP430_FLASH, "msp430x");
        let mut rows = editor.code_rows(2).unwrap();
        assert_eq!(rows.len(), 1, "{extension:04x} {word:04x}");
        let row = rows.remove(0).instruction;
        assert_eq!(row.status, DecodeStatus::Decoded, "{}", row.display_text());
        assert_eq!(row.length, 4);
        row.text
    };
    for (extension, repeat) in [(0x1843, "RPT #4"), (0x18c6, "RPT R6"), (0x1943, "RPTZ #4")] {
        for (word, text) in [
            (0x5405, "ADDX R4,R5"),
            (0x5305, "ADDX #0,R5"),
            (0x6305, "ADCX R5"),
            (0x1205, "PUSHX R5"),
            (0x1203, "PUSHX #0"),
        ] {
            assert_eq!(row(extension, word), format!("{repeat} {{ {text}"));
        }
        for (word, text) in [
            (0x5315, "INCX R5"),
            (0x5325, "INCDX R5"),
            (0x5335, "ADDX #-1,R5"),
            (0x5225, "ADDX #4,R5"),
            (0x5235, "ADDX #8,R5"),
            (0x1213, "PUSHX #1"),
            (0x1222, "PUSHX #4"),
        ] {
            assert_eq!(row(extension, word), text, "{extension:04x}");
        }
    }
}

#[test]
fn a_raw_msp430_image_has_the_addresses_of_its_base() {
    // A call, a loop, a call of code which is outside the image, a branch, a
    // call through the last vector, a call through a register, the function
    // and a jump to itself.
    let code = [
        0xb0, 0x12, 0x16, 0xc0, 0x1f, 0x83, 0xfe, 0x23, 0xb0, 0x12, 0x00, 0xf0, 0x30, 0x40, 0x18,
        0xc0, 0x92, 0x12, 0xfe, 0xff, 0x8c, 0x12, 0x30, 0x41, 0xff, 0x3f,
    ];
    let mut editor = raw(&plugin(MSP430), code.to_vec(), MSP430_FLASH, "msp430");
    let expected = [
        (0xc000, "CALL #0C016h"),
        (0xc004, "DEC R15"),
        (0xc006, "JNZ 0C004h"),
        (0xc008, "CALL #0F000h"),
        (0xc00c, "BR #0C018h"),
        (0xc010, "CALL &0FFFEh"),
        (0xc014, "CALL R12"),
        (0xc016, "RET"),
        (0xc018, "JMP 0C018h"),
    ];
    assert_eq!(texts(&mut editor, 9), listing(&expected));
    // Only a row whose target is in the image has a key. The same target has
    // the same key.
    let rows = editor.code_rows(9).unwrap();
    let keys: Vec<Option<usize>> = rows.iter().map(|row| row.branch_number).collect();
    let (first, second, third) = (Some(1), Some(2), Some(3));
    assert_eq!(
        keys,
        [first, None, second, None, third, None, None, None, third]
    );
    for (from, target) in [
        (0x00, Some(0x16)),
        (0x06, Some(0x04)),
        (0x08, None),
        (0x0c, Some(0x18)),
        (0x10, None),
        (0x14, None),
        (0x18, Some(0x18)),
    ] {
        assert_eq!(followed(&mut editor, from), target, "{from:x}");
    }
}

#[test]
fn msp430x_calls_and_branches_reach_addresses_of_20_bits() {
    // Above 64 KiB: `CALLA`, a jump, `BRA`, a `CALLA` out of the image and
    // `RETA`.
    let code = [
        0xb1, 0x13, 0x0e, 0x00, 0xfd, 0x3f, 0x80, 0x01, 0x0e, 0x00, 0xb0, 0x13, 0x00, 0x20, 0x10,
        0x01,
    ];
    let mut editor = raw(&plugin(MSP430), code.to_vec(), 0x1_0000, "msp430x");
    let expected = [
        (0x1_0000, "CALLA #1000Eh"),
        (0x1_0004, "JMP 10000h"),
        (0x1_0006, "BRA #1000Eh"),
        (0x1_000a, "CALLA #2000h"),
        (0x1_000e, "RETA"),
    ];
    assert_eq!(texts(&mut editor, 5), listing(&expected));
    for (from, target) in [
        (0x0, Some(0xe)),
        (0x4, Some(0x0)),
        (0x6, Some(0xe)),
        (0xa, None),
        (0xe, None),
    ] {
        assert_eq!(followed(&mut editor, from), target, "{from:x}");
    }
}

#[test]
fn msp430_targets_have_the_address_and_the_use_of_each_operand() {
    // The processor, the address, the bytes, the text and the targets. The
    // addresses follow from the bytes: a distance from the program counter
    // counts from its own word.
    const ROWS: &str = "\
msp430  C000  9212E0FF          CALL &0FFE0h           | vector FFE0
msp430  C000  1042E0FF          BR &0FFE0h             | vector FFE0
msp430  C000  90121E00          CALL 0C020h            | vector C020
msp430  C000  10401E00          BR 0C020h              | vector C020
msp430x C000  81134523          CALLA &12345h          | vector 12345
msp430x C000  90131E00          CALLA 0C020h           | vector C020
msp430x C000  20014523          BRA &12345h            | vector 12345
msp430  C000  B01221C0          CALL #0C021h           | call C020
msp430  C000  A212              CALL #4                | call 4
msp430  C000  304021C0          BR #0C021h             | jump C020
msp430  C000  0043              BR #0                  | jump 0
msp430x C000  B1134523          CALLA #12345h          | call 12344
msp430x C000  80014523          BRA #12345h            | jump 12344
msp430x C000  4018304020C0      MOVX #0C020h,PC        | jump C020
msp430x C000  40180043          CLRX PC                | jump 0
msp430  C000  8512              CALL R5                |
msp430  C000  A512              CALL @R5               |
msp430  C000  95121000          CALL 0010h(R5)         |
msp430  C000  3045              BR @R5+                |
msp430x C000  55131000          CALLA 0010h(R5)        |
msp430x C000  0005              BRA @R5                |
msp430  C000  924200020202      MOV &0200h,&0202h      | read 200, write 202
msp430  C000  82950002          CMP R5,&0200h          | read 200
msp430  C000  82B50002          BIT R5,&0200h          | read 200
msp430  C000  12120002          PUSH &0200h            | read 200
msp430  C000  12100002          RRC &0200h             | write 200
msp430x C000  C118924200020202  MOVX &10200h,&10202h   | read 10200, write 10202
msp430  FFFE  0124              JZ 0002h               | branch 2
msp430x FFFE  0124              JZ 10002h              | branch 10002
msp430x FFFFE 0124              JZ 0002h               | branch 2
msp430  0     FE3F              JMP 0FFFEh             | jump FFFE
msp430x 0     FE3F              JMP 0FFFFEh            | jump FFFFE
msp430  C000  154000F0          MOV 0B002h,R5          | read B002
msp430x C000  154000F0          MOV 0B002h,R5          | read B002
msp430x 10000 154000F0          MOV 0F002h,R5          | read F002
msp430x 10000 15400010          MOV 11002h,R5          | read 11002
msp430x C000  350000F0          MOVA 0B002h,R5         | read B002
msp430x 1000  350000F0          MOVA 0002h,R5          | read 2";
    let plugin = plugin(MSP430);
    let architecture = plugin.architectures()[0].clone();
    for row in ROWS.lines() {
        let (instruction, targets) = row.split_once('|').unwrap();
        let mut fields = instruction.split_whitespace();
        let mut field = || fields.next().unwrap();
        let (cpu, base, hex) = (field(), field(), field());
        let text = fields.collect::<Vec<_>>().join(" ");
        let code: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect();
        let request = DecodeRequest {
            architecture: &architecture,
            profile: architecture
                .profiles
                .iter()
                .position(|profile| profile.name.local() == cpu),
            address: VirtualAddress::new(u64::from_str_radix(base, 16).unwrap()),
            before: &[],
            bytes: &code,
            endian: Endian::Little,
            count: 1,
            records: None,
        };
        let decoded = plugin
            .decode(&request, || std::time::Duration::ZERO)
            .unwrap()
            .remove(0);
        assert_eq!(decoded.text, text, "{row}");
        assert_eq!(decoded.length, code.len(), "{row}");
        let found: Vec<_> = decoded
            .targets
            .iter()
            .map(|target| format!("{} {:X}", target.kind.name(), target.address.get()))
            .collect();
        assert_eq!(found.join(", "), targets.trim(), "{row}");
    }
}

#[test]
fn r3_is_a_number_in_an_msp430x_address_instruction() {
    // The compiler of TI writes `ADDA #2,R15` as the word 03EFh. R2 is the
    // register there.
    let words = [
        0x03efu16, 0x03e4, 0x03f4, 0x03d5, 0x03c5, 0x02e4, 0x04e5, 0x0110,
    ];
    let bytes = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    let mut editor = raw(&plugin(MSP430), bytes, MSP430_FLASH, "msp430x");
    let shown: Vec<_> = texts(&mut editor, 8)
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    let expected = [
        "INCDA R15",
        "INCDA R4",
        "DECDA R4",
        "TSTA R5",
        "CLRA R5",
        "ADDA SR,R4",
        "ADDA R4,R5",
        "RETA",
    ];
    assert_eq!(shown, expected);
}

#[test]
fn words_without_an_msp430_instruction_have_a_reason() {
    for (word, reason) in [
        (0x10c0u16, "no byte form"),
        (0x1003, "constant operand"),
        (0x1304, "reserved"),
        (0x1410, "register range"),
        (0x1800, "extension word"),
        (0x1850, "extension word"),
        (0x1a40, "extension word"),
    ] {
        // `MOV R5,R4` behind it is an instruction of its own.
        let bytes = [word.to_le_bytes(), 0x4504u16.to_le_bytes()].concat();
        let mut editor = raw(&plugin(MSP430), bytes, MSP430_FLASH, "msp430x");
        let rows = texts(&mut editor, 2);
        let expected = [
            (0xc000, format!("#UD ; {reason}")),
            (0xc002, "MOV R5,R4".to_owned()),
        ];
        assert_eq!(rows, expected, "{word:04x}");
    }
}

#[test]
fn a_cut_msp430_instruction_shows_as_bytes() {
    let plugin = plugin(MSP430);
    for bytes in [
        // `RET`, `CALL #`, `MOV` with two addresses and `JMP`.
        &[0x30, 0x41][..],
        &[0xb0, 0x12, 0x00, 0xc0],
        &[0x92, 0x42, 0x00, 0x02, 0x02, 0x02],
        &[0xff, 0x3f],
        // `CALLA #`, `MOVA #` and the longest, `MOVX` with two addresses.
        &[0xb0, 0x13, 0x00, 0xc0],
        &[0x85, 0x01, 0x45, 0x23],
        &[0x40, 0x18, 0x92, 0x42, 0x00, 0x02, 0x02, 0x02],
    ] {
        for length in 1..bytes.len() {
            for cpu in ["msp430", "msp430x"] {
                // A complete `RET` in front of the cut instruction.
                let file = [&[0x30, 0x41][..], &bytes[..length]].concat();
                let mut editor = raw(&plugin, file, MSP430_FLASH, cpu);
                let rows = editor.code_rows(3).unwrap();
                let place = format!("{cpu} {:x?}", &bytes[..length]);
                assert_eq!(rows.len(), 2, "{place}");
                assert_eq!(rows[0].instruction.text, "RET", "{place}");
                let cut = &rows[1].instruction;
                assert_eq!(cut.status, DecodeStatus::Truncated, "{place}");
                assert_eq!(cut.length, length, "{place}");
            }
        }
    }
}

#[test]
fn a_reference_search_finds_msp430_calls_branches_and_data() {
    let hit = |at: u64, kind: &str, length| (at, kind.to_owned(), length);
    // All of them name C016h: `CALL`, `JMP`, `BR`, a read and a write with an
    // absolute address and a read with an address relative to the program
    // counter.
    let code = vec![
        0xb0, 0x12, 0x16, 0xc0, 0x08, 0x3c, 0x30, 0x40, 0x16, 0xc0, 0x15, 0x42, 0x16, 0xc0, 0x82,
        0x45, 0x16, 0xc0, 0x16, 0x40, 0x02, 0x00, 0x30, 0x41,
    ];
    let mut editor = raw(&plugin(MSP430), code, MSP430_FLASH, "msp430");
    editor
        .dispatch(Command::Goto(FileOffset::new(0x16)))
        .unwrap();
    let found = vec![
        hit(0x00, "Branch", 4),
        hit(0x04, "Branch", 2),
        hit(0x06, "Branch", 4),
        hit(0x0a, "Memory", 4),
        hit(0x0e, "Memory", 4),
        hit(0x12, "Memory", 4),
    ];
    assert_eq!(references(&mut editor, 4096), found);
    // `CALLA`, `BRA` and `MOVA` with addresses of 20 bits.
    let code = vec![
        0xb1, 0x13, 0x0c, 0x00, 0x80, 0x01, 0x0c, 0x00, 0x25, 0x01, 0x0c, 0x00, 0x10, 0x01,
    ];
    let mut editor = raw(&plugin(MSP430), code, 0x1_0000, "msp430x");
    editor
        .dispatch(Command::Goto(FileOffset::new(0x0c)))
        .unwrap();
    let found = vec![
        hit(0x00, "Branch", 4),
        hit(0x04, "Branch", 4),
        hit(0x08, "Memory", 4),
    ];
    assert_eq!(references(&mut editor, 4096), found);
}

#[test]
fn an_msp430_header_selects_the_processor() {
    // `CALL` and `CALLA` of the function, a jump back, `NOP` and `RET`.
    let code = [
        0xb0, 0x12, 0x0c, 0xc0, 0xb0, 0x13, 0x0c, 0xc0, 0xfb, 0x3f, 0x03, 0x43, 0x30, 0x41,
    ];
    // The flags that GNU tools write for the MSP430x11 and for the MSP430X.
    for (flags, cpu, calla) in [
        (11, Some("msp430"), "#UNK ; MSP430X"),
        (45, Some("msp430x"), "CALLA #0C00Ch"),
    ] {
        let image = msp430_elf(flags, &code);
        let mut editor = open(image.clone(), vec![plugin(MSP430)], 0);
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor().get(), ELF_OFFSET, "{flags}");
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(decoder(&editor), "msp430", "{flags}");
        assert_eq!(profile(&editor), cpu, "{flags}");
        assert_eq!(editor.cpu_profile_override(), None);
        let expected = [
            (0xc000, "CALL #0C00Ch"),
            (0xc004, calla),
            (0xc008, "JMP 0C000h"),
            (0xc00a, "NOP"),
            (0xc00c, "RET"),
        ];
        assert_eq!(texts(&mut editor, 5), listing(&expected), "{flags}");
        let calla = (flags == 45).then_some(ELF_OFFSET + 0x0c);
        for (from, target) in [
            (0x00, Some(ELF_OFFSET + 0x0c)),
            (0x04, calla),
            (0x08, Some(ELF_OFFSET)),
        ] {
            let from = ELF_OFFSET + from;
            assert_eq!(followed(&mut editor, from), target, "{flags} {from:x}");
        }
        // Without the plugin the file shows its raw bytes.
        let mut plain = open(image, Vec::new(), ELF_OFFSET);
        assert!(plain.contributed_architectures().is_empty());
        assert_eq!(plain.decode_context().mode, None);
        assert!(plain.code_rows(4).is_err());
    }
    // The families with the same processor, and one without it. mspgcc has a bit
    // of its own and then 0 or 1. The compiler of TI and clang write 0, which
    // names no processor: the MSP430X decodes the code of both.
    let (base, x) = (Some("msp430"), Some("msp430x"));
    for (flags, cpu) in [
        (26, x),
        (46, x),
        (47, x),
        (54, x),
        (1, base),
        (44, base),
        (0x1000_0000, base),
        (0x1000_0001, x),
        (0, x),
    ] {
        let editor = open(msp430_elf(flags, &code), vec![plugin(MSP430)], ELF_OFFSET);
        assert_eq!(profile(&editor), cpu, "{flags:x}");
    }
}

#[test]
fn without_its_plugin_the_msp430_is_not_an_architecture() {
    let name = ContributedName::parse_architecture("msp430.msp430").unwrap();
    let mode = Some(DecodeMode::Contributed(name));
    let bytes = vec![0x30, 0x41];
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
    assert!(editor.contributed_architectures().is_empty());
    assert!(editor.dispatch(Command::SetDecodeMode(mode)).is_err());
    assert_eq!(editor.decode_mode_override(), None);
    // The package offers it, with both processors.
    load(&mut editor, vec![plugin(MSP430)]);
    let architectures = editor.contributed_architectures();
    let offered: Vec<_> = architectures
        .iter()
        .map(|architecture| {
            let profiles = architecture.profiles.iter();
            (
                architecture.name,
                profiles.map(|cpu| cpu.name.local()).collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(offered, [(name, vec!["msp430", "msp430x"])]);
    editor.dispatch(Command::SetDecodeMode(mode)).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    assert_eq!(texts(&mut editor, 1), [(0, "RET".to_owned())]);
}

#[test]
fn mcs51_instructions_have_the_text_of_other_disassemblers() {
    let table = include_str!("../../../../tests/fixtures/mcs51-decode.tsv");
    assert_eq!(vectors_at(0x700, MCS51, table), 1996);
}

#[test]
fn a_raw_8051_image_has_the_addresses_of_its_base() {
    let follow = |editor: &mut Editor<MemorySource>, from: u64| {
        editor
            .dispatch(Command::Goto(FileOffset::new(from)))
            .unwrap();
        let _ = editor.code_rows(1).unwrap();
        let followed = editor.dispatch(Command::FollowBranch(1)).is_ok();
        let target = editor.cursor().get();
        if followed {
            editor.dispatch(Command::ReturnBranch).unwrap();
        }
        assert_eq!(editor.cursor().get(), from);
        followed.then_some(target)
    };
    // The base 0 of a ROM: the reset vector, a call of a place outside the
    // image, a jump to itself and a jump that has no static target.
    let rom = vec![
        2, 0, 8, 0x12, 0x30, 0, 0x80, 0xfe, 0xd2, 0x90, 0x73, 0x93, 0x22,
    ];
    let mut editor = raw(&plugin(MCS51), rom, 0, "8051");
    let expected = [
        (0, "LJMP 0008h"),
        (3, "LCALL 3000h"),
        (6, "SJMP 0006h"),
        (8, "SETB P1.0"),
        (10, "JMP @A+DPTR"),
        (11, "MOVC A,@A+DPTR"),
        (12, "RET"),
    ];
    let expected = expected.map(|(address, text)| (address, text.to_owned()));
    assert_eq!(texts(&mut editor, 7), expected);
    for (from, target) in [
        (0, Some(8)),
        (3, None),
        (6, Some(6)),
        (10, None),
        (11, None),
        (12, None),
    ] {
        assert_eq!(follow(&mut editor, from), target, "{from}");
    }
    // At 0100h. The upper three bits of the target of ACALL come from its
    // opcode, the next five from the address of the following instruction.
    let code = vec![2, 0x12, 0x34, 0x12, 0, 0x30, 0x11, 0x23, 0x31, 0x23];
    let mut editor = raw(&plugin(MCS51), code, 0x100, "8051");
    let expected = [
        (0x100, "LJMP 1234h"),
        (0x103, "LCALL 0030h"),
        (0x106, "ACALL 0023h"),
        (0x108, "ACALL 0123h"),
    ];
    let expected = expected.map(|(address, text)| (address, text.to_owned()));
    assert_eq!(texts(&mut editor, 4), expected);
    // Every target is outside the image.
    for from in [0, 3, 6, 8] {
        assert_eq!(follow(&mut editor, from), None, "{from}");
    }
}

#[test]
fn an_8051_target_uses_the_address_of_the_next_instruction() {
    // The last two bytes of a 2 KiB block are followed by the next block, so
    // AJMP there jumps into that one. A distance wraps at 64 KiB.
    for (base, bytes, text) in [
        (0x07fd, &[0x01, 0x23][..], "AJMP 0023h"),
        (0x07fe, &[0x01, 0x23], "AJMP 0823h"),
        (0x07fe, &[0xf1, 0x23], "ACALL 0F23h"),
        (0x0ffe, &[0x21, 0], "AJMP 1100h"),
        (0xfffe, &[0x01, 5], "AJMP 0005h"),
        (0xfffd, &[0x80, 0x10], "SJMP 000Fh"),
        (0x0000, &[0x80, 0x80], "SJMP 0FF82h"),
        (0x2000, &[0x30, 0xe0, 0xfd], "JNB ACC.0,2000h"),
    ] {
        let mut editor = raw(&plugin(MCS51), bytes.to_vec(), base, "8051");
        let row = editor.code_rows(1).unwrap().remove(0).instruction;
        assert_eq!(row.display_text(), text, "{base:x} {bytes:x?}");
    }
}

#[test]
fn every_static_target_of_the_8051_has_its_key() {
    let plugin = plugin(MCS51);
    for opcode in 0..=255_u8 {
        // The instruction is at offset 10h of an image at 4000h. A distance
        // leads back to the first byte of the image.
        let back = |length: u8| 0_u8.wrapping_sub(0x10 + length);
        let (bytes, target) = match opcode {
            // LJMP and LCALL.
            0x02 | 0x12 => ([opcode, 0x45, 0x23], Some(0x523)),
            // AJMP and ACALL, whose opcode has the upper bits of the target.
            _ if opcode & 0x0f == 1 => {
                ([opcode, 0x23, 0], Some(u64::from(opcode >> 5) << 8 | 0x23))
            }
            // JC, JNC, JZ, JNZ, SJMP and DJNZ with a register.
            0x40 | 0x50 | 0x60 | 0x70 | 0x80 | 0xd8..=0xdf => ([opcode, back(2), 0], Some(0)),
            // JBC, JB, JNB, CJNE and DJNZ with a direct address.
            0x10 | 0x20 | 0x30 | 0xb4..=0xbf | 0xd5 => ([opcode, 0, back(3)], Some(0)),
            _ => ([opcode, 0x45, 0x23], None),
        };
        let mut image = vec![0; 0x800];
        image[0x10..0x13].copy_from_slice(&bytes);
        let mut editor = raw(&plugin, image, 0x4000, "8051");
        editor
            .dispatch(Command::Goto(FileOffset::new(0x10)))
            .unwrap();
        let _ = editor.code_rows(1).unwrap();
        let followed = editor.dispatch(Command::FollowBranch(1)).is_ok();
        let reached = followed.then(|| editor.cursor().get());
        assert_eq!(reached, target, "{opcode:02x}");
        if followed {
            editor.dispatch(Command::ReturnBranch).unwrap();
        }
        assert_eq!(editor.cursor().get(), 0x10, "{opcode:02x}");
    }
}

#[test]
fn a_register_of_the_8052_has_its_name_only_there() {
    let plugin = plugin(MCS51);
    for (cpu, bytes, text) in [
        ("8051", &[0xe5, 0xc8][..], "MOV A,0C8h"),
        ("8052", &[0xe5, 0xc8], "MOV A,T2CON"),
        ("8051", &[0xd2, 0xca], "SETB 0C8h.2"),
        ("8052", &[0xd2, 0xca], "SETB TR2"),
        ("8051", &[0xd2, 0xad], "SETB IE.5"),
        ("8052", &[0xd2, 0xad], "SETB ET2"),
        ("8051", &[0xd2, 0x90], "SETB P1.0"),
        ("8052", &[0xd2, 0x90], "SETB P1.0"),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0, cpu);
        let row = editor.code_rows(1).unwrap().remove(0).instruction;
        assert_eq!(row.display_text(), text, "{cpu} {bytes:x?}");
    }
}

#[test]
fn a_cut_8051_instruction_shows_as_bytes() {
    let plugin = plugin(MCS51);
    for bytes in [
        &[0x02][..],
        &[0x02, 0x12],
        &[0x12, 0],
        &[0x90, 0x12],
        &[0x01],
        &[0x11],
        &[0x80],
        &[0x10, 0x20],
        &[0x75, 0x30],
        &[0x85, 0x30],
        &[0xb4, 5],
        &[0xd5, 0x30],
        &[0xe5],
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0, "8051");
        let row = editor.code_rows(1).unwrap().remove(0).instruction;
        assert_eq!(row.status, DecodeStatus::Truncated, "{bytes:x?}");
        assert_eq!(row.length, bytes.len(), "{bytes:x?}");
    }
    // A5h is reserved and has one byte.
    let mut editor = raw(&plugin, vec![0xa5, 0x22], 0, "8051");
    let rows = editor.code_rows(2).unwrap();
    assert_eq!(rows[0].instruction.status, DecodeStatus::InvalidEncoding);
    assert_eq!(rows[0].instruction.display_text(), "#UD ; reserved");
    assert_eq!(rows[1].instruction.display_text(), "RET");
}

#[test]
fn a_reference_search_finds_8051_jumps_and_calls() {
    let hit = |at: u64, kind: &str, length| (at, kind.to_owned(), length);
    // MOV A,0Bh reads the internal RAM and MOV DPTR,#000Bh loads a number, so
    // neither refers to the code at 000Bh.
    let code = vec![
        0x12, 0, 0x0b, 0xe5, 0x0b, 0x90, 0, 0x0b, 0x80, 0xf6, 0x22, 0x11, 0x0b, 0xd8, 0xfc,
    ];
    let mut editor = raw(&plugin(MCS51), code, 0, "8051");
    editor.dispatch(Command::Goto(FileOffset::new(11))).unwrap();
    let found = vec![
        hit(0, "Branch", 3),
        hit(11, "Branch", 2),
        hit(13, "Branch", 2),
    ];
    assert_eq!(references(&mut editor, 4096), found);
}

#[test]
fn pdp11_instructions_have_the_text_of_other_disassemblers() {
    let table = include_str!("../../../../tests/fixtures/pdp11-decode.tsv");
    assert_eq!(vectors_at(0x200, PDP11, table), 3978);
}

#[test]
fn a_pdp11_row_with_two_operands_in_the_file_has_a_key_for_each() {
    // MOV @#001000,@#001002
    let image = vec![0xdf, 0x17, 0, 2, 2, 2];
    let mut editor = raw(&plugin(PDP11), image, 0x200, "all");
    let row = editor.code_rows(1).unwrap().remove(0);
    assert_eq!(row.branch_number, Some(1));
    assert_eq!(row.pointer.map(|key| key.number), Some(2));
    editor.dispatch(Command::FollowBranch(2)).unwrap();
    assert_eq!((editor.cursor().get(), editor.mode()), (2, ViewMode::Hex));
}

#[test]
fn pdp11_words_are_little_endian_with_either_byte_order_of_the_data() {
    let mut editor = raw(&plugin(PDP11), vec![0x87, 0], 0x200, "all");
    editor
        .dispatch(Command::SetEndian(Some(Endian::Big)))
        .unwrap();
    assert_eq!(texts(&mut editor, 1), [(0x200, "RTS PC".to_owned())]);
}

#[test]
fn a_raw_pdp11_image_has_octal_or_hexadecimal_addresses() {
    let plugin = plugin(PDP11);
    // 001000, which is 200h: JSR PC, a branch to itself and RTS PC, and at
    // 001014 the RTS PC of the subroutine.
    let image = [0xf7, 9, 8, 0, 0xff, 1, 0x87, 0, 0, 0, 0, 0, 0x87, 0];
    for (cpu, call, branch) in [
        ("all", "JSR PC,001014", "BR 001004"),
        ("pdphex.all", "JSR PC,0x020C", "BR 0x0204"),
    ] {
        let mut editor = raw(&plugin, image.to_vec(), 0x200, cpu);
        let expected = [
            (0x200, call),
            (0x204, branch),
            (0x206, "RTS PC"),
            (0x208, "HALT"),
            (0x20a, "HALT"),
            (0x20c, "RTS PC"),
        ];
        let expected = expected.map(|(address, text)| (address, text.to_owned()));
        assert_eq!(texts(&mut editor, 6), expected);
        let rows = editor.code_rows(6).unwrap();
        let target = rows[1].instruction.direct_branch.unwrap().address;
        assert_eq!(target, rows[1].instruction.address, "{cpu}");
        // The key of the call goes to the file offset 0Ch.
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor().get(), 0x0c);
        assert_eq!(editor.mode(), ViewMode::Code);
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor().get(), 0);
    }
    // Branches and SOB count in the 16 bits of an address.
    for (base, bytes, text) in [
        (0, [0x80, 1], "BR 177402"),
        (0, [0x3f, 0x7e], "SOB R0,177604"),
        (0xff00, [0x7f, 1], "BR 000000"),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), base, "all");
        assert_eq!(texts(&mut editor, 1), [(base, text.to_owned())]);
    }
}

#[test]
fn pdp11_code_follows_branches_jumps_and_calls_with_a_static_target() {
    use ViewMode::{Code, Hex};
    // 001000: the RTS PC that the other instructions name.
    let image = vec![
        0x87, 0, // RTS PC
        0xfe, 1, // BR 001000
        0xfd, 2, // BNE 001000
        0x44, 0x7e, // SOB R1,001000
        0x77, 0, 0xf4, 0xff, // JMP 001000
        0x5f, 0, 0, 2, // JMP @#001000
        0xf7, 9, 0xec, 0xff, // JSR PC,001000
        0x5f, 9, 0, 2, // JSR R5,@#001000
        0x49, 0, // JMP (R1)
        0xda, 9, // JSR PC,@(R2)+
        0x7f, 0, 0xe0, 0xff, // JMP @001000
        0xff, 9, 0xdc, 0xff, // JSR PC,@001000
        0x5f, 0, 0, 0xe0, // JMP @#160000
        0xea, 1, // BR 000776
        0x7f, 1, // BR 001452
        0xc0, 0x17, 0, 2, // MOV @#001000,R0
        0x37, 0x0a, 0xcc, 0xff, // CLR 001000
        0xc0, 0x15, 0, 2, // MOV #1000,R0
        0x73, 0, 0, 2, // JMP 1000(R3)
        0x40, 0x1c, 0, 2, // MOV 1000(R1),R0
        0x17, 0x0a, 0, 2, // CLR #1000
        0x1f, 0x0a, 0, 2, // CLR @#001000
        0xdf, 0x17, 0x70, 0xff, 0, 2, // MOV @#177560,@#001000
    ];
    let mut editor = raw(&plugin(PDP11), image, 0x200, "all");
    for (from, text, followed) in [
        (0x02, "BR 001000", Some(Code)),
        (0x04, "BNE 001000", Some(Code)),
        (0x06, "SOB R1,001000", Some(Code)),
        (0x08, "JMP 001000", Some(Code)),
        (0x0c, "JMP @#001000", Some(Code)),
        (0x10, "JSR PC,001000", Some(Code)),
        (0x14, "JSR R5,@#001000", Some(Code)),
        // A register has no static target.
        (0x18, "JMP (R1)", None),
        (0x1a, "JSR PC,@(R2)+", None),
        // The word at A has the address of the code, so the key opens it.
        (0x1c, "JMP @001000", Some(Hex)),
        (0x20, "JSR PC,@001000", Some(Hex)),
        // Behind the image and in front of it.
        (0x24, "JMP @#160000", None),
        (0x28, "BR 000776", None),
        (0x2a, "BR 001452", None),
        (0x2c, "MOV @#001000,R0", Some(Hex)),
        (0x30, "CLR 001000", Some(Hex)),
        // An immediate is a number and not an address.
        (0x34, "MOV #1000,R0", None),
        // Nor is an index through a register other than PC.
        (0x38, "JMP 1000(R3)", None),
        (0x3c, "MOV 1000(R1),R0", None),
        (0x40, "CLR #1000", None),
        (0x44, "CLR @#001000", Some(Hex)),
        // The first operand is a device register outside the image.
        (0x48, "MOV @#177560,@#001000", Some(Hex)),
    ] {
        editor
            .dispatch(Command::Goto(FileOffset::new(from)))
            .unwrap();
        let row = editor.code_rows(1).unwrap().remove(0);
        assert_eq!(row.instruction.text, text);
        let code = followed == Some(Code);
        assert_eq!(row.instruction.direct_branch.is_some(), code, "{text}");
        assert_eq!(row.branch_number.is_some(), followed.is_some(), "{text}");
        let result = editor.dispatch(Command::FollowBranch(1));
        assert_eq!(result.is_ok(), followed.is_some(), "{text}");
        if let Some(mode) = followed {
            assert_eq!((editor.cursor().get(), editor.mode()), (0, mode), "{text}");
            editor.dispatch(Command::ReturnBranch).unwrap();
        }
        assert_eq!((editor.cursor().get(), editor.mode()), (from, Code));
    }
}

#[test]
fn an_instruction_of_the_pdp11_depends_on_the_profile() {
    let plugin = plugin(PDP11);
    // Both decoders list the same profiles in the same order.
    let editor = raw(&plugin, vec![0, 0], 0x200, "all");
    let lists: Vec<Vec<&str>> = editor
        .contributed_architectures()
        .iter()
        .map(|one| one.profiles.iter().map(|one| one.name.local()).collect())
        .collect();
    assert_eq!(lists.len(), 2);
    assert_eq!(lists[0], lists[1]);
    for (cpu, bytes, text) in [
        // The K1801VM1G has MUL without the rest of EIS.
        ("all", &[0x01, 0x70][..], "MUL R1,R0"),
        ("base", &[0x01, 0x70], "#UD ; MUL is not in this profile"),
        ("eis", &[0x01, 0x70], "MUL R1,R0"),
        ("vm1", &[0x01, 0x70], "#UD ; MUL is not in this profile"),
        ("vm1g", &[0x01, 0x70], "MUL R1,R0"),
        ("vm2", &[0x01, 0x70], "MUL R1,R0"),
        ("vm1g", &[0x01, 0x72], "#UD ; DIV is not in this profile"),
        // An instruction outside the profile keeps its words.
        (
            "base",
            &[0x17, 0x70, 2, 0],
            "#UD ; MUL is not in this profile",
        ),
        (
            "base",
            &[0x17, 0x8d, 0xe0, 0],
            "#UD ; MTPS is not in this profile",
        ),
        ("vm1", &[0x17, 0x8d, 0xe0, 0], "MTPS #340"),
        ("fis", &[0x00, 0x7a], "FADD R0"),
        ("vm2", &[0x00, 0x7a], "FADD R0"),
        ("eis", &[0x00, 0x7a], "#UD ; FADD is not in this profile"),
        ("fp11", &[0x00, 0x7a], "#UD ; FADD is not in this profile"),
        ("fp11", &[0x00, 0xf0], "CFCC"),
        ("fis", &[0x00, 0xf0], "#UD ; CFCC is not in this profile"),
        ("vm2", &[0x00, 0xf0], "#UD ; CFCC is not in this profile"),
        ("all", &[0x9f, 0], "SPL 7"),
        ("vm2", &[0x9f, 0], "#UD ; SPL is not in this profile"),
        // The HALT mode of the K1801, and its undocumented repeats.
        ("vm1", &[0x0a, 0], "START"),
        ("vm2", &[0x0e, 0], "STEP"),
        ("all", &[0x0a, 0], "#UD ; START is not in this profile"),
        ("vm1", &[0x08, 0], "#UD ; acts as START"),
        ("vm1", &[0x0c, 0], "#UD ; acts as STEP"),
        ("vm2", &[0x10, 0], "RSEL"),
        ("vm1", &[0x10, 0], "#UD ; RSEL is not in this profile"),
        ("vm2", &[0x13, 0], "#UD ; acts as RCPC"),
        // A DEC processor has no words that act as an instruction of the K1801.
        ("all", &[0x08, 0], "#UD"),
        ("all", &[0x13, 0], "#UD"),
        ("all", &[0xb0, 0], ".WORD 260 ; no-op"),
        // The hexadecimal decoder has the same profiles.
        (
            "pdphex.base",
            &[0x01, 0x70],
            "#UD ; MUL is not in this profile",
        ),
        ("pdphex.vm1", &[0x17, 0x8d, 0xe0, 0], "MTPS #0x00E0"),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0x200, cpu);
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows.len(), 1, "{cpu} {bytes:x?}");
        let row = &rows[0].instruction;
        assert_eq!(row.display_text(), text, "{cpu} {bytes:x?}");
        assert_eq!(row.length, bytes.len(), "{cpu} {bytes:x?}");
    }
}

#[test]
fn a_cut_pdp11_instruction_shows_as_bytes() {
    let plugin = plugin(PDP11);
    for (cpu, bytes) in [
        // A lone byte, the first of a word.
        ("all", &[0x87][..]),
        // MOV #n,R0 and JSR PC,A without their words.
        ("all", &[0xc0, 0x15]),
        ("all", &[0xc0, 0x15, 1]),
        ("all", &[0xf7, 9]),
        // MOV 2(R1),4(R2) with one word of two, and with half of the second.
        ("all", &[0x72, 0x1c, 2, 0]),
        ("all", &[0x72, 0x1c, 2, 0, 4]),
        // Also an instruction outside the profile.
        ("base", &[0x17, 0x70]),
        ("pdphex.vm2", &[0x17, 0x70, 2]),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0x200, cpu);
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows.len(), 1, "{cpu} {bytes:x?}");
        let row = &rows[0].instruction;
        assert_eq!(row.status, DecodeStatus::Truncated, "{cpu} {bytes:x?}");
        assert_eq!(row.length, bytes.len(), "{cpu} {bytes:x?}");
        assert_eq!(row.direct_branch, None, "{cpu} {bytes:x?}");
    }
    // The last byte of an image of an odd length.
    let mut editor = raw(&plugin, vec![0x87, 0, 0x87], 0x200, "all");
    let expected = [(0x200, "RTS PC"), (0x202, "#TRUNC")];
    let expected = expected.map(|(address, text)| (address, text.to_owned()));
    assert_eq!(texts(&mut editor, 3), expected);
}

#[test]
fn a_reference_search_finds_pdp11_calls_branches_and_data() {
    let hit = |at: u64, kind: &str, length| (at, kind.to_owned(), length);
    let code = vec![
        0xf7, 9, 2, 0, // JSR PC,001006
        0, 1, // BR 001006
        0x87, 0, // RTS PC, at 001006
        0x5f, 0, 6, 2, // JMP @#001006
        0xc0, 0x17, 6, 2, // MOV @#001006,R0
        0x37, 0x0a, 0xf2, 0xff, // CLR 001006
        0x08, 0x7e, // SOB R0,001006
        0xc0, 0x15, 6, 2, // MOV #1006,R0
    ];
    let mut editor = raw(&plugin(PDP11), code, 0x200, "all");
    editor.dispatch(Command::Goto(FileOffset::new(6))).unwrap();
    let found = vec![
        hit(0, "Branch", 4),
        hit(4, "Branch", 2),
        hit(8, "Branch", 4),
        hit(12, "Memory", 4),
        hit(16, "Memory", 4),
        hit(20, "Branch", 2),
    ];
    assert_eq!(references(&mut editor, 4096), found);
}

#[test]
fn armv4t_instructions_have_the_text_of_objdump() {
    let table = include_str!("../../../../tests/fixtures/armv4t-decode.tsv");
    assert!(vectors_at(0x0800_0000, GBA, table) > 1_500);
}

/// The built-in decoder has an ARMv4T version of its own. Both know the same
/// instructions, and BLX is one from ARMv5T on.
#[test]
fn the_gba_plugin_and_the_built_in_armv4t_version_know_the_same_instructions() {
    const BASE: u64 = 0x0800_0000;
    let table = include_str!("../../../../tests/fixtures/armv4t-decode.tsv");
    let plugin = plugin(GBA);
    for (cpu, mode) in [("arm.-", DecodeMode::Arm), ("thumb.-", DecodeMode::Thumb)] {
        let bytes: Vec<u8> = table
            .lines()
            .filter_map(|line| line.strip_prefix(cpu)?.trim_start().split('\t').next())
            .flat_map(|hex| {
                (0..hex.len() / 2).map(|at| u8::from_str_radix(&hex[2 * at..2 * at + 2], 16))
            })
            .collect::<Result<_, _>>()
            .unwrap();
        let mut contributed = raw(&plugin, bytes.clone(), BASE, cpu);
        let mut built_in = raw(&plugin, bytes.clone(), BASE, cpu);
        let version = Command::SetArmRevision(Some(ArmRevision::V4T));
        for command in [Command::SetDecodeMode(Some(mode)), version] {
            built_in.dispatch(command).unwrap();
        }
        let mut at = 0;
        let mut branches = 0;
        while at < bytes.len() as u64 {
            let row = |editor: &mut Editor<MemorySource>| {
                editor.dispatch(Command::Goto(FileOffset::new(at))).unwrap();
                editor.code_rows(1).unwrap().remove(0).instruction
            };
            let (ours, known) = (row(&mut contributed), row(&mut built_in));
            let place = format!("{cpu} {at:x}: {} / {}", ours.text, known.text);
            assert_eq!(
                ours.status == DecodeStatus::Decoded,
                known.status == DecodeStatus::Decoded,
                "{place}"
            );
            assert_eq!(ours.length, known.length, "{place}");
            // The row of a plugin has only the targets that the file has.
            if let Some(target) = ours.direct_branch {
                let known = known.direct_branch.map(|target| target.address);
                assert_eq!(Some(target.address), known, "{place}");
                branches += 1;
            }
            at += ours.length as u64;
        }
        assert!(branches > 10, "{cpu}: {branches}");
    }
    let blx = |version| {
        let mut editor = raw(&plugin, vec![0x33, 0xff, 0x2f, 0xe1], BASE, "arm.-");
        for command in [
            Command::SetDecodeMode(Some(DecodeMode::Arm)),
            Command::SetArmRevision(Some(version)),
        ] {
            editor.dispatch(command).unwrap();
        }
        editor.code_rows(1).unwrap().remove(0).instruction
    };
    assert_ne!(blx(ArmRevision::V4T).status, DecodeStatus::Decoded);
    assert_eq!(blx(ArmRevision::V5T).text, "blx r3");
}

#[test]
fn a_reference_search_finds_arm_and_thumb_branches_and_data() {
    let hit = |at: u64, kind: &str, length| (at, kind.to_owned(), length);
    // BL, BEQ, LDR and ADR to the word at 14h.
    let words = [
        0xeb00_0003_u32,
        0x0a00_0002,
        0xe59f_0004,
        0xe28f_0000,
        0xe1a0_0000,
        0,
    ];
    let code = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    let mut editor = raw(&plugin(GBA), code, 0x300_0000, "arm.-");
    let at = Command::Goto(FileOffset::new(0x14));
    editor.dispatch(at).unwrap();
    let found = vec![
        hit(0, "Branch", 4),
        hit(4, "Branch", 4),
        hit(8, "Memory", 4),
        hit(12, "Memory", 4),
    ];
    assert_eq!(references(&mut editor, 4096), found);

    // The target of BL and B has no state bit in the address of the byte.
    let code = [0xf000_u16, 0xf802, 0xe001, 0x4800, 0x46c0];
    let code = code.iter().flat_map(|half| half.to_le_bytes()).collect();
    let mut editor = raw(&plugin(GBA), code, 0x300_0000, "thumb.-");
    editor.dispatch(Command::Goto(FileOffset::new(8))).unwrap();
    let found = vec![hit(0, "Branch", 4), hit(6, "Memory", 2)];
    assert_eq!(references(&mut editor, 4096), found);
}

#[test]
fn w65816_and_spc700_instructions_have_the_text_of_other_tools() {
    let table = include_str!("../../../../tests/fixtures/w65816-decode.tsv");
    assert_eq!(vectors_at(0x8000, W65816, table), 3290);
}

/// The rows from the first byte on, as Code shows them.
fn shown(editor: &mut Editor<MemorySource>, count: usize) -> Vec<String> {
    let rows = editor.code_rows(count).unwrap();
    rows.iter()
        .map(|row| row.instruction.display_text().into_owned())
        .collect()
}

#[test]
fn the_width_of_a_65816_immediate_comes_from_the_profile() {
    let plugin = plugin(W65816);
    let lda = [0xa9, 0x34, 0x12, 0x18];
    let ldx = [0xa2, 0x34, 0x12, 0x18];
    for (cpu, bytes, expected) in [
        ("m8x8", lda, ["LDA #$34 ; M8", "ORA ($18)"]),
        ("m8x16", lda, ["LDA #$34 ; M8", "ORA ($18)"]),
        ("m16x8", lda, ["LDA #$1234 ; M16", "CLC"]),
        ("m16x16", lda, ["LDA #$1234 ; M16", "CLC"]),
        ("m8x8", ldx, ["LDX #$34 ; X8", "ORA ($18)"]),
        ("m16x8", ldx, ["LDX #$34 ; X8", "ORA ($18)"]),
        ("m8x16", ldx, ["LDX #$1234 ; X16", "CLC"]),
        ("m16x16", ldx, ["LDX #$1234 ; X16", "CLC"]),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0x8000, cpu);
        assert_eq!(shown(&mut editor, 2), expected, "{cpu}");
    }
}

#[test]
fn rep_and_sep_change_the_widths_of_a_straight_run() {
    let plugin = plugin(W65816);
    for (bytes, expected) in [
        (
            &[0xc2, 0x20, 0xa9, 0x34, 0x12, 0xa2, 0x05, 0x60][..],
            &[
                "REP #$20",
                "LDA #$1234 ; M16 by REP",
                "LDX #$05 ; X8",
                "RTS",
            ][..],
        ),
        (
            &[0xc2, 0x30, 0xa0, 0, 1, 0xe2, 0x20, 0xc9, 7, 0xe0, 0, 2],
            &[
                "REP #$30",
                "LDY #$0100 ; X16 by REP",
                "SEP #$20",
                "CMP #$07 ; M8 by SEP",
                "CPX #$0200 ; X16 by REP",
            ],
        ),
        // A branch and a call come back to the next instruction.
        (
            &[
                0xc2, 0x20, 0xd0, 3, 0x20, 0, 0x90, 0x22, 0, 0x80, 1, 0x69, 1, 0,
            ],
            &[
                "REP #$20",
                "BNE $8007",
                "JSR $9000",
                "JSL $018000",
                "ADC #$0001 ; M16 by REP",
            ],
        ),
        // The code behind a jump or a return is reached from elsewhere.
        (
            &[0xc2, 0x20, 0x80, 2, 0xa9, 1, 0x60, 0x29, 1],
            &[
                "REP #$20",
                "BRA $8006",
                "LDA #$01 ; M8",
                "RTS",
                "AND #$01 ; M8",
            ],
        ),
        // PLP takes the flags from the stack.
        (
            &[0xc2, 0x20, 0x28, 0xa9, 1],
            &["REP #$20", "PLP", "LDA #$01 ; M8"],
        ),
        // These operands do not have the bits of M and X.
        (
            &[0xc2, 0xcf, 0xa9, 1, 0xe2, 0x01, 0xa2, 2],
            &["REP #$CF", "LDA #$01 ; M8", "SEP #$01", "LDX #$02 ; X8"],
        ),
        // The bytes of REP and SEP in the operands of ordinary code.
        (
            &[
                0x18, 0xa5, 0x10, 0x69, 1, 0x85, 0x10, 0xa5, 0x11, 0x69, 0, 0x85, 0x11, 0xad, 0xc2,
                0x20, 0x8d, 0xe2, 0x30, 0xa9, 5,
            ],
            &[
                "CLC",
                "LDA $10",
                "ADC #$01 ; M8",
                "STA $10",
                "LDA $11",
                "ADC #$00 ; M8",
                "STA $11",
                "LDA $20C2",
                "STA $30E2",
                "LDA #$05 ; M8",
            ],
        ),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0x8000, "m8x8");
        assert_eq!(shown(&mut editor, expected.len()), expected, "{bytes:x?}");
    }
    let mut editor = raw(&plugin, vec![0xe2, 0x30, 0xa9, 1, 0xa0, 2], 0, "m16x16");
    let expected = ["SEP #$30", "LDA #$01 ; M8 by SEP", "LDY #$02 ; X8 by SEP"];
    assert_eq!(shown(&mut editor, 3), expected);
}

/// A routine behind a table, whose last byte would take the first byte of the
/// routine as an operand. It has more rows than one call decodes.
fn w65816_routine() -> (Vec<u8>, usize) {
    let mut image = vec![0x9c, 0x15, 0x21, 0x60, 0, 1, 0x7f, 0xff, 0x3f, 0x12, 0x8d];
    let start = image.len();
    image.extend([0xc2, 0x30]);
    for index in 0..40 {
        // LDA #$xx12, STA $0800, INC A, CMP #$0100, BNE.
        image.extend([0xa9, 0x12, index, 0x8d, 0, 8, 0x1a, 0xc9, 0, 1, 0xd0, 0xfa]);
    }
    image.push(0x60);
    (image, start)
}

#[test]
fn a_65816_row_does_not_depend_on_the_first_row() {
    let plugin = plugin(W65816);
    let (image, start) = w65816_routine();
    let mut editor = raw(&plugin, image.clone(), 0x8000, "m8x8");
    editor
        .dispatch(Command::Goto(FileOffset::new(start as u64)))
        .unwrap();
    let rows = editor.code_rows(202).unwrap();
    let texts: Vec<String> = rows
        .iter()
        .map(|row| row.instruction.text.clone())
        .collect();
    assert_eq!(texts[0], "REP #$30");
    assert_eq!(texts[1], "LDA #$0012 ; M16 by REP");
    assert_eq!(texts[196], "LDA #$2712 ; M16 by REP");
    assert_eq!(texts[199], "CMP #$0100 ; M16 by REP");
    assert_eq!(texts[201], "RTS");
    // Each row alone, in a document that has not seen the others.
    for (index, row) in rows.iter().enumerate().step_by(7) {
        let mut editor = raw(&plugin, image.clone(), 0x8000, "m8x8");
        editor.dispatch(Command::Goto(row.offset)).unwrap();
        assert_eq!(shown(&mut editor, 1), [texts[index].clone()], "{index}");
        // The row above it is the same as from the start.
        if index > 0 {
            editor.dispatch(Command::MoveCode(-1)).unwrap();
            assert_eq!(editor.cursor(), rows[index - 1].offset, "{index}");
        }
    }
}

#[test]
fn a_65816_run_is_followed_for_512_bytes() {
    let plugin = plugin(W65816);
    let mut image = vec![0xc2, 0x20];
    image.resize(510, 0xea);
    image.extend([0xa9, 1, 0, 0xea, 0xa9, 1, 0, 0xea]);
    let mut editor = raw(&plugin, image, 0, "m8x8");
    let mut at = |offset| {
        editor
            .dispatch(Command::Goto(FileOffset::new(offset)))
            .unwrap();
        shown(&mut editor, 1).remove(0)
    };
    assert_eq!(at(510), "LDA #$0001 ; M16 by REP");
    assert_eq!(at(514), "LDA #$01 ; M8");
}

#[test]
fn a_65816_window_of_immediates_stays_inside_the_fuel_of_a_call() {
    // Each row looks at the 512 bytes in front of it.
    let image = [0xa9, 0xc2].repeat(2048);
    let mut editor = raw(&plugin(W65816), image, 0, "m8x8");
    editor
        .dispatch(Command::Goto(FileOffset::new(2048)))
        .unwrap();
    let rows = editor.code_rows(250).unwrap();
    assert!(
        rows.iter()
            .all(|row| row.instruction.text == "LDA #$C2 ; M8")
    );
}

#[test]
fn a_65816_image_has_addresses_of_24_bits() {
    let targets = |code: &[u8], base: u64| {
        let architecture = plugin(W65816).architectures()[0].clone();
        let request = DecodeRequest {
            architecture: &architecture,
            profile: None,
            address: VirtualAddress::new(base),
            before: &[],
            bytes: code,
            endian: Endian::Little,
            count: 1,
            records: None,
        };
        let row = plugin(W65816)
            .decode(&request, || std::time::Duration::ZERO)
            .unwrap()
            .remove(0);
        let targets = row.targets.iter();
        let targets = targets.map(|target| (target.kind.name(), target.address.get()));
        (row.text.clone(), targets.collect::<Vec<_>>())
    };
    for (code, base, text, expected) in [
        // The example of the issue.
        (
            &[0x22, 0x56, 0x34, 0x12][..],
            0x8000,
            "JSL $123456",
            Some(("call", 0x12_3456)),
        ),
        (
            &[0x5c, 0, 0x80, 0xc0],
            0x8000,
            "JML $C08000",
            Some(("jump", 0xc0_8000)),
        ),
        // The program bank is the one of the instruction.
        (
            &[0x20, 0, 0x90],
            0xc0_8000,
            "JSR $9000",
            Some(("call", 0xc0_9000)),
        ),
        (
            &[0x4c, 0, 0x90],
            0xc0_8000,
            "JMP $9000",
            Some(("jump", 0xc0_9000)),
        ),
        (
            &[0xd0, 0xfe],
            0x01_8000,
            "BNE $8000",
            Some(("branch", 0x01_8000)),
        ),
        (
            &[0x80, 2],
            0x01_8000,
            "BRA $8004",
            Some(("jump", 0x01_8004)),
        ),
        (
            &[0x82, 0, 0x10],
            0x01_8000,
            "BRL $9003",
            Some(("jump", 0x01_9003)),
        ),
        // The program counter does not leave its bank.
        (
            &[0x80, 4],
            0x01_fffe,
            "BRA $0004",
            Some(("jump", 0x01_0004)),
        ),
        (
            &[0x82, 0xfd, 0xff],
            0x7e_0000,
            "BRL $0000",
            Some(("jump", 0x7e_0000)),
        ),
        (
            &[0x82, 0xf0, 0xff],
            0x7e_0000,
            "BRL $FFF3",
            Some(("jump", 0x7e_fff3)),
        ),
        // Only a long address of data has its bank.
        (
            &[0xaf, 0, 0x20, 0x7e],
            0x8000,
            "LDA $7E2000",
            Some(("read", 0x7e_2000)),
        ),
        (
            &[0x8f, 0, 0x20, 0x7e],
            0x8000,
            "STA $7E2000",
            Some(("write", 0x7e_2000)),
        ),
        (&[0xbf, 0, 0x20, 0x7e], 0x8000, "LDA $7E2000,X", None),
        (&[0xad, 0, 0x20], 0x8000, "LDA $2000", None),
        (&[0xf4, 0, 0x20], 0x8000, "PEA $2000", None),
        (&[0x62, 0, 0x20], 0x8000, "PER $A003", None),
        (&[0x6c, 0, 0x20], 0x8000, "JMP ($2000)", None),
        (&[0x7c, 0, 0x20], 0x8000, "JMP ($2000,X)", None),
        (&[0xdc, 0, 0x20], 0x8000, "JML [$2000]", None),
        (&[0xfc, 0, 0x20], 0x8000, "JSR ($2000,X)", None),
    ] {
        let expected: Vec<_> = expected.into_iter().collect();
        assert_eq!(targets(code, base), (text.to_owned(), expected));
    }
}

#[test]
fn spc700_calls_have_their_target_and_tcall_its_table() {
    // 0FFFh: a call to 1200h, which the image has, and one of the upper page.
    let mut image = vec![0; 0x204];
    image[..12].copy_from_slice(&[
        0x3f, 0, 0x12, 0x4f, 0xc0, 0x01, 0xf1, 0x1f, 0, 0x12, 0x2f, 0xf4,
    ]);
    image[0x200] = 0x6f;
    let mut editor = raw(&plugin(W65816), image, 0x1000, "spc700.");
    let expected = [
        (0x1000, "CALL !$1200"),
        (0x1003, "PCALL $C0"),
        (0x1005, "TCALL 0"),
        (0x1006, "TCALL 15"),
        (0x1007, "JMP [!$1200+X]"),
        (0x100a, "BRA $1000"),
    ];
    let expected = expected.map(|(address, text)| (address, text.to_owned()));
    assert_eq!(texts(&mut editor, 6), expected);
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor().get(), 0x200);
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor().get(), 0);
    // The program counter of the last 64 KiB, with the upper page.
    let mut image = vec![0; 0x100];
    image[..3].copy_from_slice(&[0x4f, 0xc0, 0x11]);
    let mut editor = raw(&plugin(W65816), image, 0xff00, "spc700.");
    let rows = editor.code_rows(2).unwrap();
    let branch = rows[0].instruction.direct_branch.unwrap();
    assert_eq!(branch.address.get(), 0xffc0);
    assert_eq!(rows[1].instruction.text, "TCALL 1");
    assert_eq!(
        rows[1].operand,
        Some(AddressOperand::Memory(VirtualAddress::new(0xffdc)))
    );
}

#[test]
fn a_cut_65816_or_spc700_instruction_shows_as_bytes() {
    let plugin = plugin(W65816);
    for (cpu, bytes) in [
        ("m8x8", &[0x22, 0x56, 0x34][..]),
        ("m8x8", &[0x22]),
        ("m8x8", &[0xa9]),
        ("m16x8", &[0xa9, 1]),
        ("m8x16", &[0xa2, 1]),
        ("m8x8", &[0x54, 1]),
        ("m8x8", &[0x00]),
        ("spc700.", &[0x3f, 0]),
        ("spc700.", &[0x13]),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0x8000, cpu);
        let row = editor.code_rows(1).unwrap().remove(0).instruction;
        assert_eq!(row.status, DecodeStatus::Truncated, "{cpu} {bytes:x?}");
        assert_eq!(row.length, bytes.len(), "{cpu} {bytes:x?}");
        assert_eq!(row.display_text(), "#TRUNC");
    }
    // The last instruction of the address space.
    let mut editor = raw(&plugin, vec![0xea, 0x22, 0, 0x80], 0xff_fffc, "m8x8");
    let expected = [(0xff_fffc, "NOP"), (0xff_fffd, "#TRUNC")];
    let expected = expected.map(|(address, text)| (address, text.to_owned()));
    assert_eq!(texts(&mut editor, 9), expected);
}

#[test]
fn a_reference_search_finds_65816_and_spc700_calls_branches_and_data() {
    let hit = |at: u64, kind: &str, length| (at, kind.to_owned(), length);
    let code = vec![
        0x20, 6, 0x80, 0xd0, 1, 0xea, 0x60, 0x22, 6, 0x80, 1, 0xaf, 6, 0x80, 1, 0x82, 0xf4, 0xff,
        // The bank of this one is not known.
        0xad, 6, 0x80,
    ];
    let mut editor = raw(&plugin(W65816), code, 0x01_8000, "m8x8");
    editor.dispatch(Command::Goto(FileOffset::new(6))).unwrap();
    let found = vec![
        hit(0, "Branch", 3),
        hit(3, "Branch", 2),
        hit(7, "Branch", 4),
        hit(11, "Memory", 4),
        hit(15, "Branch", 3),
    ];
    assert_eq!(references(&mut editor, 4096), found);
    let code = vec![0x3f, 6, 2, 0xf0, 1, 0, 0x6f, 0xe5, 6, 2, 0xca, 6, 0xa2];
    let mut editor = raw(&plugin(W65816), code, 0x200, "spc700.");
    editor.dispatch(Command::Goto(FileOffset::new(6))).unwrap();
    let found = vec![
        hit(0, "Branch", 3),
        hit(3, "Branch", 2),
        hit(7, "Memory", 3),
        hit(10, "Memory", 3),
    ];
    assert_eq!(references(&mut editor, 4096), found);
}

#[test]
fn ia64_instructions_have_the_text_of_objdump() {
    let table = include_str!("../../../../tests/fixtures/ia64-decode.tsv");
    assert!(vectors(IA64, table) > 4000);
}

/// The rows of [`images::IA64`].
const IA64_ROWS: [(u64, &str); 24] = [
    (0x00, "M alloc r32=ar.pfs,6,5,0"),
    (0x05, "I mov r33=b0"),
    (0x0a, "I adds r12=-16,r12 ;;"),
    (0x10, "M ld8 r14=[r12],8"),
    (0x15, "X movl r2=0x123456789abcdef0 ;;"),
    (0x20, "M cmp.eq p6,p7=10,r14 ;;"),
    (0x25, "M (p06) st8.rel [r15]=r14,-8"),
    (0x2a, "I (p07) shladd r8=r14,3,r2"),
    (0x30, "M getf.sig r9=f6"),
    (0x35, "F fma.d.s0 f8=f9,f10,f11"),
    (0x3a, "B (p06) br.cond.dptk.few @0"),
    (0x40, "M chk.s.m r14,@50"),
    (0x45, "I extr.u r10=r14,4,8"),
    (0x4a, "B br.call.sptk.many b0=@60 ;;"),
    (0x50, "B (p07) br.cond.spnt.many @0"),
    (0x55, "B nop.b 0x0"),
    (0x5a, "B br.ret.sptk.many b0 ;;"),
    (0x60, "M lfetch.nt1 [r14]"),
    (0x65, "M mov.m r11=ar.itc"),
    (0x6a, "F xma.l f7=f8,f9,f10"),
    (0x70, "M break.m 0x100000"),
    (0x75, "B brp.ret.sptk b0,@50"),
    (0x7a, "B br.few @0 ;;"),
    (0x80, "?"),
];

/// [`rows`] of [`IA64_ROWS`] at `code`, whose stops stay behind the targets.
fn ia64_rows(code: u64) -> Vec<(u64, String)> {
    let listing = IA64_ROWS[..23].iter().map(|&(at, text)| {
        let (text, stop) = match text.strip_suffix(" ;;") {
            Some(text) => (text, " ;;"),
            None => (text, ""),
        };
        let (address, text) = rows(code, &[(at, text)]).remove(0);
        (address, text + stop)
    });
    listing.collect()
}

#[test]
fn an_ia64_header_opens_the_file_in_code() {
    let elf = |wide, big| {
        let header = Header {
            machine: images::EM_IA_64,
            wide,
            big,
            flags: 0x10,
        };
        images::elf(header, &images::IA64)
    };
    let pe = images::pe(images::PE_IA64, true, &images::IA64);
    let te = images::te(images::PE_IA64, &images::IA64);
    for (image, offset, code) in [
        (elf(true, false), ELF_OFFSET, ELF_CODE),
        // Bundles are little-endian also in the files of HP-UX.
        (elf(true, true), ELF_OFFSET, ELF_CODE),
        (elf(false, true), ELF_OFFSET, ELF_CODE),
        (pe, PE_OFFSET, PE_CODE),
        (te, TE_OFFSET, TE_CODE),
    ] {
        let mut editor = open(image.clone(), vec![plugin(IA64)], 0);
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor().get(), offset);
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(profile(&editor), Some("itanium"));
        assert_eq!(texts(&mut editor, 23), ia64_rows(code));
        // Follow the branches, the call and the check, and return.
        for (from, target) in [
            (0x3a, 0),
            (0x40, images::IA64_LAST),
            (0x4a, images::IA64_FUNCTION),
            (0x7a, 0),
        ] {
            let from = offset + from;
            editor
                .dispatch(Command::Goto(FileOffset::new(from)))
                .unwrap();
            let _ = editor.code_rows(1).unwrap();
            editor.dispatch(Command::FollowBranch(1)).unwrap();
            assert_eq!(editor.cursor().get(), offset + target);
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(editor.cursor().get(), from);
        }
        // Without the plugin the file shows its raw bytes.
        let mut plain = open(image, Vec::new(), offset);
        assert_eq!(plain.decode_context().mode, None);
        assert!(plain.code_rows(4).is_err());
    }
}

#[test]
fn the_entry_descriptor_of_an_ia64_image_opens_in_hex() {
    const DATA: [u8; 4] = 0xc000_0040_u32.to_le_bytes();
    let mut pe = images::pe(images::PE_IA64, true, &images::IA64);
    pe[0x58 + 0xf0 + 36..][..4].copy_from_slice(&DATA);
    let mut te = images::te(images::PE_IA64, &images::IA64);
    te[76..80].copy_from_slice(&DATA);
    let mut other = pe.clone();
    other[0x44..0x46].copy_from_slice(&images::PE_EBC.to_le_bytes());
    for (image, offset, mode) in [
        (pe, PE_OFFSET, ViewMode::Hex),
        (te, TE_OFFSET, ViewMode::Hex),
        // Only images for IA-64 have descriptors.
        (other, PE_OFFSET, ViewMode::Code),
    ] {
        let mut editor = open(image, vec![plugin(IA64)], 0);
        assert_eq!(editor.mode(), ViewMode::Code);
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor().get(), offset);
        assert_eq!(editor.mode(), mode);
    }
}

#[test]
fn a_reference_search_finds_ia64_branches_calls_and_checks() {
    let image = images::pe(images::PE_IA64, true, &images::IA64);
    let hit = |at: u64, length| (PE_OFFSET + at, "Branch".to_owned(), length);
    for (target, expected) in [
        (0, vec![hit(0x3a, 6), hit(0x50, 5), hit(0x7a, 6)]),
        (images::IA64_LAST, vec![hit(0x40, 5)]),
        (images::IA64_FUNCTION, vec![hit(0x4a, 6)]),
    ] {
        let mut editor = open(image.clone(), vec![plugin(IA64)], PE_OFFSET + target);
        assert_eq!(references(&mut editor, 4096), expected, "{target:x}");
    }
}

#[test]
fn ia64_code_steps_over_the_slots_of_a_bundle() {
    let plugin = plugin(IA64);
    let mut editor = raw(&plugin, images::IA64.to_vec(), 0, "itanium");
    let places: Vec<u64> = IA64_ROWS.iter().map(|&(at, _)| at).collect();
    for pair in places.windows(2) {
        assert_eq!(editor.cursor().get(), pair[0]);
        editor.dispatch(Command::MoveCode(1)).unwrap();
    }
    for &at in places.iter().rev() {
        assert_eq!(editor.cursor().get(), at);
        editor.dispatch(Command::MoveCode(-1)).unwrap();
    }
}

#[test]
fn an_unknown_or_cut_ia64_bundle_shows_as_bytes() {
    let plugin = plugin(IA64);
    let code = &images::IA64;
    let status = |bytes: &[u8], base: u64, at: u64| {
        let mut editor = raw(&plugin, bytes.to_vec(), base, "itanium");
        editor.dispatch(Command::Goto(FileOffset::new(at))).unwrap();
        let rows = editor.code_rows(1).unwrap();
        (rows[0].instruction.status, rows[0].instruction.length)
    };
    let (ok, unknown, truncated) = (
        DecodeStatus::Decoded,
        DecodeStatus::Unknown,
        DecodeStatus::Truncated,
    );
    for (bytes, base, at, expected) in [
        // A template without slots is one row.
        (&code[0x80..], 0, 0, (DecodeStatus::InvalidEncoding, 16)),
        // The end of the file cuts a slot, a long instruction or a bundle.
        // The last bits of the first slot are in the sixth byte.
        (&code[..5], 0, 0, (truncated, 5)),
        (&code[..6], 0, 0, (ok, 5)),
        (&code[..14], 0, 10, (truncated, 4)),
        (&code[0x10..0x1c], 0, 5, (truncated, 7)),
        (&code[0x80..0x8a], 0, 0, (truncated, 10)),
        // Code between two rows, and the end of a long instruction.
        (code, 0, 2, (unknown, 3)),
        (code, 0, 0x0e, (unknown, 2)),
        (code, 0, 0x1a, (unknown, 6)),
        // The base decides where a bundle starts. In front of the file there
        // is no template.
        (&code[5..], 5, 0, (unknown, 5)),
        (&code[5..], 5, 0x0b, (ok, 5)),
    ] {
        assert_eq!(status(bytes, base, at), expected, "{base:x} {at:x}");
    }
}

/// The bytes of the hexadecimal digits of a vector.
fn unhex(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

#[test]
fn the_packed_avr_module_decodes_and_assembles_the_binutils_vectors() {
    let decoders = PluginDecoders::new([plugin(AVR)], || Duration::ZERO).unwrap();
    let architecture = decoders.architectures()[0].clone();
    assert!(decoders.assembles(&architecture));
    let profile = |name: &str| {
        let found = architecture
            .profiles
            .iter()
            .position(|declared| declared.name.local() == name);
        Some(found.unwrap_or_else(|| panic!("no profile {name}")))
    };
    let number = |digits: &str| VirtualAddress::new(u64::from_str_radix(digits, 16).unwrap());
    let vectors = |table: &'static str| table.lines().filter(|line| !line.starts_with('#'));
    let assemble = |cpu: &str, address: &str, source: &str| {
        let call = |destination| {
            decoders
                .assemble(&AssembleRequest {
                    architecture: &architecture,
                    profile: profile(cpu),
                    address: number(address),
                    endian: Endian::Little,
                    source,
                    destination,
                })
                .unwrap()
        };
        // In a view with addresses a plain number is the address.
        match call(None) {
            AssemblyReply::Number(plain) => call(Some(plain)),
            reply => reply,
        }
    };

    let mut decoded = 0;
    for line in vectors(include_str!("../../../../tests/fixtures/avr-decode.tsv")) {
        let mut fields = line.split('\t');
        let [cpu, address, hex, status, text] =
            std::array::from_fn(|_| fields.next().unwrap_or_default());
        let bytes = unhex(hex);
        let rows = decoders
            .decode(&DecodeRequest {
                architecture: &architecture,
                profile: profile(cpu),
                address: number(address),
                before: &[],
                bytes: &bytes,
                endian: Endian::Little,
                count: 1,
                records: None,
            })
            .unwrap();
        let expected = match status {
            "ok" => ContributedStatus::Decoded,
            "undefined" => ContributedStatus::Undefined,
            "unknown" => ContributedStatus::Unknown,
            "truncated" => ContributedStatus::Truncated,
            other => panic!("{other}: {line}"),
        };
        let row = &rows[0];
        assert_eq!(row.status, expected, "{line}");
        let length = if status == "unknown" { 1 } else { bytes.len() };
        assert_eq!(row.length, length, "{line}");
        assert_eq!(row.text, text, "{line}");
        // The text of a row assembles back to its bytes.
        if status == "ok" {
            let reply = assemble(cpu, address, text);
            assert_eq!(reply, AssemblyReply::Candidates(vec![bytes]), "{line}");
        }
        decoded += 1;
    }
    assert!(decoded > 500, "{decoded}");

    let mut assembled = 0;
    for line in vectors(include_str!("../../../../tests/fixtures/avr-assemble.tsv")) {
        let mut fields = line.split('\t');
        let [cpu, address, source, hex] =
            std::array::from_fn(|_| fields.next().unwrap_or_default());
        let reply = assemble(cpu, address, source);
        assert_eq!(reply, AssemblyReply::Candidates(vec![unhex(hex)]), "{line}");
        assembled += 1;
    }
    assert!(assembled > 200, "{assembled}");
}

/// The bytes of the document.
fn logical(editor: &mut Editor<MemorySource>) -> Vec<u8> {
    let mut bytes = vec![0; editor.document().len() as usize];
    let count = editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    assert_eq!(count, bytes.len());
    bytes
}

/// The reason that the assembler of the plugin gives for `source`.
fn refusal(editor: &mut Editor<MemorySource>, source: &str) -> String {
    match editor.assemble_at_cursor(source) {
        Err(Error::Assembly(AssemblyError::Refused(reason))) => reason,
        other => panic!("{source:?}: {other:?}"),
    }
}

#[test]
fn an_avr_elf_header_selects_the_profile_and_edits_land_in_the_segment() {
    let code = avr_images::ELF_OFFSET;
    for (flags, name) in [(5, "atmega328p"), (6, "full")] {
        let mut image = avr_images::elf();
        // e_flags of the ELF32 header.
        image[36] = flags;
        let mut editor = open(image.clone(), vec![plugin(AVR)], code);
        assert_eq!(profile(&editor), Some(name), "{flags}");
        let rows = texts(&mut editor, 4);
        for (row, text) in rows.iter().zip([
            (0, "rjmp 0x4 ; word 0x2"),
            (2, "nop"),
            (4, "ldi r16,0x2a"),
            (6, "ret"),
        ]) {
            assert_eq!((row.0, row.1.as_str()), text, "{flags}");
        }
        // Only the full profile has this instruction.
        editor.dispatch(Command::BeginEdit).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(code + 4)))
            .unwrap();
        assert_eq!(editor.assemble_at_cursor("elpm").is_ok(), flags == 6);
        let patch = editor
            .preview_assembly_patch(
                "ldi r16,0x2b",
                0,
                AssemblySpan::CurrentInstruction,
                AssemblyPadding::Preserve,
            )
            .unwrap();
        editor.apply_assembly_patch(&patch).unwrap();
        image[code as usize + 4] = 0x0b;
        assert_eq!(logical(&mut editor), image, "{flags}");
    }
    // ELF reads the entry 0 of avr-gcc as no entry, so F5 has nowhere to go
    // and the address 0 is the reset vector.
    let mut editor = open(avr_images::elf(), vec![plugin(AVR)], code + 4);
    assert!(editor.dispatch(Command::GotoEntry).is_err());
    assert_eq!(editor.cursor().get(), code + 4);
    editor.goto_expression(".0").unwrap();
    assert_eq!(editor.cursor().get(), code);
}

#[test]
fn a_refused_avr_instruction_leaves_the_bytes_and_the_history() {
    let original = avr_images::acceptance();
    let avr = plugin(AVR);
    let mut editor = raw(&avr, original.clone(), 0, "atmega328p");
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::Goto(FileOffset::new(4))).unwrap();
    for (source, reason) in [
        ("ldi r15,0x1", "ldi needs a register from r16 to r31"),
        ("ldi r32,0x1", "Unknown register: r32"),
        ("breq 0x100", "Branch target is out of range"),
        ("rjmp 0x2000", "Jump target is out of range"),
    ] {
        assert_eq!(refusal(&mut editor, source), reason);
    }
    // Two bytes cannot take a jump of four.
    let error = editor
        .preview_assembly_patch(
            "jmp 0x0",
            0,
            AssemblySpan::Explicit(2),
            AssemblyPadding::Preserve,
        )
        .unwrap_err();
    assert!(error.to_string().contains("needs 4 bytes"), "{error}");
    assert_eq!(logical(&mut editor), original);
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.document_mut().undo().unwrap());

    // A file that ends inside an instruction has no text to start from.
    let original = avr_images::truncated();
    let mut editor = raw(&avr, original.clone(), 0, "atmega328p");
    let row = editor.code_rows(1).unwrap().remove(0).instruction;
    assert_eq!((row.status.mark(), row.length), (Some("#TRUNC"), 2));
    editor.dispatch(Command::BeginEdit).unwrap();
    let (_, instruction) = editor.assembly_site().unwrap();
    assert_eq!(instruction.status, DecodeStatus::Truncated);
    let error = editor
        .preview_assembly_patch(
            "jmp 0x0",
            0,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        )
        .unwrap_err();
    assert!(
        error.to_string().contains("The file ends after 2"),
        "{error}"
    );
    assert_eq!(logical(&mut editor), original);
    assert_eq!(editor.document().generation(), 0);
}

#[test]
fn pic_instructions_have_the_text_of_the_table() {
    // gpdasm of gputils with the rules of scripts/generate_pic_vectors.py:
    // the corners of the fields of each documented instruction.
    let table = include_str!("../../../../tests/fixtures/pic-decode.tsv");
    assert_eq!(vectors_at(0, PIC, table), 1776);
}

/// A skip looks at the instruction behind it.
#[test]
fn pic_instructions_have_the_targets_of_the_table() {
    let table = include_str!("../../../../tests/fixtures/pic-decode.tsv");
    // The table counts words.
    assert_eq!(targets_at(0, 2, PIC, table), 444);
}

#[test]
fn every_pic_word_decodes_as_the_reference_digests_say() {
    use hiewbie_decoder_guest::{Code, Instruction, Status};

    type Decode = fn(&Code<'_>, &mut Instruction);
    // FNV-1a of the rows of each 256 words, from the same tool and rules.
    let table = include_str!("../../../../tests/fixtures/pic-digests.tsv");
    let mut checked = 0;
    for line in table.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<_> = line.split('\t').collect();
        let [name, block, expected] = fields[..] else {
            panic!("{line}");
        };
        let (decode, profile, address): (Decode, usize, u64) = match name {
            "p16.midrange" => (pic_decode::pic16, 0, 0x1a80),
            "p16.baseline" => (pic_decode::pic16, 1, 0x1a80),
            "p16.enhanced" => (pic_decode::pic16, 2, 0x1a80),
            "p18.standard" => (pic_decode::pic18, 0, 0x12340),
            "p18.extended" => (pic_decode::pic18, 1, 0x12340),
            _ => panic!("{line}"),
        };
        let block = u16::from_str_radix(block, 16).unwrap() << 8;
        let mut rows = String::new();
        for word in block..=block | 0xff {
            let mut bytes = word.to_le_bytes().to_vec();
            // The second word behind every PIC18 word.
            if name.starts_with("p18") {
                bytes.extend(0xf012u16.to_le_bytes());
            }
            let code = Code {
                bytes: &bytes,
                before: &[],
                previous: None,
                address: address * 2,
                profile: Some(profile),
                big_endian: false,
            };
            let mut out = Instruction::new();
            decode(&code, &mut out);
            let row = if out.status() == Status::Ok {
                let targets: Vec<_> = out
                    .targets()
                    .iter()
                    .map(|(kind, byte)| format!("{}:{}", kind.name(), byte / 2))
                    .collect();
                format!("{}|{}|{}", out.length(), out.text(), targets.join(","))
            } else {
                format!("{}|?", out.length())
            };
            rows.push_str(&row);
            rows.push('\n');
        }
        let digest = rows.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |sum, byte| {
            (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
        });
        assert_eq!(format!("{digest:016x}"), expected, "{name} {block:04x}");
        checked += 1;
    }
    assert_eq!(checked, 5 * 256);
}

#[test]
fn a_pointer_in_data_of_a_pic_names_the_word() {
    // GOTO 3, the data words 3 and 6, which is the byte of word 3, and NOP.
    let code: Vec<u8> = [0x2803_u16, 3, 6, 0]
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .collect();
    let mut editor = raw(&plugin(PIC), code, 0, "p16.midrange");
    editor.dispatch(Command::Goto(FileOffset::new(6))).unwrap();
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: Some(true),
        })
        .unwrap();
    while editor.step_reference_list(1024).unwrap() == ReferenceListProgress::Scanning {}
    let list = editor.reference_list().unwrap();
    assert_eq!(list.query().destination_label(), "raw VA 3");
    let hits: Vec<_> = list
        .hits()
        .iter()
        .map(|hit| (hit.source.offset.get(), hit.kind.to_string()))
        .collect();
    assert_eq!(
        hits,
        [
            (0, "Branch".to_owned()),
            (2, "Raw pointer candidate".to_owned())
        ]
    );
}

#[test]
fn m68k_instructions_have_the_text_of_other_disassemblers() {
    let table = include_str!("../../../../tests/fixtures/m68k-decode.tsv");
    assert_eq!(vectors(M68K, table), 17_230);
}

#[test]
fn coldfire_instructions_have_the_text_of_the_table() {
    let table = include_str!("../../../../tests/fixtures/coldfire-decode.tsv");
    assert_eq!(vectors(M68K, table), 9154);
}

/// #1491: the PIC18 reads program memory by byte addresses, although its tools
/// and the rows count words.
#[test]
fn a_pointer_in_data_of_a_pic18_names_the_byte() {
    let mut code = vec![0; 0x70];
    code[0x20..0x24].copy_from_slice(&[1, 0x0e, 0x12, 0]);
    code[0x40] = 0x20;
    code[0x48] = 0x10;
    // CALL 10h, which is the byte at 20h.
    code[0x60..0x64].copy_from_slice(&[0x10, 0xec, 0x00, 0xf0]);
    let mut editor = raw(&plugin(PIC), code, 0, "p18.standard");
    editor
        .dispatch(Command::Goto(FileOffset::new(0x20)))
        .unwrap();
    let references = Command::OpenReferenceList {
        scope: None,
        raw_pointers: Some(true),
    };
    editor.dispatch(references).unwrap();
    while editor.step_reference_list(1024).unwrap() == ReferenceListProgress::Scanning {}
    let list = editor.reference_list().unwrap();
    assert_eq!(list.query().destination_label(), "raw VA 10");
    let hits: Vec<_> = list
        .hits()
        .iter()
        .map(|hit| (hit.source.offset.get(), hit.kind.to_string()))
        .collect();
    assert_eq!(
        hits,
        [
            (0x40, "Raw pointer candidate".to_owned()),
            (0x60, "Branch".to_owned())
        ]
    );
}

/// #1493: a value under the cursor counts as the pointers of the program do.
#[test]
fn the_offset_table_reads_the_pointers_of_a_pic() {
    use hiewbie_core::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};
    use hiewbie_core::{CursorOffsetTarget, IntegerWidth};

    for (cpu, base, value, target) in [
        ("p16.midrange", 0, 5, 0xa),
        ("p16.midrange", 0x800, 0x805, 0xa),
        ("p18.standard", 0, 0xa, 0xa),
    ] {
        let mut code = vec![0; 0x20];
        code[4..6].copy_from_slice(&u16::to_le_bytes(value));
        let mut editor = raw(&plugin(PIC), code, base, cpu);
        editor
            .dispatch(Command::Goto(FileOffset::new(target)))
            .unwrap();
        editor
            .dispatch(Command::SetAnnotationText {
                kind: TextAnnotation::Name,
                domain: AnnotationDomain::File,
                text: AnnotationText::new("Right").unwrap(),
                id: None,
            })
            .unwrap();
        let source = FileOffset::new(4);
        editor.dispatch(Command::Goto(source)).unwrap();
        let names = editor.pointer_names(&[(source, value.into())]);
        let name = names[0].as_ref().map(|name| name.text.as_str());
        assert_eq!(name, Some("Right"), "{cpu}");
        editor
            .dispatch(Command::FollowCursorOffset {
                source,
                target: CursorOffsetTarget::Absolute {
                    width: IntegerWidth::Word,
                    mode: ViewMode::Code,
                },
            })
            .unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(target), "{cpu}");
    }
}

/// The instructions of [`images::M68K`] at 10100h, without the string and the
/// cut call.
const M68K_ROWS: [(u64, &str); 24] = [
    (0x00, "movem.l d0-d2/a0-a1,-(a7)"),
    (0x04, "lea ($10150,pc),a0"),
    (0x08, "lea ($ff0000).l,a1"),
    (0x0e, "moveq #$7,d0"),
    (0x10, "move.b (a0)+,(a1)+"),
    (0x12, "dbf d0,$10110"),
    (0x16, "bsr.w $10128"),
    (0x1a, "jsr ($10140).l"),
    (0x20, "movem.l (a7)+,d0-d2/a0-a1"),
    (0x24, "rts"),
    (0x26, "nop"),
    (0x28, "lea ($10150,pc),a0"),
    (0x2c, "moveq #$0,d1"),
    (0x2e, "moveq #$7,d2"),
    (0x30, "add.b (a0)+,d1"),
    (0x32, "dbf d2,$10130"),
    (0x36, "cmpi.b #$b6,d1"),
    (0x3a, "beq.s $1013e"),
    (0x3c, "neg.b d1"),
    (0x3e, "rts"),
    (0x40, "move.w #$2700,sr"),
    (0x44, "move.w ($10150,pc,d0.w),d3"),
    (0x48, "jsr ($fc0000).l"),
    (0x4e, "jmp (a0)"),
];

/// The names of the `cpu=` lines: the 68000 family and then ColdFire.
const M68K_PROFILES: [&str; 6] = ["68000", "68010", "68020", "68030", "68040", "cpu32"];
const COLDFIRE_PROFILES: [&str; 8] = [
    "isa-a",
    "isa-a-emac",
    "isa-aplus",
    "isa-aplus-emac",
    "isa-b",
    "isa-b-emac",
    "isa-c",
    "isa-c-emac",
];

/// `move.l` with two memory indirect operands of 32-bit displacements, 22
/// bytes.
#[rustfmt::skip]
const M68K_LONG: [u8; 22] = [
    0x23, 0xb0,
    0x09, 0x33, 0x00, 0x01, 0x20, 0x00, 0x00, 0x00, 0x00, 0x40,
    0x19, 0x37, 0x00, 0x02, 0x30, 0x00, 0x00, 0x00, 0x00, 0x80,
];

/// A big-endian ELF file for the 68000 family with [`images::M68K`].
fn m68k_elf(flags: u32) -> Vec<u8> {
    let header = Header {
        machine: images::EM_68K,
        wide: false,
        big: true,
        flags,
    };
    images::elf(header, &images::M68K)
}

/// Follow the target of the instruction at `from` and return. `None` when the
/// instruction has no target in the file.
fn m68k_follow(editor: &mut Editor<MemorySource>, from: u64) -> Option<(u64, ViewMode)> {
    editor
        .dispatch(Command::Goto(FileOffset::new(from)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let _ = editor.code_rows(1).unwrap();
    let followed = editor.dispatch(Command::FollowBranch(1)).is_ok();
    let target = (editor.cursor().get(), editor.mode());
    if followed {
        editor.dispatch(Command::ReturnBranch).unwrap();
    }
    assert_eq!(editor.cursor().get(), from);
    assert_eq!(editor.mode(), ViewMode::Code);
    followed.then_some(target)
}

#[test]
fn the_m68k_decoder_is_offered_only_with_its_plugin() {
    let mut plain = open(m68k_elf(0), Vec::new(), ELF_OFFSET);
    assert!(plain.contributed_architectures().is_empty());
    assert!(plain.machine_decoder().is_none());
    assert_eq!(plain.decode_context().mode, None);
    assert!(plain.code_rows(4).is_err());

    let editor = open(m68k_elf(0), vec![plugin(M68K)], ELF_OFFSET);
    let architectures = editor.contributed_architectures();
    let offered: Vec<_> = architectures
        .iter()
        .map(|architecture| {
            let profiles: Vec<_> = architecture
                .profiles
                .iter()
                .map(|profile| profile.name.local())
                .collect();
            (architecture.name.as_str(), architecture.longest, profiles)
        })
        .collect();
    let profiles = [&M68K_PROFILES[..], &COLDFIRE_PROFILES].concat();
    assert_eq!(offered, [("m68k.m68k", 22, profiles)]);
}

#[test]
fn a_m68k_header_selects_the_processor() {
    // The row at 10154h is `chk.l`, which the 68000 lacks.
    let rows = |cpu| {
        let mut rows: Vec<(u64, String)> = M68K_ROWS
            .map(|(at, text)| (ELF_CODE + at, text.to_owned()))
            .into();
        let chk = if cpu == "68000" {
            "#UNK"
        } else {
            "chk.l -(a1),d7"
        };
        for (at, text) in [
            (0x50, "swap d5"),
            (0x52, "#UD"),
            (0x54, chk),
            (0x56, "move.l d0,-(a0)"),
            (images::M68K_CUT, "#TRUNC"),
        ] {
            rows.push((ELF_CODE + at, text.to_owned()));
        }
        rows
    };
    for (flags, cpu) in [
        // Flags that say nothing, as of the GNU tools for Linux.
        (0, "68040"),
        (images::EF_M68K_M68000, "68000"),
        (images::EF_M68K_CPU32, "cpu32"),
        (images::EF_M68K_FIDO, "cpu32"),
    ] {
        let mut editor = open(m68k_elf(flags), vec![plugin(M68K)], ELF_OFFSET);
        assert_eq!(decoder(&editor), "m68k", "{flags:x}");
        assert_eq!(profile(&editor), Some(cpu), "{flags:x}");
        assert_eq!(texts(&mut editor, 29), rows(cpu), "{flags:x}");
        // The entry point is the first instruction.
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor().get(), ELF_OFFSET);
    }
    // The flags of ColdFire: the instruction set, the MAC, the FPU and V4e.
    for (flags, cpu) in [
        (0x01, "isa-a"),
        (0x02, "isa-a"),
        (0x12, "isa-a"),
        (0x22, "isa-a-emac"),
        (0x03, "isa-aplus"),
        (0x23, "isa-aplus-emac"),
        (0x04, "isa-b"),
        (images::EF_M68K_CF_ISA_B, "isa-b"),
        (0x15, "isa-b"),
        (0x25, "isa-b-emac"),
        (0x45, "isa-b-emac"),
        (0x8000, "isa-b-emac"),
        (0x8065, "isa-b-emac"),
        (0x06, "isa-c"),
        (0x07, "isa-c"),
        (0x36, "isa-c-emac"),
    ] {
        let mut editor = open(m68k_elf(flags), vec![plugin(M68K)], ELF_OFFSET);
        assert_eq!(decoder(&editor), "m68k", "{flags:x}");
        assert_eq!(profile(&editor), Some(cpu), "{flags:x}");
        // `movem.l` with a predecrement, which ColdFire lacks.
        assert_eq!(
            texts(&mut editor, 1),
            [(ELF_CODE, "#UD".to_owned())],
            "{flags:x}"
        );
    }
    // An instruction set without a number yet.
    for flags in [0x08, 0x0f] {
        let mut editor = open(m68k_elf(flags), vec![plugin(M68K)], ELF_OFFSET);
        assert!(editor.machine_decoder().is_none(), "{flags:x}");
        assert_eq!(editor.decode_context().mode, None, "{flags:x}");
        assert!(editor.code_rows(4).is_err(), "{flags:x}");
    }
    // Mach-O has a subtype for code of the 68030 alone.
    for (subtype, cpu) in [(1u32, "68040"), (2, "68040"), (3, "68030")] {
        let mut image = macho::object(images::CPU_TYPE_MC680X0, true, &[]);
        image[8..12].copy_from_slice(&subtype.to_be_bytes());
        image[macho::CONTENT..][..images::M68K.len()].copy_from_slice(&images::M68K);
        let mut plain = open(image.clone(), Vec::new(), macho::CONTENT as u64);
        assert!(plain.code_rows(4).is_err(), "{subtype}");
        let mut editor = open(image, vec![plugin(M68K)], macho::CONTENT as u64);
        assert_eq!(decoder(&editor), "m68k", "{subtype}");
        assert_eq!(profile(&editor), Some(cpu), "{subtype}");
        let shown = texts(&mut editor, 7);
        let expected = [
            (0x1000, "movem.l d0-d2/a0-a1,-(a7)"),
            (0x1004, "lea ($1050,pc),a0"),
            (0x1008, "lea ($ff0000).l,a1"),
            (0x100e, "moveq #$7,d0"),
            (0x1010, "move.b (a0)+,(a1)+"),
            (0x1012, "dbf d0,$1010"),
            (0x1016, "bsr.w $1028"),
        ];
        assert_eq!(
            shown,
            expected.map(|(address, text)| (address, text.to_owned()))
        );
    }
}

#[test]
fn a_chosen_decoder_or_processor_replaces_the_one_of_a_m68k_header() {
    let mut editor = open(m68k_elf(0), vec![plugin(M68K)], ELF_OFFSET + 0x54);
    let text = |editor: &mut Editor<MemorySource>| texts(editor, 1)[0].1.clone();
    assert_eq!(text(&mut editor), "chk.l -(a1),d7");
    let architecture = editor.contributed_architectures()[0].clone();
    let m68000 = CpuProfile::Contributed(architecture.profiles[0].name);
    editor
        .dispatch(Command::SetCpuProfile(Some(m68000)))
        .unwrap();
    assert_eq!(text(&mut editor), "#UNK");
    editor.dispatch(Command::SetCpuProfile(None)).unwrap();
    assert_eq!(text(&mut editor), "chk.l -(a1),d7");

    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
        .unwrap();
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_32));
    assert_ne!(text(&mut editor), "chk.l -(a1),d7");
    // Auto returns to the decoder of the header.
    editor.dispatch(Command::SetDecodeMode(None)).unwrap();
    assert_eq!(
        editor.decode_context().mode,
        Some(DecodeMode::Contributed(architecture.name))
    );
    assert_eq!(text(&mut editor), "chk.l -(a1),d7");
}

#[test]
fn m68k_rts_jsr_and_bsr_have_their_text_and_targets() {
    // At 10000h: a return, a call of 10000h and a relative call whose
    // displacement of 10h counts from the word behind the opcode, to 1001Ah.
    let mut code = vec![0x4e, 0x75, 0x4e, 0xb9, 0, 1, 0, 0, 0x61, 0, 0, 0x10];
    code.extend([0x4e, 0x71].repeat(7));
    code.extend([0x4e, 0x75]);
    let plugin = plugin(M68K);
    let expected = [
        (0x1_0000, "rts"),
        (0x1_0002, "jsr ($10000).l"),
        (0x1_0008, "bsr.w $1001a"),
        (0x1_000c, "nop"),
    ];
    let expected = expected.map(|(address, text)| (address, text.to_owned()));
    for cpu in M68K_PROFILES.into_iter().chain(COLDFIRE_PROFILES) {
        let mut editor = raw(&plugin, code.clone(), 0x1_0000, cpu);
        assert_eq!(texts(&mut editor, 4), expected, "{cpu}");
    }
    let mut editor = raw(&plugin, code.clone(), 0x1_0000, "68000");
    let code_at = |at| Some((at, ViewMode::Code));
    assert_eq!(m68k_follow(&mut editor, 0), None);
    assert_eq!(m68k_follow(&mut editor, 2), code_at(0));
    assert_eq!(m68k_follow(&mut editor, 8), code_at(0x1a));
    // At the base 0 the file has no byte at 10000h, and the relative call
    // keeps its target.
    let mut editor = raw(&plugin, code, 0, "68000");
    assert_eq!(m68k_follow(&mut editor, 2), None);
    assert_eq!(m68k_follow(&mut editor, 8), code_at(0x1a));
}

#[test]
fn a_raw_m68k_image_has_the_addresses_of_its_base() {
    let plugin = plugin(M68K);
    let code = |at| Some((at, ViewMode::Code));
    let string = Some((images::M68K_STRING, ViewMode::Hex));
    for (base, call) in [(ELF_CODE, code(images::M68K_SETUP)), (0, None)] {
        let mut editor = raw(&plugin, images::M68K.to_vec(), base, "68000");
        for (from, target) in [
            (0x04, string),
            // Work memory and a ROM outside the file.
            (0x08, None),
            (0x48, None),
            (0x12, code(0x10)),
            (0x16, code(images::M68K_SUM)),
            // An absolute address needs the base.
            (0x1a, call),
            (0x3a, code(0x3e)),
            (0x44, string),
            // A jump through a register has no target.
            (0x4e, None),
        ] {
            assert_eq!(m68k_follow(&mut editor, from), target, "{base:x} {from:x}");
        }
    }
    let mut editor = raw(&plugin, images::M68K.to_vec(), 0, "68000");
    let shown = texts(&mut editor, 8);
    assert_eq!(shown[1], (4, "lea ($50,pc),a0".to_owned()));
    assert_eq!(shown[7], (0x1a, "jsr ($10140).l".to_owned()));
}

#[test]
fn a_68020_addressing_mode_is_unknown_to_the_68000() {
    let plugin = plugin(M68K);
    for (bytes, text, on_cpu32) in [
        // A scaled index, a full extension word and memory indirection.
        (
            &[0x22, 0x30, 0x04, 0x00][..],
            "move.l ($0,a0,d0.w*4),d1",
            true,
        ),
        (
            &[0x22, 0x30, 0x01, 0x30, 0, 1, 0x20, 0],
            "move.l ($12000,a0,d0.w),d1",
            true,
        ),
        (
            &[0x22, 0x30, 0x01, 0x16, 0, 4],
            "move.l ([a0],d0.w,$4),d1",
            false,
        ),
    ] {
        for cpu in M68K_PROFILES {
            let known = match cpu {
                "68000" | "68010" => false,
                "cpu32" => on_cpu32,
                _ => true,
            };
            let mut editor = raw(&plugin, bytes.to_vec(), 0, cpu);
            let row = editor.code_rows(1).unwrap().remove(0).instruction;
            let expected = if known {
                (text, bytes.len())
            } else {
                (UNKNOWN, 2)
            };
            assert_eq!((row.text.as_str(), row.length), expected, "{cpu} {text}");
        }
    }
}

#[test]
fn a_m68k_instruction_of_22_bytes_steps_as_one() {
    let plugin = plugin(M68K);
    let code = [&[0x4e, 0x71][..], &M68K_LONG, &[0x4e, 0x75]].concat();
    for cpu in ["68020", "68030", "68040"] {
        let mut editor = raw(&plugin, code.clone(), 0, cpu);
        let rows = editor.code_rows(3).unwrap();
        let shown: Vec<_> = rows
            .iter()
            .map(|row| {
                (
                    row.instruction.text.as_str(),
                    row.instruction.length,
                    row.instruction.status,
                )
            })
            .collect();
        let decoded = DecodeStatus::Decoded;
        assert_eq!(
            shown,
            [
                ("nop", 2, decoded),
                (
                    "move.l ([$12000,a0,d0.l],$40),([$23000,a1],d1.l,$80)",
                    22,
                    decoded
                ),
                ("rts", 2, decoded),
            ],
            "{cpu}"
        );
        for (step, at) in [(1, 2), (1, 24), (-1, 2), (-1, 0)] {
            editor.dispatch(Command::MoveCode(step)).unwrap();
            assert_eq!(editor.cursor().get(), at, "{cpu} {step}");
        }
    }
    // CPU32 has no memory indirection.
    for cpu in ["68000", "cpu32"] {
        let mut editor = raw(&plugin, code.clone(), 0, cpu);
        editor.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
        let row = editor.code_rows(1).unwrap().remove(0).instruction;
        assert_eq!((row.text.as_str(), row.length), (UNKNOWN, 2), "{cpu}");
    }
}

#[test]
fn a_cut_m68k_instruction_shows_as_bytes() {
    let plugin = plugin(M68K);
    for (cpu, bytes) in [
        ("68000", &[0x4e][..]),
        ("68000", &[0x4e, 0xb9, 0x00, 0x01, 0x00]),
        ("68000", &[0x61, 0x00, 0x00]),
        ("68000", &[0x30, 0x3c, 0x00]),
        ("68020", &M68K_LONG[..21]),
        ("68020", &M68K_LONG[..12]),
        ("68040", &[0xf2, 0x00]),
    ] {
        let mut editor = raw(&plugin, bytes.to_vec(), 0, cpu);
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows.len(), 1, "{cpu} {bytes:x?}");
        let row = &rows[0].instruction;
        assert_eq!(row.status, DecodeStatus::Truncated, "{cpu} {bytes:x?}");
        assert_eq!(row.length, bytes.len(), "{cpu} {bytes:x?}");
        assert_eq!(row.text, "#TRUNC", "{cpu} {bytes:x?}");
    }
}

#[test]
fn m68k_jumps_branches_and_data_operands_have_their_targets() {
    let code = Some((images::M68K_TARGET, ViewMode::Code));
    let hex = Some((images::M68K_TARGET, ViewMode::Hex));
    let targets = images::M68K_TARGETS.to_vec();
    let mut editor = raw(&plugin(M68K), targets, 0x1000, "68020");
    for (from, target) in [
        // `bra` and `jmp` to an absolute and to a PC relative address.
        (0x00, code),
        (0x04, code),
        (0x0a, code),
        // Where a jump through a table goes is not known.
        (0x0e, None),
        // A written operand, the address that `lea` takes and the pointer of
        // a jump.
        (0x12, hex),
        (0x1c, hex),
        (0x22, hex),
        // A branch of the FPU and one of the PMMU.
        (0x2a, code),
        (0x2e, code),
        // The pointer of a call.
        (0x32, hex),
    ] {
        assert_eq!(m68k_follow(&mut editor, from), target, "{from:x}");
    }
}

#[test]
fn m68k_encodings_that_no_processor_has_are_undefined_on_every_processor() {
    let plugin = plugin(M68K);
    let row = |cpu: &str, bytes: &[u8]| {
        let mut editor = raw(&plugin, bytes.to_vec(), 0, cpu);
        let row = editor.code_rows(1).unwrap().remove(0).instruction;
        (row.display_text().into_owned(), row.length)
    };
    let line = |line: &str| format!("#UD ; line {line}");
    for (bytes, text) in [
        (&[0xa0, 0x00][..], line("A")),
        (&[0xfe, 0x00], line("F")),
        // A predicate of FScc, FTRAPcc and PScc that no unit has.
        (&[0xf2, 0x40, 0x00, 0x20], line("F")),
        (&[0xf2, 0x7c, 0x00, 0x20], line("F")),
        (&[0xf0, 0x40, 0x00, 0x10], line("F")),
        // An opmode that no FPU has, and `fsmove.x` from a data register.
        (&[0xf2, 0x00, 0x00, 0x05], line("F")),
        (&[0xf2, 0x00, 0x48, 0x40], line("F")),
        // `tblu.b` through a memory indirect: CPU32 has the instruction and
        // not the mode, and the 68020 the mode and not the instruction.
        (&[0xf8, 0x30, 0x01, 0x00, 0x01, 0x11], line("F")),
        // A reserved bit behind `mulu.l` and `cmp2.b`, and a control register
        // that no processor has.
        (&[0x4c, 0x00, 0x80, 0x00], "#UD".to_owned()),
        (&[0x00, 0xd0, 0x00, 0x01], "#UD".to_owned()),
        (&[0x4e, 0x7a, 0x02, 0x00], "#UD".to_owned()),
    ] {
        for cpu in M68K_PROFILES {
            assert_eq!(row(cpu, bytes), (text.clone(), 2), "{cpu} {bytes:x?}");
        }
    }
    // ColdFire is a family of its own: `mvs.b` is undefined on the 68000 and
    // `dbf` on ColdFire, and `mvs.b` is unknown to a processor that lacks it.
    for (cpu, bytes, text) in [
        ("68000", &[0x71, 0x01][..], "#UD"),
        ("isa-b", &[0x71, 0x01], "mvs.b d1,d0"),
        ("isa-a", &[0x71, 0x01], "#UNK"),
        ("isa-c", &[0x51, 0xc8, 0xff, 0xfe], "#UD"),
        ("isa-a", &[0xf2, 0x00], "#UNK"),
        // The interface of a coprocessor, which the manual does not describe.
        ("isa-aplus-emac", &[0xfc, 0x80, 0x00, 0x01], "#UNK"),
        ("isa-c", &[0xa0, 0x00, 0x04, 0x00], "#UD ; line A"),
        ("isa-c", &[0xf0, 0x00], "#UD ; line F"),
    ] {
        assert_eq!(row(cpu, bytes).0, text, "{cpu} {bytes:x?}");
    }
    // A processor that lacks the unit knows that from the first word, also
    // when the file cuts the rest. `callm` is of the 68020 alone.
    for (cpu, bytes, text, length) in [
        ("68000", &[0xf2, 0x00][..], "#UNK", 2),
        ("68020", &[0xf2, 0x00], "#TRUNC", 2),
        ("68040", &[0x06, 0xd0, 0x00], "#UNK", 2),
    ] {
        assert_eq!(row(cpu, bytes), (text.to_owned(), length), "{cpu}");
    }
}

#[test]
fn a_reference_search_finds_m68k_calls_branches_and_data() {
    let hit = |at: u64, kind: &str, length| (ELF_OFFSET + at, kind.to_owned(), length);
    for (target, expected) in [
        (0x10, vec![hit(0x12, "Branch", 4)]),
        (images::M68K_SUM, vec![hit(0x16, "Branch", 4)]),
        (images::M68K_SETUP, vec![hit(0x1a, "Branch", 6)]),
        (
            images::M68K_STRING,
            vec![
                hit(0x04, "Memory", 4),
                hit(0x28, "Memory", 4),
                hit(0x44, "Memory", 4),
            ],
        ),
    ] {
        let mut editor = open(m68k_elf(0), vec![plugin(M68K)], ELF_OFFSET + target);
        assert_eq!(references(&mut editor, 4096), expected, "{target:x}");
    }
}

/// objdump of Espressif's toolchain with the rules of
/// scripts/generate_xtensa_vectors.py: the ends of the operands of each instruction
/// that a chip has, and words that the chip lacks.
const XTENSA_TABLE: &str = include_str!("../../../../tests/fixtures/xtensa-decode.tsv");

#[test]
fn xtensa_instructions_have_the_text_of_objdump() {
    assert_eq!(vectors_at(0x400d_0000, XTENSA, XTENSA_TABLE), 10_802);
}

/// The length by the first four bits of an instruction.
fn xtensa_length(first: u8, chip: &str) -> usize {
    match first & 15 {
        0..8 => 3,
        8..14 => 2,
        _ if chip == "esp32s3" => 4,
        _ => 3,
    }
}

/// FNV-1a of the rows of `codes`. The code number n is at 16 * n.
fn xtensa_digest(chip: &str, first: usize, codes: &[Vec<u8>]) -> String {
    use hiewbie_decoder_guest::{Code, Instruction, Status};

    const CHIPS: [&str; 4] = ["esp8266", "esp32", "esp32s2", "esp32s3"];
    let mut digest = 0xcbf2_9ce4_8422_2325_u64;
    for (index, bytes) in codes.iter().enumerate() {
        let code = Code {
            bytes,
            before: &[],
            previous: None,
            address: 0x400d_0000 + 16 * (first + index) as u64,
            profile: CHIPS.iter().position(|name| *name == chip),
            big_endian: false,
        };
        let mut out = Instruction::new();
        xtensa_decode::decode(&code, &mut out);
        let text = match out.status() {
            Status::Ok => out.text(),
            Status::Unknown => "?",
            status => panic!("{chip} {bytes:02x?}: {status:?}"),
        };
        for byte in format!("{}|{text}\n", out.length()).bytes() {
            digest = (digest ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }
    }
    format!("{digest:016x}")
}

#[test]
fn xtensa_words_of_every_form_decode_as_the_reference_digests_say() {
    // The same tool and rules as the table.
    let digests = include_str!("../../../../tests/fixtures/xtensa-digests.tsv");
    let expected = |chip: &str, kind: &str| -> Vec<&str> {
        let prefix = format!("{chip}\t{kind}\t");
        let rows = digests
            .lines()
            .filter_map(|line| line.strip_prefix(&prefix));
        rows.map(|row| row.split_once('\t').unwrap().1).collect()
    };
    let mut checked = 0;
    for chip in ["esp8266", "esp32", "esp32s2", "esp32s3"] {
        // 2,048 words in each block, spread over all encodings.
        let codes: Vec<Vec<u8>> = (0..32 * 2048_u32)
            .map(|index| {
                let word = index.wrapping_mul(0x9e37_79b1).wrapping_add(0x0123_4567);
                let bytes = word.to_le_bytes();
                bytes[..xtensa_length(bytes[0], chip)].to_vec()
            })
            .collect();
        let found: Vec<String> = codes
            .chunks(2048)
            .enumerate()
            .map(|(block, codes)| xtensa_digest(chip, 2048 * block, codes))
            .collect();
        assert_eq!(found, expected(chip, "words"), "{chip}");
        checked += found.len();

        // 100 instructions of the table in each block, with each of their bits
        // changed. The first four bits decide the length and stay.
        let rows: Vec<Vec<u8>> = XTENSA_TABLE
            .lines()
            .filter_map(|line| line.strip_prefix(chip)?.strip_prefix('\t'))
            .filter(|row| !row.ends_with('?'))
            .map(|row| {
                let hex = row.split_once('\t').unwrap().0;
                let byte = |at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap();
                (0..hex.len()).step_by(2).map(byte).collect()
            })
            .collect();
        let mut first = 0;
        let mut found = Vec::new();
        for rows in rows.chunks(100) {
            let mut codes = Vec::new();
            for bytes in rows {
                for bit in 4..8 * bytes.len() {
                    let mut changed = bytes.clone();
                    changed[bit / 8] ^= 1 << (bit % 8);
                    codes.push(changed);
                }
            }
            found.push(xtensa_digest(chip, first, &codes));
            first += codes.len();
        }
        assert_eq!(found, expected(chip, "bits"), "{chip}");
        checked += found.len();
    }
    assert_eq!(
        checked,
        digests
            .lines()
            .filter(|line| !line.starts_with('#'))
            .count()
    );
}

/// The program of the ESP32 image in `tests/fixtures/esp_images.rs`: two
/// literals, code with a function of its own and calls out of it.
const XTENSA_CODE: [u8; 54] = [
    0x00, 0x00, 0xfb, 0x3f, 0x20, 0x00, 0x0d, 0x40, 0x36, 0x41, 0x00, 0x21, 0xfd, 0xff, 0x38, 0x02,
    0xa5, 0x01, 0x00, 0x81, 0xfc, 0xff, 0xe0, 0x08, 0x00, 0xa5, 0x51, 0x88, 0x8c, 0x3a, 0x76, 0x83,
    0x01, 0x4b, 0x22, 0x30, 0x12, 0x2a, 0x25, 0x00, 0x50, 0x06, 0xff, 0xff, 0x36, 0x41, 0x00, 0x56,
    0x62, 0xff, 0x0c, 0x12, 0x1d, 0xf0,
];
/// Its rows from the first instruction, with the offset of each, its text at
/// 40080000h and the offset of a target inside it.
const XTENSA_ROWS: [(u64, &str, Option<u64>); 17] = [
    (0x08, "entry a1,32", None),
    (0x0b, "l32r a2,0x40080000", Some(0)),
    (0x0e, "l32i.n a3,a2,0", None),
    (0x10, "call8 0x4008002c", Some(0x2c)),
    (0x13, "l32r a8,0x40080004", Some(4)),
    (0x16, "callx8 a8", None),
    // A function in the ROM of the chip.
    (0x19, "call8 0x40008534", None),
    (0x1c, "beqz.n a10,0x40080023", Some(0x23)),
    (0x1e, "loop a3,0x40080023", Some(0x23)),
    (0x21, "addi.n a2,a2,4", None),
    (0x23, "mul.s f1,f2,f3", None),
    (0x26, "call8 0x400d0028", None),
    (0x29, "j 0x40080029", Some(0x29)),
    (0x2c, "entry a1,32", None),
    (0x2f, "bnez a2,0x40080029", Some(0x29)),
    (0x32, "movi.n a2,1", None),
    (0x34, "retw.n", None),
];

#[test]
fn a_raw_xtensa_image_has_the_addresses_of_its_base() {
    let base = 0x4008_0000;
    let mut editor = raw(&plugin(XTENSA), XTENSA_CODE.to_vec(), base, "esp32");
    editor.dispatch(Command::Goto(FileOffset::new(8))).unwrap();
    let expected = XTENSA_ROWS.map(|(at, text, _)| (base + at, text));
    assert_eq!(texts(&mut editor, 17), listing(&expected));
    // A target outside the file has no key, and the same target the same key.
    let mut keys = [None; 17];
    for (row, key) in [(1, 1), (3, 2), (4, 3), (7, 4), (8, 4), (12, 5), (14, 5)] {
        keys[row] = Some(key);
    }
    let rows = editor.code_rows(17).unwrap();
    let found: Vec<Option<usize>> = rows.iter().map(|row| row.branch_number).collect();
    assert_eq!(found, keys);
    for (from, text, target) in XTENSA_ROWS {
        assert_eq!(followed(&mut editor, from), target, "{text}");
    }
}

#[test]
fn an_xtensa_instruction_of_a_missing_option_is_unknown() {
    let plugin = plugin(XTENSA);
    // `CALL8`, a loop, `MUL.S`, `SALT` and a vector instruction of 4 bytes.
    let code = vec![
        0xa5, 0x01, 0x00, 0x76, 0x83, 0x01, 0x30, 0x12, 0x2a, 0x30, 0x22, 0x72, 0x2e, 0x08, 0xcd,
        0xe1,
    ];
    let call = "call8 0x4008001c";
    let (windowed, loops) = ("#UNK ; Windowed Register Option", "loop a3,0x40080008");
    let (no_loop, float) = ("#UNK ; Loop Option", "mul.s f1,f2,f3");
    let no_float = "#UNK ; Floating-Point Coprocessor Option";
    let (salt, no_salt) = ("salt a2,a2,a3", "#UNK ; LX7");
    let vector = "ee.vmulas.s16.qacc.ldbc.incp.qup q3,a2,q0,q1,q4,q5";
    for (cpu, expected, last) in [
        ("esp8266", [windowed, no_loop, no_float, no_salt], "#UNK"),
        ("esp32", [call, loops, float, no_salt], "#UNK"),
        ("esp32s2", [call, no_loop, no_float, salt], "#UNK"),
        ("esp32s3", [call, loops, float, salt], vector),
    ] {
        let mut editor = raw(&plugin, code.clone(), 0x4008_0000, cpu);
        let rows = texts(&mut editor, 5);
        let found: Vec<&str> = rows.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(found[..4], expected, "{cpu}");
        assert_eq!(found[4], last, "{cpu}");
        // Without a chip the decoder knows the instructions of all of them.
        editor.dispatch(Command::SetCpuProfile(None)).unwrap();
        let rows = texts(&mut editor, 5);
        let found: Vec<&str> = rows.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(found, [call, loops, float, salt, vector], "{cpu}");
    }
}

#[test]
fn an_xtensa_header_opens_the_file_in_code() {
    const EM_XTENSA: u16 = 94;
    let header = Header {
        machine: EM_XTENSA,
        wide: false,
        big: false,
        flags: 0x300,
    };
    // The code without its literals, which starts at the entry point.
    let image = images::elf(header, &XTENSA_CODE[8..]);
    let mut editor = open(image.clone(), vec![plugin(XTENSA)], 0);
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.cursor().get(), ELF_OFFSET);
    assert_eq!(editor.mode(), ViewMode::Code);
    assert_eq!(decoder(&editor), "xtensa");
    // The header does not name the chip.
    assert_eq!(profile(&editor), None);
    let expected = [
        (0x1_0100, "entry a1,32"),
        (0x1_0103, "l32r a2,0x100f8"),
        (0x1_0106, "l32i.n a3,a2,0"),
        (0x1_0108, "call8 0x10124"),
    ];
    assert_eq!(texts(&mut editor, 4), listing(&expected));
    assert_eq!(
        followed(&mut editor, ELF_OFFSET + 8),
        Some(ELF_OFFSET + 0x24)
    );
    // Without the plugin the file shows its raw bytes. So does a big-endian one, whose
    // encodings no chip has.
    let big = images::elf(
        Header {
            big: true,
            ..header
        },
        &XTENSA_CODE[8..],
    );
    for (image, plugins) in [(image, Vec::new()), (big, vec![plugin(XTENSA)])] {
        let mut plain = open(image, plugins, ELF_OFFSET);
        assert_eq!(plain.decode_context().mode, None);
        assert!(plain.code_rows(4).is_err());
    }
}

#[test]
fn a_cut_xtensa_instruction_shows_as_bytes() {
    let plugin = plugin(XTENSA);
    for (bytes, cpu) in [
        (&[0x1d, 0xf0][..], "esp32"),
        (&[0xa5, 0x01, 0x00], "esp32"),
        (&[0x21, 0xfd, 0xff], "esp8266"),
        (&[0x2e, 0x08, 0xcd, 0xe1], "esp32s3"),
    ] {
        for length in 1..bytes.len() {
            // A complete `ret.n` in front of the cut instruction.
            let file = [&[0x0d, 0xf0][..], &bytes[..length]].concat();
            let mut editor = raw(&plugin, file, 0x4010_0000, cpu);
            let rows = editor.code_rows(3).unwrap();
            let place = format!("{cpu} {:x?}", &bytes[..length]);
            assert_eq!(rows.len(), 2, "{place}");
            assert_eq!(rows[0].instruction.text, "ret.n", "{place}");
            let cut = &rows[1].instruction;
            assert_eq!(cut.status, DecodeStatus::Truncated, "{place}");
            assert_eq!(cut.length, length, "{place}");
            assert_eq!(cut.display_text(), "#TRUNC", "{place}");
        }
    }
    // The last bytes of the address space.
    let mut editor = raw(&plugin, vec![0x0d, 0xf0, 0xa5, 0x01], 0xffff_fffc, "esp32");
    let expected = [(0xffff_fffc, "ret.n"), (0xffff_fffe, "#TRUNC")];
    assert_eq!(texts(&mut editor, 9), listing(&expected));
}

#[test]
fn a_reference_search_finds_xtensa_calls_branches_and_literals() {
    let hit = |at: u64, kind: &str, length| (at, kind.to_owned(), length);
    for (target, expected) in [
        (0x00, vec![hit(0x0b, "Memory", 3)]),
        (0x04, vec![hit(0x13, "Memory", 3)]),
        (0x2c, vec![hit(0x10, "Branch", 3)]),
        (0x23, vec![hit(0x1c, "Branch", 2), hit(0x1e, "Branch", 3)]),
        (0x29, vec![hit(0x29, "Branch", 3), hit(0x2f, "Branch", 3)]),
    ] {
        let code = XTENSA_CODE.to_vec();
        let mut editor = raw(&plugin(XTENSA), code, 0x4008_0000, "esp32");
        editor
            .dispatch(Command::Goto(FileOffset::new(target)))
            .unwrap();
        assert_eq!(references(&mut editor, 4096), expected, "{target:x}");
    }
}

#[test]
fn without_its_plugin_xtensa_is_not_an_architecture() {
    let name = ContributedName::parse_architecture("xtensa.xtensa").unwrap();
    let mode = Some(DecodeMode::Contributed(name));
    let mut editor = Editor::new(
        Document::new(MemorySource::new(XTENSA_CODE[8..].to_vec())),
        false,
    );
    assert!(editor.contributed_architectures().is_empty());
    assert!(editor.dispatch(Command::SetDecodeMode(mode)).is_err());
    assert_eq!(editor.decode_mode_override(), None);
    // The package offers it, with its four chips.
    load(&mut editor, vec![plugin(XTENSA)]);
    let architectures = editor.contributed_architectures();
    assert_eq!(architectures.len(), 1);
    assert_eq!(architectures[0].name, name);
    let chips: Vec<_> = architectures[0]
        .profiles
        .iter()
        .map(|cpu| cpu.name.local())
        .collect();
    assert_eq!(chips, ["esp8266", "esp32", "esp32s2", "esp32s3"]);
    editor.dispatch(Command::SetDecodeMode(mode)).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    assert_eq!(texts(&mut editor, 1), [(0, "entry a1,32".to_owned())]);
}

#[test]
fn chip8_and_1802_instructions_have_the_text_of_the_tables() {
    let table = include_str!("../../../../tests/fixtures/chip8-decode.tsv");
    assert_eq!(vectors_at(0x200, CHIP8, table), 1026);
    assert_eq!(targets_at(0x200, 1, CHIP8, table), 93);
    let table = include_str!("../../../../tests/fixtures/cosmac-decode.tsv");
    assert_eq!(vectors_at(0x1000, COSMAC, table), 1534);
    assert_eq!(targets_at(0x1000, 1, COSMAC, table), 192);
}

#[test]
fn tms9900_and_6809_instructions_have_the_text_of_the_tables() {
    let table = include_str!("../../../../tests/fixtures/tms9900-decode.tsv");
    assert_eq!(vectors_at(0x1000, TMS9900, table), 2698);
    assert_eq!(targets_at(0x1000, 1, TMS9900, table), 780);
    let table = include_str!("../../../../tests/fixtures/m6809-decode.tsv");
    assert_eq!(vectors_at(0x1000, M6809, table), 8232);
    assert_eq!(targets_at(0x1000, 1, M6809, table), 1922);
}

/// #987 and #980: the examples of the issues, what only the newer processor has,
/// and the ends of the file and of the address space.
#[test]
fn tms9900_and_6809_rows_have_their_length_and_mark() {
    let row = |module: &[u8], cpu: &str, base: u64, bytes: &[u8]| {
        let mut editor = raw(&plugin(module), bytes.to_vec(), base, cpu);
        let row = editor.code_rows(1).unwrap().remove(0).instruction;
        (row.display_text().into_owned(), row.length)
    };
    for (cpu, base, bytes, text, length) in [
        ("9900", 0x6000, &[0x04, 0x5b][..], "RT", 2),
        ("9900", 0x6000, &[0x06, 0xa0, 0x12, 0x34], "BL @>1234", 4),
        ("9900", 0x6000, &[0x10, 0xff], "JMP >6000", 2),
        ("9900", 0x6000, &[0x10, 0x00], "NOP", 2),
        ("9900", 0, &[0x10, 0x80], "JMP >FF02", 2),
        (
            "9900",
            0,
            &[0xc8, 0x21, 0x12, 0x34, 0x83, 0x00],
            "MOV @>1234(R1),@>8300",
            6,
        ),
        ("9900", 0, &[0x09, 0x01], "SRL R1,R0", 2),
        ("9900", 0, &[0x30, 0x01], "LDCR R1,16", 2),
        ("9900", 0, &[0x1d, 0xff], "SBO -1", 2),
        ("9900", 0, &[0x01, 0xc1], "#UNK", 2),
        ("9995", 0, &[0x01, 0xc1], "MPYS R1", 2),
        ("9900", 0, &[0x00, 0x82], "#UNK", 2),
        ("9995", 0, &[0x00, 0x82], "LST R2", 2),
        // A bit that the instruction does not use.
        ("9900", 0, &[0x02, 0x11, 0x12, 0x34], "LI R1,>1234", 4),
        ("9995", 0, &[0x02, 0x11, 0x12, 0x34], "#UD", 2),
        ("9900", 0, &[0x0c, 0x00], "#UD", 2),
        ("9900", 0, &[0x04, 0x60, 0x12], "#TRUNC", 3),
    ] {
        let shown = row(TMS9900, cpu, base, bytes);
        assert_eq!(shown, (text.to_owned(), length), "{cpu} {bytes:x?}");
    }
    for (cpu, base, bytes, text, length) in [
        ("6809", 0xc000, &[0xbd, 0x12, 0x34][..], "JSR 1234h", 3),
        ("6809", 0xc000, &[0x17, 0x00, 0x10], "LBSR 0C013h", 3),
        ("6809", 0xc000, &[0x10, 0x8e, 0x12, 0x34], "LDY #1234h", 4),
        ("6809", 0xc000, &[0x96, 0x05], "LDA 05h", 2),
        (
            "6809",
            0xc000,
            &[0x30, 0x8d, 0x00, 0x10],
            "LEAX 0C014h,PCR",
            4,
        ),
        ("6809", 0, &[0x6e, 0x9f, 0xff, 0xfe], "JMP [0FFFEh]", 4),
        ("6809", 0, &[0xa6, 0x5f], "LDA -01h,U", 2),
        ("6809", 0, &[0x34, 0xff], "PSHS PC,U,Y,X,DP,D,CC", 2),
        ("6809", 0, &[0x35, 0x86], "PULS D,PC", 2),
        ("6809", 0, &[0x34, 0x00], "PSHS #00h", 2),
        // The instruction, the indexed mode and the register of the 6309.
        ("6809", 0, &[0x10, 0x86, 0x12, 0x34], "#UNK", 2),
        ("6309", 0, &[0x10, 0x86, 0x12, 0x34], "LDW #1234h", 4),
        ("6809", 0, &[0xa6, 0x8e], "#UNK", 2),
        ("6309", 0, &[0xa6, 0x8e], "LDA W,X", 2),
        ("6809", 0, &[0x1f, 0x16], "#UNK", 2),
        ("6309", 0, &[0x1f, 0x16], "TFR X,W", 2),
        ("6309", 0, &[0x11, 0x38, 0x12], "TFM X+,Y+", 3),
        ("6309", 0, &[0x11, 0x38, 0xc2], "TFM 0+,Y+", 3),
        ("6309", 0, &[0xcd, 1, 2, 3, 4], "LDQ #01020304h", 5),
        ("6309", 0, &[0xa6, 0x92], "#UD", 2),
        // A prefix behind another one starts a row of its own.
        ("6809", 0, &[0x10, 0x10, 0x8e], "#UD", 1),
        ("6809", 0, &[0x10], "#TRUNC", 1),
        ("6809", 0, &[0xa6, 0x89, 0x12], "#TRUNC", 3),
    ] {
        let shown = row(M6809, cpu, base, bytes);
        assert_eq!(shown, (text.to_owned(), length), "{cpu} {bytes:x?}");
    }
}

/// #984: the examples of the issue, and a base that the user gives.
#[test]
fn a_chip8_program_at_200_follows_its_calls_and_skips() {
    let program = [
        0x22, 0x06, 0x12, 0x02, 0x00, 0xe0, 0x31, 0x05, 0xf0, 0x00, 0x12, 0x34, 0x00, 0xee, 0xb2,
    ];
    let rows = |cpu: &str| -> Vec<(u64, String)> {
        let mut editor = raw(&plugin(CHIP8), program.to_vec(), 0x200, cpu);
        texts(&mut editor, 8)
    };
    let row = |address: u64, text: &str| (address, text.to_owned());
    let start = [
        row(0x200, "CALL 206h"),
        row(0x202, "JP 202h"),
        row(0x204, "CLS"),
        row(0x206, "SE V1,05h"),
    ];
    // XO-CHIP loads an address of 16 bits, and the others have two rows.
    assert_eq!(
        rows("xochip"),
        [
            &start[..],
            &[
                row(0x208, "LD I,1234h"),
                row(0x20c, "RET"),
                row(0x20e, "#TRUNC")
            ]
        ]
        .concat()
    );
    for cpu in ["chip8", "schip"] {
        assert_eq!(
            rows(cpu),
            [
                &start[..],
                &[
                    row(0x208, "#UNK"),
                    row(0x20a, "JP 234h"),
                    row(0x20c, "RET"),
                    row(0x20e, "#TRUNC")
                ]
            ]
            .concat(),
            "{cpu}"
        );
    }
    for (cpu, skipped) in [("chip8", 0xa), ("schip", 0xa), ("xochip", 0xc)] {
        let mut editor = raw(&plugin(CHIP8), program.to_vec(), 0x200, cpu);
        assert_eq!(followed(&mut editor, 0), Some(6), "{cpu}");
        assert_eq!(followed(&mut editor, 2), Some(2), "{cpu}");
        assert_eq!(followed(&mut editor, 6), Some(skipped), "{cpu}");
        assert_eq!(followed(&mut editor, 0xc), None, "{cpu}");
    }
    // At 0 the file has no byte at 206h.
    let mut editor = raw(&plugin(CHIP8), program.to_vec(), 0, "chip8");
    assert_eq!(followed(&mut editor, 0), None);
}

/// #988: a short branch stays in the page of its operand, and `SEP` has no
/// static target.
#[test]
fn the_1802_branches_in_the_page_of_the_operand() {
    let plugin = plugin(COSMAC);
    let row = |cpu: &str, base: u64, bytes: &[u8]| {
        let mut editor = raw(&plugin, bytes.to_vec(), base, cpu);
        let row = editor.code_rows(1).unwrap().remove(0).instruction;
        let architecture = &plugin.architectures()[0];
        let request = DecodeRequest {
            architecture,
            profile: architecture
                .profiles
                .iter()
                .position(|profile| profile.name.local() == cpu),
            address: VirtualAddress::new(base),
            before: &[],
            bytes,
            endian: Endian::Little,
            count: 1,
            records: None,
        };
        let decoded = plugin
            .decode(&request, || Duration::ZERO)
            .unwrap()
            .remove(0);
        let targets: Vec<_> = decoded.targets.iter().map(|to| to.address.get()).collect();
        (row.display_text().into_owned(), row.length, targets)
    };
    for (cpu, base, bytes, text, length, targets) in [
        (
            "1802",
            0,
            &[0xc0, 0x12, 0x34][..],
            "LBR 1234h",
            3,
            vec![0x1234],
        ),
        ("1802", 0x1200, &[0x30, 0x05], "BR 1205h", 2, vec![0x1205]),
        // The opcode is the last byte of its page.
        ("1802", 0x12ff, &[0x30, 0x05], "BR 1305h", 2, vec![0x1305]),
        ("1802", 0x12fe, &[0x30, 0x05], "BR 1205h", 2, vec![0x1205]),
        (
            "1805",
            0x12fe,
            &[0x68, 0x3e, 0x05],
            "BCI 1305h",
            3,
            vec![0x1305],
        ),
        ("1802", 0, &[0xd3], "SEP R3", 1, vec![]),
        ("1802", 0x100, &[0x38, 0], "SKP", 1, vec![0x102]),
        ("1802", 0x100, &[0xc8, 0], "LSKP", 1, vec![0x103]),
        (
            "1805",
            0,
            &[0x68, 0x83, 1, 2],
            "SCAL R3,0102h",
            4,
            vec![0x102],
        ),
        (
            "1805",
            0,
            &[0x68, 0x25, 1, 2],
            "DBNZ R5,0102h",
            4,
            vec![0x102],
        ),
        ("1802", 0, &[0x68, 0x83, 1, 2], "#UNK", 1, vec![]),
        ("1805", 0, &[0x68, 0x10], "#UD", 2, vec![]),
        ("1805", 0, &[0x68], "#TRUNC", 1, vec![]),
        ("1802", 0, &[0xc0, 0x12], "#TRUNC", 2, vec![]),
    ] {
        let shown = row(cpu, base, bytes);
        assert_eq!(
            shown,
            (text.to_owned(), length, targets),
            "{cpu} {bytes:x?}"
        );
    }
}
