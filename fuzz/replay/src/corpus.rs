//! Original MIT-licensed generated fixtures. No executable samples are imported.
//! The PE and sectionless ELF fixtures are shared with frontend symbol tests.

use super::{dos_fixture, dyld_fixture, netware_fixture, pe_loader};

#[path = "../../../tests/fixtures/coff_objects.rs"]
mod coff_objects;
#[path = "../../../tests/fixtures/elf_compression.rs"]
mod compression_fixture;
#[path = "../../../tests/fixtures/elf_structures.rs"]
#[allow(dead_code)]
mod elf_fixture;
#[path = "../../../tests/fixtures/aarch64_ilp32_imports.rs"]
pub(super) mod ilp32_fixture;
#[path = "../../../tests/fixtures/linear_images.rs"]
mod linear_fixture;
#[path = "../../../tests/fixtures/macho_images.rs"]
#[allow(dead_code)]
mod macho_fixture;
#[path = "../../../tests/fixtures/pe_directories.rs"]
mod pe_fixture;
#[path = "../../../tests/fixtures/symbol_images.rs"]
pub(super) mod symbol_fixture;
#[path = "../../../tests/fixtures/te_images.rs"]
mod te_fixture;

use crate::{Target, ne_fixture};

pub struct Seed {
    pub target: Target,
    pub name: String,
    pub bytes: Vec<u8>,
}

fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}
fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}
fn put64(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

/// 8,481 section headers of 8,481 bytes each. All of them together are larger
/// than one allocation may be.
fn padded_large_section_table() -> Vec<u8> {
    let mut bytes = vec![0; 52];
    bytes[..7].copy_from_slice(b"\x7fELF\x01\x01\x01");
    put16(&mut bytes, 16, 3);
    put16(&mut bytes, 18, 183);
    put32(&mut bytes, 20, 1);
    put32(&mut bytes, 32, 52);
    put16(&mut bytes, 40, 52);
    put16(&mut bytes, 46, 0x2121);
    put16(&mut bytes, 48, 0x2121);
    bytes
}

fn elf() -> Vec<u8> {
    let mut bytes = vec![0; 0x600];
    bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    put16(&mut bytes, 16, 2);
    put16(&mut bytes, 18, 62);
    put32(&mut bytes, 20, 1);
    put64(&mut bytes, 24, 0x40_0200);
    put64(&mut bytes, 32, 64);
    put64(&mut bytes, 40, 0x400);
    put16(&mut bytes, 52, 64);
    put16(&mut bytes, 54, 56);
    put16(&mut bytes, 56, 1);
    put16(&mut bytes, 58, 64);
    put16(&mut bytes, 60, 4);
    put32(&mut bytes, 64, 1);
    put32(&mut bytes, 68, 5);
    put64(&mut bytes, 80, 0x40_0000);
    put64(&mut bytes, 96, 0x600);
    put64(&mut bytes, 104, 0x700);
    put64(&mut bytes, 112, 0x1000);
    put32(&mut bytes, 0x444, 1);
    put64(&mut bytes, 0x448, 6);
    put64(&mut bytes, 0x450, 0x40_0200);
    put64(&mut bytes, 0x458, 0x200);
    put64(&mut bytes, 0x460, 16);
    put32(&mut bytes, 0x484, 2);
    put64(&mut bytes, 0x498, 0x300);
    put64(&mut bytes, 0x4a0, 48);
    put32(&mut bytes, 0x4a8, 3);
    put32(&mut bytes, 0x4ac, 1);
    put64(&mut bytes, 0x4b0, 8);
    put64(&mut bytes, 0x4b8, 24);
    put32(&mut bytes, 0x4c4, 3);
    put64(&mut bytes, 0x4d8, 0x350);
    put64(&mut bytes, 0x4e0, 7);
    put32(&mut bytes, 0x318, 1);
    bytes[0x31c] = 0x12;
    put16(&mut bytes, 0x31e, 1);
    put64(&mut bytes, 0x320, 0x40_0200);
    put64(&mut bytes, 0x328, 1);
    bytes[0x350..0x357].copy_from_slice(b"\0entry\0");
    bytes
}

fn macho() -> Vec<u8> {
    let mut bytes = vec![0; 0x400];
    put32(&mut bytes, 0, 0xfeed_facf);
    put32(&mut bytes, 4, 0x0100_0007);
    put32(&mut bytes, 8, 3);
    put32(&mut bytes, 12, 2);
    put32(&mut bytes, 16, 2);
    put32(&mut bytes, 20, 176);
    put32(&mut bytes, 32, 0x19);
    put32(&mut bytes, 36, 152);
    bytes[40..46].copy_from_slice(b"__TEXT");
    put64(&mut bytes, 56, 0x1_0000_0000);
    put64(&mut bytes, 64, 0x400);
    put64(&mut bytes, 80, 0x400);
    put32(&mut bytes, 88, 7);
    put32(&mut bytes, 92, 5);
    put32(&mut bytes, 96, 1);
    bytes[104..110].copy_from_slice(b"__text");
    bytes[120..126].copy_from_slice(b"__TEXT");
    put64(&mut bytes, 136, 0x1_0000_0200);
    put64(&mut bytes, 144, 16);
    put32(&mut bytes, 152, 0x200);
    put32(&mut bytes, 184, 2);
    put32(&mut bytes, 188, 24);
    put32(&mut bytes, 192, 0x300);
    put32(&mut bytes, 196, 1);
    put32(&mut bytes, 200, 0x310);
    put32(&mut bytes, 204, 8);
    put32(&mut bytes, 0x300, 1);
    bytes[0x304] = 0x0f;
    bytes[0x305] = 1;
    put64(&mut bytes, 0x308, 0x1_0000_0200);
    bytes[0x310..0x318].copy_from_slice(b"\0_entry\0");
    bytes
}

/// A long name for a section and a symbol, a section without bytes, and a
/// symbol of another file.
fn coff_object(machine: u16, big: bool, branch: u16) -> Vec<u8> {
    use coff_objects::{
        CoffSection, CoffSymbol, DATA, ZERO_DATA, code_section, external_symbol, first_section,
    };
    let relocations = [(0, 2, branch), (4, 1, branch)];
    let sections = [
        code_section(b".text", &[0; 8], &relocations),
        CoffSection {
            name: b".debug$S_function",
            data: &[1, 2, 3, 4],
            size: 4,
            flags: DATA,
            relocations: &[],
        },
        CoffSection {
            name: b".bss",
            data: &[],
            size: 64,
            flags: ZERO_DATA,
            relocations: &[],
        },
    ];
    let symbols = [
        external_symbol(b"Start", 1, 0),
        CoffSymbol {
            name: b"a_long_static_name",
            value: 2,
            section: 2,
            kind: 0,
            class: 3,
        },
        external_symbol(b"External", 0, 0),
    ];
    let image = coff_objects::coff_object(machine, big, &sections, &symbols);
    assert!(image.len() as u64 > first_section(big, 3));
    image
}

fn fat_macho() -> Vec<u8> {
    let image = macho();
    let mut bytes = vec![0; 0x100 + image.len()];
    for (at, value) in [
        (0, 0xcafe_babe_u32),
        (4, 1),
        (8, 0x0100_0007),
        (12, 3),
        (16, 0x100),
        (20, image.len() as u32),
        (24, 8),
    ] {
        bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
    }
    bytes[0x100..].copy_from_slice(&image);
    bytes
}

// Keep complete TE metadata within the 4096-byte fuzz-input budget. The
// original TE fixture has alignment padding; a larger stripped prefix and
// earlier data section retain real entries, relocations and debug payloads.
fn compact_te(original: Vec<u8>) -> Vec<u8> {
    let mut bytes = vec![0; 0xb00];
    bytes[..120].copy_from_slice(&original[..120]);
    bytes[0x100..0x200]
        .copy_from_slice(&original[0x1000 - te_fixture::BIAS..0x1100 - te_fixture::BIAS]);
    bytes[0x900..0xb00]
        .copy_from_slice(&original[0x2000 - te_fixture::BIAS..0x2200 - te_fixture::BIAS]);
    put16(&mut bytes, 6, 0xf28);
    for (at, value) in [
        (24, 0x1800),
        (32, 0x1840),
        (92, 0x1800),
        (100, 0x1800),
        (0x940 + 20, 0x18c0),
        (0x940 + 24, 0x18c0),
        (0x95c + 20, 0x1900),
        (0x95c + 24, 0x1900),
    ] {
        put32(&mut bytes, at, value);
    }
    bytes
}

/// The bytes of a name whose text is longer than three times
/// `MAX_SYMBOL_NAME_BYTES`.
const UNPRINTABLE_NAME_BYTES: usize = 3_073;

/// Named, reproducible initial corpora. Retain future minimized regressions
/// here with a comment linking their defect and input provenance.
pub fn seeds() -> Vec<Seed> {
    let mut seeds = Vec::new();
    let mut add = |target, name: &str, bytes| {
        seeds.push(Seed {
            target,
            name: name.into(),
            bytes,
        })
    };
    for target in Target::ALL {
        add(target, "empty", Vec::new());
        add(target, "zeroes", vec![0; 64]);
        add(target, "ones", vec![0xff; 96]);
    }
    // Every native codec is exercised by the existing Decoder target in the
    // stable, libFuzzer and WASM replay. These fixtures are independently
    // constructed text/byte sequences, not imported HIEW data.
    for (index, profile) in hiewbie_core::encoding::profiles().iter().enumerate() {
        let mut bytes = vec![0; 10];
        bytes[0] = u8::try_from(index).expect("bounded encoding catalog");
        bytes[1] = 3;
        bytes.extend(hiewbie_core::encoding::encode(profile.id, "Native text 123\n").unwrap());
        bytes.extend_from_slice(b"\x1b$B\x1b(B\xff\xfe\0\0");
        add(
            Target::Decoder,
            &format!("native-encoding-{}", profile.id),
            bytes,
        );
    }
    for (name, bytes) in [
        (
            "crypt-loop",
            &b"\x00ADD BL,1\nXOR AL,BL\nROL AL,3\nLOOP 2\x00\x10\x20\x30\x40"[..],
        ),
        (
            "crypt-word-backward",
            &b"\x05ROR AX,4\nLOOP 1\x00\x10\x20\x30\x40"[..],
        ),
        (
            "crypt-zero-divisor",
            &b"\x00MOV BL,AL\nDIV BL\nLOOP 1\x00\x01\x00"[..],
        ),
        ("crypt-memory-rejected", &b"\x00MOV AL,[RAX]\x00\xff"[..]),
        (
            "crypt-configuration",
            &b"\x00[HiewCrypt 7.40]\r\n.Word\r\n.Backward\r\nXOR AL,55\r\nLOOP 1\r\n"[..],
        ),
    ] {
        add(Target::Crypt, name, bytes.to_vec());
    }
    for (name, bytes) in crate::extensions::seeds() {
        add(Target::Extensions, &name, bytes);
    }
    for (name, bytes) in [
        ("pe64-symbols", symbol_fixture::pe64()),
        (
            "elf64-sectionless-dynamic",
            symbol_fixture::sectionless_elf64(),
        ),
        (
            "elf32-aarch64-ilp32-imports-le",
            ilp32_fixture::sectionless(false),
        ),
        (
            "elf32-aarch64-ilp32-imports-be",
            ilp32_fixture::sectionless(true),
        ),
        (
            "elf32-aarch64-ilp32-shared-slot-le",
            ilp32_fixture::with_shared_slot(false),
        ),
        (
            "elf32-aarch64-ilp32-shared-slot-be",
            ilp32_fixture::with_shared_slot(true),
        ),
        (
            "pe32-coff-auxiliaries",
            pe_loader::coff_auxiliary::image(32, false),
        ),
        (
            "pe64-coff-auxiliaries",
            pe_loader::coff_auxiliary::image(64, false),
        ),
        (
            "pe32-coff-auxiliary-overrun",
            pe_loader::coff_auxiliary::image(32, true),
        ),
        (
            "pe64-coff-auxiliary-overrun",
            pe_loader::coff_auxiliary::image(64, true),
        ),
        (
            "pe32-coff-auxiliary-partial-overrun",
            pe_loader::coff_auxiliary::with_partial_auxiliary_group(32),
        ),
        (
            "pe64-coff-auxiliary-partial-overrun",
            pe_loader::coff_auxiliary::with_partial_auxiliary_group(64),
        ),
        (
            "pe32-coff-auxiliary-damaged-owners",
            pe_loader::coff_auxiliary::with_damaged_owners(32),
        ),
        (
            "pe64-coff-auxiliary-damaged-owners",
            pe_loader::coff_auxiliary::with_damaged_owners(64),
        ),
        ("pe32-resources-relocations", pe_fixture::sample(0x14c)),
        (
            "pe32-resource-store",
            pe_fixture::resource_store_sample(0x14c),
        ),
        (
            "pe64-resource-store",
            pe_fixture::resource_store_sample(0x8664),
        ),
        (
            "pe32-overstated-directory-count",
            pe_fixture::overstated_directory_count_sample(0x14c),
        ),
        (
            "pe64-overstated-directory-count",
            pe_fixture::overstated_directory_count_sample(0x8664),
        ),
        ("pe64-directories-certificate", pe_fixture::sample(0x8664)),
        (
            "pe32-runtime-directories",
            pe_fixture::runtime_sample(0x14c),
        ),
        (
            "pe64-runtime-directories",
            pe_fixture::runtime_sample(0x8664),
        ),
        (
            "pe32-modern-load-config",
            pe_fixture::modern_load_config_sample(0x14c),
        ),
        (
            "pe64-modern-load-config",
            pe_fixture::modern_load_config_sample(0x8664),
        ),
        ("dos-mz-relocations", dos_fixture::mz()),
        ("dos-overlay-chain", dos_fixture::nested_overlays(false)),
        (
            "le-pages-and-fixups",
            linear_fixture::compact_with_fixups(false),
        ),
        (
            "lx-pages-and-fixups",
            linear_fixture::compact_with_fixups(true),
        ),
        (
            "le-bad-page",
            linear_fixture::with_bad_first_page(false, true),
        ),
        (
            "lx-bad-page",
            linear_fixture::with_bad_first_page(true, true),
        ),
        (
            "le-range-page-raw",
            linear_fixture::compact_with_first_page_kind(false, 4),
        ),
        (
            "le-unknown-packed-page-raw",
            linear_fixture::compact_with_first_page_kind(false, 5),
        ),
        (
            "lx-unused-page-raw",
            linear_fixture::compact_with_first_page_kind(true, 4),
        ),
        ("le-iterated-page", linear_fixture::le_iterated(true)),
        ("le-iterated-slot", linear_fixture::le_iterated_slot(true)),
        ("lx-iterated-page", linear_fixture::compact_lx_packed(false)),
        ("lx-exepack2-page", linear_fixture::compact_lx_packed(true)),
        ("lx-sixpack-page", linear_fixture::lx_sixpack_chain(true)),
        (
            "lx-cross-page-range",
            linear_fixture::compact_lx_cross_page_ranges(),
        ),
        (
            "lx-packed-chain",
            linear_fixture::lx_with_packed_chain(true, true),
        ),
        ("ne-segments", ne_fixture::ne()),
        ("ne-loader-entries-and-names", ne_fixture::with_loader()),
        ("ne-windows-resources", ne_fixture::with_resources(false)),
        ("ne-os2-resources", ne_fixture::with_resources(true)),
        ("ne-relocations", ne_fixture::with_fixups()),
        ("ne-iterated", ne_fixture::with_iterated(true)),
        ("ne-iterated-fixups", ne_fixture::with_iterated_fixups()),
        ("ne-link1-short", ne_fixture::with_early_linker(1, 0x30)),
        ("ne-link2-short", ne_fixture::with_early_linker(2, 0x32)),
        ("ne-link3-short", ne_fixture::with_early_linker(3, 0x30)),
        ("ne-link3-aligned", ne_fixture::with_early_linker(3, 0x34)),
        ("ne-link4-compact", ne_fixture::with_link4(0x34, true)),
        (
            "ne-link4-bad-module-reference",
            ne_fixture::with_damaged_module_reference(),
        ),
        ("ne-win16-os-fixups", ne_fixture::with_os_fixups()),
        ("ne-self-loader", ne_fixture::with_self_loader()),
        ("netware-nlm", netware_fixture::netware(0)),
        ("netware-lan", netware_fixture::netware(1)),
        ("netware-dsk", netware_fixture::netware(2)),
        ("netware-loader", netware_fixture::with_loader(0)),
        ("netware-auxiliary", netware_fixture::with_auxiliary(0)),
        (
            "netware-shared-embedded",
            netware_fixture::with_shared(0, true).0,
        ),
        (
            "netware-shared-headerless",
            netware_fixture::with_shared(1, false).0,
        ),
        ("elf64-symbols", elf()),
        (
            "elf32-padded-large-section-table",
            padded_large_section_table(),
        ),
        ("macho64-symbols", macho()),
        ("fat-macho", fat_macho()),
        ("te32-relocations-debug", compact_te(te_fixture::te32())),
        ("te64-relocations-debug", compact_te(te_fixture::te64())),
        ("te-arm", compact_te(te_fixture::te(0x1c0))),
        ("te-thumb", compact_te(te_fixture::te(0x1c4))),
        ("te-mixed-arm", compact_te(te_fixture::te(0x1c2))),
        ("te-mixed-thumb", compact_te(te_fixture::te_mixed_thumb())),
        ("te-aarch64", compact_te(te_fixture::te(0xaa64))),
        ("te-unknown-machine", compact_te(te_fixture::te(0xffff))),
    ] {
        add(Target::FormatsSymbols, name, bytes);
    }
    for bits in [32, 64] {
        for big in [false, true] {
            for file_type in [1, 2, 3] {
                add(
                    Target::FormatsSymbols,
                    &format!("elf-structures-{bits}-big-{big}-type-{file_type}"),
                    elf_fixture::elf(bits, big, file_type),
                );
            }
            if bits == 64 {
                // LLVM MC CALL26 with an implicit addend of -4. The unchanged
                // little-endian A64 word also exercises big-endian ELF metadata.
                let mut call = elf_fixture::elf(bits, big, 1);
                elf_fixture::put16(&mut call, 18, 183, big);
                elf_fixture::section_u32(&mut call, bits, big, 3, 4, 4, 9);
                elf_fixture::section_word(&mut call, bits, big, 3, 20, 32, 16);
                elf_fixture::section_word(&mut call, bits, big, 3, 36, 56, 16);
                elf_fixture::put64(
                    &mut call,
                    elf_fixture::RELOCATIONS + 8,
                    (1 << 32) | 283,
                    big,
                );
                elf_fixture::put32(&mut call, elf_fixture::TEXT + 8, 0x97ff_ffff, false);
                let mut wrong_opcode = call.clone();
                elf_fixture::put32(&mut wrong_opcode, elf_fixture::TEXT + 8, 0x17ff_ffff, false);
                add(
                    Target::FormatsSymbols,
                    &format!("elf-a64-rel-call-big-{big}"),
                    call,
                );
                add(
                    Target::FormatsSymbols,
                    &format!("elf-a64-rel-call-wrong-opcode-big-{big}"),
                    wrong_opcode,
                );
            }
            add(
                Target::FormatsSymbols,
                &format!("elf-compressed-{bits}-big-{big}"),
                elf_fixture::compressed(bits, big),
            );
            add(
                Target::FormatsSymbols,
                &format!("elf-legacy-compressed-{bits}-big-{big}"),
                elf_fixture::legacy_compressed(bits, big),
            );
            for (label, encoding) in [
                ("zlib", compression_fixture::Encoding::Zlib),
                ("zstd", compression_fixture::Encoding::Zstd),
                ("gnu", compression_fixture::Encoding::Gnu),
            ] {
                add(
                    Target::FormatsSymbols,
                    &format!("elf{bits}-{big}-decoded-{label}"),
                    compression_fixture::elf(bits, big, encoding, true),
                );
            }
            let mut unknown = elf_fixture::elf(bits, big, 1);
            elf_fixture::put16(&mut unknown, 18, 8, big); // unqualified MIPS r_info
            add(
                Target::FormatsSymbols,
                &format!("elf-unknown-relocation-layout-{bits}-big-{big}"),
                unknown,
            );
            let mut cyclic = elf_fixture::elf(bits, big, 1);
            elf_fixture::section_u32(&mut cyclic, bits, big, 3, 24, 40, 3);
            add(
                Target::FormatsSymbols,
                &format!("elf-relocation-link-cycle-{bits}-big-{big}"),
                cyclic,
            );
            for (name, first, second) in [
                ("bitmap-first", 3, 3),
                ("unaligned", elf_fixture::BASE + 0x222, 3),
                (
                    "backward",
                    elf_fixture::BASE + 0x228,
                    elf_fixture::BASE + 0x220,
                ),
                ("empty-bitmap", elf_fixture::BASE + 0x220, 1),
            ] {
                let mut bytes = elf_fixture::elf(bits, big, 3);
                for (index, value) in [first, second].into_iter().enumerate() {
                    let at = elf_fixture::RELR + index * usize::from(bits / 8);
                    if bits == 64 {
                        elf_fixture::put64(&mut bytes, at, value, big);
                    } else {
                        elf_fixture::put32(&mut bytes, at, value as u32, big);
                    }
                }
                add(
                    Target::FormatsSymbols,
                    &format!("elf-relr-{name}-{bits}-big-{big}"),
                    bytes,
                );
            }
        }
    }
    for cpu in [7, 0x0100_0007, 12, 0x0100_000c] {
        for big in [false, true] {
            add(
                Target::FormatsSymbols,
                &format!("macho-thread-{cpu:x}-big-{big}"),
                macho_fixture::unix_thread(cpu, big, false),
            );
        }
        add(
            Target::FormatsSymbols,
            &format!("macho-object-reloc-{cpu:x}"),
            macho_fixture::object(cpu, false, &[[4, 0x0400_0002]]),
        );
    }
    add(
        Target::FormatsSymbols,
        "macho-thread-thumb",
        macho_fixture::unix_thread(12, false, true),
    );
    for (machine, branch) in [(0x14c, 0x14), (0x8664, 4), (0x1c4, 0x14), (0xaa64, 3)] {
        for big in [false, true] {
            add(
                Target::FormatsSymbols,
                &format!("coff-object-{machine:x}-big-{big}"),
                coff_object(machine, big, branch),
            );
        }
    }
    add(
        Target::FormatsSymbols,
        "macho-main",
        macho_fixture::main_entry(0x0100_000c, false),
    );
    for cpu in [7, 0x0100_0007] {
        let field = macho_fixture::section_at(cpu, 0) + if cpu == 7 { 40 } else { 48 };
        for big in [false, true] {
            let mut damaged = macho_fixture::linked_sections(cpu, big);
            macho_fixture::put32(&mut damaged, field, u32::MAX, big);
            add(
                Target::FormatsSymbols,
                &format!("macho-damaged-section-{cpu:x}-big-{big}"),
                damaged,
            );
            add(
                Target::FormatsSymbols,
                &format!("macho-section-table-mismatch-{cpu:x}-big-{big}"),
                macho_fixture::linked_section_table_mismatch(cpu, big),
            );
            let mut object = macho_fixture::object(cpu, big, &[]);
            macho_fixture::put32(&mut object, field, u32::MAX, big);
            add(
                Target::FormatsSymbols,
                &format!("macho-object-damaged-section-{cpu:x}-big-{big}"),
                object,
            );
            let mut object = macho_fixture::object(cpu, big, &[]);
            let count = macho_fixture::header_size(cpu) + if cpu == 7 { 48 } else { 64 };
            macho_fixture::put32(&mut object, count, 0, big);
            add(
                Target::FormatsSymbols,
                &format!("macho-object-section-table-mismatch-{cpu:x}-big-{big}"),
                object,
            );
        }
    }
    let mut high_vm = macho();
    put32(&mut high_vm, 100, 1);
    put64(&mut high_vm, 64, 0x800);
    put64(&mut high_vm, 136, 0x1_0000_0600);
    put64(&mut high_vm, 0x308, 0x1_0000_0600);
    add(Target::FormatsSymbols, "macho-high-vm", high_vm);
    for format in [2, 3, 6, 9, 14] {
        add(
            Target::FormatsSymbols,
            &format!("macho-dyld-format-{format}"),
            dyld_fixture::modern(format),
        );
    }
    for format in [5, 7, 10] {
        add(
            Target::FormatsSymbols,
            &format!("macho-dyld-four-byte-stride-{format}"),
            dyld_fixture::four_byte_chains(format),
        );
    }
    for format in [4, 8, 11, 13] {
        add(
            Target::FormatsSymbols,
            &format!("macho-dyld-cache-rebase-{format}"),
            dyld_fixture::cache_chains(format),
        );
    }
    for (format, vm_offsets) in [(5, false), (6, false), (6, true), (7, true)] {
        add(
            Target::FormatsSymbols,
            &format!("macho-firmware-chains-{format}-vm-{vm_offsets}"),
            dyld_fixture::firmware_chains(format, vm_offsets, false),
        );
    }
    add(
        Target::FormatsSymbols,
        "macho-dyld-classic",
        dyld_fixture::classic(),
    );
    let mut broken_exports = dyld_fixture::modern(6);
    broken_exports[dyld_fixture::EXPORT + 7] = 0;
    add(
        Target::FormatsSymbols,
        "macho-dyld-cyclic-trie",
        broken_exports,
    );
    let mut cyclic_resource = pe_fixture::sample(0x14c);
    put32(&mut cyclic_resource, 0x314, 0x8000_0000);
    add(Target::FormatsSymbols, "pe-resource-cycle", cyclic_resource);
    for (bits, legacy, seed) in [
        (32, false, "pe-delay32-rva"),
        (32, true, "pe-delay32-va"),
        (64, false, "pe-delay64-rva"),
    ] {
        add(Target::FormatsSymbols, seed, pe_loader::image(bits, legacy));
    }
    add(
        Target::FormatsSymbols,
        "pe32-same-name-ordinary-and-delay",
        pe_loader::with_ordinary_import(32, true, false),
    );
    add(
        Target::FormatsSymbols,
        "pe64-same-name-bound-and-delay",
        pe_loader::with_ordinary_import(64, false, true),
    );
    for (bits, name, table) in [
        (
            32,
            "pe32-empty-ordinary-dll-name",
            "pe32-unterminated-ordinary-iat",
        ),
        (
            64,
            "pe64-empty-ordinary-dll-name",
            "pe64-unterminated-ordinary-iat",
        ),
    ] {
        add(
            Target::FormatsSymbols,
            name,
            pe_loader::with_empty_ordinary_dll_name(bits),
        );
        add(
            Target::FormatsSymbols,
            table,
            pe_loader::with_unterminated_ordinary_iat(bits),
        );
    }
    add(
        Target::FormatsSymbols,
        "pe32-ordinal-forwarder",
        pe_loader::with_sorted_exports(32, false),
    );
    add(
        Target::FormatsSymbols,
        "pe64-named-forwarder",
        pe_loader::with_sorted_exports(64, true),
    );
    let mut bad_bound_name = pe_loader::image(64, false);
    pe_loader::word(&mut bad_bound_name, pe_loader::BOUND + 4, 8);
    add(Target::FormatsSymbols, "pe-bound-overlap", bad_bound_name);

    let mut invalid_te = compact_te(te_fixture::te32());
    put16(&mut invalid_te, 6, 39);
    add(Target::FormatsSymbols, "te-stripped-underflow", invalid_te);
    let mut huge = symbol_fixture::pe64();
    huge[0x86..0x88].fill(0xff);
    huge[0x3c..0x40].fill(0xff);
    add(Target::FormatsSymbols, "huge-pe-count-and-offset", huge);
    let mut invalid = symbol_fixture::pe64();
    invalid.resize(0xc00, 0);
    put32(&mut invalid, 0x190, 0xa00);
    put32(&mut invalid, 0x198, 0xa00);
    put32(&mut invalid, 0x450, 0x1400);
    invalid[0x600..0xb78].fill(0xff);
    add(Target::FormatsSymbols, "invalid-text-export-name", invalid);
    // The text of the name has four bytes for each byte of the file.
    let name = [0xff; UNPRINTABLE_NAME_BYTES];
    add(
        Target::FormatsSymbols,
        "unprintable-long-symbol-name",
        coff_objects::coff_object(
            0x8664,
            false,
            &[coff_objects::code_section(b".text", &[0xc3], &[])],
            &[coff_objects::external_symbol(&name, 1, 0)],
        ),
    );
    let instructions = [
        0x90, 0xeb, 0xfe, 0x66, 0x0f, 0x0b, 0xff, 0xc3, 0x00, 0x00, 0xa0, 0xe1, 0x00, 0xbf, 0x1f,
        0x20, 0x03, 0xd5,
    ];
    for mode in 0..6 {
        let mut input = vec![mode, 0];
        input.extend_from_slice(&(if mode == 2 { u64::MAX - 4 } else { 0x1000 }).to_le_bytes());
        input.extend_from_slice(&instructions);
        add(Target::Decoder, &format!("mode-{mode}"), input);
    }
    let mut mapping = vec![0; 49 + 64];
    for (at, value) in [
        (0, 0x1000),
        (8, 16),
        (16, 32),
        (24, 18),
        (32, 0x1002),
        (40, 2),
        (49, 16),
        (57, 8),
        (65, 0x1000),
        (73, 16),
    ] {
        put64(&mut mapping, at, value);
    }
    add(Target::Addresses, "mapped-zero-fill", mapping.clone());
    mapping.copy_within(49..81, 81);
    add(Target::Addresses, "overlapping-mappings", mapping);
    for flags in [0_u8, 1, 2, 3, 4, 5, 8, 9, 32, 33] {
        let mut input = vec![flags, 3];
        input.extend_from_slice(&(if flags & 1 != 0 { 8_u64 } else { 0 }).to_le_bytes());
        input.extend_from_slice(&[1, 0, 9, 0]);
        input.extend_from_slice(b"aBaABabaBaBa");
        add(Target::Search, &format!("flags-{flags}"), input);
    }
    let operations = [
        0, 0, 0, 2, b'X', 0, 2, b'Y', 0, 4, 0, 0, 12, 0, 0, 13, 0, 0, 5, 0, 0, 6, 0, 0, 3, 0, 0, 8,
        0, 0, 9, 0, 0, 10, 0, 0, 1, 0, 0, 0, 0, 0, 2, b'Z', 0, 9, 1, 0,
    ];
    for read_only in [0, 1] {
        let mut input = vec![read_only, 4];
        input.extend_from_slice(b"abcd");
        input.extend_from_slice(&operations);
        add(
            Target::EditCommands,
            &format!("transaction-readonly-{read_only}"),
            input,
        );
    }
    let mut input = vec![0, 0];
    input.extend_from_slice(&operations);
    add(Target::EditCommands, "empty-edit-transaction", input);
    for (mode, name) in [(0, "hex-eof-cursor"), (2, "decode-eof-cursor")] {
        let mut input = vec![0, 1, b'A'];
        if mode != 0 {
            input.extend_from_slice(&[11, mode, 0]);
        }
        for operation in [
            [0, 0, 0],     // Begin editing.
            [2, b'B', 0],  // Write the last byte and move to EOF.
            [2, b'C', 0],  // Reject overwrite at EOF.
            [3, 0, 0],     // Reject restore at EOF.
            [4, 0, 0],     // Undo without moving the cursor.
            [5, 0, 0],     // Redo without moving the cursor.
            [8, 0, 0],     // Restore the last byte from EOF.
            [2, b'D', 0],  // Move to EOF again.
            [11, 1, 0],    // Switch to Text and select the last byte.
            [11, mode, 0], // Return to the byte view.
            [2, b'E', 0],
            [1, 0, 0], // Discard and select the last byte.
            [0, 0, 0],
            [2, b'F', 0],
            [9, 1, 0], // Complete a save and select the last byte.
        ] {
            input.extend_from_slice(&operation);
        }
        add(Target::EditCommands, name, input);
    }
    for (name, operations) in structure_edit_seeds() {
        let mut input = vec![2, 12];
        input.extend_from_slice(b"abcdefghijkl");
        input.extend(operations.iter().flatten());
        add(Target::EditCommands, name, input);
    }
    add(
        Target::FormatsSymbols,
        "elf32-full-program-table",
        full_elf32_program_table(),
    );
    for (name, bytes) in crate::identify::seeds() {
        add(Target::Identify, name, bytes);
    }
    for (name, bytes) in [
        ("mz", dos_fixture::mz()),
        ("ne", ne_fixture::ne()),
        ("lx", linear_fixture::compact_with_fixups(true)),
        ("pe64", pe_fixture::runtime_sample(0x8664)),
        ("elf64", elf()),
        ("macho64", macho()),
        ("fat-macho", fat_macho()),
    ] {
        add(Target::Identify, name, bytes);
    }
    seeds
}

/// Operations as kind, position, size and value. A position or size of 255 or
/// 254 is far outside the file, and a position of 253 is its end.
fn structure_edit_seeds() -> [(&'static str, &'static [[u8; 4]]); 4] {
    [
        (
            "structure-lengths",
            &[
                [4, 3, 2, b'+'],   // Insert two bytes and begin an edit.
                [4, 0, 255, 0],    // A run that ends outside 64 bits.
                [5, 4, 3, 0],      // Delete three bytes.
                [5, 4, 200, 0],    // Delete past the end.
                [5, 4, 255, 0],    // Delete a length that overflows.
                [4, 253, 1, b'!'], // Append.
                [6, 5, 0, 0],      // Truncate.
                [1, 0, 0, 0],      // Undo.
                [2, 0, 0, 0],      // Redo.
                [4, 1, 0, 0],      // Insert nothing.
            ],
        ),
        (
            "structure-blocks",
            &[
                [7, 0, 0, 0],   // No block yet.
                [3, 2, 4, 0],   // Mark four bytes.
                [3, 10, 4, 0],  // A block past the end keeps the mark.
                [3, 255, 2, 0], // A block that overflows.
                [8, 10, 0, 1],  // Copy over the end.
                [9, 8, 0, 1],   // Move by overwrite.
                [0, 0, 0, 1],   // Discard.
                [3, 2, 4, 0],
                [9, 253, 0, 0], // Move to the end by insertion.
                [0, 0, 0, 1],
                [3, 2, 4, 0],
                [8, 3, 0, 0], // Copy into itself.
                [0, 0, 0, 1],
                [3, 2, 5, 0],
                [10, 0, 2, b'-'], // Fill with three bytes.
                [0, 0, 0, 1],
                [3, 2, 5, 0],
                [7, 0, 0, 0], // Delete the block.
            ],
        ),
        (
            "structure-overwrites",
            &[
                [11, 0, 1, 7],   // XOR needs an edit.
                [0, 0, 0, 0],    // Begin editing.
                [11, 2, 2, 7],   // XOR three bytes.
                [11, 10, 2, 7],  // XOR past the end.
                [12, 1, 9, 9],   // Write an integer.
                [12, 10, 9, 9],  // An integer past the end.
                [12, 255, 9, 9], // An offset that overflows.
                [11, 2, 0, 0],   // XOR with zero changes nothing.
            ],
        ),
        (
            "structure-extension-ranges",
            &[
                [13, 1, 0x35, 8],    // Two ranges in one step.
                [13, 1, 0x35, 8],    // Refused during an edit.
                [1, 0, 0, 0],        // One undo restores both.
                [0, 0, 0, 1],        // Discard.
                [13, 8, 0x35, 1],    // The other order.
                [13, 1, 0x35, 60],   // The second range is outside.
                [13, 1, 0x35, 255],  // The second range overflows.
                [13, 253, 0x00, 70], // Insertions past the end.
            ],
        ),
    ]
}

/// A big-endian ELF32 header that declares 4,096 program headers. In the sparse
/// replay they are all NULL entries with eight fields each, so the image has
/// more than the default 32,768 fields. A bounded campaign on 29319c67 found
/// this; the check used the default instead of the ELF limit.
fn full_elf32_program_table() -> Vec<u8> {
    let mut bytes = vec![0; 0x34];
    bytes[..7].copy_from_slice(b"\x7fELF\x01\x02\x01");
    for (at, value) in [
        (0x10, 3_u16), // ET_DYN
        (0x12, 183),   // EM_AARCH64
        (0x28, 0x34),
        (0x2a, 0x20),
        (0x2c, 4096),
    ] {
        bytes[at..at + 2].copy_from_slice(&value.to_be_bytes());
    }
    for (at, value) in [(0x14, 1_u32), (0x1c, 0x34)] {
        bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
    }
    bytes
}

#[cfg(test)]
mod tests {
    use hiewbie_core::{Document, MemorySource, formats, symbols};

    #[test]
    fn elf_structure_seeds_reach_distinct_relocation_and_symbol_bytes() {
        for seed in super::seeds()
            .into_iter()
            .filter(|seed| seed.name.starts_with("elf-structures-"))
        {
            assert!(seed.bytes.len() <= crate::MAX_INPUT_BYTES);
            let is_64 = seed.bytes[4] == 2;
            let mapped = seed.name.ends_with("type-2") || seed.name.ends_with("type-3");
            let mut document = Document::new(MemorySource::new(seed.bytes));
            let image = formats::inspect(&mut document, None).unwrap().unwrap();
            let relocation = image
                .records
                .iter()
                .find(|record| record.name == "Relocation[3:0]")
                .unwrap();
            assert_eq!(
                relocation.record.offset.get(),
                super::elf_fixture::RELOCATIONS as u64
            );
            assert_eq!(relocation.target.unwrap().offset.get(), 0x208);
            assert_eq!(relocation.target.unwrap().len, if is_64 { 8 } else { 4 });
            let symbol = image
                .records
                .iter()
                .find(|record| record.name == "Relocation[3:0].Symbol")
                .unwrap();
            assert_eq!(symbol.record, relocation.record);
            assert_eq!(
                symbol.target.unwrap().offset.get(),
                if is_64 { 0x398 } else { 0x390 }
            );
            assert_ne!(symbol.target, relocation.target);
            if mapped {
                let relr = image
                    .records
                    .iter()
                    .find(|record| record.name == "Relr[9:1:1]")
                    .unwrap();
                assert_eq!(
                    relr.record.offset.get(),
                    (super::elf_fixture::RELR + if is_64 { 8 } else { 4 }) as u64
                );
                assert_eq!(
                    relr.target.unwrap().offset.get(),
                    if is_64 { 0x228 } else { 0x224 }
                );
            }
        }
    }

    #[test]
    fn compact_te_seeds_reach_real_relocation_and_debug_records() {
        for seed in super::seeds().into_iter().filter(|seed| {
            seed.name.starts_with("te-")
                || seed.name.starts_with("te32-")
                || seed.name.starts_with("te64-")
        }) {
            if seed.name == "te-stripped-underflow" {
                continue;
            }
            assert!(seed.bytes.len() <= crate::MAX_INPUT_BYTES);
            let mut document = Document::new(MemorySource::new(seed.bytes));
            let image = formats::inspect(&mut document, None).unwrap().unwrap();
            assert!(
                image
                    .records
                    .iter()
                    .any(|record| record.kind == formats::StructureKind::Relocation
                        && record.target.is_some())
            );
            assert!(
                image
                    .records
                    .iter()
                    .any(|record| record.kind == formats::StructureKind::DebugData)
            );
            let entry = formats::VirtualAddress::new(image.entry.unwrap().get() & !1);
            assert_eq!(image.va_to_file(entry).unwrap().get(), 0x110);
        }
    }

    #[test]
    fn generated_parser_seeds_reach_each_symbol_backend() {
        for bytes in [super::symbol_fixture::pe64(), super::elf(), super::macho()] {
            let mut document = Document::new(MemorySource::new(bytes));
            let image = formats::inspect(&mut document, None).unwrap().unwrap();
            let symbols = symbols::inspect(&mut document, &image).unwrap();
            assert!(!symbols.entries.is_empty());
        }
    }

    #[test]
    fn coff_object_seeds_reach_sections_and_long_names() {
        let mut found = 0;
        for seed in super::seeds() {
            if !seed.name.starts_with("coff-object-") {
                continue;
            }
            let mut document = Document::new(MemorySource::new(seed.bytes));
            let image = formats::inspect(&mut document, None).unwrap().unwrap();
            assert_eq!(image.pe_sections()[1].name, ".debug$S_function");
            let symbols = symbols::inspect(&mut document, &image).unwrap();
            assert_eq!(symbols.entries[1].name, "a_long_static_name");
            found += 1;
        }
        assert_eq!(found, 8);
    }

    #[test]
    fn full_program_table_seed_passes_the_default_field_limit() {
        let mut bytes = super::full_elf32_program_table();
        bytes.resize(0x34 + 4096 * 0x20, 0);
        let mut document = Document::new(MemorySource::new(bytes));
        let image = formats::inspect(&mut document, None).unwrap().unwrap();
        assert!(image.fields.len() > formats::MAX_FORMAT_FIELDS);
        assert!(image.fields.len() <= image.format.max_fields());
    }

    #[test]
    fn sectionless_elf_seed_reaches_a_loader_slot() {
        let mut document =
            Document::new(MemorySource::new(super::symbol_fixture::sectionless_elf64()));
        let image = formats::inspect(&mut document, None).unwrap().unwrap();
        let table = symbols::inspect(&mut document, &image).unwrap();
        assert_eq!(table.entries.len(), 2);
        assert_eq!(table.dependencies[0].name, "libfixture.so");
        assert!(matches!(
            table.entries[0].target,
            symbols::SymbolTarget::ImportSlot(_)
        ));
        assert_eq!(
            table.entries[0].target.file_offset(&image).unwrap().get(),
            0x300
        );
    }

    #[test]
    fn aarch64_ilp32_seeds_reach_four_byte_slots_and_separate_records() {
        for seed in super::seeds()
            .into_iter()
            .filter(|seed| seed.name.starts_with("elf32-aarch64-ilp32-imports-"))
        {
            assert!(seed.bytes.len() <= crate::MAX_INPUT_BYTES);
            let mut document = Document::new(MemorySource::new(seed.bytes));
            let image = formats::inspect(&mut document, None).unwrap().unwrap();
            let table = symbols::inspect(&mut document, &image).unwrap();
            assert_eq!(image.machine, formats::Machine::Aarch64);
            assert_eq!(image.bitness, 32);
            assert_eq!(table.dependencies[0].name, "libfixture.so");
            for (name, slot, record, relocation) in [
                (
                    "core_call",
                    0x300,
                    0x1d0,
                    "JUMP_SLOT pointer slot; relocation record FO 00000000000002B0+C",
                ),
                (
                    "core_data",
                    0x2fc,
                    0x1e0,
                    "GLOB_DAT pointer slot; relocation record FO 00000000000002A0+C",
                ),
            ] {
                let row = table.entries.iter().find(|row| row.name == name).unwrap();
                assert_eq!(row.target.file_offset(&image).unwrap().get(), slot);
                assert_eq!(row.record.offset.get(), record);
                assert_eq!(row.record.len, 16);
                assert!(row.detail.contains(relocation));
            }
        }
    }

    #[test]
    fn pe_coff_seeds_distinguish_recoverable_owners_from_overruns() {
        for seed in super::seeds()
            .into_iter()
            .filter(|seed| seed.name.starts_with("pe") && seed.name.contains("-coff-auxiliar"))
        {
            assert!(seed.bytes.len() <= crate::MAX_INPUT_BYTES);
            let partial_overrun = seed.name.ends_with("-partial-overrun");
            let damaged = seed.name.ends_with("-damaged-owners");
            let mut document = Document::new(MemorySource::new(seed.bytes));
            let image = formats::inspect(&mut document, None).unwrap().unwrap();
            let table = symbols::inspect(&mut document, &image).unwrap();
            assert_eq!(table.entries[0].name, ".file");
            let records = table.coff_auxiliaries(0);
            assert_eq!(records.len(), 3);
            assert!(
                records[0]
                    .detail
                    .contains(super::pe_loader::coff_auxiliary::FILE_NAME)
            );
            assert_eq!(records[2].record.offset.get(), 0x936);
            assert_eq!(table.entries[6].name, "later");
            assert_eq!(table.entries.len(), 8);
            assert_eq!(
                table.entries[7].name,
                if partial_overrun {
                    "long_final_symbol"
                } else {
                    "last"
                }
            );
            assert_eq!(
                table.entries[2].name,
                if damaged {
                    "<COFF symbol 6>"
                } else {
                    "function"
                }
            );
            if damaged {
                assert_eq!(table.entries[2].target, symbols::SymbolTarget::Unavailable);
                assert_eq!(table.coff_auxiliaries(2)[0].detail, "Raw auxiliary record");
                assert_eq!(table.entries[6].target, symbols::SymbolTarget::Unavailable);
                assert_eq!(
                    table.entries[7].target.file_offset(&image).unwrap().get(),
                    0x200
                );
            }
        }
    }

    #[test]
    fn seeds_with_invalid_text_reach_an_expanded_symbol_name() {
        for (name, bytes) in [
            ("invalid-text-export-name", 1400),
            (
                "unprintable-long-symbol-name",
                super::UNPRINTABLE_NAME_BYTES,
            ),
        ] {
            let seed = super::seeds()
                .into_iter()
                .find(|seed| seed.name == name)
                .unwrap();
            let mut document = Document::new(MemorySource::new(seed.bytes));
            let image = formats::inspect(&mut document, None).unwrap().unwrap();
            let symbols = symbols::inspect(&mut document, &image).unwrap();
            let expected = r"\xFF".repeat(bytes);
            assert!(expected.len() > symbols::MAX_SYMBOL_NAME_BYTES);
            assert!(symbols.entries.iter().any(|symbol| symbol.name == expected));
        }
        const { assert!(4 * super::UNPRINTABLE_NAME_BYTES > 3 * symbols::MAX_SYMBOL_NAME_BYTES) }
    }
}
