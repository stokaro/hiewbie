use super::*;
use crate::references::{ReferenceDomain, ReferenceKind};
use crate::{
    Command, Editor, MemorySource, ReferenceListProgress, SearchProgress, instructions::DecodeMode,
};

#[path = "../../../../tests/fixtures/netware_images.rs"]
mod fixture;
use fixture::{CODE, CUSTOM, DATA, ENTRY, EXIT, netware, put32};

fn offset(value: usize) -> FileOffset {
    FileOffset::new(value as u64)
}

fn range(start: usize, len: u64) -> FileRange {
    FileRange {
        offset: offset(start),
        len,
    }
}

fn inspect_bytes(bytes: Vec<u8>) -> Result<Option<Executable>, FormatError> {
    inspect(&mut Document::new(MemorySource::new(bytes)), None)
}

fn complete_reference_list(editor: &mut Editor<MemorySource>) -> ReferenceListProgress {
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: None,
        })
        .unwrap();
    (0..256)
        .map(|_| editor.step_reference_list(1).unwrap())
        .find(|progress| *progress != ReferenceListProgress::Scanning)
        .expect("NetWare reference list must finish")
}

#[test]
fn signature_and_type_discriminate_nlm_lan_and_dsk() {
    for (module_type, format, name) in [
        (0, BinaryFormat::Nlm, "FIXTURE.NLM"),
        (1, BinaryFormat::Lan, "FIXTURE.LAN"),
        (2, BinaryFormat::Dsk, "FIXTURE.DSK"),
    ] {
        let bytes = netware(module_type);
        let image = inspect_bytes(bytes.clone()).unwrap().unwrap();
        let header = image.netware.unwrap();
        assert_eq!(
            (image.format, image.machine, image.bitness),
            (format, Machine::X86, 32)
        );
        assert_eq!(header.module_name, name);
        assert_eq!(header.description, "Generated example");
        assert_eq!(header.code, Some(range(CODE, 0x20)));
        assert_eq!(header.data, Some(range(DATA, 0x10)));
        assert_eq!(header.custom, Some(range(CUSTOM, 8)));
        assert_eq!(header.exit, Some(offset(EXIT)));
        assert_eq!(header.bss_size, 0x30);
        assert_eq!(image.records[0].record, range(42, 8));
        assert_eq!(image.records[1].target, Some(range(DATA, 0x10)));
        assert_eq!(image.records[3].record, range(58, 4));
        assert_eq!(image.records[3].target, None);
        assert_eq!(image.records[4].target, Some(range(ENTRY, 1)));
        assert_eq!(image.records[5].target, Some(range(EXIT, 1)));
        for field in &image.fields {
            let position = field.range.offset.get() as usize;
            let width = field.range.len as usize;
            let mut stored = [0; 8];
            stored[..width].copy_from_slice(&bytes[position..position + width]);
            assert_eq!(field.value, u64::from_le_bytes(stored), "{}", field.name);
        }
    }
    let mut disguised = netware(2);
    disguised[37..40].copy_from_slice(b"LAN");
    assert_eq!(
        inspect_bytes(disguised).unwrap().unwrap().format,
        BinaryFormat::Dsk
    );
    let mut signature = netware(0);
    signature[23] = 0;
    assert!(inspect_bytes(signature).unwrap().is_none());

    let mut packed = netware(0);
    put32(&mut packed, 24, 0x84);
    put32(&mut packed, 42, 0x18800);
    put32(&mut packed, 50, 0x19a31);
    assert!(matches!(
        inspect_bytes(packed),
        Err(FormatError::Unsupported(
            "packed NetWare version 4 payload is opaque"
        ))
    ));
}

#[test]
fn netware_auxiliary_headers_keep_exact_fields_and_independent_loader_tables() {
    let first = fixture::AUXILIARY_START;
    for module_type in 0..=2 {
        let bytes = fixture::with_auxiliary(module_type);
        let image = inspect_bytes(bytes.clone()).unwrap().unwrap();
        let module = image.netware.as_ref().unwrap();
        assert_eq!(
            module.product_version,
            Some(NetWareVersion {
                major: 12,
                minor: 34,
                revision: 56,
                year: 2026,
                month: 12,
                day: 2,
            })
        );
        assert_eq!(module.libraries, ["TESTLIB", "DEMO"]);
        assert_eq!(
            image.va_to_file(VirtualAddress::new(4)),
            Ok(offset(ENTRY + 0x100))
        );
        for (name, at, size, detail) in [
            ("ProductVersion", first, 32, "12.34.56 2026-12-02"),
            ("Copyright", first + 32, 28, "generated notice"),
            (
                "Extended",
                first + 60,
                124,
                "Message and shared-loader metadata",
            ),
            (
                "CustomHeader",
                first + 184,
                28,
                "Vendor data stamp TestMeta",
            ),
        ] {
            let name = format!("NetWare.{name}");
            let record = image.records.iter().find(|row| row.name == name).unwrap();
            assert_eq!(record.record, range(at, size));
            assert_eq!(record.kind, StructureKind::Header);
            assert_eq!(record.status, StructureStatus::Interpreted);
            assert_eq!(record.target, None);
            assert_eq!(record.detail, detail);
        }
        for (name, at, value) in [
            ("Version", 24, 4),
            ("ProductVersion.Day", first + 28, 2),
            ("Extended.LanguageId", first + 68, 0x409),
            ("Extended.ProductId", first + 156, 12345),
            ("CustomHeader.DataOffset", first + 196, 0x2f5),
        ] {
            let name = format!("NetWare.{name}");
            let field = image
                .fields
                .iter()
                .find(|field| field.name == name)
                .unwrap();
            assert_eq!(field.range, range(at, 4), "{name}");
            assert_eq!(field.value, value, "{name}");
            assert_eq!(
                u64::from(u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())),
                value,
                "{name}"
            );
        }
    }
}

#[test]
fn netware_auxiliary_boundaries_preserve_the_fixed_header_and_prior_records() {
    let first = fixture::AUXILIARY_START;
    let version = [3, 5, 1, 2025, 5, 23];
    for field in [42, 70] {
        let mut bytes = fixture::with_product_version(0, version, false);
        put32(&mut bytes, field, (first + 16) as u32);
        if field == 70 {
            put32(&mut bytes, 74, 1);
            bytes[first + 16..first + 24].copy_from_slice(b"\x07TESTLIB");
        }
        let image = inspect_bytes(bytes).unwrap().unwrap();
        let module = image.netware.as_ref().unwrap();
        assert!(module.product_version.is_none());
        if field == 70 {
            assert_eq!(module.libraries, ["TESTLIB"]);
        }
        let record = image
            .records
            .iter()
            .find(|row| row.name == "NetWare.ProductVersion")
            .unwrap();
        assert_eq!(record.record, range(first, 8));
        assert_eq!(record.status, StructureStatus::Unsupported);
        assert!(record.detail.contains("crosses its data boundary"));
    }

    let mut copyright = fixture::with_product_version(0, version, true);
    copyright[first + 59] = b'!';
    let mut custom = fixture::with_auxiliary(0);
    put32(&mut custom, first + 192, u32::MAX);
    for (bytes, name, stamp_len) in [
        (copyright, "NetWare.Copyright", 10),
        (custom, "NetWare.CustomHeader", 8),
    ] {
        let image = inspect_bytes(bytes).unwrap().unwrap();
        assert!(image.netware.as_ref().unwrap().product_version.is_some());
        assert_eq!(
            image.netware.as_ref().unwrap().libraries,
            ["TESTLIB", "DEMO"]
        );
        let record = image.records.iter().find(|row| row.name == name).unwrap();
        assert_eq!(record.status, StructureStatus::Unsupported);
        assert_eq!(record.record.len, stamp_len);
    }
}

#[test]
fn netware_auxiliary_count_and_unknown_stamps_stop_without_scanning() {
    let first = fixture::AUXILIARY_START;
    let mut bytes = netware(0);
    for field in [46, 54, 66] {
        put32(&mut bytes, field, 0);
    }
    bytes.truncate(first);
    for _ in 0..33 {
        bytes.extend_from_slice(b"CuStHeAd\0\0\0\0");
    }
    let image = inspect_bytes(bytes).unwrap().unwrap();
    assert_eq!(
        image
            .records
            .iter()
            .filter(|row| row.name == "NetWare.CustomHeader")
            .count(),
        32
    );
    assert!(
        image
            .notes
            .iter()
            .any(|note| note.contains("count capped at 32"))
    );

    let mut bytes = fixture::with_product_version(0, [1, 0, 0, 0, 0, 0], false);
    bytes.copy_within(first..first + 32, first + 16);
    bytes[first..first + 8].copy_from_slice(b"Unknown!");
    let image = inspect_bytes(bytes).unwrap().unwrap();
    assert!(image.netware.unwrap().product_version.is_none());
}

#[test]
fn entry_and_near_branch_are_code_relative_but_data_has_only_file_offsets() {
    let mut editor = Editor::new(Document::new(MemorySource::new(netware(1))), false);
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.cursor(), offset(ENTRY));
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_32));
    let code = editor.code_rows(1).unwrap();
    assert_eq!(code[0].instruction.address.get(), 4);
    assert_eq!(code[0].instruction.direct_branch.unwrap().address.get(), 10);
    let image = editor.executable().unwrap();
    assert_eq!(image.file_to_va(offset(DATA)), Err(AddressError::Unmapped));
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x20)),
        Err(AddressError::Unmapped)
    );
    let data = image.structure_ref(1).unwrap();
    let bss = image.structure_ref(3).unwrap();
    assert!(editor.dispatch(Command::GotoStructure(bss)).is_err());
    editor.dispatch(Command::GotoStructure(data)).unwrap();
    assert_eq!(editor.cursor(), offset(DATA));
    editor.goto_expression(".A").unwrap();
    assert_eq!(editor.cursor(), offset(CODE + 0x0a));
    assert!(!editor.document().is_dirty());

    let mut bytes = netware(1);
    bytes[ENTRY + 1] = 0x7f; // Stored relative destination is past all code bytes.
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::GotoEntry).unwrap();
    let code = editor.code_rows(1).unwrap();
    assert!(code[0].instruction.direct_branch.is_none());
    assert!(code[0].branch_number.is_none());
}

#[test]
fn malformed_headers_fail_locally_and_unbacked_procedures_remain_visible() {
    for (at, value, reason) in [
        (24, 5, "version"),
        (122, 11, "module type"),
        (42, 145, "inside the header"),
        (46, u32::MAX, "out-of-range"),
        (50, CODE as u32 + 0x10, "overlapping"),
        (62, DATA as u32 + 1, "overlapping"),
    ] {
        let mut bytes = netware(0);
        put32(&mut bytes, at, value);
        let error = inspect_bytes(bytes).unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
    }
    for (at, byte, reason) in [
        (28, 255, "module name"),
        (40, b'Z', "module name"),
        (130, 255, "text exceeds"),
        (148, b'Z', "text terminator"),
    ] {
        let mut bytes = netware(0);
        bytes[at] = byte;
        let error = inspect_bytes(bytes).unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
    }
    let mut bytes = netware(0);
    bytes.truncate(132);
    assert!(inspect_bytes(bytes).is_err());

    let mut bytes = netware(0);
    put32(&mut bytes, 110, 0x20);
    put32(&mut bytes, 114, 0x21);
    let image = inspect_bytes(bytes).unwrap().unwrap();
    assert!(image.entry.is_none() && image.netware.unwrap().exit.is_none());
    assert!(image.records[4].detail.contains("outside backed code"));
    assert!(image.records[5].target.is_none());
}

#[test]
fn loader_records_keep_names_sites_and_destinations_distinct() {
    for module_type in 0..=2 {
        let bytes = fixture::with_loader(module_type);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        let module = image.netware.as_ref().unwrap();
        assert_eq!(module.libraries, ["TESTLIB", "DEMO"]);
        assert_eq!(module.unload, Some(offset(CODE + 0x18)));
        let loader_records = &image.records[7..];
        let expected = [
            ("Autoload TESTLIB", range(0x160, 8), None),
            ("Autoload DEMO", range(0x168, 5), None),
            ("Local fixup", range(0x180, 4), Some(range(CODE + 0x14, 4))),
            (
                "Local fixup destination",
                range(CODE + 0x14, 4),
                Some(range(DATA + 1, 1)),
            ),
            ("Local fixup", range(0x184, 4), Some(range(DATA + 4, 4))),
            (
                "Local fixup destination",
                range(DATA + 4, 4),
                Some(range(ENTRY, 1)),
            ),
            ("Import Import", range(0x198, 19), None),
            (
                "Import site Import",
                range(0x1a3, 4),
                Some(range(CODE + 0x1c, 4)),
            ),
            (
                "Import site Import",
                range(0x1a7, 4),
                Some(range(DATA + 0x0c, 4)),
            ),
            ("Public Start", range(0x1c0, 10), Some(range(ENTRY, 1))),
            ("Public Data", range(0x1ca, 9), Some(range(DATA + 4, 1))),
            ("Debug Var", range(0x1e0, 9), Some(range(DATA + 8, 1))),
            ("Debug Quit", range(0x1e9, 10), Some(range(EXIT, 1))),
        ];
        assert_eq!(loader_records.len(), expected.len());
        let refs = expected.map(|(name, raw, target)| {
            let (index, record) = image
                .records
                .iter()
                .enumerate()
                .find(|(_, record)| record.record == raw && record.name == name)
                .unwrap();
            assert_eq!(record.target, target, "{name}");
            assert_eq!(record.status, StructureStatus::Interpreted, "{name}");
            (image.structure_ref(index).unwrap(), raw, target)
        });
        assert!(loader_records[7].detail.contains("PC-relative external"));
        assert!(loader_records[8].detail.contains("absolute external"));
        for (reference, raw, target) in refs {
            editor
                .dispatch(Command::GotoStructureRecord(reference))
                .unwrap();
            assert_eq!(editor.cursor(), raw.offset);
            let jump = editor.dispatch(Command::GotoStructure(reference));
            if let Some(target) = target {
                jump.unwrap();
                assert_eq!(editor.cursor(), target.offset);
            } else {
                assert!(jump.is_err());
                assert_eq!(editor.cursor(), raw.offset);
            }
        }
        let mut current = vec![0; bytes.len()];
        assert_eq!(
            editor
                .document_mut()
                .read_at(offset(0), &mut current)
                .unwrap(),
            bytes.len()
        );
        assert_eq!(current, bytes);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn netware_references_join_unmodified_branches_and_checked_local_fixups() {
    for (module, bytewise) in [(0, false), (1, true), (2, false)] {
        let file = fixture::with_code_references(module);
        let mut editor = Editor::new(Document::new(MemorySource::new(file)), false);
        editor
            .dispatch(Command::SetMode(crate::ViewMode::Code))
            .unwrap();
        editor.dispatch(Command::Goto(offset(CODE + 0x1b))).unwrap();
        assert!(editor.code_rows(1).unwrap()[0].branch_target().is_none());
        assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
        assert_eq!(editor.cursor(), offset(CODE + 0x1b));
        assert!(editor.dispatch(Command::ReturnBranch).is_err());

        editor.dispatch(Command::Goto(offset(CODE + 0xc))).unwrap();
        assert!(editor.code_rows(1).unwrap()[0].branch_target().is_some());
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), offset(ENTRY));
        if bytewise {
            editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
        }
        assert_eq!(
            complete_reference_list(&mut editor),
            ReferenceListProgress::Complete
        );
        let list = editor.reference_list().unwrap();
        assert_eq!(list.query().domain, ReferenceDomain::NetWareCode);
        assert_eq!(list.query().bytewise, bytewise);
        assert_eq!(
            list.hits()
                .iter()
                .map(|hit| (hit.source, hit.kind))
                .collect::<Vec<_>>(),
            [
                (range(CODE + 0xc, 5), ReferenceKind::Branch),
                (
                    range(CODE + 0x14, 4),
                    ReferenceKind::Relocation {
                        record: range(0x180, 4)
                    }
                ),
                (
                    range(DATA + 4, 4),
                    ReferenceKind::Relocation {
                        record: range(0x184, 4)
                    }
                ),
            ]
        );
        assert_eq!(list.hits()[2].bytes(), &[4, 0, 0, 0]);
        assert_eq!(list.hits()[2].destination, VirtualAddress::new(4));
        editor.dispatch(Command::FollowReferenceHit(2)).unwrap();
        assert_eq!(editor.cursor(), offset(DATA + 4));
        assert_eq!(editor.mode(), crate::ViewMode::Hex);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), offset(ENTRY));
    }
}

#[test]
fn netware_overlapping_and_truncated_fixups_cannot_produce_a_reference() {
    for duplicate in [true, false] {
        let mut file = fixture::with_code_references(0);
        if duplicate {
            // External absolute binding overlaps the code-base data fixup.
            put32(&mut file, 0x1a7, 0x80000006);
        } else {
            // The import count exceeds the checked table extent.
            put32(&mut file, 0x19f, 20);
        }
        let mut editor = Editor::new(Document::new(MemorySource::new(file)), false);
        editor
            .dispatch(Command::SetMode(crate::ViewMode::Hex))
            .unwrap();
        editor.dispatch(Command::Goto(offset(ENTRY))).unwrap();
        assert_eq!(
            complete_reference_list(&mut editor),
            ReferenceListProgress::Incomplete
        );
        let list = editor.reference_list().unwrap();
        let hit_offsets: Vec<_> = list.hits().iter().map(|hit| hit.source.offset).collect();
        assert_eq!(
            hit_offsets,
            if duplicate {
                vec![offset(CODE + 0xc), offset(CODE + 0x14)]
            } else {
                vec![]
            }
        );
        let image = editor.executable().unwrap();
        let conflicted = image
            .records
            .iter()
            .find(|row| row.record == range(DATA + 4, 4))
            .unwrap();
        assert_eq!(conflicted.target, None);
        let record = image
            .records
            .iter()
            .find(|row| row.record == range(0x184, 4))
            .unwrap();
        assert_eq!(record.target, Some(range(DATA + 4, 4)));
        assert_eq!(editor.cursor(), offset(ENTRY));
    }
}

#[test]
fn netware_references_cancel_repeat_and_refresh_after_an_edited_pointer() {
    let file = fixture::with_code_references(0);
    let mut editor = Editor::new(Document::new(MemorySource::new(file)), false);
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Code))
        .unwrap();
    editor.dispatch(Command::Goto(offset(ENTRY))).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert!(matches!(
        editor.step_search(1).unwrap(),
        Some(SearchProgress::Pending { .. })
    ));
    editor.cancel_search();
    assert_eq!(editor.cursor(), offset(ENTRY));
    assert_eq!(editor.step_search(1).unwrap(), None);

    editor.dispatch(Command::FindReferences).unwrap();
    for (index, expected) in [CODE + 0xc, CODE + 0x14, DATA + 4].into_iter().enumerate() {
        let result = (0..256)
            .filter_map(|_| editor.step_search(1).unwrap())
            .find(|progress| !matches!(progress, SearchProgress::Pending { .. }));
        assert_eq!(result, Some(SearchProgress::Found(offset(expected))));
        if index < 2 {
            editor.dispatch(Command::NextReference).unwrap();
        }
    }

    editor.dispatch(Command::Goto(offset(ENTRY))).unwrap();
    assert_eq!(
        complete_reference_list(&mut editor),
        ReferenceListProgress::Complete
    );
    editor
        .document_mut()
        .overwrite(offset(DATA + 4), &[8])
        .unwrap();
    assert!(editor.dispatch(Command::FollowReferenceHit(2)).is_err());
    assert_eq!(editor.cursor(), offset(ENTRY));
    assert_eq!(
        complete_reference_list(&mut editor),
        ReferenceListProgress::Complete
    );
    assert_eq!(editor.reference_list().unwrap().hits().len(), 2);
    assert!(editor.document_mut().undo().unwrap());
    assert!(editor.reference_list().is_none());
    assert_eq!(
        complete_reference_list(&mut editor),
        ReferenceListProgress::Complete
    );
    assert_eq!(
        editor.reference_list().unwrap().hits()[2].bytes(),
        &[4, 0, 0, 0]
    );
}

#[test]
fn invalid_netware_directories_leave_other_tables_and_raw_bytes_available() {
    for (field, value, note, surviving_name) in [
        (70, CODE as u32, "NetWare autoload", "Public Start"),
        (78, 0x160, "NetWare fixups", "Debug Quit"),
        (0x19f, u32::MAX, "NetWare imports", "Public Start"),
        (98, 24, "NetWare public symbols", "Debug Quit"),
        (102, 0x20f, "NetWare debug symbols", "Public Start"),
    ] {
        let mut bytes = fixture::with_loader(0);
        put32(&mut bytes, field, value);
        let image = inspect_bytes(bytes).unwrap().unwrap();
        assert!(
            image.notes.iter().any(|message| message.starts_with(note)),
            "{note}"
        );
        assert!(
            image
                .records
                .iter()
                .any(|record| record.name == surviving_name)
        );
        assert_eq!(image.entry, Some(VirtualAddress::new(4)));
    }
    let mut bytes = fixture::with_loader(0);
    put32(&mut bytes, 0x180, 0x4000001f);
    put32(&mut bytes, 0x1c6, 0x80000020);
    bytes[0x1e0] = 2;
    let image = inspect_bytes(bytes).unwrap().unwrap();
    let record_at = |at| {
        image
            .records
            .iter()
            .find(|record| record.record.offset == offset(at))
            .unwrap()
    };
    assert_eq!(record_at(0x180).status, StructureStatus::Unsupported);
    assert_eq!(record_at(0x180).record, range(0x180, 4));
    assert_eq!(record_at(0x180).target, None);
    assert_eq!(record_at(0x1c0).target, None);
    assert_eq!(record_at(0x1e0).target, None);
    assert!(record_at(0x1e0).detail.starts_with("absolute"));
}

#[test]
fn shared_netware_symbols_keep_unresolved_imports_and_dependencies_navigable_as_records() {
    use crate::symbols::{SymbolKind, SymbolTarget};

    let mut editor = Editor::new(
        Document::new(MemorySource::new(fixture::with_loader(0))),
        false,
    );
    editor.refresh_symbols();
    let symbols = editor.symbols().unwrap();
    assert_eq!(symbols.entries.len(), 7);
    assert_eq!(symbols.dependencies.len(), 2);
    assert_eq!(symbols.dependencies[0].name, "TESTLIB");
    assert_eq!(symbols.dependencies[0].record, range(0x160, 8));
    let cases = [
        ("DEMO", SymbolKind::Dependency, 0x168, None),
        ("Import", SymbolKind::Import, 0x198, None),
        ("Start", SymbolKind::Export, 0x1c0, Some(ENTRY)),
        ("Var", SymbolKind::Defined, 0x1e0, Some(DATA + 8)),
    ];
    let selections = cases.map(|(name, kind, raw, target)| {
        let (index, symbol) = symbols
            .entries
            .iter()
            .enumerate()
            .find(|(_, symbol)| symbol.name == name)
            .unwrap();
        assert_eq!(symbol.kind, kind);
        assert_eq!(
            symbol.target,
            target.map_or(SymbolTarget::Unavailable, |at| SymbolTarget::File(offset(
                at
            )))
        );
        (index, raw, target)
    });
    for (index, raw, target) in selections {
        editor.dispatch(Command::GotoSymbolRecord(index)).unwrap();
        assert_eq!(editor.cursor(), offset(raw));
        let result = editor.dispatch(Command::GotoSymbol(index));
        if let Some(target) = target {
            result.unwrap();
            assert_eq!(editor.cursor(), offset(target));
        } else {
            assert!(result.is_err());
            assert_eq!(editor.cursor(), offset(raw));
        }
    }
}

/// The tolerant reading of a module that strict parsing refuses (UX
/// register HDR-05).
fn inspected(bytes: Vec<u8>) -> (BinaryFormat, HeaderInspection) {
    let mut document = Document::new(MemorySource::new(bytes));
    let problem = inspect(&mut document, None).unwrap_err().to_string();
    let mut image = inspect_header(&mut document, &problem).unwrap().unwrap();
    assert!(image.fields.is_empty() && image.regions.is_empty() && image.entry.is_none());
    assert!(image.netware.is_none());
    let inspection = *image.inspection.take().unwrap();
    assert_eq!(inspection.problem, problem);
    (image.format, inspection)
}

fn state<'a>(inspection: &'a HeaderInspection, name: &str) -> &'a FieldState {
    &inspection.field(name).unwrap().state
}

#[test]
fn overlapping_netware_payloads_keep_the_header_and_entry() {
    let mut bytes = netware(1);
    // The data starts inside the code.
    put32(&mut bytes, 50, CODE as u32 + 0x10);
    let (format, inspection) = inspected(bytes);
    assert_eq!(format, BinaryFormat::Lan);
    assert!(
        inspection.problem.contains("overlapping"),
        "{}",
        inspection.problem
    );
    assert_eq!(
        *state(&inspection, "NetWare.DataOffset"),
        FieldState::Invalid("overlaps another payload")
    );
    assert_eq!(inspection.valid("NetWare.CodeOffset"), Some(CODE as u64));
    assert_eq!(
        inspection.valid("NetWare.CustomOffset"),
        Some(CUSTOM as u64)
    );
    assert_eq!(inspection.valid("NetWare.StackSize"), Some(0x1000));
    assert_eq!(inspection.valid("NetWare.ThreadNameLength"), Some(0));
    assert_eq!(
        inspection.field("NetWare.ModuleName").unwrap().bytes[..11],
        b"FIXTURE.LAN".map(Some)
    );
    assert_eq!(inspection.entry, Some(offset(ENTRY)));
    assert_eq!(inspection.entry_problem, None);
}

#[test]
fn netware_values_that_fail_their_checks_are_invalid() {
    let mut bytes = netware(0);
    put32(&mut bytes, 24, 5);
    put32(&mut bytes, 122, 9);
    bytes[28] = 13;
    // The code starts inside the variable header, and the custom data ends
    // past the end of the file.
    put32(&mut bytes, 42, 0x90);
    put32(&mut bytes, 66, 0x100);
    bytes[148] = b'!';
    let (format, inspection) = inspected(bytes);
    assert_eq!(format, BinaryFormat::Nlm);
    for (name, reason) in [
        ("NetWare.Version", "is not version 4"),
        ("NetWare.ModuleType", "is not a generic, LAN or disk module"),
        ("NetWare.ModuleNameLength", "is not 1 to 12"),
        ("NetWare.CodeOffset", "starts inside the header"),
        ("NetWare.CustomSize", "ends past the end of the file"),
        (
            "NetWare.Description",
            "does not end with a zero after its length",
        ),
    ] {
        assert_eq!(
            *state(&inspection, name),
            FieldState::Invalid(reason),
            "{name}"
        );
    }
    assert_eq!(inspection.valid("NetWare.DataOffset"), Some(DATA as u64));
    assert_eq!(
        inspection.entry_problem,
        Some("Only a version 4 header has a checked start procedure")
    );

    // Neither a packed module nor another version gets an entry from the
    // stored start offset (H21-07).
    let mut packed = netware(0);
    put32(&mut packed, 24, 0x84);
    let mut other = netware(0);
    put32(&mut other, 24, 5);
    for (bytes, reason, problem) in [
        (
            packed,
            "marks a packed module, whose payload is opaque",
            "The start procedure of a packed module is not stored",
        ),
        (
            other,
            "is not version 4",
            "Only a version 4 header has a checked start procedure",
        ),
    ] {
        let (_, inspection) = inspected(bytes);
        assert_eq!(
            *state(&inspection, "NetWare.Version"),
            FieldState::Invalid(reason)
        );
        assert_eq!(inspection.entry, None);
        assert_eq!(inspection.entry_problem, Some(problem));
    }

    // A text length past its limit leaves the later fields unplaced.
    let mut long = netware(0);
    long[130] = 128;
    let (_, inspection) = inspected(long);
    assert_eq!(
        *state(&inspection, "NetWare.DescriptionLength"),
        FieldState::Invalid("exceeds its field limit")
    );
    assert!(inspection.field("NetWare.StackSize").is_none());
    // The code still lies past the fixed header.
    assert_eq!(inspection.entry, Some(offset(ENTRY)));
}

#[test]
fn a_truncated_netware_header_marks_missing_bytes() {
    let mut bytes = netware(2);
    bytes.truncate(150);
    let (format, inspection) = inspected(bytes);
    assert_eq!(format, BinaryFormat::Dsk);
    let stack = inspection.field("NetWare.StackSize").unwrap();
    assert_eq!(stack.state, FieldState::Incomplete);
    assert_eq!(stack.hex(), "??????00");
    assert_eq!(
        *state(&inspection, "NetWare.ScreenNameLength"),
        FieldState::Unavailable
    );
    assert!(inspection.field("NetWare.ThreadNameLength").is_none());
    assert_eq!(
        *state(&inspection, "NetWare.CodeSize"),
        FieldState::Invalid("ends past the end of the file")
    );
    assert_eq!(
        inspection.entry_problem,
        Some("The code offset or size is not stored or not valid")
    );

    let mut short = netware(0);
    short.truncate(100);
    let (_, inspection) = inspected(short);
    assert_eq!(
        inspection.field("NetWare.PublicCount").unwrap().hex(),
        "????0000"
    );
    assert_eq!(
        *state(&inspection, "NetWare.EntryCodeOffset"),
        FieldState::Unavailable
    );
    assert_eq!(
        *state(&inspection, "NetWare.DescriptionLength"),
        FieldState::Unavailable
    );
    assert_eq!(
        inspection.entry_problem,
        Some("The start offset is not stored or not valid")
    );
}

#[test]
fn a_netware_product_version_after_a_failing_header_is_read() {
    let mut bytes = netware(0);
    put32(&mut bytes, 122, 9);
    let at = 0xa6;
    bytes[at..at + 8].copy_from_slice(b"VeRsIoN#");
    for (index, value) in [5, 1, 2, 1998, 7, 21].into_iter().enumerate() {
        put32(&mut bytes, at + 8 + index * 4, value);
    }
    let (_, inspection) = inspected(bytes);
    assert_eq!(inspection.valid("NetWare.ProductVersion.Major"), Some(5));
    assert_eq!(inspection.valid("NetWare.ProductVersion.Year"), Some(1998));
    assert_eq!(
        inspection
            .field("NetWare.ProductVersion.Day")
            .unwrap()
            .range
            .offset,
        offset(at + 28)
    );
}
