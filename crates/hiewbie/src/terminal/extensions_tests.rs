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

fn catalog_names(ui: &Ui<MemorySource>) -> Vec<String> {
    (0..ui.extensions.len())
        .map(|index| ui.extensions.entry(index).unwrap().name().to_owned())
        .collect()
}

#[test]
fn the_extension_directory_loads_in_name_order_and_rescans() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    std::fs::write(path.join("int3-runs.wasm"), MODULE).unwrap();
    std::fs::write(path.join("b-int3.hxe"), MANIFEST).unwrap();
    std::fs::write(
        path.join("a-invert.HXE"),
        "hiewbie-extension 1\nid=local-invert\nname=Local invert\noperation=invert-block\n",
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
    let text = screen(&mut ui, 80, 25);
    assert!(text.contains("c-broken.hxe (not loaded)"), "{text}");
    for _ in 0..3 {
        key(&mut ui, KeyCode::Down);
    }
    let text = screen(&mut ui, 80, 25);
    assert!(
        text.contains("Analyze up to 64 KiB from the cursor · v1.0.0"),
        "{text}"
    );
    // The failure row explains itself and cannot be unloaded.
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("c-broken.hxe: Extension manifest"));
    key(&mut ui, KeyCode::F(8));
    assert!(screen(&mut ui, 80, 25).contains("Fix the manifest, then press F5 to rescan"));

    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::F(8));
    assert!(screen(&mut ui, 80, 25).contains("Unloaded Int3 padding runs"));
    assert_eq!(ui.extensions.len(), 3);
    assert!(ui.extension_plugins.is_empty());
    key(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::F(8));
    assert!(screen(&mut ui, 80, 25).contains("Bundled extensions cannot be unloaded"));

    // Reopening the catalog does not scan again.
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(11));
    assert_eq!(ui.extensions.len(), 3);

    // A manual load survives a rescan; F5 reloads the directory.
    let elsewhere = tempfile::tempdir().unwrap();
    let manual = elsewhere.path().join("manual.hxe");
    std::fs::write(
        &manual,
        "hiewbie-extension 1\nid=manual\nname=Manual invert\noperation=invert-block\n",
    )
    .unwrap();
    key(&mut ui, KeyCode::F(2));
    ui.paste(manual.to_str().unwrap());
    key(&mut ui, KeyCode::Enter);
    std::fs::write(
        path.join("c-broken.hxe"),
        "hiewbie-extension 1\nid=manual\nname=Clash\noperation=invert-block\n",
    )
    .unwrap();
    key(&mut ui, KeyCode::F(5));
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
