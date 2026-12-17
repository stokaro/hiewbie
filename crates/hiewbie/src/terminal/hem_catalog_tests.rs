//! Original portable modules, driven through the editor with disposable files.
//! The catalog replay supplies the pinned inputs and a private pbcopy sink.
use super::*;
use hiewbie_hem::qualification::QualifiedModule;
use std::path::{Path, PathBuf};

fn prepared() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os("HIEWBIE_HEM_CATALOG")?);
    assert!(std::env::var_os("HIEWBIE_HEM_HOST").is_some());
    Some(path)
}

fn open(
    root: &Path,
    module: QualifiedModule,
    input: &str,
    read_only: bool,
) -> (tempfile::TempDir, Ui<MemorySource>, Vec<u8>) {
    let file = module.file_name();
    let dll = std::fs::read(root.join(file)).unwrap();
    assert_eq!(
        QualifiedModule::identify_digest(&sha2::Sha256::digest(&dll)),
        Some(module)
    );
    let data = std::fs::read(root.join(input)).unwrap();
    let (directory, mut ui) = with_modules(&data, &[(file, &dll)]);
    ui.source_path = directory.path().join(input);
    std::fs::write(&ui.source_path, &data).unwrap();
    ui.editor = Editor::new(Document::new(MemorySource::new(data.clone())), read_only);
    ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    (directory, ui, data)
}

fn mark(ui: &mut Ui<MemorySource>, offset: u64, len: u64) {
    ui.editor
        .dispatch(Command::SelectFileBlock(FileRange {
            offset: FileOffset::new(offset),
            len,
        }))
        .unwrap();
}

fn clean(ui: &mut Ui<MemorySource>, data: &[u8]) {
    assert_eq!(bytes(ui), data);
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(std::fs::read(&ui.source_path).unwrap(), data);
}

fn consent(ui: &mut Ui<MemorySource>) {
    select_first_module(ui);
    key(ui, KeyCode::Enter);
    let text = screen(ui, 120, 30);
    assert!(text.contains("Status: Qualified"), "{text}");
    assert!(matches!(hem_dialog(ui), Some(HemDialog::Consent { .. })));
}

fn run(ui: &mut Ui<MemorySource>, title: &str) {
    consent(ui);
    key(ui, KeyCode::F(5));
    run_until_settled(ui);
    let text = screen(ui, 120, 30);
    assert!(text.contains(title), "{text}");
}

fn reject_missing_block(ui: &mut Ui<MemorySource>, data: &[u8]) {
    run(ui, "needs a marked block");
    assert!(hem_dialog(ui).is_none());
    key(ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    clean(ui, data);
}

fn answer_mask(ui: &mut Ui<MemorySource>) {
    assert!(screen(ui, 120, 30).contains("Tab: text"));
    key(ui, KeyCode::Tab);
    assert!(screen(ui, 120, 30).contains("Tab: hex"));
    type_text(ui, "01");
    key(ui, KeyCode::Enter);
    run_until_settled(ui);
}

fn exercise_block(module: QualifiedModule, title: &str, change: fn(u8) -> u8) {
    let Some(root) = prepared() else { return };
    let (_directory, mut ui, data) = open(&root, module, "data.bin", false);
    reject_missing_block(&mut ui, &data);
    mark(&mut ui, 0x10, 0x10);
    run(&mut ui, title);
    key(&mut ui, KeyCode::Esc);
    run_until_settled(&mut ui);
    assert!(ui.dialog.is_none());
    clean(&mut ui, &data);
    for apply in [false, true] {
        run(&mut ui, title);
        answer_mask(&mut ui);
        let text = screen(&mut ui, 120, 30);
        assert!(
            text.contains("-16 +16 bytes in 1 range, 00000010-0000001F"),
            "{text}"
        );
        clean(&mut ui, &data);
        if !apply {
            close_review(&mut ui);
            clean(&mut ui, &data);
            continue;
        }
        let mut expected = data.clone();
        for byte in &mut expected[0x10..0x20] {
            *byte = change(*byte);
        }
        key(&mut ui, KeyCode::F(5));
        assert!(ui.dialog.is_none());
        assert_eq!(bytes(&mut ui), expected);
        assert!(ui.editor.document().is_dirty());
        ui.editor.dispatch(Command::Undo).unwrap();
        clean(&mut ui, &data);
        ui.editor.dispatch(Command::Redo).unwrap();
        assert_eq!(bytes(&mut ui), expected);
        assert!(ui.editor.document().is_dirty());
        assert_eq!(std::fs::read(&ui.source_path).unwrap(), data);
    }

    let (_directory, mut ui, data) = open(&root, module, "data.bin", true);
    mark(&mut ui, 0x10, 0x10);
    run(&mut ui, title);
    answer_mask(&mut ui);
    let text = screen(&mut ui, 120, 30);
    assert!(
        text.contains("read-only") && !text.contains("F5 apply"),
        "{text}"
    );
    close_review(&mut ui);
    clean(&mut ui, &data);
}

#[test]
fn sub_block() {
    exercise_block(QualifiedModule::SubBlock100, "Enter Sub mask", |b| {
        b.wrapping_sub(1)
    });
}

#[test]
fn add_block() {
    exercise_block(QualifiedModule::AddBlock100, "Enter Add mask", |b| {
        b.wrapping_add(1)
    });
}

#[test]
fn file_walker() {
    let Some(root) = prepared() else { return };
    for (input, label, index, offset) in [
        ("files.zip", "lines.txt", 1, 0x42),
        ("camera.jpg", "00000014: COM", 2, 0x14),
    ] {
        let (_directory, mut ui, data) = open(&root, QualifiedModule::FileWalker112, input, false);
        ui.editor
            .dispatch(Command::GotoFileTarget(FileOffset::new(1)))
            .unwrap();
        run(&mut ui, "Nothing found at current offset");
        key(&mut ui, KeyCode::Esc);
        run_until_settled(&mut ui);
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor().get(), 1);
        clean(&mut ui, &data);
        ui.editor
            .dispatch(Command::GotoFileTarget(FileOffset::new(0)))
            .unwrap();
        run(&mut ui, label);
        key(&mut ui, KeyCode::Esc);
        run_until_settled(&mut ui);
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor().get(), 0);
        run(&mut ui, label);
        key(&mut ui, KeyCode::Home);
        for _ in 0..index {
            key(&mut ui, KeyCode::Down);
        }
        key(&mut ui, KeyCode::Enter);
        run_until_settled(&mut ui);
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor().get(), offset);
        clean(&mut ui, &data);
    }
    let (_directory, mut ui, data) =
        open(&root, QualifiedModule::FileWalker112, "short.jpg", false);
    run(&mut ui, "<broken>");
    key(&mut ui, KeyCode::Esc);
    run_until_settled(&mut ui);
    assert!(ui.dialog.is_none());
    clean(&mut ui, &data);
}

fn clipboard_sink(root: &Path) -> PathBuf {
    // Never call the desktop clipboard in this test. Only use the replay's sink.
    let path = std::env::var_os("PATH").unwrap();
    assert_eq!(std::env::split_paths(&path).next().as_deref(), Some(root));
    assert!(root.join("pbcopy").is_file());
    let sink = root.join("clipboard.txt");
    assert!(!sink.exists());
    sink
}

#[test]
fn mbytes2csrc() {
    let Some(root) = prepared() else { return };
    let sink = clipboard_sink(&root);
    let (_directory, mut ui, data) =
        open(&root, QualifiedModule::Mbytes2Csrc100, "data.bin", false);
    reject_missing_block(&mut ui, &data);
    mark(&mut ui, 0x10, 0x10);
    run(&mut ui, "Dword");
    key(&mut ui, KeyCode::Esc);
    run_until_settled(&mut ui);
    // The original returns -1 when its menu is dismissed.
    let text = screen(&mut ui, 120, 30);
    assert!(text.contains("the module reported an error (-1)"), "{text}");
    close_review(&mut ui);
    assert!(!sink.exists());
    clean(&mut ui, &data);

    run(&mut ui, "Byte");
    key(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    assert!(ui.dialog.is_none());
    assert_eq!(
        std::fs::read(&sink).unwrap(),
        std::fs::read(root.join("expected.c")).unwrap()
    );
    std::fs::rename(sink, root.join("received.c")).unwrap();
    clean(&mut ui, &data);
}

#[test]
fn base64() {
    let Some(root) = prepared() else { return };
    let sink = clipboard_sink(&root);
    let (_directory, mut ui, data) =
        open(&root, QualifiedModule::DosprogBase64100, "data.bin", false);
    reject_missing_block(&mut ui, &data);
    mark(&mut ui, 0x82, 17);

    consent(&mut ui);
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert!(!sink.exists());

    // The guest already set its clipboard at the question. Stop the
    // pending invocation before it returns anything to the editor.
    for abort in [true, false] {
        run(&mut ui, "String copied to clipboard.");
        assert!(!sink.exists());
        key(&mut ui, KeyCode::Esc);
        if abort {
            key(&mut ui, KeyCode::Esc);
            key(&mut ui, KeyCode::Esc);
            let text = screen(&mut ui, 120, 30);
            assert!(text.contains("you stopped the module"), "{text}");
            close_review(&mut ui);
            assert!(!sink.exists());
        } else {
            run_until_settled(&mut ui);
            assert!(ui.dialog.is_none());
            assert_eq!(
                std::fs::read(&sink).unwrap(),
                std::fs::read(root.join("expected.txt")).unwrap()
            );
            std::fs::rename(&sink, root.join("received.txt")).unwrap();
        }
        clean(&mut ui, &data);
    }
}

/// Chooses a row of the module's menu and waits for the module to return.
fn choose(ui: &mut Ui<MemorySource>, row: usize) {
    key(ui, KeyCode::Home);
    for _ in 0..row {
        key(ui, KeyCode::Down);
    }
    key(ui, KeyCode::Enter);
    run_until_settled(ui);
}

fn dismiss(ui: &mut Ui<MemorySource>) {
    key(ui, KeyCode::Esc);
    run_until_settled(ui);
    assert!(ui.dialog.is_none());
}

#[test]
fn checksum_adjust() {
    let Some(root) = prepared() else { return };
    let module = QualifiedModule::CheckSumAdjust133;
    let (_directory, mut ui, data) = open(&root, module, "pe-checksum.exe", false);
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    run(&mut ui, "Adjust file to conform PE CheckSum");
    dismiss(&mut ui);
    clean(&mut ui, &data);

    // The licensed HIEW run changes TimeDateStamp to these bytes.
    let mut expected = data.clone();
    expected[0x88..0x8B].copy_from_slice(&[0xED, 0x8F, 0x5D]);
    for apply in [false, true] {
        run(&mut ui, "Adjust file to conform PE CheckSum");
        choose(&mut ui, 0);
        let text = screen(&mut ui, 120, 30);
        assert!(
            text.contains("-3 +3 bytes in 1 range, 00000088-0000008A"),
            "{text}"
        );
        clean(&mut ui, &data);
        if !apply {
            close_review(&mut ui);
            clean(&mut ui, &data);
            continue;
        }
        key(&mut ui, KeyCode::F(5));
        assert!(ui.dialog.is_none());
        assert_eq!(bytes(&mut ui), expected);
        ui.editor.dispatch(Command::Undo).unwrap();
        clean(&mut ui, &data);
        ui.editor.dispatch(Command::Redo).unwrap();
        assert_eq!(bytes(&mut ui), expected);
        assert_eq!(std::fs::read(&ui.source_path).unwrap(), data);
    }

    // A read-only document grants no writable mapping, so the module stops
    // before it can change anything, and the dialog says why in full.
    let (_directory, mut ui, data) = open(&root, module, "pe-checksum.exe", true);
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    run(&mut ui, "Adjust file to conform PE CheckSum");
    choose(&mut ui, 0);
    for (columns, rows) in [(80, 25), (120, 30)] {
        let text = screen(&mut ui, columns, rows);
        assert!(
            text.contains("PE CheckSum Adjuster: Stopped: CheckSumAdjust.hem tried to change a")
                && text.contains("read-only file; the change was refused")
                && !text.contains("Note:")
                && !text.contains("exited with status"),
            "{text}"
        );
    }
    assert_eq!(std::fs::read(&ui.source_path).unwrap(), data);
    close_review(&mut ui);
    clean(&mut ui, &data);
}

#[test]
fn lib_view() {
    let Some(root) = prepared() else { return };
    let (_directory, mut ui, data) = open(&root, QualifiedModule::LibView101, "probe.lib", false);
    // The menu keeps the width the module asks for, so the first name is cut.
    run(&mut ui, "1 00000150 CODE  _probe");
    dismiss(&mut ui);
    assert_eq!(ui.editor.cursor().get(), 0);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    run(&mut ui, "1 00000150 CODE  _probe");
    choose(&mut ui, 1);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), 0x150);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    clean(&mut ui, &data);
    // The module throws a C++ exception on other input and its own handler
    // reports it, as in HIEW 8.63.
    let (_directory, mut ui, data) = open(&root, QualifiedModule::LibView101, "data.bin", false);
    run(&mut ui, "This is not a valid LIB file");
    assert!(screen(&mut ui, 120, 30).contains("LibView Error"));
    dismiss(&mut ui);
    assert_eq!(ui.editor.cursor().get(), 0);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    clean(&mut ui, &data);
}

#[test]
fn el_torito() {
    let Some(root) = prepared() else { return };
    let module = QualifiedModule::ElTorito100;
    let (_directory, mut ui, data) = open(&root, module, "boot.iso", false);
    for (row, offset, mode) in [
        (None, 0, ViewMode::Hex),
        (Some(0), 0x8800, ViewMode::Hex),
        (Some(1), 0xA000, ViewMode::Hex),
        (Some(2), 0xA800, ViewMode::Code),
    ] {
        ui.editor
            .dispatch(Command::GotoFileTarget(FileOffset::new(0)))
            .unwrap();
        ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        run(&mut ui, "BootCatalog = 20, 80x86, 'hiewbie'");
        match row {
            Some(row) => choose(&mut ui, row),
            None => dismiss(&mut ui),
        }
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor().get(), offset);
        assert_eq!(ui.editor.mode(), mode);
        clean(&mut ui, &data);
    }
    let (_directory, mut ui, data) = open(&root, module, "plain.iso", false);
    run(&mut ui, "No bootable disk");
    dismiss(&mut ui);
    assert_eq!(ui.editor.cursor().get(), 0);
    clean(&mut ui, &data);
}
