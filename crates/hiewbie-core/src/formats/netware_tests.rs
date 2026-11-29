use super::*;
use crate::{Command, Editor, MemorySource, instructions::DecodeMode};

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
