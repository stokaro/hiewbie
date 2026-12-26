//! Independently generated fixtures for Mach-O command and relocation metadata.

use super::*;
use crate::MemorySource;

use crate::macho_fixtures as fixtures;

use fixtures::{
    CONTENT, DATA, ENTRY, RELOCATIONS, SYMBOLS, header_size, object, put32, put64, section_at,
    segment_mapping, segment_size, unix_thread,
};

fn analyze(bytes: Vec<u8>) -> Result<Executable, FormatError> {
    inspect(&mut Document::new(MemorySource::new(bytes)), None).map(Option::unwrap)
}

fn record<'a>(image: &'a Executable, name: &str) -> &'a StructureRecord {
    image
        .records
        .iter()
        .find(|record| record.name == name)
        .unwrap()
}

#[test]
fn macho_names_keep_the_full_stored_span_in_either_width_and_order() {
    for cpu in [7, 0x0100_0007] {
        for big in [false, true] {
            let mut bytes = fixtures::linked_sections(cpu, big);
            let command_name = header_size(cpu) + 8;
            let section_name = section_at(cpu, 0);
            let names = [
                ("Segment[0].Name", command_name, *b"__TEXT\0trailing!"),
                (
                    "Section[1].Name",
                    section_name,
                    *b"\0stored\x1b\x80\xff\0\0\0\0\0\0",
                ),
                (
                    "Section[1].SegmentName",
                    section_name + 16,
                    *b"__TEXT\0section!!",
                ),
            ];
            for (_, offset, raw) in names {
                bytes[offset..offset + raw.len()].copy_from_slice(&raw);
            }
            // The body pointer can fail while these complete header fields survive.
            let offset_word = section_name + if cpu == 7 { 40 } else { 48 };
            put32(&mut bytes, offset_word, u32::MAX, big);
            let image = analyze(bytes).unwrap();
            let row = record(&image, "Section[1] __TEXT,");
            assert!(row.target.is_none());
            for (name, offset, raw) in names {
                let field = image
                    .header_fields()
                    .find(|field| field.name == name)
                    .expect(name);
                assert_eq!(field.value, HeaderFieldValue::Bytes(&raw));
                assert_eq!(
                    field.range,
                    FileRange {
                        offset: FileOffset::new(offset as u64),
                        len: 16
                    }
                );
            }
            let section = image
                .header_fields()
                .find(|field| field.name == "Section[1].Name")
                .unwrap();
            assert_eq!(
                format!("{:X}", section.value),
                "0073746F7265641B80FF000000000000"
            );
        }
    }
}

#[test]
fn inline_macho_metadata_follows_exact_payloads_in_both_widths_and_orders() {
    for cpu in [7, 0x0100_0007] {
        for big in [false, true] {
            let start = (header_size(cpu) + segment_size(cpu)) as u64;
            let image = analyze(fixtures::inline_metadata(cpu, big)).unwrap();
            for (name, relative, size, detail) in [
                ("Command[1] LC_RPATH", 16, 14, "@loader_path/"),
                ("Command[2] LC_LOAD_DYLIB", 56, 12, "current version 2.3.4"),
                (
                    "Command[3] LC_BUILD_VERSION",
                    96,
                    16,
                    "ld 1000.0.2; tool 999 2.1.0",
                ),
                (
                    "Command[4] LC_UUID",
                    120,
                    16,
                    "01234567-89ab-cdef-fedc-ba9876543210",
                ),
                ("Command[5] LC_SOURCE_VERSION", 144, 8, "1234.5.6.7.8"),
                (
                    "Command[6] LC_VERSION_MIN_MACOSX",
                    160,
                    8,
                    "minimum OS 10.15.7",
                ),
                ("Command[7] LC_LOAD_DYLINKER", 180, 3, "dy"),
            ] {
                let row = record(&image, name);
                assert_eq!(row.status, StructureStatus::Interpreted, "{row:?}");
                assert_eq!(
                    row.target,
                    Some(FileRange {
                        offset: FileOffset::new(start + relative),
                        len: size
                    })
                );
                assert!(row.detail.contains(detail), "{row:?}");
            }
            let min = image
                .fields
                .iter()
                .find(|field| field.name == "Command[3].MinimumOS")
                .unwrap();
            assert_eq!(min.value, 0x000d_0001);
            assert_eq!(
                min.range,
                FileRange {
                    offset: FileOffset::new(start + 84),
                    len: 4
                }
            );
            assert!(!image.file_layout().unwrap().inventory_incomplete());
        }
    }
}

#[test]
fn malformed_inline_macho_payloads_keep_other_commands_and_mappings() {
    let cpu = 0x0100_0007;
    let start = header_size(cpu) + segment_size(cpu);
    let mut data = fixtures::inline_metadata(cpu, false);
    put32(&mut data, start + 8, 8, false);
    data[start + 56..start + 72].fill(b'x');
    put32(&mut data, start + 92, u32::MAX, false);
    let image = analyze(data).unwrap();
    for (name, reason) in [
        ("Command[1] LC_RPATH", "outside its load command"),
        ("Command[2] LC_LOAD_DYLIB", "unterminated"),
        ("Command[3] LC_BUILD_VERSION", "tool table does not fit"),
    ] {
        let row = record(&image, name);
        assert_eq!(row.status, StructureStatus::Unsupported);
        assert!(row.detail.contains(reason), "{row:?}");
        assert_eq!(row.target, None);
        assert!(row.record.len >= 32);
    }
    assert_eq!(
        record(&image, "Command[4] LC_UUID").status,
        StructureStatus::Interpreted
    );
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x4010)),
        Ok(FileOffset::new(16))
    );
    assert!(!image.file_layout().unwrap().inventory_incomplete());
}

#[test]
fn macho_dylib_use_flags_and_named_inline_variants_keep_their_payload_spans() {
    let cpu = 7;
    let start = header_size(cpu) + segment_size(cpu);
    let original = fixtures::inline_metadata(cpu, true);
    for (kind, name) in [(0xc, "LC_LOAD_DYLIB"), (0x8000_0018, "LC_LOAD_WEAK_DYLIB")] {
        let mut bytes = original.clone();
        for (relative, value) in [(32, kind), (40, 28), (44, 0x1a74_1800), (56, 9)] {
            put32(&mut bytes, start + relative, value, true);
        }
        bytes[start + 60..start + 72].copy_from_slice(b"@rpath/libD\0");
        let image = analyze(bytes).unwrap();
        let library = record(&image, &format!("Command[2] {name}"));
        assert!(library.detail.contains("use flags 0x9"), "{library:?}");
        assert_eq!(library.target.unwrap().offset.get(), (start + 60) as u64);
        let flags = image
            .fields
            .iter()
            .find(|field| field.name == "Command[2].UseFlags")
            .unwrap();
        assert_eq!(flags.range.offset.get(), (start + 56) as u64);
        assert_eq!(flags.value, 9);
    }
    for (kind, name) in [
        (0xd, "LC_ID_DYLIB"),
        (0x8000_001f, "LC_REEXPORT_DYLIB"),
        (0x20, "LC_LAZY_LOAD_DYLIB"),
        (0x8000_0023, "LC_LOAD_UPWARD_DYLIB"),
        (0xf, "LC_ID_DYLINKER"),
        (0x12, "LC_SUB_FRAMEWORK"),
        (0x13, "LC_SUB_UMBRELLA"),
        (0x14, "LC_SUB_CLIENT"),
        (0x15, "LC_SUB_LIBRARY"),
        (0x27, "LC_DYLD_ENVIRONMENT"),
        (0x25, "LC_VERSION_MIN_IPHONEOS"),
        (0x2f, "LC_VERSION_MIN_TVOS"),
        (0x30, "LC_VERSION_MIN_WATCHOS"),
    ] {
        let (ordinal, relative, target) = match kind {
            0xd | 0x8000_001f | 0x20 | 0x8000_0023 => (2, 32, 56),
            0x25 | 0x2f | 0x30 => (6, 152, 160),
            _ => (7, 168, 180),
        };
        let mut bytes = original.clone();
        put32(&mut bytes, start + relative, kind, true);
        let image = analyze(bytes).unwrap();
        let row = record(&image, &format!("Command[{ordinal}] {name}"));
        assert_eq!(row.status, StructureStatus::Interpreted);
        assert_eq!(row.target.unwrap().offset.get(), (start + target) as u64);
    }
}

#[test]
fn damaged_linked_sections_preserve_raw_fields_siblings_segments_and_entry() {
    for cpu in [7, 0x0100_0007] {
        let wide = cpu != 7;
        for big in [false, true] {
            let original = fixtures::linked_sections(cpu, big);
            let section = section_at(cpu, 0);
            let file_field = section + if wide { 48 } else { 40 };
            let checked = analyze(original.clone()).unwrap();
            assert_eq!(
                record(&checked, "Section[1] __TEXT,__text")
                    .target
                    .unwrap()
                    .offset
                    .get(),
                0x500
            );
            assert!(!checked.file_layout().unwrap().inventory_incomplete());

            let mut cases = Vec::new();
            for offset in [u32::MAX, 0x680, 0x504] {
                let mut bytes = original.clone();
                put32(&mut bytes, file_field, offset, big);
                cases.push(bytes);
            }
            for address in [
                0x3000,
                if wide {
                    u64::MAX - 1
                } else {
                    u64::from(u32::MAX) - 1
                },
            ] {
                let mut bytes = original.clone();
                if wide {
                    put64(&mut bytes, section + 32, address, big);
                } else {
                    put32(&mut bytes, section + 32, address as u32, big);
                }
                cases.push(bytes);
            }
            for bytes in cases {
                let mut document = Document::new(MemorySource::new(bytes.clone()));
                let image = inspect(&mut document, None).unwrap().unwrap();
                let damaged = record(&image, "Section[1] __TEXT,__text");
                assert_eq!(damaged.status, StructureStatus::Unsupported);
                assert_eq!(damaged.target, None);
                assert_eq!(damaged.record.offset.get(), section as u64);
                assert_eq!(damaged.record.len, fixtures::section_size(cpu) as u64);
                assert!(
                    damaged.detail.contains("section target unavailable"),
                    "{damaged:?}"
                );
                let field = image
                    .fields
                    .iter()
                    .find(|field| field.name == "Section[1].FileOffset")
                    .unwrap();
                assert_eq!(field.range.offset.get(), file_field as u64);
                assert_eq!(field.range.len, 4);
                assert!(image.file_layout().unwrap().inventory_incomplete());
                assert_eq!(image.entry, Some(VirtualAddress::new(0x1500)));
                assert_eq!(
                    image.va_to_file(VirtualAddress::new(0x1500)),
                    Ok(FileOffset::new(0x500))
                );
                assert_eq!(
                    image.va_to_file(VirtualAddress::new(0x3000)),
                    Ok(FileOffset::new(0x680))
                );
                assert_eq!(
                    record(&image, "Section[2] __TEXT,__peer")
                        .target
                        .unwrap()
                        .offset
                        .get(),
                    0x508
                );
                assert_eq!(image.regions.len(), 2);
                assert_eq!(document.source().as_slice(), &bytes);
                assert!(!document.is_dirty());
            }
        }
    }
}

#[test]
fn damaged_linked_section_is_excluded_from_patch_and_scattered_targets() {
    for big in [false, true] {
        let cpu = 7;
        let mut bytes = fixtures::linked_sections(cpu, big);
        let invalid = section_at(cpu, 0);
        put32(&mut bytes, invalid + 40, u32::MAX, big);
        for (index, table) in [(0, 0x740), (1, 0x748)] {
            let at = section_at(cpu, index);
            put32(&mut bytes, at + 48, table as u32, big);
            put32(&mut bytes, at + 52, 1, big);
            put32(&mut bytes, table, 0xa000_0000, big);
            put32(&mut bytes, table + 4, 0x1500, big);
        }
        let image = analyze(bytes).unwrap();
        let rejected = record(&image, "Section[1].Relocation[0]");
        assert_eq!(rejected.status, StructureStatus::Unsupported);
        assert_eq!(rejected.target, None);
        assert!(
            rejected
                .detail
                .contains("owning section geometry is invalid")
        );
        let kept = record(&image, "Section[2].Relocation[0]");
        assert_eq!(kept.target.unwrap().offset.get(), 0x508);
        for name in [
            "Section[1].Relocation[0].Reference",
            "Section[2].Relocation[0].Reference",
        ] {
            let reference = record(&image, name);
            assert_eq!(reference.target, None);
            assert!(reference.detail.contains("no matching section"));
        }
        assert!(image.pointer_relocations_incomplete);
    }
}

#[test]
fn malformed_linked_section_table_preserves_segments_and_only_checked_ordinals() {
    for cpu in [7, 0x0100_0007] {
        for big in [false, true] {
            let bytes = fixtures::linked_section_table_mismatch(cpu, big);
            let image = analyze(bytes.clone()).unwrap();
            let raw = record(&image, "Command[2].Sections");
            let section_size = fixtures::section_size(cpu);
            let expected_offset = section_at(cpu, 2) + 24 + segment_size(cpu);
            assert_eq!(raw.status, StructureStatus::Unsupported);
            assert_eq!(raw.target, None);
            assert_eq!(raw.record.offset.get(), expected_offset as u64);
            assert_eq!(raw.record.len, section_size as u64);
            assert_eq!(
                bytes[expected_offset..expected_offset + section_size],
                vec![0xa5; section_size]
            );
            assert!(
                raw.detail
                    .contains("section count does not match command size")
            );
            assert!(image.file_layout().unwrap().inventory_incomplete());
            assert!(image.pointer_relocations_incomplete);

            assert_eq!(image.entry, Some(VirtualAddress::new(0x1500)));
            for (address, offset) in [(0x1500, 0x500), (0x3000, 0x680), (0x4000, 0x6c0)] {
                assert_eq!(
                    image.va_to_file(VirtualAddress::new(address)),
                    Ok(FileOffset::new(offset))
                );
            }
            assert_eq!(
                record(&image, "Section[2] __TEXT,__peer")
                    .target
                    .unwrap()
                    .offset
                    .get(),
                0x508
            );
            let later = record(&image, "Command[3].Section[1] __MORE,__late");
            assert_eq!(later.target.unwrap().offset.get(), 0x6c0);
            let prefix = "Command[3].Section[1].Relocation";
            let known = record(&image, &format!("{prefix}[0].Reference"));
            assert_eq!(
                known.target.unwrap().offset.get(),
                section_at(cpu, 1) as u64
            );
            let unknown = record(&image, &format!("{prefix}[1].Reference"));
            assert_eq!(unknown.target, None);
            assert!(unknown.detail.contains("section ordinal is unavailable"));
            let external = record(&image, &format!("{prefix}[2].Reference"));
            assert_eq!(external.target.unwrap().offset.get(), 0x740);
            assert_eq!(external.status, StructureStatus::Unsupported);
            assert!(external.detail.contains("n_sect=3 (ordinal unavailable"));
            assert_eq!(
                record(&image, &format!("{prefix}[1]"))
                    .target
                    .unwrap()
                    .offset
                    .get(),
                0x6c4
            );
            if cpu == 7 {
                let unchecked = record(&image, &format!("{prefix}[3].Reference"));
                assert_eq!(unchecked.target, None);
                assert!(unchecked.detail.contains("unavailable section table"));
                let backed = record(&image, &format!("{prefix}[4].Reference"));
                assert_eq!(backed.target, Some(later.record));
                assert!(backed.detail.contains("Command[3].Section[1]"));
            }
        }
    }
}

#[test]
fn old_thread_entries_use_declared_cpu_word_order_and_exact_layout() {
    for (cpu, expected_machine, pc_offset) in [
        (7, Machine::X86, 40),
        (0x0100_0007, Machine::X86_64, 128),
        (12, Machine::Arm, 60),
        (0x0100_000c, Machine::Aarch64, 256),
        (6, Machine::Other(6), 68),
        (14, Machine::Other(14), 4),
        (18, Machine::Other(18), 0),
        (0x0100_0012, Machine::Other(0x0100_0012), 0),
    ] {
        for big in [false, true] {
            let image = analyze(unix_thread(cpu, big, false)).unwrap();
            assert_eq!(image.machine, expected_machine);
            assert_eq!(image.endian, if big { Endian::Big } else { Endian::Little });
            assert_eq!(image.entry, Some(VirtualAddress::new(0x1500)));
            assert_eq!(
                image.va_to_file(image.entry.unwrap()),
                Ok(FileOffset::new(ENTRY as u64))
            );
            let command = record(&image, "Command[1] LC_UNIXTHREAD");
            assert_eq!(command.status, StructureStatus::Interpreted);
            assert_eq!(command.target.unwrap().offset.get(), ENTRY as u64);
            let pc = image
                .fields
                .iter()
                .find(|field| field.name == "Command[1].Thread[0].PC")
                .unwrap();
            assert_eq!(
                pc.range.offset.get(),
                (header_size(cpu) + segment_size(cpu) + 16 + pc_offset) as u64
            );
            assert_eq!(pc.range.len, if cpu & 0x0100_0000 != 0 { 8 } else { 4 });
        }
    }
}

#[test]
fn arm_cpsr_supplies_execution_state_without_rewriting_pc_or_machine() {
    for big in [false, true] {
        for (thumb, expected) in [(false, EntryMode::Arm), (true, EntryMode::Thumb)] {
            let mut bytes = unix_thread(12, big, thumb);
            let thread = header_size(12) + segment_size(12);
            // ARM_THREAD_STATE32 is also explicitly assigned flavor 9.
            put32(&mut bytes, thread + 8, 9, big);
            let image = analyze(bytes).unwrap();
            assert_eq!(image.machine, Machine::Arm);
            assert_eq!(image.entry, Some(VirtualAddress::new(0x1500)));
            assert_eq!(image.entry_mode, Some(expected));
            assert!(
                record(&image, "Command[1] LC_UNIXTHREAD")
                    .detail
                    .contains("CPSR")
            );
        }
    }
}

#[test]
fn misaligned_thread_pc_is_visible_but_never_normalized_into_another_entry() {
    use crate::{Command, Editor};
    for (thumb, pc) in [(false, 0x1501), (false, 0x1502), (true, 0x1501)] {
        let mut bytes = unix_thread(12, false, thumb);
        let field = header_size(12) + segment_size(12) + 16 + 60;
        put32(&mut bytes, field, pc, false);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        editor.dispatch(Command::Goto(FileOffset::new(40))).unwrap();
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        assert_eq!(image.machine, Machine::Arm);
        assert_eq!(image.entry.unwrap().get(), u64::from(pc));
        assert_eq!(
            image.entry_mode,
            Some(if thumb {
                EntryMode::Thumb
            } else {
                EntryMode::Arm
            })
        );
        assert_eq!(record(image, "Command[1] LC_UNIXTHREAD").target, None);
        let context = editor.decode_context();
        assert!(
            editor
                .dispatch(Command::GotoEntry)
                .unwrap_err()
                .to_string()
                .contains("misaligned")
        );
        assert_eq!(editor.cursor().get(), 40);
        assert_eq!(editor.decode_context(), context);
        assert_eq!(editor.document().source().as_slice(), bytes);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn main_entries_and_old_thread_entries_share_exact_file_navigation() {
    for cpu in [7, 0x0100_0007, 12, 0x0100_000c] {
        for big in [false, true] {
            let image = analyze(fixtures::main_entry(cpu, big)).unwrap();
            assert_eq!(image.entry, Some(VirtualAddress::new(0x1500)));
            assert_eq!(
                record(&image, "Command[1] LC_MAIN")
                    .target
                    .unwrap()
                    .offset
                    .get(),
                ENTRY as u64
            );
        }
    }
}

#[test]
fn core_thread_contexts_and_unknown_flavors_do_not_invent_process_entries() {
    let cpu = 0x0100_000c;
    let at = header_size(cpu) + segment_size(cpu);
    let mut bytes = unix_thread(cpu, false, false);
    put32(&mut bytes, 12, 4, false);
    put32(&mut bytes, at, 4, false);
    let image = analyze(bytes).unwrap();
    assert_eq!(image.entry, None);
    assert_eq!(
        record(&image, "Command[1] LC_THREAD")
            .target
            .unwrap()
            .offset
            .get(),
        ENTRY as u64
    );

    let mut bytes = unix_thread(cpu, false, false);
    put32(&mut bytes, at + 8, 0x1234, false);
    let image = analyze(bytes).unwrap();
    assert_eq!(image.entry, None);
    assert_eq!(
        record(&image, "Command[1] LC_UNIXTHREAD").status,
        StructureStatus::Unsupported
    );
    assert!(image.notes.iter().any(|note| note.contains("flavor 4660")));
}

#[test]
fn malformed_thread_counts_and_command_sizes_are_bounded() {
    for cpu in [7, 0x0100_0007, 12, 0x0100_000c] {
        for big in [false, true] {
            let at = header_size(cpu) + segment_size(cpu);
            let original = unix_thread(cpu, big, false);
            let expected = analyze(original.clone()).unwrap();
            let span = record(&expected, "Command[1] LC_UNIXTHREAD").record;
            for count in [0, 1, u32::MAX] {
                let mut bytes = original.clone();
                put32(&mut bytes, at + 12, count, big);
                let image = analyze(bytes).unwrap();
                let thread = record(&image, "Command[1] LC_UNIXTHREAD");
                assert_eq!(thread.record, span);
                assert_eq!(thread.status, StructureStatus::Unsupported);
                assert_eq!(thread.target, None);
                assert!(thread.detail.contains("thread-state count"));
                assert_eq!(image.entry, None);
                assert_eq!(image.regions, expected.regions);
                assert!(
                    !image
                        .fields
                        .iter()
                        .any(|field| field.name.contains(".Thread["))
                );
            }
            let mut bytes = original;
            put32(&mut bytes, at + 4, 7, big);
            assert!(matches!(analyze(bytes), Err(FormatError::Invalid { .. })));
        }
    }
}

#[test]
fn malformed_thread_metadata_keeps_the_main_entry_and_the_next_thread() {
    for (cpu, big, thread_size) in [(7, false, 80), (0x0100_0007, true, 184)] {
        let (mut bytes, bad_at) = fixtures::malformed_thread_with_main(cpu, big);
        let good = unix_thread(cpu, big, false);
        let start = header_size(cpu) + segment_size(cpu);
        let mut thread = good[start..start + thread_size].to_vec();
        put32(&mut thread, 0, 4, big);
        fixtures::append_command(&mut bytes, cpu, big, &thread);
        let image = analyze(bytes).unwrap();
        assert_eq!(image.entry, Some(VirtualAddress::new(0x1500)));
        let entry_span = Some(FileRange {
            offset: FileOffset::new(ENTRY as u64),
            len: 1,
        });
        assert_eq!(record(&image, "Command[1] LC_MAIN").target, entry_span);
        let bad = record(&image, "Command[2] LC_THREAD");
        assert_eq!(
            bad.record,
            FileRange {
                offset: FileOffset::new(bad_at as u64),
                len: 24
            }
        );
        assert_eq!(bad.status, StructureStatus::Unsupported);
        assert_eq!(bad.target, None);
        assert!(bad.detail.contains("thread-state count"));
        assert_eq!(record(&image, "Command[3] LC_THREAD").target, entry_span);
        assert!(
            !image
                .notes
                .iter()
                .any(|note| note.contains("thread flavor 32767"))
        );
        assert!(
            !image
                .fields
                .iter()
                .any(|field| field.name.starts_with("Command[2].Thread"))
        );
    }
}

#[test]
fn unavailable_main_does_not_guess_an_entry_from_a_thread_or_a_neighboring_segment() {
    for (cpu, big) in [(7, true), (0x0100_0007, false)] {
        let mut bytes = unix_thread(cpu, big, false);
        segment_mapping(&mut bytes, cpu, big, 0x1000, 0x600, 0, 0x600, 0);
        let template = fixtures::main_entry(cpu, big);
        let start = header_size(cpu) + segment_size(cpu);
        let other_segment = header_size(cpu);
        let mut data = template.clone();
        segment_mapping(&mut data, cpu, big, 0x1600, 0x200, 0x600, 0x200, 0);
        data[other_segment + 8..other_segment + 14].copy_from_slice(b"__DATA");
        fixtures::append_command(&mut bytes, cpu, big, &data[other_segment..start]);
        let main_at = fixtures::append_command(&mut bytes, cpu, big, &template[start..start + 24]);
        put64(&mut bytes, main_at + 8, 0x610, big);
        let image = analyze(bytes).unwrap();
        assert_eq!(
            image.va_to_file(VirtualAddress::new(0x1610)),
            Ok(FileOffset::new(0x610))
        );
        let main = record(&image, "Command[3] LC_MAIN");
        assert_eq!(main.status, StructureStatus::Unsupported);
        assert_eq!(main.target, None);
        assert!(main.detail.contains("outside stored __TEXT"));
        assert_eq!(image.entry, None);
        assert_eq!(
            record(&image, "Command[1] LC_UNIXTHREAD")
                .target
                .unwrap()
                .offset
                .get(),
            ENTRY as u64
        );

        let mut bytes = unix_thread(cpu, big, false);
        let mut short = [0; 16];
        put32(&mut short, 0, 0x8000_0028, big);
        put32(&mut short, 4, 16, big);
        let at = fixtures::append_command(&mut bytes, cpu, big, &short);
        let image = analyze(bytes).unwrap();
        let main = record(&image, "Command[2] LC_MAIN");
        assert_eq!(
            main.record,
            FileRange {
                offset: FileOffset::new(at as u64),
                len: 16
            }
        );
        assert_eq!(main.status, StructureStatus::Unsupported);
        assert_eq!(main.target, None);
        assert!(main.detail.contains("wrong size"));
        assert_eq!(image.entry, None);
        assert!(record(&image, "Command[1] LC_UNIXTHREAD").target.is_some());
    }
}

#[test]
fn duplicate_process_entry_commands_keep_raw_records_and_other_mappings() {
    for (cpu, big, thread_size) in [(12, false, 84), (0x0100_000c, true, 288)] {
        let start = header_size(cpu) + segment_size(cpu);
        for (original, size, label) in [
            (unix_thread(cpu, big, false), thread_size, "LC_UNIXTHREAD"),
            (fixtures::main_entry(cpu, big), 24, "LC_MAIN"),
        ] {
            let mut duplicate = original.clone();
            fixtures::append_command(&mut duplicate, cpu, big, &original[start..start + size]);
            let image = analyze(duplicate).unwrap();
            for index in 1..=2 {
                let row = record(&image, &format!("Command[{index}] {label}"));
                assert_eq!(row.status, StructureStatus::Unsupported);
                assert_eq!(row.target, None);
                assert!(row.detail.contains("duplicated"));
            }
            assert_eq!(image.entry, None);
            assert_eq!(
                image.va_to_file(VirtualAddress::new(0x1500)),
                Ok(FileOffset::new(ENTRY as u64))
            );
        }
    }
}

#[test]
fn every_load_command_retains_bounded_raw_span_and_explicit_status() {
    let cpu = 0x0100_0007;
    let at = header_size(cpu) + segment_size(cpu);
    let mut bytes = fixtures::main_entry(cpu, true);
    put32(&mut bytes, at, 0x8123_4567, true);
    let image = analyze(bytes).unwrap();
    let commands = image
        .records
        .iter()
        .filter(|row| row.kind == StructureKind::LoadCommand)
        .collect::<Vec<_>>();
    assert_eq!(commands.len(), 2);
    assert_eq!(commands[0].status, StructureStatus::Interpreted);
    assert_eq!(commands[1].status, StructureStatus::Unsupported);
    assert_eq!(
        commands[1].record,
        FileRange {
            offset: FileOffset::new(at as u64),
            len: 24
        }
    );
    assert_eq!(commands[1].target, None);
    assert!(commands[1].detail.contains("Required-by-dyld"));
}

#[test]
fn high_vm_backing_is_a_suffix_with_no_file_offset_for_zero_fill() {
    for (cpu, pc_offset) in [(7, 40), (0x0100_0007, 128), (12, 60), (0x0100_000c, 256)] {
        for big in [false, true] {
            let mut bytes = unix_thread(cpu, big, false);
            segment_mapping(&mut bytes, cpu, big, 0x1000, 0x300, 0x400, 0x100, 1);
            let pc = header_size(cpu) + segment_size(cpu) + 16 + pc_offset;
            if cpu & 0x0100_0000 != 0 {
                put64(&mut bytes, pc, 0x1208, big);
            } else {
                put32(&mut bytes, pc, 0x1208, big);
            }
            let image = analyze(bytes).unwrap();
            for address in [0x1000, 0x11ff] {
                assert_eq!(
                    image.va_to_file(VirtualAddress::new(address)),
                    Err(AddressError::ZeroFill)
                );
            }
            assert_eq!(
                image.va_to_file(VirtualAddress::new(0x1200)),
                Ok(FileOffset::new(0x400))
            );
            assert_eq!(
                image.va_to_file(VirtualAddress::new(0x12ff)),
                Ok(FileOffset::new(0x4ff))
            );
            assert_eq!(
                image.va_to_file(VirtualAddress::new(0x1300)),
                Err(AddressError::Unmapped)
            );
            assert_eq!(
                image.file_to_va(FileOffset::new(0x400)),
                Ok(VirtualAddress::new(0x1200))
            );
            assert_eq!(
                image.va_to_file(image.entry.unwrap()),
                Ok(FileOffset::new(0x408))
            );
        }
    }
}

#[test]
fn empty_high_vm_backing_and_invalid_segment_extent_are_distinguished() {
    let cpu = 0x0100_0007;
    let mut bytes = unix_thread(cpu, false, false);
    segment_mapping(&mut bytes, cpu, false, 0x1000, 0x1000, 0x400, 0, 1);
    let image = analyze(bytes).unwrap();
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x1500)),
        Err(AddressError::ZeroFill)
    );
    assert_eq!(record(&image, "Command[1] LC_UNIXTHREAD").target, None);
    let mut bytes = unix_thread(cpu, false, false);
    segment_mapping(&mut bytes, cpu, false, 0x1000, 0x100, 0x400, 0x101, 1);
    let image = analyze(bytes).unwrap();
    let segment = record(&image, "Command[0] LC_SEGMENT_64");
    assert_eq!(segment.status, StructureStatus::Unsupported);
    assert_eq!(segment.target, None);
    assert!(image.regions.is_empty());
    assert_eq!(record(&image, "Command[1] LC_UNIXTHREAD").target, None);
}

#[test]
fn malformed_segment_retains_checked_fields_and_independent_mappings() {
    for cpu in [7, 0x0100_0007] {
        let kind = if cpu == 7 {
            "LC_SEGMENT"
        } else {
            "LC_SEGMENT_64"
        };
        let narrow = cpu == 7;
        let address_limit = if narrow {
            u64::from(u32::MAX)
        } else {
            u64::MAX
        };
        let file_size_field = if narrow { 36 } else { 48 };
        for big in [false, true] {
            for (address, offset, stored, damaged_text, keep_text_mapping) in [
                (0x3000, 0x900, 0x101, false, true),
                (0x1500, 0x900, 0x101, false, false),
                (0x3000, ENTRY as u64, 0x101, false, false),
                (0x3000, 0x900, 0x101, true, true),
                (0x3000, 0xb00, 0x100, false, true),
                (address_limit - 0x7f, 0x900, 0x100, false, true),
            ] {
                let (mut bytes, damaged) =
                    fixtures::malformed_segment_with_main(cpu, big, address, offset);
                if damaged_text {
                    bytes[damaged + 8..damaged + 14].copy_from_slice(b"__TEXT");
                }
                if narrow {
                    put32(&mut bytes, damaged + file_size_field, stored as u32, big);
                } else {
                    put64(&mut bytes, damaged + file_size_field, stored, big);
                }
                let mut editor = crate::Editor::new(Document::new(MemorySource::new(bytes)), false);
                editor.refresh_analysis();
                let image = editor.executable().expect("bounded invalid segment");
                let name = format!("Command[2] {kind}");
                let row = record(image, &name);
                assert_eq!(row.status, StructureStatus::Unsupported);
                assert_eq!(row.record.offset.get(), damaged as u64);
                assert_eq!(row.record.len, segment_size(cpu) as u64);
                assert_eq!(row.target, None);
                let width = if narrow { 4 } else { 8 };
                let file_size = image
                    .fields
                    .iter()
                    .find(|f| f.name == "Segment[2].FileSize")
                    .unwrap();
                assert_eq!(
                    file_size.range.offset.get(),
                    (damaged + file_size_field) as u64
                );
                assert_eq!(file_size.range.len, width);
                assert_eq!(file_size.value, stored);
                assert_eq!(
                    image.entry.map(VirtualAddress::get),
                    (keep_text_mapping && !damaged_text).then_some(0x1500)
                );
                assert_eq!(
                    image.va_to_file(VirtualAddress::new(0x1500)),
                    if keep_text_mapping {
                        Ok(FileOffset::new(ENTRY as u64))
                    } else {
                        Err(AddressError::Unmapped)
                    }
                );
                let layout = image.file_layout().unwrap();
                assert!(layout.inventory_incomplete());
                assert!(!layout.ranges().iter().any(|row| matches!(
                    row,
                    ImageRange::File {
                        kind: FileRangeKind::UnclaimedTail,
                        ..
                    }
                )));
                let selection = image
                    .structure_ref(
                        image
                            .records
                            .iter()
                            .position(|row| row.name == name)
                            .unwrap(),
                    )
                    .unwrap();
                editor
                    .dispatch(crate::Command::Goto(FileOffset::new(11)))
                    .unwrap();
                let history = editor.navigation_order();
                assert!(
                    editor
                        .dispatch(crate::Command::GotoStructure(selection))
                        .is_err()
                );
                assert_eq!(editor.cursor(), FileOffset::new(11));
                assert_eq!(editor.navigation_order(), history);
                editor
                    .dispatch(crate::Command::GotoStructureRecord(selection))
                    .unwrap();
                assert_eq!(editor.cursor().get(), damaged as u64);
                assert!(!editor.document().is_dirty());
            }
        }
    }
}

#[test]
fn macho_entry_and_thread_targets_require_a_unique_file_mapping() {
    for cpu in [7, 0x0100_0007] {
        let kind = if cpu == 7 {
            "LC_SEGMENT"
        } else {
            "LC_SEGMENT_64"
        };
        for big in [false, true] {
            let (mut main, second) =
                fixtures::malformed_segment_with_main(cpu, big, 0x3000, ENTRY as u64);
            // Correct the size. Its valid file range aliases __TEXT under another VA.
            if cpu == 7 {
                put32(&mut main, second + 36, 0x100, big);
            } else {
                put64(&mut main, second + 48, 0x100, big);
            }
            let mut thread = unix_thread(cpu, big, false);
            fixtures::append_command(
                &mut thread,
                cpu,
                big,
                &main[second..second + segment_size(cpu)],
            );
            for (bytes, entry_command, expected_entry) in [
                (main, "Command[1] LC_MAIN", None),
                (thread, "Command[1] LC_UNIXTHREAD", Some(0x1500)),
            ] {
                let mut editor = crate::Editor::new(Document::new(MemorySource::new(bytes)), false);
                editor.refresh_analysis();
                let image = editor.executable().unwrap();
                assert_eq!(
                    image.va_to_file(VirtualAddress::new(0x1500)),
                    Ok(FileOffset::new(ENTRY as u64))
                );
                assert_eq!(
                    image.file_to_va(FileOffset::new(ENTRY as u64)),
                    Err(AddressError::Ambiguous)
                );
                assert_eq!(image.entry.map(VirtualAddress::get), expected_entry);
                assert_eq!(record(image, entry_command).target, None);
                assert_eq!(
                    record(image, &format!("Command[2] {kind}")).status,
                    StructureStatus::Interpreted
                );
                editor
                    .dispatch(crate::Command::Goto(FileOffset::new(13)))
                    .unwrap();
                let history = editor.navigation_order();
                assert!(editor.dispatch(crate::Command::GotoEntry).is_err());
                assert_eq!(editor.cursor(), FileOffset::new(13));
                assert_eq!(editor.navigation_order(), history);
            }
        }
    }
}

#[test]
fn section_fields_and_object_targets_use_declared_section_file_layout() {
    for cpu in [7, 0x0100_0007] {
        for big in [false, true] {
            let mut bytes = object(cpu, big, &[]);
            let at = section_at(cpu, 0);
            let tail = if cpu & 0x0100_0000 != 0 { 48 } else { 40 };
            put32(&mut bytes, at + tail, (CONTENT + 4) as u32, big);
            let image = analyze(bytes).unwrap();
            let section = record(&image, "Section[1] __TEXT,__text");
            assert_eq!(section.record.offset.get(), at as u64);
            assert_eq!(section.target.unwrap().offset.get(), (CONTENT + 4) as u64);
            assert_eq!(
                image.va_to_file(VirtualAddress::new(0x1000)),
                Ok(FileOffset::new((CONTENT + 4) as u64))
            );
            assert_eq!(
                image.file_to_va(FileOffset::new((CONTENT + 4) as u64)),
                Ok(VirtualAddress::new(0x1000))
            );
            assert!(section.detail.contains("S_REGULAR"));
            assert!(section.detail.contains("instructions"));
            let flags = image
                .fields
                .iter()
                .find(|field| field.name == "Section[1].Flags")
                .unwrap();
            assert_eq!(flags.value, 0x8000_0400);
            assert_eq!(flags.range.offset.get(), (at + tail + 16) as u64);
        }
    }
}

#[test]
fn zero_fill_sections_and_mismatched_optional_backing_have_no_target() {
    let cpu = 0x0100_0007;
    let mut bytes = object(cpu, false, &[]);
    let at = section_at(cpu, 1);
    put32(&mut bytes, at + 64, 1, false);
    put32(&mut bytes, at + 48, u32::MAX, false);
    let image = analyze(bytes).unwrap();
    assert_eq!(record(&image, "Section[2] __DATA,__data").target, None);
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x1100)),
        Err(AddressError::ZeroFill)
    );

    let mut bytes = object(cpu, false, &[]);
    put32(&mut bytes, 12, 2, false);
    put32(
        &mut bytes,
        section_at(cpu, 0) + 48,
        (CONTENT + 4) as u32,
        false,
    );
    let image = analyze(bytes).unwrap();
    let row = record(&image, "Section[1] __TEXT,__text");
    assert_eq!(row.status, StructureStatus::Unsupported);
    assert_eq!(row.target, None);
    assert!(row.detail.contains("mappings disagree"));
}

#[test]
fn malformed_object_section_preserves_exact_independent_section_backing() {
    for cpu in [7, 0x0100_0007] {
        let wide = cpu != 7;
        for big in [false, true] {
            let at = section_at(cpu, 0);
            let tail = if wide { 48 } else { 40 };
            let mut cases = Vec::new();

            let mut stored = object(cpu, big, &[]);
            put32(&mut stored, at + tail, u32::MAX, big);
            cases.push(stored);

            let mut zero_fill = object(cpu, big, &[]);
            put32(&mut zero_fill, at + tail + 16, 1, big);
            if wide {
                put64(&mut zero_fill, at + 32, 0x1_0000_0000, big);
            } else {
                put32(&mut zero_fill, at + 32, u32::MAX, big);
            }
            cases.push(zero_fill);

            for bytes in cases {
                let image = analyze(bytes).unwrap();
                let damaged = record(&image, "Section[1] __TEXT,__text");
                assert_eq!(damaged.status, StructureStatus::Unsupported);
                assert_eq!(damaged.target, None);
                assert_eq!(damaged.record.offset, FileOffset::new(at as u64));
                assert_eq!(damaged.record.len, fixtures::section_size(cpu) as u64);
                let sibling = record(&image, "Section[2] __DATA,__data");
                assert_eq!(sibling.target.unwrap().offset.get(), fixtures::DATA as u64);
                assert_eq!(
                    image.va_to_file(VirtualAddress::new(0x1100)),
                    Ok(FileOffset::new(fixtures::DATA as u64))
                );
                assert_eq!(
                    image.va_to_file(VirtualAddress::new(0x1000)),
                    Err(AddressError::Unmapped)
                );
                assert_eq!(image.regions.len(), 1);
                assert!(image.file_layout().unwrap().inventory_incomplete());
                assert!(image.pointer_relocations_incomplete);
            }
        }
    }
}

#[test]
fn malformed_object_section_table_keeps_independent_section_maps_without_using_segment_bytes() {
    for cpu in [7, 0x0100_0007] {
        for big in [false, true] {
            let mut bytes = fixtures::linked_section_table_mismatch(cpu, big);
            put32(&mut bytes, 12, 1, big);
            let segment = section_at(cpu, 2) + 24;
            put32(&mut bytes, segment + if cpu == 7 { 48 } else { 64 }, 0, big);
            let image = analyze(bytes).unwrap();
            let raw = record(&image, "Command[2].Sections");
            assert_eq!(raw.status, StructureStatus::Unsupported);
            assert_eq!(raw.target, None);
            assert!(raw.detail.contains("section-based mappings unavailable"));
            assert_eq!(
                image.va_to_file(VirtualAddress::new(0x3000)),
                Err(AddressError::Unmapped)
            );
            assert_eq!(
                image.va_to_file(VirtualAddress::new(0x1500)),
                Ok(FileOffset::new(0x500))
            );
            assert_eq!(
                image.va_to_file(VirtualAddress::new(0x4000)),
                Ok(FileOffset::new(0x6c0))
            );
            let prefix = "Command[3].Section[1].Relocation";
            let unknown = record(&image, &format!("{prefix}[1].Reference"));
            assert_eq!(unknown.target, None);
            assert!(unknown.detail.contains("section ordinal is unavailable"));
        }
    }
}

#[test]
fn malformed_object_section_conflicts_remove_virtual_mapping_but_keep_physical_records() {
    let cpu = 7;
    let mut bytes = object(cpu, false, &[]);
    let at = section_at(cpu, 0);
    put32(&mut bytes, at + 32, 0x10c0, false);
    put32(&mut bytes, at + 40, u32::MAX, false);
    let image = analyze(bytes).unwrap();
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x1100)),
        Err(AddressError::Unmapped)
    );
    assert_eq!(
        record(&image, "Section[2] __DATA,__data")
            .target
            .unwrap()
            .offset
            .get(),
        fixtures::DATA as u64
    );
    assert!(
        image
            .notes
            .iter()
            .any(|note| note.contains("overlapping an unavailable section"))
    );
}

#[test]
fn unknown_section_backing_stays_raw_and_object_header_alias_is_rejected() {
    let mut bytes = object(7, false, &[]);
    put32(&mut bytes, section_at(7, 0) + 56, 0xff, false);
    put32(&mut bytes, section_at(7, 0) + 40, u32::MAX, false);
    let image = analyze(bytes).unwrap();
    let row = record(&image, "Section[1] __TEXT,__text");
    assert_eq!(row.status, StructureStatus::Unsupported);
    assert_eq!(row.target, None);
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x1000)),
        Err(AddressError::Unmapped)
    );
    let mut bytes = object(7, false, &[]);
    segment_mapping(&mut bytes, 7, false, 0x1000, 0x600, 0, 0x600, 0);
    put32(&mut bytes, section_at(7, 0) + 40, 0, false);
    let mut document = Document::new(MemorySource::new(bytes));
    let image = inspect(&mut document, None).unwrap().unwrap();
    let section = record(&image, "Section[1] __TEXT,__text");
    assert_eq!(section.target, None);
    assert!(
        section
            .detail
            .contains("overlaps its header or load commands")
    );
    let error = crate::symbols::inspect(&mut document, &image).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("overlaps its header or load commands")
    );
}

#[test]
fn dynamic_relocation_records_keep_loader_dependent_destinations_explicit() {
    for cpu in [7, 0x0100_0007] {
        let mut bytes = object(cpu, false, &[[4, 0x0c00_0001]]);
        let command = header_size(cpu) + segment_size(cpu) + 2 * fixtures::section_size(cpu) + 24;
        put32(&mut bytes, 16, 3, false);
        put32(
            &mut bytes,
            20,
            (command + 80 - header_size(cpu)) as u32,
            false,
        );
        let tail = if cpu & 0x0100_0000 != 0 { 48 } else { 40 };
        put32(&mut bytes, section_at(cpu, 0) + tail + 12, 0, false);
        for (relative, value) in [(0, 0xb), (4, 80), (64, RELOCATIONS as u32), (68, 1)] {
            put32(&mut bytes, command + relative, value, false);
        }
        let image = analyze(bytes).unwrap();
        let row = record(&image, "Dysymtab.External.Relocation[0]");
        assert_eq!(row.status, StructureStatus::Unsupported);
        assert_eq!(row.record.offset.get(), RELOCATIONS as u64);
        assert_eq!(row.target, None);
        assert!(row.detail.contains("dynamic relocation base"));
        assert!(
            record(&image, "Dysymtab.External.Relocation[0].Reference")
                .detail
                .contains("_target")
        );
        assert_eq!(
            record(&image, "Command[2] LC_DYSYMTAB").status,
            StructureStatus::Unsupported
        );
    }
}

#[test]
fn dysymtab_keeps_each_checked_table_and_diagnoses_malformed_siblings() {
    for cpu in [7, 0x0100_0007] {
        for big in [false, true] {
            for damaged in [false, true] {
                let (mut bytes, at) = fixtures::dysymtab_sample(cpu, big);
                if damaged {
                    put32(&mut bytes, at + 40, 0x7f0, big);
                    put32(&mut bytes, at + 56, 0x20, big);
                }
                let mut editor = crate::Editor::new(Document::new(MemorySource::new(bytes)), false);
                editor.refresh_analysis();
                let image = editor.executable().unwrap();
                let layout = image.file_layout().unwrap();
                assert_eq!(layout.inventory_incomplete(), damaged);
                for (index, (name, offset, width)) in [
                    ("Dysymtab.TableOfContents", 0x768, 8),
                    ("Dysymtab.Modules", 0x778, if cpu == 7 { 52 } else { 56 }),
                    ("Dysymtab.ExternalReferences", 0x7b4, 4),
                    ("Dysymtab.IndirectSymbols", 0x7c4, 4),
                    ("Dysymtab.ExternalRelocations", 0x7d0, 8),
                    ("Dysymtab.LocalRelocations", 0x7e0, 8),
                ]
                .into_iter()
                .enumerate()
                {
                    let row = record(image, name);
                    assert_eq!(
                        row.record,
                        FileRange {
                            offset: FileOffset::new((at + 32 + index * 8) as u64),
                            len: 8,
                        }
                    );
                    if damaged && matches!(index, 1 | 3) {
                        assert_eq!(row.target, None);
                        assert_eq!(row.status, StructureStatus::Unsupported);
                        let reason = if index == 1 {
                            "out-of-range"
                        } else {
                            "overlaps"
                        };
                        assert!(row.detail.contains(reason), "{}", row.detail);
                    } else {
                        let range = FileRange {
                            offset: FileOffset::new(offset),
                            len: width,
                        };
                        assert_eq!(row.target, Some(range));
                        assert!(layout.ranges().contains(&ImageRange::File {
                            range,
                            kind: FileRangeKind::DeclaredFileData,
                        }));
                        assert_eq!(image.file_to_va(range.offset), Err(AddressError::Unmapped));
                    }
                }
                assert_eq!(
                    image.va_to_file(VirtualAddress::new(0x1004)),
                    Ok(FileOffset::new(CONTENT as u64 + 4))
                );
                if damaged {
                    let index = image
                        .records
                        .iter()
                        .position(|row| row.name == "Dysymtab.Modules")
                        .unwrap();
                    let selection = image.structure_ref(index).unwrap();
                    let origin = FileOffset::new(CONTENT as u64 + 4);
                    editor.dispatch(crate::Command::Goto(origin)).unwrap();
                    let context = editor.decode_context();
                    let history = editor.navigation_order();
                    let error = editor
                        .dispatch(crate::Command::GotoStructureInCode(selection))
                        .unwrap_err();
                    assert!(error.to_string().contains("out-of-range"), "{error}");
                    assert_eq!(editor.cursor(), origin);
                    assert_eq!(editor.decode_context(), context);
                    assert_eq!(editor.navigation_order(), history);
                    editor
                        .dispatch(crate::Command::GotoStructureRecord(selection))
                        .unwrap();
                    assert_eq!(editor.cursor(), FileOffset::new((at + 40) as u64));
                }
            }
        }
    }
}

#[test]
fn legacy_dysymtab_entries_cross_link_exact_records_in_both_widths_and_orders() {
    for cpu in [7, 0x0100_0007] {
        for big in [false, true] {
            let (bytes, _) = fixtures::dysymtab_sample(cpu, big);
            let image = analyze(bytes).unwrap();
            let nlist_width = if cpu == 7 { 12 } else { 16 };
            let module_width = if cpu == 7 { 52 } else { 56 };
            let assert_link = |name: &str,
                               record_offset: u64,
                               record_len: u64,
                               target_offset: u64,
                               target_len: u64| {
                let row = record(&image, name);
                assert_eq!(row.status, StructureStatus::Interpreted, "{name}");
                assert_eq!(
                    row.record,
                    FileRange {
                        offset: FileOffset::new(record_offset),
                        len: record_len,
                    },
                    "{name} record"
                );
                assert_eq!(
                    row.target,
                    Some(FileRange {
                        offset: FileOffset::new(target_offset),
                        len: target_len,
                    }),
                    "{name} target"
                );
            };

            assert_link(
                "Dysymtab.Module[0] module",
                0x778,
                module_width,
                (fixtures::STRINGS + 16) as u64,
                7,
            );
            assert_link(
                "Dysymtab.Module[0].ExternalDefinitions",
                0x77c,
                8,
                SYMBOLS as u64,
                nlist_width,
            );
            assert_link("Dysymtab.Module[0].References", 0x784, 8, 0x7b4, 4);
            assert_link(
                "Dysymtab.Module[0].LocalSymbols",
                0x78c,
                8,
                SYMBOLS as u64 + nlist_width,
                nlist_width,
            );
            assert_link("Dysymtab.Module[0].ExternalRelocations", 0x794, 8, 0x7d0, 8);
            let init_term = record(&image, "Dysymtab.Module[0].InitTerm");
            assert_eq!(init_term.status, StructureStatus::Interpreted);
            assert_eq!(init_term.record.offset.get(), 0x79c);
            assert!(init_term.detail.contains("initializer entries 2+1"));
            assert!(init_term.detail.contains("terminator entries 3+2"));
            assert_link(
                "Dysymtab.Module[0].ObjcModuleInfo",
                0x7a4,
                if cpu == 7 { 8 } else { 12 },
                DATA as u64,
                4,
            );
            assert_link(
                "Dysymtab.Toc[0].Symbol",
                0x768,
                4,
                SYMBOLS as u64,
                nlist_width,
            );
            assert_link("Dysymtab.Toc[0].Module", 0x76c, 4, 0x778, module_width);
            assert_link(
                "Dysymtab.ExternalReference[0].Symbol",
                0x7b4,
                4,
                SYMBOLS as u64 + nlist_width,
                nlist_width,
            );
            assert!(
                record(&image, "Dysymtab.ExternalReference[0].Symbol")
                    .detail
                    .contains("reference flags=0x02")
            );
        }
    }
}

#[test]
fn malformed_dysymtab_links_keep_entries_and_independent_destinations() {
    for cpu in [7, 0x0100_0007] {
        for big in [false, true] {
            let (mut bytes, _) = fixtures::dysymtab_sample(cpu, big);
            let nlist_width = if cpu == 7 { 12 } else { 16 };
            put32(&mut bytes, 0x778, 32, big); // String index equals the table size.
            put32(&mut bytes, 0x778 + 24, 3, big); // Local range exceeds nlist.
            put32(
                &mut bytes,
                0x7b4,
                if big { (7 << 8) | 2 } else { 7 | (2 << 24) },
                big,
            );
            let image = analyze(bytes).unwrap();

            let module = record(&image, "Dysymtab.Module[0] <invalid module name>");
            assert_eq!(module.record.offset.get(), 0x778);
            assert_eq!(module.target, None);
            assert_eq!(module.status, StructureStatus::Unsupported);
            assert!(module.detail.contains("name index is out of bounds"));

            let local = record(&image, "Dysymtab.Module[0].LocalSymbols");
            assert_eq!(local.target, None);
            assert_eq!(local.status, StructureStatus::Unsupported);
            assert!(local.detail.contains("local-symbol range is out of bounds"));

            let external = record(&image, "Dysymtab.Module[0].ExternalDefinitions");
            assert_eq!(
                external.target,
                Some(FileRange {
                    offset: FileOffset::new(SYMBOLS as u64),
                    len: nlist_width,
                })
            );
            let toc_module = record(&image, "Dysymtab.Toc[0].Module");
            assert_eq!(toc_module.target.unwrap().offset.get(), 0x778);
            let reference = record(&image, "Dysymtab.ExternalReference[0].Symbol");
            assert_eq!(reference.record.offset.get(), 0x7b4);
            assert_eq!(reference.target, None);
            assert_eq!(reference.status, StructureStatus::Unsupported);
            assert!(reference.detail.contains("symbol index is out of bounds"));

            // The checked raw rows remain navigable even when semantic links fail.
            assert_eq!(
                record(&image, "Dysymtab.Modules")
                    .target
                    .unwrap()
                    .offset
                    .get(),
                0x778
            );
            assert_eq!(
                record(&image, "Dysymtab.ExternalReferences")
                    .target
                    .unwrap()
                    .offset
                    .get(),
                0x7b4
            );
        }
    }
}

struct SparseMacho {
    prefix: Vec<u8>,
    member: Vec<u8>,
    member_offset: u64,
    bytes_read: std::rc::Rc<std::cell::Cell<usize>>,
}

impl ByteSource for SparseMacho {
    fn len(&self) -> u64 {
        self.member_offset + self.member.len() as u64
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
        let start = offset.get();
        let count = self.len().saturating_sub(start).min(out.len() as u64) as usize;
        out[..count].fill(0);
        for (base, bytes) in [(0, &self.prefix), (self.member_offset, &self.member)] {
            let first = start.max(base);
            let end = start
                .saturating_add(count as u64)
                .min(base + bytes.len() as u64);
            if first < end {
                out[(first - start) as usize..(end - start) as usize]
                    .copy_from_slice(&bytes[(first - base) as usize..(end - base) as usize]);
            }
        }
        self.bytes_read.set(self.bytes_read.get() + count);
        Ok(count)
    }
}

#[test]
fn fat64_dysymtab_links_keep_selected_member_offsets_above_four_gibibytes() {
    let (member, _) = fixtures::dysymtab_sample(0x0100_000c, false);
    let member_offset = (1_u64 << 32) + 0x2000;
    let mut prefix = vec![0; 40];
    put32(&mut prefix, 0, 0xcafe_babf, true);
    put32(&mut prefix, 4, 1, true);
    put32(&mut prefix, 8, 0x0100_000c, true);
    put64(&mut prefix, 16, member_offset, true);
    put64(&mut prefix, 24, member.len() as u64, true);
    put32(&mut prefix, 32, 12, true);
    let bytes_read = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut document = Document::new(SparseMacho {
        prefix,
        member,
        member_offset,
        bytes_read: bytes_read.clone(),
    });
    let image = inspect(&mut document, None).unwrap().unwrap();
    assert_eq!(image.selected_slice, Some(0));
    let module = record(&image, "Dysymtab.Module[0] module");
    assert_eq!(module.record.offset.get(), member_offset + 0x778);
    assert_eq!(
        module.target.unwrap().offset.get(),
        member_offset + fixtures::STRINGS as u64 + 16
    );
    let symbol = record(&image, "Dysymtab.ExternalReference[0].Symbol");
    assert_eq!(symbol.record.offset.get(), member_offset + 0x7b4);
    assert_eq!(
        symbol.target.unwrap().offset.get(),
        member_offset + SYMBOLS as u64 + 16
    );
    assert!(bytes_read.get() < 64 * 1024, "{}", bytes_read.get());
}

#[test]
fn damaged_dysymtab_tables_preserve_raw_spans_and_independent_semantics() {
    for big in [false, true] {
        let cpu = 0x0100_0007;

        let (mut unterminated, _) = fixtures::dysymtab_sample(cpu, big);
        unterminated[fixtures::STRINGS + 16..fixtures::STRINGS + 32].fill(b'x');
        let image = analyze(unterminated).unwrap();
        let module = record(&image, "Dysymtab.Module[0] <invalid module name>");
        assert!(module.detail.contains("unterminated"));
        assert_eq!(module.record.offset.get(), 0x778);
        assert!(
            record(&image, "Dysymtab.ExternalReference[0].Symbol")
                .target
                .is_some()
        );

        let (mut overlap, command) = fixtures::dysymtab_sample(cpu, big);
        put32(&mut overlap, command + 32, 0x778, big);
        let image = analyze(overlap).unwrap();
        assert!(
            record(&image, "Dysymtab.TableOfContents")
                .detail
                .contains("overlaps Dysymtab.Modules")
        );
        assert!(
            record(&image, "Dysymtab.Modules")
                .detail
                .contains("overlaps Dysymtab.TableOfContents")
        );
        assert!(
            image
                .records
                .iter()
                .all(|row| !row.name.starts_with("Dysymtab.Module["))
        );
        assert!(
            record(&image, "Dysymtab.ExternalReference[0].Symbol")
                .target
                .is_some()
        );

        let (mut oversized, command) = fixtures::dysymtab_sample(cpu, big);
        put32(&mut oversized, command + 44, u32::MAX, big);
        let image = analyze(oversized).unwrap();
        let raw = record(&image, "Dysymtab.Modules");
        assert_eq!(raw.target, None);
        assert!(raw.detail.contains("unavailable"));
        let toc_symbol = record(&image, "Dysymtab.Toc[0].Symbol");
        assert!(toc_symbol.target.is_some());
        let toc_module = record(&image, "Dysymtab.Toc[0].Module");
        assert_eq!(toc_module.target, None);
        assert_eq!(toc_module.status, StructureStatus::Unsupported);

        let (mut truncated, _) = fixtures::dysymtab_sample(cpu, big);
        truncated.truncate(0x7b6);
        let image = analyze(truncated).unwrap();
        assert!(record(&image, "Dysymtab.Module[0] module").target.is_some());
        let references = record(&image, "Dysymtab.Module[0].References");
        assert_eq!(references.target, None);
        assert_eq!(references.status, StructureStatus::Unsupported);
        assert!(references.detail.contains("range is out of bounds"));
        assert_eq!(record(&image, "Dysymtab.ExternalReferences").target, None);

        let (mut missing_symbols, _) = fixtures::dysymtab_sample(cpu, big);
        let symtab = header_size(cpu) + segment_size(cpu) + 2 * fixtures::section_size(cpu);
        put32(&mut missing_symbols, symtab + 16, u32::MAX, big);
        let image = analyze(missing_symbols).unwrap();
        let module = record(&image, "Dysymtab.Module[0] <module name unavailable>");
        assert_eq!(module.target, None);
        assert!(
            module
                .detail
                .contains("LC_SYMTAB string metadata is unavailable")
        );
        assert!(record(&image, "Dysymtab.Toc[0].Module").target.is_some());
        let toc_symbol = record(&image, "Dysymtab.Toc[0].Symbol");
        assert_eq!(toc_symbol.target, None);
        assert!(
            toc_symbol
                .detail
                .contains("LC_SYMTAB nlist metadata is unavailable")
        );
        let reference = record(&image, "Dysymtab.ExternalReference[0].Symbol");
        assert_eq!(reference.target, None);
        assert!(
            reference
                .detail
                .contains("LC_SYMTAB nlist metadata is unavailable")
        );
    }
}

#[test]
fn macho_payload_fields_preserve_descriptors_and_checked_ranges() {
    let owner = *b"owner\0\xffpadding!!";
    for (cpu, encryption, encryption_size) in [(7, 0x21, 20), (0x0100_0007, 0x2c, 24)] {
        for big in [false, true] {
            let mut bytes = object(cpu, big, &[]);
            for (index, (kind, size, name)) in [
                (0x3, 16, "LC_SYMSEG"),
                (0x16, 16, "LC_TWOLEVEL_HINTS"),
                (0x1e, 16, "LC_SEGMENT_SPLIT_INFO"),
                (encryption, encryption_size, "encryption"),
                (0x26, 16, "LC_FUNCTION_STARTS"),
                (0x2b, 16, "LC_DYLIB_CODE_SIGN_DRS"),
                (0x2e, 16, "LC_LINKER_OPTIMIZATION_HINT"),
                (0x31, 40, "LC_NOTE"),
                (0x1d, 16, "LC_CODE_SIGNATURE"),
            ]
            .into_iter()
            .enumerate()
            {
                let offset = 0x750 + 16 * index as u32;
                let count = if kind == 0x16 { 3 } else { 12 };
                let mut command = vec![0; size as usize];
                put32(&mut command, 0, kind, big);
                put32(&mut command, 4, size, big);
                if kind == 0x31 {
                    command[8..24].copy_from_slice(&owner);
                    put64(&mut command, 24, u64::MAX, big);
                    put64(&mut command, 32, u64::from(count), big);
                } else {
                    put32(&mut command, 8, offset, big);
                    put32(&mut command, 12, count, big);
                }
                if kind == encryption {
                    put32(&mut command, 16, 17, big);
                    if size == 24 {
                        put32(&mut command, 20, 0xa5a5_a5a5, big);
                    }
                }
                let at = fixtures::append_command(&mut bytes, cpu, big, &command) as u64;
                let image = analyze(bytes.clone()).unwrap();
                let ordinal = index + 2;
                let prefix = format!("Command[{ordinal}]");
                let check = |label: &str, value, relative, len| {
                    let name = format!("{prefix}.{label}");
                    let field = image
                        .header_fields()
                        .find(|field| field.name == name)
                        .unwrap_or_else(|| panic!("missing {name} ({kind:X})"));
                    assert_eq!(field.value, value, "{name}");
                    assert_eq!(field.range.offset, FileOffset::new(at + relative));
                    assert_eq!(field.range.len, len);
                };
                let number = HeaderFieldValue::Number;
                let row = image
                    .records
                    .iter()
                    .find(|row| row.name.starts_with(&prefix))
                    .unwrap();
                if kind == 0x31 {
                    check("DataOwner", HeaderFieldValue::Bytes(&owner), 8, 16);
                    check("FileOffset", number(u64::MAX), 24, 8);
                    check("FileSize", number(12), 32, 8);
                    assert!(row.target.is_none());
                    assert!(row.detail.contains("Payload unavailable"));
                    assert!(image.file_layout().unwrap().inventory_incomplete());
                } else {
                    check("FileOffset", number(u64::from(offset)), 8, 4);
                    let label = if kind == 0x16 {
                        "HintCount"
                    } else {
                        "FileSize"
                    };
                    check(label, number(u64::from(count)), 12, 4);
                    assert_eq!(
                        row.target.unwrap().offset,
                        FileOffset::new(u64::from(offset))
                    );
                    assert_eq!(row.target.unwrap().len, 12);
                }
                if kind == encryption {
                    check("EncryptionId", number(17), 16, 4);
                    if size == 24 {
                        check("Padding", number(0xa5a5_a5a5), 20, 4);
                    }
                } else {
                    assert!(row.name.ends_with(name), "{}", row.name);
                }
                assert_eq!(
                    image.va_to_file(VirtualAddress::new(0x1004)),
                    Ok(FileOffset::new(CONTENT as u64 + 4))
                );
            }
        }
    }
}

#[test]
fn macho_file_inventory_tracks_commands_payloads_and_raw_tail() {
    for (cpu, big) in [
        (7, false),
        (7, true),
        (0x0100_0007, false),
        (0x0100_0007, true),
    ] {
        let mut bytes = fixtures::file_tail_sample(cpu, big);
        let image = analyze(bytes.clone()).unwrap();
        let layout = image.file_layout().unwrap();
        assert!(!layout.inventory_incomplete());
        for (offset, len, kind) in [
            (0x740, 0x20, FileRangeKind::DeclaredFileData),
            (0x780, 0x20, FileRangeKind::DeclaredFileData),
            (0x7b0, 0x10, FileRangeKind::DeclaredFileData),
            (0x7c0, 0x40, FileRangeKind::UnclaimedTail),
        ] {
            let range = FileRange {
                offset: FileOffset::new(offset),
                len,
            };
            assert!(layout.ranges().contains(&ImageRange::File { range, kind }));
            assert_eq!(image.file_to_va(range.offset), Err(AddressError::Unmapped));
        }
        assert_eq!(
            record(&image, "Command[2] 0x31 LC_NOTE")
                .target
                .unwrap()
                .offset
                .get(),
            0x780
        );
        assert_eq!(
            record(&image, "Command[3] 0x26 LC_FUNCTION_STARTS")
                .target
                .unwrap()
                .offset
                .get(),
            0x7b0
        );

        let note = header_size(cpu) + segment_size(cpu) + 2 * fixtures::section_size(cpu) + 24;
        put64(&mut bytes, note + 24, u64::MAX, big);
        let image = analyze(bytes).unwrap();
        let layout = image.file_layout().unwrap();
        assert!(layout.inventory_incomplete());
        assert_eq!(record(&image, "Command[2] 0x31 LC_NOTE").target, None);
        assert!(!layout.ranges().iter().any(|row| matches!(
            row,
            ImageRange::File {
                kind: FileRangeKind::UnclaimedTail,
                ..
            }
        )));
    }
}

#[test]
fn bad_macho_relocation_tables_keep_section_bytes_and_the_valid_sibling_table() {
    for (cpu, big, word) in [
        (7, false, 0x0c00_0001),
        (7, true, 0x0000_0150),
        (0x0100_0007, false, 0x0c00_0001),
        (0x0100_0007, true, 0x0000_0150),
    ] {
        let mut bytes = object(cpu, big, &[[4, word]]);
        let command = header_size(cpu) + segment_size(cpu) + 2 * fixtures::section_size(cpu) + 24;
        let tail = if cpu & 0x0100_0000 != 0 { 48 } else { 40 };
        put32(&mut bytes, 16, 3, big);
        put32(
            &mut bytes,
            20,
            (command + 80 - header_size(cpu)) as u32,
            big,
        );
        put32(&mut bytes, section_at(cpu, 0) + tail + 8, u32::MAX, big);
        for (relative, value) in [
            (0, 0xb),
            (4, 80),
            (64, 0x900),
            (68, 1),
            (72, RELOCATIONS as u32),
            (76, 1),
        ] {
            put32(&mut bytes, command + relative, value, big);
        }
        let image = analyze(bytes).unwrap();
        let section = record(&image, "Section[1] __TEXT,__text");
        assert_eq!(section.target.unwrap().offset.get(), CONTENT as u64);
        assert_eq!(section.status, StructureStatus::Unsupported);
        assert!(
            section
                .detail
                .contains("Section[1] relocation table unavailable")
        );
        let dynamic = record(&image, "Command[2] LC_DYSYMTAB");
        assert!(
            dynamic
                .detail
                .contains("Dysymtab.External relocation table unavailable")
        );
        assert_eq!(
            record(&image, "Dysymtab.Local.Relocation[0]")
                .record
                .offset
                .get(),
            RELOCATIONS as u64
        );
        assert!(
            !image
                .records
                .iter()
                .any(|row| row.name.starts_with("Dysymtab.External.Relocation["))
        );
        assert_eq!(
            image.va_to_file(VirtualAddress::new(0x1004)),
            Ok(FileOffset::new(CONTENT as u64 + 4))
        );
    }
}

#[test]
fn an_invalid_macho_relocation_value_keeps_the_raw_row_and_the_next_value() {
    let image = analyze(object(
        7,
        false,
        &[[0x7fff_ffff, 0x0c00_0001], [4, 0x0c00_0001]],
    ))
    .unwrap();
    let rejected = record(&image, "Section[1].Relocation[0]");
    assert_eq!(rejected.status, StructureStatus::Unsupported);
    assert_eq!(rejected.target, None);
    assert!(rejected.detail.contains("exceeds its owning section"));
    assert_eq!(rejected.record.offset.get(), RELOCATIONS as u64);
    assert_eq!(
        record(&image, "Section[1].Relocation[1]")
            .target
            .unwrap()
            .offset
            .get(),
        CONTENT as u64 + 4
    );
}

#[test]
fn plain_relocations_decode_both_bitfield_orders_and_nlist_references() {
    // These are literal on-disk encodings: big-endian symbolnum is the upper
    // 24 bits, little-endian symbolnum the lower 24 bits.
    for (cpu, big, word1, width, nlist_offset) in [
        (7, false, 0x0c00_0001, 4, 0x70c),
        (7, true, 0x0000_0150, 4, 0x70c),
        (0x0100_0007, false, 0x0e00_0001, 8, 0x710),
        (0x0100_0007, true, 0x0000_0170, 8, 0x710),
        (0x0100_0007, false, 0x2d00_0001, 4, 0x710),
        (0x0100_0007, true, 0x0000_01d2, 4, 0x710),
    ] {
        let offset = if width == 8 { 16 } else { 4 };
        let original = object(cpu, big, &[[offset, word1]]);
        let mut document = Document::new(MemorySource::new(original.clone()));
        let image = inspect(&mut document, None).unwrap().unwrap();
        let value = record(&image, "Section[1].Relocation[0]");
        assert_eq!(value.record.offset.get(), RELOCATIONS as u64);
        assert_eq!(
            value.target,
            Some(FileRange {
                offset: FileOffset::new(CONTENT as u64 + u64::from(offset)),
                len: width
            })
        );
        assert!(value.detail.contains(if width == 8 {
            "stored=0x1122334455667788"
        } else {
            "stored=0x12345678"
        }));
        if matches!(word1, 0x2d00_0001 | 0x0000_01d2) {
            assert!(value.detail.contains("X86_64_RELOC_BRANCH"));
            assert!(value.detail.contains("pcrel=true"));
        }
        let reference = record(&image, "Section[1].Relocation[0].Reference");
        assert_eq!(reference.target.unwrap().offset.get(), nlist_offset);
        assert!(reference.detail.contains("_target"));
        assert!(reference.detail.contains("n_sect=2 (__DATA,__data)"));
        assert_eq!(document.source().as_slice(), original);
        assert_eq!(document.generation(), 0);
    }
}

#[test]
fn local_and_scattered_references_preserve_section_and_pair_identity() {
    for big in [false, true] {
        let local = if big { 0x0000_0240 } else { 0x0400_0002 };
        let image = analyze(object(7, big, &[[4, local]])).unwrap();
        assert_eq!(
            record(&image, "Section[1].Relocation[0].Reference")
                .target
                .unwrap()
                .offset
                .get(),
            section_at(7, 1) as u64
        );
        let image = analyze(object(
            7,
            big,
            &[[0xa200_0004, 0x1100], [0xa100_0000, 0x1000]],
        ))
        .unwrap();
        assert!(
            record(&image, "Section[1].Relocation[0]")
                .detail
                .contains("GENERIC_RELOC_SECTDIFF")
        );
        assert!(
            record(&image, "Section[1].Relocation[0]")
                .detail
                .contains("paired with [1]")
        );
        assert_eq!(record(&image, "Section[1].Relocation[1]").target, None);
        assert_eq!(
            record(&image, "Section[1].Relocation[1].Reference")
                .target
                .unwrap()
                .offset
                .get(),
            section_at(7, 0) as u64
        );
        let pair_encoding = if big { 0x41 } else { 0x1400_0000 };
        let image = analyze(object(
            7,
            big,
            &[[0xa200_0004, 0x1100], [0x7000_0000, pair_encoding]],
        ))
        .unwrap();
        assert_eq!(
            record(&image, "Section[1].Relocation[1]").status,
            StructureStatus::Interpreted
        );
        assert_eq!(record(&image, "Section[1].Relocation[1]").target, None);
    }
}

#[test]
fn arm_half_pair_uses_instruction_width_and_payload_instead_of_fake_offset() {
    let image = analyze(object(
        12,
        false,
        &[[0x7c, 0x8600_0002], [0xabcd, 0x1000_0000]],
    ))
    .unwrap();
    let first = record(&image, "Section[1].Relocation[0]");
    assert_eq!(first.target.unwrap().len, 4);
    assert!(first.detail.contains("upper half of Thumb instruction"));
    let pair = record(&image, "Section[1].Relocation[1]");
    assert_eq!(pair.target, None);
    assert!(pair.detail.contains("pair payload=0xABCD"));
}

#[test]
fn subtractor_pairs_keep_both_references_and_allow_local_unsigned_partner() {
    for (cpu, first) in [(0x0100_0007, 0x5e00_0000), (0x0100_000c, 0x1e00_0000)] {
        for second in [0x0e00_0001, 0x0600_0002] {
            let image = analyze(object(cpu, false, &[[16, first], [16, second]])).unwrap();
            let a = record(&image, "Section[1].Relocation[0]");
            let b = record(&image, "Section[1].Relocation[1]");
            assert_eq!(a.status, StructureStatus::Interpreted);
            assert_eq!(a.target, b.target);
            assert!(a.detail.contains("SUBTRACTOR"));
            assert!(b.detail.contains("paired with [0]"));
            assert!(
                record(&image, "Section[1].Relocation[0].Reference")
                    .detail
                    .contains("_entry")
            );
        }
    }
}

#[test]
fn arm64_addend_is_signed_metadata_and_pair_flags_are_checked() {
    for next in [0x2d00_0001, 0x3d00_0001, 0x4c00_0001] {
        let image = analyze(object(0x0100_000c, false, &[[32, 0xa4ff_fffc], [32, next]])).unwrap();
        let first = record(&image, "Section[1].Relocation[0]");
        assert_eq!(first.status, StructureStatus::Interpreted);
        assert_eq!(first.target, None);
        assert!(first.detail.contains("signed addend=-4"));
        assert!(
            !image
                .records
                .iter()
                .any(|row| row.name == "Section[1].Relocation[0].Reference")
        );
    }
    for next in [0x3900_0001, 0x3500_0001, 0x3c00_0001] {
        let image = analyze(object(0x0100_000c, false, &[[32, 0xa4ff_fffc], [32, next]])).unwrap();
        assert_eq!(
            record(&image, "Section[1].Relocation[0]").status,
            StructureStatus::Unsupported
        );
        assert_eq!(
            record(&image, "Section[1].Relocation[1]").status,
            StructureStatus::Unsupported
        );
        assert_eq!(record(&image, "Section[1].Relocation[0]").target, None);
        assert_eq!(record(&image, "Section[1].Relocation[1]").target, None);
    }
}

#[test]
fn unknown_and_malformed_relocations_keep_raw_records_without_inferred_targets() {
    let image = analyze(object(0x0100_0007, false, &[[u32::MAX, 0xfeff_ffff]])).unwrap();
    let unknown = record(&image, "Section[1].Relocation[0]");
    assert_eq!(unknown.status, StructureStatus::Unsupported);
    assert_eq!(unknown.target, None);
    assert!(unknown.detail.contains("plain"));
    assert!(!unknown.detail.contains("scattered"));
    let image = analyze(object(0x0100_0007, false, &[[16, 0x5e00_0000]])).unwrap();
    assert_eq!(record(&image, "Section[1].Relocation[0]").target, None);
    assert_eq!(
        record(&image, "Section[1].Relocation[0]").status,
        StructureStatus::Unsupported
    );
    assert!(
        record(&image, "Section[1].Relocation[0]")
            .detail
            .contains("required following relocation is missing")
    );
    let image = analyze(object(7, false, &[[0xffff, 0x1000_0000]])).unwrap();
    assert_eq!(
        record(&image, "Section[1].Relocation[0]").status,
        StructureStatus::Unsupported
    );
    assert_eq!(record(&image, "Section[1].Relocation[0]").target, None);
}

#[test]
fn bad_reference_metadata_is_local_and_does_not_hide_image_mappings() {
    for word in [0x0c00_0002, 0x0400_0003] {
        let image = analyze(object(7, false, &[[4, word]])).unwrap();
        assert_eq!(
            record(&image, "Section[1].Relocation[0].Reference").status,
            StructureStatus::Unsupported
        );
        assert_eq!(
            image.va_to_file(VirtualAddress::new(0x1004)),
            Ok(FileOffset::new(0x404))
        );
    }
    let mut bytes = object(7, false, &[[4, 0x0c00_0001]]);
    put32(&mut bytes, SYMBOLS + 12, 1000, false);
    let image = analyze(bytes).unwrap();
    assert!(
        record(&image, "Section[1].Relocation[0].Reference")
            .detail
            .contains("string index")
    );
    let mut bytes = object(7, false, &[[4, 0x0c00_0001]]);
    let symtab = header_size(7) + segment_size(7) + 2 * fixtures::section_size(7);
    put32(&mut bytes, symtab + 8, 0x7ff, false);
    let image = analyze(bytes).unwrap();
    assert_eq!(
        record(&image, "Command[1] LC_SYMTAB").status,
        StructureStatus::Unsupported
    );
    assert_eq!(
        record(&image, "Section[1].Relocation[0].Reference").target,
        None
    );
}

#[test]
fn malformed_macho_symbol_commands_keep_independent_records() {
    for (cpu, big) in [(7, false), (0x0100_0007, true)] {
        let symtab = header_size(cpu) + segment_size(cpu) + 2 * fixtures::section_size(cpu);
        for (kind, name, size) in [(2, "LC_SYMTAB", 24), (0xb, "LC_DYSYMTAB", 80)] {
            for duplicate in [false, true] {
                let mut bytes = object(cpu, big, &[]);
                let mut count = 2;
                let mut at = symtab + 24;
                if kind == 2 && !duplicate {
                    put32(&mut bytes, symtab, 0x1b, big); // LC_UUID
                }
                if kind == 0xb && duplicate {
                    put32(&mut bytes, at, kind, big);
                    put32(&mut bytes, at + 4, size, big);
                    put32(&mut bytes, at + 72, RELOCATIONS as u32, big);
                    put32(&mut bytes, at + 76, 1, big);
                    count += 1;
                    at += size as usize;
                }
                let bad_at = at;
                let bad_index = count;
                let bad_size = if duplicate { size } else { 16 };
                put32(&mut bytes, at, kind, big);
                put32(&mut bytes, at + 4, bad_size, big);
                at += bad_size as usize;

                // A later LC_NOTE with a valid raw payload must stay navigable.
                put32(&mut bytes, at, 0x31, big);
                put32(&mut bytes, at + 4, 40, big);
                put64(&mut bytes, at + 24, 0x700, big);
                put64(&mut bytes, at + 32, 4, big);
                put32(&mut bytes, 16, count + 2, big);
                put32(&mut bytes, 20, (at + 40 - header_size(cpu)) as u32, big);

                let image = analyze(bytes).unwrap();
                let raw = record(&image, &format!("Command[{bad_index}] {name}"));
                assert_eq!(
                    raw.record,
                    FileRange {
                        offset: FileOffset::new(bad_at as u64),
                        len: u64::from(bad_size),
                    }
                );
                assert_eq!(raw.status, StructureStatus::Unsupported);
                assert_eq!(raw.target, None);
                let problem = if duplicate {
                    "duplicated"
                } else {
                    "wrong size"
                };
                assert!(raw.detail.contains(problem), "{}", raw.detail);
                if duplicate {
                    let initial_index = if kind == 2 { 1 } else { 2 };
                    let first = record(&image, &format!("Command[{initial_index}] {name}"));
                    assert_eq!(first.status, StructureStatus::Unsupported);
                    assert_eq!(first.target, None);
                    assert!(first.detail.contains("duplicated"));
                }
                assert_eq!(
                    image.va_to_file(VirtualAddress::new(0x1004)),
                    Ok(FileOffset::new(CONTENT as u64 + 4))
                );
                assert_eq!(
                    record(&image, &format!("Command[{}] 0x31 LC_NOTE", count + 1)).target,
                    Some(FileRange {
                        offset: FileOffset::new(0x700),
                        len: 4,
                    })
                );
                assert!(
                    !image
                        .records
                        .iter()
                        .any(|row| row.name.starts_with("Dysymtab.Local.Relocation["))
                );
                assert!(image.file_layout().unwrap().inventory_incomplete());
            }
        }
    }
}

#[test]
fn relocation_value_width_and_table_extents_are_bounded() {
    for (cpu, offset, word, diagnostic) in [
        (7, 0x7f, 0x0400_0002, "exceeds its owning section"),
        (0x0100_0007, u32::MAX, 0x0600_0002, "has a negative offset"),
    ] {
        let image = analyze(object(cpu, false, &[[offset, word]])).unwrap();
        let row = record(&image, "Section[1].Relocation[0]");
        assert_eq!(row.status, StructureStatus::Unsupported);
        assert_eq!(row.target, None);
        assert!(row.detail.contains(diagnostic), "{}", row.detail);
    }
    let mut bytes = object(7, false, &[[4, 0x0400_0002]]);
    put32(&mut bytes, section_at(7, 0) + 48, 0x7fc, false);
    let image = analyze(bytes).unwrap();
    assert!(
        record(&image, "Section[1] __TEXT,__text")
            .detail
            .contains("truncated or out-of-range structure")
    );
    assert!(
        !image
            .records
            .iter()
            .any(|row| row.name.starts_with("Section[1].Relocation["))
    );
    let mut bytes = object(7, false, &[]);
    put32(&mut bytes, section_at(7, 0) + 52, u32::MAX, false);
    let image = analyze(bytes).unwrap();
    assert!(
        record(&image, "Section[1] __TEXT,__text")
            .detail
            .contains("table entries exceeds limit")
    );
    assert!(
        !image
            .records
            .iter()
            .any(|row| row.name.starts_with("Section[1].Relocation["))
    );
}

#[test]
fn macho_relocation_record_limit_reports_omission_and_retains_independent_records() {
    let cpu = 7;
    let mut bytes = object(cpu, false, &[[4, 0x0400_0000]]);
    let command = header_size(cpu) + segment_size(cpu) + 2 * fixtures::section_size(cpu) + 24;
    let start = 0x1000;
    let count = 3000;
    let local = start + 8 * count;
    bytes.resize(local + 8, 0);
    put32(&mut bytes, 16, 3, false);
    put32(
        &mut bytes,
        20,
        (command + 80 - header_size(cpu)) as u32,
        false,
    );
    for (relative, value) in [
        (0, 0xb),
        (4, 80),
        (64, start as u32),
        (68, count as u32),
        (72, local as u32),
        (76, 1),
    ] {
        put32(&mut bytes, command + relative, value, false);
    }
    for at in (start..=local).step_by(8) {
        put32(&mut bytes, at, 4, false);
        put32(&mut bytes, at + 4, 0x0400_0000, false);
    }
    let image = analyze(bytes).unwrap();
    assert!(
        record(&image, "Command[2] LC_DYSYMTAB")
            .detail
            .contains("structure records exceeds limit")
    );
    assert_eq!(
        record(&image, "Dysymtab.ExternalRelocations").target,
        Some(FileRange {
            offset: FileOffset::new(start as u64),
            len: 8 * count as u64,
        })
    );
    assert!(
        !image
            .records
            .iter()
            .any(|row| row.name.starts_with("Dysymtab.External.Relocation["))
    );
    assert!(
        !image
            .fields
            .iter()
            .any(|field| field.name.starts_with("Dysymtab.External.Relocation["))
    );
    assert_eq!(
        record(&image, "Dysymtab.Local.Relocation[0]")
            .record
            .offset
            .get(),
        local as u64
    );
    assert_eq!(
        record(&image, "Section[1].Relocation[0]")
            .target
            .unwrap()
            .offset
            .get(),
        CONTENT as u64 + 4
    );
}

#[test]
fn universal_relocation_records_and_targets_keep_selected_slice_provenance() {
    for fat64 in [false, true] {
        for big in [false, true] {
            let mut document = Document::new(MemorySource::new(fixtures::fat_objects(fat64, big)));
            for index in [1, 0, 1] {
                let image = inspect(&mut document, Some(index)).unwrap().unwrap();
                let base = 0x1000 + index as u64 * 0x1000;
                assert_eq!(image.selected_slice, Some(index));
                assert_eq!(
                    image.machine,
                    if index == 0 {
                        Machine::X86_64
                    } else {
                        Machine::Aarch64
                    }
                );
                assert_eq!(
                    record(&image, "Section[1].Relocation[0]")
                        .record
                        .offset
                        .get(),
                    base + 0x600
                );
                assert_eq!(
                    record(&image, "Section[1].Relocation[0]")
                        .target
                        .unwrap()
                        .offset
                        .get(),
                    base + 0x410
                );
                assert_eq!(
                    record(&image, "Section[1].Relocation[0].Reference")
                        .target
                        .unwrap()
                        .offset
                        .get(),
                    base + 0x710
                );
                assert!(
                    image
                        .records
                        .iter()
                        .all(|row| image.slice.contains(row.record.offset))
                );
            }
        }
    }
}

#[test]
fn edited_relocations_rebuild_interpretation_at_new_generation() {
    let original = object(7, false, &[[4, 0x0c00_0001]]);
    let mut document = Document::new(MemorySource::new(original.clone()));
    let first = inspect(&mut document, None).unwrap().unwrap();
    document
        .overwrite(
            FileOffset::new((RELOCATIONS + 4) as u64),
            &0x0400_0002_u32.to_le_bytes(),
        )
        .unwrap();
    let edited = inspect(&mut document, None).unwrap().unwrap();
    assert_ne!(first.generation, edited.generation);
    assert!(
        record(&first, "Section[1].Relocation[0].Reference")
            .detail
            .contains("nlist[1]")
    );
    assert!(
        record(&edited, "Section[1].Relocation[0].Reference")
            .detail
            .contains("section[2]")
    );
    assert_eq!(document.source().as_slice(), original);
    document.discard();
    let restored = inspect(&mut document, None).unwrap().unwrap();
    assert!(
        record(&restored, "Section[1].Relocation[0].Reference")
            .detail
            .contains("nlist[1]")
    );
}

#[test]
fn all_retained_macho_section_fields_fit_at_the_record_limit() {
    let count = (MAX_FORMAT_RECORDS - 1) as u32;
    for (cpu, wide) in [(7, false), (0x0100_0007, true)] {
        for big in [false, true] {
            let thin = fixtures::many_sections(cpu, big, count, 0);
            let end = thin.len();
            let image = analyze(thin).unwrap();
            assert_eq!(image.records.len(), MAX_FORMAT_RECORDS);
            assert_eq!(
                image.fields.len(),
                if wide {
                    18 + count as usize * 10
                } else {
                    17 + count as usize * 9
                }
            );
            assert_eq!(
                image.header_field_count() - image.fields.len(),
                1 + 2 * count as usize
            );
            let tail = image.fields.last().unwrap();
            let word = if wide { "Reserved3" } else { "Reserved2" };
            assert_eq!(tail.name, format!("Section[{count}].{word}"));
            assert_eq!(tail.value, if wide { 0x89ab_cdef } else { 0x1234_5678 });
            assert_eq!(tail.range.offset, FileOffset::new((end - 4) as u64));
            assert_eq!(tail.range.len, 4);
            let label = format!("Section[{count}].Name");
            let name = image
                .header_fields()
                .find(|field| field.name == label)
                .unwrap();
            assert_eq!(
                name.value,
                HeaderFieldValue::Bytes(b"__last\0\x80\0\0\0\0\0\0\0\0")
            );
            assert_eq!(
                name.range.offset,
                FileOffset::new((end - fixtures::section_size(cpu)) as u64)
            );
        }
    }
    assert!(matches!(
        analyze(fixtures::many_sections(0x0100_0007, false, count + 1, 0)),
        Err(FormatError::Limit {
            resource: "structure records",
            limit: MAX_FORMAT_RECORDS
        })
    ));
}

#[test]
fn macho_inline_preview_pressure_preserves_all_common_fields_and_raw_commands() {
    let sections = 2995;
    let build_commands = 1100;
    let cpu = 0x0100_0007;
    let thin = fixtures::many_sections(cpu, false, sections, build_commands);
    let end = thin.len();
    let image = analyze(thin).unwrap();
    assert_eq!(image.records.len(), MAX_FORMAT_RECORDS);
    let last_section = image
        .fields
        .iter()
        .find(|field| field.name == "Section[2995].Reserved3")
        .unwrap();
    assert_eq!(last_section.value, 0x89ab_cdef);
    let preview = image
        .fields
        .iter()
        .find(|field| field.name == "Command[257].Tool[15].Version")
        .expect("inline preview within the byte budget");
    assert_eq!(preview.value, 4111);
    assert_eq!(preview.range.len, 4);
    let last_command = record(&image, "Command[1100] LC_BUILD_VERSION");
    assert_eq!(
        last_command.record.offset,
        FileOffset::new((end - 152) as u64)
    );
    assert_eq!(last_command.record.len, 152);
    assert!(
        last_command
            .detail
            .contains("Command bytes remain available")
    );
    assert!(
        image
            .fields
            .iter()
            .any(|field| field.name == "Command[1100].Size")
    );
}

#[test]
fn dysymtab_at_the_structure_limit_keeps_fields_and_a_checked_file_claim() {
    let cpu = 7;
    let sections = (MAX_FORMAT_RECORDS - 3) as u32;
    let mut bytes = fixtures::many_sections(cpu, false, sections, 0);
    let payload = bytes.len() + 24 + 80 + 8;
    bytes.resize(payload + 52, 0);
    let mut symtab = [0; 24];
    put32(&mut symtab, 0, 2, false);
    put32(&mut symtab, 4, 24, false);
    fixtures::append_command(&mut bytes, cpu, false, &symtab);
    let mut dynamic = [0; 80];
    put32(&mut dynamic, 0, 0xb, false);
    put32(&mut dynamic, 4, 80, false);
    put32(&mut dynamic, 40, payload as u32, false);
    put32(&mut dynamic, 44, 1, false);
    let at = fixtures::append_command(&mut bytes, cpu, false, &dynamic);

    let image = analyze(bytes).unwrap();
    assert_eq!(image.records.len(), MAX_FORMAT_RECORDS);
    assert!(
        record(&image, "Command[2] LC_DYSYMTAB")
            .detail
            .contains("omitted 1 raw table rows")
    );
    assert!(
        record(&image, "Command[2] LC_DYSYMTAB")
            .detail
            .contains("decoded 0 of 1 entries before the structure-record limit")
    );
    let field = image
        .fields
        .iter()
        .find(|field| field.name == "Dysymtab.ModuleOffset")
        .unwrap();
    assert_eq!(field.value, payload as u64);
    assert_eq!(field.range.offset, FileOffset::new((at + 40) as u64));
    assert!(
        image
            .file_layout()
            .unwrap()
            .ranges()
            .contains(&ImageRange::File {
                range: FileRange {
                    offset: FileOffset::new(payload as u64),
                    len: 52,
                },
                kind: FileRangeKind::DeclaredFileData,
            })
    );
}

#[test]
fn fat_container_fields_do_not_displace_a_complete_thin_inventory() {
    let count = (MAX_FORMAT_RECORDS - 1) as u32;
    let thin = fixtures::many_sections(0x0100_0007, false, count, 0);
    let length = thin.len();
    let image = analyze(thin.clone()).unwrap();
    assert_eq!(image.fields.len(), 18 + 10 * count as usize);
    let mut fat = vec![0; 0x1000 + length];
    for (at, value) in [
        (0, 0xcafe_babe),
        (4, 1),
        (8, 0x0100_0007),
        (16, 0x1000),
        (20, length as u32),
        (24, 12),
    ] {
        put32(&mut fat, at, value, true);
    }
    fat[0x1000..].copy_from_slice(&thin);
    let universal = analyze(fat).unwrap();
    assert_eq!(universal.selected_slice, Some(0));
    assert_eq!(
        universal.header_field_count(),
        image.header_field_count() + 7
    );
    let mut member_fields = universal
        .header_fields()
        .filter(|field| !field.name.starts_with("Fat.") && !field.name.starts_with("Fat["));
    for field in image.header_fields() {
        let stored = member_fields.next().unwrap();
        assert_eq!(stored.name, field.name);
        assert_eq!(stored.value, field.value);
        assert_eq!(
            stored.range,
            FileRange {
                offset: FileOffset::new(field.range.offset.get() + 0x1000),
                len: field.range.len,
            }
        );
    }
    assert!(member_fields.next().is_none());
    let magic = universal
        .header_fields()
        .find(|field| field.name == "Fat.Magic")
        .unwrap();
    assert_eq!(
        magic.range,
        FileRange {
            offset: FileOffset::new(0),
            len: 4,
        }
    );
}

#[test]
fn macho_table_rows_keep_stored_values_and_point_at_their_records() {
    let cpu = 0x0100_0007;
    let image = analyze(object(cpu, false, &[[4, 0x0400_0002]])).unwrap();
    let sections = image.macho_sections();
    assert_eq!(
        sections
            .iter()
            .map(|row| (row.segment.as_str(), row.name.as_str()))
            .collect::<Vec<_>>(),
        [("__TEXT", "__text"), ("__DATA", "__data")]
    );
    // The stored alignment is a power of two and the attributes keep every bit.
    assert_eq!((sections[0].alignment, sections[0].flags), (2, 0x8000_0400));
    for row in sections {
        assert_eq!(image.records[row.record].kind, StructureKind::Section);
    }
    let segments = image.macho_segments();
    assert_eq!(segments.len(), 1);
    let segment = &segments[0];
    assert_eq!(
        (segment.sections, segment.max_protection, segment.protection),
        (2, 7, 7)
    );
    assert_eq!(
        image.records[segment.record].kind,
        StructureKind::LoadCommand
    );
}
