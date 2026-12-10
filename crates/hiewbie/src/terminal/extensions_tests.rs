use super::*;

const MANIFEST: &str = include_str!("../../../../examples/plugins/int3-runs/int3-runs.hxe");
const MODULE: &[u8] = include_bytes!("../../../../examples/plugins/int3-runs/int3-runs.wasm");

/// Copy the example plugin into a temporary directory, optionally changing
/// the module bytes after the manifest hash was computed.
fn example(tamper: bool) -> (tempfile::TempDir, std::path::PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let manifest = directory.path().join("int3-runs.hxe");
    std::fs::write(&manifest, MANIFEST).unwrap();
    let mut module = MODULE.to_vec();
    if tamper {
        *module.last_mut().unwrap() ^= 1;
    }
    std::fs::write(directory.path().join("int3-runs.wasm"), module).unwrap();
    (directory, manifest)
}

fn load(ui: &mut Ui<MemorySource>, manifest: &std::path::Path) {
    key(ui, KeyCode::F(11));
    key(ui, KeyCode::F(2));
    ui.paste(manifest.to_str().unwrap());
    key(ui, KeyCode::Enter);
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
        "Enter goes to the finding",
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
fn a_module_that_does_not_match_its_manifest_is_not_registered() {
    let (_directory, manifest) = example(true);
    let mut ui = ui(&sample());
    load(&mut ui, &manifest);
    let error = screen(&mut ui, 80, 25);
    assert!(
        error.contains("does not match the manifest SHA-256"),
        "{error}"
    );
    key(&mut ui, KeyCode::Esc);
    assert!(!screen(&mut ui, 80, 25).contains("Int3 padding runs"));

    std::fs::remove_file(manifest.with_file_name("int3-runs.wasm")).unwrap();
    load(&mut ui, &manifest);
    assert!(screen(&mut ui, 80, 25).contains("Module:"));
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
    ui.finish_extension_run(run, None);
    assert!(screen(&mut ui, 80, 25).contains("Extension canceled; the document is unchanged"));
    key(&mut ui, KeyCode::Enter);
    let run = ui.take_extension_run().unwrap();
    ui.finish_extension_run(
        run,
        Some(Err(extensions::RunError::Plugin(
            hiewbie_plugin::Rejection::Fuel,
        ))),
    );
    assert!(screen(&mut ui, 80, 25).contains("Extension: module exceeded its instruction budget"));
    assert_eq!(bytes(&mut ui), sample());
}

#[test]
fn a_block_input_extension_needs_a_finished_block() {
    let (directory, _) = example(false);
    let manifest = directory.path().join("block.hxe");
    let text = MANIFEST
        .replace("id=int3-runs", "id=int3-block")
        .replace("input=window", "input=block");
    std::fs::write(&manifest, text).unwrap();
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
