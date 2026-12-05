//! Known-answer checks for the two NetWare SHARELIB storage layouts.

use super::netware_fixture as f;
use hiewbie_core::formats::{
    Executable, FileRange, StructureRecord, StructureStatus, VirtualAddress, inspect,
};
use hiewbie_core::symbols::{self, SymbolTarget};
use hiewbie_core::{Command, Document, Editor, FileOffset, MemorySource, ViewMode};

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
    10
}
