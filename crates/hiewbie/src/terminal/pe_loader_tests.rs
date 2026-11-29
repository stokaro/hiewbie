use super::*;

#[path = "../../../../tests/fixtures/pe_loader.rs"]
mod fixture;

#[test]
fn pe_import_dialog_follows_the_delay_slot_or_lookup_record() {
    let original = fixture::image(64, false);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    assert!(ui.editor.symbols().is_none());
    key(&mut ui, KeyCode::F(7));
    let output = screen(&mut ui, 100, 25);
    assert!(output.contains("Parsed imports"));
    assert!(output.contains("slot VA 401250 probe.dll!named_symbol"));
    assert!(output.contains("Record FO 420+8"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), fixture::IAT as u64);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), fixture::LOOKUP as u64);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn bound_dependency_can_follow_its_record_with_no_runtime_target() {
    let mut original = fixture::image(32, true);
    let delay_descriptor = 0x98 + 96 + 13 * 8;
    original[delay_descriptor..delay_descriptor + 8].fill(0);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::Down);
    let output = screen(&mut ui, 100, 25);
    assert!(output.contains("forward.dll"));
    assert!(output.contains("bound forwarder from probe.dll"));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.message.contains("no file-backed target"));
    assert_eq!(ui.editor.cursor().get(), 0);
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), (fixture::BOUND + 8) as u64);
    assert_eq!(bytes(&mut ui), original);
}
