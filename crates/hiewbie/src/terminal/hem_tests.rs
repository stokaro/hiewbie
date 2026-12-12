//! F11 rows for original HEM modules. The run tests need the 32-bit helper
//! and the fixture module that Windows CI builds and names in
//! `HIEWBIE_HEM_HOST` and `HIEWBIE_HEM_FIXTURE`; without them they return
//! early.

use super::*;
use crate::terminal::extensions::ExtensionPicker;
use crate::terminal::hem::HemDialog;
use hiewbie_core::formats::FileRange;
use sha2::Digest;

/// A Ui whose module folder holds `modules` and whose grants live in the
/// same temporary directory.
fn with_modules(bytes: &[u8], modules: &[(&str, &[u8])]) -> (tempfile::TempDir, Ui<MemorySource>) {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("Hem");
    std::fs::create_dir(&folder).unwrap();
    for (name, content) in modules {
        std::fs::write(folder.join(name), content).unwrap();
    }
    std::fs::write(folder.join("notes.txt"), b"not a module").unwrap();
    let mut ui = ui(bytes);
    ui.hem.directory = Some(folder);
    ui.hem.grants_path = Some(directory.path().join("hem-grants.json"));
    (directory, ui)
}

fn picker<S: ByteSource>(ui: &mut Ui<S>) -> &mut ExtensionPicker {
    match &mut ui.dialog {
        Some(Dialog::Extensions(picker)) => picker,
        _ => panic!("the extension catalog is not open"),
    }
}

fn hem_dialog<S: ByteSource>(ui: &mut Ui<S>) -> Option<&mut HemDialog> {
    picker(ui).hem.as_deref_mut()
}

/// Opens F11 and selects the first module row.
fn select_first_module<S: ByteSource>(ui: &mut Ui<S>) {
    key(ui, KeyCode::F(11));
    let first = ui.extensions.len() + ui.extension_discovery.failures.len();
    while picker(ui).selected_row() < first {
        key(ui, KeyCode::Down);
    }
}

#[test]
fn module_rows_follow_the_catalog_and_say_why_they_cannot_run() {
    let (_directory, mut ui) = with_modules(b"data", &[("b.hem", b"two"), ("A.HEM", b"one")]);
    select_first_module(&mut ui);
    let catalog = ui.extensions.len();
    assert_eq!(ui.extension_rows(), catalog + 2);
    let names: Vec<_> = ui.hem.files.iter().map(|file| file.file.as_str()).collect();
    assert_eq!(names, ["A.HEM", "b.hem"]);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("A.HEM (HEM)"), "{text}");
    assert!(text.contains("b.hem (HEM)"), "{text}");
    if cfg!(all(windows, target_arch = "x86_64")) {
        return;
    }
    assert!(text.contains("run in the Windows x64 build"), "{text}");
    key(&mut ui, KeyCode::Enter);
    assert!(hem_dialog(&mut ui).is_none());
    assert!(
        picker(&mut ui)
            .error
            .as_deref()
            .is_some_and(|error| error.contains("Windows x64")),
    );
}

#[test]
fn a_grant_names_the_file_hash_and_a_changed_file_asks_again() {
    let (directory, mut ui) = with_modules(b"data", &[("one.hem", b"first")]);
    ui.hem.scan(false);
    // The rest of the flow does not depend on the host.
    ui.hem.unavailable = None;
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::Enter);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("Run the HEM module one.hem?"), "{text}");
    assert!(text.contains("does not contain it"), "{text}");
    let digest: String = sha2::Sha256::digest(b"first")
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert!(text.contains(&format!("  {digest}")), "{text}");
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Consent { .. })
    ));
    key(&mut ui, KeyCode::F(8));
    assert!(hem_dialog(&mut ui).is_none());
    assert_eq!(
        picker(&mut ui).error.as_deref(),
        Some("one.hem: not loaded")
    );
    assert!(!directory.path().join("hem-grants.json").exists());

    key(&mut ui, KeyCode::Enter);
    alt(&mut ui, KeyCode::F(5));
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Starting { .. })
    ));
    let saved = std::fs::read_to_string(directory.path().join("hem-grants.json")).unwrap();
    assert!(saved.contains("one.hem"), "{saved}");
    if std::env::var_os("HIEWBIE_HEM_HOST").is_none() {
        // No helper: the start fails and the document stays as it was.
        assert!(ui.hem_pending());
        assert!(ui.step_hem());
        assert!(hem_dialog(&mut ui).is_none());
        let error = picker(&mut ui).error.clone().unwrap();
        assert!(error.contains("the document is unchanged"), "{error}");
        assert_eq!(bytes(&mut ui), b"data");
    }
    picker(&mut ui).hem = None;

    // The granted file starts without asking; a changed one asks again.
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Starting { .. })
    ));
    picker(&mut ui).hem = None;
    std::fs::write(directory.path().join("Hem").join("one.hem"), b"changed").unwrap();
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Consent { .. })
    ));
}

/// The helper and the fixture, when Windows CI built them.
fn fixture() -> Option<Vec<u8>> {
    std::env::var_os("HIEWBIE_HEM_HOST")?;
    let module = std::env::var_os("HIEWBIE_HEM_FIXTURE")?;
    Some(std::fs::read(module).unwrap())
}

/// Steps the run until the module asks something, returns, or fails.
fn run_until_settled<S: ByteSource>(ui: &mut Ui<S>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while ui.hem_pending() {
        ui.step_hem();
        assert!(
            std::time::Instant::now() < deadline,
            "the module did not settle"
        );
    }
}

#[test]
fn the_fixture_runs_from_f11_and_its_edit_is_one_undo_step() {
    let Some(module) = fixture() else {
        return;
    };
    let original: Vec<u8> = (0..=255).collect();
    let (_directory, mut ui) = with_modules(&original, &[("fixture.hem", &module)]);
    ui.editor
        .dispatch(Command::SelectFileBlock(FileRange {
            offset: FileOffset::new(0x10),
            len: 0x10,
        }))
        .unwrap();
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::Enter);
    alt(&mut ui, KeyCode::F(5));
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("XOR the block"), "{text}");
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("XOR mask"), "{text}");
    type_text(&mut ui, "A55A");
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("Proposed edit"), "{text}");
    assert_eq!(bytes(&mut ui), original);
    key(&mut ui, KeyCode::F(5));
    assert!(ui.dialog.is_none());
    let mut expected = original.clone();
    for (index, byte) in expected[0x10..0x20].iter_mut().enumerate() {
        *byte ^= [0xA5, 0x5A][index % 2];
    }
    assert_eq!(bytes(&mut ui), expected);
    ui.editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn a_stopped_module_leaves_the_document_and_the_next_run_works() {
    let Some(module) = fixture() else {
        return;
    };
    let original = b"0123456789abcdef".to_vec();
    let (_directory, mut ui) = with_modules(&original, &[("fixture.hem", &module)]);
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::Enter);
    alt(&mut ui, KeyCode::F(5));
    run_until_settled(&mut ui);
    // Item 7 sleeps without calling the host.
    for _ in 0..6 {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::Enter);
    for _ in 0..5 {
        ui.step_hem();
    }
    assert!(ui.hem_pending());
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("you stopped the module"), "{text}");
    key(&mut ui, KeyCode::Esc);
    assert!(hem_dialog(&mut ui).is_none());
    assert_eq!(bytes(&mut ui), original);

    // The next run loads a fresh helper; the menu answers Esc.
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("XOR the block"), "{text}");
    key(&mut ui, KeyCode::Esc);
    run_until_settled(&mut ui);
    assert!(!ui.hem_pending());
    assert_eq!(bytes(&mut ui), original);
}
