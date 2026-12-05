//! Known-answer checks for the two NetWare SHARELIB storage layouts.

use super::netware_fixture as f;
use hiewbie_core::formats::{
    Executable, FileRange, FormatError, StructureRecord, StructureStatus, VirtualAddress, inspect,
};
use hiewbie_core::symbols::{self, SymbolTarget};
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ReferenceDomain, ReferenceKind,
    ReferenceListProgress, SearchProgress, ViewMode,
};

fn file(at: usize) -> FileOffset {
    FileOffset::new(at as u64)
}

fn span(at: usize, len: u64) -> FileRange {
    FileRange {
        offset: file(at),
        len,
    }
}

fn record<'a>(image: &'a Executable, name: &str) -> &'a StructureRecord {
    image
        .records
        .iter()
        .find(|row| row.name == name)
        .unwrap_or_else(|| panic!("missing {name}: {:?}", image.notes))
}

pub fn check_packed() -> usize {
    let mut bytes = f::netware(0);
    f::put32(&mut bytes, 24, 0x84);
    f::put32(&mut bytes, 42, 0x18800);
    f::put32(&mut bytes, 50, 0x19a31);
    let mut document = Document::new(MemorySource::new(bytes.clone()));
    assert!(matches!(
        inspect(&mut document, None),
        Err(FormatError::Unsupported(
            "packed NetWare version 4 payload is opaque"
        ))
    ));
    let mut editor = Editor::new(document, false);
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    assert_eq!(editor.document().source().as_slice(), &bytes);
    assert!(!editor.document().is_dirty());
    1
}

pub fn check_shared() -> usize {
    for (kind, embedded) in [(0, true), (1, false), (2, true)] {
        let (bytes, base) = f::with_shared(kind, embedded);
        let mut document = Document::new(MemorySource::new(bytes.clone()));
        let image = inspect(&mut document, None).unwrap().unwrap();
        let header = image
            .records
            .iter()
            .find(|row| row.name == "Embedded shared NetWare header");
        assert_eq!(
            header.map(|row| row.record),
            embedded.then(|| span(f::SHARED_START, 130))
        );
        assert_eq!(image.entry, Some(VirtualAddress::new(4)));
        assert_eq!(
            image.va_to_file(VirtualAddress::new(4)),
            Ok(file(f::ENTRY + 0x100))
        );
        assert!(image.file_to_va(file(base + f::ENTRY)).is_err());
        for (index, name, start, len) in [
            (0, "Shared code", f::CODE, 0x20),
            (1, "Shared initialized data", f::DATA, 0x10),
            (2, "Shared fixup table", 0x180, 8),
            (3, "Shared import table", 0x198, 19),
            (4, "Shared public table", 0x1c0, 19),
            (5, "Shared debug table", 0x1e0, 19),
        ] {
            let row = record(&image, name);
            assert_eq!(row.record, span(f::SHARED_DESCRIPTOR + index * 8, 8));
            assert_eq!(row.target, Some(span(base + start, len)), "{name}");
            assert_eq!(row.status, StructureStatus::Interpreted);
        }
        for (name, source, target, len) in [
            (
                "Shared initialization",
                f::SHARED_DESCRIPTOR + 48,
                base + f::ENTRY,
                1,
            ),
            ("Shared exit", f::SHARED_DESCRIPTOR + 52, base + f::EXIT, 1),
            ("Shared local fixup", base + 0x180, base + f::CODE + 0x14, 4),
            (
                "Shared local fixup destination",
                base + f::CODE + 0x14,
                base + f::DATA + 1,
                1,
            ),
            (
                "Shared import site Extern",
                base + 0x1a3,
                base + f::CODE + 0x1c,
                4,
            ),
            ("Shared public Child", base + 0x1c0, base + f::ENTRY, 1),
            ("Shared debug Var", base + 0x1e0, base + f::DATA + 8, 1),
        ] {
            let row = record(&image, name);
            assert_eq!(row.record.offset, file(source));
            assert_eq!(row.target, Some(span(target, len)), "{name}");
        }
        let symbols = symbols::inspect(&mut document, &image).unwrap();
        for (name, source, len, target) in [
            ("Extern", 0x198, 19, SymbolTarget::Unavailable),
            (
                "Child",
                0x1c0,
                10,
                SymbolTarget::File(file(base + f::ENTRY)),
            ),
        ] {
            let item = symbols.entries.iter().find(|row| row.name == name).unwrap();
            assert_eq!(item.record, span(base + source, len));
            assert_eq!(item.target, target);
            assert!(item.detail.contains("Shared module"));
        }
        let index = image
            .records
            .iter()
            .position(|row| row.name == "Shared code")
            .unwrap();
        let reference = image.structure_ref(index).unwrap();
        let mut editor = Editor::new(document, false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor.dispatch(Command::GotoStructure(reference)).unwrap();
        assert_eq!(editor.cursor(), file(base + f::CODE));
        editor
            .dispatch(Command::GotoStructureRecord(reference))
            .unwrap();
        assert_eq!(editor.cursor(), file(f::SHARED_DESCRIPTOR));
        assert_eq!(editor.document().source().as_slice(), &bytes);
        assert!(!editor.document().is_dirty());
    }
    let (original, base) = f::with_shared(0, true);
    for (field, value, affected, preserved) in [
        (
            f::SHARED_DESCRIPTOR,
            0x200,
            "Shared code",
            "Shared initialized data",
        ),
        (
            f::SHARED_DESCRIPTOR + 20,
            u32::MAX,
            "Shared fixup table",
            "Shared debug table",
        ),
        (
            f::SHARED_DESCRIPTOR + 12,
            0xffff,
            "Shared initialized data",
            "Shared public table",
        ),
        (
            f::SHARED_DESCRIPTOR + 48,
            0x20,
            "Shared initialization",
            "Shared exit",
        ),
        (base + 24, 5, "Shared code", "Initialized data"),
    ] {
        let mut bytes = original.clone();
        f::put32(&mut bytes, field, value);
        let image = inspect(&mut Document::new(MemorySource::new(bytes)), None)
            .unwrap()
            .unwrap();
        let row = record(&image, affected);
        assert_eq!(row.status, StructureStatus::Unsupported);
        assert_eq!(row.target, None);
        assert!(record(&image, preserved).target.is_some());
        assert!(record(&image, "Entry").target.is_some());
    }
    let (mut bytes, base) = f::with_shared(0, false);
    f::put32(
        &mut bytes,
        f::SHARED_DESCRIPTOR + 8,
        (base + f::CODE + 4) as u32,
    );
    let image = inspect(&mut Document::new(MemorySource::new(bytes)), None)
        .unwrap()
        .unwrap();
    assert!(record(&image, "Shared code").target.is_none());
    assert!(record(&image, "Shared initialized data").target.is_none());
    assert!(record(&image, "Shared import table").target.is_some());
    let (mut bytes, base) = f::with_shared(0, false);
    f::put32(&mut bytes, f::SHARED_DESCRIPTOR + 32, (base + 0x198) as u32);
    let image = inspect(&mut Document::new(MemorySource::new(bytes)), None)
        .unwrap()
        .unwrap();
    assert!(record(&image, "Shared import table").target.is_none());
    assert!(record(&image, "Shared public table").target.is_none());
    assert!(record(&image, "Shared debug table").target.is_some());

    // The first two ranges start in vendor data and the longer one also
    // claims shared code. The third starts before host data, and the public
    // record crosses into its rejected shared extent.
    for (data, length, table, checked_code) in [
        (0x2f5, 0x10, 0x2fc, true),
        (0x2f5, 0x40, 0x2fc, false),
        (0x227, 0x0d, 0x221, true),
    ] {
        let (mut bytes, base) = f::with_shared(0, false);
        f::put32(&mut bytes, f::SHARED_DESCRIPTOR + 8, data);
        f::put32(&mut bytes, f::SHARED_DESCRIPTOR + 12, length);
        f::put32(&mut bytes, f::SHARED_DESCRIPTOR + 32, table as u32);
        f::put32(&mut bytes, f::SHARED_DESCRIPTOR + 36, 1);
        bytes[table..table + 5].copy_from_slice(b"\x04Bait");
        f::put32(&mut bytes, table + 5, 0x8000_0004);
        let mut document = Document::new(MemorySource::new(bytes.clone()));
        let image = inspect(&mut document, None).unwrap().unwrap();
        assert_eq!(
            record(&image, "Shared code").target,
            checked_code.then(|| span(base + f::CODE, 0x20))
        );
        assert_eq!(record(&image, "Shared initialized data").target, None);
        assert_eq!(record(&image, "Shared public table").target, None);
        assert_eq!(
            record(&image, "Shared debug table").target,
            Some(span(base + 0x1e0, 19))
        );
        assert_eq!(
            record(&image, "Entry").target,
            Some(span(f::ENTRY + 0x100, 1))
        );
        let symbols = symbols::inspect(&mut document, &image).unwrap();
        assert!(symbols.entries.iter().all(|symbol| symbol.name != "Bait"));
        let index = image
            .records
            .iter()
            .position(|row| row.name == "Shared public table")
            .unwrap();
        let reference = image.structure_ref(index).unwrap();
        let mut editor = Editor::new(document, false);
        editor
            .dispatch(Command::Goto(file(f::ENTRY + 0x100)))
            .unwrap();
        assert!(editor.dispatch(Command::GotoStructure(reference)).is_err());
        assert_eq!(editor.cursor(), file(f::ENTRY + 0x100));
        editor
            .dispatch(Command::GotoStructureRecord(reference))
            .unwrap();
        assert_eq!(editor.cursor(), file(f::SHARED_DESCRIPTOR + 32));
        assert_eq!(editor.document().source().as_slice(), &bytes);
        assert!(!editor.document().is_dirty());
    }
    13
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

pub fn check_file_references() -> usize {
    for (module, embedded) in [(0, true), (1, false), (2, true)] {
        let (bytes, shared) = f::with_shared(module, embedded);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        for (target, site, record, stored) in [
            (f::DATA + 0x101, f::CODE + 0x114, 0x280, 1_u32),
            (
                shared + f::DATA + 1,
                shared + f::CODE + 0x14,
                shared + 0x180,
                1,
            ),
            (shared + f::ENTRY, shared + f::DATA + 4, shared + 0x184, 4),
        ] {
            editor.dispatch(Command::Goto(file(target))).unwrap();
            for bytewise in [false, true] {
                assert_eq!(
                    complete_reference_list(&mut editor),
                    ReferenceListProgress::Complete
                );
                let list = editor.reference_list().unwrap();
                assert_eq!(list.query().domain, ReferenceDomain::NetWareFile);
                assert_eq!(
                    list.query().destination_label(),
                    format!("NetWare file+{target:X}")
                );
                assert_eq!(list.query().bytewise, bytewise);
                assert!(list.query().source_modes().is_empty());
                let [hit] = list.hits() else {
                    panic!("expected one checked local fixup")
                };
                assert_eq!(hit.source, span(site, 4));
                assert_eq!(
                    hit.kind,
                    ReferenceKind::Relocation {
                        record: span(record, 4)
                    }
                );
                assert_eq!(hit.bytes(), stored.to_le_bytes());
                editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
                assert_eq!(
                    (editor.cursor(), editor.mode()),
                    (file(site), ViewMode::Hex)
                );
                editor.dispatch(Command::ReturnNavigation).unwrap();
                assert_eq!(editor.cursor(), file(target));
                editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
                editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
                editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
            }
        }
        editor
            .dispatch(Command::Goto(file(shared + f::ENTRY)))
            .unwrap();
        editor
            .document_mut()
            .overwrite(file(shared + f::DATA + 4), &[8])
            .unwrap();
        assert!(editor.reference_list().is_none());
        assert_eq!(
            complete_reference_list(&mut editor),
            ReferenceListProgress::Complete
        );
        assert!(editor.reference_list().unwrap().hits().is_empty());
        assert!(editor.document_mut().undo().unwrap());
        assert_eq!(
            complete_reference_list(&mut editor),
            ReferenceListProgress::Complete
        );
        assert_eq!(
            editor.reference_list().unwrap().hits()[0].source.offset,
            file(shared + f::DATA + 4)
        );
        assert!(!editor.document().is_dirty());
    }
    21 + check_damaged_shared_writes() + check_file_reference_repeat()
}

fn check_damaged_shared_writes() -> usize {
    for conflict in [true, false] {
        let (mut bytes, shared) = f::with_shared(0, true);
        if conflict {
            f::put32(&mut bytes, shared + 0x1a7, 0x80000006);
        } else {
            f::put32(&mut bytes, shared + 0x19f, 20);
        }
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor
            .dispatch(Command::Goto(file(shared + f::ENTRY)))
            .unwrap();
        assert_eq!(
            complete_reference_list(&mut editor),
            ReferenceListProgress::Incomplete
        );
        assert!(editor.reference_list().unwrap().hits().is_empty());
        assert_eq!(editor.cursor(), file(shared + f::ENTRY));
        let image = editor.executable().unwrap();
        let source = image
            .records
            .iter()
            .find(|row| row.record == span(shared + f::DATA + 4, 4))
            .unwrap();
        assert!(source.target.is_none());
        let record = image
            .records
            .iter()
            .find(|row| row.record == span(shared + 0x184, 4))
            .unwrap();
        assert_eq!(record.target, Some(span(shared + f::DATA + 4, 4)));

        editor
            .dispatch(Command::Goto(file(f::ENTRY + 0x100)))
            .unwrap();
        assert_eq!(
            complete_reference_list(&mut editor),
            ReferenceListProgress::Complete
        );
        let [hit] = editor.reference_list().unwrap().hits() else {
            panic!("expected intact host fixup")
        };
        assert_eq!(hit.source, span(f::DATA + 0x104, 4));
        if conflict {
            editor
                .dispatch(Command::Goto(file(shared + f::DATA + 1)))
                .unwrap();
            assert_eq!(
                complete_reference_list(&mut editor),
                ReferenceListProgress::Incomplete
            );
            assert_eq!(
                editor.reference_list().unwrap().hits()[0].source,
                span(shared + f::CODE + 0x14, 4)
            );
        }
    }
    2
}

fn check_file_reference_repeat() -> usize {
    let (mut bytes, base) = f::with_shared(0, false);
    f::put32(&mut bytes, base + 0x180, 0xc0000014);
    f::put32(&mut bytes, base + f::CODE + 0x14, 4);
    let target = file(base + f::ENTRY);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor.dispatch(Command::Goto(target)).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert!(matches!(
        editor.step_search(1).unwrap(),
        Some(SearchProgress::Pending { .. })
    ));
    editor.cancel_search();
    assert_eq!(editor.cursor(), target);
    assert_eq!(editor.step_search(1).unwrap(), None);

    for (command, source) in [
        (Command::FindReferences, base + f::CODE + 0x14),
        (Command::NextReference, base + f::DATA + 4),
    ] {
        editor.dispatch(command).unwrap();
        let progress = (0..256)
            .filter_map(|_| editor.step_search(1).unwrap())
            .find(|progress| !matches!(progress, SearchProgress::Pending { .. }));
        assert_eq!(progress, Some(SearchProgress::Found(file(source))));
        assert_eq!(editor.mode(), ViewMode::Hex);
    }
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), file(base + f::CODE + 0x14));
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), target);
    1
}
