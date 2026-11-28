use super::*;
use hiewbie_core::formats::{StructureKind, StructureStatus};

#[path = "../../../../tests/fixtures/dos_images.rs"]
mod dos;
#[path = "../../../../tests/fixtures/macho_records.rs"]
#[allow(dead_code)]
mod macho;
#[path = "../../../../tests/fixtures/ne_images.rs"]
mod ne;
#[path = "../../../../tests/fixtures/te_images.rs"]
#[allow(dead_code)]
mod te;

#[test]
fn te_structure_keys_follow_target_or_record_and_unknown_types_remain_visible() {
    let original = te::te64();
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    assert!(screen(&mut ui, 100, 28).contains("Format TE64"));
    key(&mut ui, KeyCode::Char('t'));
    let output = screen(&mut ui, 100, 28);
    assert!(output.contains("Format structure records"));
    assert!(output.contains("Record FO 28+28"));
    assert!(output.contains("Target FO F08+100"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0xf08);
    assert!(ui.dialog.is_none());
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), 40);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    let unknown = ui
        .editor
        .executable()
        .unwrap()
        .records
        .iter()
        .position(|record| {
            record.kind == StructureKind::Relocation
                && record.status == StructureStatus::Unsupported
        })
        .unwrap();
    for _ in 0..unknown {
        key(&mut ui, KeyCode::Down);
    }
    assert!(screen(&mut ui, 100, 28).contains("unsupported"));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_some());
    assert_eq!(ui.editor.cursor().get(), 40);
    assert!(ui.message.contains("no file-backed target"));
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), 0x1f12);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn structure_list_reaches_last_command_and_handles_tiny_screens_and_detail_scroll() {
    let original = macho::unknown_commands(100);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    key(&mut ui, KeyCode::End);
    let output = screen(&mut ui, 100, 28);
    assert!(output.contains("100 records"));
    assert!(output.contains("99 unsupported"));
    assert!(output.contains("Record FO 334+8"));
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Left);
    for (width, height) in [(80, 9), (30, 10), (1, 1), (120, 40)] {
        assert!(!screen(&mut ui, width, height).contains('\x1b'));
    }
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_some());
    assert_eq!(ui.editor.cursor().get(), 0);
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), 0x334);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn malformed_te_explains_raw_fallback_and_saved_fields_refresh_in_dialog() {
    let mut original = te::te32();
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    key(&mut ui, KeyCode::Esc);
    original[40] = 0x1b;
    ui.editor.complete_save(MemorySource::new(original.clone()));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    let output = screen(&mut ui, 100, 28);
    assert!(output.contains(".text"));
    assert!(!output.contains('\x1b'));
    key(&mut ui, KeyCode::Esc);
    te::put16(&mut original, 6, 39);
    ui.editor.complete_save(MemorySource::new(original.clone()));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    let output = screen(&mut ui, 100, 28);
    assert!(output.contains("structures unavailable"));
    assert!(output.contains("stripped size"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn dos_header_keys_use_exact_load_overlay_entry_and_relocation_positions() {
    let mut original = dos::mz();
    dos::put32(&mut original, 0x3c, dos::OVERLAY as u32);
    original[dos::OVERLAY..dos::OVERLAY + 2].copy_from_slice(b"NE");
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    let output = screen(&mut ui, 100, 28);
    for expected in [
        "DOS MZ header",
        "Initial CS:IP 0003:0004    SS:SP 0040:1234",
        "Load module  FO 40+100",
        "Overlay      FO 140+10",
        "NE signature",
        "2GoOvr",
        "4Image",
        "6NewExe",
        "10GoHdr",
    ] {
        assert!(output.contains(expected), "{expected}\n{output}");
    }
    assert!(!screen(&mut ui, 2, 2).contains('\x1b'));
    for (function, expected) in [
        (2, dos::OVERLAY),
        (4, dos::LOAD),
        (5, dos::ENTRY),
        (6, dos::OVERLAY),
        (10, 0),
    ] {
        if ui.dialog.is_none() {
            key(&mut ui, KeyCode::F(8));
        }
        key(&mut ui, KeyCode::F(function));
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor().get(), expected as u64);
    }
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('h'));
    assert!(screen(&mut ui, 100, 28).contains("DOS.e_magic = 5A4D  FO 0+2"));
    key(&mut ui, KeyCode::Char('t'));
    let output = screen(&mut ui, 100, 28);
    assert!(output.contains("Record FO 1C+4"));
    assert!(output.contains("Target FO 7C+2"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), dos::WORD as u64);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "0003:0004");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), dos::ENTRY as u64);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn ne_header_keys_browse_exact_segments_and_skip_unbacked_targets() {
    let original = ne::ne();
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    let output = screen(&mut ui, 100, 28);
    for expected in [
        "NE header",
        "0001:0004",
        "0003:0028",
        "4GoHdr",
        "5Entry",
        "6SegTbl",
    ] {
        assert!(output.contains(expected), "{expected}\n{output}");
    }
    key(&mut ui, KeyCode::F(4));
    assert_eq!(ui.editor.cursor().get(), ne::HEADER as u64);
    key(&mut ui, KeyCode::F(8));
    control(&mut ui, KeyCode::F(2));
    assert_eq!(ui.editor.cursor().get(), ne::SEGMENTS as u64);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(6));
    assert!(screen(&mut ui, 100, 28).contains("Segment 1"));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), ne::DATA as u64);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.message.contains("no file-backed target"));
    assert_eq!(ui.editor.cursor().get(), ne::DATA as u64);
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), ne::SEGMENTS as u64 + 16);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(5));
    assert_eq!(ui.editor.cursor().get(), ne::ENTRY as u64);
    assert!(ui.dialog.is_none());
    assert_eq!(bytes(&mut ui), original);
}
