use super::extensions::{render_run, view_size};
use super::list_form_tests::Form;
use super::*;
use crate::extension_run::{PendingRun, RunError};
use hiewbie_core::extensions::{Artifact, BUNDLED, Decision, RowCommand, pack};
use hiewbie_plugin::{Finding, MAX_LONG_RUN_TIME, News, Rejection, Report, ViewRow};

const MANIFEST: &str = include_str!("../../../../examples/plugins/int3-runs/int3-runs.manifest");
const ARTIFACT: &[u8] = include_bytes!("../../../../examples/plugins/int3-runs/int3-runs.hxe");
const BLOCK_SUM_ARTIFACT: &[u8] =
    include_bytes!("../../../../examples/plugins/block-sum/block-sum.hxe");
pub(super) const BYTE_MAP_ARTIFACT: &[u8] =
    include_bytes!("../../../../examples/plugins/byte-map/byte-map.hxe");
const ENTROPY_MAP_ARTIFACT: &[u8] =
    include_bytes!("../../../../examples/plugins/entropy-map/entropy-map.hxe");
const SAME_BYTES_ARTIFACT: &[u8] =
    include_bytes!("../../../../examples/plugins/same-bytes/same-bytes.hxe");
const COMMAND_MENU_MANIFEST: &str =
    include_str!("../../../../examples/plugins/command-menu/command-menu.manifest");
const COMMAND_MENU_ARTIFACT: &[u8] =
    include_bytes!("../../../../examples/plugins/command-menu/command-menu.hxe");

/// Rebuild an example artifact after changing only its metadata.
fn repack(manifest: &str, artifact: &[u8]) -> Vec<u8> {
    let module = Artifact::parse(artifact).unwrap().module_bytes();
    pack(manifest, Some(&module)).unwrap()
}

/// Copy one example artifact, optionally corrupting its Wasm header.
fn example(tamper: bool) -> (tempfile::TempDir, std::path::PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("int3-runs.hxe");
    let mut bytes = ARTIFACT.to_vec();
    if tamper {
        bytes[0] ^= 1;
    }
    std::fs::write(&path, bytes).unwrap();
    (directory, path)
}

pub(super) fn load<S: ByteSource>(ui: &mut Ui<S>, manifest: &std::path::Path) {
    key(ui, KeyCode::F(11));
    key(ui, KeyCode::F(2));
    ui.paste(manifest.to_str().unwrap());
    key(ui, KeyCode::Enter);
}

#[test]
fn installed_single_file_command_runs_without_opening_f11_and_unload_removes_it() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("block-sum.hxe"), BLOCK_SUM_ARTIFACT).unwrap();
    let mut ui = ui(b"123456789");
    ui.extension_directory = Some(directory.path().to_owned());
    for offset in [0, 8] {
        ui.dispatch(Command::Goto(FileOffset::new(offset)));
        key(&mut ui, KeyCode::Char('*'));
    }

    index_command(&mut ui, "extension.block-sum.checksum");
    assert!(
        ui.extension_discovery.failures.is_empty(),
        "{:?}",
        ui.extension_discovery.failures
    );
    assert_eq!(ui.extensions.commands().count(), 1);
    let form = screen(&mut ui, 80, 25);
    assert!(
        form.contains("Checksum of the block needs values"),
        "{form}"
    );
    assert!(!form.contains("Enter runs | F2 load"), "{form}");
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());

    index_command(&mut ui, "extension.block-sum.checksum");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let result = screen(&mut ui, 80, 25);
    assert!(result.contains("CRC-32: CBF43926"), "{result}");
    assert!(
        !result.contains("Mark") && !result.contains("Keep"),
        "{result}"
    );

    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    key(&mut ui, KeyCode::F(11));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::F(9));
    let unloaded = screen(&mut ui, 80, 25);
    assert!(
        unloaded.contains("Unloaded Checksum of the block"),
        "{unloaded}"
    );
    key(&mut ui, KeyCode::Esc);
    index_command(&mut ui, "extension.block-sum.checksum");
    assert!(screen(&mut ui, 80, 25).contains("No matching commands"));
}

#[test]
fn command_menu_contributes_its_own_entry_to_the_ordinary_index() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("command-menu.hxe"),
        COMMAND_MENU_ARTIFACT,
    )
    .unwrap();
    let mut ui = ui(&[0x90; 0x40]);
    ui.extension_directory = Some(directory.path().to_owned());

    index_command(&mut ui, "extension.command-menu.open");
    assert!(
        ui.extension_discovery.failures.is_empty(),
        "{:?}",
        ui.extension_discovery.failures
    );
    assert_eq!(
        ui.extensions
            .commands()
            .next()
            .map(|command| command.id())
            .as_deref(),
        Some("extension.command-menu.open")
    );
    assert!(ui.run_pending_extension());
    let menu = screen(&mut ui, 80, 25);
    assert!(menu.contains("Information about this file"), "{menu}");
    assert!(!menu.contains("Enter runs | F2 load"), "{menu}");

    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert_eq!(
        ui.key(KeyEvent::new(
            KeyCode::Char('G'),
            KeyModifiers::ALT | KeyModifiers::SHIFT,
        )),
        UiAction::Continue,
    );
    assert!(ui.run_pending_extension());
    let menu = screen(&mut ui, 80, 25);
    assert!(menu.contains("Information about this file"), "{menu}");
}

#[test]
fn duplicate_extension_shortcuts_stay_unbound_with_a_diagnostic() {
    let directory = tempfile::tempdir().unwrap();
    for id in ["alpha", "beta"] {
        let manifest = COMMAND_MENU_MANIFEST.replace("id=command-menu", &format!("id={id}"));
        std::fs::write(
            directory.path().join(format!("{id}.hxe")),
            repack(&manifest, COMMAND_MENU_ARTIFACT),
        )
        .unwrap();
    }
    let mut ui = ui(&[0x90; 0x40]);
    ui.extension_directory = Some(directory.path().to_owned());
    ui.discover_extensions_once();
    assert_eq!(ui.extensions.shortcut_conflicts(), ["Alt+Shift+G"]);

    assert_eq!(
        ui.key(KeyEvent::new(
            KeyCode::Char('G'),
            KeyModifiers::ALT | KeyModifiers::SHIFT,
        )),
        UiAction::Continue,
    );
    assert!(ui.dialog.is_none());
    assert_eq!(
        ui.message,
        "Extension shortcut conflict; use the F1 command index"
    );
}

#[test]
fn installed_resident_map_stays_open_while_the_native_editor_moves() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEvent, MouseEventKind};

    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("byte-map.hxe"), BYTE_MAP_ARTIFACT).unwrap();
    let mut bytes = vec![0; 0x1000];
    bytes.extend([0xff; 0x1000]);
    let mut ui = ui(&bytes);
    ui.extension_directory = Some(directory.path().to_owned());

    ui.inspector_enabled = true;
    assert!(screen(&mut ui, 335, 25).contains("At cursor"));
    index_command(&mut ui, "extension.byte-map.open");
    assert!(ui.run_pending_extension());
    assert!(ui.dialog.is_none());
    assert!(ui.extension_resident.as_ref().unwrap().focused);
    assert!(!screen(&mut ui, 335, 25).contains("At cursor"));
    let wide = screen(&mut ui, 120, 25);
    assert!(wide.contains("File map"), "{wide}");
    assert!(wide.contains("═ File map ═"), "{wide}");
    assert!(wide.lines().last().unwrap().matches("1Help").count() == 2);

    // The view occupies the right third. A click selects its second
    // row without reaching the document mouse handler; a second click opens
    // that row and returns focus to the editor.
    let now = Instant::now();
    let resident_row = |kind| MouseEvent {
        kind,
        column: 82,
        row: 3,
        modifiers: KeyModifiers::NONE,
    };
    for kind in [MouseEventKind::Down(Left), MouseEventKind::Up(Left)] {
        ui.mouse_at(resident_row(kind), now);
    }
    assert_eq!(ui.extension_resident.as_ref().unwrap().selected_row(), 1);
    assert!(ui.extension_resident.as_ref().unwrap().focused);
    let before_mouse_open = ui.editor.cursor();
    for kind in [MouseEventKind::Down(Left), MouseEventKind::Up(Left)] {
        ui.mouse_at(resident_row(kind), now);
    }
    assert_ne!(ui.editor.cursor(), before_mouse_open);
    assert!(!ui.extension_resident.as_ref().unwrap().focused);
    key(&mut ui, KeyCode::Tab);

    // Escape returns to the ordinary editor without closing the view. A
    // cursor move schedules one subscribed update and keeps the split view.
    key(&mut ui, KeyCode::Esc);
    assert!(!ui.extension_resident.as_ref().unwrap().focused);
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0x1800)))
        .unwrap();
    ui.fit_extension_view(Rect::new(0, 0, 120, 25));
    ui.schedule_resident_extension();
    assert!(ui.run_pending_extension());
    assert_eq!(ui.editor.cursor().get(), 0x1800);
    assert!(screen(&mut ui, 120, 25).contains("═ 'Tab' = File map ═"));

    // Tab focuses the view. An action redraws it, and Enter navigates while
    // leaving the view resident and returning focus to the editor.
    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::Char('+'));
    assert!(ui.run_pending_extension());
    let before = ui.editor.cursor();
    key(&mut ui, KeyCode::Enter);
    assert_ne!(ui.editor.cursor(), before);
    assert!(ui.extension_resident.is_some());
    assert!(!ui.extension_resident.as_ref().unwrap().focused);

    // A narrow terminal shows the view as a window over the document.
    let editor = screen(&mut ui, 80, 25);
    assert!(!editor.contains("File map"), "{editor}");
    key(&mut ui, KeyCode::Tab);
    let resident = screen(&mut ui, 80, 25);
    assert!(resident.contains("═ File map ═"), "{resident}");
    assert!(
        resident.lines().nth(1).unwrap().starts_with("↑ "),
        "{resident}"
    );
    // F1 shows the keys and what the module says about itself.
    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 80, 25);
    assert!(help.contains("[Extension view]"), "{help}");
    key(&mut ui, KeyCode::End);
    let keys = screen(&mut ui, 80, 25);
    assert!(keys.contains("Return to the editor"), "{keys}");
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), resident);
    // The document under the window takes no clicks, and the close mark works.
    let click = |ui: &mut Ui<MemorySource>, column, row| {
        for kind in [MouseEventKind::Down(Left), MouseEventKind::Up(Left)] {
            let modifiers = KeyModifiers::NONE;
            let event = MouseEvent {
                kind,
                column,
                row,
                modifiers,
            };
            ui.mouse_at(event, now);
        }
    };
    let before = ui.editor.cursor();
    click(&mut ui, 20, 1);
    assert_eq!(ui.editor.cursor(), before);
    assert!(ui.extension_resident.as_ref().unwrap().focused);
    let mark = resident
        .lines()
        .find_map(|line| line.find("[x]").map(|at| line[..at].chars().count()));
    click(&mut ui, mark.unwrap() as u16 + 1, 2);
    assert!(!ui.extension_resident.as_ref().unwrap().focused);
    assert!(!screen(&mut ui, 80, 25).contains("File map"));
    let redraw = ui.take_extension_run().unwrap();
    ui.finish_extension_run(redraw, None, None);
    assert!(ui.extension_resident.is_some());
    ui.close_unfocused_resident_after_cancel(
        true,
        Some(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
    );
    assert!(ui.extension_resident.is_none());
}

#[test]
fn installed_entropy_map_recalculates_after_an_editor_change() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("entropy-map.hxe"),
        ENTROPY_MAP_ARTIFACT,
    )
    .unwrap();
    let mut ui = ui(&vec![0; 8 * 1024]);
    ui.extension_directory = Some(directory.path().to_owned());

    index_command(&mut ui, "extension.entropy-map.open");
    assert!(ui.run_pending_extension());
    let before = screen(&mut ui, 120, 25);
    assert!(before.contains("Entropy map"), "{before}");
    assert!(before.contains("parts have more than"), "{before}");

    key(&mut ui, KeyCode::Esc);
    ui.editor.dispatch(Command::BeginEdit).unwrap();
    ui.editor.dispatch(Command::WriteByte(0x7f)).unwrap();
    ui.fit_extension_view(Rect::new(0, 0, 120, 25));
    ui.schedule_resident_extension();
    assert!(ui.run_pending_extension());
    let after = screen(&mut ui, 120, 25);
    assert!(after.contains("Entropy map"), "{after}");
    assert_ne!(after, before);
}

#[test]
fn installed_same_bytes_tracks_the_cursor_until_the_view_is_closed() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("same-bytes.hxe"), SAME_BYTES_ARTIFACT).unwrap();
    let mut bytes = vec![1, 2, 3, 4];
    bytes.extend([0xaa; 12]);
    bytes.extend([1, 2, 3, 4]);
    bytes.extend([0xbb; 12]);
    bytes.extend([1, 2, 3, 4]);
    bytes.extend([9, 8, 7, 6]);
    let mut ui = ui(&bytes);
    ui.extension_directory = Some(directory.path().to_owned());

    index_command(&mut ui, "extension.same-bytes.open");
    assert!(ui.run_pending_extension());
    let matches = screen(&mut ui, 120, 25);
    assert!(matches.contains("Same bytes nearby"), "{matches}");
    assert!(matches.contains("2 copies of the 4 bytes"), "{matches}");
    assert!(matches.contains("same as the curs"), "{matches}");

    key(&mut ui, KeyCode::Esc);
    ui.editor
        .dispatch(Command::Goto(FileOffset::new((bytes.len() - 4) as u64)))
        .unwrap();
    ui.fit_extension_view(Rect::new(0, 0, 120, 25));
    ui.schedule_resident_extension();
    assert!(ui.run_pending_extension());
    let unique = screen(&mut ui, 120, 25);
    assert!(unique.contains("0 copies of the 4 bytes"), "{unique}");
    assert!(!unique.contains("same as the cursor"), "{unique}");

    key(&mut ui, KeyCode::Esc);
    assert!(ui.extension_resident.is_none());
}

fn alt(ui: &mut Ui<MemorySource>, code: KeyCode) -> UiAction {
    ui.key(KeyEvent::new(code, KeyModifiers::ALT))
}

fn sample() -> Vec<u8> {
    let mut bytes = vec![0x90; 0x40];
    bytes[0x10..0x14].fill(0xcc);
    bytes[0x20..0x23].fill(0xcc);
    bytes[0x38..0x40].fill(0xcc);
    bytes
}

#[test]
fn an_analysis_extension_lists_findings_and_goes_to_the_selected_one() {
    let (_directory, manifest) = example(false);
    let mut ui = ui(&sample());
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(4)))
        .unwrap();
    load(&mut ui, &manifest);
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("Int3 padding runs"), "{catalog}");
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    assert!(screen(&mut ui, 80, 25).contains("Analyze up to 64 KiB from the cursor"));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let results = screen(&mut ui, 80, 25);
    for expected in [
        "00000010     4  int3 padding",
        "00000038     8  int3 padding",
        "2 int3 runs of 4 or more bytes",
    ] {
        assert!(
            results.contains(expected),
            "{expected} missing in {results}"
        );
    }
    assert!(!results.contains("00000020     3"));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), 0x38);
    let header = screen(&mut ui, 80, 25);
    assert!(
        header.lines().next().unwrap().contains("00000038"),
        "{header}"
    );
    ui.editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(ui.editor.cursor().get(), 4);
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0x38)))
        .unwrap();
    assert_eq!(bytes(&mut ui), sample());
    assert!(!ui.editor.document().is_dirty());

    // Esc from results returns to the catalog with the extension selected.
    key(&mut ui, KeyCode::F(11));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    assert!(screen(&mut ui, 80, 25).contains("1 int3 runs of 4 or more bytes"));
    key(&mut ui, KeyCode::Esc);
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("Int3 padding runs") && !catalog.contains("int3 padding\u{20}"));
}

#[test]
fn a_malformed_extension_is_not_registered_and_a_missing_file_is_reported() {
    let (_directory, manifest) = example(true);
    let mut ui = ui(&sample());
    load(&mut ui, &manifest);
    let error = screen(&mut ui, 80, 25);
    assert_eq!(ui.extensions.len(), BUNDLED.len(), "{error}");
    assert!(ui.extension_plugins.is_empty());
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::Esc);
    assert!(!screen(&mut ui, 80, 25).contains("Int3 padding runs"));

    std::fs::remove_file(&manifest).unwrap();
    load(&mut ui, &manifest);
    assert!(screen(&mut ui, 80, 25).contains("Extension:"));
}

#[test]
fn discovery_does_not_execute_the_abi_and_the_run_uses_the_loaded_snapshot() {
    // Hand-encoded inert fixture: one bounded memory, the required exports,
    // a trapping hiewbie_abi, and three functions that only return zero.
    // Merely discovering its name and command must not call any export.
    let module = b"\0asm\x01\0\0\0\
        \x01\x0a\x02\x60\0\x01\x7f\x60\x01\x7f\x01\x7f\
        \x03\x05\x04\0\x01\x01\0\
        \x05\x04\x01\x01\x01\x01\
        \x07\x4b\x05\x06memory\x02\0\x0bhiewbie_abi\0\0\
        \x0dhiewbie_input\0\x01\x0fhiewbie_analyze\0\x02\
        \x0ehiewbie_output\0\x03\
        \x0a\x14\x04\x03\0\0\x0b\x04\0\x41\0\x0b\
        \x04\0\x41\0\x0b\x04\0\x41\0\x0b";
    let manifest = "hiewbie-extension 4\nkind=plugin\nid=deferred-probe\n\
        name=Deferred ABI probe\nversion=1\ninput=window\n\
        command=run:-:Run the deferred probe:Check the ABI during an actual run\n\
        placement=run:index\napplies=run:document,idle\n";
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("only.hxe");
    std::fs::write(&path, pack(manifest, Some(module)).unwrap()).unwrap();
    let original = sample();
    let mut ui = ui(&original);
    ui.extension_directory = Some(directory.path().to_owned());

    key(&mut ui, KeyCode::F(11));
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("Deferred ABI probe"), "{catalog}");
    assert!(ui.extension_discovery.failures.is_empty(), "{catalog}");
    assert_eq!(ui.extensions.len(), BUNDLED.len() + 1);
    assert_eq!(ui.extensions.commands().count(), 1);
    assert_eq!(ui.extension_plugins.len(), 1);

    // Running after removal must use the exact bytes already prepared at load,
    // and fail at the ABI call rather than trying to reopen the path.
    std::fs::remove_file(path).unwrap();
    key(&mut ui, KeyCode::Esc);
    index_command(&mut ui, "extension.deferred-probe.run");
    assert!(ui.run_pending_extension());
    let result = screen(&mut ui, 80, 25);
    assert!(result.contains("module trapped"), "{result}");
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn a_canceled_or_failed_analysis_keeps_the_catalog_and_document() {
    let (_directory, manifest) = example(false);
    let mut ui = ui(&sample());
    load(&mut ui, &manifest);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    let run = ui.take_extension_run().unwrap();
    ui.finish_extension_run(run, None, None);
    assert!(screen(&mut ui, 80, 25).contains("Extension canceled; the document is unchanged"));
    key(&mut ui, KeyCode::Enter);
    let run = ui.take_extension_run().unwrap();
    ui.finish_extension_run(
        run,
        Some(Err(crate::extension_run::RunError::Plugin(
            hiewbie_plugin::Rejection::Fuel,
        ))),
        None,
    );
    assert!(screen(&mut ui, 80, 25).contains("Extension: module exceeded its instruction budget"));
    assert_eq!(bytes(&mut ui), sample());
}

/// Cancellation, failure, and a reply that arrives after the catalog closed
/// keep the marked block, the cursor, the mode, and the bytes; the next run
/// then succeeds. Extensions are unavailable in edit mode, so a marked block
/// is the uncommitted work outside it.
#[test]
fn a_failed_canceled_or_late_analysis_keeps_editor_state_and_a_later_run_succeeds() {
    let (_directory, manifest) = example(false);
    let mut ui = ui(&sample());
    for (offset, toggle) in [(0x08, true), (0x0c, true), (0x30, false)] {
        ui.editor
            .dispatch(Command::Goto(FileOffset::new(offset)))
            .unwrap();
        if toggle {
            ui.editor.dispatch(Command::ToggleBlock).unwrap();
        }
    }
    let block = ui.editor.block_selection();
    assert!(block.is_some());
    let (mode, cursor) = (ui.editor.mode(), ui.editor.cursor());
    let assert_kept = |ui: &mut Ui<MemorySource>| {
        assert_eq!(bytes(ui), sample());
        assert!(!ui.editor.document().is_dirty());
        assert!(!ui.editor.is_editing());
        assert_eq!(ui.editor.block_selection(), block);
        assert_eq!(ui.editor.cursor(), cursor);
        assert_eq!(ui.editor.mode(), mode);
    };
    load(&mut ui, &manifest);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    let entry = screen(&mut ui, 80, 25);

    // Canceled: the catalog stays open on the same entry.
    key(&mut ui, KeyCode::Enter);
    let run = ui.take_extension_run().unwrap();
    ui.finish_extension_run(run, None, None);
    assert!(screen(&mut ui, 80, 25).contains("Extension canceled; the document is unchanged"));
    assert_kept(&mut ui);

    // Failed: the trap is reported, and Enter on the same entry runs again.
    key(&mut ui, KeyCode::Enter);
    let run = ui.take_extension_run().unwrap();
    ui.finish_extension_run(
        run,
        Some(Err(crate::extension_run::RunError::Plugin(
            hiewbie_plugin::Rejection::Trap,
        ))),
        None,
    );
    assert!(screen(&mut ui, 80, 25).contains("Extension: "));
    assert_kept(&mut ui);

    // Late: the catalog closes before the reply arrives, which is dropped.
    key(&mut ui, KeyCode::Enter);
    let mut run = ui.take_extension_run().unwrap();
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    let report = run.analyze_here(&mut ui.editor).transpose();
    assert!(matches!(report, Some(Ok(_))));
    ui.finish_extension_run(run, report, None);
    assert!(ui.dialog.is_none());
    assert!(!screen(&mut ui, 80, 25).contains("int3 padding"));
    assert_kept(&mut ui);

    // The next run from the same entry succeeds on the window at the cursor.
    key(&mut ui, KeyCode::F(11));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    assert_eq!(screen(&mut ui, 80, 25), entry);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let results = screen(&mut ui, 80, 25);
    assert!(
        results.contains("00000038     8  int3 padding"),
        "{results}"
    );
    assert!(
        results.contains("1 int3 runs of 4 or more bytes"),
        "{results}"
    );
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert_kept(&mut ui);
}

#[test]
fn a_block_input_extension_needs_a_finished_block() {
    let (directory, _) = example(false);
    let manifest = directory.path().join("block.hxe");
    let text = MANIFEST
        .replace("id=int3-runs", "id=int3-block")
        .replace("input=window", "input=block");
    std::fs::write(&manifest, repack(&text, ARTIFACT)).unwrap();
    let mut ui = ui(&sample());
    load(&mut ui, &manifest);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    assert!(screen(&mut ui, 80, 25).contains("Analyze the marked block"));
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Finish marking a block"));
    assert!(ui.take_extension_run().is_none());
}

#[test]
fn mouse_selection_in_results_picks_the_finding() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEvent, MouseEventKind};
    let event = |ui: &mut Ui<MemorySource>, kind, (column, row): (u16, u16), now| {
        ui.mouse_at(
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            },
            now,
        )
    };
    let (_directory, manifest) = example(false);
    let mut ui = ui(&sample());
    load(&mut ui, &manifest);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let frame = screen(&mut ui, 80, 25);
    let (column, row) = frame
        .lines()
        .enumerate()
        .find_map(|(y, line)| {
            let index = line.find("00000038")?;
            Some((line[..index].chars().count() as u16, y as u16))
        })
        .unwrap();
    let now = Instant::now();
    event(&mut ui, MouseEventKind::Down(Left), (column, row), now);
    event(&mut ui, MouseEventKind::Up(Left), (column, row), now);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x38);
}

fn catalog_names(ui: &Ui<MemorySource>) -> Vec<String> {
    (0..ui.extensions.len())
        .map(|index| ui.extensions.entry(index).unwrap().name().to_owned())
        .collect()
}

/// F6 Info, F8 Forget and Y on the selected row. Returns the Info box after
/// the answer and closes it.
fn forget(ui: &mut Ui<MemorySource>) -> String {
    key(ui, KeyCode::F(6));
    key(ui, KeyCode::F(8));
    let asked = screen(ui, 80, 25);
    assert!(
        asked.contains("Forget the saved decisions and data"),
        "{asked}"
    );
    // Nothing brings them back, so only Y is a yes.
    key(ui, KeyCode::Enter);
    assert_eq!(screen(ui, 80, 25), asked);
    key(ui, KeyCode::Char('y'));
    let shown = screen(ui, 80, 25);
    key(ui, KeyCode::Esc);
    shown
}

#[test]
fn extension_discovery_routes_restore_the_selected_row_and_return_to_the_same_byte() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEvent, MouseEventKind};

    let original = b"0123456789ABCDEF".repeat(8);
    for (width, height) in [(80, 25), (100, 35)] {
        let mut catalog = None;
        for route in ["F11", "Ctrl+N", "extensions.open"] {
            let mut app = ui(&original);
            app.dispatch(Command::Goto(FileOffset::new(4)));
            let before = screen_cells(&mut app, width, height);
            let history = app.editor.navigation_order();
            let generation = app.editor.document().generation();
            match route {
                "F11" => key(&mut app, KeyCode::F(11)),
                "Ctrl+N" => control(&mut app, KeyCode::Char('n')),
                id => index_command(&mut app, id),
            };
            assert!(matches!(app.dialog, Some(Dialog::Extensions(_))), "{route}");
            let first = screen_cells(&mut app, width, height);
            assert_eq!(
                catalog.get_or_insert_with(|| first.clone()),
                &first,
                "{route}"
            );
            let text = screen(&mut app, width, height);
            let row = text
                .lines()
                .position(|line| line.contains("Invert block bits"))
                .unwrap() as u16;
            let now = Instant::now();
            for kind in [MouseEventKind::Down(Left), MouseEventKind::Up(Left)] {
                app.mouse_at(
                    MouseEvent {
                        kind,
                        column: width / 2,
                        row,
                        modifiers: KeyModifiers::NONE,
                    },
                    now,
                );
            }
            let second = screen_cells(&mut app, width, height);
            assert!(screen(&mut app, width, height).contains("Stage a bitwise complement"));
            key(&mut app, KeyCode::Up);
            assert_eq!(screen_cells(&mut app, width, height), first);
            key(&mut app, KeyCode::Down);
            assert_eq!(screen_cells(&mut app, width, height), second);
            key(&mut app, KeyCode::F(1));
            assert!(screen(&mut app, width, height).contains("[Extensions]"));
            key(&mut app, KeyCode::Esc);
            assert_eq!(screen_cells(&mut app, width, height), second);
            key(&mut app, KeyCode::Esc);
            assert_eq!(screen_cells(&mut app, width, height), before);
            assert_eq!(app.editor.cursor().get(), 4);
            assert_eq!(app.editor.navigation_order(), history);
            assert_eq!(app.editor.document().generation(), generation);
            assert_unchanged(&mut app, &original);
        }
    }
}

#[test]
fn the_extension_catalog_footer_stays_outside_the_selectable_list() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEvent, MouseEventKind};

    const FIRST_DETAIL: &str = "Go to the first byte of the marked block";
    const SECOND_DETAIL: &str = "Stage a bitwise complement of the marked block";
    const HEM_STATUS: &str = "HEM helper is not installed";
    let position = |screen: &str, text: &str| {
        screen
            .lines()
            .enumerate()
            .find_map(|(y, line)| {
                let offset = line.find(text)?;
                Some((line[..offset].chars().count() as u16, y as u16))
            })
            .unwrap_or_else(|| panic!("{text} missing in {screen}"))
    };

    let mut ui = ui(&sample());
    key(&mut ui, KeyCode::F(11));
    let first = screen(&mut ui, 80, 25);
    // The bottom three rows inside HIEW's frame, which ends on row 21.
    let (_, divider) = position(&first, "────────");
    assert_eq!(divider, 18, "{first}");
    assert_eq!(position(&first, FIRST_DETAIL).1, divider + 1);
    assert_eq!(position(&first, HEM_STATUS).1, divider + 2);

    key(&mut ui, KeyCode::Down);
    let second = screen(&mut ui, 80, 25);
    assert_eq!(position(&second, SECOND_DETAIL).1, divider + 1);
    assert!(!second.contains(FIRST_DETAIL));

    let now = Instant::now();
    for label in ["────────", SECOND_DETAIL, HEM_STATUS] {
        let (column, row) = position(&second, label);
        for kind in [MouseEventKind::Down(Left), MouseEventKind::Up(Left)] {
            ui.mouse_at(
                MouseEvent {
                    kind,
                    column,
                    row,
                    modifiers: KeyModifiers::NONE,
                },
                now,
            );
        }
    }
    assert_eq!(screen(&mut ui, 80, 25), second);

    key(&mut ui, KeyCode::Up);
    assert!(screen(&mut ui, 52, 8).contains("First block byte"));
    key(&mut ui, KeyCode::Down);
    assert!(screen(&mut ui, 52, 8).contains("Invert block bits"));
    key(&mut ui, KeyCode::F(2));
    assert!(screen(&mut ui, 80, 25).contains("Path: "));
    assert_unchanged(&mut ui, &sample());
}

#[test]
fn the_extension_directory_loads_in_name_order_and_rescans() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    std::fs::write(path.join("b-int3.hxe"), ARTIFACT).unwrap();
    std::fs::write(
        path.join("a-invert.HXE"),
        pack("hiewbie-extension 4\nkind=operation\nid=local-invert\nname=Local invert\noperation=invert-block\n", None).unwrap(),
    )
    .unwrap();
    std::fs::write(path.join("c-broken.hxe"), "not a manifest\n").unwrap();
    std::fs::write(path.join("notes.txt"), "ignored").unwrap();
    let mut ui = ui(&sample());
    ui.extension_directory = Some(path.to_owned());

    key(&mut ui, KeyCode::F(11));
    assert_eq!(
        catalog_names(&ui),
        [
            "First block byte",
            "Invert block bits",
            "Local invert",
            "Int3 padding runs"
        ]
    );
    assert_eq!(ui.extension_discovery.failures.len(), 1);
    assert_eq!(ui.extension_discovery.failures[0].0, "c-broken.hxe");
    // A file that did not load shows only with F5 Hidden, as in HIEW.
    let text = screen(&mut ui, 80, 25);
    assert!(!text.contains("c-broken.hxe"), "{text}");
    assert!(text.contains(" 1 hidden; F5 shows it "), "{text}");
    for _ in 0..3 {
        key(&mut ui, KeyCode::Down);
    }
    let text = screen(&mut ui, 80, 25);
    assert!(
        text.contains("Analyze up to 64 KiB from the cursor · v1.0.0"),
        "{text}"
    );
    key(&mut ui, KeyCode::Down);
    assert!(screen(&mut ui, 80, 25).contains("Analyze up to 64 KiB"));
    key(&mut ui, KeyCode::F(5));
    let text = screen(&mut ui, 80, 25);
    assert!(text.contains("c-broken.hxe (not loaded)"), "{text}");
    // The failure row explains itself and cannot be unloaded.
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("c-broken.hxe:"));
    key(&mut ui, KeyCode::F(9));
    assert!(screen(&mut ui, 80, 25).contains("The selected entry is not loaded"));
    // F10 tries the file again and says why it still fails.
    key(&mut ui, KeyCode::F(10));
    assert_eq!(ui.extension_discovery.failures.len(), 1);
    assert_eq!(ui.extensions.len(), 4);

    // F9 keeps the row without its bullet; F10 loads the same file again.
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::F(9));
    let text = screen(&mut ui, 80, 25);
    assert!(
        text.contains("Unloaded Int3 padding runs; F10 loads it again"),
        "{text}"
    );
    assert!(text.contains("    Int3 padding runs"), "{text}");
    assert!(!text.contains("•  Int3 padding runs"), "{text}");
    assert_eq!(ui.extensions.len(), 3);
    assert!(ui.extension_plugins.is_empty());
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Not loaded; F10 loads it"));
    key(&mut ui, KeyCode::F(10));
    let text = screen(&mut ui, 80, 25);
    assert!(text.contains("Loaded Int3 padding runs"), "{text}");
    assert!(text.contains("•  Int3 padding runs"), "{text}");
    assert_eq!(ui.extensions.len(), 4);
    assert_eq!(ui.extension_plugins.len(), 1);
    key(&mut ui, KeyCode::F(10));
    assert!(screen(&mut ui, 80, 25).contains("The selected entry is loaded"));
    key(&mut ui, KeyCode::F(9));
    assert_eq!(ui.extensions.len(), 3);
    key(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::F(9));
    assert!(screen(&mut ui, 80, 25).contains("Bundled extensions cannot be unloaded"));

    // Reopening the catalog does not scan again.
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(11));
    assert_eq!(ui.extensions.len(), 3);

    // A manual load survives a rescan; F4 reloads the directory, also what
    // F9 unloaded.
    let elsewhere = tempfile::tempdir().unwrap();
    let manual = elsewhere.path().join("manual.hxe");
    std::fs::write(
        &manual,
        pack("hiewbie-extension 4\nkind=operation\nid=manual\nname=Manual invert\noperation=invert-block\n", None).unwrap(),
    )
    .unwrap();
    key(&mut ui, KeyCode::F(2));
    ui.paste(manual.to_str().unwrap());
    key(&mut ui, KeyCode::Enter);
    std::fs::write(
        path.join("c-broken.hxe"),
        pack(
            "hiewbie-extension 4\nkind=operation\nid=manual\nname=Clash\noperation=invert-block\n",
            None,
        )
        .unwrap(),
    )
    .unwrap();
    key(&mut ui, KeyCode::F(4));
    assert_eq!(
        catalog_names(&ui),
        [
            "First block byte",
            "Invert block bits",
            "Manual invert",
            "Local invert",
            "Int3 padding runs"
        ]
    );
    assert_eq!(ui.extension_discovery.failures.len(), 1);
    let text = screen(&mut ui, 80, 25);
    assert!(text.contains("Rescanned: 2 loaded, 1 not loaded"), "{text}");
    assert_eq!(ui.extension_plugins.len(), 1);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn a_missing_extension_directory_is_quiet_and_an_unreadable_one_is_reported() {
    let mut ui = ui(&sample());
    let directory = tempfile::tempdir().unwrap();
    ui.extension_directory = Some(directory.path().join("absent"));
    key(&mut ui, KeyCode::F(11));
    assert_eq!(ui.extensions.len(), 2);
    assert!(ui.extension_discovery.failures.is_empty());

    let mut ui = super::ui(&sample());
    let file = directory.path().join("not-a-directory");
    std::fs::write(&file, "x").unwrap();
    ui.extension_directory = Some(file);
    key(&mut ui, KeyCode::F(11));
    assert_eq!(ui.extension_discovery.failures.len(), 1);
    assert!(
        ui.extension_discovery.failures[0]
            .1
            .starts_with("Extension directory:")
    );
}

const EDIT_ARTIFACT: &[u8] =
    include_bytes!("../../../../examples/plugins/int3-to-nop/int3-to-nop.hxe");

/// Load the edit example, mark 0x08..=0x3F, and run it.
fn propose(ui: &mut Ui<MemorySource>) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    let manifest = directory.path().join("int3-to-nop.hxe");
    std::fs::write(&manifest, EDIT_ARTIFACT).unwrap();
    ui.dispatch(Command::Goto(FileOffset::new(8)));
    key(ui, KeyCode::Char('*'));
    ui.dispatch(Command::Goto(FileOffset::new(0x3f)));
    key(ui, KeyCode::Char('*'));
    load(ui, &manifest);
    key(ui, KeyCode::Down);
    key(ui, KeyCode::Down);
    let catalog = screen(ui, 80, 25);
    assert!(
        catalog.contains("Analyze the marked block · proposes edits · v1.0.0"),
        "{catalog}"
    );
    key(ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    directory
}

#[test]
fn an_edit_extension_asks_before_it_stages_one_undoable_change() {
    let mut ui = ui(&sample());
    let _directory = propose(&mut ui);
    let review = screen(&mut ui, 80, 25);
    for expected in [
        "Int3 padding to NOP proposes changes",
        "12 bytes in 2 ranges, 00000010-0000003F",
        "00000010: CC CC CC CC → 90 90 90 90",
        "2 int3 runs become NOP",
        "Apply the changes",
    ] {
        assert!(review.contains(expected), "{expected} missing in {review}");
    }
    // Other keys keep the review open and change nothing.
    key(&mut ui, KeyCode::Down);
    assert!(screen(&mut ui, 80, 25).contains("proposes changes"));
    assert_eq!(bytes(&mut ui), sample());

    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert!(ui.editor.is_editing());
    let mut expected = sample();
    expected[0x10..0x14].fill(0x90);
    expected[0x38..0x40].fill(0x90);
    assert_eq!(bytes(&mut ui), expected);
    assert!(screen(&mut ui, 80, 25).contains("Staged 12 changed bytes"));
    // The three-byte run stays, and one undo restores the whole proposal.
    assert_eq!(&bytes(&mut ui)[0x20..0x23], &[0xcc; 3]);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), sample());
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), expected);
}

#[test]
fn a_resize_proposal_says_what_moves_and_one_undo_restores_the_length() {
    let original = b"4D 5A 90 00 tail";
    let mut ui = ui(original);
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins");
    ui.dispatch(Command::Goto(FileOffset::new(0)));
    key(&mut ui, KeyCode::Char('*'));
    ui.dispatch(Command::Goto(FileOffset::new(10)));
    key(&mut ui, KeyCode::Char('*'));
    load(&mut ui, &examples.join("hex-to-bytes/hex-to-bytes.hxe"));
    let catalog = screen(&mut ui, 80, 25);
    assert!(
        catalog.contains("Analyze the marked block · proposes edits, can resize"),
        "{catalog}"
    );
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let review = screen(&mut ui, 80, 25);
    for expected in [
        "Hex text to bytes proposes changes",
        "-11 +4 bytes in 1 range, 00000000-0000000A",
        "00000000: 34 44 20 35 41 20 39 30 … → 4D 5A 90 00",
        "The file gets 7 bytes shorter; what follows moves",
        "11 characters spell 4 bytes",
        "Apply the changes",
    ] {
        assert!(review.contains(expected), "{expected} missing in {review}");
    }
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    let all = |ui: &mut Ui<MemorySource>| {
        let mut bytes = vec![0; ui.editor.document().len() as usize];
        let document = ui.editor.document_mut();
        document.read_at(FileOffset::new(0), &mut bytes).unwrap();
        bytes
    };
    assert_eq!(all(&mut ui), b"\x4d\x5a\x90\x00 tail");
    assert!(screen(&mut ui, 80, 25).contains("Staged -11 +4 bytes; F9 saves"));
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(all(&mut ui), original);
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(all(&mut ui), b"\x4d\x5a\x90\x00 tail");
}

/// One module takes the whole way: from the fields of a format to marks and
/// comments, to the bytes, and to a change that can be undone.
#[test]
fn one_module_shows_marks_visits_and_corrects_a_field() {
    use hiewbie_core::PeChecksumProgress;

    // PE32+ with a wrong checksum and an odd length.
    const FIELD: usize = 0x40 + 88;
    let mut file = vec![0; 0x40 + 24 + 240 + 77];
    file[..2].copy_from_slice(b"MZ");
    file[0x3c] = 0x40;
    file[0x40..0x46].copy_from_slice(b"PE\0\0\x64\x86");
    file[0x54] = 240;
    file[0x58..0x5a].copy_from_slice(&[0x0b, 0x02]);
    // The alignments, and the sizes of the image and of its headers.
    for (at, value) in [(32, 0x1000_u32), (36, 0x200), (56, 0x1000), (60, 0x148)] {
        file[0x58 + at..][..4].copy_from_slice(&value.to_le_bytes());
    }
    for (index, byte) in file[0x148..].iter_mut().enumerate() {
        *byte = index as u8 + 1;
    }
    file[FIELD] = 1;
    let mut ui = ui(&file);
    ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/pe-checksum/pe-checksum.hxe");
    load(&mut ui, &example);
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("< Show >"));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());

    // The fields, with the value that the editor itself computes.
    let mut run = ui.editor.begin_pe_checksum().unwrap();
    let computed = loop {
        match ui.editor.step_pe_checksum(run).unwrap() {
            PeChecksumProgress::Pending(next) => run = next,
            PeChecksumProgress::Ready(proposal) => break proposal.proposed(),
        }
    };
    let view = screen(&mut ui, 80, 25);
    let row = format!("CheckSum  00000001  must be {computed:08X}");
    for expected in ["The checksum is wrong", "PE signature", &row] {
        assert!(view.contains(expected), "{expected} missing in {view}");
    }
    assert!(!view.contains("proposes changes"), "{view}");

    // Marks and comments, then the bytes of the field.
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(4));
    assert!(screen(&mut ui, 80, 25).contains("Added 2 comments"));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    let field = FileOffset::new(FIELD as u64);
    assert_eq!(ui.editor.cursor(), field);
    assert!(ui.editor.extension_mark(field));
    let shown = screen(&mut ui, 80, 25);
    assert!(
        shown.contains("; [pe-checksum] PE checksum, wrong"),
        "{shown}"
    );
    assert!(!ui.editor.document().is_dirty());

    // The same module proposes the four bytes.
    key(&mut ui, KeyCode::F(11));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let review = screen(&mut ui, 80, 25);
    let change = format!("{FIELD:08X}: 01 00 00 00 → ");
    for expected in ["PE checksum proposes changes", &change] {
        assert!(review.contains(expected), "{expected} missing in {review}");
    }
    key(&mut ui, KeyCode::Enter);
    let all = |ui: &mut Ui<MemorySource>| {
        let mut bytes = vec![0; ui.editor.document().len() as usize];
        let document = ui.editor.document_mut();
        document.read_at(FileOffset::new(0), &mut bytes).unwrap();
        bytes
    };
    let mut corrected = file.clone();
    corrected[FIELD..FIELD + 4].copy_from_slice(&computed.to_le_bytes());
    assert_eq!(all(&mut ui), corrected);
    // The marks described the old bytes. The comments belong to the user now.
    assert!(!ui.editor.extension_mark(field));
    assert_eq!(ui.editor.annotations().entries().len(), 2);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(all(&mut ui), file);
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(all(&mut ui), corrected);
}

#[test]
fn a_function_key_asks_for_a_value_over_the_view() {
    // Two symbols of the member `b.o`, whose header is at 0x62.
    let mut file = b"!<arch>\n".to_vec();
    let table = b"\0\0\0\x02\0\0\0\x62\0\0\0\x62first_one\0second\0\0";
    for (name, data) in [("/", &table[..]), ("b.o/", b"code")] {
        file.extend(format!("{name:<48}{:<10}`\n", data.len()).bytes());
        file.extend(data);
    }
    assert_eq!(&file[0x62..0x65], b"b.o");
    let mut ui = ui(&file);
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/library-symbols/library-symbols.hxe");
    load(&mut ui, &example);
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Symbols of a library needs values"));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let view = screen(&mut ui, 80, 25);
    for expected in ["2 symbols", "first_one", "second", "5Filter"] {
        assert!(view.contains(expected), "{expected} missing in {view}");
    }

    // The question lies over the view, and Escape leads back to it.
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::F(5));
    assert!(!ui.run_pending_extension());
    let question = screen(&mut ui, 80, 25);
    for expected in [
        "Symbols of a library: Show the names that contain a text",
        "Part of the name:",
    ] {
        assert!(
            question.contains(expected),
            "{expected} missing in {question}"
        );
    }
    assert!(!question.contains("5Filter"), "{question}");
    type_text(&mut ui, "SEC");
    key(&mut ui, KeyCode::Esc);
    assert!(!ui.run_pending_extension());
    assert!(screen(&mut ui, 80, 25).contains("2 symbols"));

    // Enter gives the module the value and then the key.
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "SEC");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let view = screen(&mut ui, 80, 25);
    assert!(view.contains("1 of 2 symbols"), "{view}");
    assert!(
        view.contains(" second  ") && !view.contains(" first_one  "),
        "{view}"
    );

    // The field starts with the last value, here and in the form of a new run.
    key(&mut ui, KeyCode::F(5));
    assert!(screen(&mut ui, 80, 25).contains("SEC"));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Enter);
    let form = screen(&mut ui, 80, 25);
    assert!(
        form.contains("needs values") && form.contains("SEC"),
        "{form}"
    );
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    assert!(screen(&mut ui, 80, 25).contains("1 of 2 symbols"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x62));
}

#[test]
fn a_discarded_or_read_only_proposal_leaves_the_document_unchanged() {
    let mut ui = ui(&sample());
    let _directory = propose(&mut ui);
    key(&mut ui, KeyCode::Esc);
    let results = screen(&mut ui, 80, 25);
    assert!(
        results.contains("Changes discarded; the document is unchanged"),
        "{results}"
    );
    // The findings stay available after the changes are discarded.
    assert!(
        results.contains("00000038     8  int3 padding"),
        "{results}"
    );
    assert_eq!(bytes(&mut ui), sample());
    assert!(!ui.editor.is_editing());
    assert!(!ui.editor.document().is_dirty());

    let mut read_only = Ui::new(
        Editor::new(Document::new(MemorySource::new(sample())), true),
        "fixture.bin".into(),
    );
    let _directory = propose(&mut read_only);
    let results = screen(&mut read_only, 80, 25);
    assert!(
        results.contains("Proposed changes discarded: the document is open read-only"),
        "{results}"
    );
    assert!(!results.contains("Enter applies"), "{results}");
    assert_eq!(bytes(&mut read_only), sample());
    assert!(!read_only.editor.document().is_dirty());
}

#[test]
fn a_session_decision_applies_or_discards_later_proposals_until_unload() {
    let mut ui = ui(&sample());
    let _directory = propose(&mut ui);
    // F5 applies this proposal and allows the module's later ones.
    key(&mut ui, KeyCode::F(5));
    assert!(ui.dialog.is_none());
    let mut expected = sample();
    expected[0x10..0x14].fill(0x90);
    expected[0x38..0x40].fill(0x90);
    assert_eq!(bytes(&mut ui), expected);
    assert!(screen(&mut ui, 80, 25).contains("edits allowed until unload"));
    // Undo, leave edit mode, and run again: the proposal applies at once.
    control(&mut ui, KeyCode::Char('z'));
    ui.dispatch(Command::DiscardEdit);
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::F(11));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    let catalog = screen(&mut ui, 80, 25);
    assert!(
        catalog.contains("Analyze the marked block · edits allowed · v1.0.0"),
        "{catalog}"
    );
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    assert!(ui.dialog.is_none());
    assert_eq!(bytes(&mut ui), expected);
    assert!(ui.editor.is_editing());
    control(&mut ui, KeyCode::Char('z'));
    ui.dispatch(Command::DiscardEdit);

    // Unloading revokes the decision; the reloaded module asks again.
    key(&mut ui, KeyCode::F(11));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::F(9));
    assert!(screen(&mut ui, 80, 25).contains("Unloaded Int3 padding to NOP"));
    key(&mut ui, KeyCode::Esc);
    propose_again(&mut ui, &_directory);
    assert!(screen(&mut ui, 80, 25).contains("proposes changes"));

    // F8 discards and denies the module's later proposals.
    key(&mut ui, KeyCode::F(8));
    let results = screen(&mut ui, 80, 25);
    assert!(
        results.contains("Changes discarded; edits denied until unload"),
        "{results}"
    );
    assert!(
        results.contains("00000038     8  int3 padding"),
        "{results}"
    );
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let results = screen(&mut ui, 80, 25);
    assert!(
        results.contains("Proposed changes discarded: edits denied until unload"),
        "{results}"
    );
    assert!(!results.contains("Enter applies once"), "{results}");
    assert_eq!(bytes(&mut ui), sample());
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn f3_shows_the_colors_that_the_extension_chose() {
    use ratatui::style::{Color, Modifier};
    let chunk = |kind: &[u8; 4], crc: [u8; 4]| [&[0; 4], &kind[..], &crc].concat();
    let image = [
        &b"\x89PNG\r\n\x1a\n"[..],
        &chunk(b"IHDR", [0; 4]),
        &chunk(b"IEND", [0xae, 0x42, 0x60, 0x82]),
    ]
    .concat();
    let mut ui = ui(&image);
    ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/png-chunks/png-chunks.hxe");
    load(&mut ui, &example);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let color_at = |ui: &mut Ui<MemorySource>, text: &str, after: usize| {
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let buffer = terminal.backend().buffer();
        let line = |y: u16| -> String { (0..80).map(|x| buffer[(x, y)].symbol()).collect() };
        let (x, y) = (0..25)
            .find_map(|y| {
                let line = line(y);
                let at = line.find(text)?;
                Some((line[..at].chars().count() + after, y))
            })
            .unwrap_or_else(|| panic!("{text} is not shown"));
        let cell = &buffer[(x as u16, y)];
        (cell.fg, cell.modifier.contains(Modifier::UNDERLINED))
    };
    // The offsets in the list have the same colors.
    key(&mut ui, KeyCode::Tab);
    assert_eq!(
        color_at(&mut ui, "0000000C     4  IHDR", 0).0,
        Color::LightCyan
    );
    assert_eq!(
        color_at(&mut ui, "00000010     4  wrong CRC", 0).0,
        Color::LightMagenta
    );
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    let row = "00000000:";
    let byte = |index: usize| "00000000:  ".len() + 3 * index;
    assert_eq!(color_at(&mut ui, row, byte(8)), (Color::LightYellow, true));
    assert_eq!(color_at(&mut ui, row, byte(12)), (Color::LightCyan, true));
    assert!(!color_at(&mut ui, row, byte(0)).1);
}

#[test]
fn a_long_report_can_be_read_to_its_end_and_marked() {
    let mut image = b"\x89PNG\r\n\x1a\n".to_vec();
    for _ in 0..1000 {
        image.extend(b"\0\0\0\0tEXt\0\0\0\0");
    }
    let mut ui = ui(&image);
    ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/png-chunks/png-chunks.hxe");
    load(&mut ui, &example);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    assert!(screen(&mut ui, 80, 25).contains("1000 chunks; no IEND at the end; 1000 wrong CRC"));
    key(&mut ui, KeyCode::F(3));
    assert!(screen(&mut ui, 80, 25).contains("Marked 3000 findings until the document changes"));
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::Enter);
    let last = 8 + 999 * 12;
    assert_eq!(ui.editor.cursor(), FileOffset::new(last));
    assert_eq!(
        ui.editor.extension_label(FileOffset::new(last + 11)),
        Some(("png-chunks", "wrong CRC"))
    );
    assert!(!ui.editor.extension_mark(FileOffset::new(last + 12)));
}

/// Load the edit example from an existing directory and run it on the
/// block that is still marked.
fn propose_again(ui: &mut Ui<MemorySource>, directory: &tempfile::TempDir) {
    load(ui, &directory.path().join("int3-to-nop.hxe"));
    key(ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
}

#[test]
fn findings_marked_with_f3_underline_bytes_until_cleared_or_unloaded() {
    use hiewbie_core::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};
    use ratatui::style::Modifier;

    let (_directory, manifest) = example(false);
    let mut ui = ui(&sample());
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(4)))
        .unwrap();
    load(&mut ui, &manifest);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    assert!(screen(&mut ui, 80, 25).contains("3Mark"));
    key(&mut ui, KeyCode::F(3));
    assert!(screen(&mut ui, 80, 25).contains("Marked 2 findings until the document changes"));
    assert!(ui.editor.extension_mark(FileOffset::new(0x10)));
    assert!(ui.editor.extension_mark(FileOffset::new(0x3f)));
    assert!(!ui.editor.extension_mark(FileOffset::new(0x20)));
    assert!(!ui.editor.document().is_dirty());
    assert!(ui.editor.annotations().entries().is_empty());

    // Enter jumps to a finding and the marks stay in the view.
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    let underlined = |row: u16| {
        (0..80).any(|x| {
            buffer[(x, row)].symbol() == "C"
                && buffer[(x, row)].modifier.contains(Modifier::UNDERLINED)
        })
    };
    let text = screen(&mut ui, 80, 25);
    let row_of = |offset: &str| {
        text.lines()
            .position(|line| line.contains(offset))
            .unwrap_or_else(|| panic!("{offset} not shown in {text}")) as u16
    };
    assert!(underlined(row_of("00000030:")));

    // The cursor shows the label of the mark under it and nothing between
    // marks. Hex prints the user's own name and comment over the rows, as
    // HIEW 8.63 does, and keeps the mark's label on the status line.
    assert!(text.contains("[int3-runs] int3 padding"), "{text}");
    for (kind, value) in [
        (TextAnnotation::Name, "gap"),
        (TextAnnotation::Comment, "check this"),
    ] {
        ui.editor
            .dispatch(Command::SetAnnotationText {
                id: None,
                domain: AnnotationDomain::File,
                kind,
                text: AnnotationText::new(value).unwrap(),
            })
            .unwrap();
    }
    let both = screen(&mut ui, 80, 25);
    let lines: Vec<&str> = both.lines().collect();
    assert!(lines[23].ends_with("[int3-runs] int3 padding"), "{both}");
    assert!(!lines[23].contains("gap"), "{both}");
    // The cursor is on the first row, so the notes start four rows below it.
    let cells = |line: &str| line.chars().skip(12).collect::<String>();
    assert_eq!(cells(lines[5]), "gap", "{both}");
    assert_eq!(cells(lines[6]), "; check this", "{both}");
    assert_eq!(ui.editor.annotations().entries().len(), 2);
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0x20)))
        .unwrap();
    assert!(!screen(&mut ui, 80, 25).contains("[int3-runs]"));
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(4)))
        .unwrap();

    // F3 in the list again clears the marks.
    key(&mut ui, KeyCode::F(11));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    key(&mut ui, KeyCode::F(3));
    assert!(screen(&mut ui, 80, 25).contains("Marks cleared"));
    assert!(!ui.editor.extension_mark(FileOffset::new(0x10)));
    // Clearing the marks leaves the user's annotations.
    assert_eq!(ui.editor.annotations().entries().len(), 2);

    // Unloading the extension removes its marks.
    key(&mut ui, KeyCode::F(3));
    assert!(ui.editor.extension_mark(FileOffset::new(0x10)));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(9));
    assert!(screen(&mut ui, 80, 25).contains("Unloaded Int3 padding runs"));
    assert!(!ui.editor.extension_mark(FileOffset::new(0x10)));
}

#[test]
fn empty_results_only_offer_cleanup_for_state_owned_by_the_same_extension() {
    let (_directory, manifest) = example(false);
    let mut ui = ui(&sample());
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(4)))
        .unwrap();
    load(&mut ui, &manifest);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(4));
    assert_eq!(ui.editor.extension_marks_owner(), Some("int3-runs"));
    assert!(
        ui.editor
            .annotations()
            .entries()
            .iter()
            .any(|entry| entry.owner.as_deref() == Some("int3-runs"))
    );

    key(&mut ui, KeyCode::Esc);
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0x3f)))
        .unwrap();
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let empty = screen(&mut ui, 80, 25);
    assert!(
        empty.contains("3Clear") && empty.contains("4Remove"),
        "{empty}"
    );

    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 100, 50);
    assert!(
        help.contains("F3       - Clear") && help.contains("F4       - Remove"),
        "{help}"
    );
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(3));
    assert_eq!(ui.editor.extension_marks_owner(), None);
    let remaining = screen(&mut ui, 80, 25);
    assert!(
        remaining.contains("4Remove") && !remaining.contains("3Clear"),
        "{remaining}"
    );
    key(&mut ui, KeyCode::F(3));
    assert_eq!(ui.editor.extension_marks_owner(), None);
    key(&mut ui, KeyCode::F(4));
    let cleared = screen(&mut ui, 80, 25);
    assert!(
        !cleared.contains("4Remove") && !cleared.contains("4Keep"),
        "{cleared}"
    );
    assert!(
        !ui.editor
            .annotations()
            .entries()
            .iter()
            .any(|entry| entry.owner.as_deref() == Some("int3-runs"))
    );
}

#[test]
fn fresh_summary_only_results_hide_mark_and_keep_and_preserve_other_owners() {
    let mut ui = ui(b"123456789");
    let revision = ui.editor.document().revision().unwrap();
    let other = hiewbie_core::ExtensionMark {
        range: FileRange {
            offset: FileOffset::new(0),
            len: 1,
        },
        label: "other".into(),
        is_name: false,
        color: None,
    };
    ui.editor
        .set_extension_marks("other", revision.clone(), vec![other.clone()])
        .unwrap();
    ui.editor
        .toggle_extension_findings("other", revision, vec![other])
        .unwrap();
    for offset in [0, 8] {
        ui.editor
            .dispatch(Command::Goto(FileOffset::new(offset)))
            .unwrap();
        key(&mut ui, KeyCode::Char('*'));
    }
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/block-sum/block-sum.hxe");
    load(&mut ui, &example);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Char('s'));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let results = screen(&mut ui, 80, 25);
    assert!(results.contains("Sum of bytes: 000001DD"), "{results}");
    for absent in ["F3 Mark", "F4 Keep", "3Mark", "4Keep"] {
        assert!(!results.contains(absent), "{absent} appears in {results}");
    }
    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 100, 50);
    assert!(help.contains("Computes one checksum"), "{help}");
    assert!(
        !help.contains("F3       -") && !help.contains("F4       -"),
        "{help}"
    );
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(4));
    assert_eq!(screen(&mut ui, 80, 25), results);
    assert!(!ui.annotation_visit.dirty);
    assert_eq!(ui.editor.extension_marks_owner(), Some("other"));
    assert!(
        ui.editor
            .annotations()
            .entries()
            .iter()
            .any(|entry| entry.owner.as_deref() == Some("other"))
    );
}

#[test]
fn findings_kept_with_f4_become_comments_that_f4_removes_again() {
    use hiewbie_core::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};

    let (_directory, manifest) = example(false);
    let mut ui = ui(&sample());
    let goto = |ui: &mut Ui<MemorySource>, offset: u64| {
        ui.editor
            .dispatch(Command::Goto(FileOffset::new(offset)))
            .unwrap();
    };
    goto(&mut ui, 0x10);
    ui.editor
        .dispatch(Command::SetAnnotationText {
            id: None,
            domain: AnnotationDomain::File,
            kind: TextAnnotation::Comment,
            text: AnnotationText::new("mine").unwrap(),
        })
        .unwrap();
    goto(&mut ui, 4);
    load(&mut ui, &manifest);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    assert!(!ui.annotation_visit.dirty);
    key(&mut ui, KeyCode::F(4));
    let shown = screen(&mut ui, 80, 25);
    assert!(
        shown.contains("Added 1 comment; 1 already there"),
        "{shown}"
    );
    // The sidecar is unsaved, the document is unchanged.
    assert!(ui.annotation_visit.dirty);
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::F(4));
    assert!(screen(&mut ui, 80, 25).contains("Removed 1 comment"));
    assert_eq!(ui.editor.annotations().entries().len(), 1);
    key(&mut ui, KeyCode::F(4));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());

    // The comment names its extension in the view and in Names.
    goto(&mut ui, 0x38);
    let shown = screen(&mut ui, 80, 25);
    assert!(shown.contains("; [int3-runs] int3 padding"), "{shown}");
    key(&mut ui, KeyCode::F(12));
    let shown = screen(&mut ui, 80, 25);
    assert!(shown.contains(" 00000010 ;mine"), "{shown}");
    assert!(
        shown.contains(" 00000038 ;[int3-runs] int3 padding"),
        "{shown}"
    );
}

#[test]
fn a_saved_decision_survives_restart_and_unload_until_f6_forgets_it() {
    let config = tempfile::tempdir().unwrap();
    let grants = config.path().join("extension-grants.json");
    let mut expected = sample();
    expected[0x10..0x14].fill(0x90);
    expected[0x38..0x40].fill(0x90);

    // Without a configuration directory Alt+F5 cannot save and changes nothing.
    let mut unsaved = ui(&sample());
    let _unsaved_directory = propose(&mut unsaved);
    alt(&mut unsaved, KeyCode::F(5));
    let review = screen(&mut unsaved, 80, 25);
    assert!(
        review.contains("No configuration directory to save the decision in"),
        "{review}"
    );
    assert!(review.contains("Apply the changes"), "{review}");
    assert_eq!(bytes(&mut unsaved), sample());

    // Alt+F5 applies and saves the decision.
    let mut first = ui(&sample());
    first.extension_grants_path = Some(grants.clone());
    let directory = propose(&mut first);
    alt(&mut first, KeyCode::F(5));
    assert!(first.dialog.is_none());
    assert_eq!(bytes(&mut first), expected);
    assert!(screen(&mut first, 80, 25).contains("edits always allowed"));
    let saved = crate::settings::extension_grants::read(&grants).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].id, "int3-to-nop");
    assert_eq!(saved[0].decision, Decision::Allow);
    // Only the ID, the artifact hash and the decision are stored; no paths.
    assert!(!std::fs::read_to_string(&grants).unwrap().contains(".hxe"));

    // A new editor restores it: the proposal applies without a review.
    let mut second = ui(&sample());
    second.extension_grants_path = Some(grants.clone());
    // The first run marks the block; later runs reuse the marked block.
    let run = |ui: &mut Ui<MemorySource>, mark: bool, expect: &str| {
        if mark {
            ui.dispatch(Command::Goto(FileOffset::new(8)));
            key(ui, KeyCode::Char('*'));
            ui.dispatch(Command::Goto(FileOffset::new(0x3f)));
            key(ui, KeyCode::Char('*'));
        }
        load(ui, &directory.path().join("int3-to-nop.hxe"));
        key(ui, KeyCode::Down);
        key(ui, KeyCode::Down);
        let catalog = screen(ui, 80, 25);
        assert!(catalog.contains(expect), "{catalog}");
        key(ui, KeyCode::Enter);
        assert!(ui.run_pending_extension());
    };
    run(
        &mut second,
        true,
        "Analyze the marked block · edits always allowed · v1.0.0",
    );
    assert!(second.dialog.is_none());
    assert_eq!(bytes(&mut second), expected);
    control(&mut second, KeyCode::Char('z'));
    second.dispatch(Command::DiscardEdit);

    // The decision is about the extension. It does not open a document that
    // the user opened read-only.
    let document = Document::new(MemorySource::new(sample()));
    let mut read_only = Ui::new(Editor::new(document, true), "fixture.bin".into());
    read_only.extension_grants_path = Some(grants.clone());
    run(
        &mut read_only,
        true,
        "Analyze the marked block · edits always allowed · v1.0.0",
    );
    let results = screen(&mut read_only, 80, 25);
    assert!(
        results.contains("Proposed changes discarded: the document is open read-only"),
        "{results}"
    );
    assert_eq!(bytes(&mut read_only), sample());
    assert!(!read_only.editor.is_editing());

    // Unload ends session decisions only; the saved one still applies.
    key(&mut second, KeyCode::F(11));
    key(&mut second, KeyCode::Down);
    key(&mut second, KeyCode::Down);
    key(&mut second, KeyCode::F(9));
    key(&mut second, KeyCode::Esc);
    run(&mut second, false, "edits always allowed");
    assert_eq!(bytes(&mut second), expected);
    control(&mut second, KeyCode::Char('z'));
    second.dispatch(Command::DiscardEdit);

    // F8 in F6 Info forgets it in the catalog and in the file, after Y.
    key(&mut second, KeyCode::F(11));
    key(&mut second, KeyCode::Down);
    key(&mut second, KeyCode::Down);
    key(&mut second, KeyCode::F(6));
    key(&mut second, KeyCode::F(8));
    key(&mut second, KeyCode::Esc);
    let kept = screen(&mut second, 80, 25);
    assert!(kept.contains("Nothing was forgotten"), "{kept}");
    assert_eq!(
        crate::settings::extension_grants::read(&grants)
            .unwrap()
            .len(),
        1
    );
    key(&mut second, KeyCode::Esc);
    let info = forget(&mut second);
    assert!(
        info.contains("Int3 padding to NOP asks again before applying edits"),
        "{info}"
    );
    assert!(
        crate::settings::extension_grants::read(&grants)
            .unwrap()
            .is_empty()
    );
    let info = forget(&mut second);
    assert!(
        info.contains("No decision for Int3 padding to NOP"),
        "{info}"
    );
    // A bundled command keeps nothing, so its Info offers no F8.
    key(&mut second, KeyCode::Up);
    key(&mut second, KeyCode::F(6));
    let info = screen(&mut second, 80, 25);
    assert!(info.contains("Bundled with hiewbie"), "{info}");
    assert!(
        !info.contains("8Forget") && !info.contains("F8 forgets"),
        "{info}"
    );
    key(&mut second, KeyCode::F(8));
    assert!(matches!(&second.dialog, Some(Dialog::Extensions(_))));
    key(&mut second, KeyCode::Esc);
    key(&mut second, KeyCode::Down);
    key(&mut second, KeyCode::Enter);
    assert!(second.run_pending_extension());
    assert!(screen(&mut second, 80, 25).contains("proposes changes"));

    // Alt+F8 discards and saves a Deny decision.
    alt(&mut second, KeyCode::F(8));
    let results = screen(&mut second, 80, 25);
    assert!(
        results.contains("Changes discarded; edits denied; F8 in F6 Info forgets"),
        "{results}"
    );
    assert_eq!(
        crate::settings::extension_grants::read(&grants).unwrap()[0].decision,
        Decision::Deny
    );
    assert_eq!(bytes(&mut second), sample());

    // A file that is not a decision list is never replaced...
    std::fs::remove_file(&grants).unwrap();
    let mut third = ui(&sample());
    third.extension_grants_path = Some(grants.clone());
    let _third_directory = propose(&mut third);
    std::fs::write(&grants, b"not json").unwrap();
    alt(&mut third, KeyCode::F(5));
    assert!(screen(&mut third, 80, 25).contains("Invalid saved decisions"));
    assert_eq!(bytes(&mut third), sample());
    assert_eq!(std::fs::read(&grants).unwrap(), b"not json");

    // ...and the catalog reports it, also after a rescan.
    let mut fourth = ui(&sample());
    fourth.extension_grants_path = Some(grants.clone());
    key(&mut fourth, KeyCode::F(11));
    let catalog = screen(&mut fourth, 80, 25);
    assert!(
        catalog.contains("extension-grants.json (not loaded)"),
        "{catalog}"
    );
    key(&mut fourth, KeyCode::F(4));
    let catalog = screen(&mut fourth, 80, 25);
    assert!(
        catalog.contains("extension-grants.json (not loaded)"),
        "{catalog}"
    );
}

const MZ_MANIFEST: &str = include_str!("../../../../examples/plugins/mz-header/mz-header.manifest");
const MZ_ARTIFACT: &[u8] = include_bytes!("../../../../examples/plugins/mz-header/mz-header.hxe");

/// A DOS header at 0x10 whose `e_lfanew` points to an AMD64 PE header.
fn pe_sample() -> Vec<u8> {
    let mut bytes = vec![0; 0x10 + 0x80 + 24 + 8];
    let header = &mut bytes[0x10..];
    header[..2].copy_from_slice(b"MZ");
    header[0x3c..0x40].copy_from_slice(&0x80_u32.to_le_bytes());
    header[0x80..0x84].copy_from_slice(b"PE\0\0");
    header[0x84..0x86].copy_from_slice(&0x8664_u16.to_le_bytes());
    header[0x86..0x88].copy_from_slice(&3_u16.to_le_bytes());
    bytes
}

/// The same file with a four-paragraph DOS header, so a program follows it.
fn pe_sample_with_program() -> Vec<u8> {
    let mut bytes = pe_sample();
    bytes[0x18] = 4;
    bytes
}

fn load_mz_header(ui: &mut Ui<MemorySource>) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    let manifest = directory.path().join("mz-header.hxe");
    std::fs::write(&manifest, MZ_ARTIFACT).unwrap();
    load(ui, &manifest);
    directory
}

/// Start the loaded example from the open catalog.
fn start_mz_header(ui: &mut Ui<MemorySource>) {
    key(ui, KeyCode::Down);
    key(ui, KeyCode::Down);
    key(ui, KeyCode::Enter);
}

fn run_mz_header(ui: &mut Ui<MemorySource>) -> tempfile::TempDir {
    let directory = load_mz_header(ui);
    start_mz_header(ui);
    assert!(ui.run_pending_extension());
    directory
}

#[test]
fn an_extension_view_lists_fields_and_goes_to_their_bytes() {
    let mut ui = ui(&pe_sample());
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0x10)))
        .unwrap();
    let _directory = run_mz_header(&mut ui);
    let view = screen(&mut ui, 80, 25);
    for expected in [
        "         - DOS header",
        "00000010 e_magic               5A4D  'MZ'",
        "00000012 e_cblp                0000",
        "DOS and PE file headers; Space folds a section",
        " 'Tab' = findings ",
        "3Mark",
    ] {
        assert!(view.contains(expected), "{expected} missing in {view}");
    }
    // A taller terminal shows more rows; the PE rows follow the DOS header.
    let tall = screen(&mut ui, 120, 50);
    for expected in [
        "0000004C e_lfanew              00000080",
        "         - PE file header",
        "00000090 Signature             00004550  'PE'",
        "00000094 Machine               8664  AMD64",
        "00000096 NumberOfSections      0003",
    ] {
        assert!(tall.contains(expected), "{expected} missing in {tall}");
    }

    // Long rows scroll sideways and back.
    let row = |frame: &str| {
        frame
            .lines()
            .find(|line| line.contains("0000002C"))
            .map(str::to_owned)
    };
    key(&mut ui, KeyCode::Right);
    let scrolled = screen(&mut ui, 80, 25);
    // Eight columns of "e_magic" and its padding scroll out of view.
    assert!(
        scrolled.contains("00000010               5A4D  'MZ'"),
        "{scrolled}"
    );
    assert!(scrolled.contains("         ader\u{20}"), "{scrolled}");
    key(&mut ui, KeyCode::Left);
    assert!(row(&screen(&mut ui, 80, 25)).unwrap().contains("e_res   "));

    // Tab shows the findings and returns to the view.
    key(&mut ui, KeyCode::Tab);
    let findings = screen(&mut ui, 80, 25);
    for expected in [
        "00000010     2  MZ signature",
        "00000090     4  PE signature",
        " 'Tab' = view ",
    ] {
        assert!(
            findings.contains(expected),
            "{expected} missing in {findings}"
        );
    }
    key(&mut ui, KeyCode::Tab);
    assert!(screen(&mut ui, 80, 25).contains("e_magic"));

    // End selects the last field, and Enter goes to it with a return position.
    key(&mut ui, KeyCode::End);
    let last = screen(&mut ui, 80, 25);
    assert!(
        last.contains("000000A6 Characteristics       0000"),
        "{last}"
    );
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), 0xa6);
    ui.editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(ui.editor.cursor().get(), 0x10);
    assert_eq!(bytes(&mut ui), pe_sample());
    assert!(!ui.editor.document().is_dirty());
}

/// A command, its range if it has one, and the text.
type TestRow<'a> = (&'a str, Option<(u64, u64)>, &'a str);

/// Run the example from the open catalog, and show these view rows as if it
/// had reported them.
fn show_rows(ui: &mut Ui<MemorySource>, rows: &[TestRow]) {
    start_mz_header(ui);
    let run = ui.take_extension_run().unwrap();
    let view = rows
        .iter()
        .map(|(command, range, text)| hiewbie_plugin::ViewRow {
            text: (*text).into(),
            link: *range,
            command: Some(RowCommand::parse(command).unwrap()),
            effect: None,
            styles: Vec::new(),
            parts: Vec::new(),
            field: None,
        })
        .collect();
    ui.finish_extension_run(
        run,
        Some(Ok(Report {
            view,
            ..Report::default()
        })),
        None,
    );
}

/// NOPs with a short jump at 4 that goes to 10h.
fn jump_sample() -> Vec<u8> {
    let mut bytes = vec![0x90; 0x40];
    bytes[4..6].copy_from_slice(&[0xeb, 0x0a]);
    bytes
}

#[test]
fn a_row_command_opens_its_dialog_once_after_the_view_closes() {
    let mut ui = ui(&jump_sample());
    ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    let rows = [("analysis.reference-list", Some((0x10, 2)), "Callers")];
    let _directory = load_mz_header(&mut ui);
    show_rows(&mut ui, &rows);
    let view = screen(&mut ui, 80, 25);
    assert!(view.contains("00000010 Callers"), "{view}");
    assert!(
        view.contains("Enter lists references to the address"),
        "{view}"
    );

    // Escape leaves the view without running the command.
    key(&mut ui, KeyCode::Esc);
    assert!(matches!(ui.dialog, Some(Dialog::Extensions(_))));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), 0);
    assert!(ui.editor.reference_list().is_none());

    // Enter closes the view, and the command opens its own dialog.
    key(&mut ui, KeyCode::F(11));
    show_rows(&mut ui, &rows);
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(ui.dialog, Some(Dialog::References(_))));
    assert_eq!(ui.editor.cursor().get(), 0x10);
    assert!(ui.editor.reference_list().is_some());

    // Closing that dialog returns to the editor, not to the view, and the
    // command does not run again.
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert!(ui.editor.reference_list().is_none());
    ui.editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(ui.editor.cursor().get(), 0);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn a_key_map_changes_typed_text_until_it_is_turned_off_or_unloaded() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("russian-keys.hxe"),
        include_bytes!("../../../../examples/key-maps/russian-keys.hxe"),
    )
    .unwrap();
    let mut ui = ui(&[b'.'; 0x20]);
    ui.extension_directory = Some(directory.path().to_owned());
    ui.text.set_profile(crate::settings::Text {
        encoding: crate::settings::Encoding::Cp866,
        ..Default::default()
    });
    // The map comes after the bundled entries.
    let select = |ui: &mut Ui<MemorySource>| {
        key(ui, KeyCode::F(11));
        for _ in BUNDLED {
            key(ui, KeyCode::Down);
        }
        screen(ui, 80, 25)
    };
    let toggle = |ui: &mut Ui<MemorySource>| {
        let view = select(ui);
        key(ui, KeyCode::Enter);
        assert!(ui.dialog.is_none());
        view
    };
    let type_text = |ui: &mut Ui<MemorySource>, text: &str| {
        for character in text.chars() {
            key(ui, KeyCode::Char(character));
        }
    };
    let bytes = |ui: &mut Ui<MemorySource>, length: usize| {
        let mut bytes = vec![0; length];
        let read = ui
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes);
        assert_eq!(read.unwrap(), length);
        bytes
    };
    let view = toggle(&mut ui);
    assert!(
        view.contains("Type other characters in Text and Hex edit"),
        "{view}"
    );
    let view = screen(&mut ui, 80, 25);
    assert!(
        view.contains("Russian keyboard: on for typed text"),
        "{view}"
    );
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Text))
        .unwrap();
    ui.begin_edit();
    type_text(&mut ui, "Ghbdtn");
    // In CP866.
    let hello = b"\x8f\xe0\xa8\xa2\xa5\xe2.";
    assert_eq!(bytes(&mut ui, 7), hello, "{}", ui.message);
    key(&mut ui, KeyCode::Esc);
    assert!(!ui.editor.is_editing());

    // Digits are digits: in Hex the map is for the characters, which the
    // column shows as CP437 here.
    ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0)))
        .unwrap();
    ui.begin_edit();
    type_text(&mut ui, "7a");
    key(&mut ui, KeyCode::Tab);
    type_text(&mut ui, "?G");
    assert_eq!(bytes(&mut ui, 4), b"z,..");
    assert!(ui.message.contains("cannot encode"), "{}", ui.message);
    key(&mut ui, KeyCode::Esc);

    // It does not change what a dialog reads.
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "c");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0xc);

    let view = toggle(&mut ui);
    assert!(view.contains("On: typed text uses this key map"), "{view}");
    assert_eq!(ui.message, "Russian keyboard: off");
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Text))
        .unwrap();
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0)))
        .unwrap();
    ui.begin_edit();
    type_text(&mut ui, "Gh");
    assert_eq!(bytes(&mut ui, 3), b"Gh.");
    key(&mut ui, KeyCode::Esc);

    toggle(&mut ui);
    select(&mut ui);
    key(&mut ui, KeyCode::F(9));
    assert!(screen(&mut ui, 80, 25).contains("Unloaded Russian keyboard"));
    key(&mut ui, KeyCode::Esc);
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0)))
        .unwrap();
    ui.begin_edit();
    type_text(&mut ui, "Gh");
    assert_eq!(bytes(&mut ui, 3), b"Gh.");
}

#[test]
fn a_row_without_a_place_runs_a_plain_command() {
    use hiewbie_core::{BookmarkCommand, BookmarkViewport, FileNavigation};

    for (index, command) in hiewbie_core::extensions::PLAIN_COMMANDS.iter().enumerate() {
        let mut ui = ui(&jump_sample());
        ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        if ["block.resize", "block.export"].contains(&command.name) {
            ui.editor.dispatch(Command::SelectWholeBlock).unwrap();
        }
        for command in [
            Command::Goto(FileOffset::new(8)),
            Command::Bookmark(BookmarkCommand::Store(BookmarkViewport {
                top: FileOffset::new(0),
                column: 0,
            })),
            Command::Goto(FileOffset::new(0)),
        ] {
            ui.editor.dispatch(command).unwrap();
        }
        let _directory = load_mz_header(&mut ui);
        // Half of the rows have a place, where the cursor goes first.
        let place = (index % 2 == 0).then_some((0x10, 2));
        show_rows(&mut ui, &[(command.name, place, "Choose")]);
        let view = screen(&mut ui, 80, 25);
        let hint = format!("Enter {}", RowCommand::Plain(command).description());
        assert!(view.contains(&hint), "{hint}: {view}");
        let action = key(&mut ui, KeyCode::Enter);
        assert!(!matches!(ui.dialog, Some(Dialog::Extensions(_))));
        let opened = match command.name {
            "annotations.open" => matches!(ui.dialog, Some(Dialog::Annotations(_))),
            "block.export" => ui.dialog.is_some(),
            "block.resize" => ui.editor.block_selection().unwrap().range.len < 0x40,
            "block.select-all" => ui.editor.block_selection().unwrap().range.len == 0x40,
            "bookmark.recall" => ui.editor.cursor().get() == 8,
            "file.arguments" => {
                matches!(action, UiAction::NavigateFile(FileNavigation::Arguments))
            }
            "file.history" => matches!(action, UiAction::NavigateFile(FileNavigation::History)),
            "file.information" => matches!(action, UiAction::FileInformation),
            "macro.open" => matches!(ui.dialog, Some(Dialog::Macro(_))),
            "macro.record" => ui.editor.is_recording(),
            "navigate.open-goto" => {
                matches!(&ui.dialog, Some(Dialog::Input(input)) if input.kind == PromptKind::Goto)
            }
            "patch.review" => ui.dialog.is_some(),
            "search.open" => matches!(ui.dialog, Some(Dialog::Search(_))),
            // With no previous query, repeat opens Search as in HIEW 8.63.
            "search.repeat" => matches!(ui.dialog, Some(Dialog::Search(_))),
            "tools.calculator" => matches!(ui.dialog, Some(Dialog::Calculator)),
            "tools.strings" => matches!(ui.dialog, Some(Dialog::Strings(_))),
            name => panic!("{name} has no expectation"),
        };
        let shown = screen(&mut ui, 80, 25);
        assert!(opened, "{}: {shown}", command.name);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn row_commands_mark_a_block_and_switch_the_view() {
    let mut ui = ui(&pe_sample_with_program());
    ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0x10)))
        .unwrap();
    let _directory = run_mz_header(&mut ui);
    let select = |ui: &mut Ui<MemorySource>, text: &str| {
        key(ui, KeyCode::Home);
        for _ in 0..40 {
            let frame = screen(ui, 120, 50);
            if frame.contains(text) {
                return;
            }
            key(ui, KeyCode::Down);
        }
        panic!("no row offers: {text}");
    };
    select(&mut ui, "Enter marks the range as a block");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    let block = ui.editor.block_selection().unwrap();
    assert!(!block.is_marking);
    assert_eq!((block.range.offset.get(), block.range.len), (0x90, 24));
    assert_eq!(ui.editor.cursor().get(), 0x90);

    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0x10)))
        .unwrap();
    key(&mut ui, KeyCode::F(11));
    start_mz_header(&mut ui);
    assert!(ui.run_pending_extension());
    select(&mut ui, "Enter shows the address in Decode");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(ui.editor.cursor().get(), 0x50);
    // The return position keeps the view the user came from.
    ui.editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor().get(), 0x10);
    assert_eq!(bytes(&mut ui), pe_sample_with_program());
}

#[test]
fn a_refused_row_command_keeps_the_view_open() {
    let mut ui = ui(&jump_sample());
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Text))
        .unwrap();
    let _directory = load_mz_header(&mut ui);
    show_rows(
        &mut ui,
        &[
            ("block.select-file-range", Some((0x10, 2)), "Mark"),
            ("view.set-mode=hex", Some((0x10, 2)), "Show"),
        ],
    );
    key(&mut ui, KeyCode::Enter);
    let refused = screen(&mut ui, 80, 25);
    assert!(
        refused.contains("Block marking is available in Hex and Code view"),
        "{refused}"
    );
    assert!(refused.contains("00000010 Mark"), "{refused}");

    // The rows describe the analyzed bytes, so a later change refuses them.
    for command in [
        Command::SetMode(ViewMode::Hex),
        Command::BeginEdit,
        Command::WriteByte(0x21),
        Command::DiscardEdit,
        Command::SetMode(ViewMode::Text),
        Command::Goto(FileOffset::new(0)),
    ] {
        ui.editor.dispatch(command).unwrap();
    }
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    let stale = screen(&mut ui, 80, 25);
    assert!(
        stale.contains("The document changed after the extension ran"),
        "{stale}"
    );
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    assert_eq!(ui.editor.cursor().get(), 0);
}

#[test]
fn an_extension_view_without_findings_or_a_pe_header_stays_usable() {
    let mut sample = pe_sample();
    sample[0x10 + 0x3c..0x10 + 0x40].copy_from_slice(&0x1000_u32.to_le_bytes());
    let mut plain = ui(&pe_sample());
    let mut ui = ui(&sample);
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0x10)))
        .unwrap();
    let _directory = run_mz_header(&mut ui);
    key(&mut ui, KeyCode::End);
    let view = screen(&mut ui, 80, 25);
    assert!(
        view.contains("e_lfanew points past the analyzed bytes"),
        "{view}"
    );

    // Without a DOS header there is no view, only the message.
    let _directory = run_mz_header(&mut plain);
    let message = screen(&mut plain, 80, 25);
    assert!(message.contains("No DOS header at the cursor"), "{message}");
    key(&mut plain, KeyCode::Tab);
    key(&mut plain, KeyCode::Esc);
    assert!(screen(&mut plain, 80, 25).contains("MZ and PE headers"));
}

#[test]
fn mouse_selection_in_an_extension_view_goes_to_the_row() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEvent, MouseEventKind};
    let mut ui = ui(&pe_sample());
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0x10)))
        .unwrap();
    let _directory = run_mz_header(&mut ui);
    let frame = screen(&mut ui, 80, 25);
    let (column, row) = frame
        .lines()
        .enumerate()
        .find_map(|(y, line)| {
            let index = line.find("00000014 e_cp")?;
            Some((line[..index].chars().count() as u16, y as u16))
        })
        .unwrap();
    let now = Instant::now();
    for kind in [
        MouseEventKind::Down(Left),
        MouseEventKind::Up(Left),
        MouseEventKind::Down(Left),
        MouseEventKind::Up(Left),
    ] {
        ui.mouse_at(
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            },
            now,
        );
    }
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), 0x14);
}

/// The section titles of the open view, with their fold marks.
fn titles(ui: &mut Ui<MemorySource>) -> Vec<&'static str> {
    let view = screen(ui, 100, 50);
    [
        "- DOS header",
        "+ DOS header",
        "- PE file header",
        "+ PE file header",
    ]
    .into_iter()
    .filter(|title| view.contains(title))
    .collect()
}

#[test]
fn a_view_folds_its_sections_and_still_goes_to_the_right_bytes() {
    let sample = pe_sample();
    let mut ui = ui(&sample);
    ui.dispatch(Command::Goto(FileOffset::new(0x10)));
    let _directory = run_mz_header(&mut ui);
    assert_eq!(titles(&mut ui), ["- DOS header", "- PE file header"]);

    // Space folds the section under the cursor. The guest keeps that state.
    key(&mut ui, KeyCode::Char(' '));
    assert!(ui.run_pending_extension());
    assert_eq!(titles(&mut ui), ["+ DOS header", "- PE file header"]);
    assert!(!screen(&mut ui, 100, 50).contains("e_magic"));

    // Enter on a row without an address reaches the guest as well.
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    assert_eq!(titles(&mut ui), ["+ DOS header", "+ PE file header"]);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    assert_eq!(titles(&mut ui), ["+ DOS header", "- PE file header"]);

    // A key the guest does not use repeats the view, and the selection stays.
    key(&mut ui, KeyCode::Char('x'));
    assert!(ui.run_pending_extension());
    assert_eq!(titles(&mut ui), ["+ DOS header", "- PE file header"]);

    // The rows moved up, and Enter still goes to the bytes of the row.
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    let view = screen(&mut ui, 100, 50);
    assert!(view.contains("00000090 Signature"), "{view}");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x90));
    assert_unchanged(&mut ui, &sample);
}

#[test]
fn the_function_keys_of_a_view_are_in_the_bar_and_in_the_help() {
    let sample = pe_sample();
    let mut ui = ui(&sample);
    ui.dispatch(Command::Goto(FileOffset::new(0x10)));
    let _directory = run_mz_header(&mut ui);
    let bar = |ui: &mut Ui<MemorySource>| {
        let screen = screen(ui, 100, 50);
        screen.trim_end().lines().last().unwrap().to_owned()
    };
    let open = bar(&mut ui);
    assert!(open.contains("5Fold") && open.contains("6Unfold"), "{open}");

    // F6 has nothing to unfold yet, and the view says why.
    key(&mut ui, KeyCode::F(6));
    assert!(!ui.run_pending_extension());
    assert!(screen(&mut ui, 100, 50).contains("Both sections are unfolded"));
    key(&mut ui, KeyCode::F(5));
    assert!(ui.run_pending_extension());
    assert_eq!(titles(&mut ui), ["+ DOS header", "+ PE file header"]);
    assert!(!screen(&mut ui, 100, 50).contains("Both sections are unfolded"));

    // The help lists the keys of the module first and runs one with Space.
    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 100, 60);
    let row = |text: &str| {
        help.lines()
            .position(|line| line.contains(text))
            .unwrap_or_else(|| panic!("no {text}: {help}"))
    };
    let disabled = row("F5       - Fold   - Both sections are folded");
    let unfold = row("F6       - Unfold - Unfold both sections");
    assert_eq!(unfold, disabled + 1);
    assert!(row("remembers that") < disabled && unfold < row("F3       - Mark"));
    assert!(!bar(&mut ui).contains("Unfold"));
    // The heading, an empty line, the help of the manifest and "Keys".
    for _ in 0..3 + MZ_MANIFEST.matches("\nhelp=").count() {
        key(&mut ui, KeyCode::Down);
    }
    // A key that does nothing now does not run from the help either.
    key(&mut ui, KeyCode::Char(' '));
    assert!(!ui.run_pending_extension());
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Char(' '));
    assert!(ui.run_pending_extension());
    assert_eq!(titles(&mut ui), ["- DOS header", "- PE file header"]);

    // The list of findings does not have these keys.
    key(&mut ui, KeyCode::Tab);
    assert!(!bar(&mut ui).contains("Fold"));
    key(&mut ui, KeyCode::F(5));
    assert!(!ui.run_pending_extension());
    assert_unchanged(&mut ui, &sample);
}

#[test]
fn a_failed_or_canceled_view_event_keeps_the_rows_and_stops_the_keys() {
    for (result, message) in [
        (
            Some(Err(crate::extension_run::RunError::Plugin(
                hiewbie_plugin::Rejection::Trap,
            ))),
            "Extension: module trapped; the view no longer takes keys",
        ),
        (None, "Canceled; the view no longer takes keys"),
    ] {
        let sample = pe_sample();
        let mut ui = ui(&sample);
        ui.dispatch(Command::Goto(FileOffset::new(0x10)));
        let _directory = run_mz_header(&mut ui);
        key(&mut ui, KeyCode::Char(' '));
        let run = ui.take_extension_run().unwrap();
        ui.finish_extension_run(run, result, None);
        let view = screen(&mut ui, 100, 50);
        assert!(view.contains(message), "{view}");
        assert_eq!(titles(&mut ui), ["- DOS header", "- PE file header"]);

        // The rows still work, but nothing reaches the guest.
        key(&mut ui, KeyCode::Char(' '));
        assert!(!ui.run_pending_extension());
        key(&mut ui, KeyCode::F(5));
        assert!(!ui.run_pending_extension());
        assert!(screen(&mut ui, 100, 50).contains("The view no longer takes keys"));
        key(&mut ui, KeyCode::Enter);
        assert!(screen(&mut ui, 100, 50).contains("This row has no address"));
        key(&mut ui, KeyCode::Down);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x10));
        assert_unchanged(&mut ui, &sample);
    }
}

/// A ZIP archive with one stored, empty entry per name.
fn zip_sample(names: &[&str]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut directory = Vec::new();
    for name in names {
        let offset = bytes.len() as u32;
        let len = name.len() as u16;
        bytes.extend(b"PK\x03\x04");
        bytes.extend([0; 22]);
        bytes.extend(len.to_le_bytes());
        bytes.extend([0; 2]);
        bytes.extend(name.as_bytes());
        directory.extend(b"PK\x01\x02");
        directory.extend([0; 24]);
        directory.extend(len.to_le_bytes());
        directory.extend([0; 12]);
        directory.extend(offset.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let start = bytes.len() as u32;
    let size = directory.len() as u32;
    let count = (names.len() as u16).to_le_bytes();
    bytes.append(&mut directory);
    bytes.extend(b"PK\x05\x06\0\0\0\0");
    bytes.extend([count, count].concat());
    bytes.extend(size.to_le_bytes());
    bytes.extend(start.to_le_bytes());
    bytes.extend([0; 2]);
    bytes
}

#[test]
fn fatbin_member_returns_through_child_history_to_the_same_parent_row() {
    let directory = tempfile::tempdir().unwrap();
    for (name, bytes) in [
        (
            "fatbin.hxe",
            &include_bytes!("../../../../plugins/fatbin/fatbin.hxe")[..],
        ),
        (
            "cubin.hxe",
            &include_bytes!("../../../../plugins/cubin/cubin.hxe")[..],
        ),
    ] {
        std::fs::write(directory.path().join(name), bytes).unwrap();
    }
    let host = include_bytes!("../../../../tests/fixtures/gpu/cuda-host.elf");
    let mut app = ui(host);
    app.extension_directory = Some(directory.path().to_owned());
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app.editor
        .document_mut()
        .overwrite(FileOffset::new(9), &[0xfe])
        .unwrap();
    app.editor.refresh_analysis();
    app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    assert!(app.editor.decode_context().overridden);
    app.dispatch(Command::Goto(FileOffset::new(0x20)));
    app.dispatch(Command::GotoFileTarget(FileOffset::new(0x30)));
    app.dispatch(Command::SelectWholeBlock);
    let selection = app.editor.block_selection().unwrap();
    let context = app.editor.decode_context();
    let revision = app.editor.document().revision().unwrap();
    index_command(&mut app, "extension.fatbin.browse");
    assert!(app.run_pending_extension());
    key(&mut app, KeyCode::Home);
    for _ in 0..5 {
        key(&mut app, KeyCode::Down);
    }
    key(&mut app, KeyCode::Char('o'));
    assert!(app.run_pending_extension());
    let selected = screen(&mut app, 100, 25);
    assert!(selected.contains("ID CB0  Enter opens CUBIN"), "{selected}");
    key(&mut app, KeyCode::Enter);
    let view = screen(&mut app, 80, 25);
    assert!(
        view.contains("CF0+45A") && view.contains("Logical RO"),
        "{view}"
    );
    assert_eq!(app.editor.document().len(), 5392);
    assert!(app.editor.is_read_only());
    assert!(app.editor.block_selection().is_none());
    assert_eq!(app.editor.cursor().get(), 0);
    index_command(&mut app, "extension.cubin.browse");
    assert!(app.run_pending_extension());
    let kernels = screen(&mut app, 100, 30);
    assert!(kernels.contains("Kernel  fill"), "{kernels}");
    key(&mut app, KeyCode::Home);
    for _ in 0..8 {
        key(&mut app, KeyCode::Down);
    }
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.cursor().get(), 0x980);
    key(&mut app, KeyCode::Backspace);
    assert!(app.editor.member_origin().is_some());
    assert_eq!(app.editor.cursor().get(), 0);
    key(&mut app, KeyCode::Backspace);
    assert_eq!(screen(&mut app, 100, 25), selected);
    // The returned selection can still export the same member.
    key(&mut app, KeyCode::Char('x'));
    assert!(app.run_pending_extension());
    assert!(screen(&mut app, 100, 25).contains("ID CB0  5392 extracted bytes"));
    key(&mut app, KeyCode::Esc);
    assert!(revision.matches(app.editor.document()));
    assert_eq!(app.editor.cursor().get(), 0x30);
    assert_eq!(app.editor.mode(), ViewMode::Hex);
    assert_eq!(app.editor.block_selection(), Some(selection));
    assert_eq!(app.editor.decode_context(), context);
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.editor.cursor().get(), 0x20);
    app.editor.document_mut().undo().unwrap();
    assert!(!app.editor.document().is_dirty());
    assert_eq!(app.editor.document().source().as_slice(), host);
}

#[test]
fn fatbin_member_plain_ptx_is_text_and_a_stale_row_cannot_replace_the_parent() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("fatbin.hxe"),
        include_bytes!("../../../../plugins/fatbin/fatbin.hxe"),
    )
    .unwrap();
    let host = include_bytes!("../../../../tests/fixtures/gpu/nv-none.fatbin");
    let mut app = ui(host);
    app.extension_directory = Some(directory.path().to_owned());
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app.dispatch(Command::Goto(FileOffset::new(0x24)));
    index_command(&mut app, "extension.fatbin.browse");
    assert!(app.run_pending_extension());
    let list = screen(&mut app, 80, 25);
    assert!(list.contains("CUDA fatbin  1/3"), "{list}");
    assert_eq!(list.matches("Enter").count(), 1, "{list}");
    key(&mut app, KeyCode::Char('o'));
    assert!(app.run_pending_extension());
    let ready = screen(&mut app, 80, 25);
    assert!(ready.contains("Enter opens PTX read-only"), "{ready}");
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.mode(), ViewMode::Text);
    assert!(app.editor.is_read_only());
    assert!(app.dialog.is_none());
    for width in [54, 80, 120] {
        let view = screen(&mut app, width, 25);
        assert!(
            view.contains("60+2B6") && view.contains("Slice RO"),
            "{view}"
        );
    }
    key(&mut app, KeyCode::Backspace);
    assert_eq!(screen(&mut app, 80, 25), ready);
    key(&mut app, KeyCode::Char('o'));
    assert!(app.run_pending_extension());
    assert_eq!(screen(&mut app, 80, 25), list);
    key(&mut app, KeyCode::Char('o'));
    assert!(app.run_pending_extension());
    app.editor
        .document_mut()
        .overwrite(FileOffset::new(0x60), b"!")
        .unwrap();
    key(&mut app, KeyCode::Enter);
    assert!(app.editor.member_origin().is_none());
    let message = screen(&mut app, 80, 25);
    assert!(message.contains("document changed"), "{message}");
    assert_eq!(app.editor.cursor().get(), 0x24);
    assert_eq!(app.editor.mode(), ViewMode::Hex);
    app.editor.document_mut().undo().unwrap();
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn fatbin_member_failed_decompression_keeps_the_stored_bytes_available() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("fatbin.hxe"),
        include_bytes!("../../../../plugins/fatbin/fatbin.hxe"),
    )
    .unwrap();
    let mut damaged = include_bytes!("../../../../tests/fixtures/gpu/nv-size.fatbin").to_vec();
    damaged[0x60] = 0;
    let mut app = ui(&damaged);
    app.extension_directory = Some(directory.path().to_owned());
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app.dispatch(Command::Goto(FileOffset::new(0x14)));
    index_command(&mut app, "extension.fatbin.browse");
    assert!(app.run_pending_extension());
    key(&mut app, KeyCode::Char('o'));
    assert!(app.run_pending_extension());
    let report = screen(&mut app, 80, 25);
    assert!(
        report.contains("Zstd") && report.contains("Enter Hex"),
        "{report}"
    );
    key(&mut app, KeyCode::Enter);
    assert!(app.editor.member_origin().is_none());
    assert_eq!(app.editor.cursor().get(), 0x60);
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.editor.cursor().get(), 0x14);
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn fatbin_navigation_uses_the_second_compressed_record_and_returns() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("fatbin.hxe"),
        include_bytes!("../../../../plugins/fatbin/fatbin.hxe"),
    )
    .unwrap();
    let host = include_bytes!("../../../../tests/fixtures/gpu/cuda-host.elf");
    let mut app = ui(host);
    app.extension_directory = Some(directory.path().to_owned());
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app.dispatch(Command::Goto(FileOffset::new(0x20)));
    index_command(&mut app, "extension.fatbin.browse");
    assert!(app.run_pending_extension());
    let view = screen(&mut app, 80, 25);
    for expected in [".nvFatBinSegment", "ID 208", "ID CB0", "1114 stored"] {
        assert!(view.contains(expected), "{view}");
    }
    key(&mut app, KeyCode::Home);
    for _ in 0..5 {
        key(&mut app, KeyCode::Down);
    }
    key(&mut app, KeyCode::Char('x'));
    assert!(app.run_pending_extension());
    let view = screen(&mut app, 80, 25);
    assert!(view.contains("ID CB0  5392 extracted bytes"), "{view}");
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.cursor().get(), 0xcf0);
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.editor.cursor().get(), 0x20);
    assert!(!app.editor.document().is_dirty());
    assert_eq!(app.editor.document().source().as_slice(), host);
}

#[test]
fn cubin_navigation_separates_code_and_elf_records_and_preserves_pending_edits() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("cubin.hxe"),
        include_bytes!("../../../../plugins/cubin/cubin.hxe"),
    )
    .unwrap();
    let mut app = ui(include_bytes!(
        "../../../../tests/fixtures/gpu/sample.cubin"
    ));
    app.extension_directory = Some(directory.path().to_owned());
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app.editor
        .document_mut()
        .overwrite(FileOffset::new(0x86a), &[1])
        .unwrap();
    for (row, at) in [
        (3, 0xb00),
        (8, 0xc00),
        (12, 0xd00),
        (13, 0x5b8),
        (14, 0x8e0),
        (15, 0x970),
    ] {
        index_command(&mut app, "extension.cubin.browse");
        assert!(app.run_pending_extension());
        let view = screen(&mut app, 100, 30);
        for expected in ["sm_90a", "Kernel  fill", "Device function  twice"] {
            assert!(view.contains(expected), "{view}");
        }
        key(&mut app, KeyCode::Home);
        for _ in 0..row {
            key(&mut app, KeyCode::Down);
        }
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.editor.cursor().get(), at);
        assert_eq!(app.editor.mode(), ViewMode::Hex);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), 0);
        assert!(app.editor.document().is_dirty());
    }
    key(&mut app, KeyCode::F(8));
    let header = screen(&mut app, 100, 30);
    assert!(
        header.contains("ELF") && !header.contains("Kernel  fill"),
        "{header}"
    );
}

#[test]
fn ptx_navigation_follows_local_labels_in_the_pending_document_and_returns() {
    let source = include_str!("../../../../tests/fixtures/gpu/source.ptx").replace('\n', "\r\n");
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("ptx.hxe"),
        include_bytes!("../../../../plugins/ptx/ptx.hxe"),
    )
    .unwrap();
    for (mode, line, at) in [
        (ViewMode::Hex, 7, source.find("done:").unwrap()),
        (ViewMode::Text, 10, source.rfind("done:").unwrap()),
    ] {
        let mut app = ui(source.as_bytes());
        app.extension_directory = Some(directory.path().to_owned());
        app.dispatch(Command::SetMode(mode));
        app.editor
            .document_mut()
            .overwrite(
                FileOffset::new(source.find("fill").unwrap() as u64),
                b"copy",
            )
            .unwrap();
        index_command(&mut app, "extension.ptx.browse");
        assert!(app.run_pending_extension());
        let view = screen(&mut app, 80, 25);
        for expected in [
            "external  helper",
            "prototype pending",
            "copy",
            "bra.uni -> done",
        ] {
            assert!(view.contains(expected), "{view}");
        }
        assert!(!view.contains("phantom"), "{view}");
        key(&mut app, KeyCode::Home);
        for _ in 0..line {
            key(&mut app, KeyCode::Down);
        }
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.editor.cursor().get(), at as u64);
        assert_eq!(app.editor.mode(), mode);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), 0);
        assert!(app.editor.document().is_dirty());
    }
}

#[test]
fn a_document_module_reads_the_whole_file_with_its_pending_edits() {
    let directory = tempfile::tempdir().unwrap();
    let manifest = directory.path().join("zip-entries.hxe");
    std::fs::write(
        &manifest,
        include_bytes!("../../../../examples/plugins/zip-entries/zip-entries.hxe"),
    )
    .unwrap();
    let names: Vec<_> = (0..300).map(|index| format!("entry-{index:03}")).collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    let mut sample = zip_sample(&names);
    let mut ui = ui(&sample);
    // Rename the first entry in the directory without saving.
    let at = sample
        .windows(13)
        .position(|window| window[..4] == *b"PK\x01\x02")
        .unwrap()
        + 46;
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(at as u64), b"EDITED")
        .unwrap();
    sample[at..at + 6].copy_from_slice(b"EDITED");
    load(&mut ui, &manifest);
    assert!(screen(&mut ui, 100, 40).contains("Analyze the whole file"));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let first = screen(&mut ui, 100, 40);
    assert!(
        first.contains("00000000            0  stored     EDITED000"),
        "{first}"
    );
    assert!(first.contains("of 300 entries; n and p change the page"));

    // The next page comes from a read during the key press.
    key(&mut ui, KeyCode::Char('n'));
    assert!(ui.run_pending_extension());
    let second = screen(&mut ui, 100, 40);
    assert!(!second.contains("EDITED000"), "{second}");
    assert!(second.contains("-300 of 300 entries"), "{second}");

    // End selects the last entry, and Enter goes to its local header.
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), FileOffset::new(299 * 39));
    assert_eq!(bytes(&mut ui), sample);
}

#[test]
fn zip_header_discovery_unload_and_restart_preserve_raw_access() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("zip-entries.hxe"),
        include_bytes!("../../../../examples/plugins/zip-entries/zip-entries.hxe"),
    )
    .unwrap();
    let sample = zip_sample(&["a.txt", "b.txt"]);
    let installed = || {
        let mut app = ui(&sample);
        app.extension_directory = Some(directory.path().to_owned());
        app.dispatch(Command::SetMode(ViewMode::Hex));
        app
    };
    let mut app = installed();
    let generation = app.editor.document().generation();
    key(&mut app, KeyCode::F(8));
    assert!(app.run_pending_extension());
    let view = screen(&mut app, 80, 25);
    assert!(view.contains("b.txt"), "{view}");
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    // The second local header follows 30 fixed bytes and the first five-byte name.
    assert_eq!(app.editor.cursor().get(), 35);
    key(&mut app, KeyCode::F(11));
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::F(9));
    let catalog = screen(&mut app, 80, 25);
    assert!(catalog.contains("Unloaded ZIP entries"), "{catalog}");
    key(&mut app, KeyCode::Esc);

    let mut absent = ui(&sample);
    absent.dispatch(Command::SetMode(ViewMode::Hex));
    absent.dispatch(Command::Goto(FileOffset::new(35)));
    for current in [&mut app, &mut absent] {
        let order = current.editor.navigation_order();
        key(current, KeyCode::F(8));
        assert!(!current.run_pending_extension());
        // Without the plugin F8 opens HIEW's MZ window over the raw bytes (FK-19).
        let output = screen(current, 100, 35);
        assert!(output.contains(" at 00000000 "), "{output}");
        assert!(output.contains("Signature"), "{output}");
        key(current, KeyCode::Esc);
        assert!(current.dialog.is_none());
        assert_eq!(current.editor.navigation_order(), order);
        assert_eq!(current.editor.cursor().get(), 35);
        key(current, KeyCode::Right);
        assert_eq!(current.editor.cursor().get(), 36);
        assert_unchanged(current, &sample);
    }
    assert_eq!(app.editor.document().generation(), generation);
    let mut restarted = installed();
    key(&mut restarted, KeyCode::F(8));
    assert!(restarted.run_pending_extension());
    assert!(screen(&mut restarted, 80, 25).contains("a.txt"));
    key(&mut restarted, KeyCode::Esc);
    assert!(restarted.dialog.is_none());
    assert_unchanged(&mut restarted, &sample);
}

#[test]
fn the_header_command_opens_the_extension_that_names_the_format() {
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/zip-entries/zip-entries.hxe");
    let sample = zip_sample(&["readme.txt"]);
    let with_reader = |bytes: &[u8]| {
        let mut ui = ui(bytes);
        load(&mut ui, &example);
        assert!(screen(&mut ui, 80, 25).contains("· opens with F8 · v1.0.0"));
        key(&mut ui, KeyCode::Esc);
        ui.dispatch(Command::SetMode(ViewMode::Hex));
        ui
    };
    let own_page = |ui: &Ui<MemorySource>| matches!(&ui.dialog, Some(Dialog::Analysis(dialog)) if dialog.page == AnalysisPage::Overview);

    let mut archive = with_reader(&sample);
    key(&mut archive, KeyCode::F(8));
    assert!(archive.run_pending_extension());
    let view = screen(&mut archive, 80, 25);
    assert!(view.contains("readme.txt"), "{view}");
    assert!(view.contains("8Header"), "{view}");
    // Escape returns to the file and not to a catalog nobody opened.
    key(&mut archive, KeyCode::Esc);
    assert!(archive.dialog.is_none());

    // F8 again shows the editor's own page for the raw file.
    key(&mut archive, KeyCode::F(8));
    assert!(archive.run_pending_extension());
    key(&mut archive, KeyCode::F(8));
    assert!(own_page(&archive));

    // A canceled run says why in the catalog, which then works as always.
    key(&mut archive, KeyCode::Esc);
    key(&mut archive, KeyCode::F(8));
    let run = archive.take_extension_run().unwrap();
    archive.finish_extension_run(run, None, None);
    assert!(screen(&mut archive, 80, 25).contains("Extension canceled"));
    key(&mut archive, KeyCode::Enter);
    assert!(archive.run_pending_extension());
    assert!(!screen(&mut archive, 80, 25).contains("8Header"));
    key(&mut archive, KeyCode::Esc);
    assert!(matches!(archive.dialog, Some(Dialog::Extensions(_))));

    // Other files and an editor without the extension keep their page, and a
    // pending edit can make a file match.
    let mut other = with_reader(b"plain bytes");
    key(&mut other, KeyCode::F(8));
    assert!(own_page(&other) && !other.run_pending_extension());
    key(&mut other, KeyCode::Esc);
    other
        .editor
        .document_mut()
        .overwrite(FileOffset::new(0), b"PK\x05\x06")
        .unwrap();
    key(&mut other, KeyCode::F(8));
    assert!(other.run_pending_extension());
    // The editor's own header comes first.
    let directory = tempfile::tempdir().unwrap();
    let artifact = std::fs::read(&example).unwrap();
    let metadata = Artifact::parse(&artifact).unwrap();
    let manifest = metadata
        .manifest()
        .replace("format=0:504B0304", "format=0:4D5A");
    std::fs::write(
        directory.path().join("zip-entries.hxe"),
        repack(&manifest, &artifact),
    )
    .unwrap();
    let mut header = vec![0; 0x200];
    header[..2].copy_from_slice(b"MZ");
    // One page in the file and a header of four paragraphs.
    (header[4], header[8], header[0x18]) = (1, 4, 0x40);
    let mut program = ui(&header);
    load(&mut program, &directory.path().join("zip-entries.hxe"));
    key(&mut program, KeyCode::Esc);
    program.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut program, KeyCode::F(8));
    assert!(program.editor.executable().is_some());
    assert!(own_page(&program) && !program.run_pending_extension());

    let mut plain = ui(&sample);
    plain.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut plain, KeyCode::F(8));
    assert!(own_page(&plain) && !plain.run_pending_extension());
}

#[test]
fn an_extension_gets_the_content_of_the_file_the_user_names() {
    let directory = tempfile::tempdir().unwrap();
    let list = directory.path().join("patterns.txt");
    std::fs::write(&list, "frame: 55 8B EC\n").unwrap();
    let mut ui = ui(b"\x90\x55\x8b\xec");
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/pattern-list/pattern-list.hxe");
    load(&mut ui, &example);
    key(&mut ui, KeyCode::Enter);
    let form = screen(&mut ui, 80, 25);
    assert!(form.contains("Pattern file:"), "{form}");
    assert!(form.contains("Enter the path of a file, at most 1 MiB"));
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Pattern file: choose a file"));

    // A directory, a missing file and a large one leave the form open.
    let large = directory.path().join("large");
    std::fs::File::create(&large)
        .unwrap()
        .set_len(1024 * 1024 + 1)
        .unwrap();
    let missing = directory.path().join("missing");
    for path in [directory.path(), &missing, &large] {
        ui.paste(path.to_str().unwrap());
        key(&mut ui, KeyCode::Enter);
        assert!(!ui.run_pending_extension());
        let error = screen(&mut ui, 80, 25);
        assert!(error.contains("Pattern file: "), "{error}");
        assert!(!error.contains("Enter the path of a file"), "{error}");
        for _ in 0..path.to_str().unwrap().len() {
            key(&mut ui, KeyCode::Backspace);
        }
    }
    ui.paste(list.to_str().unwrap());
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let results = screen(&mut ui, 80, 25);
    assert!(results.contains("1 matches of 1 patterns"), "{results}");
    assert!(results.contains("frame"), "{results}");

    // The next form starts with the same path.
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
}

/// The microcode plugin after the user named a profile of its directory.
fn microcode(ui: &mut Ui<MemorySource>, profile: &str) -> String {
    let plugin = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/microcode");
    load(ui, &plugin.join("microcode.hxe"));
    key(ui, KeyCode::Enter);
    let form = screen(ui, 80, 25);
    assert!(form.contains("Microcode profile:"), "{form}");
    ui.paste(plugin.join("profiles").join(profile).to_str().unwrap());
    key(ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    screen(ui, 80, 25)
}

#[test]
fn a_microcode_listing_leads_to_its_words() {
    // A header of four bytes in front of two words, and a part of a third.
    let words = [0x78, 0x90, 0x16, 0x8f, 0x88, 0x0e, 0x40, 0xb4];
    let mut ui = ui(&[&[0xee; 4], &words[..]].concat());
    ui.dispatch(Command::Goto(FileOffset::new(4)));
    let listing = microcode(&mut ui, "intel-8086.ucode.json");
    for row in [
        "Intel 8086 (intel-8086 1.0.0)",
        "Record 0 is at offset 4h, 3 bytes each, 21 bits",
        "0  78 90 16  SIGMA -> tmpB | CY 8",
        "1  8F 88 0E  M -> tmpC | UNC 15",
        "2  40 B4     #TRUNC",
    ] {
        assert!(listing.contains(row), "{listing}");
    }
    // The first rows are the heading. The second record starts at offset 7.
    for _ in 0..3 {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 7);
    assert!(!ui.editor.document().is_dirty());
}

/// #1504: operations behind a jump whose target is known.
#[test]
fn the_operations_behind_a_microcode_jump_lead_to_their_word() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEvent, MouseEventKind};
    let profile = r#"{"schema": 1, "id": "wide", "revision": "1",
        "record": {"bytes": 1, "bits": 8}, "fields": {"to": [7, 6, 5, 4, 3, 2, 1, 0]},
        "rules": [{"mask": "0x0", "value": "0x0", "ops": [
          {"name": "GOTO", "args": [{"field": "to"}], "target": {"kind": "jump", "low": "to"}},
          {"name": "MEMORY_READ"}, {"name": "SELECT_ALU"}, {"name": "LATCH_RESULT"},
          {"name": "LAST_OPERATION"}]}],
        "addresses": {"bits": 8, "map": [{"record": 0, "count": 64, "address": "0x0"}]}}"#;
    let text = "30  1E  05  GOTO 0x5 | MEMORY_READ | SELECT_ALU | LATCH_RESULT | LAST_OPERATION";
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("wide.ucode.json");
    std::fs::write(&file, profile).unwrap();
    let open = || {
        let mut ui = ui(&[5; 64]);
        microcode(&mut ui, file.to_str().unwrap());
        // Two rows of heading are in front of record 0.
        for _ in 0..2 + 30 {
            key(&mut ui, KeyCode::Down);
        }
        ui
    };
    for (width, height) in [(80, 25), (60, 25), (40, 20)] {
        let mut ui = open();
        let row = |ui: &mut Ui<MemorySource>| {
            let view = screen(ui, width, height);
            // The selected row starts with the offset of its selected part.
            // Record 30 is at 1Eh, and its jump leads to 5.
            let line = view.lines().find_map(|line| {
                let at = line.find("0000001E ").or_else(|| line.find("00000005 "))?;
                Some(
                    line[at + 9..]
                        .split('║')
                        .next()
                        .unwrap()
                        // The sign in the margin says that the row goes on.
                        .trim_end_matches(['►', ' '])
                        .to_owned(),
                )
            });
            line.unwrap_or_else(|| panic!("no selected row: {view}"))
        };
        let mut seen = vec![row(&mut ui)];
        assert!(text.starts_with(&seen[0]), "{seen:?}");
        for _ in 0..40 {
            key(&mut ui, KeyCode::Right);
            seen.push(row(&mut ui));
        }
        assert!(text.ends_with(seen.last().unwrap()), "{seen:?}");
        for word in text.split_whitespace() {
            assert!(
                seen.iter().any(|row| row.contains(word)),
                "{width}: {word:?} in {seen:?}"
            );
        }
        for _ in 0..40 {
            key(&mut ui, KeyCode::Left);
        }
        assert_eq!(row(&mut ui), seen[0]);
        for _ in 0..40 {
            key(&mut ui, KeyCode::Right);
        }
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor().get(), 30);
    }

    // The operand alone goes to the target.
    let mut ui = open();
    screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 5);

    let mut ui = open();
    let view = screen(&mut ui, 80, 25);
    let (column, row) = view
        .lines()
        .enumerate()
        .find_map(|(y, line)| {
            let at = line.find("30  1E").and_then(|_| line.find("MEMORY_READ"))?;
            Some((line[..at].chars().count() as u16, y as u16))
        })
        .unwrap();
    for kind in [MouseEventKind::Down(Left), MouseEventKind::Up(Left)] {
        let event = MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        ui.mouse_at(event, Instant::now());
    }
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 30);
}

/// The red window keeps the 42 inner cells of HIEW 8.63 while the text fits.
#[test]
fn an_alert_is_as_wide_as_in_hiew_until_its_text_is_longer() {
    for (cells, inner) in [(8, 42), (41, 42), (42, 42), (43, 47), (60, 64), (74, 74)] {
        for (width, height) in [(80, 25), (100, 35)] {
            let message = "x".repeat(cells);
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let screen = terminal
                .draw(|frame| {
                    super::super::render::render_compact_alert(frame, frame.area(), &message);
                })
                .unwrap()
                .buffer
                .content()
                .iter()
                .map(ratatui::buffer::Cell::symbol)
                .collect::<String>();
            let start = screen.find('║').unwrap() + '║'.len_utf8();
            let row = &screen[start..start + screen[start..].find('║').unwrap()];
            assert_eq!(row.trim(), message);
            let inner = if width == 100 && cells == 74 {
                78
            } else {
                inner
            };
            assert_eq!(row.chars().count(), inner, "{cells} in {width}");
        }
    }
}

/// #1365: a reason longer than the smallest window widens it.
#[test]
fn a_refused_decoder_file_shows_the_whole_reason() {
    let plugin = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/opcode-table/opcode-table.hxe");
    let folder = tempfile::tempdir().unwrap();
    let table = folder.path().join("toy.txt");
    std::fs::write(
        &table,
        "name Toy 16\nrecord 2 big\nF000 1100 ldi r{8:4}, {x0:8}\n",
    )
    .unwrap();
    let large = folder.path().join("large.txt");
    std::fs::write(&large, "#".repeat(70_000)).unwrap();
    for (table, reason, (width, height)) in [
        (
            &table,
            "Line 3: the value has bits that are not in the mask",
            (80, 25),
        ),
        (
            &table,
            "Line 3: the value has bits that are not in the mask",
            (100, 35),
        ),
        (&large, "the file has more than 60 KiB", (80, 25)),
    ] {
        let mut ui = ui(&[0x11, 0x22]);
        load(&mut ui, &plugin);
        key(&mut ui, KeyCode::Esc);
        control(&mut ui, KeyCode::Char('a'));
        type_text(&mut ui, "7");
        key(&mut ui, KeyCode::Enter);
        type_text(&mut ui, table.to_str().unwrap());
        key(&mut ui, KeyCode::Enter);
        let refused = screen(&mut ui, width, height);
        let row = refused.lines().find(|row| row.contains(reason));
        let row = row.unwrap_or_else(|| panic!("{refused}"));
        // The frame and two cells of the margin are on both sides of a long
        // reason, and a short one is in the middle.
        let inner = reason.len().max(38) + 4;
        assert!(row.contains(&format!("║{reason:^inner$}║")), "{refused}");
    }
}

/// #1369: C on the Auto row changed nothing and reported a change.
#[test]
fn c_reads_the_table_of_the_decoder_in_use_again() {
    use hiewbie_core::instructions::DecodeMode;

    let plugin = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/opcode-table/opcode-table.hxe");
    let folder = tempfile::tempdir().unwrap();
    let table = folder.path().join("toy.txt");
    let write = |text: &str| {
        let table_text = format!("name Toy 16\nrecord 2 big\nF000 1000 {text} r{{8:4}}\n");
        std::fs::write(&table, table_text).unwrap();
    };
    write("wrong");
    let mut ui = ui(&[0x11, 0x22]);
    load(&mut ui, &plugin);
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('a'));
    type_text(&mut ui, "7");
    key(&mut ui, KeyCode::Enter);
    type_text(&mut ui, table.to_str().unwrap());
    key(&mut ui, KeyCode::Enter);
    let shown = screen(&mut ui, 80, 25);
    assert!(shown.contains("wrong       r1"), "{shown}");

    for (again, text) in [(KeyCode::Char('c'), "ldi"), (KeyCode::F(6), "load")] {
        write(text);
        control(&mut ui, KeyCode::Char('a'));
        let listed = screen(&mut ui, 80, 25);
        assert!(
            listed.contains("║ CPU                 Toy 16 ║"),
            "{listed}"
        );
        key(&mut ui, again);
        let asked = screen(&mut ui, 80, 25);
        assert!(asked.contains("Opcode table"), "{asked}");
        // The window offers the path of the last file.
        key(&mut ui, KeyCode::Enter);
        let shown = screen(&mut ui, 80, 25);
        assert!(shown.contains(&format!("{text:<12}r1")), "{shown}");
    }

    // A decoder without profiles and without a file has nothing to change.
    let mut ui = with_decoder(&[0; 16], "plugins/gameboy/gameboy.hxe", 0);
    let name = ui.editor.contributed_architectures()[0].name;
    ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::Contributed(name))));
    control(&mut ui, KeyCode::Char('a'));
    key(&mut ui, KeyCode::Char('c'));
    assert_eq!(ui.message, "This decoder has no CPU profile to choose");
}

#[test]
fn a_decoder_asks_for_its_file_in_the_file_name_window() {
    use hiewbie_core::instructions::{ContributedName, DecodeMode};

    let plugin = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/microcode");
    let profile = plugin.join("profiles/intel-8086.ucode.json");
    let wrong = plugin.join("profiles/intel-8086.bin");
    let name = ContributedName::parse_architecture("microcode.microcode").unwrap();
    for (width, height, (left, top)) in [(80, 25, (7, 11)), (100, 35, (17, 16))] {
        let mut ui = ui(b"\xee\x78\x90\x16\x8f\x88\x0e");
        load(&mut ui, &plugin.join("microcode.hxe"));
        key(&mut ui, KeyCode::Esc);
        ui.dispatch(Command::Goto(FileOffset::new(1)));
        control(&mut ui, KeyCode::Char('a'));
        type_text(&mut ui, "7");
        let listed = screen(&mut ui, width, height);
        assert!(
            listed.contains("║ CPU           needs a file ║"),
            "{listed}"
        );

        // Enter asks for the file and Esc returns to the list.
        key(&mut ui, KeyCode::Enter);
        let asked = screen(&mut ui, width, height);
        let row = |text: &str, y: usize| -> String {
            text.lines()
                .nth(y)
                .unwrap()
                .chars()
                .skip(left)
                .take(66)
                .collect()
        };
        let title = row(&asked, top);
        assert!(title.starts_with('╔') && title.ends_with('╗'), "{asked}");
        assert!(title.contains("═ Microcode profile ═"), "{asked}");
        assert!(asked.lines().last().unwrap().contains(" 9Files"), "{asked}");
        key(&mut ui, KeyCode::Esc);
        assert!(screen(&mut ui, width, height).contains("needs a file ║"));
        assert_eq!(ui.editor.decode_mode_override(), None);

        // The plugin says why it does not take a file, and any key closes
        // the reason.
        key(&mut ui, KeyCode::Enter);
        type_text(&mut ui, wrong.to_str().unwrap());
        key(&mut ui, KeyCode::Enter);
        let refused = screen(&mut ui, width, height);
        assert!(
            refused.contains("Invalid JSON: it is not UTF-8"),
            "{refused}"
        );
        type_text(&mut ui, "x");
        let again = screen(&mut ui, width, height);
        assert!(row(&again, top + 1).contains("intel-8086.bin░"), "{again}");
        assert!(ui.editor.decoder_setup(name).is_none());
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::Esc);

        // C enters the file too.
        key(&mut ui, KeyCode::Char('c'));
        type_text(&mut ui, "no-such-file");
        key(&mut ui, KeyCode::Enter);
        assert!(screen(&mut ui, width, height).contains("no such file"));
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::F(6));
        type_text(&mut ui, profile.to_str().unwrap());
        key(&mut ui, KeyCode::Enter);
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        let code = screen(&mut ui, width, height);
        for text in [
            "789016",
            "SIGMA -> tmpB | CY 8",
            "8F880E",
            "M -> tmpC | UNC 15",
            "MICR",
        ] {
            assert!(code.contains(text), "{text}: {code}");
        }

        // The list shows what the file describes. Another decoder and back
        // asks for nothing.
        for (row, mode) in [
            ("1", DecodeMode::X86_16),
            ("7", DecodeMode::Contributed(name)),
        ] {
            control(&mut ui, KeyCode::Char('a'));
            type_text(&mut ui, row);
            if row == "7" {
                let listed = screen(&mut ui, width, height);
                assert!(
                    listed.contains("║ CPU             Intel 8086 ║"),
                    "{listed}"
                );
            }
            key(&mut ui, KeyCode::Enter);
            assert!(ui.dialog.is_none());
            assert_eq!(ui.editor.decode_context().mode, Some(mode));
        }
        // The window proposes the last file.
        control(&mut ui, KeyCode::Char('a'));
        type_text(&mut ui, "7c");
        let proposed = screen(&mut ui, width, height);
        assert!(
            row(&proposed, top + 1).contains("intel-8086.ucode.json"),
            "{proposed}"
        );
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn a_microcode_listing_has_pages_and_refuses_a_wrong_profile() {
    let mut ui = ui(&[0xa6; 300]);
    let first = microcode(&mut ui, "demo-transfer.ucode.json");
    assert!(first.contains("0  A6  MOV R1, R2"), "{first}");
    assert!(
        first.contains("Records 0 to 255 of 300, page 1 of 2"),
        "{first}"
    );
    key(&mut ui, KeyCode::F(5));
    assert!(ui.run_pending_extension());
    let second = screen(&mut ui, 80, 25);
    assert!(second.contains("256  A6  MOV R1, R2"), "{second}");
    assert!(
        second.contains("Records 256 to 299 of 300, page 2 of 2"),
        "{second}"
    );
    key(&mut ui, KeyCode::Esc);

    // The example words are not a profile. The document stays as it is.
    let refused = microcode(&mut ui, "demo-transfer.bin");
    assert!(
        refused.contains("Invalid JSON: it is not UTF-8"),
        "{refused}"
    );
    assert_eq!(ui.editor.cursor().get(), 0);
}

#[test]
fn an_extension_compares_with_a_file_above_the_limit_of_a_small_one() {
    let directory = tempfile::tempdir().unwrap();
    let other = directory.path().join("other.bin");
    let mut ui = ui(&[0x90; 0x40]);
    let mut bytes = vec![0x90; 3 * 1024 * 1024];
    bytes[0x20..0x22].fill(0xcc);
    std::fs::write(&other, &bytes).unwrap();
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/file-diff/file-diff.hxe");
    load(&mut ui, &example);
    key(&mut ui, KeyCode::Enter);
    let form = screen(&mut ui, 80, 25);
    assert!(form.contains("Other file:"), "{form}");
    assert!(form.contains("Enter the path of a file, at most 64 MiB"));
    ui.paste(other.to_str().unwrap());
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let results = screen(&mut ui, 80, 25);
    assert!(results.contains("1 difference"), "{results}");
    assert!(
        results.contains("00000020      2  90 90                       CC CC"),
        "{results}"
    );
    // Enter on the row goes to the difference.
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x20);
}

/// Let the open view fit a terminal, and run the module if it wants to know.
fn fit(ui: &mut Ui<MemorySource>, width: u16, height: u16) -> bool {
    ui.fit_extension_view(ratatui::layout::Rect::new(0, 0, width, height));
    ui.run_pending_extension()
}

/// A map of two kinds of data in a terminal of 80 x 25, whose dialog has 17
/// rows of 61 characters.
fn run_map(len: usize) -> Ui<MemorySource> {
    let mut bytes = vec![0; len / 2];
    bytes.resize(len, 0xff);
    let mut ui = ui(&bytes);
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/byte-map/byte-map.hxe");
    load(&mut ui, &example);
    assert!(!fit(&mut ui, 80, 25));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    ui
}

/// The rows of the map on the screen.
fn map_rows(ui: &mut Ui<MemorySource>, width: u16, height: u16) -> Vec<String> {
    let frame = screen(ui, width, height);
    let rows = frame.lines().filter_map(|line| {
        let mut words = line.split('║').nth(1)?.split_whitespace();
        let address = words.next().filter(|word| word.len() == 8)?;
        u64::from_str_radix(address, 16).ok()?;
        words.next().map(str::to_owned)
    });
    rows.collect()
}

#[test]
fn a_view_that_asks_for_its_size_fills_the_dialog_after_a_resize() {
    const BYTES: usize = 0x1_0000;
    let mut ui = run_map(BYTES);
    for (width, height) in [(140, 50), (200, 60), (66, 20), (80, 25)] {
        assert!(fit(&mut ui, width, height));
        let size = view_size(ratatui::layout::Rect::new(0, 0, width, height));
        let rows = map_rows(&mut ui, width, height);
        let (columns, most) = (usize::from(size.columns), usize::from(size.rows));
        // The map has at most 44 rows, and the dialog shows every row to its
        // last character. Only the last one can be shorter.
        let part = BYTES.div_ceil(columns * most.min(44));
        let count = BYTES.div_ceil(part).div_ceil(columns);
        assert_eq!(rows.len(), count, "{width} x {height}");
        for row in &rows[..rows.len() - 1] {
            assert_eq!(row.len(), columns, "{width} x {height}");
        }
        assert!(!fit(&mut ui, width, height), "the size did not change");
    }
    // Nothing runs once the results are closed.
    key(&mut ui, KeyCode::Esc);
    assert!(!fit(&mut ui, 140, 50));
}

#[test]
fn the_parts_of_a_row_are_selected_with_the_keys_and_the_mouse() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEvent, MouseEventKind};
    let mut ui = run_map(2 * 61 * 17);
    let first = screen(&mut ui, 80, 25);
    assert!(first.contains("00000000 ......"), "{first}");
    assert_eq!(map_rows(&mut ui, 80, 25).len(), 17);

    // Left and Right select a part, and Up and Down stay in its column.
    for code in [
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::Right,
        KeyCode::Right,
        KeyCode::Left,
        KeyCode::Down,
    ] {
        key(&mut ui, code);
    }
    let view = screen(&mut ui, 80, 25);
    assert!(view.contains("0000007E ......"), "{view}");

    // The module learns the selected column: a quarter around this part.
    key(&mut ui, KeyCode::Char('+'));
    assert!(ui.run_pending_extension());
    assert!(screen(&mut ui, 80, 25).contains("1 byte in a character"));
    key(&mut ui, KeyCode::Char('0'));
    assert!(ui.run_pending_extension());

    // A click selects the part under the pointer, a double click goes there.
    let view = screen(&mut ui, 80, 25);
    let (column, row) = view
        .lines()
        .enumerate()
        .find_map(|(y, line)| {
            let index = line.find("ffffff")?;
            Some((line[..index].chars().count() as u16, y as u16))
        })
        .unwrap();
    let now = Instant::now();
    let click = |ui: &mut Ui<MemorySource>| {
        for kind in [MouseEventKind::Down(Left), MouseEventKind::Up(Left)] {
            ui.mouse_at(
                MouseEvent {
                    kind,
                    column: column + 10,
                    row,
                    modifiers: KeyModifiers::NONE,
                },
                now,
            );
        }
    };
    click(&mut ui);
    // Two bytes in each character, and the row has 30 zeros before them.
    let target = FileOffset::new((8 * 61 + 31 + 10) * 2);
    let view = screen(&mut ui, 80, 25);
    let shown = format!("{:08X} ", target.get());
    assert!(view.contains(&shown), "{shown}: {view}");
    click(&mut ui);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), target);
    ui.editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
}

/// Step the extension that follows the cursor as the main loop does.
fn follow(ui: &mut Ui<MemorySource>) -> bool {
    let mut redraw = false;
    while ui.follow_pending() {
        redraw |= ui.step_follower();
    }
    redraw
}

#[test]
fn an_extension_follows_the_cursor_until_it_is_stopped_or_unloaded() {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/same-bytes/same-bytes.hxe");
    let mut data = vec![0; 0x80];
    for (index, offset) in [0x10, 0x30, 0x50].into_iter().enumerate() {
        data[offset..offset + 4].copy_from_slice(b"ABCD");
        data[offset + 8..offset + 12].copy_from_slice(&[index as u8 + 1; 4]);
    }
    data[0x60..0x64].fill(1);
    let mut ui = ui(&data);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    load(&mut ui, &directory);
    let marked = |ui: &Ui<MemorySource>, offset| ui.editor.extension_mark(FileOffset::new(offset));

    // Nothing runs behind the open catalog; closing it starts the first run.
    key(&mut ui, KeyCode::F(3));
    let catalog = screen(&mut ui, 80, 25);
    assert!(
        catalog.contains("Same bytes nearby follows the cursor; F3 stops it"),
        "{catalog}"
    );
    assert!(!ui.follow_pending());
    key(&mut ui, KeyCode::Esc);
    ui.dispatch(Command::Goto(FileOffset::new(0x30)));
    assert!(follow(&mut ui));
    assert!(marked(&ui, 0x10) && marked(&ui, 0x53) && !marked(&ui, 0x30));
    assert!(!follow(&mut ui));

    // Each move replaces the marks. The label names the extension.
    ui.dispatch(Command::Goto(FileOffset::new(0x18)));
    assert!(follow(&mut ui));
    assert!(marked(&ui, 0x60) && !marked(&ui, 0x10));
    ui.dispatch(Command::Goto(FileOffset::new(0x60)));
    assert!(follow(&mut ui));
    assert!(marked(&ui, 0x18));
    assert!(!ui.editor.document().is_dirty());
    assert!(ui.editor.annotations().entries().is_empty());

    // Marks of a finished run are a layer of their own.
    let mark = hiewbie_core::ExtensionMark {
        range: hiewbie_core::formats::FileRange {
            offset: FileOffset::new(0x70),
            len: 2,
        },
        label: "kept".into(),
        is_name: false,
        color: None,
    };
    let revision = ui.editor.document().revision().unwrap();
    ui.editor
        .set_extension_marks("other", revision, vec![mark])
        .unwrap();
    ui.dispatch(Command::Goto(FileOffset::new(0x10)));
    assert!(follow(&mut ui));
    assert!(marked(&ui, 0x70) && marked(&ui, 0x30));

    // The catalog names the state, and F3 ends it.
    key(&mut ui, KeyCode::F(11));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("· follows the cursor"), "{catalog}");
    key(&mut ui, KeyCode::F(3));
    assert!(screen(&mut ui, 80, 25).contains("no longer follows the cursor"));
    assert!(marked(&ui, 0x70) && !marked(&ui, 0x30));

    // Unloading ends it too, and no late step brings the marks back.
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Esc);
    assert!(follow(&mut ui));
    assert!(marked(&ui, 0x30));
    key(&mut ui, KeyCode::F(11));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::F(9));
    key(&mut ui, KeyCode::Esc);
    assert!(!marked(&ui, 0x30) && !ui.follow_pending());
    ui.dispatch(Command::Goto(FileOffset::new(0x30)));
    assert!(!follow(&mut ui));
    assert_eq!(bytes(&mut ui), data);
}

#[test]
fn an_extension_that_fails_while_following_stops_and_says_why() {
    // An entry count without a directory makes the ZIP example end normally;
    // an edit extension and a built-in command cannot follow at all.
    let mut ui = ui(&sample());
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut ui, KeyCode::F(11));
    key(&mut ui, KeyCode::F(3));
    assert!(screen(&mut ui, 80, 25).contains("Only analysis extensions can follow the cursor"));
    key(&mut ui, KeyCode::Esc);
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins");
    load(&mut ui, &examples.join("int3-to-nop/int3-to-nop.hxe"));
    key(&mut ui, KeyCode::F(3));
    assert!(screen(&mut ui, 80, 25).contains("that proposes edits cannot follow the cursor"));
    key(&mut ui, KeyCode::Esc);
    assert!(!ui.follow_pending());

    // A module that disappears from the session leaves nothing behind.
    load(&mut ui, &examples.join("int3-runs/int3-runs.hxe"));
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Esc);
    assert!(follow(&mut ui));
    assert!(ui.editor.extension_mark(FileOffset::new(0x10)));
    ui.extension_plugins.clear();
    ui.dispatch(Command::Goto(FileOffset::new(1)));
    assert!(follow(&mut ui));
    assert!(!ui.editor.extension_mark(FileOffset::new(0x10)));
    assert!(!ui.follow_pending());
}

#[test]
fn private_data_returns_in_the_next_session_until_f6_removes_it() {
    let state = tempfile::tempdir().unwrap();
    let data = state.path().join("extensions");
    let file = data.join("extension-mz-header.data");
    let fold = |ui: &mut Ui<MemorySource>| {
        key(ui, KeyCode::Home);
        key(ui, KeyCode::Char(' '));
    };

    let mut first = ui(&pe_sample());
    first.dispatch(Command::Goto(FileOffset::new(0x10)));
    first.extension_data_directory = Some(data.clone());
    let _directory = run_mz_header(&mut first);
    assert!(screen(&mut first, 80, 25).contains("- DOS header"));
    assert!(!file.exists());

    // A canceled or failed event stores nothing, even if the guest did.
    fold(&mut first);
    let mut run = first.take_extension_run().unwrap();
    assert!(run.analyze_here(&mut first.editor).is_ok());
    first.finish_extension_run(run, None, None);
    assert!(!file.exists());
    key(&mut first, KeyCode::Esc);
    key(&mut first, KeyCode::Enter);
    assert!(first.run_pending_extension());
    fold(&mut first);
    assert!(first.run_pending_extension());
    assert!(screen(&mut first, 80, 25).contains("+ DOS header"));
    assert_eq!(std::fs::read(&file).unwrap(), [1, 1]);
    assert!(!first.editor.document().is_dirty());

    // Another editor starts with the section folded, also after an unload.
    let mut second = ui(&pe_sample());
    second.dispatch(Command::Goto(FileOffset::new(0x10)));
    second.extension_data_directory = Some(data.clone());
    let _directory = load_mz_header(&mut second);
    key(&mut second, KeyCode::Down);
    key(&mut second, KeyCode::Down);
    let catalog = screen(&mut second, 80, 25);
    assert!(catalog.contains("· keeps data · v1.0.0"), "{catalog}");
    key(&mut second, KeyCode::F(3));
    assert!(screen(&mut second, 80, 25).contains("keeps private data cannot follow"));
    key(&mut second, KeyCode::F(9));
    key(&mut second, KeyCode::Esc);
    let _directory = run_mz_header(&mut second);
    assert!(screen(&mut second, 80, 25).contains("+ DOS header"));

    // F8 in F6 Info removes it. A run that stores nothing leaves no file.
    key(&mut second, KeyCode::Esc);
    assert!(forget(&mut second).contains("Removed the private data of MZ and PE headers"));
    assert!(!file.exists());
    assert!(forget(&mut second).contains("No private data of MZ and PE headers"));
    key(&mut second, KeyCode::Enter);
    assert!(second.run_pending_extension());
    assert!(screen(&mut second, 80, 25).contains("- DOS header"));
    assert!(!file.exists());

    // Data the editor cannot read or keep is reported.
    key(&mut second, KeyCode::Esc);
    std::fs::write(&file, vec![0; 64 * 1024 + 1]).unwrap();
    key(&mut second, KeyCode::Enter);
    assert!(!second.run_pending_extension());
    assert!(screen(&mut second, 80, 25).contains("Private data: "));
    forget(&mut second);
    second.extension_data_directory = None;
    key(&mut second, KeyCode::Enter);
    assert!(second.run_pending_extension());
    fold(&mut second);
    assert!(second.run_pending_extension());
    let view = screen(&mut second, 80, 25);
    assert!(view.contains("+ DOS header"), "{view}");
    assert!(view.contains("No state directory to keep"), "{view}");
}

#[test]
fn derived_output_goes_to_a_new_file_the_user_names() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let (document, saved) = (root.join("data.bin"), root.join("data.h"));
    std::fs::write(&document, [0xde, 0xad, 0xbe, 0xef]).unwrap();
    let source = Document::new(FileSource::open(&document).unwrap());
    let mut ui = Ui::new(
        Editor::new(source, false),
        document.clone().into_os_string(),
    );
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/copy-as-c/copy-as-c.hxe");
    for offset in [1, 2] {
        ui.dispatch(Command::Goto(FileOffset::new(offset)));
        key(&mut ui, KeyCode::Char('*'));
    }
    load(&mut ui, &example);
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("· has output · v1.0.0"), "{catalog}");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let results = screen(&mut ui, 80, 25);
    assert!(results.contains("2 bytes as a C array"), "{results}");
    assert!(results.contains("Output: 96 bytes of text"), "{results}");
    assert!(!results.contains("3Mark") && !results.contains("4Keep"));
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(4));
    assert_eq!(screen(&mut ui, 80, 25), results);
    assert_eq!(ui.editor.extension_marks_owner(), None);
    assert!(ui.editor.annotations().entries().is_empty());

    let save = |ui: &mut Ui<FileSource>, path: &std::path::Path| {
        ui.paste(path.to_str().unwrap());
        let UiAction::SaveExtensionOutput { path, append } = key(ui, KeyCode::Enter) else {
            panic!("Enter saves the output");
        };
        ui.save_extension_output(&path, append);
        screen(ui, 80, 25)
    };
    key(&mut ui, KeyCode::F(2));
    let prompt = screen(&mut ui, 80, 25);
    assert!(prompt.contains("A new file with 96 bytes of text"));
    assert!(prompt.contains(" '*' = save to clipboard "));
    assert!(matches!(key(&mut ui, KeyCode::Enter), UiAction::Continue));
    assert!(screen(&mut ui, 80, 25).contains("Enter an output path"));

    // The open document and an existing file stay as they are, and the prompt
    // keeps the path for a correction.
    let refused = save(&mut ui, &document);
    assert!(
        refused.contains("this path is the open document"),
        "{refused}"
    );
    assert_eq!(std::fs::read(&document).unwrap(), [0xde, 0xad, 0xbe, 0xef]);
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(2));
    std::fs::write(&saved, "mine").unwrap();
    let refused = save(&mut ui, &saved);
    assert!(
        refused.contains("the file exists; choose a new path"),
        "{refused}"
    );
    assert_eq!(std::fs::read(&saved).unwrap(), b"mine");
    std::fs::remove_file(&saved).unwrap();
    let UiAction::SaveExtensionOutput { path, append } = key(&mut ui, KeyCode::Enter) else {
        panic!("the prompt keeps the path");
    };
    ui.save_extension_output(&path, append);
    assert!(screen(&mut ui, 80, 25).contains("Saved 96 bytes to "));
    let text = std::fs::read_to_string(&saved).unwrap();
    assert!(
        text.ends_with("data[2] = {\n    0xad, 0xbe,\n};\n"),
        "{text}"
    );
    assert_eq!(text.len(), 96);

    // The output stays available, and the next prompt offers the last path.
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::PageDown);
    key(&mut ui, KeyCode::Enter);
    let path = saved.clone();
    assert_eq!(
        key(&mut ui, KeyCode::Enter),
        UiAction::SaveExtensionOutput {
            path: path.clone(),
            append: false
        }
    );

    // F2 adds the output to the end of that file instead.
    assert!(screen(&mut ui, 80, 25).contains(" 2Append"));
    let append = true;
    assert_eq!(
        key(&mut ui, KeyCode::F(2)),
        UiAction::SaveExtensionOutput { path, append }
    );
    ui.save_extension_output(&document, append);
    assert!(screen(&mut ui, 80, 25).contains("this path is the open document"));
    ui.save_extension_output(&saved, append);
    assert!(screen(&mut ui, 80, 25).contains("Appended 96 bytes to "));
    assert_eq!(std::fs::read_to_string(&saved).unwrap(), text.repeat(2));
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("2 bytes as a C array"));
}

#[test]
fn a_report_without_output_has_nothing_to_save() {
    let mut ui = ui(&sample());
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins");
    load(&mut ui, &examples.join("int3-runs/int3-runs.hxe"));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let results = screen(&mut ui, 80, 25);
    assert!(results.contains("3Mark") && !results.contains("Output:"));
    assert!(matches!(key(&mut ui, KeyCode::F(2)), UiAction::Continue));
    assert_eq!(screen(&mut ui, 80, 25), results);
}

#[test]
fn an_extension_asks_for_its_values_and_remembers_them() {
    let mut bytes = vec![0; 32];
    bytes[8..12].copy_from_slice(&0x40_1000_u32.to_le_bytes());
    let mut ui = ui(&bytes);
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/dwords-in-range/dwords-in-range.hxe");
    load(&mut ui, &example);
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("· has values · v1.0.0"), "{catalog}");
    key(&mut ui, KeyCode::F(3));
    assert!(screen(&mut ui, 80, 25).contains("asks for values cannot follow the cursor"));

    // Enter asks first. Nothing runs until the values are valid.
    key(&mut ui, KeyCode::Enter);
    assert!(!ui.run_pending_extension());
    let form = screen(&mut ui, 80, 25);
    for text in [
        "Dwords in a range needs values",
        "Lowest value:",
        "400000",
        "Highest value:",
        "40FFFF",
        "Enter hex number, or decimal with t",
    ] {
        assert!(form.contains(text), "{text}: {form}");
    }
    // Typing replaces the value the field came with, and an error moves to
    // the field to correct.
    for character in "401000".chars() {
        key(&mut ui, KeyCode::Char(character));
    }
    key(&mut ui, KeyCode::Tab);
    ui.paste("high");
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Enter);
    assert!(!ui.run_pending_extension());
    let error = screen(&mut ui, 80, 25);
    assert!(
        error.contains("Highest value: enter hex, or decimal with t"),
        "{error}"
    );
    for _ in 0.."high".len() {
        key(&mut ui, KeyCode::Backspace);
    }
    for character in "4198400t".chars() {
        key(&mut ui, KeyCode::Char(character));
    }
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let results = screen(&mut ui, 80, 25);
    assert!(results.contains("1 dwords in the range"), "{results}");
    assert!(results.contains("dword 00401000"), "{results}");

    // The next form starts with the last values; Escape returns to the list.
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Enter);
    let form = screen(&mut ui, 80, 25);
    assert!(
        form.contains("401000") && form.contains("4198400t"),
        "{form}"
    );
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("5Hidden"));
}

#[test]
fn f1_starts_with_what_the_extension_says_about_itself() {
    let mut ui = ui(b"123456789");
    for offset in [0, 8] {
        ui.dispatch(Command::Goto(FileOffset::new(offset)));
        key(&mut ui, KeyCode::Char('*'));
    }
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/block-sum/block-sum.hxe");
    let about = |ui: &mut Ui<MemorySource>, next: &str, absent: &[&str]| {
        key(ui, KeyCode::F(1));
        let help = screen(ui, 80, 50);
        for text in [
            "Checksum of the block 1.0.0",
            "Adler-32  as in zlib",
            "── Keys ─",
            next,
        ] {
            assert!(help.contains(text), "{help}");
        }
        for text in absent {
            assert!(
                !help.contains(text),
                "{text} unexpectedly appears in {help}"
            );
        }
        // The text scrolls like the other rows and runs nothing.
        key(ui, KeyCode::Down);
        key(ui, KeyCode::Char(' '));
        assert!(screen(ui, 80, 50).contains("Checksum of the block 1.0.0"));
        key(ui, KeyCode::Esc);
        assert!(!screen(ui, 80, 50).contains("as in zlib"));
    };
    load(&mut ui, &example);
    about(&mut ui, "Rescan", &[]);
    key(&mut ui, KeyCode::Enter);
    about(&mut ui, "[StringEdit]", &[]);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    about(&mut ui, "Escape", &["Mark", "Keep"]);
    key(&mut ui, KeyCode::Esc);

    // Neither the path field nor an operation has such a text.
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::F(1));
    assert!(!screen(&mut ui, 80, 50).contains("── Keys ─"));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 80, 50);
    assert!(
        help.contains("[Extensions]") && !help.contains("── Keys ─"),
        "{help}"
    );
}

#[test]
fn the_longest_help_fits_a_narrow_terminal() {
    let line = "W".repeat(hiewbie_core::extensions::MAX_HELP_CHARS);
    let lines = vec![line.clone(); hiewbie_core::extensions::MAX_HELP_LINES];
    let mut help = super::help::Help::new(super::help::HelpTopic::Extensions)
        .with_notes("Name 1".into(), &lines);
    let backend = ratatui::backend::TestBackend::new(80, 25);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    // The selected row has less room than the others.
    for _ in 0..3 {
        terminal
            .draw(|frame| help.render(frame, frame.area(), crate::settings::Layout::default()))
            .unwrap();
        let screen = terminal.backend().to_string();
        assert!(screen.contains(&line) && !screen.contains('►'), "{screen}");
        help.closes(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
}

#[test]
fn extension_help_marks_clipped_cells_and_keeps_combining_characters() {
    // Each line fits the 62-character HXE limit. One needs 124 cells
    // and the other only 31. Ignore the width of unrelated command rows.
    let wide = "界".repeat(hiewbie_core::extensions::MAX_HELP_CHARS);
    let combined = "e\u{301}".repeat(hiewbie_core::extensions::MAX_HELP_CHARS / 2);
    for (columns, text, glyph, expected, clipped) in [
        (80, &wide, "界", 31, true),
        (50, &combined, "e\u{301}", 31, false),
        (160, &wide, "界", 62, false),
    ] {
        let mut help = super::help::Help::new(super::help::HelpTopic::Extensions)
            .with_notes("Name 1".into(), std::slice::from_ref(text));
        let backend = ratatui::backend::TestBackend::new(columns, 25);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        for _ in 0..3 {
            terminal
                .draw(|frame| help.render(frame, frame.area(), crate::settings::Layout::default()))
                .unwrap();
            let buffer = terminal.backend().buffer();
            let cells = buffer
                .content()
                .chunks(usize::from(columns))
                .find(|row| row.iter().any(|cell| cell.symbol() == glyph))
                .unwrap();
            assert_eq!(cells.iter().any(|cell| cell.symbol() == "►"), clipped);
            assert_eq!(
                cells.iter().filter(|cell| cell.symbol() == glyph).count(),
                expected
            );
            assert_eq!(cells.iter().filter(|cell| cell.symbol() == "║").count(), 2);
            help.closes(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        }
    }
}

#[test]
fn a_choice_changes_with_the_arrows_and_takes_no_text() {
    let mut ui = ui(b"123456789");
    for offset in [0, 8] {
        ui.dispatch(Command::Goto(FileOffset::new(offset)));
        key(&mut ui, KeyCode::Char('*'));
    }
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/block-sum/block-sum.hxe");
    load(&mut ui, &example);
    key(&mut ui, KeyCode::Enter);
    let shown = |ui: &mut Ui<MemorySource>, text: &str, number: usize| {
        let form = screen(ui, 80, 25);
        assert!(form.contains(&format!("< {text} >")), "{form}");
        let hint = format!("Left and Right choose a value, {number} of 5");
        assert!(form.contains(&hint), "{form}");
    };
    shown(&mut ui, "CRC-32", 1);
    for (code, text, number) in [
        (KeyCode::Right, "CRC-16", 2),
        (KeyCode::Left, "CRC-32", 1),
        (KeyCode::Left, "XOR of bytes", 5),
        (KeyCode::Right, "CRC-32", 1),
        (KeyCode::Char(' '), "CRC-16", 2),
        (KeyCode::Char('s'), "Sum of bytes", 4),
        (KeyCode::Char('C'), "CRC-32", 1),
        (KeyCode::Char('c'), "CRC-16", 2),
        (KeyCode::Char('q'), "CRC-16", 2),
        (KeyCode::Backspace, "CRC-16", 2),
        (KeyCode::End, "XOR of bytes", 5),
        (KeyCode::Home, "CRC-32", 1),
        (KeyCode::Char('a'), "Adler-32", 3),
    ] {
        key(&mut ui, code);
        shown(&mut ui, text, number);
    }
    ui.paste("CRC-16");
    shown(&mut ui, "Adler-32", 3);

    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let results = screen(&mut ui, 80, 25);
    assert!(results.contains("Adler-32: 091E01DE"), "{results}");
    // The next form starts with the last choice.
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Enter);
    shown(&mut ui, "Adler-32", 3);
}

#[test]
fn every_label_and_error_of_a_value_fits_the_dialog() {
    for kind in ["text", "hex", "number", "file"] {
        let manifest = format!(
            "hiewbie-extension 4\nkind=plugin\nid=a\nname=A\nversion=1\n\
             input=window\nargument=a:{kind}:{}:\n",
            "L".repeat(24),
        );
        let Ok(hiewbie_core::extensions::Descriptor::Analysis(manifest)) =
            hiewbie_core::extensions::Descriptor::parse(&manifest)
        else {
            panic!("expected an analysis manifest");
        };
        for text in [String::new(), "zz".into(), "x".repeat(257), "\t".into()] {
            if let Err((_, error)) =
                manifest.argument_values(&[text], &mut |_, _, _| Ok(Vec::new()))
            {
                assert!(error.len() <= 58, "{error}");
            }
        }
    }
}

#[test]
fn a_long_run_shows_what_the_module_says() {
    let shown = |progress: &str, canceled, width| {
        let backend = ratatui::backend::TestBackend::new(width, 25);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| super::render::render_extension_run(frame, progress, canceled))
            .unwrap();
        terminal.backend().to_string()
    };
    let longest = "9".repeat(hiewbie_plugin::MAX_PROGRESS_CHARS);
    for width in [80, 60] {
        let screen = shown(&longest, false, width);
        assert!(
            screen.contains("Running the analysis extension"),
            "{screen}"
        );
        assert!(screen.contains(&longest), "{screen}");
        assert!(screen.contains(" Esc "), "{screen}");
    }
    let screen = shown("", false, 80);
    assert!(screen.contains("Running the analysis extension"));
    let screen = shown("12 of 99 MiB", true, 80);
    assert!(screen.contains("Canceling") && !screen.contains("12 of"));
}

/// A started run of the entropy example, and what it shows before it is done.
fn early_report() -> (Ui<MemorySource>, PendingRun, Report) {
    let mut ui = ui(&[0; 0x300]);
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/entropy-map/entropy-map.hxe");
    load(&mut ui, &example);
    key(&mut ui, KeyCode::Enter);
    let mut run = ui.take_extension_run().unwrap();
    let mut early = Vec::new();
    let finished = run.run(
        &mut ui.editor,
        &std::sync::atomic::AtomicBool::new(false),
        &mut |news| early.extend(news.report),
    );
    assert!(finished.is_ok());
    // A small file fits into one slice, and only the latest report counts.
    let mut report = early.pop().unwrap();
    assert_eq!((report.view.len(), report.message.take()), (3, None));
    report.view.pop();
    (ui, run, report)
}

#[test]
fn a_running_analysis_shows_its_newest_rows() {
    let (_, _, mut report) = early_report();
    let shown = |report: &Report, canceled, width, height| {
        let news = News {
            progress: Some("12 of 99 MiB".into()),
            report: Some(report.clone()),
        };
        let backend = ratatui::backend::TestBackend::new(width, height);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| render_run(frame, FileOffset::new(0x1000), &news, canceled))
            .unwrap();
        terminal.backend().to_string()
    };
    let screen = shown(&report, false, 80, 25);
    for text in [
        "00001000 00000000 ....",
        "00001100 00000100 ....",
        "12 of 99 MiB",
        "Esc stops and keeps these results",
    ] {
        assert!(screen.contains(text), "{text}: {screen}");
    }
    assert!(shown(&report, true, 80, 25).contains("Canceling"));

    let row = report.view[0].clone();
    report.view = (0..200)
        .map(|index| ViewRow {
            text: format!("part {index}"),
            ..row.clone()
        })
        .collect();
    report.message = Some("so far".into());
    for (width, height) in [(80, 25), (60, 12), (133, 60)] {
        let screen = shown(&report, false, width, height);
        assert!(screen.contains("part 199"), "{screen}");
        assert!(!screen.contains("part 0 "), "{screen}");
        assert!(screen.contains("12 of 99 MiB | so far"), "{screen}");
    }
    // Findings stand in for a module without a view.
    report.view.clear();
    report.findings = vec![Finding {
        offset: 2,
        len: 3,
        label: "header".into(),
        is_name: false,
        color: None,
    }];
    let screen = shown(&report, false, 80, 25);
    assert!(screen.contains("00001002     3  header"), "{screen}");
}

#[test]
fn a_stopped_analysis_keeps_what_it_showed() {
    let stopped = |result| {
        let (mut ui, run, report) = early_report();
        ui.finish_extension_run(run, result, Some(report));
        let shown = screen(&mut ui, 80, 25);
        (ui, shown)
    };
    let failed = |rejection| Some(Err(RunError::Plugin(rejection)));
    for result in [None, failed(Rejection::Canceled)] {
        let (mut ui, shown) = stopped(result);
        assert!(shown.contains("00000100 00000100 ...."), "{shown}");
        assert!(shown.contains("Not complete"), "{shown}");
        // The rows work as in any other view.
        key(&mut ui, KeyCode::Down);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x100));
        assert!(!ui.editor.document().is_dirty());
    }
    let limit = Rejection::Deadline(MAX_LONG_RUN_TIME);
    let (_, shown) = stopped(failed(limit));
    assert!(shown.contains("00000100 00000100 ...."), "{shown}");
    assert!(shown.contains("600-second time limit"), "{shown}");
    // After a fault in the module nothing it said counts.
    let (_, shown) = stopped(failed(Rejection::Trap));
    assert!(shown.contains("module trapped"), "{shown}");
    assert!(!shown.contains("00000100"), "{shown}");
}

#[test]
fn the_entropy_example_shows_a_row_for_each_part() {
    let mut ui = ui(&[0; 0x300]);
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/entropy-map/entropy-map.hxe");
    load(&mut ui, &example);
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("can take minutes"), "{catalog}");
    key(&mut ui, KeyCode::F(3));
    let refused = screen(&mut ui, 80, 25);
    assert!(
        refused.contains("takes minutes cannot follow the cursor"),
        "{refused}"
    );
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let view = screen(&mut ui, 80, 25);
    assert!(view.contains("0 of 3 parts have more than 7.50"), "{view}");
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x100));
}

#[test]
fn styled_rows_scroll_with_their_colors_and_the_selected_row_keeps_its_own() {
    use ratatui::style::Color;

    let mut data = vec![0; 0x100];
    data.extend(0..=255);
    data.extend([0; 0x100]);
    let mut ui = ui(&data);
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/entropy-map/entropy-map.hxe");
    load(&mut ui, &example);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    // The color of the first cell that shows `text` in the row of an address.
    let color = |ui: &mut Ui<MemorySource>, address: &str, text: &str| {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 25)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let buffer = terminal.backend().buffer();
        (0..25)
            .find_map(|y| {
                let row: Vec<_> = (0..80).map(|x| buffer[(x, y)].symbol()).collect();
                let start = row.concat().find(address)?;
                let column = row.concat()[start..].find(text)? + start;
                let column = row.concat()[..column].chars().count();
                Some(buffer[(column as u16, y)].fg)
            })
            .unwrap()
    };
    assert_eq!(color(&mut ui, "00000100 00000100", "####"), Color::Magenta);
    assert_eq!(color(&mut ui, "00000100 00000100", "8.00"), Color::Blue);
    assert_eq!(color(&mut ui, "00000200 00000200", "...."), Color::DarkGray);
    assert_eq!(color(&mut ui, "00000000 00000000", "...."), Color::White);
    // Scrolled by one step, the first eight columns are gone.
    key(&mut ui, KeyCode::Right);
    assert_eq!(color(&mut ui, "00000100  ", "####"), Color::Magenta);
    assert_eq!(color(&mut ui, "00000100  ", "8.00"), Color::Blue);
}

#[test]
fn an_extension_calls_the_service_of_another_one_while_it_is_loaded() {
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins");
    let mut ui = ui(b"\0aHR0cDovL2V4YW1wbGUuY29tLw==\0");
    load(&mut ui, &examples.join("base64-text/base64-text.hxe"));
    assert_eq!(
        ui.catalog_unavailable("extension.base64-text.inspect")
            .as_deref(),
        Some("Load an extension that provides base64 1")
    );
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("uses a service"), "{catalog}");
    key(&mut ui, KeyCode::Enter);
    assert!(!ui.run_pending_extension());
    let missing = screen(&mut ui, 80, 25);
    assert!(
        missing.contains("Load an extension that provides base64 1"),
        "{missing}"
    );
    key(&mut ui, KeyCode::Esc);

    load(&mut ui, &examples.join("base64-decoder/base64-decoder.hxe"));
    assert_eq!(
        ui.catalog_unavailable("extension.base64-text.inspect"),
        None
    );
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("Serves other extensions"), "{catalog}");
    key(&mut ui, KeyCode::Enter);
    assert!(!ui.run_pending_extension());
    let alone = screen(&mut ui, 80, 25);
    assert!(alone.contains("only works for other extensions"), "{alone}");
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let results = screen(&mut ui, 80, 25);
    assert!(results.contains("http://example.com/"), "{results}");
    assert!(results.contains("1 base64 texts"), "{results}");
    key(&mut ui, KeyCode::Esc);

    // The module follows the cursor until its service goes.
    key(&mut ui, KeyCode::F(3));
    assert!(screen(&mut ui, 80, 25).contains("Base64 text follows the cursor"));
    key(&mut ui, KeyCode::Esc);
    while ui.follow_pending() {
        ui.step_follower();
    }
    assert!(ui.editor.extension_mark(FileOffset::new(1)));
    key(&mut ui, KeyCode::F(11));
    // The last row is the one loaded last.
    for _ in 0..8 {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::F(9));
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("Unloaded Base64 decoder"), "{catalog}");
    key(&mut ui, KeyCode::Esc);
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(1)))
        .unwrap();
    while ui.follow_pending() {
        ui.step_follower();
    }
    let stopped = screen(&mut ui, 100, 25);
    assert!(
        stopped.contains("no longer follows the cursor"),
        "{stopped}"
    );
    assert!(!ui.editor.extension_mark(FileOffset::new(1)));
}

/// The example that sends requests, with a server of this test in place of the
/// one that it expects on this computer.
fn known_file(origin: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/known-file/known-file.hxe");
    let directory = tempfile::tempdir().unwrap();
    let manifest = directory.path().join("known-file.hxe");
    let artifact = std::fs::read(&example).unwrap();
    let metadata = Artifact::parse(&artifact).unwrap();
    let text = metadata.manifest().replace("http://127.0.0.1:5000", origin);
    std::fs::write(&manifest, repack(&text, &artifact)).unwrap();
    (directory, manifest)
}

/// Load the example for a server on this computer and run it up to the question.
fn ask_the_server(ui: &mut Ui<MemorySource>, manifest: &Path) -> String {
    load(ui, manifest);
    key(ui, KeyCode::Enter);
    key(ui, KeyCode::End);
    key(ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    screen(ui, 80, 25)
}

#[test]
fn a_key_in_the_results_can_send_another_request() {
    use crate::extension_http::test_server::{answer, serve};

    let server = serve(vec![
        answer("200 OK", b"{}"),
        answer("404 Not Found", b"{}"),
    ]);
    let (_directory, manifest) = known_file(&server.origin);
    let mut ui = ui(b"abc");
    let question = ask_the_server(&mut ui, &manifest);
    key(&mut ui, KeyCode::Esc);
    assert!(ui.run_pending_extension());
    let refused = screen(&mut ui, 80, 25);
    assert!(refused.contains("are refused"), "{refused}");

    // The refusal was for that run, so the key asks again.
    let again = |ui: &mut Ui<MemorySource>| {
        key(ui, KeyCode::Char('r'));
        assert!(ui.run_pending_extension());
        screen(ui, 80, 25)
    };
    assert_eq!(again(&mut ui), question);
    key(&mut ui, KeyCode::Char('y'));
    assert!(ui.run_pending_extension());
    let known = screen(&mut ui, 80, 25);
    assert!(known.contains("The server knows this file"), "{known}");

    // Ctrl+C leaves the rows as they were.
    assert_eq!(again(&mut ui), question);
    control(&mut ui, KeyCode::Char('c'));
    assert!(!ui.run_pending_extension());
    let canceled = screen(&mut ui, 80, 25);
    assert!(canceled.contains("SHA-256  BA7816BF"), "{canceled}");
    assert!(canceled.contains("no longer takes keys"), "{canceled}");
    assert_eq!(server.requests.try_iter().count(), 1);
}

#[test]
fn a_redirect_to_another_server_asks_again() {
    use crate::extension_http::test_server::serve;

    let path = "a/".repeat(140);
    let server = serve(vec![
        format!("HTTP/1.1 302 Found\r\nLocation: https://hashlookup.circl.lu/{path}\r\nConnection: close\r\n\r\n")
            .into_bytes(),
    ]);
    let (_directory, manifest) = known_file(&server.origin);
    let mut ui = ui(b"abc");
    let question = ask_the_server(&mut ui, &manifest);
    assert!(question.contains(&server.origin), "{question}");
    key(&mut ui, KeyCode::F(5));
    assert!(ui.run_pending_extension());
    let other = screen(&mut ui, 80, 25);
    for part in [
        "GET to",
        // A row shows all of its part of the address.
        &format!("║  https://hashlookup.circl.lu/{}║", "a/".repeat(19)),
        &format!("║  {}║", "a/".repeat(33)),
        // 28 characters up to the path and 280 of it, less four rows.
        "and 44 more characters",
        "with headers accept",
        "It can contain parts of the open file",
        "Allow and Deny count for this server until unload",
        "(Y)es or (N)o ?",
    ] {
        assert!(other.contains(part), "{part}: {other}");
    }
    key(&mut ui, KeyCode::Esc);
    assert!(ui.run_pending_extension());
    let refused = screen(&mut ui, 80, 25);
    assert!(
        refused.contains("requests to https://hashlookup.circl.lu are refused"),
        "{refused}"
    );
}

/// The example that runs programs, with `sort`, which every system has, in
/// place of the one for each choice, and with a name that no system has.
fn sorting() -> (tempfile::TempDir, std::path::PathBuf) {
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/file-type/file-type.hxe");
    let directory = tempfile::tempdir().unwrap();
    let manifest = directory.path().join("file-type.hxe");
    let artifact = std::fs::read(&example).unwrap();
    let metadata = Artifact::parse(&artifact).unwrap();
    let text = metadata
        .manifest()
        .replace("program=file --brief {document}", "program=sort {document}")
        .replace("program=diec {document}", "program=hiewbie-no-such-program");
    assert!(text.contains("=sort {") && text.contains("=hiewbie-no"));
    std::fs::write(&manifest, repack(&text, &artifact)).unwrap();
    (directory, manifest)
}

#[test]
fn a_program_waits_for_a_decision_of_the_user() {
    let config = tempfile::tempdir().unwrap();
    let (_directory, manifest) = sorting();
    let mut ui = ui(b"two\none\n");
    ui.extension_grants_path = Some(config.path().join("extension-grants.json"));
    load(&mut ui, &manifest);
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("runs programs"), "{catalog}");
    let ask = |ui: &mut Ui<MemorySource>| {
        key(ui, KeyCode::Enter);
        key(ui, KeyCode::Enter);
        assert!(ui.run_pending_extension());
        screen(ui, 80, 25)
    };
    // The rows are in order only if the program got the content of the file. The
    // view behind them shows it as it is.
    let sorted = |shown: &str| {
        let one = shown.rfind("one").unwrap_or(usize::MAX);
        shown.contains("file says this about the file") && one < shown.rfind("two").unwrap_or(0)
    };
    let question = ask(&mut ui);
    for part in [
        "Ask a program for the file type wants to run a program",
        "  sort {document}",
        "sort is",
        "{document} is a copy of the file with its changes",
        "It has all your rights, and the editor does not limit it",
        "Allow and Deny count for this command until unload",
        "(Y)es or (N)o ?",
    ] {
        assert!(question.contains(part), "{part}: {question}");
    }

    key(&mut ui, KeyCode::Esc);
    assert!(ui.run_pending_extension());
    let refused = screen(&mut ui, 80, 25);
    assert!(refused.contains("sort may not run"), "{refused}");
    key(&mut ui, KeyCode::Esc);

    // Yes is for this run only, and Enter is no answer.
    assert_eq!(ask(&mut ui), question);
    key(&mut ui, KeyCode::Enter);
    assert!(!ui.run_pending_extension());
    key(&mut ui, KeyCode::Char('y'));
    assert!(ui.run_pending_extension());
    let shown = screen(&mut ui, 80, 25);
    assert!(sorted(&shown), "{shown}");
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ask(&mut ui), question);

    // A saved decision is for this command and this program.
    alt(&mut ui, KeyCode::F(5));
    assert!(ui.run_pending_extension());
    let shown = screen(&mut ui, 80, 25);
    assert!(sorted(&shown), "{shown}");
    key(&mut ui, KeyCode::Esc);
    let path = ui.extension_grants_path.clone().unwrap();
    let saved = crate::settings::extension_grants::read(&path).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].decision, Decision::Allow);
    assert_eq!(
        saved[0].program.as_ref().unwrap().command,
        "sort {document}"
    );
    let shown = ask(&mut ui);
    assert!(sorted(&shown), "{shown}");
    key(&mut ui, KeyCode::Esc);
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("a program is allowed"), "{catalog}");
    let forgotten = forget(&mut ui);
    assert!(
        forgotten.contains("Ask a program for the file type asks again before running"),
        "{forgotten}"
    );
    assert_eq!(ask(&mut ui), question);
    control(&mut ui, KeyCode::Char('c'));
    assert!(!ui.run_pending_extension());

    // Nobody is asked about a program that is not there.
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let missing = screen(&mut ui, 80, 25);
    assert!(
        missing.contains("hiewbie-no-such-program is not in a directory of PATH"),
        "{missing}"
    );
}

#[test]
fn a_request_waits_for_a_decision_of_the_user() {
    use crate::extension_http::test_server::{answer, serve};

    let server = serve(vec![
        answer("200 OK", b"{}"),
        answer("404 Not Found", b"{}"),
    ]);
    let config = tempfile::tempdir().unwrap();
    let (_directory, manifest) = known_file(&server.origin);
    let mut ui = ui(b"abc");
    ui.extension_grants_path = Some(config.path().join("extension-grants.json"));
    load(&mut ui, &manifest);
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("sends requests"), "{catalog}");

    // Choose the server on this computer and run up to the question.
    let ask = |ui: &mut Ui<MemorySource>| {
        key(ui, KeyCode::Enter);
        key(ui, KeyCode::End);
        key(ui, KeyCode::Enter);
        assert!(ui.run_pending_extension());
        screen(ui, 80, 25)
    };
    let close = |ui: &mut Ui<MemorySource>| {
        key(ui, KeyCode::Esc);
        screen(ui, 80, 25)
    };
    let question = ask(&mut ui);
    for part in [
        "Look up the file by its hash wants to send a request",
        "GET to",
        &format!("  {}/lookup/sha256/BA7816BF", server.origin),
        "with headers accept",
        "It can contain parts of the open file",
        "(Y)es or (N)o ?",
    ] {
        assert!(question.contains(part), "{part}: {question}");
    }
    // Other keys change nothing.
    key(&mut ui, KeyCode::Char('x'));
    assert_eq!(screen(&mut ui, 80, 25), question);
    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 80, 25);
    assert!(help.contains("Look up the file by its hash"), "{help}");
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), question);

    key(&mut ui, KeyCode::Esc);
    assert!(ui.run_pending_extension());
    let refused = screen(&mut ui, 80, 25);
    assert!(refused.contains("SHA-256  BA7816BF"), "{refused}");
    assert!(
        refused.contains(&format!("requests to {} are refused", server.origin)),
        "{refused}"
    );
    close(&mut ui);
    // That counted for one run only, and Ctrl+C ends a run.
    assert_eq!(ask(&mut ui), question);
    control(&mut ui, KeyCode::Char('c'));
    let canceled = screen(&mut ui, 80, 25);
    assert!(canceled.contains("Extension canceled"), "{canceled}");
    assert!(!ui.run_pending_extension());
    assert!(server.requests.try_recv().is_err());

    assert_eq!(ask(&mut ui), question);
    key(&mut ui, KeyCode::Enter);
    assert!(!ui.run_pending_extension());
    key(&mut ui, KeyCode::Char('y'));
    assert!(ui.run_pending_extension());
    let known = screen(&mut ui, 80, 25);
    assert!(known.contains("The server knows this file"), "{known}");
    close(&mut ui);

    // F5 counts until the module unloads.
    assert_eq!(ask(&mut ui), question);
    key(&mut ui, KeyCode::F(5));
    assert!(ui.run_pending_extension());
    let unknown = screen(&mut ui, 80, 25);
    assert!(
        unknown.contains("The server does not know this file"),
        "{unknown}"
    );
    close(&mut ui);
    // The server of this test is gone, so the request fails without a question.
    drop(server);
    let failed = ask(&mut ui);
    assert!(failed.contains("http://127.0.0.1:"), "{failed}");
    assert!(!failed.contains("wants to send a request"), "{failed}");
    close(&mut ui);
    let forgotten = forget(&mut ui);
    assert!(
        forgotten.contains("Look up the file by its hash asks again before sending"),
        "{forgotten}"
    );

    // Alt+F8 saves the decision for this module and this server only.
    assert_eq!(ask(&mut ui), question);
    alt(&mut ui, KeyCode::F(8));
    assert!(ui.run_pending_extension());
    assert!(screen(&mut ui, 80, 25).contains("are refused"));
    close(&mut ui);
    let path = ui.extension_grants_path.clone().unwrap();
    let saved = crate::settings::extension_grants::read(&path).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].decision, Decision::Deny);
    let origin = saved[0].origin.clone().unwrap();
    assert!(question.contains(&origin), "{origin}");
    let refused = ask(&mut ui);
    assert!(refused.contains("are refused"), "{refused}");
    close(&mut ui);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let other = screen(&mut ui, 80, 25);
    assert!(other.contains("https://hashlookup.circl.lu/"), "{other}");
    assert!(other.contains("(Y)es or (N)o ?"), "{other}");
}

/// A PE file that was linked at this time, up to the COFF header.
fn linked_at(seconds: u32) -> Vec<u8> {
    let mut bytes = vec![0; 0x58];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[0x3c] = 0x40;
    bytes[0x40..0x44].copy_from_slice(b"PE\0\0");
    bytes[0x48..0x4c].copy_from_slice(&seconds.to_le_bytes());
    bytes
}

#[test]
fn a_row_changes_the_file_time_only_after_a_question() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("linked.exe");
    std::fs::write(&path, linked_at(951_827_696)).unwrap();
    let time = |seconds| std::time::UNIX_EPOCH + Duration::from_secs(seconds);
    let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_modified(time(1_200_000_000)).unwrap();
    drop(file);
    let modified = || std::fs::metadata(&path).unwrap().modified().unwrap();
    let open = |read_only| {
        let document = Document::new(FileSource::open(&path).unwrap());
        let name = path.clone().into_os_string();
        let mut ui = Ui::new(Editor::new(document, read_only), name);
        let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plugins/pe-time/pe-time.hxe");
        load(&mut ui, &example);
        let catalog = screen(&mut ui, 80, 25);
        assert!(
            catalog.contains("· has links, sets the time · v1.0.0"),
            "{catalog}"
        );
        key(&mut ui, KeyCode::Enter);
        assert!(ui.run_pending_extension());
        key(&mut ui, KeyCode::Down);
        let view = screen(&mut ui, 80, 25);
        assert!(
            view.contains("00000048 Linked 2000-02-29 12:34:56 UTC"),
            "{view}"
        );
        assert!(
            view.contains("Enter asks to set the time of the file"),
            "{view}"
        );
        assert!(matches!(key(&mut ui, KeyCode::Enter), UiAction::Continue));
        ui
    };

    let mut ui = open(false);
    let question = screen(&mut ui, 80, 25);
    for part in [
        "PE link time wants to change the time of the file",
        "2000-02-29 12:34:56 UTC",
        "The editor cannot undo it",
        "(Y)es or (N)o ?",
    ] {
        assert!(question.contains(part), "{part}: {question}");
    }
    // Nothing takes it back, so Enter is no answer.
    for code in [KeyCode::Char('*'), KeyCode::Enter, KeyCode::F(5)] {
        key(&mut ui, code);
        assert_eq!(screen(&mut ui, 80, 25), question);
    }
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("Enter asks to set the time"));
    assert_eq!(modified(), time(1_200_000_000));

    key(&mut ui, KeyCode::Enter);
    assert_eq!(key(&mut ui, KeyCode::Char('y')), UiAction::CarryOutRow);
    ui.carry_out_row();
    let done = screen(&mut ui, 80, 25);
    assert!(
        done.contains("The time was 2008-01-10 21:20:00, now 2000-02-29 12:34:56"),
        "{done}"
    );
    assert_eq!(modified(), time(951_827_696));
    assert_eq!(std::fs::read(&path).unwrap(), linked_at(951_827_696));
    // The view is still the one of this document, and the file can be edited.
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), 0x48);

    // Pending changes come first: a save would lose the time again.
    let mut ui = open(false);
    for command in [Command::BeginEdit, Command::WriteByte(0x21)] {
        ui.editor.dispatch(command).unwrap();
    }
    ui.carry_out_row();
    let refused = screen(&mut ui, 80, 25);
    assert!(
        refused.contains("Save or discard the changes of the file first"),
        "{refused}"
    );

    let mut ui = open(true);
    ui.carry_out_row();
    let refused = screen(&mut ui, 80, 25);
    assert!(
        refused.contains("The file is open for reading only"),
        "{refused}"
    );
    assert_eq!(modified(), time(951_827_696));
}

#[test]
fn a_link_is_shown_before_a_browser_gets_it() {
    let mut ui = ui(&linked_at(0));
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/pe-time/pe-time.hxe");
    load(&mut ui, &example);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    key(&mut ui, KeyCode::End);
    let view = screen(&mut ui, 80, 25);
    assert!(view.contains("Linked 1970-01-01 00:00:00 UTC"), "{view}");
    assert!(view.contains("Enter asks to open a link"), "{view}");
    key(&mut ui, KeyCode::Enter);
    let question = screen(&mut ui, 80, 25);
    for part in [
        "PE link time wants to open a link",
        // The whole URL, in rows of a fixed width.
        "  https://learn.microsoft.com/windows/win32/debug/pe-form",
        "It can contain parts of the open file",
        "(Y)es, (N)o or '*' = copy ?",
    ] {
        assert!(question.contains(part), "{part}: {question}");
    }
    // Yes would start the browser of whoever runs this test, so the PTY
    // test does that with a program of its own.
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    assert_eq!(key(&mut ui, KeyCode::Char('y')), UiAction::CarryOutRow);
    assert_eq!(screen(&mut ui, 80, 25), question);
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("Enter asks to open a link"));
    key(&mut ui, KeyCode::Esc);
    assert!(matches!(ui.dialog, Some(Dialog::Extensions(_))));
}

#[test]
fn nes_index_matches_logical_bytes_at_open_and_dispatch_beside_f8() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/nes-cartridge/nes-cartridge.hxe");
    let installed = |input: &[u8]| {
        let mut app = ui(input);
        load(&mut app, &path);
        key(&mut app, KeyCode::Esc);
        app.dispatch(Command::SetMode(ViewMode::Hex));
        app
    };
    let mut cart = installed(&nes_images::homebrew());
    key(&mut cart, KeyCode::F(8));
    assert!(cart.run_pending_extension());
    assert!(matches!(cart.dialog, Some(Dialog::Screen(_))));
    assert!(screen(&mut cart, 80, 25).contains("NES 2.0 cartridge"));
    key(&mut cart, KeyCode::Esc);
    assert!(cart.run_pending_extension());
    assert!(cart.dialog.is_none());
    index_command(&mut cart, "nes cartridge index");
    let shown = screen(&mut cart, 80, 25);
    assert!(cart.run_pending_extension(), "{shown}");
    let result = screen(&mut cart, 80, 25);
    assert!(result.contains("Mapper 0  NROM"), "{result}");
    assert!(result.contains("00000010 CPU $8000"));
    assert!(!result.contains("00000010 00000010"));
    assert!(!result.contains("Esc returns"), "{result}");
    for (width, height) in [(80, 25), (100, 35)] {
        let grid = screen_cells(&mut cart, width, height);
        let x = (width - 76) / 2 + 4;
        assert_eq!(grid[(x - 2, 3)].symbol(), "╔");
        assert_eq!(grid[(x - 2, 3)].bg, Color::Cyan);
        assert_eq!(
            (grid[(x, 6)].fg, grid[(x, 6)].bg),
            (Color::White, Color::Black)
        );
        assert_eq!(
            (grid[(x, 7)].fg, grid[(x, 7)].bg),
            (Color::Blue, Color::Cyan)
        );
    }
    key(&mut cart, KeyCode::Home);
    let summary = screen(&mut cart, 80, 25);
    assert!(!summary.contains("Enter goes to the address"), "{summary}");
    key(&mut cart, KeyCode::Down);
    key(&mut cart, KeyCode::Down);
    key(&mut cart, KeyCode::Enter);
    assert!(cart.dialog.is_none());
    assert_eq!(cart.editor.mode(), ViewMode::Hex);
    assert_eq!(cart.editor.cursor().get(), 0x10);
    let mut unrelated = installed(b"ordinary file");
    index_command(&mut unrelated, "extension.nes-cartridge.inspect");
    assert!(!unrelated.run_pending_extension());
    assert!(screen(&mut unrelated, 80, 25).contains("does not have the"));
    let mut stale = installed(&nes_images::homebrew());
    key(&mut stale, KeyCode::F(1));
    key(&mut stale, KeyCode::Char('/'));
    type_text(&mut stale, "nes cartridge index");
    assert!(screen(&mut stale, 80, 25).contains("Browse banks"));
    stale
        .editor
        .document_mut()
        .overwrite(FileOffset::new(0), b"X")
        .unwrap();
    key(&mut stale, KeyCode::Enter);
    assert!(!stale.run_pending_extension());
    assert!(matches!(stale.dialog, Some(Dialog::CommandIndex(_))));
    assert!(screen(&mut stale, 80, 25).contains("does not have the"));
}

#[test]
fn sass_steps_and_follows_a_cubin_branch_in_the_main_decode_view() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("cubin.hxe"),
        include_bytes!("../../../../plugins/cubin/cubin.hxe"),
    )
    .unwrap();
    let mut app = ui(include_bytes!(
        "../../../../tests/fixtures/gpu/sass-sm90.cubin"
    ));
    app.extension_directory = Some(directory.path().to_owned());
    app.dispatch(Command::SetMode(ViewMode::Hex));
    let choose_row = |app: &mut Ui<MemorySource>, row| {
        index_command(app, "extension.cubin.browse");
        assert!(app.run_pending_extension());
        key(app, KeyCode::Home);
        for _ in 0..row {
            key(app, KeyCode::Down);
        }
        key(app, KeyCode::Enter);
        assert!(app.dialog.is_none());
    };
    choose_row(&mut app, 8);
    assert_eq!(app.editor.cursor().get(), 0xa00);
    assert_eq!(app.editor.mode(), ViewMode::Hex);

    // Explicit choice only. The index hands back control to the editor.
    load(
        &mut app,
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/sass/sass.hxe"),
    );
    key(&mut app, KeyCode::Esc);
    control(&mut app, KeyCode::Char('a'));
    type_text(&mut app, "7");
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.mode(), ViewMode::Code);
    assert!(app.dialog.is_none());
    app.dispatch(Command::GotoFileTarget(FileOffset::new(0xb70)));
    let listing = screen(&mut app, 80, 25);
    assert!(
        line_with(&listing, "@P1 BRA").ends_with("00000AF0 --↑1"),
        "{listing}"
    );
    // At this height the viewport extends into constant data. Repeating
    // 16 bytes as a db directive used to crowd out the entire Inspector.
    app.inspector_enabled = true;
    app.profile_layout.wide = true;
    let wide = screen(&mut app, 175, 34);
    assert!(wide.contains("Outside executable ELF code"), "{wide}");
    assert!(wide.contains("│ Destination"), "{wide}");
    assert!(
        wide.contains("│ 00000AF0  81 79 06 04 04 00 00 00"),
        "{wide}"
    );
    assert!(
        wide.contains("│           00 59 1F 0C 00 A8 2E 00"),
        "{wide}"
    );
    assert!(
        wide.contains("│ LDG.E.STRONG.SYS R6,desc[UR4][R4.64]"),
        "{wide}"
    );
    assert!(wide.contains("│ 00000B10"), "{wide}");
    assert!(!wide.contains("│ 00000B20"));
    assert_eq!(app.editor.cursor().get(), 0xb70);
    assert!(app.dialog.is_none());
    screen(&mut app, 80, 25);
    for (press, offset) in [
        (KeyCode::Down, 0xb80),
        (KeyCode::Up, 0xb70),
        (KeyCode::Char('1'), 0xaf0),
        (KeyCode::Backspace, 0xb70),
    ] {
        key(&mut app, press);
        assert_eq!(app.editor.cursor().get(), offset, "{press:?}");
        assert_eq!(app.editor.mode(), ViewMode::Code);
        assert!(app.dialog.is_none());
    }
    // Choosing another kernel with this decoder active closes the directory
    // and leaves the cursor on the first instruction in the main editor.
    choose_row(&mut app, 3);
    assert_eq!(app.editor.cursor().get(), 0x880);
    assert_eq!(app.editor.mode(), ViewMode::Code);
    let tile = screen(&mut app, 80, 25);
    assert!(tile.contains("HMMA.16816.F32"), "{tile}");
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.editor.cursor().get(), 0xb70);
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.editor.cursor().get(), 0xa00);
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.editor.cursor().get(), 0);
    assert_eq!(app.editor.mode(), ViewMode::Hex);
    for offset in [0xa00, 0xb70] {
        app.dispatch(Command::GoForward);
        assert_eq!(app.editor.cursor().get(), offset);
        assert_eq!(app.editor.mode(), ViewMode::Code);
    }
    // Change the target evidence alone. A cached jump must disappear until
    // undo restores the exact marker, even with no change to the code bytes.
    app.editor
        .document_mut()
        .overwrite(FileOffset::new(0x706), &[1])
        .unwrap();
    let rejected = screen(&mut app, 80, 25);
    assert!(!rejected.contains("@P1 BRA"), "{rejected}");
    assert_eq!(app.editor.cursor().get(), 0xb70);
    choose_row(&mut app, 3);
    assert_eq!(app.editor.cursor().get(), 0x880);
    assert_eq!(app.editor.mode(), ViewMode::Hex);
    assert!(app.editor.document().is_dirty());
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.editor.cursor().get(), 0xb70);
    assert_eq!(app.editor.mode(), ViewMode::Code);
    assert!(app.editor.document_mut().undo().unwrap());
    let restored = screen(&mut app, 80, 25);
    assert!(restored.contains("@P1 BRA"), "{restored}");
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn a_contributed_architecture_is_listed_and_decodes_only_while_its_plugin_is_loaded() {
    use hiewbie_core::instructions::{ContributedName, CpuProfile, DecodeMode};

    // CLS, LD I 20C, LD V0 0C, LD V1 08, DRW V0 V1 5, JP 20A, then a sprite.
    let program = [
        0x00, 0xe0, 0xa2, 0x0c, 0x60, 0x0c, 0x61, 0x08, 0xd0, 0x15, 0x12, 0x0a, 0xf0, 0x90, 0x90,
        0x90, 0xf0,
    ];
    let mut ui = ui(&program);
    let chip8 = ContributedName::parse_architecture("chip8-decoder.chip8").unwrap();
    control(&mut ui, KeyCode::Char('a'));
    let before = screen(&mut ui, 96, 30);
    assert!(!before.contains("chip8-decoder"), "{before}");
    assert!(
        before.contains("║ AArch64                    ║\n"),
        "{before}"
    );
    key(&mut ui, KeyCode::Esc);

    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins");
    load(&mut ui, &examples.join("chip8-decoder/chip8-decoder.hxe"));
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("decodes code"), "{catalog}");
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('a'));
    type_text(&mut ui, "7v200");
    key(&mut ui, KeyCode::Enter);
    let listed = screen(&mut ui, 96, 30);
    // DEC-01 with HDR-04: the decoder id, then the extension's name.
    assert!(
        listed.contains("║ chip8-decoder.chip8 CHIP-8 ║"),
        "{listed}"
    );
    // C cycles the profiles that the manifest declares, then none.
    key(&mut ui, KeyCode::Char('c'));
    assert_eq!(
        ui.editor.cpu_profile_override(),
        Some(CpuProfile::Contributed(
            chip8.profile("cosmac-vip").unwrap()
        ))
    );
    key(&mut ui, KeyCode::Char('c'));
    key(&mut ui, KeyCode::Char('c'));
    assert_eq!(ui.editor.cpu_profile_override(), None);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(
        ui.editor.decode_context().mode,
        Some(DecodeMode::Contributed(chip8))
    );
    let code = screen(&mut ui, 96, 30);
    for text in [
        " CLS",
        " LD          I, #20C --↓",
        " DRW         V0, V1, #5",
        // Below 32 address bits the target keeps the notation of the plugin.
        "JP          #20A --↑",
        "CHIP",
    ] {
        assert!(code.contains(text), "{text}: {code}");
    }

    ui.inspector_enabled = true;
    let described = screen(&mut ui, 180, 30);
    assert!(described.contains("Clears the display."), "{described}");
    ui.profile_layout.instruction_descriptions = false;
    assert!(!screen(&mut ui, 180, 30).contains("Clears the display."));

    // The jump-table key of the loop goes to the loop.
    let rows = ui.editor.code_rows(16).unwrap();
    let jump = rows
        .iter()
        .find(|row| row.instruction.text == "JP #20A")
        .unwrap();
    let label = jump.branch_label.unwrap();
    key(&mut ui, KeyCode::Char(label));
    assert_eq!(ui.editor.cursor(), FileOffset::new(10));
    assert!(!ui.editor.document().is_dirty());

    // Unloading the plugin removes the architecture from the list. Code
    // keeps the selection and shows the bytes as data with the reason.
    key(&mut ui, KeyCode::F(11));
    let index = catalog_names(&ui)
        .iter()
        .position(|name| name == "CHIP-8 decoder")
        .unwrap();
    key(&mut ui, KeyCode::Home);
    for _ in 0..index {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::F(9));
    assert!(screen(&mut ui, 80, 25).contains("Unloaded CHIP-8 decoder"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.editor.contributed_architectures().is_empty());
    let rows = ui.editor.code_rows(4).unwrap();
    assert!(
        rows[0]
            .instruction
            .text
            .ends_with("no loaded extension decodes chip8-decoder.chip8"),
        "{}",
        rows[0].instruction.text
    );
    control(&mut ui, KeyCode::Char('a'));
    let after = screen(&mut ui, 96, 30);
    assert!(!after.contains("chip8-decoder.chip8"), "{after}");
    assert!(after.contains("║ AArch64                    ║"), "{after}");
}

/// A file for the `toy-machine` test plugin, with that plugin loaded and
/// Code open at `code`.
fn toy_machine(image: &[u8], code: u64) -> Ui<MemorySource> {
    let module = "tests/fixtures/plugins/toy-machine/toy-machine.hxe";
    with_decoder(image, module, code)
}

/// A file with the plugin at `module` in the repository loaded and Code open
/// at `code`.
pub(super) fn with_decoder(image: &[u8], module: &str, code: u64) -> Ui<MemorySource> {
    let mut ui = ui(image);
    load(
        &mut ui,
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(module),
    );
    key(&mut ui, KeyCode::Esc);
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(code)))
        .unwrap();
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    ui
}

/// The rows of `screen` that contain a character of `text`, without the
/// position column.
fn line_with<'a>(screen: &'a str, text: &str) -> &'a str {
    screen
        .lines()
        .find(|line| line.contains(text))
        .unwrap_or_else(|| panic!("{text}: {screen}"))
        .trim_end()
}

#[test]
fn a_file_whose_machine_a_plugin_claims_opens_in_code_with_its_delay_slots() {
    use toy_machine_images as images;

    let image = images::elf(images::MACHINE, 2);
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = toy_machine(&image, images::CODE_OFFSET);
        let code = screen(&mut ui, width, height);
        assert!(!code.contains("stopped"), "{code}");
        // Ten bytes have room at 80 columns, and the longest instruction of
        // the plugin, 18 bytes, at 100.
        let bytes = if width == 80 { 20 } else { 36 };
        // The pair of a branch and its delay slot, twice.
        for (branch, slot) in [
            (
                (".00400104: 0305", "JSR 00400110 --↓1"),
                (".00400106: 01020005", "LDI R2, #0005 ; delay slot"),
            ),
            (
                (".0040010A: 02FA", "BRA 00400100 --↑2"),
                (".0040010C: 0000", "NOP ; delay slot"),
            ),
        ] {
            let row = |(start, text): (&str, &str)| format!("{start:<0$} {text}", 11 + bytes);
            let rows: Vec<&str> = code.lines().map(str::trim_end).collect();
            let at = rows.iter().position(|line| line.ends_with(&row(branch)));
            let at = at.unwrap_or_else(|| panic!("{branch:?}: {code}"));
            assert!(rows[at + 1].ends_with(&row(slot)), "{slot:?}: {code}");
        }
        let long = if width == 80 {
            [
                ".00400110: 100401020304050607… 1LDV R4",
                ".00400120: 120501020304050607…  LDW R5",
            ]
        } else {
            [
                ".00400110: 10040102030405060708090A0B0C0D0E    1LDV R4",
                ".00400120: 12050102030405060708090A0B0C0D0E0F10 LDW R5",
            ]
        };
        for row in long {
            assert!(code.contains(row), "{row}: {code}");
        }
        // The key of the branch follows its target.
        key(&mut ui, KeyCode::Char('1'));
        assert_eq!(ui.editor.cursor().get(), images::CODE_OFFSET + 0x10);
    }
}

#[test]
fn the_bytes_of_a_long_instruction_stay_reachable_in_a_narrow_column() {
    use toy_machine_images as images;

    // A 64-bit address leaves room for 8 of the 18 bytes at 80 columns.
    let row = images::CODE_OFFSET + 0x20;
    let mut ui = toy_machine(&images::macho(images::CPU_TYPE, 0), row);
    let code = screen(&mut ui, 80, 25);
    assert!(code.contains(" 12050102030405…  LDW R5"), "{code}");
    // The editor shows the end of the row where its cursor is.
    key(&mut ui, KeyCode::F(3));
    for _ in 0..34 {
        key(&mut ui, KeyCode::Right);
        let _ = screen(&mut ui, 64, 25);
    }
    assert_eq!(ui.editor.cursor().get(), row + 17);
    let code = screen(&mut ui, 64, 25);
    assert!(!line_with(&code, "LDW R5").contains(" 1205"), "{code}");
    assert!(line_with(&code, "LDW R5").contains("0F10"), "{code}");
    key(&mut ui, KeyCode::Char('A'));
    let code = screen(&mut ui, 64, 25);
    assert!(line_with(&code, "LDW R5").contains("0FA0"), "{code}");
}

#[test]
fn the_header_windows_name_the_decoder() {
    use toy_machine_images as images;

    for (image, code, unavailable, plugin) in [
        (
            images::elf(images::MACHINE, 0),
            images::CODE_OFFSET,
            "║ Decoder                             Unavailable    ║",
            "║ Decoder                            toy-machine.toy ║",
        ),
        (
            images::pe(images::MACHINE),
            images::PE_CODE_OFFSET,
            "║ Decoder        Unavailable                                         ║",
            "║ Decoder        toy-machine.toy                                     ║",
        ),
        (
            images::macho(images::CPU_TYPE, 2),
            images::CODE_OFFSET,
            "║ Decoder:             Unavailable       ║",
            "║ Decoder:             toy-machine.toy   ║",
        ),
    ] {
        let mut plain = ui(&image);
        key(&mut plain, KeyCode::F(8));
        let without = screen(&mut plain, 80, 25);
        assert!(without.contains(unavailable), "{unavailable}: {without}");

        let mut ui = toy_machine(&image, code);
        ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        key(&mut ui, KeyCode::F(8));
        let header = screen(&mut ui, 80, 25);
        assert!(header.contains(plugin), "{plugin}: {header}");
        // The plugin changes only this row of the window.
        let window = |screen: &str| {
            screen
                .lines()
                .filter_map(|line| {
                    let start = line.find(['║', '╟'])?;
                    let end = line.rfind(['║', '╢'])?;
                    Some(line[start..end].to_owned())
                })
                .filter(|line| !line.contains("Decoder"))
                .collect::<Vec<_>>()
        };
        assert_eq!(window(&header), window(&without));
        assert!(window(&header).last().unwrap().starts_with('╟'));
        // A choice in the Decoder window shows here too.
        ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::Thumb)));
        let header = screen(&mut ui, 80, 25);
        assert!(
            line_with(&header, "Decoder").contains("Thumb (built-in)"),
            "{header}"
        );
    }
}

#[test]
fn the_decoder_window_shows_the_profile_that_the_header_selected() {
    use toy_machine_images as images;

    let mut ui = toy_machine(&images::elf(images::MACHINE, 2), images::CODE_OFFSET);
    let caption = screen(&mut ui, 80, 25);
    assert!(!caption.contains("CPU"), "{caption}");
    control(&mut ui, KeyCode::Char('a'));
    let chooser = screen(&mut ui, 100, 35);
    for row in [
        "║ Auto       toy-machine.toy ║",
        "║ Endian           auto, big ║",
        "║ CPU     auto, Toy extended ║",
    ] {
        assert!(chooser.contains(row), "{row}: {chooser}");
    }
    // C steps through the declared profiles, then back to the header's.
    key(&mut ui, KeyCode::Char('c'));
    let chooser = screen(&mut ui, 100, 35);
    assert!(
        line_with(&chooser, "║ CPU").contains("Toy base ║"),
        "{chooser}"
    );
    key(&mut ui, KeyCode::Char('c'));
    key(&mut ui, KeyCode::Char('c'));
    assert!(screen(&mut ui, 100, 35).contains("║ CPU     auto, Toy extended ║"));
}

/// Open the reference list on the cursor and scan to its end.
fn reference_list(ui: &mut Ui<MemorySource>) -> String {
    ui.dispatch(Command::OpenReferenceList {
        scope: None,
        raw_pointers: None,
    });
    while ui.editor.step_reference_list(4096).unwrap()
        == hiewbie_core::ReferenceListProgress::Scanning
    {}
    screen(ui, 80, 25)
}

#[test]
fn the_reference_list_finds_the_targets_that_a_decoder_names() {
    use toy_machine_images as images;

    let target = images::CODE_OFFSET + 0x10;
    let mut image = images::elf(images::MACHINE, 0);
    // LDA +10 in the place of LDI R1.
    image[images::CODE_OFFSET as usize..][..4].copy_from_slice(&[0x05, 0x07, 0, 0]);
    let mut ui = toy_machine(&image, target);
    let list = reference_list(&mut ui);
    for expected in [
        "Branch, memory, relocation",
        "0000000000000100  Memory                    0507",
        "0000000000000104  Branch                    0305",
        "2 hits  end",
    ] {
        assert!(list.contains(expected), "{expected}: {list}");
    }
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), images::CODE_OFFSET + 4);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    key(&mut ui, KeyCode::Backspace);
    assert!(matches!(ui.dialog, Some(Dialog::References(_))));
}

#[test]
fn the_reference_list_says_why_a_decoder_stopped_and_keeps_its_hits() {
    // NOP, with JSR +10 at 0 and an opcode at 180h that stops the plugin.
    let mut image = vec![0; 0x200];
    image[..2].copy_from_slice(&[0x03, 0x07]);
    image[0x180] = 0xee;
    let mut ui = toy_machine(&image, 0x10);
    let name = ui.editor.contributed_architectures()[0].name;
    ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::Contributed(name))));
    let list = reference_list(&mut ui);
    for expected in [
        "Page 1  1 hits  incomplete ",
        "0000000000000000  Branch                    0307",
        "toy-machine stopped for this document: invalid decoder reply: an ",
        "instruction length is 0 or more than the declared longest instruction",
    ] {
        assert!(list.contains(expected), "{expected}: {list}");
    }
    // The hit opens. Another search gives the reason at once.
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0);
    ui.dispatch(Command::FindReferences);
    let refused = screen(&mut ui, 100, 25);
    assert!(
        refused.contains("toy-machine stopped for this document"),
        "{refused}"
    );
    assert!(!ui.editor.is_searching());
}

#[test]
fn riscv_code_shows_its_rows_and_follows_calls_and_branches() {
    use isa_images as images;

    let header = images::Header {
        machine: images::EM_RISCV,
        wide: true,
        big: false,
        flags: 5,
    };
    let image = images::elf(header, &images::RISCV);
    let start = images::ELF_OFFSET;
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/riscv/riscv.hxe", start);
        let code = screen(&mut ui, width, height);
        // The mnemonic has HIEW's column of 12 cells. A target that is the
        // first operand starts one cell to the left, so its digits align.
        assert!(code.contains(".00010100: EF00C000 "), "{code}");
        for row in [
            "2jal        .00001010C --↓1",
            " beqz        a0,.000010100 --↑2",
            " li          a0,5",
            " ret",
            "1addi        sp,sp,-16",
            " ld          a5,8(sp)",
            " ecall",
            " j          .000010100 --↑2",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
        // The keys follow the call and the branch, and Backspace returns.
        for (from, label, target) in [(0, '1', 0x0c), (4, '2', 0)] {
            ui.dispatch(Command::Goto(FileOffset::new(start + from)));
            let _ = screen(&mut ui, width, height);
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), start + target);
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), start + from);
        }
    }

    // The operands follow the address mode of the rows.
    let mut ui = with_decoder(&image, "plugins/riscv/riscv.hxe", start);
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT));
    let code = screen(&mut ui, 80, 25);
    assert!(code.contains(" 00000100: EF00C000"), "{code}");
    assert!(
        line_with(&code, "jal ").contains("jal         00000010C --↓1"),
        "{code}"
    );
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT));

    // The kinds of operands have the colors of an ARM row.
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    let row = 5;
    let text: String = (0..80).map(|x| buffer[(x, row)].symbol()).collect();
    let cell = |needle: &str| {
        let at = text
            .find(needle)
            .unwrap_or_else(|| panic!("{needle}: {text}"));
        let column = text[..at].chars().count() as u16;
        buffer[(column, row)].style()
    };
    let color = |needle: &str| cell(needle).fg;
    assert_eq!(color("addi"), Some(ratatui::style::Color::LightCyan));
    assert_eq!(color("sp"), Some(ratatui::style::Color::Reset));
    assert_eq!(color("-16"), Some(ratatui::style::Color::LightMagenta));

    // A name replaces the address of the target.
    ui.dispatch(Command::Goto(FileOffset::new(start + 0x0c)));
    ui.dispatch(Command::OpenAnnotations(AnnotationDialog::Text(
        hiewbie_core::annotations::TextAnnotation::Name,
    )));
    type_text(&mut ui, "Start");
    key(&mut ui, KeyCode::Enter);
    ui.dispatch(Command::Goto(FileOffset::new(start)));
    let code = screen(&mut ui, 80, 25);
    let row = line_with(&code, "jal ");
    assert!(row.ends_with("2jal         Start --↓1"), "{row}");
}

#[test]
fn mips_code_shows_delay_slots_and_follows_an_exchange_to_mips16() {
    use isa_images as images;

    let header = images::Header {
        machine: images::EM_MIPS,
        wide: false,
        big: true,
        flags: 0x7400_1000,
    };
    let image = images::elf(header, &images::MIPS16);
    let start = images::ELF_OFFSET;
    let function = start + images::MIPS16_FUNCTION;
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/mips/mips.hxe", start);
        let code = screen(&mut ui, width, height);
        assert!(code.contains(".00010100: 74004044 "), "{code}");
        let rows = |code: &str, expected: &[&str]| {
            for row in expected {
                let mut lines = code.lines().map(str::trim_end);
                assert!(lines.any(|line| line.ends_with(row)), "{row}: {code}");
            }
        };
        rows(
            &code,
            &[
                "2jalx       .000010110 --↓1",
                " nop ; delay slot",
                " beqz        v0,.000010100 --↑2",
            ],
        );
        key(&mut ui, KeyCode::Char('1'));
        assert_eq!(ui.editor.cursor().get(), function);
        let code = screen(&mut ui, width, height);
        assert!(code.contains(".00010110: 63FC "), "{code}");
        rows(
            &code,
            &[
                " beqz        v0,.000010110 --↑1",
                " lw          a0,8(sp)",
                " jal        .000010110 --↑1",
                " jalx       .000010100 --↑2",
            ],
        );
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(ui.editor.cursor().get(), start);
        let code = screen(&mut ui, width, height);
        assert!(code.contains(".00010100: 74004044 "), "{code}");
    }
}

#[test]
fn loongarch_code_shows_its_rows_and_follows_calls_and_branches() {
    use isa_images as images;

    let header = images::Header {
        machine: images::EM_LOONGARCH,
        wide: true,
        big: false,
        flags: 0x43,
    };
    let image = images::elf(header, &images::LOONGARCH);
    let start = images::ELF_OFFSET;
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/loongarch/loongarch.hxe", start);
        let code = screen(&mut ui, width, height);
        assert!(code.contains(".00010100: 00180054 "), "{code}");
        for row in [
            "2bl         .000010118 --↓1",
            " beqz        $a0,.000010100 --↑2",
            " add.d       $a0,$a0,$a1",
            " ret",
            "1addi.w      $sp,$sp,-16",
            " bne         $a0,$a1,.000010100 --↑2",
            " jirl        $ra,$t0,1656",
            " b          .000010100 --↑2",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
        // The keys follow the call and the branch, and Backspace returns.
        for (from, label, target) in [(0, '1', images::LOONGARCH_FUNCTION), (4, '2', 0)] {
            ui.dispatch(Command::Goto(FileOffset::new(start + from)));
            let _ = screen(&mut ui, width, height);
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), start + target);
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), start + from);
        }
    }
}

#[test]
fn efi_byte_code_shows_its_rows_and_follows_calls_and_branches() {
    use isa_images as images;

    for (image, start) in [
        (
            images::pe(images::PE_EBC, true, &images::EBC),
            images::PE_OFFSET,
        ),
        (images::te(images::PE_EBC, &images::EBC), images::TE_OFFSET),
    ] {
        for (width, height) in [(80, 25), (100, 35)] {
            let mut ui = with_decoder(&image, "plugins/ebc/ebc.hxe", start);
            let code = screen(&mut ui, width, height);
            assert!(code.contains("00401000: 60000292 "), "{code}");
            for row in [
                "MOVqw       R0,R0(-2,-128)",
                " MOVRELw     R1,0x401040 --↓1",
                " CALL32     .00040102C --↓2",
                " CMPI64weq   R7,0x0",
                " JMP8cs     .000401028 --↓3",
                " RET",
                "2ADD64       R7,R1(+16)",
                " CALL32EXa   @R1(+3,+24)",
            ] {
                let mut rows = code.lines().map(str::trim_end);
                assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
            }
            // Follow the call and the jump, and return.
            for (label, target) in [('2', images::EBC_FUNCTION), ('3', 0x28)] {
                key(&mut ui, KeyCode::Char(label));
                assert_eq!(ui.editor.cursor().get(), start + target);
                assert_eq!(ui.editor.mode(), ViewMode::Code);
                key(&mut ui, KeyCode::Backspace);
                assert_eq!(ui.editor.cursor().get(), start);
            }
        }
    }
}

#[test]
fn code_of_a_6502_shows_its_rows_and_follows_calls_and_branches() {
    // 0800h: a call over data to 0810h, a loop, a jump into the ROM of the
    // machine, a jump through a word of the image and a store to its code.
    let image = [
        0x20, 0x10, 8, 0xa2, 0, 0xca, 0xd0, 0xfd, 0x4c, 0xed, 0xfd, 0x6c, 0x0e, 8, 0, 8, 0x0f,
        0x12, 5, 0x80, 0xeb, 0x5a, 0x92, 0xfe, 0x8d, 4, 8, 0x4c, 0,
    ];
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/mos6502/mos6502.hxe", 0);
        // The decoder window: the plugin is behind the built-in decoders, C
        // selects the processor and F4 the address of the first byte.
        control(&mut ui, KeyCode::Char('a'));
        let picker = screen(&mut ui, width, height);
        assert!(picker.contains("mos6502.mos6502"), "{picker}");
        key(&mut ui, KeyCode::Char('7'));
        for _ in 0..4 {
            key(&mut ui, KeyCode::Char('c'));
        }
        let picker = screen(&mut ui, width, height);
        assert!(picker.contains("Rockwell R65C02"), "{picker}");
        key(&mut ui, KeyCode::F(4));
        for digit in "800".chars() {
            key(&mut ui, KeyCode::Char(digit));
        }
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        let code = screen(&mut ui, width, height);
        assert!(
            code.lines().next().unwrap().contains("CPU r65c02"),
            "{code}"
        );
        for row in [
            "5JSR         $0810 --↓1",
            " LDX         #$00",
            "2DEX",
            " BNE         $0805 --↑2",
            // The image has no byte at FDEDh.
            " JMP         $FDED",
            " JMP         ($080E) --↓3*",
            "1BBR0        $12,$0818 --↓4",
            " BRA         $0800 --↑5",
            " PHY",
            " STA         ($FE)",
            "4STA         $0804 --↑6",
            " #TRUNC",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
        // The keys follow the call and the branches, and Backspace returns.
        for (label, target) in [('1', 0x10), ('2', 5), ('4', 0x18)] {
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), target, "{label}");
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), 0);
        }
        // The key of a data address opens the byte in Hex.
        key(&mut ui, KeyCode::Char('6'));
        assert_eq!(ui.editor.cursor().get(), 4);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        assert_eq!(ui.editor.cursor().get(), 0);
    }
}

#[test]
fn ia64_code_shows_a_row_for_each_slot_and_follows_branches() {
    use isa_images as images;

    let image = images::pe(images::PE_IA64, true, &images::IA64);
    let start = images::PE_OFFSET;
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/ia64/ia64.hxe", start);
        let code = screen(&mut ui, width, height);
        for row in [
            ("00401000:┌0100190A80 ", "M alloc     r32=ar.pfs,6,5,0"),
            ("         :│0510020062 ", " I mov       r33=b0"),
            ("         :└00800167FC8C ", " I adds      r12=-16,r12 ;;"),
            ("00401010:┌0570201818 ", " M ld8       r14=[r12],8"),
            (
                "         :└949A785634124000",
                " X movl      r2=0x123456789abcdef0 ;;",
            ),
            ("         :│B981773C72 ", " M (p06) st8.rel [r15]=r14,-8"),
            ("         :│1080582414 ", " F fma.d.s0  f8=f9,f10,f11"),
            ("         :└4803D0FFFF4A ", "00401000 --↑1"),
            ("00401040:┌1108380040 ", "00401050 --↓2"),
            ("         :└290028000050 ", "00401060 ;; --↓3"),
            ("         :└108008008400 ", " B br.ret.sptk.many b0 ;;"),
            ("         :│02E00700A2 ", " B brp.ret.sptk b0,0x401050"),
        ] {
            let (bytes, text) = row;
            let line = line_with(&code, bytes);
            assert!(line.ends_with(text), "{row:?}: {code}");
        }
        // Follow the branch, the check and the call, and return.
        for (label, target) in [
            ('1', 0),
            ('2', images::IA64_LAST),
            ('3', images::IA64_FUNCTION),
        ] {
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), start + target);
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), start);
        }
    }
}

#[test]
fn ia64_code_names_an_instruction_by_its_bundle_and_slot() {
    use isa_images as images;

    let image = images::pe(images::PE_IA64, true, &images::IA64);
    let start = images::PE_OFFSET;
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/ia64/ia64.hxe", start);
        // The offsets of the rows in the image, and the slots of their
        // bundles. The long instruction in the second bundle has two.
        for (at, address, row) in [
            (0x00, "00401000", "00401000:┌0100190A80"),
            (0x05, "00401001", " :│0510020062"),
            (0x0a, "00401002", " :└00800167FC8C"),
            (0x10, "00401010", "00401010:┌0570201818"),
            (0x15, "00401011", " :└949A7856"),
            (0x20, "00401020", "00401020:┌0A30281C07"),
            (0x25, "00401021", " :│B981773C72"),
        ] {
            assert_eq!(ui.editor.cursor().get(), start + at);
            let view = screen(&mut ui, width, height);
            let title = view.lines().next().unwrap();
            assert!(title.contains(&format!(".00000000`{address}")), "{title}");
            line_with(&view, row);
            key(&mut ui, KeyCode::Down);
        }
        for at in [0x25, 0x20, 0x15, 0x10, 0x0a, 0x05, 0] {
            key(&mut ui, KeyCode::Up);
            assert_eq!(ui.editor.cursor().get(), start + at);
        }

        // Goto takes the slot, and any byte of its row. The whole bundle is
        // on the screen, also when the slot is the end of a long instruction.
        for (typed, at) in [
            (".401072", 0x7a),
            (".401061", 0x65),
            (".401056", 0x55),
            (".401040", 0x40),
        ] {
            key(&mut ui, KeyCode::F(5));
            for digit in typed.chars() {
                key(&mut ui, KeyCode::Char(digit));
            }
            key(&mut ui, KeyCode::Enter);
            assert_eq!(ui.editor.cursor().get(), start + at, "{typed}");
            let view = screen(&mut ui, width, height);
            let bundle = format!("00401{:03X}:┌", at & 0xf0);
            line_with(&view, &bundle);
        }
    }
}

#[test]
fn a_bundle_at_the_edge_of_the_screen_keeps_its_rows() {
    use isa_images as images;

    let image = images::pe(images::PE_IA64, true, &images::IA64);
    let start = images::PE_OFFSET;
    let mut ui = with_decoder(&image, "plugins/ia64/ia64.hxe", start + 0x20);
    let _ = screen(&mut ui, 80, 10);
    // Up at the top shows one more row, the last one of the bundle before.
    key(&mut ui, KeyCode::Up);
    let view = screen(&mut ui, 80, 10);
    let rows: Vec<&str> = view.lines().collect();
    assert!(rows[1].contains("         :└949A785634"), "{view}");
    assert!(rows[2].contains(".00401020:┌0A30281C07"), "{view}");
    // The bottom cuts the bundle at 401040 behind its first row.
    assert!(rows[8].contains(".00401040:┌1108380040"), "{view}");
    assert!(rows[9].contains("1Help"), "{view}");

    // Hex can hand over any byte. Code decodes the bundle around it.
    let mut ui = with_decoder(&image, "plugins/ia64/ia64.hxe", start + 0x1b);
    ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    let hex = screen(&mut ui, 80, 10);
    assert!(hex.lines().next().unwrap().contains("`0040101B"), "{hex}");
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    let view = screen(&mut ui, 80, 10);
    let rows: Vec<&str> = view.lines().collect();
    assert!(rows[1].contains(".00401010:┌0570201818"), "{view}");
    assert!(rows[2].contains("X movl"), "{view}");
}

#[test]
fn a_bundle_keeps_its_bytes_in_edit_and_its_names() {
    use isa_images as images;

    let image = images::pe(images::PE_IA64, true, &images::IA64);
    let start = images::PE_OFFSET;
    let mut ui = with_decoder(&image, "plugins/ia64/ia64.hxe", start + 0x05);
    let _ = screen(&mut ui, 80, 25);
    // A name takes the place of the address and keeps the bracket.
    ui.key(KeyEvent::new(KeyCode::F(12), KeyModifiers::SHIFT));
    let prompt = screen(&mut ui, 80, 25);
    assert!(prompt.contains("`00401001"), "{prompt}");
    for letter in "second".chars() {
        key(&mut ui, KeyCode::Char(letter));
    }
    key(&mut ui, KeyCode::Enter);
    let view = screen(&mut ui, 80, 25);
    let named = line_with(&view, "second:");
    assert!(named.contains("│0510020062"), "{view}");

    // The byte at the border of two slots belongs to both rows. Edit changes
    // it and no other byte, and both instructions show the change.
    key(&mut ui, KeyCode::F(3));
    for digit in "45".chars() {
        key(&mut ui, KeyCode::Char(digit));
    }
    let view = screen(&mut ui, 80, 25);
    line_with(&view, "│4510020062");
    let mut bytes = [0; 16];
    ui.editor
        .document_mut()
        .read_at(FileOffset::new(start), &mut bytes)
        .unwrap();
    let mut expected = images::IA64[..16].to_vec();
    expected[5] = 0x45;
    assert_eq!(bytes[..], expected[..]);
}

#[test]
fn code_of_an_8085_explains_its_undocumented_instructions() {
    // 0100h: each of the ten, with both jumps back to the start.
    let image = [
        0x08, 0x10, 0x18, 0x28, 5, 0x38, 0xfe, 0xcb, 0xd9, 0xed, 0xdd, 0, 1, 0xfd, 0, 1, 0x20,
    ];
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/z80/z80.hxe", 0);
        control(&mut ui, KeyCode::Char('a'));
        key(&mut ui, KeyCode::Char('8'));
        for _ in 0..4 {
            key(&mut ui, KeyCode::Char('c'));
        }
        key(&mut ui, KeyCode::F(4));
        for digit in "100".chars() {
            key(&mut ui, KeyCode::Char(digit));
        }
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Enter);
        let code = screen(&mut ui, width, height);
        assert!(code.lines().next().unwrap().contains("CPU 8085x"), "{code}");
        for row in [
            "DSUB        ; undocumented, HL=HL-BC",
            "ARHL        ; undocumented, HL=HL/2 signed",
            "RDEL        ; undocumented, rotate CY:DE left",
            "LDHI        05h ; undocumented, DE=HL+n",
            "LDSI        0FEh ; undocumented, DE=SP+n",
            "RSTV        ; undocumented, 0040h if V=1",
            "SHLX        ; undocumented, (DE)=HL",
            "LHLX        ; undocumented, HL=(DE)",
            "JNK         0100h ; undocumented, if K=0 --↑1",
            "JK          0100h ; undocumented, if K=1 --↑1",
            "RIM",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
    }

    // A ROM starts at address 0, so it has the byte that `RSTV` calls.
    let mut rom = [0; 0x41];
    rom[0] = 0xcb;
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&rom, "plugins/z80/z80.hxe", 0);
        control(&mut ui, KeyCode::Char('a'));
        key(&mut ui, KeyCode::Char('8'));
        for _ in 0..4 {
            key(&mut ui, KeyCode::Char('c'));
        }
        key(&mut ui, KeyCode::Enter);
        let code = screen(&mut ui, width, height);
        let row = code.lines().nth(1).unwrap().trim_end();
        assert!(
            row.ends_with("RSTV        ; undocumented, 0040h if V=1 --↓1"),
            "{code}"
        );
    }
}

#[test]
fn code_of_a_z80_shows_its_rows_and_follows_calls_and_branches() {
    // 0100h, a CP/M program: a call over data to 0110h, a loop, a call of the
    // system, which is outside the file, a load from the data and an index.
    let image = [
        0xcd, 0x10, 1, 6, 5, 0x10, 0xfe, 0xcd, 5, 0, 0x3a, 0x0f, 1, 0x18, 1, 0x24, 0xdd, 0x7e,
        0xfb, 0xdd, 0x7c, 0x28, 0xe9, 0xe9, 0xc3, 0,
    ];
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/z80/z80.hxe", 0);
        control(&mut ui, KeyCode::Char('a'));
        let picker = screen(&mut ui, width, height);
        assert!(picker.contains("z80.z80"), "{picker}");
        assert!(picker.contains("z80.8080"), "{picker}");
        key(&mut ui, KeyCode::Char('7'));
        key(&mut ui, KeyCode::F(4));
        for digit in "100".chars() {
            key(&mut ui, KeyCode::Char(digit));
        }
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        let code = screen(&mut ui, width, height);
        for row in [
            "4CALL        0110h --↓1",
            " LD          B,05h",
            "2DJNZ        0105h --↑2",
            // The file has no byte at 0005h.
            " CALL        0005h",
            " LD          A,(010Fh) --↓3",
            " JR          0110h --↓1",
            "3INC         H",
            "1LD          A,(IX-05h)",
            " #UD ; undocumented",
            " JR          Z,0100h --↑4",
            " JP          (HL)",
            " #TRUNC",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
        for (label, target) in [('1', 0x10), ('2', 5)] {
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), target, "{label}");
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), 0);
        }
        // The key of a data address opens the byte in Hex.
        key(&mut ui, KeyCode::Char('3'));
        assert_eq!(ui.editor.cursor().get(), 0x0f);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        key(&mut ui, KeyCode::Backspace);
        // The other decoder of the plugin has the names of Intel.
        control(&mut ui, KeyCode::Char('a'));
        key(&mut ui, KeyCode::Char('8'));
        key(&mut ui, KeyCode::Enter);
        let code = screen(&mut ui, width, height);
        for row in [
            "LDA         010Fh",
            "MVI         B,05h",
            "CALL        0110h",
        ] {
            assert!(code.contains(row), "{row}: {code}");
        }
    }
}

/// Select a decoder of the `w65816` plugin and the address of the first byte.
fn w65816(image: &[u8], picks: &str, base: &str, (width, height): (u16, u16)) -> Ui<MemorySource> {
    let mut ui = with_decoder(image, "plugins/w65816/w65816.hxe", 0);
    control(&mut ui, KeyCode::Char('a'));
    let picker = screen(&mut ui, width, height);
    assert!(picker.contains("w65816.w65816"), "{picker}");
    assert!(picker.contains("w65816.spc700"), "{picker}");
    for pick in picks.chars() {
        key(&mut ui, KeyCode::Char(pick));
    }
    key(&mut ui, KeyCode::F(4));
    for digit in base.chars() {
        key(&mut ui, KeyCode::Char(digit));
    }
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    ui
}

#[test]
fn code_of_a_65816_shows_the_widths_and_follows_calls_and_branches() {
    // 018000h: 16-bit registers, a loop, a call of the same bank, a call and a
    // load in another one, which the image does not have, and a routine with
    // the widths of the profile.
    let image = [
        0xc2, 0x30, 0xa9, 0x34, 0x12, 0xa2, 0xff, 0x01, 0xca, 0xd0, 0xfd, 0x20, 0x18, 0x80, 0x22,
        0x56, 0x34, 0x12, 0xaf, 0x1b, 0x80, 0x01, 0x80, 0xe8, 0xa9, 0x05, 0x60, 0x44, 0x22, 0x00,
    ];
    for size in [(80, 25), (100, 35)] {
        let mut ui = w65816(&image, "7", "18000", size);
        let code = screen(&mut ui, size.0, size.1);
        for row in [
            "4REP         #$30",
            " LDA         #$1234 ; M16 by REP",
            " LDX         #$01FF ; X16 by REP",
            "1DEX",
            " BNE         $8008 --↑1",
            " JSR         $8018 --↓2",
            " JSL         $123456",
            " LDA         $01801B --↓3",
            " BRA         $8000 --↑4",
            "2LDA         #$05 ; M8",
            " RTS",
            "3MVP         #$00,#$22",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
        for (label, target) in [('1', 8), ('2', 0x18)] {
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), target, "{label}");
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), 0);
        }
        // The key of a long address opens the byte in Hex.
        key(&mut ui, KeyCode::Char('3'));
        assert_eq!(ui.editor.cursor().get(), 0x1b);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        // Another profile changes the rows that no REP is in front of.
        control(&mut ui, KeyCode::Char('a'));
        for _ in 0..3 {
            key(&mut ui, KeyCode::Char('c'));
        }
        let picker = screen(&mut ui, size.0, size.1);
        assert!(picker.contains("M16 X8"), "{picker}");
        key(&mut ui, KeyCode::Esc);
        let code = screen(&mut ui, size.0, size.1);
        assert!(code.contains("LDA         #$6005 ; M16"), "{code}");
    }
}

#[test]
fn code_of_an_spc700_follows_calls_and_shows_the_table_of_tcall() {
    // FFB0h, the last bytes of the memory: a call, a routine of the upper page,
    // an entry of the table and a call of an address outside the image.
    let mut image = vec![0; 0x50];
    let code = [
        0x3f, 0xc0, 0xff, 0x4f, 0xc2, 0x01, 0x8f, 0x6c, 0xf2, 0x3f, 0x00, 0x12, 0x2f, 0xf2,
    ];
    image[..code.len()].copy_from_slice(&code);
    image[0x10] = 0x6f;
    image[0x2e..0x30].copy_from_slice(&[0xc0, 0xff]);
    for size in [(80, 25), (100, 35)] {
        let mut ui = w65816(&image, "8", "FFB0", size);
        let code = screen(&mut ui, size.0, size.1);
        for row in [
            "4CALL        !$FFC0 --↓1",
            " PCALL       $C2 --↓2",
            " TCALL       0 --↓3*",
            " MOV         $F2,#$6C",
            " CALL        !$1200",
            " BRA         $FFB0 --↑4",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
        for (label, target) in [('1', 0x10), ('2', 0x12)] {
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), target, "{label}");
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), 0);
        }
        // The word of the table, with the address of the routine.
        key(&mut ui, KeyCode::Char('3'));
        assert_eq!(ui.editor.cursor().get(), 0x2e);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(ui.editor.cursor().get(), 0);
    }
}

#[test]
fn code_of_an_msp430_shows_its_rows_and_follows_calls_and_branches() {
    // C000h, the flash of an MSP430: a call of a function, a loop, a call of
    // code which is outside the file, a `CALLA` of the MSP430X, a jump to
    // itself, a read of a word of the file, a return and that word.
    let image = [
        0xb0, 0x12, 0x16, 0xc0, 0x3f, 0x40, 0x05, 0x00, 0x1f, 0x83, 0xfe, 0x23, 0xb0, 0x12, 0x00,
        0xf0, 0xb0, 0x13, 0x16, 0xc0, 0xff, 0x3f, 0x5f, 0x42, 0x1e, 0xc0, 0x04, 0x12, 0x30, 0x41,
        0x34, 0x12,
    ];
    let shows = |code: &str, rows: &[&str]| {
        for row in rows {
            let mut lines = code.lines().map(str::trim_end);
            assert!(lines.any(|line| line.ends_with(row)), "{row}: {code}");
        }
    };
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/msp430/msp430.hxe", 0);
        // The decoder window: the plugin is behind the built-in decoders and
        // F4 has the address of the first byte.
        control(&mut ui, KeyCode::Char('a'));
        let picker = screen(&mut ui, width, height);
        assert!(picker.contains("msp430.msp430"), "{picker}");
        key(&mut ui, KeyCode::Char('7'));
        key(&mut ui, KeyCode::F(4));
        for digit in "C000".chars() {
            key(&mut ui, KeyCode::Char(digit));
        }
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        // Without a selected processor the plugin has the MSP430.
        let code = screen(&mut ui, width, height);
        assert!(code.contains(".0000C000: B01216C0 "), "{code}");
        shows(&code, &["CALL        #0C016h --↓1", " #UNK ; MSP430X"]);
        // C selects the MSP430, then the MSP430X.
        control(&mut ui, KeyCode::Char('a'));
        key(&mut ui, KeyCode::Char('7'));
        key(&mut ui, KeyCode::Char('c'));
        key(&mut ui, KeyCode::Char('c'));
        let picker = screen(&mut ui, width, height);
        let processor = picker.lines().find(|line| line.contains("║ CPU ")).unwrap();
        assert!(processor.contains("MSP430X, 20-bit"), "{picker}");
        key(&mut ui, KeyCode::Enter);
        let code = screen(&mut ui, width, height);
        let title = code.lines().next().unwrap();
        assert!(title.contains("CPU msp430x"), "{code}");
        assert!(title.contains(".0000C000"), "{code}");
        shows(
            &code,
            &[
                "CALL        #0C016h --↓1",
                " MOV         #0005h,R15",
                "2DEC         R15",
                " JNZ         0C008h --↑2",
                // The file has no byte at F000h, so the row has no key.
                " CALL        #0F000h",
                " CALLA       #0C016h --↓1",
                "3JMP         0C014h --↑3",
                "1MOV.B       &0C01Eh,R15 --↓4",
                " PUSH        R4",
                " RET",
                "4PUSH        @R4+",
            ],
        );
        // The keys follow the call and the jumps, and Backspace returns.
        for (label, target) in [('1', 0x16), ('2', 0x08), ('3', 0x14)] {
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), target, "{label}");
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), 0, "{label}");
        }
        // The key of a data address opens the word in Hex.
        key(&mut ui, KeyCode::Char('4'));
        assert_eq!(ui.editor.cursor().get(), 0x1e);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        assert_eq!(ui.editor.cursor().get(), 0);
        // No fifth key: the call out of the file has none.
        key(&mut ui, KeyCode::Char('5'));
        assert_eq!(ui.editor.cursor().get(), 0);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
    }
}

/// Raw code in which the instructions start at every multiple of two or four
/// bytes: a file, the name of its decoder and the alignment.
fn aligned_code() -> [(Vec<u8>, &'static str, u64); 3] {
    let repeated = |code: &[u8], times: usize, last: &[u8]| {
        let mut image = code.repeat(times);
        image.extend_from_slice(last);
        image
    };
    // MOV, ADD, DEC, MOV with two more words, and a last RET.
    let msp430 = [
        0x34, 0x40, 0x34, 0x12, 0x05, 0x54, 0x15, 0x83, 0x82, 0x45, 0x00, 0x02,
    ];
    // Instructions of four and of two bytes, and a last ADDI of four.
    let riscv = [
        0x13, 0x05, 0x50, 0x00, 0x82, 0x80, 0x01, 0x11, 0x33, 0x05, 0xb5, 0x02,
    ];
    // SETHI, LD, SAVE and a last RESTORE.
    let sparc = [
        0x03, 0x04, 0x8d, 0x15, 0xd2, 0x00, 0x62, 0x78, 0x9d, 0xe3, 0xbf, 0xa0,
    ];
    [
        (repeated(&msp430, 24, &[0x30, 0x41]), "msp430", 2),
        (repeated(&riscv, 24, &[0x13, 0x05, 0x50, 0x00]), "riscv", 2),
        (repeated(&sparc, 24, &[0x81, 0xe8, 0x00, 0x00]), "sparc", 4),
    ]
}

#[test]
fn the_last_page_of_aligned_plugin_code_has_the_rows_of_a_walk_from_the_start() {
    for (image, plugin, alignment) in aligned_code() {
        // Without its last byte the file ends inside an instruction.
        for image in [&image[..], &image[..image.len() - 1]] {
            for (width, height) in [(80, 25), (100, 35)] {
                let mut ui = with_decoder(image, &format!("plugins/{plugin}/{plugin}.hxe"), 0);
                let name = ui
                    .editor
                    .contributed_architectures()
                    .first()
                    .map(|architecture| architecture.name)
                    .unwrap();
                ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::Contributed(name))));
                ui.dispatch(Command::SetRawBase(VirtualAddress::new(0xc000)));
                screen(&mut ui, width, height);
                let mut listing = Vec::new();
                let mut next = 0;
                while next < image.len() as u64 {
                    let rows = ui.editor.code_viewport(FileOffset::new(next), 64).unwrap();
                    for row in rows {
                        listing.push(row.offset.get());
                        next = row.offset.get() + row.instruction.length as u64;
                    }
                }
                let last = *listing.last().unwrap();
                assert!(last.is_multiple_of(alignment), "{plugin}");
                // The rows of the page that starts at `top`.
                let page = |ui: &mut Ui<MemorySource>| -> Vec<u64> {
                    let rows = ui.visible_rows;
                    let rows = ui.editor.code_viewport(FileOffset::new(ui.top), rows);
                    let rows = rows.unwrap();
                    rows.iter().map(|row| row.offset.get()).collect()
                };
                control(&mut ui, KeyCode::End);
                let end = screen(&mut ui, width, height);
                assert_eq!(ui.editor.cursor().get(), image.len() as u64 - 1);
                assert!(end.contains(&format!("{:08X}: ", 0xc000 + last)), "{end}");
                let truncated = !image.len().is_multiple_of(2);
                assert_eq!(end.contains("#TRUNC"), truncated, "{plugin}: {end}");
                let shown = page(&mut ui);
                assert!(listing.ends_with(&shown), "{plugin}: {shown:X?}");
                assert!(shown.len() + 1 >= ui.visible_rows, "{plugin}: {shown:X?}");
                // Up past the first row, and whole pages.
                for _ in 0..ui.visible_rows + 3 {
                    key(&mut ui, KeyCode::Up);
                    screen(&mut ui, width, height);
                }
                for _ in 0..2 {
                    let above = page(&mut ui);
                    let first = listing.binary_search(&above[0]).unwrap();
                    assert!(listing[first..].starts_with(&above), "{plugin}: {above:X?}");
                    key(&mut ui, KeyCode::PageUp);
                    screen(&mut ui, width, height);
                }
            }
        }
    }
}

#[test]
fn code_of_a_pic_shows_word_addresses_and_follows_calls_and_branches() {
    // Mid-range words: CALL 4, MOVLW 55h, GOTO 1, BTFSC 3,2, CALL 123h,
    // GOTO 0, RETURN and one byte of a last word.
    let image = [
        4, 0x20, 0x55, 0x30, 1, 0x28, 3, 0x19, 0x23, 0x21, 0, 0x28, 8, 0, 0x23,
    ];
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/pic/pic.hxe", 0);
        control(&mut ui, KeyCode::Char('a'));
        let picker = screen(&mut ui, width, height);
        assert!(picker.contains("pic.p16"), "{picker}");
        assert!(picker.contains("pic.p18"), "{picker}");
        key(&mut ui, KeyCode::Char('7'));
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        let code = screen(&mut ui, width, height);
        // The addresses are words, and the key of a target is beside it.
        for row in [
            "4CALL        4 ;PCLATH --↓1",
            "2MOVLW       55h",
            " GOTO        1 ;PCLATH --↑2",
            " BTFSC       3,2 --↓3",
            // The file has no word at 123h.
            "1CALL        123h ;PCLATH",
            "3GOTO        0 ;PCLATH --↑4",
            " RETURN",
            " #TRUNC",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
        assert!(
            line_with(&code, "MOVLW").contains(".00000001: 5530"),
            "{code}"
        );
        for (label, offset) in [('1', 8), ('2', 2), ('3', 10), ('4', 0)] {
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), offset, "{label}");
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), 0);
        }
        // Down and Up step by instruction, and Goto takes a word address.
        key(&mut ui, KeyCode::Down);
        assert_eq!(ui.editor.cursor().get(), 2);
        key(&mut ui, KeyCode::Up);
        assert_eq!(ui.editor.cursor().get(), 0);
        key(&mut ui, KeyCode::F(5));
        for character in ".5".chars() {
            key(&mut ui, KeyCode::Char(character));
        }
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor().get(), 10);
        let code = screen(&mut ui, width, height);
        assert!(code.lines().next().unwrap().contains(".00000005"), "{code}");
        key(&mut ui, KeyCode::Backspace);
        // The list of references names the word, and its GOTO, from either of
        // its bytes.
        key(&mut ui, KeyCode::Down);
        key(&mut ui, KeyCode::Right);
        assert_eq!(ui.editor.cursor().get(), 3);
        ui.dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: None,
        });
        for _ in 0..8 {
            ui.editor.step_reference_list(1024).unwrap();
        }
        let list = screen(&mut ui, width, height);
        for marker in ["References to raw VA 1 ", "0000000000000004", "Branch"] {
            assert!(list.contains(marker), "missing {marker}: {list}");
        }
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::Left);
        key(&mut ui, KeyCode::Up);
        // The base of the first byte is a word address too.
        control(&mut ui, KeyCode::Char('a'));
        key(&mut ui, KeyCode::Char('7'));
        key(&mut ui, KeyCode::F(4));
        for digit in "100".chars() {
            key(&mut ui, KeyCode::Char(digit));
        }
        key(&mut ui, KeyCode::Enter);
        let picker = screen(&mut ui, width, height);
        assert!(line_with(&picker, "Raw base").contains("100"), "{picker}");
        key(&mut ui, KeyCode::Enter);
        let code = screen(&mut ui, width, height);
        assert!(
            line_with(&code, "MOVLW").contains(".00000101: 5530"),
            "{code}"
        );
        // CALL 4 is now below the file.
        assert!(
            line_with(&code, "CALL        4").ends_with(";PCLATH"),
            "{code}"
        );
        key(&mut ui, KeyCode::F(5));
        for character in ".104".chars() {
            key(&mut ui, KeyCode::Char(character));
        }
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor().get(), 8);
    }
}

#[test]
fn code_of_a_pic18_steps_two_word_instructions_as_one() {
    // GOTO 4, CALL 6, BRA 0, BTFSS over a two-word GOTO 0, RETURN and a GOTO
    // whose second word is not in the file.
    let words: [u16; 10] = [
        0xef04, 0xf000, 0xec06, 0xf000, 0xd7fb, 0xa080, 0xef00, 0xf000, 0x0012, 0xef00,
    ];
    let image: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/pic/pic.hxe", 0);
        control(&mut ui, KeyCode::Char('a'));
        key(&mut ui, KeyCode::Char('8'));
        key(&mut ui, KeyCode::Enter);
        let code = screen(&mut ui, width, height);
        for row in [
            ".00000000: 04EF00F0",
            ".00000004: FBD7",
            "BTFSS       80h,0,ACCESS --↓4",
            // The last GOTO has no second word.
            ".00000009: 00EF",
        ] {
            assert!(code.contains(row), "{row}: {code}");
        }
        assert!(line_with(&code, ".00000009").ends_with("#TRUNC"), "{code}");
        for (label, offset) in [('1', 8), ('2', 12), ('3', 0)] {
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), offset, "{label}");
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), 0);
        }
        for offset in [4, 8, 10, 12] {
            key(&mut ui, KeyCode::Down);
            assert_eq!(ui.editor.cursor().get(), offset);
        }
        for offset in [10, 8, 4, 0] {
            key(&mut ui, KeyCode::Up);
            assert_eq!(ui.editor.cursor().get(), offset);
        }
    }
}

#[test]
fn a_pic_goto_and_names_count_words_only_where_the_views_do() {
    use isa_images as images;

    let goto = |ui: &mut Ui<MemorySource>, address: &str| {
        key(ui, KeyCode::F(5));
        for character in address.chars() {
            key(ui, KeyCode::Char(character));
        }
        key(ui, KeyCode::Enter);
        ui.editor.cursor().get()
    };
    // A raw file has only the addresses of the decoder, so Goto reads words in
    // Hex too, and Names shifts by the words that it lists.
    let mut ui = with_decoder(&[0; 16], "plugins/pic/pic.hxe", 0);
    control(&mut ui, KeyCode::Char('a'));
    key(&mut ui, KeyCode::Char('7'));
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Char(';'));
    for character in "here".chars() {
        key(&mut ui, KeyCode::Char(character));
    }
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(12));
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::Char('1'));
    key(&mut ui, KeyCode::Enter);
    let names = screen(&mut ui, 80, 25);
    assert!(names.contains("1 names has been shifted"), "{names}");
    assert_eq!(ui.editor.annotations().entries()[0].anchor.offset, Some(4));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    assert_eq!(goto(&mut ui, ".5"), 10);

    // An image shows byte addresses in Hex, and word addresses in Code.
    let header = images::Header {
        machine: 204,
        wide: false,
        big: false,
        flags: 0,
    };
    // The bytes behind the segment have no address.
    let mut image = images::elf(header, &[0; 16]);
    // The segment has 1024 bytes in memory, the rest of them without a byte.
    image[72..76].copy_from_slice(&0x400_u32.to_le_bytes());
    let unmapped = image.len() as u64;
    image.extend([0; 8]);
    let mut ui = with_decoder(&image, "plugins/pic/pic.hxe", images::ELF_OFFSET);
    control(&mut ui, KeyCode::Char('a'));
    key(&mut ui, KeyCode::Char('8'));
    key(&mut ui, KeyCode::Enter);
    let code = screen(&mut ui, 80, 25);
    assert!(code.lines().next().unwrap().contains(".00008080"), "{code}");
    assert_eq!(goto(&mut ui, ".8082"), images::ELF_OFFSET + 4);
    ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    let hex = screen(&mut ui, 80, 25);
    assert!(hex.lines().next().unwrap().contains(".00010104"), "{hex}");
    assert_eq!(goto(&mut ui, ".10108"), images::ELF_OFFSET + 8);

    // @o counts words where the view does, and a position of the image without
    // an address gives its file offset.
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    assert_eq!(ui.editor.calculate("@o", 0).unwrap(), 0x8084);
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(unmapped)))
        .unwrap();
    assert_eq!(ui.editor.calculate("@o", 0).unwrap(), unmapped);

    // Names shifts an image by words too, and an entry that leaves the bytes of
    // the file keeps a word address.
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(images::ELF_OFFSET)))
        .unwrap();
    key(&mut ui, KeyCode::Char(';'));
    key(&mut ui, KeyCode::Char('x'));
    key(&mut ui, KeyCode::Enter);
    for (distance, listed) in [("1", ".00008081 ;x"), ("7F", ".00008100 ;[virtual] x")] {
        key(&mut ui, KeyCode::F(12));
        key(&mut ui, KeyCode::F(6));
        for digit in distance.chars() {
            key(&mut ui, KeyCode::Char(digit));
        }
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::F(12));
        let names = screen(&mut ui, 80, 25);
        assert!(names.contains(listed), "{listed}: {names}");
        key(&mut ui, KeyCode::Esc);
    }
}

#[test]
fn a_pic_architecture_needs_its_plugin() {
    let mut ui = ui(&[0x23, 0x21]);
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    control(&mut ui, KeyCode::Char('a'));
    let picker = screen(&mut ui, 80, 25);
    assert!(!picker.contains("pic."), "{picker}");
}

#[test]
fn code_of_an_8051_shows_its_rows_and_follows_calls_and_branches() {
    // The reset vector, a call of a place outside the file, a jump to itself,
    // names of registers and bits, a call, the jump through A and DPTR, the
    // reserved opcode, loops and a cut instruction.
    let image = [
        0x02, 0, 8, 0x12, 0x30, 0, 0x80, 0xfe, 0xd2, 0x90, 0x75, 0xd0, 0x18, 0x90, 0, 0x1f, 0xe5,
        0xe0, 0x20, 0xe7, 0xf3, 0x11, 0x1a, 0x73, 0xa5, 0x22, 0xb4, 5, 0xfd, 0xd8, 0xfe, 0x92,
        0xd7, 0xc2, 0x8c, 0x22, 2,
    ];
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/mcs51/mcs51.hxe", 0);
        control(&mut ui, KeyCode::Char('a'));
        let picker = screen(&mut ui, width, height);
        assert!(picker.contains("mcs51.8051"), "{picker}");
        key(&mut ui, KeyCode::Char('7'));
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        let code = screen(&mut ui, width, height);
        // The title has the name of the decoder.
        let title = code.lines().next().unwrap();
        assert!(title.contains(" 8051 "), "{title}");
        for row in [
            "LJMP        0008h --↓1",
            // The file has no byte at 3000h.
            " LCALL       3000h",
            "2SJMP        0006h --↑2",
            "1SETB        P1.0",
            " MOV         PSW,#18h",
            " MOV         DPTR,#001Fh",
            " MOV         A,ACC",
            " JB          ACC.7,0008h --↑1",
            " ACALL       001Ah --↓3",
            " JMP         @A+DPTR",
            " #UD ; reserved",
            "3CJNE        A,#05h,001Ah --↑3",
            "4DJNZ        R0,001Dh --↑4",
            " MOV         CY,C",
            " CLR         TR0",
            " #TRUNC",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
        for (label, target) in [('1', 8), ('3', 0x1a)] {
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), target, "{label}");
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), 0);
        }
    }
}

#[test]
fn retro_code_shows_its_rows_and_follows_calls_and_branches() {
    // A call, a skip over a jump, a sprite in the data and a cut word.
    let chip8 = [
        0x22, 0x08, 0x31, 0x05, 0x12, 0x00, 0x13, 0x00, 0xa2, 0x0c, 0xd1, 0x25, 0x00, 0xee, 0x12,
    ];
    // A branch in the page, a long one out of the file, a loop, a skip, a change
    // of the program counter and a byte that only the CDP1805 has.
    let cosmac = [
        0x30, 0x04, 0xc4, 0xc4, 0xf8, 0x80, 0xc0, 0x12, 0x34, 0x3a, 0x04, 0x38, 0xd3, 0x7a, 0x68,
        0xc0,
    ];
    // A call, a loop, data in and out of the file, a return and a cut word.
    let tms9900 = [
        0x06, 0xa0, 0x60, 0x0c, 0x06, 0x02, 0x16, 0xfe, 0x04, 0x60, 0x12, 0x34, 0xc8, 0x20, 0x60,
        0x10, 0x83, 0x00, 0x04, 0x5b, 0x04,
    ];
    // A call, a loop, an address relative to the program counter, a jump through
    // a pointer in the file, an opcode of the 6309 and a cut one.
    let m6809 = [
        0xbd, 0xc0, 0x05, 0x26, 0xfb, 0x30, 0x8c, 0x07, 0x6e, 0x9f, 0xc0, 0x0f, 0x7e, 0x12, 0x34,
        0x39, 0x01, 0x10, 0x8e,
    ];
    for (image, plugin, decoder, base, title, rows, keys) in [
        (
            &tms9900[..],
            "plugins/tms9900/tms9900.hxe",
            "tms9900.9900",
            "6000",
            " 9900 ",
            &[
                "BL          @>600C --↓1",
                "2DEC         R2",
                " JNE         >6004 --↑2",
                // The file has no byte at 1234h.
                " B           @>1234",
                "1MOV         @>6010,@>8300 --↓3",
                " RT",
                " #TRUNC",
            ][..],
            &[('1', 12), ('2', 4)][..],
        ),
        (
            &m6809,
            "plugins/m6809/m6809.hxe",
            "m6809.6809",
            "C000",
            " 6809 ",
            &[
                "2JSR         0C005h --↓1",
                " BNE         0C000h --↑2",
                "1LEAX        0C00Fh,PCR --↓3",
                " JMP         [0C00Fh] --↓3*",
                " JMP         1234h",
                "3RTS",
                " #UNK",
                " #TRUNC",
            ],
            &[('1', 5), ('2', 0)],
        ),
        (
            &chip8[..],
            "plugins/chip8/chip8.hxe",
            "chip8.chip8",
            "200",
            " CHIP ",
            &[
                "CALL        208h --↓1",
                "SE          V1,05h --↓2",
                " JP          200h --↑3",
                // The file has no byte at 300h.
                "2JP          300h",
                "1LD          I,20Ch --↓4",
                " DRW         V1,V2,5",
                "4RET",
                " #TRUNC",
            ][..],
            &[('1', 8), ('2', 6)][..],
        ),
        (
            &cosmac,
            "plugins/cosmac/cosmac.hxe",
            "cosmac.1802",
            "0",
            " 1802 ",
            &[
                "BR          0004h --↓1",
                " NOP",
                "1LDI         80h",
                " LBR         1234h",
                " BNZ         0004h --↑1",
                " SKP --↓2",
                " SEP         R3",
                "2REQ",
                " #UNK",
                " #TRUNC",
            ],
            &[('1', 4), ('2', 13)],
        ),
    ] {
        for (width, height) in [(80, 25), (100, 35)] {
            let mut ui = with_decoder(image, plugin, 0);
            control(&mut ui, KeyCode::Char('a'));
            let picker = screen(&mut ui, width, height);
            assert!(picker.contains(decoder), "{picker}");
            key(&mut ui, KeyCode::Char('7'));
            key(&mut ui, KeyCode::F(4));
            type_text(&mut ui, base);
            key(&mut ui, KeyCode::Enter);
            key(&mut ui, KeyCode::Enter);
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            let code = screen(&mut ui, width, height);
            let heading = code.lines().next().unwrap();
            assert!(heading.contains(title), "{heading}");
            for row in rows {
                let mut lines = code.lines().map(str::trim_end);
                assert!(lines.any(|line| line.ends_with(row)), "{row}: {code}");
            }
            for &(label, target) in keys {
                key(&mut ui, KeyCode::Char(label));
                assert_eq!(ui.editor.cursor().get(), target, "{decoder} {label}");
                assert_eq!(ui.editor.mode(), ViewMode::Code);
                key(&mut ui, KeyCode::Backspace);
                assert_eq!(ui.editor.cursor().get(), 0);
            }
        }
    }
}

#[test]
fn retro_processors_are_not_offered_without_their_plugins() {
    let mut ui = ui(&[0x22, 0x06, 0x12, 0x02]);
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    control(&mut ui, KeyCode::Char('a'));
    let picker = screen(&mut ui, 80, 25);
    assert!(picker.contains("AArch64"), "{picker}");
    for name in ["chip8", "cosmac", "tms9900", "m6809"] {
        assert!(!picker.contains(name), "{name}: {picker}");
    }
}

#[test]
fn the_8051_is_not_offered_without_its_plugin() {
    let mut ui = ui(&[0x02, 0, 8]);
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    control(&mut ui, KeyCode::Char('a'));
    let picker = screen(&mut ui, 80, 25);
    assert!(picker.contains("AArch64"), "{picker}");
    assert!(!picker.contains("mcs51"), "{picker}");
    assert!(ui.editor.contributed_architectures().is_empty());
}

#[test]
fn code_of_a_huc6280_shows_its_rows_and_opens_both_ends_of_a_block_transfer() {
    // The reset code of a card at E000h: banks, a call of a routine, a block
    // transfer to outside the file and one inside it, a loop on itself, a
    // call of a routine that the file does not have, and data at E020h.
    let mut image = vec![
        0x78, 0xd4, 0xa9, 0xff, 0x53, 0x01, 0x44, 0x10, 0x73, 0x20, 0xe0, 0x00, 0x20, 0x08, 0x00,
        0xe3, 0x20, 0xe0, 0x22, 0xe0, 0x02, 0x00, 0x80, 0xfe, 0xa9, 0x00, 0x20, 0x00, 0xc0, 0x60,
    ];
    image.resize(0x20, 0xea);
    image.extend_from_slice(&[0x11, 0x22, 0x33, 0x44, 0]);
    for (width, height) in [(80, 25), (100, 35)] {
        // Without the plugin the architecture is not offered.
        let mut plain = ui(&image);
        plain
            .editor
            .dispatch(Command::SetMode(ViewMode::Code))
            .unwrap();
        let _ = screen(&mut plain, width, height);
        control(&mut plain, KeyCode::Char('a'));
        let picker = screen(&mut plain, width, height);
        assert!(picker.contains("AArch64"), "{picker}");
        assert!(!picker.contains("huc6280"), "{picker}");

        let mut ui = with_decoder(&image, "plugins/huc6280/huc6280.hxe", 0);
        control(&mut ui, KeyCode::Char('a'));
        let picker = screen(&mut ui, width, height);
        assert!(picker.contains("huc6280.huc6280"), "{picker}");
        key(&mut ui, KeyCode::Char('7'));
        key(&mut ui, KeyCode::F(4));
        for digit in "E000".chars() {
            key(&mut ui, KeyCode::Char(digit));
        }
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        let code = screen(&mut ui, width, height);
        assert!(code.contains(".0000E008: 7320E000200800 "), "{code}");
        for row in [
            " SEI",
            " CSH",
            " LDA         #$FF",
            " TAM         #$01",
            " BSR         $E018 --↓1",
            " TII         $E020,$2000,$0008 --↓2",
            // Both transfers read the same bytes, so they share the key.
            " TIA         $E020,$E022,$0002 --↓2 --↓3",
            "4BRA         $E016 --↑4",
            "1LDA         #$00",
            // The file has no byte at C000h.
            " JSR         $C000",
            " RTS",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
        // The key of a call leads to its code, a key of a block transfer
        // opens its source or its destination, and Backspace returns.
        for (label, target, mode) in [
            ('1', 0x18, ViewMode::Code),
            ('2', 0x20, ViewMode::Hex),
            ('3', 0x22, ViewMode::Hex),
        ] {
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), target, "{label}");
            assert_eq!(ui.editor.mode(), mode, "{label}");
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), 0, "{label}");
            assert_eq!(ui.editor.mode(), ViewMode::Code, "{label}");
        }
        // The other profile is a plain 65C02: C twice, as the first one
        // only names the profile that the decoder has anyway.
        control(&mut ui, KeyCode::Char('a'));
        key(&mut ui, KeyCode::Char('7'));
        key(&mut ui, KeyCode::Char('c'));
        key(&mut ui, KeyCode::Char('c'));
        key(&mut ui, KeyCode::Enter);
        let code = screen(&mut ui, width, height);
        assert!(code.lines().next().unwrap().contains("CPU 65c02"), "{code}");
        for row in [" #UD ; reserved NOP", " ORA         ($44,X)"] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
    }
}

#[test]
fn code_of_a_pdp11_shows_its_rows_and_follows_calls_and_branches() {
    // 001000: a call of the subroutine at 001024, a loop with SOB, a load of
    // the word at 001032, a call into the I/O page, which is outside the file,
    // and a branch to itself. The subroutine jumps through that word. The last
    // byte is half a word.
    let image = [
        0xf7, 9, 0x10, 0, 0xc1, 0x15, 5, 0, 0x41, 0x7e, 0xc0, 0x17, 0x1a, 2, 0xdf, 9, 0, 0xe0,
        0xff, 1, 0, 0x0a, 0x7f, 0, 0, 0, 0x14, 2, 0x87,
    ];
    for (width, height) in [(80, 25), (100, 35)] {
        // Without the plugin the picker has no PDP-11.
        let mut plain = ui(&image);
        control(&mut plain, KeyCode::Char('a'));
        let picker = screen(&mut plain, width, height);
        assert!(picker.contains("x86"), "{picker}");
        assert!(!picker.contains("pdp11"), "{picker}");

        let mut ui = with_decoder(&image, "plugins/pdp11/pdp11.hxe", 0);
        control(&mut ui, KeyCode::Char('a'));
        let picker = screen(&mut ui, width, height);
        assert!(picker.contains("pdp11.pdp "), "{picker}");
        assert!(picker.contains("pdp11.pdphex"), "{picker}");
        // F4 takes the address in hexadecimal: 200h is 001000.
        key(&mut ui, KeyCode::Char('7'));
        key(&mut ui, KeyCode::F(4));
        for digit in "200".chars() {
            key(&mut ui, KeyCode::Char(digit));
        }
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        let code = screen(&mut ui, width, height);
        for row in [
            " JSR         PC,001024 --↓1",
            " MOV         #5,R1",
            "2SOB         R1,001010 --↑2",
            " MOV         @#001032,R0 --↓3",
            // The file has no byte in the I/O page, so the call has no key.
            " JSR         PC,@#160000",
            "4BR          001022 --↑4",
            "1CLR         R0",
            // The jump through the word at 001032 opens the word, as the
            // load from it does.
            " JMP         @001032 --↓3*",
            "3BNE         001104",
            " #TRUNC",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
        // The call, the loop and the branch go to code.
        for (label, target) in [('1', 0x14), ('2', 8), ('4', 0x12)] {
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), target, "{label}");
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), 0);
        }
        // The key of a data address opens the word in Hex.
        key(&mut ui, KeyCode::Char('3'));
        assert_eq!(ui.editor.cursor().get(), 0x1a);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        assert_eq!(ui.editor.cursor().get(), 0);
        // The other decoder of the plugin writes hexadecimal numbers.
        control(&mut ui, KeyCode::Char('a'));
        key(&mut ui, KeyCode::Char('8'));
        key(&mut ui, KeyCode::Enter);
        let code = screen(&mut ui, width, height);
        for row in [
            "JSR         PC,0x0214",
            "MOV         #0x0005,R1",
            "SOB         R1,0x0208",
            "MOV         @#0x021A,R0",
            "JSR         PC,@#0xE000",
        ] {
            assert!(code.contains(row), "{row}: {code}");
        }
    }
}

#[test]
fn superh_code_shows_its_rows_and_follows_calls_and_branches() {
    use isa_images as images;

    let header = images::Header {
        machine: images::EM_SH,
        wide: false,
        big: false,
        flags: images::EF_SH4A,
    };
    let image = images::elf(header, &images::SUPERH);
    let start = images::ELF_OFFSET;
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/superh/superh.hxe", start);
        let code = screen(&mut ui, width, height);
        assert!(code.contains(".00010100: 224F "), "{code}");
        for row in [
            "4sts.l       pr,@-r15",
            " mov.l       0x10124,r1 --↓1",
            " jsr         @r1",
            " mov         #5,r4 ; delay slot",
            " bt.s       .00001011C --↓2",
            " bsr        .000010128 --↓3",
            " fmov        @r4+,fr2",
            " bra        .000010100 --↑4",
            " stc.l       r3_bank,@-r2 ; delay slot",
            " rts",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
        // The keys follow the branch and the call, and Backspace returns.
        for (label, target) in [('2', 0x1c), ('3', images::SUPERH_FUNCTION)] {
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), start + target);
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), start);
        }
    }
}

#[test]
fn alpha_code_shows_its_rows_and_follows_calls_and_branches() {
    use isa_images as images;

    let header = images::Header {
        machine: images::EM_ALPHA,
        wide: true,
        big: false,
        flags: 0,
    };
    let image = images::elf(header, &images::ALPHA);
    let start = images::ELF_OFFSET;
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/alpha/alpha.hxe", start);
        let code = screen(&mut ui, width, height);
        assert!(code.contains(".00010100: F0FFDE23 "), "{code}");
        for row in [
            "2lda         sp,-16(sp)",
            " bsr         ra,.000010130 --↓1",
            " beq         v0,.000010100 --↑2",
            " addl        v0,0x5,t0",
            " jsr         ra,(t12),0x10100",
            " br         .000010100 --↑2",
            " callsys",
            "1ldah        gp,4096(t12)",
            " addt/su     $f10,$f11,$f0",
            " fbne        $f0,.000010130 --↑1",
            " ret",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
        // The keys follow the call and the branch, and Backspace returns.
        for (from, label, target) in [(0x08, '1', images::ALPHA_FUNCTION), (0x0c, '2', 0)] {
            ui.dispatch(Command::Goto(FileOffset::new(start + from)));
            let _ = screen(&mut ui, width, height);
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), start + target);
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), start + from);
        }
    }
}

#[test]
fn ebpf_code_follows_jumps_and_calls_in_images_and_object_files() {
    use isa_images as images;

    let header = images::Header {
        machine: images::EM_BPF,
        wide: true,
        big: false,
        flags: 0,
    };
    let object = objects::Object {
        machine: images::EM_BPF,
        wide: true,
        big: false,
        flags: 0,
    };
    let section = |name, relocated| objects::Section {
        name,
        code: &images::EBPF,
        relocated,
    };
    // The compiler left the call of the second program to a relocation.
    let sections = [section("xdp", &[0x08]), section("tc", &[0x08, 0x30])];
    let first = objects::FIRST_SECTION;
    let second = first + images::EBPF.len() as u64;
    let object = objects::elf_object(object, &sections);
    let image = images::elf(header, &images::EBPF);
    for (file, start, address, dot, call) in [
        (&image, images::ELF_OFFSET, images::ELF_CODE, ".", "--↓2"),
        (&object, first, first, "", "--↓2"),
        (&object, second, second, "", "--X"),
    ] {
        for (width, height) in [(80, 25), (100, 35)] {
            let mut ui = with_decoder(file, "plugins/ebpf/ebpf.hxe", start);
            // Coming back from the end puts the first instruction on top.
            for offset in [file.len() as u64 - 1, start] {
                ui.dispatch(Command::Goto(FileOffset::new(offset)));
                let _ = screen(&mut ui, width, height);
            }
            let code = screen(&mut ui, width, height);
            let target = |at: u64| format!("{dot}0{:08X}", address + at);
            let loop_key = if call == "--X" { 2 } else { 3 };
            for row in [
                " r6 = r1".to_owned(),
                " r1 = map_by_fd(0x3)".into(),
                format!("{loop_key}w2 = *(u32 *)(r6 + 0x4)"),
                format!(" if r2 == 0x0 goto {} --↓1", target(0x48)),
                " call        0x1".into(),
                format!("{} {call}", target(0x58)),
                " r0 s/= 0x3".into(),
                format!("{} --↑{loop_key}", target(0x18)),
                "1r0 = 0x0".into(),
                " exit".into(),
                " *(u64 *)(r10 - 0x8) = r0".into(),
            ] {
                let mut rows = code.lines().map(str::trim_end);
                assert!(rows.any(|line| line.ends_with(&row)), "{row}: {code}");
            }
            // The keys follow the jump and the call, and Backspace returns.
            for (from, label, to) in [(0x20, '1', 0x48), (0x30, '2', images::EBPF_FUNCTION)] {
                if from == 0x30 && call == "--X" {
                    continue;
                }
                ui.dispatch(Command::Goto(FileOffset::new(start + from)));
                let _ = screen(&mut ui, width, height);
                key(&mut ui, KeyCode::Char(label));
                assert_eq!(ui.editor.cursor().get(), start + to);
                assert_eq!(ui.editor.mode(), ViewMode::Code);
                key(&mut ui, KeyCode::Backspace);
                assert_eq!(ui.editor.cursor().get(), start + from);
            }
        }
    }
}

#[test]
fn s390_code_shows_three_instruction_lengths_and_follows_calls_and_branches() {
    use isa_images as images;

    let header = images::Header {
        machine: images::EM_S390,
        wide: true,
        big: true,
        flags: 0,
    };
    let image = images::elf(header, &images::S390);
    let start = images::ELF_OFFSET;
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/s390/s390.hxe", start);
        let code = screen(&mut ui, width, height);
        for row in [
            ".00010100: A728000A ",
            ".00010104: C0E500000010 ",
            ".0001010A: 1222 ",
        ] {
            assert!(code.contains(row), "{row}: {code}");
        }
        for row in [
            " brasl       %r14,.000010124 --↓1",
            " je         .000010124 --↓1",
            " jne        .000010100 --↑2",
            " la          %r1,8(%r2,%r3)",
            " j          .000010100 --↑2",
            "1stm         %r6,%r15,24(%r15)",
            " lg          %r4,160(%r15)",
            " mvc         0(16,%r2),8(%r4)",
            " brct        %r4,.000010134 --↑3",
            " br          %r14",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
        // The keys follow the call and the branch, and Backspace returns.
        for (from, label, target) in [(0x04, '1', images::S390_FUNCTION), (0x10, '2', 0)] {
            ui.dispatch(Command::Goto(FileOffset::new(start + from)));
            let _ = screen(&mut ui, width, height);
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), start + target);
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), start + from);
        }
    }
}

#[test]
fn sparc_code_marks_delay_slots_and_follows_calls_and_branches() {
    use isa_images as images;

    let header = images::Header {
        machine: images::EM_SPARCV9,
        wide: true,
        big: true,
        flags: 0,
    };
    let image = images::elf(header, &images::SPARC);
    let start = images::ELF_OFFSET;
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/sparc/sparc.hxe", start);
        let code = screen(&mut ui, width, height);
        assert!(code.contains(".00010100: 4000000A "), "{code}");
        for row in [
            "2call       .000010128 --↓1",
            " mov         5,%o0 ; delay slot",
            " bne,a      .000010100 --↑2",
            " inc         %o0 ; delay slot (conditional)",
            " be         .000010128 --↓1",
            " nop ; delay slot",
            // The annul bit of a branch that is always taken removes the slot.
            " b,a        .000010100 --↑2",
            " sethi       %hi(0x12345400),%g1",
            " ld          [ %g1 + 0x278 ],%o1",
            "1save        %sp,-96,%sp",
            " mulx        %i0,%i1,%i0",
            " restore ; delay slot",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
        // The keys follow the call and the branch, and Backspace returns.
        for (from, label, target) in [(0, '1', images::SPARC_FUNCTION), (0x0c, '2', 0)] {
            ui.dispatch(Command::Goto(FileOffset::new(start + from)));
            let _ = screen(&mut ui, width, height);
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), start + target);
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), start + from);
        }
    }
}

#[test]
fn powerpc_code_shows_its_rows_and_follows_calls_and_branches() {
    use isa_images as images;

    let header = images::Header {
        machine: images::EM_PPC,
        wide: false,
        big: true,
        flags: 0,
    };
    let image = images::elf(header, &images::PPC);
    let start = images::ELF_OFFSET;
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/ppc/ppc.hxe", start);
        let code = screen(&mut ui, width, height);
        assert!(code.contains(".00010100: 48000015 "), "{code}");
        for row in [
            "2bl         .000010114 --↓1",
            " cmpwi       r3,0",
            " beq        .000010100 --↑2",
            " blr",
            "1stwu        r1,-16(r1)",
            " vxor        v2,v2,v2",
            " b          .000010100 --↑2",
        ] {
            let mut rows = code.lines().map(str::trim_end);
            assert!(rows.any(|line| line.ends_with(row)), "{row}: {code}");
        }
        // The keys follow the call and the branch, and Backspace returns.
        for (from, label, target) in [(0, '1', images::PPC_FUNCTION), (8, '2', 0)] {
            ui.dispatch(Command::Goto(FileOffset::new(start + from)));
            let _ = screen(&mut ui, width, height);
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), start + target);
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), start + from);
        }
    }

    // A prefixed instruction of POWER10 is one row.
    let header = images::Header {
        machine: images::EM_PPC64,
        wide: true,
        flags: 1,
        ..header
    };
    let image = images::elf(header, &images::PPC);
    let mut ui = with_decoder(&image, "plugins/ppc/ppc.hxe", start + 0x24);
    let code = screen(&mut ui, 80, 25);
    let row = line_with(&code, "pli ");
    assert!(row.contains("0600000038600001"), "{row}");
    assert!(row.ends_with(" pli         r3,1"), "{row}");
}

/// The BNK1 cartridge of the `banked-map` README: a fixed bank with
/// `LDA #1; JSR 8000; JMP F005; RTI` at F000 and the vectors at FFFA, then
/// bank 0 with `LDX #0; RTS` and bank 1 with `LDY #1; NOP; RTS`.
fn banked_cartridge() -> Vec<u8> {
    let mut bytes = vec![0xea; 0x3010];
    bytes[..16].fill(0);
    bytes[..5].copy_from_slice(b"BNK1\x02");
    bytes[0x10..0x19].copy_from_slice(&[0xa9, 0x01, 0x20, 0x00, 0x80, 0x4c, 0x05, 0xf0, 0x40]);
    bytes[0x100a..0x1010].copy_from_slice(&[0x08, 0xf0, 0x00, 0xf0, 0x08, 0xf0]);
    bytes[0x1010..0x1013].copy_from_slice(&[0xa2, 0x00, 0x60]);
    bytes[0x2010..0x2014].copy_from_slice(&[0xa0, 0x01, 0xea, 0x60]);
    bytes
}

#[test]
fn a_plugin_address_map_drives_goto_entry_branches_and_the_bank_list() {
    let mut ui = ui(&banked_cartridge());
    let shift_f8 = KeyEvent::new(KeyCode::F(8), KeyModifiers::SHIFT);
    // Without the plugin, Shift+F8 stays unbound as in HIEW 8.63.
    ui.key(shift_f8);
    assert!(ui.dialog.is_none());
    ui.update_held_modifiers(KeyModifiers::SHIFT, true);
    let bar = screen(&mut ui, 80, 25);
    ui.update_held_modifiers(KeyModifiers::NONE, false);
    assert!(!bar.contains("Banks"), "{bar}");

    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins");
    // The map has no decoder of its own; the NES plugin has the 2A03.
    load(
        &mut ui,
        &examples.join("../../plugins/nes-cartridge/nes-cartridge.hxe"),
    );
    key(&mut ui, KeyCode::Esc);
    load(&mut ui, &examples.join("banked-map/banked-map.hxe"));
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("maps addresses"), "{catalog}");
    key(&mut ui, KeyCode::Esc);
    ui.editor.refresh_analysis();
    assert!(ui.editor.address_map().is_some());

    // Entry follows RESET and keeps Hex; the title shows the CPU address.
    ui.dispatch(Command::GotoEntry);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x10));
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.view_address(ui.editor.cursor()), (0xf000, true));

    // 2A03 Code: the JSR key goes to 8000 in bank 0.
    control(&mut ui, KeyCode::Char('a'));
    type_text(&mut ui, "7");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    let code = screen(&mut ui, 80, 25);
    assert!(code.contains("JSR"), "{code}");
    let rows = ui.editor.code_rows(8).unwrap();
    let jsr = rows
        .iter()
        .find(|row| row.instruction.text.starts_with("JSR"))
        .unwrap();
    key(&mut ui, KeyCode::Char(jsr.branch_label.unwrap()));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x1010));
    assert!(screen(&mut ui, 80, 25).contains("LDX"));

    // Shift+F8 lists the slot, its banks and the vectors.
    ui.update_held_modifiers(KeyModifiers::SHIFT, true);
    let bar = screen(&mut ui, 80, 25);
    ui.update_held_modifiers(KeyModifiers::NONE, false);
    assert!(bar.contains("8Banks"), "{bar}");
    ui.key(shift_f8);
    assert!(matches!(ui.dialog, Some(Dialog::AddressMap(_))));
    let list = screen(&mut ui, 80, 25);
    for text in [
        "BNK1 CPU (banked-map.cpu)",
        "Slot 0  Switchable",
        " *    0  Bank 0",
        "      1  Bank 1",
        "Vectors",
        ".F000  RESET",
    ] {
        assert!(list.contains(text), "{text}: {list}");
    }
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.selected_bank(0), Some(1));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x2010));
    assert!(screen(&mut ui, 80, 25).contains("LDY"));

    // Backspace returns to bank 0 at the same address.
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.selected_bank(0), None);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x1010));

    // The RESET row goes to the entry.
    ui.key(shift_f8);
    for _ in 0..3 {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x10));

    // The mirror is its own place: Goto .E002 shows E000 addresses.
    ui.dispatch(Command::GotoDotted(0xe002));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x12));
    assert!(screen(&mut ui, 80, 25).contains("E002"));
    // An unmapped address says why.
    ui.dispatch(Command::GotoDotted(0x4000));
    assert!(
        screen(&mut ui, 80, 25).contains("not in the address map"),
        "{}",
        screen(&mut ui, 80, 25)
    );
    assert!(!ui.editor.document().is_dirty());
}

/// #1474: the first Ctrl+A of a session loads the other extensions of the
/// directory. The selected bank and the mirror on the screen stay.
#[test]
fn the_first_list_of_architectures_keeps_the_bank_and_the_mirror() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let directory = tempfile::tempdir().unwrap();
    for plugin in [
        "examples/plugins/banked-map/banked-map.hxe",
        "examples/plugins/chip8-decoder/chip8-decoder.hxe",
    ] {
        let plugin = root.join(plugin);
        let copy = directory.path().join(plugin.file_name().unwrap());
        std::fs::copy(plugin, copy).unwrap();
    }
    let mut ui = ui(&banked_cartridge());
    ui.extension_directory = Some(directory.path().to_owned());
    ui.load_claiming_extensions();
    ui.editor.refresh_analysis();
    let loaded = |ui: &Ui<MemorySource>| {
        ["banked-map", "chip8-decoder"].map(|id| ui.extensions.position(id).is_some())
    };

    ui.key(KeyEvent::new(KeyCode::F(8), KeyModifiers::SHIFT));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.selected_bank(0), Some(1));
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, ".E002");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.view_address(ui.editor.cursor()), (0xe002, true));
    let before = loaded(&ui);

    control(&mut ui, KeyCode::Char('a'));
    key(&mut ui, KeyCode::Esc);
    assert_eq!((before, loaded(&ui)), ([true, false], [true, true]));
    assert_eq!(ui.editor.selected_bank(0), Some(1));
    assert_eq!(ui.editor.view_address(ui.editor.cursor()), (0xe002, true));
    assert!(screen(&mut ui, 80, 25).contains("E002"));
    ui.dispatch(Command::GotoDotted(0x8000));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x2010));
}

/// An HDF1 file of the header-fields example: version 1, flags 101b, load
/// address 8000, title DEMO, region Europe and a 32-byte payload.
fn hdf1() -> Vec<u8> {
    let mut bytes = b"HDF1\x01\x05\x80\x00DEMO".to_vec();
    bytes.resize(24, 0);
    bytes.extend([3, 0, 0, 0, 32, 0]);
    let sum = bytes
        .iter()
        .fold(0u16, |sum, byte| sum.wrapping_add(u16::from(*byte)));
    bytes.extend(sum.to_le_bytes());
    bytes.extend(0..32);
    bytes
}

fn header_fields() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/header-fields/header-fields.hxe")
}

/// The editor with the header-fields example loaded, in Hex.
fn with_header_fields(bytes: &[u8]) -> Ui<MemorySource> {
    opened_with_header_fields(ui(bytes))
}

fn opened_with_header_fields(mut ui: Ui<MemorySource>) -> Ui<MemorySource> {
    load(&mut ui, &header_fields());
    let catalog = screen(&mut ui, 80, 25);
    assert!(
        catalog.contains("· proposes edits · shows F8 pages"),
        "{catalog}"
    );
    key(&mut ui, KeyCode::Esc);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui
}

/// Press a key and let the module answer it.
fn press<S: ByteSource>(ui: &mut Ui<S>, code: KeyCode) {
    key(ui, code);
    while ui.run_pending_extension() {}
}

/// Select the line of the header page with `text` in it.
fn select_field(ui: &mut Ui<MemorySource>, text: &str) {
    press(ui, KeyCode::Home);
    for _ in 0..10 {
        if selected_line(ui).contains(text) {
            return;
        }
        press(ui, KeyCode::Down);
    }
    panic!("no row has {text}");
}

/// The text of the white on black line in the rows of the front window.
fn selected_line(ui: &mut Ui<MemorySource>) -> String {
    let cells = screen_cells(ui, 80, 25);
    (1..23)
        .rev()
        .find(|&y| {
            let cell = &cells[(40, y)];
            (cell.fg, cell.bg) == (Color::White, Color::Black)
        })
        .map(|y| cells_text(&cells, 6, y, 68).trim_end().to_owned())
        .unwrap_or_default()
}

/// A file for the `unruly-screen` test plugin, with that plugin loaded.
fn unruly() -> Ui<MemorySource> {
    let mut bytes = b"UNR1".to_vec();
    bytes.resize(64, 0);
    let mut ui = ui(&bytes);
    load(
        &mut ui,
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/plugins/unruly-screen/unruly-screen.hxe"),
    );
    key(&mut ui, KeyCode::Esc);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    press(&mut ui, KeyCode::F(8));
    assert!(screen(&mut ui, 80, 25).contains("Unruly"));
    ui
}

#[test]
fn escape_leaves_a_format_view_whatever_its_module_answers() {
    for answer in ['p', 'b', 'x'] {
        let mut ui = unruly();
        press(&mut ui, KeyCode::Char(answer));
        press(&mut ui, KeyCode::Esc);
        assert!(ui.dialog.is_some(), "{answer}");
        let presses = (0..100)
            .take_while(|_| {
                press(&mut ui, KeyCode::Esc);
                ui.dialog.is_some()
            })
            .count();
        // Every other Escape closes the prompt or the red window.
        assert!(presses < 40, "{answer}: {presses}");
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn keys_typed_before_a_review_or_a_failure_was_drawn_do_not_answer_it() {
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    let queued = || {
        let mut deferred = save::DeferredInputs::default();
        for code in [KeyCode::Enter, KeyCode::F(5), KeyCode::Char('0')] {
            let key = KeyEvent::new(code, KeyModifiers::NONE);
            deferred.defer(super::input::InputEvent::Terminal(Event::Key(key)));
        }
        (deferred, VecDeque::from([Event::Key(enter)]))
    };
    for slot in [3, 7] {
        let mut ui = unruly();
        assert!(!ui.screen_asks(), "F{slot}: nothing to answer yet");
        press(&mut ui, KeyCode::F(slot));
        let (mut deferred, mut scanned) = queued();
        assert!(ui.screen_asks(), "F{slot}");
        deferred.discard_presses(&mut scanned);
        assert!(deferred.is_empty() && scanned.is_empty(), "F{slot}");
        // The next key is typed at a screen that shows the question.
        assert!(!ui.screen_asks(), "F{slot}");
        assert!(!ui.editor.document().is_dirty(), "F{slot}");
        press(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.document().is_dirty(), slot == 3, "F{slot}");
    }
    // A second review is a new question.
    let mut ui = unruly();
    for _ in 0..2 {
        press(&mut ui, KeyCode::F(3));
        assert!(ui.screen_asks());
        press(&mut ui, KeyCode::Esc);
        assert!(!ui.screen_asks());
    }
}

#[test]
fn a_format_view_cannot_use_the_address_map_of_another_plugin() {
    let mut ui = ui(&banked_cartridge());
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    load(
        &mut ui,
        &root.join("examples/plugins/banked-map/banked-map.hxe"),
    );
    key(&mut ui, KeyCode::Esc);
    load(
        &mut ui,
        &root.join("tests/fixtures/plugins/unruly-screen/unruly-screen.hxe"),
    );
    key(&mut ui, KeyCode::Esc);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::SetFormatView("unruly-screen".parse().unwrap()));
    ui.editor.refresh_analysis();
    assert!(ui.editor.address_map().is_some());
    press(&mut ui, KeyCode::F(8));
    let (cursor, bank) = (ui.editor.cursor(), ui.editor.selected_bank(0));
    for slot in [4, 5] {
        press(&mut ui, KeyCode::F(slot));
        let refused = screen(&mut ui, 80, 25);
        assert!(
            refused.contains("The address map of this extension does not apply"),
            "F{slot}: {refused}"
        );
        press(&mut ui, KeyCode::Esc);
        assert_eq!(ui.editor.cursor(), cursor);
        assert_eq!(ui.editor.selected_bank(0), bank);
    }
}

#[test]
fn a_review_shows_the_start_of_a_long_change_and_a_later_mark_says_what_it_needs() {
    let mut ui = unruly();
    press(&mut ui, KeyCode::F(3));
    let review = screen(&mut ui, 80, 25);
    assert!(review.contains("00000008: 00000000"), "{review}");
    assert!(review.contains("... -> AAAAAAAA"), "{review}");
    assert!(review.contains(" more"), "{review}");
    press(&mut ui, KeyCode::Enter);
    press(&mut ui, KeyCode::F(2));
    let refused = screen(&mut ui, 80, 25);
    assert!(
        refused.contains("Save or undo the open edit first"),
        "{refused}"
    );
}

#[test]
fn a_click_selects_the_item_of_its_line() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEvent, MouseEventKind::*};

    let mut ui = unruly();
    let drawn = screen(&mut ui, 80, 25);
    let row = |text: &str| {
        let row = drawn.lines().position(|line| line.contains(text));
        row.unwrap() as u16
    };
    for (text, status) in [
        ("fifth", Some("Item 5")),
        ("first", Some("Another item")),
        ("heading", None),
    ] {
        let before = screen(&mut ui, 80, 25);
        for kind in [Down(Left), Up(Left)] {
            let event = MouseEvent {
                kind,
                column: 30,
                row: row(text),
                modifiers: KeyModifiers::NONE,
            };
            ui.mouse_at(event, std::time::Instant::now());
            screen(&mut ui, 80, 25);
        }
        while ui.run_pending_extension() {}
        let after = screen(&mut ui, 80, 25);
        match status {
            Some(status) => assert!(after.contains(status), "{text}: {after}"),
            None => assert_eq!(after, before),
        }
    }
}

#[test]
fn a_closed_format_view_leaves_no_summary_on_the_status_row() {
    let sample = hdf1();
    for leave in [KeyCode::Esc, KeyCode::Enter] {
        let mut ui = with_header_fields(&sample);
        let before = screen(&mut ui, 80, 25);
        press(&mut ui, KeyCode::F(8));
        assert!(screen(&mut ui, 80, 25).contains("HDF1 header, version 1"));
        press(&mut ui, leave);
        // The first row is the magic, and Enter goes to its bytes at 0.
        assert_eq!(screen(&mut ui, 80, 25), before, "{leave:?}");
    }
}

#[test]
fn a_format_view_opens_its_screens_and_reviews_field_edits() {
    let sample = hdf1();
    let mut ui = with_header_fields(&sample);
    press(&mut ui, KeyCode::F(8));
    let header = screen(&mut ui, 80, 25);
    for text in [
        "00000004: Version         1",
        "00000005: Flags           00000101",
        "00000018: Region          Europe",
        "0000001E: Checksum        02D1 correct",
        "HDF1 header, version 1",
        "1Help",
        "3Edit",
        "8Header",
    ] {
        assert!(header.contains(text), "{text}: {header}");
    }

    // Enter on a row with an arrow opens its page; Escape returns to the row.
    select_field(&mut ui, "Flag bits \u{25ba}");
    press(&mut ui, KeyCode::Enter);
    let flags = screen(&mut ui, 80, 25);
    assert!(flags.contains("Bit 0     Payload checksum  set"), "{flags}");
    assert!(flags.contains("Flags 00000101"), "{flags}");
    assert!(!flags.contains("3Edit"), "{flags}");
    press(&mut ui, KeyCode::Esc);
    assert!(selected_line(&mut ui).contains("Flag bits"));

    // F3 asks for the value; the module proposes the field and the checksum.
    select_field(&mut ui, "Version");
    press(&mut ui, KeyCode::F(3));
    let prompt = screen(&mut ui, 80, 25);
    assert!(prompt.contains(" Version "), "{prompt}");
    assert!(prompt.contains("Value: 1"), "{prompt}");
    type_text(&mut ui, "2");
    press(&mut ui, KeyCode::Enter);
    let review = screen(&mut ui, 80, 25);
    assert!(
        review.contains("Version changes, and the checksum follows it"),
        "{review}"
    );
    assert!(review.contains("5Allow"), "{review}");
    assert_unchanged(&mut ui, &sample);
    // Escape discards, and the screen stays.
    press(&mut ui, KeyCode::Esc);
    assert!(selected_line(&mut ui).contains("Version         1"));
    assert_unchanged(&mut ui, &sample);

    press(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "2");
    press(&mut ui, KeyCode::Enter);
    press(&mut ui, KeyCode::Enter);
    // The screen shows the staged bytes, and the status row says so.
    let staged = screen(&mut ui, 80, 25);
    assert!(staged.contains("Version         2"), "{staged}");
    assert!(staged.contains("Checksum        02D2 correct"), "{staged}");
    let status = staged.lines().nth(23).unwrap();
    assert!(status.contains("Staged 2 changed bytes"), "{status}");
    let mut expected = sample.clone();
    (expected[4], expected[30]) = (2, 0xd2);
    assert_eq!(bytes(&mut ui), expected);
    // The next key gives the row back to the module.
    press(&mut ui, KeyCode::Up);
    let status = screen(&mut ui, 80, 25);
    let status = status.lines().nth(23).unwrap();
    assert!(status.contains("HDF1 header, version 2"), "{status}");

    // A field with known values opens HIEW's value list over the header.
    select_field(&mut ui, "Region");
    press(&mut ui, KeyCode::F(3));
    let regions = screen(&mut ui, 80, 25);
    for text in [" Region ", "Any", "Japan", "Americas", "Europe"] {
        assert!(regions.contains(text), "{text}: {regions}");
    }
    press(&mut ui, KeyCode::Up);
    press(&mut ui, KeyCode::Enter);
    press(&mut ui, KeyCode::F(5));
    let allowed = screen(&mut ui, 80, 25);
    assert!(allowed.contains("Region          Americas"), "{allowed}");
    (expected[24], expected[30]) = (2, 0xd1);
    assert_eq!(bytes(&mut ui), expected);

    // Allowed edits apply at once; a refusal changes nothing.
    select_field(&mut ui, "Load address");
    press(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "1234");
    press(&mut ui, KeyCode::Enter);
    (expected[6], expected[7]) = (0x12, 0x34);
    let sum = expected[..30]
        .iter()
        .fold(0u16, |sum, byte| sum.wrapping_add(u16::from(*byte)));
    expected[30..32].copy_from_slice(&sum.to_le_bytes());
    assert_eq!(bytes(&mut ui), expected);
    for (value, refusal) in [
        ("0", "Version 0 is not valid; nothing changed"),
        ("100", "The value is too large for the field"),
    ] {
        select_field(&mut ui, "Version");
        press(&mut ui, KeyCode::F(3));
        type_text(&mut ui, value);
        press(&mut ui, KeyCode::Enter);
        let refused = screen(&mut ui, 80, 25);
        assert!(refused.contains(refusal), "{refused}");
        // The next key only closes the red window.
        press(&mut ui, KeyCode::Down);
        assert!(!screen(&mut ui, 80, 25).contains(refusal));
        assert!(selected_line(&mut ui).contains("Version"));
        assert_eq!(bytes(&mut ui), expected);
    }

    // Each applied proposal is one undo step.
    press(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    for _ in 0..3 {
        ui.dispatch(Command::Undo);
    }
    assert_eq!(bytes(&mut ui), sample);
}

#[test]
fn a_failed_screen_call_leaves_the_bytes_and_ends_the_view() {
    let sample = hdf1();
    let mut ui = with_header_fields(&sample);
    press(&mut ui, KeyCode::F(8));
    select_field(&mut ui, "Version");
    press(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "2");
    key(&mut ui, KeyCode::Enter);
    let run = ui.take_extension_run().unwrap();
    ui.finish_extension_run(run, None, None);
    let stopped = screen(&mut ui, 80, 25);
    assert!(stopped.contains("Canceled."), "{stopped}");
    assert_unchanged(&mut ui, &sample);
    // The next key closes the message and the view that cannot go on.
    key(&mut ui, KeyCode::F(3));
    assert!(ui.dialog.is_none() && !ui.run_pending_extension());
    // F8 starts the module anew.
    press(&mut ui, KeyCode::F(8));
    assert!(screen(&mut ui, 80, 25).contains("Version         1"));
    assert_unchanged(&mut ui, &sample);

    // A read-only document cannot take a field.
    let document = Document::new(MemorySource::new(sample.clone()));
    let mut read_only =
        opened_with_header_fields(Ui::new(Editor::new(document, true), "fixture.bin".into()));
    press(&mut read_only, KeyCode::F(8));
    select_field(&mut read_only, "Version");
    press(&mut read_only, KeyCode::F(3));
    type_text(&mut read_only, "2");
    press(&mut read_only, KeyCode::Enter);
    let refused = screen(&mut read_only, 80, 25);
    assert!(
        refused.contains("Proposed changes discarded: the document is open read-only"),
        "{refused}"
    );
    assert_unchanged(&mut read_only, &sample);
}

#[test]
fn a_format_view_applies_by_the_rules_of_address_maps() {
    let own_page = |ui: &Ui<MemorySource>| matches!(&ui.dialog, Some(Dialog::Analysis(dialog)) if dialog.page == AnalysisPage::Overview);
    let named = || Command::SetFormatView("header-fields".parse().unwrap());
    // Another raw file keeps the editor's page until the user names the view.
    let mut plain = with_header_fields(b"plain bytes");
    key(&mut plain, KeyCode::F(8));
    assert!(own_page(&plain) && !plain.run_pending_extension());
    key(&mut plain, KeyCode::Esc);
    plain.dispatch(named());
    key(&mut plain, KeyCode::F(8));
    assert!(plain.run_pending_extension());
    assert!(screen(&mut plain, 80, 25).contains("This file is not an HDF1 file"));
    key(&mut plain, KeyCode::Esc);

    // An executable keeps its own header unless the user names the view.
    let mut header = vec![0; 0x200];
    header[..2].copy_from_slice(b"MZ");
    (header[4], header[8], header[0x18]) = (1, 4, 0x40);
    let mut program = with_header_fields(&header);
    key(&mut program, KeyCode::F(8));
    assert!(program.editor.executable().is_some());
    assert!(own_page(&program) && !program.run_pending_extension());
    key(&mut program, KeyCode::Esc);
    program.dispatch(named());
    key(&mut program, KeyCode::F(8));
    assert!(program.run_pending_extension());
    // F8 in the view still shows the editor's own page.
    press(&mut program, KeyCode::F(8));
    assert!(own_page(&program));
    key(&mut program, KeyCode::Esc);

    // None turns the view off for an HDF1 file too.
    let mut off = with_header_fields(&hdf1());
    off.dispatch(Command::SetFormatView(
        hiewbie_core::format_view::ViewChoice::Off,
    ));
    key(&mut off, KeyCode::F(8));
    assert!(own_page(&off) && !off.run_pending_extension());

    // Without the plugin, F8 is the editor's own page.
    let mut absent = ui(&hdf1());
    absent.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut absent, KeyCode::F(8));
    assert!(own_page(&absent) && !absent.run_pending_extension());
}

/// The text of `width` cells from (x, y).
fn cells_text(cells: &ratatui::buffer::Buffer, x: u16, y: u16, width: u16) -> String {
    (x..x + width).map(|x| cells[(x, y)].symbol()).collect()
}

#[test]
fn format_view_screens_take_hiews_header_list_at_80x25_and_100x35() {
    let mut ui = with_header_fields(&hdf1());
    press(&mut ui, KeyCode::F(8));
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        let x = 4 + (width - 80) / 2;
        // Ten rows: a 14-row surface, lower-centered as HIEW's F3 list.
        let top = (height - 14).div_ceil(2) + 1;
        let cells = screen_cells(&mut ui, width, height);
        let row = |text: &str| format!("\u{2551} {text:<68} \u{2551}");
        assert_eq!(
            cells_text(&cells, x, top, 72),
            format!("\u{2554}{}\u{2557}", "\u{2550}".repeat(70)),
            "{width}x{height}"
        );
        for (index, text) in [
            (0, "00000000: Magic           HDF1"),
            (1, "00000004: Version         1"),
            (7, "0000001E: Checksum        02D1 correct"),
            (8, "          Flag bits \u{25ba}"),
        ] {
            assert_eq!(cells_text(&cells, x, top + 1 + index, 72), row(text));
        }
        assert_eq!(cells_text(&cells, x, top + 11, 2), "\u{255a}\u{2550}");
        // The frame and rows take the colors of HIEW's list; the first row
        // is selected.
        let colors = |cx: u16, cy: u16| (cells[(cx, cy)].fg, cells[(cx, cy)].bg);
        assert_eq!(colors(x, top), (Color::Black, Color::Magenta));
        assert_eq!(colors(x + 2, top + 1), (Color::White, Color::Black));
        assert_eq!(colors(x + 2, top + 2), (Color::White, Color::Magenta));
        // The summary is on the status row, the keys on the bar, and no row
        // explains the keys.
        assert_eq!(
            cells_text(&cells, 1, height - 2, 22),
            "HDF1 header, version 1"
        );
        assert_eq!(colors(1, height - 2), (Color::Yellow, Color::Blue));
        let text = screen(&mut ui, width, height);
        let bar = text.lines().last().unwrap();
        assert!(bar.contains("8Header"), "{bar}");
        for hint in ["Enter goes", "Esc returns", "F3 Edit", "Extensions"] {
            assert!(!text.contains(hint), "{hint}: {text}");
        }
    }

    // A click selects the row under the pointer, as in the other lists.
    use ratatui::crossterm::event::{MouseButton::Left, MouseEvent, MouseEventKind::*};
    let top = (25u16 - 14).div_ceil(2) + 1;
    screen(&mut ui, 80, 25);
    for kind in [Down(Left), Up(Left)] {
        ui.mouse_at(
            MouseEvent {
                kind,
                column: 20,
                row: top + 1 + 5,
                modifiers: KeyModifiers::NONE,
            },
            std::time::Instant::now(),
        );
        while ui.run_pending_extension() {}
    }
    assert!(selected_line(&mut ui).contains("Region          Europe"));

    // On a screen narrower than a row, the row ends in an arrow.
    press(&mut ui, KeyCode::End);
    press(&mut ui, KeyCode::Enter);
    let narrow = screen(&mut ui, 50, 25);
    let row = narrow
        .lines()
        .find(|line| line.contains("The sum of bytes"))
        .unwrap();
    assert!(row.contains('\u{2192}'), "{narrow}");
    assert!(!narrow.contains("modulo 10000h"), "{narrow}");
    assert!(screen(&mut ui, 80, 25).contains("modulo 10000h"));
}

/// [`isa_images::M68K`] in a big-endian ELF file for the 68000 family.
fn m68k_elf(flags: u32) -> Vec<u8> {
    use isa_images as images;

    let header = images::Header {
        machine: images::EM_68K,
        wide: false,
        big: true,
        flags,
    };
    images::elf(header, &images::M68K)
}

/// Whether a row of `screen` ends with `row`.
fn has_row_end(screen: &str, row: &str) -> bool {
    screen.lines().any(|line| line.trim_end().ends_with(row))
}

/// The rows of [`m68k_elf`] that both sizes show, with the profile of the
/// 68000. The keys follow the targets, and the three rows that name the string
/// share the key 1.
const M68K_CODE: [&str; 23] = [
    " movem.l     d0-d2/a0-a1,-(a7)",
    " lea         ($10150,pc),a0 --↓1",
    // Work memory outside the file has no key.
    " lea         ($ff0000).l,a1",
    " moveq       #$7,d0",
    "2move.b      (a0)+,(a1)+",
    " dbf         d0,.000010110 --↑2",
    " bsr.w      .000010128 --↓3",
    " jsr         (.000010140).l --↓4",
    " movem.l     (a7)+,d0-d2/a0-a1",
    " rts",
    " nop",
    "3lea         ($10150,pc),a0 --↓1",
    " moveq       #$0,d1",
    " moveq       #$7,d2",
    "5add.b       (a0)+,d1",
    " dbf         d2,.000010130 --↑5",
    " cmpi.b      #$b6,d1",
    " beq.s      .00001013E --↓6",
    " neg.b       d1",
    "6rts",
    "4move.w      #$2700,sr",
    " move.w      ($10150,pc,d0.w),d3 --↓1",
    // The ROM that the program calls is not in the file.
    " jsr         ($fc0000).l",
];

#[test]
fn m68k_code_shows_its_rows_and_follows_calls_and_branches() {
    use isa_images as images;

    let image = m68k_elf(images::EF_M68K_M68000);
    let start = images::ELF_OFFSET;
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&image, "plugins/m68k/m68k.hxe", start);
        let code = screen(&mut ui, width, height);
        let title = code.lines().next().unwrap();
        assert!(title.contains("M68K ELF.00010100"), "{title}");
        assert!(code.contains(".00010100: 48E7E0C0 "), "{code}");
        for row in M68K_CODE {
            assert!(has_row_end(&code, row), "{row}: {code}");
        }
        if height == 35 {
            for row in [
                " jmp         (a0)",
                "1swap        d5",
                " #UD",
                // The 68000 has no `chk.l`.
                " #UNK",
                " move.l      d0,-(a0)",
            ] {
                assert!(has_row_end(&code, row), "{row}: {code}");
            }
            // The file ends inside the last call. Its bytes stay on the row.
            let cut = line_with(&code, "#TRUNC");
            assert!(cut.contains(".00010158: 4EB90001 "), "{code}");
        }
        // The keys follow the loop, the calls and the branch.
        for (label, target) in [('2', 0x10), ('3', 0x28), ('4', 0x40), ('6', 0x3e)] {
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), start + target, "{label}");
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), start);
            assert_eq!(ui.editor.mode(), ViewMode::Code);
        }
        // Return goes back to the row that the user was on, not to the top.
        for _ in 0..6 {
            key(&mut ui, KeyCode::Down);
        }
        assert_eq!(ui.editor.cursor().get(), start + 0x16);
        let before = screen(&mut ui, width, height);
        key(&mut ui, KeyCode::Char('3'));
        assert_eq!(ui.editor.cursor().get(), start + images::M68K_SUM);
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(ui.editor.cursor().get(), start + 0x16);
        assert_eq!(screen(&mut ui, width, height), before);
        // The key that three rows share for the string opens it in Hex.
        key(&mut ui, KeyCode::Char('1'));
        assert_eq!(ui.editor.cursor().get(), start + images::M68K_STRING);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        let hex = screen(&mut ui, width, height);
        assert!(hex.contains("HELLO!!"), "{hex}");
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(ui.editor.cursor().get(), start + 0x16);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        assert_eq!(screen(&mut ui, width, height), before);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn the_decoder_window_offers_m68k_only_with_its_plugin() {
    use isa_images as images;

    let image = m68k_elf(0);
    let start = images::ELF_OFFSET;
    let mut plain = ui(&image);
    plain
        .editor
        .dispatch(Command::Goto(FileOffset::new(start)))
        .unwrap();
    plain
        .editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    let code = screen(&mut plain, 80, 25);
    assert!(code.contains("Code unavailable; raw bytes"), "{code}");
    assert!(!code.contains("movem"), "{code}");
    control(&mut plain, KeyCode::Char('a'));
    assert!(!screen(&mut plain, 80, 25).contains("m68k"));

    let mut ui = with_decoder(&image, "plugins/m68k/m68k.hxe", start);
    let chk = |ui: &mut Ui<MemorySource>| {
        let code = screen(ui, 100, 35);
        line_with(&code, ".00010154: 4F21 ").to_owned()
    };
    assert!(chk(&mut ui).ends_with("chk.l       -(a1),d7"));
    control(&mut ui, KeyCode::Char('a'));
    let chooser = screen(&mut ui, 80, 25);
    for row in [
        "║ Auto             m68k.m68k ║",
        "║ m68k.m68k   Motorola 680x0 ║",
        "║ CPU            auto, 68040 ║",
    ] {
        assert!(chooser.contains(row), "{row}: {chooser}");
    }
    // C replaces the processor of the header.
    key(&mut ui, KeyCode::Char('c'));
    let chooser = screen(&mut ui, 80, 25);
    assert!(
        line_with(&chooser, "║ CPU").contains("68000 and 68008 ║"),
        "{chooser}"
    );
    key(&mut ui, KeyCode::Esc);
    assert!(chk(&mut ui).ends_with("#UNK"));

    // A decoder that the user chooses replaces the one of the header.
    control(&mut ui, KeyCode::Char('a'));
    key(&mut ui, KeyCode::Char('2'));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.decode_context().mode, Some(DecodeMode::X86_32));
    let code = screen(&mut ui, 80, 25);
    assert!(!code.contains("movem"), "{code}");
    control(&mut ui, KeyCode::Char('a'));
    key(&mut ui, KeyCode::Char('0'));
    key(&mut ui, KeyCode::Enter);
    let code = screen(&mut ui, 80, 25);
    assert!(
        has_row_end(&code, " movem.l     d0-d2/a0-a1,-(a7)"),
        "{code}"
    );
}

#[test]
fn a_raw_m68k_file_has_the_addresses_of_the_base_that_the_user_gives() {
    use isa_images as images;

    for (width, height) in [(80, 25), (100, 35)] {
        for base in ["10100", ""] {
            let mut ui = with_decoder(&images::M68K, "plugins/m68k/m68k.hxe", 0);
            // The plugin is behind the built-in decoders, C selects the 68000
            // and F4 the address of the first byte.
            control(&mut ui, KeyCode::Char('a'));
            key(&mut ui, KeyCode::Char('7'));
            key(&mut ui, KeyCode::Char('c'));
            if !base.is_empty() {
                key(&mut ui, KeyCode::F(4));
                type_text(&mut ui, base);
                key(&mut ui, KeyCode::Enter);
            }
            key(&mut ui, KeyCode::Enter);
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            let code = screen(&mut ui, width, height);
            let title = code.lines().next().unwrap();
            assert!(title.contains("CPU 68000"), "{title}");
            let rows: &[&str] = if base.is_empty() {
                // At the base 0 the absolute call leaves the file.
                &[
                    "00000000: 48E7E0C0",
                    "lea         ($50,pc),a0 --↓1",
                    "jsr         ($10140).l",
                    "dbf         d0,000000010 --↑2",
                ]
            } else {
                &[
                    ".00010100: 48E7E0C0",
                    "lea         ($10150,pc),a0 --↓1",
                    "jsr         (.000010140).l --↓4",
                    "dbf         d0,.000010110 --↑2",
                ]
            };
            for row in rows {
                assert!(code.contains(row), "{row}: {code}");
            }
            key(&mut ui, KeyCode::Char('3'));
            assert_eq!(ui.editor.cursor().get(), images::M68K_SUM);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), 0);
        }
    }
}

#[test]
fn a_m68k_row_with_two_data_addresses_has_a_key_for_each() {
    // move.l ($c).l,($10).l, rts and the two long words that the move names.
    let code = [
        0x23, 0xf9, 0, 0, 0, 0x0c, 0, 0, 0, 0x10, 0x4e, 0x75, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66,
        0x77, 0x88,
    ];
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&code, "plugins/m68k/m68k.hxe", 0);
        control(&mut ui, KeyCode::Char('a'));
        key(&mut ui, KeyCode::Char('7'));
        key(&mut ui, KeyCode::Enter);
        let view = screen(&mut ui, width, height);
        assert!(
            has_row_end(&view, " move.l      ($c).l,($10).l --↓1 --↓2"),
            "{view}"
        );
        // The first key opens the source, the second the destination.
        for (label, target) in [('1', 0x0c), ('2', 0x10)] {
            key(&mut ui, KeyCode::Char(label));
            assert_eq!(ui.editor.cursor().get(), target, "{label}");
            assert_eq!(ui.editor.mode(), ViewMode::Hex, "{label}");
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), 0, "{label}");
            assert_eq!(ui.editor.mode(), ViewMode::Code, "{label}");
        }
    }
}

#[test]
fn a_m68k_instruction_of_22_bytes_is_one_row_of_code() {
    // nop, a move with two memory indirect operands, rts and a cut call.
    let code = [
        0x4e, 0x71, 0x23, 0xb0, 0x09, 0x33, 0, 1, 0x20, 0, 0, 0, 0, 0x40, 0x19, 0x37, 0, 2, 0x30,
        0, 0, 0, 0, 0x80, 0x4e, 0x75, 0x4e, 0xb9, 0,
    ];
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = with_decoder(&code, "plugins/m68k/m68k.hxe", 0);
        control(&mut ui, KeyCode::Char('a'));
        key(&mut ui, KeyCode::Char('7'));
        // The third processor is the 68020.
        for _ in 0..3 {
            key(&mut ui, KeyCode::Char('c'));
        }
        key(&mut ui, KeyCode::Enter);
        let view = screen(&mut ui, width, height);
        let bytes = if width == 80 {
            "23B009330001200000…"
        } else {
            "23B00933000120000000004019370002300000…"
        };
        let long = line_with(&view, "move.l");
        assert!(long.contains(&format!("00000002: {bytes}")), "{view}");
        assert!(long.contains("([$12000,a0,d0.l],$40),([$23000"), "{view}");
        assert!(
            line_with(&view, "rts").contains("00000018: 4E75 "),
            "{view}"
        );
        let cut = line_with(&view, "#TRUNC");
        assert!(cut.contains("0000001A: 4EB900 "), "{view}");
        // The cursor steps over the instruction as one row.
        for (step, at) in [
            (KeyCode::Down, 2),
            (KeyCode::Down, 0x18),
            (KeyCode::Up, 2),
            (KeyCode::Up, 0),
        ] {
            key(&mut ui, step);
            assert_eq!(ui.editor.cursor().get(), at, "{step:?}");
        }
    }
}

fn plugin_list(
    ui: &mut Ui<MemorySource>,
    (width, height): (u16, u16),
    frame: (u16, u16, u16, u16),
) -> Form {
    Form::new(screen_cells(ui, width, height), frame)
}

#[test]
fn the_results_of_a_plugin_are_a_hiew_list() {
    let mut ui = ui(&pe_sample());
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0x10)))
        .unwrap();
    let _directory = run_mz_header(&mut ui);
    let said = "DOS and PE file headers; Space folds a section";
    for (size, frame) in [((80, 25), (3, 3, 74, 19)), ((100, 35), (3, 3, 94, 29))] {
        let view = plugin_list(&mut ui, size, frame);
        let room = usize::from(frame.2) - 4;
        assert!(view.text(0).contains("═ MZ and PE headers ═"));
        assert_eq!(
            view.text(1),
            format!("║ {:<room$} ║", "         - DOS header")
        );
        view.assert_row(1, 0x0f);
        assert_eq!(
            view.text(2),
            format!("║ {:<room$} ║", "00000010 e_magic               5A4D  'MZ'")
        );
        view.assert_row(2, 0x31);
        let state = view.text(frame.3 - 1);
        assert!(state.contains("═ 1/31   'Tab' = findings ═"), "{state}");
        assert_eq!(view.note(0), said);
    }
    // A narrow list has HIEW's sign in the margin of a wide row.
    let narrow = plugin_list(&mut ui, (40, 12), (2, 3, 36, 6));
    assert_eq!(narrow.text(2), "║ 00000010 e_magic               5►║");

    key(&mut ui, KeyCode::Tab);
    for (size, frame) in [
        ((80, 25), (4, 3, 72, 19)),
        ((100, 35), (4, 3, 92, 29)),
        ((40, 12), (4, 3, 32, 6)),
    ] {
        let findings = plugin_list(&mut ui, size, frame);
        let room = usize::from(frame.2) - 4;
        assert_eq!(
            findings.text(0),
            format!("╔═{:<1$}═╗", " Offset   Size  Finding", room)
        );
        assert_eq!(
            findings.text(1),
            format!("║ {:<room$} ║", "00000010     2  MZ signature")
        );
        findings.assert_row(1, 0x0f);
        assert_eq!(
            findings.text(2),
            format!("║ {:<room$} ║", "00000090     4  PE signature")
        );
        findings.assert_row(2, 0x31);
        findings.assert_empty_from(3);
        let state = findings.text(frame.3 - 1);
        assert!(state.contains("═ 1/2   'Tab' = view ═"), "{state}");
        if size.0 > 40 {
            assert_eq!(findings.note(0), said);
        }
    }

    // The answer to a key takes the place of the message.
    key(&mut ui, KeyCode::F(3));
    let marked = plugin_list(&mut ui, (80, 25), (4, 3, 72, 19));
    assert_eq!(
        marked.note(0),
        "Marked 2 findings until the document changes; F3 clears"
    );
}

#[test]
fn a_selected_part_of_a_view_row_has_the_colors_of_the_current_byte() {
    let mut ui = run_map(2 * 61 * 17);
    key(&mut ui, KeyCode::Right);
    let cells = screen_cells(&mut ui, 80, 25);
    let row: Vec<_> = (3..77)
        .map(|x| (cells[(x, 4)].bg, cells[(x, 4)].fg))
        .collect();
    use ratatui::style::Color;
    let stripe = (Color::Black, Color::White);
    let border = (Color::Cyan, Color::Black);
    // The frame, the address, the first part and the second, selected one.
    assert_eq!(row[..2], [border; 2]);
    assert_eq!(row[2..12], [stripe; 10]);
    assert_eq!(row[12], (Color::Gray, Color::Blue));
    assert_eq!(row[13..72], [stripe; 59]);
    assert_eq!(row[72..], [border; 2]);
}

#[test]
fn the_output_of_a_plugin_and_its_path_keep_the_list() {
    let mut ui = ui(b"ABCD");
    key(&mut ui, KeyCode::Char('*'));
    ui.dispatch(Command::Goto(FileOffset::new(3)));
    key(&mut ui, KeyCode::Char('*'));
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/copy-as-c/copy-as-c.hxe");
    load(&mut ui, &example);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let output = plugin_list(&mut ui, (80, 25), (4, 3, 72, 19));
    output.assert_empty_from(1);
    let state = output.text(18);
    assert!(state.contains("═ Output: ") && state.contains(" bytes of text ═"));
    assert!(!output.note(0).is_empty());

    key(&mut ui, KeyCode::F(2));
    let prompt = screen(&mut ui, 80, 25);
    for text in [
        "║ Path: ░░░░",
        "║ A new file with ",
        "═ '*' = save to clipboard ═",
        "╔═ Offset   Size  Finding ",
    ] {
        assert!(prompt.contains(text), "{text}: {prompt}");
    }
    // Esc in the prompt returns to the same list.
    key(&mut ui, KeyCode::Esc);
    let again = plugin_list(&mut ui, (80, 25), (4, 3, 72, 19));
    assert_eq!(again.text(18), state);

    // F2 in the catalog opens the same prompt over the catalog.
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(11));
    key(&mut ui, KeyCode::F(2));
    let prompt = screen(&mut ui, 80, 25);
    assert!(
        prompt.contains("║ A binary .hxe extension ") && prompt.contains("•  First block byte"),
        "{prompt}"
    );
}

#[test]
fn a_running_plugin_shows_its_rows_in_the_same_list() {
    let (_, _, report) = early_report();
    let draw = |report: &Report, width, height| {
        let news = News {
            progress: Some("12 of 99 MiB".into()),
            report: Some(report.clone()),
        };
        let backend = ratatui::backend::TestBackend::new(width, height);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| render_run(frame, FileOffset::new(0x1000), &news, false))
            .unwrap();
        terminal.backend().buffer().clone()
    };
    for (size, frame) in [
        ((80, 25), (3, 3, 74, 19)),
        ((100, 35), (3, 3, 94, 29)),
        ((40, 12), (2, 3, 36, 6)),
    ] {
        let list = Form::new(draw(&report, size.0, size.1), frame);
        assert!(list.text(0).contains("═ Extensions ═"));
        assert!(list.text(1).starts_with("║ 00001000 00000000 ...."));
        list.assert_empty_from(3);
        let state = list.text(frame.3 - 1);
        assert!(
            state.contains("Esc stops and keeps these results"),
            "{state}"
        );
        assert_eq!(list.note(0), "12 of 99 MiB");
    }
    let mut findings = report;
    findings.view.clear();
    findings.findings = vec![Finding {
        offset: 2,
        len: 3,
        label: "header".into(),
        is_name: false,
        color: None,
    }];
    let list = Form::new(draw(&findings, 80, 25), (4, 3, 72, 19));
    assert!(list.text(0).starts_with("╔═ Offset   Size  Finding "));
    assert_eq!(
        list.text(1),
        format!("║ {:<68} ║", "00001002     3  header")
    );
    list.assert_row(1, 0x31);
}

/// The same file beside the plugins gives them letters.
#[test]
fn a_letter_runs_an_installed_plugin() {
    let directory = tempfile::tempdir().unwrap();
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins");
    std::fs::copy(
        examples.join("zip-entries/zip-entries.hxe"),
        directory.path().join("zip-entries.hxe"),
    )
    .unwrap();
    std::fs::write(
        directory.path().join("hemkeys.ini"),
        "[HemKeys 7.45]\nz: zip\ni: Invert\n",
    )
    .unwrap();
    let mut ui = ui(b"no archive");
    ui.extension_directory = Some(directory.path().to_owned());
    key(&mut ui, KeyCode::F(11));
    // The bundled commands are no files, so they have no letters.
    let Some(Dialog::Extensions(picker)) = &ui.dialog else {
        panic!("the list is open");
    };
    assert_eq!(
        picker.error.as_deref(),
        Some("hemkeys.ini (line 3): no file begins with Invert")
    );
    assert!(screen(&mut ui, 80, 25).contains("•Z "));
    let list = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::Char('Z'));
    let by_letter = screen(&mut ui, 80, 25);
    assert_ne!(by_letter, list);

    ui.dialog = None;
    key(&mut ui, KeyCode::F(11));
    for _ in 0..ui.extensions.len() {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::Enter);
    assert_eq!(screen(&mut ui, 80, 25), by_letter);
}
