use std::fs;

use hiewbie_core::{
    BookmarkCommand, BookmarkMark, BookmarkViewport, DisplayBaseRequest, SearchProgress,
    SearchRepeat, SearchRequest,
};
use ratatui::backend::TestBackend;

use super::*;
use crate::terminal::UiAction;

fn fixture(path: &Path, name: &str, data: &[u8]) -> PathBuf {
    let path = path.join(name);
    fs::write(&path, data).unwrap();
    std::path::absolute(path).unwrap()
}

fn open(path: &Path, read_only: bool) -> Ui<FileSource> {
    ui_for_picked_file(FileSource::open(path).unwrap(), read_only)
}

#[test]
fn each_file_uses_its_own_spill_store_with_the_session_limits() {
    use hiewbie_core::{MAX_EDIT_BYTES, SpillLimits};
    let root = tempfile::tempdir().unwrap();
    let original = vec![0; MAX_EDIT_BYTES * 3];
    let first = fixture(root.path(), "first.bin", &original);
    let second = fixture(root.path(), "second.bin", &original);
    let mut ui = open(&first, false);
    let mut files = FileSession::new(
        &ui,
        Some(&first),
        vec![second.clone()],
        false,
        FileStartup::default(),
    );
    // Scale down both tiers so the third write exceeds the disk budget.
    let limits = SpillLimits {
        memory_entries: MAX_EDIT_BYTES,
        bytes: MAX_EDIT_BYTES * 3,
        ..SpillLimits::default()
    };
    let directory = root.path().join("spill");
    files
        .configure_spill(
            &mut ui,
            directory.clone(),
            limits,
            Records {
                drafts: true,
                originals: false,
            },
        )
        .unwrap();
    assert!(!directory.exists());
    for (index, path) in [&first, &second, &first].into_iter().enumerate() {
        if index != 0 {
            let action = if index == 1 {
                FileNavigation::NextArgument
            } else {
                FileNavigation::NextRecent
            };
            files.advance(&mut ui, action);
        }
        assert_eq!(active_path(&ui), *path);
        let doc = ui.editor.document_mut();
        assert_eq!(doc.spill_usage(), (0, 0));
        let data = vec![u8::try_from(index + 1).unwrap(); MAX_EDIT_BYTES];
        doc.overwrite_bulk(FileOffset::new(0), &data).unwrap();
        doc.overwrite_bulk(FileOffset::new(MAX_EDIT_BYTES as u64), &data)
            .unwrap();
        assert!(doc.has_spilled_edits());
        let revision = doc.generation();
        let usage = doc.spill_usage();
        assert!(matches!(
            doc.overwrite_bulk(FileOffset::new(2 * MAX_EDIT_BYTES as u64), &data),
            Err(hiewbie_core::Error::LimitExceeded { resource: "spilled pending edit bytes", limit })
                if limit == limits.bytes
        ));
        assert_eq!(doc.generation(), revision);
        assert_eq!(doc.spill_usage(), usage);
        let mut bytes = vec![0; MAX_EDIT_BYTES];
        for i in 0..3 {
            doc.read_at(FileOffset::new(i * MAX_EDIT_BYTES as u64), &mut bytes)
                .unwrap();
            if i == 2 {
                assert!(bytes.iter().all(|&b| b == 0));
            } else {
                assert_eq!(bytes, data);
            }
        }
        doc.discard();
        assert_eq!(doc.spill_usage(), (0, 0));
        assert_eq!(fs::read(path).unwrap(), original);
    }
}

#[test]
fn switching_files_discards_a_ready_reference_before_acceptance() {
    let root = tempfile::tempdir().unwrap();
    let mut a = [0x90; 64];
    let mut b = a;
    a[5..7].copy_from_slice(&[0xeb, 0xf9]);
    b[9..11].copy_from_slice(&[0xeb, 0xf5]);
    let first = fixture(root.path(), "first.bin", &a);
    let second = fixture(root.path(), "second.bin", &b);
    let mut ui = open(&first, true);
    let mut files = FileSession::new(
        &ui,
        Some(&first),
        vec![second.clone()],
        true,
        FileStartup::default(),
    );
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        ui.editor.scan_search(1024).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(5)))
    );
    for (action, path, hit) in [
        (FileNavigation::NextArgument, &second, 9),
        (FileNavigation::NextRecent, &first, 5),
    ] {
        files.advance(&mut ui, action);
        assert_eq!(active_path(&ui), *path);
        assert!(!ui.editor.is_searching());
        assert_eq!(ui.editor.accept_search_result().unwrap(), None);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert!(ui.editor.reference_hit().is_none());
        ui.dispatch(Command::SetMode(ViewMode::Hex));
        ui.editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            ui.editor.step_search(1024).unwrap(),
            Some(SearchProgress::Found(FileOffset::new(hit)))
        );
    }
    assert_eq!(fs::read(first).unwrap(), a);
    assert_eq!(fs::read(second).unwrap(), b);
}

#[test]
fn recent_visits_resume_their_own_search_and_bookmarks() {
    let root = tempfile::tempdir().unwrap();
    let first = fixture(root.path(), "first.bin", b"-A--A--A");
    let second = fixture(root.path(), "second.bin", b"--B--B--");
    let mut ui = open(&first, true);
    let mut files = FileSession::new(
        &ui,
        Some(&first),
        vec![second.clone()],
        true,
        FileStartup::default(),
    );
    let mark = BookmarkViewport {
        top: FileOffset::new(0),
        column: 0,
    };

    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(FileOffset::new(1)));
    ui.dispatch(Command::Bookmark(BookmarkCommand::Store(mark)));
    ui.editor
        .start_search(SearchRequest::bytes(vec![b'A']).unwrap());
    assert_eq!(
        ui.editor.step_search(1024).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(1)))
    );
    ui.dispatch(Command::Goto(FileOffset::new(0)));
    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), second);
    assert_eq!(ui.editor.repeat_search(), SearchRepeat::NoQuery);
    assert_eq!(ui.editor.bookmark_marks()[0], BookmarkMark::Empty);

    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.editor
        .start_search(SearchRequest::bytes(vec![b'B']).unwrap());
    assert_eq!(
        ui.editor.step_search(1024).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(2)))
    );
    ui.dispatch(Command::Bookmark(BookmarkCommand::Store(mark)));
    files.advance(&mut ui, FileNavigation::NextRecent);
    assert_eq!(active_path(&ui), first);
    assert_eq!(ui.editor.bookmark_marks()[0], BookmarkMark::Current);
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(1)));
    assert_eq!(ui.editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        ui.editor.step_search(1024).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(4)))
    );
    ui.dispatch(Command::Bookmark(BookmarkCommand::Select(1)));
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert!(ui.editor.persistent_bookmarks().is_none());
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(fs::read(&first).unwrap(), b"-A--A--A");

    // Choosing an existing History row, like Tab, resumes that visit.
    files.select_path(&mut ui, &second, true, None).unwrap();
    assert_eq!(ui.editor.bookmark_marks()[0], BookmarkMark::Current);
    assert_eq!(ui.editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        ui.editor.step_search(1024).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(5)))
    );

    files.advance(&mut ui, FileNavigation::PreviousArgument);
    assert_eq!(active_path(&ui), first);
    assert_eq!(ui.editor.repeat_search(), SearchRepeat::NoQuery);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    assert_eq!(ui.editor.bookmark_marks()[0], BookmarkMark::Empty);
}

#[test]
fn extensions_and_their_decisions_stay_loaded_across_files() {
    use hiewbie_core::extensions::{Decision, Entry, Permission};

    let root = tempfile::tempdir().unwrap();
    let first = fixture(root.path(), "first.bin", &[0x55; 64]);
    let second = fixture(root.path(), "second.bin", &[0xCC; 64]);
    let installed = root.path().join("extensions");
    fs::create_dir(&installed).unwrap();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins/int3-to-nop");
    fs::copy(
        example.join("int3-to-nop.hxe"),
        installed.join("int3-to-nop.hxe"),
    )
    .unwrap();
    let grants = root.path().join("extension-grants.json");
    let data = root.path().join("data");
    let mut ui = open(&first, false);
    ui.extension_data_directory = Some(data.clone());
    ui.extension_directory = Some(installed.clone());
    ui.extension_grants_path = Some(grants.clone());
    let mut files = FileSession::new(
        &ui,
        Some(&first),
        vec![second.clone()],
        false,
        FileStartup::default(),
    );
    let key = |ui: &mut Ui<FileSource>, code| {
        ui.key(KeyEvent::new(code, KeyModifiers::NONE));
    };
    key(&mut ui, KeyCode::F(11));
    key(&mut ui, KeyCode::Esc);
    let index = ui.extensions.len() - 1;
    let Some(Entry::Analysis(manifest)) = ui.extensions.entry(index) else {
        panic!("the installed module is the last catalog row");
    };
    let manifest = manifest.clone();
    ui.extension_grants
        .set(&manifest, Permission::Edits, Decision::Allow)
        .unwrap();

    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), second);
    files.refresh(&mut ui, true);
    assert_eq!(ui.extension_directory, Some(installed));
    assert_eq!(ui.extension_grants_path, Some(grants));
    assert_eq!(ui.extension_data_directory, Some(data));
    assert_eq!(
        ui.extension_grants.decision(&manifest, Permission::Edits),
        Some(Decision::Allow)
    );

    // The module runs on the new file, and the session decision applies.
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut ui, KeyCode::Char('*'));
    ui.dispatch(Command::Goto(FileOffset::new(7)));
    key(&mut ui, KeyCode::Char('*'));
    key(&mut ui, KeyCode::F(11));
    for _ in 0..index {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::Enter);
    assert!(ui.run_pending_extension());
    let mut bytes = [0; 9];
    ui.editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    assert_eq!(
        bytes,
        [0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0xCC]
    );
}

/// Open `first` with the extensions of `packages` and `second` as the next
/// argument.
fn with_extensions(
    root: &Path,
    packages: &[&str],
    (first, second): (&Path, &Path),
) -> (Ui<FileSource>, FileSession) {
    let installed = root.join("extensions");
    fs::create_dir(&installed).unwrap();
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins");
    for package in packages {
        let file = format!("{package}.hxe");
        fs::copy(examples.join(package).join(&file), installed.join(&file)).unwrap();
    }
    let mut ui = open(first, false);
    ui.extension_directory = Some(installed);
    let files = FileSession::new(
        &ui,
        Some(first),
        vec![second.to_path_buf()],
        false,
        FileStartup::default(),
    );
    (ui, files)
}

/// #1485: the table of a decoder and the place of record 0 belong to the file.
#[test]
fn a_file_keeps_the_table_of_its_decoder_while_another_one_is_open() {
    let root = tempfile::tempdir().unwrap();
    // A header of one byte in front of the records.
    let first = fixture(root.path(), "first.bin", &[0xee, 0x11, 0x22, 0x40, 0x03]);
    let second = fixture(root.path(), "second.bin", &[0xcc; 16]);
    let (mut ui, mut files) = with_extensions(root.path(), &["opcode-table"], (&first, &second));
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.discover_extensions_once();
    let decoder =
        hiewbie_core::instructions::ContributedName::parse_architecture("opcode-table.table")
            .unwrap();
    let table = b"name Toy 16\nrecord 2 big\n\
        F000 1000 ldi r{8:4}, {x0:8}\nF000 4000 jmp {@0:12}\n";
    ui.dispatch(Command::Goto(FileOffset::new(1)));
    ui.editor.configure_decoder(decoder, table).unwrap();
    ui.dispatch(Command::SetDecodeMode(Some(
        hiewbie_core::instructions::DecodeMode::Contributed(decoder),
    )));
    let rows = |ui: &mut Ui<FileSource>| {
        let rows = ui.editor.code_viewport(FileOffset::new(1), 2).unwrap();
        rows.into_iter()
            .map(|row| (row.offset.get(), row.instruction.text))
            .collect::<Vec<_>>()
    };
    let before = rows(&mut ui);
    assert_eq!(before[0], (1, "ldi r1, 0x22".to_owned()));
    assert!(before[1].1.starts_with("jmp "), "{before:?}");

    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), second);
    assert!(ui.editor.decoder_setup(decoder).is_none());
    files.advance(&mut ui, FileNavigation::NextRecent);
    assert_eq!(active_path(&ui), first);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(rows(&mut ui), before);
}

#[test]
fn a_file_keeps_the_banks_of_its_map_while_another_one_is_open() {
    let root = tempfile::tempdir().unwrap();
    // Two banks of 4 KiB at 8000h behind a header and the fixed bank.
    let mut cartridge = vec![0xea; 0x3010];
    cartridge[..5].copy_from_slice(b"BNK1\x02");
    let first = fixture(root.path(), "first.bnk", &cartridge);
    let second = fixture(root.path(), "second.bin", &[0xcc; 16]);
    let (mut ui, mut files) = with_extensions(root.path(), &["banked-map"], (&first, &second));
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.load_claiming_extensions();
    ui.editor.refresh_analysis();
    ui.dispatch(Command::SelectBank { slot: 0, bank: 1 });
    // The mirror of the fixed bank.
    ui.dispatch(Command::GotoDotted(0xe002));
    let place = |ui: &mut Ui<FileSource>| {
        ui.editor.refresh_analysis();
        let cursor = ui.editor.cursor();
        (ui.editor.selected_bank(0), ui.editor.view_address(cursor))
    };
    assert_eq!(place(&mut ui), (Some(1), (0xe002, true)));

    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), second);
    assert_eq!(place(&mut ui).0, None);
    files.advance(&mut ui, FileNavigation::NextRecent);
    assert_eq!(active_path(&ui), first);
    assert_eq!(place(&mut ui), (Some(1), (0xe002, true)));
}

#[test]
fn an_extension_follows_the_cursor_into_the_next_file() {
    let root = tempfile::tempdir().unwrap();
    let first = fixture(root.path(), "first.bin", &[0x55; 64]);
    let second = fixture(
        root.path(),
        "second.bin",
        &[[0x55; 16], [0xCC; 16]].concat(),
    );
    let installed = root.path().join("extensions");
    fs::create_dir(&installed).unwrap();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins/int3-runs");
    fs::copy(
        example.join("int3-runs.hxe"),
        installed.join("int3-runs.hxe"),
    )
    .unwrap();
    let mut ui = open(&first, false);
    ui.extension_directory = Some(installed);
    let mut files = FileSession::new(
        &ui,
        Some(&first),
        vec![second.clone()],
        false,
        FileStartup::default(),
    );
    let key = |ui: &mut Ui<FileSource>, code| {
        ui.key(KeyEvent::new(code, KeyModifiers::NONE));
    };
    let follow = |ui: &mut Ui<FileSource>| {
        while ui.follow_pending() {
            ui.step_follower();
        }
    };
    key(&mut ui, KeyCode::F(11));
    for _ in 0..ui.extensions.len() - 1 {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.follow_pending());
    follow(&mut ui);
    assert!(!ui.editor.extension_mark(FileOffset::new(0x10)));

    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), second);
    files.refresh(&mut ui, true);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    assert!(ui.follow_pending());
    follow(&mut ui);
    assert!(ui.editor.extension_mark(FileOffset::new(0x10)));
    assert!(!ui.editor.extension_mark(FileOffset::new(0x0F)));
}

#[test]
fn history_restores_mapped_slice_viewport_search_and_independent_slots() {
    use hiewbie_core::{formats::VirtualAddress, instructions::DecodeMode};

    let root = tempfile::tempdir().unwrap();
    let mut image = crate::terminal::tests::mapped_universal_macho();
    for position in [0x170, 0x270, 0x2d0] {
        image[position..position + 4].copy_from_slice(b"find");
    }
    let universal = fixture(root.path(), "universal.bin", &image);
    let other = fixture(root.path(), "other.bin", b"other");
    let mut ui = open(&universal, true);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    let mut files = FileSession::new(
        &ui,
        Some(&universal),
        vec![other.clone()],
        true,
        FileStartup::default(),
    );
    let mut key = |ui: &mut Ui<FileSource>, code| {
        ui.key(KeyEvent::new(code, KeyModifiers::NONE));
        terminal.draw(|frame| ui.render(frame)).unwrap();
    };
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::Goto(FileOffset::new(0x174)));
    let first_slot = BookmarkViewport {
        top: FileOffset::new(0x168),
        column: 0,
    };
    ui.dispatch(Command::Bookmark(BookmarkCommand::Store(first_slot)));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('s'));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.executable().unwrap().selected_slice, Some(1));

    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(FileOffset::new(0x260)));
    let hex_slot = BookmarkViewport {
        top: FileOffset::new(0x250),
        column: 0,
    };
    ui.dispatch(Command::Bookmark(BookmarkCommand::Store(hex_slot)));
    ui.editor
        .start_search(SearchRequest::bytes(b"find".to_vec()).unwrap());
    assert_eq!(
        ui.editor.step_search(1024).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(0x270)))
    );

    let saved_cursor = FileOffset::new(0x290);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::Goto(saved_cursor));
    ui.top = 0x280;
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let saved_page = terminal.backend().buffer().clone();
    let saved_top = ui.top;
    let saved_decoder = ui.editor.decode_context();
    assert_eq!(saved_decoder.mode, Some(DecodeMode::Aarch64));
    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), other);
    assert_eq!(ui.editor.last_search_hit(), None);
    assert_eq!(ui.editor.bookmark_marks()[0], BookmarkMark::Empty);
    files.advance(&mut ui, FileNavigation::NextRecent);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(active_path(&ui), universal);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(ui.editor.cursor(), saved_cursor);
    let executable = ui.editor.executable().unwrap();
    assert_eq!(executable.selected_slice, Some(1));
    assert_eq!(
        executable.file_to_va(saved_cursor).unwrap(),
        VirtualAddress::new(0x2_0000_0090)
    );
    assert_eq!(ui.editor.decode_context(), saved_decoder);
    assert_eq!(ui.top, saved_top);
    for row in 1..24 {
        for column in 0..80 {
            assert_eq!(
                terminal.backend().buffer()[(column, row)],
                saved_page[(column, row)]
            );
        }
    }
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(0x270)));
    assert_eq!(ui.editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        ui.editor.step_search(1024).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(0x2d0)))
    );

    ui.dispatch(Command::Bookmark(BookmarkCommand::Recall));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x174));
    assert_eq!(ui.top, first_slot.top.get());
    assert_eq!(ui.editor.executable().unwrap().selected_slice, Some(0));
    assert_eq!(ui.editor.decode_context().mode, Some(DecodeMode::X86_64));
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Bookmark(BookmarkCommand::Recall));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x260));
    assert_eq!(ui.top, hex_slot.top.get());
    assert_eq!(ui.editor.executable().unwrap().selected_slice, Some(1));
    assert_eq!(fs::read(universal).unwrap(), image);
    assert_eq!(fs::read(other).unwrap(), b"other");
}

#[test]
fn replacement_at_the_same_path_invalidates_the_saved_visit() {
    let root = tempfile::tempdir().unwrap();
    let path = fixture(root.path(), "first.bin", b"-A--A--A");
    let next = fixture(root.path(), "second.bin", b"--------");
    let original = root.path().join("original.bin");
    let mut ui = open(&path, true);
    let mut files = FileSession::new(&ui, Some(&path), vec![next], true, FileStartup::default());
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::SetDisplayBase(DisplayBaseRequest::Add(0x100)));
    assert_eq!(ui.editor.display_base().delta(), 0x100);
    ui.editor
        .start_search(SearchRequest::bytes(vec![b'A']).unwrap());
    ui.editor.step_search(1024).unwrap();
    ui.dispatch(Command::Bookmark(BookmarkCommand::Store(
        BookmarkViewport {
            top: FileOffset::new(0),
            column: 0,
        },
    )));
    files.advance(&mut ui, FileNavigation::NextArgument);
    fs::rename(&path, &original).unwrap();
    fs::write(&path, b"-A--A--A").unwrap();

    files.advance(&mut ui, FileNavigation::NextRecent);
    assert_eq!(active_path(&ui), path);
    assert_eq!(ui.editor.repeat_search(), SearchRepeat::NoQuery);
    assert_eq!(ui.editor.last_search_hit(), None);
    assert_eq!(ui.editor.display_base().delta(), 0);
    assert_eq!(ui.editor.bookmark_marks()[0], BookmarkMark::Empty);
    assert_eq!(fs::read(path).unwrap(), b"-A--A--A");
    assert_eq!(fs::read(original).unwrap(), b"-A--A--A");
}

#[test]
fn alternate_open_preserves_the_list_and_uses_the_checked_open_path() {
    let root = tempfile::tempdir().unwrap();
    let first = fixture(root.path(), "first.bin", b"12345");
    let second = fixture(root.path(), "second.bin", b"67890");
    let alternate = fixture(root.path(), "new file.bin", b"alternate");
    let mut ui = open(&first, true);
    let mut files = FileSession::new(
        &ui,
        Some(&first),
        vec![second.clone()],
        true,
        FileStartup::default(),
    );
    files.advance(&mut ui, FileNavigation::NextArgument);
    files.advance(&mut ui, FileNavigation::PreviousArgument);
    ui.dispatch(Command::Goto(FileOffset::new(3)));
    let current = active_path(&ui).to_path_buf();
    let mut list = List::new(ListKind::Recent, files.visit_index(&second).unwrap());
    let selected = list.selected;
    assert!(matches!(
        list.key(
            &mut files,
            &current,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL)
        ),
        ListAction::Continue
    ));
    assert!(
        matches!(list.key(&mut files, &current, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)), ListAction::OpenAlternate(path) if path == second)
    );
    list.key(
        &mut files,
        &current,
        KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
    );
    assert!(list.alternate.is_none());
    assert_eq!(list.selected, selected);

    assert!(matches!(
        list.key(
            &mut files,
            &current,
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL)
        ),
        ListAction::Continue
    ));
    assert!(list.alternate.is_some());
    list.key(
        &mut files,
        &current,
        KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
    );

    list.key(
        &mut files,
        &current,
        KeyEvent::new(KeyCode::F(4), KeyModifiers::NONE),
    );
    list.key(
        &mut files,
        &current,
        KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE),
    );
    for character in "missing.bin".chars() {
        list.key(
            &mut files,
            &current,
            KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE),
        );
    }
    let ListAction::OpenAlternate(missing) = list.key(
        &mut files,
        &current,
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
    ) else {
        panic!("expected a checked open request");
    };
    assert_eq!(missing, root.path().join("missing.bin"));
    let error = files.open_path(&mut ui, &missing, true, None).unwrap_err();
    list.report_open_error(error);
    assert!(matches!(list.error, Some(ListAlert::MissingFile)));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal
        .draw(|frame| list.render(frame, &files, &current))
        .unwrap();
    let buffer = terminal.backend().buffer();
    let alert: String = (0..80).map(|x| buffer[(x, 12)].symbol()).collect();
    assert!(alert.contains("File not found"));
    assert_eq!(active_path(&ui), first);
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert_eq!(files.argument_index, Some(0));
    assert_eq!(list.selected, selected);
    list.key(
        &mut files,
        &current,
        KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
    );
    assert!(list.alternate.is_some());
    assert!(list.error.is_none());

    list.key(
        &mut files,
        &current,
        KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE),
    );
    list.alternate.as_mut().unwrap().paste(Ok("new file.bin"));
    let ListAction::OpenAlternate(path) = list.key(
        &mut files,
        &current,
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
    ) else {
        panic!("expected an alternate path");
    };
    assert_eq!(path, alternate);
    files.open_path(&mut ui, &path, true, None).unwrap();
    assert_eq!(active_path(&ui), alternate);
    assert!(ui.editor.is_read_only());
    assert_eq!(fs::read(first).unwrap(), b"12345");
}

#[test]
fn reread_adopts_in_place_changes_but_reload_is_required_for_a_replacement() {
    let root = tempfile::tempdir().unwrap();
    let path = fixture(root.path(), "current.bin", b"original");
    let mut ui = open(&path, true);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(FileOffset::new(6)));
    ui.top = 4;
    let mut files = FileSession::new(&ui, Some(&path), vec![], true, FileStartup::default());

    fs::write(&path, b"next").unwrap();
    files.refresh(&mut ui, true);
    let mut bytes = [0; 4];
    ui.editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    assert_eq!(&bytes, b"next");
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert_eq!(ui.top, 3);
    assert!(ui.editor.is_read_only());

    fs::rename(&path, root.path().join("old.bin")).unwrap();
    fs::write(&path, b"replacement").unwrap();
    files.refresh(&mut ui, true);
    assert!(ui.message.contains("replacement file"));
    assert_eq!(ui.editor.document().len(), 4);
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert_eq!(files.argument_index, Some(0));

    files.refresh(&mut ui, false);
    ui.editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    assert_eq!(&bytes, b"repl");
    assert_eq!(ui.editor.document().len(), 11);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert_eq!(files.recent.len(), 1);
    assert_eq!(fs::read(root.path().join("old.bin")).unwrap(), b"next");
    assert_eq!(fs::read(&path).unwrap(), b"replacement");
}

#[test]
fn close_uses_the_previous_active_file_and_retains_current_on_failure() {
    let root = tempfile::tempdir().unwrap();
    let first = fixture(root.path(), "first.bin", b"12345");
    let second = fixture(root.path(), "second.bin", b"67890");
    let mut ui = open(&first, true);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(FileOffset::new(3)));
    let mut files = FileSession::new(
        &ui,
        Some(&first),
        vec![second.clone()],
        true,
        FileStartup::default(),
    );
    files.advance(&mut ui, FileNavigation::NextArgument);
    files.advance(&mut ui, FileNavigation::NextRecent);
    assert_eq!(active_path(&ui), first);
    fs::remove_file(&second).unwrap();
    files.close(&mut ui);
    assert_eq!(active_path(&ui), first);
    assert!(ui.message.contains("Cannot open"));
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert_eq!(files.argument_index, Some(0));
    assert_eq!(files.recent.len(), 2);

    fs::write(&second, b"67890").unwrap();
    files.close(&mut ui);
    assert_eq!(active_path(&ui), second);
    assert_eq!(files.argument_index, Some(1));
    assert_eq!(files.recent.len(), 1);
    files.close(&mut ui);
    assert_eq!(files.recent.len(), 1);
    assert_eq!(fs::read(first).unwrap(), b"12345");
}

#[test]
fn file_lifecycle_shortcuts_protect_the_dirty_transaction_and_pending_digit() {
    let root = tempfile::tempdir().unwrap();
    let path = fixture(root.path(), "pending.bin", b"abcd");
    let mut ui = open(&path, false);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    // Leave needs another visit (FK-08).
    ui.file_choices.other_visit = true;
    let shortcuts = [
        (4, KeyModifiers::ALT, FileNavigation::Reload),
        (4, KeyModifiers::CONTROL, FileNavigation::Reread),
        (10, KeyModifiers::ALT, FileNavigation::Close),
    ];
    for (number, modifiers, navigation) in shortcuts {
        assert_eq!(
            ui.key(KeyEvent::new(KeyCode::F(number), modifiers)),
            UiAction::NavigateFile(navigation)
        );
    }
    ui.dispatch(Command::BeginEdit);
    ui.dispatch(Command::WriteByte(b'X'));
    ui.key(KeyEvent::new(KeyCode::Char('A'), KeyModifiers::NONE));
    for (number, modifiers, _) in shortcuts.into_iter().skip(1) {
        assert_eq!(
            ui.key(KeyEvent::new(KeyCode::F(number), modifiers)),
            UiAction::Continue
        );
        assert!(ui.message.contains("Save with F9 or discard with Esc"));
        assert_eq!(ui.pending_nibble, Some(0xa));
        assert!(ui.editor.is_editing());
        assert!(ui.editor.document().is_dirty());
    }
    let mut bytes = [0; 4];
    ui.editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    assert_eq!(&bytes, b"Xbcd");
    assert_eq!(fs::read(path).unwrap(), b"abcd");
}

#[test]
fn clear_history_keeps_the_current_position_and_command_line_arguments() {
    let root = tempfile::tempdir().unwrap();
    let first = fixture(root.path(), "first.bin", b"12345");
    let second = fixture(root.path(), "second.bin", b"67890");
    let mut ui = open(&first, true);
    let mut files = FileSession::new(
        &ui,
        Some(&first),
        vec![second.clone()],
        true,
        FileStartup::default(),
    );
    files.advance(&mut ui, FileNavigation::NextArgument);
    ui.dispatch(Command::Goto(FileOffset::new(3)));
    files.update(&ui);
    let mut list = List::new(ListKind::Recent, 1);
    list.key(
        &mut files,
        &second,
        KeyEvent::new(KeyCode::F(8), KeyModifiers::CONTROL),
    );
    assert_eq!(list.selected, 0);
    assert_eq!(files.recent.len(), 1);
    assert_eq!(files.recent[0].path, second);
    assert_eq!(files.recent[0].position.offset, FileOffset::new(3));
    assert_eq!(files.arguments.len(), 2);
    assert_eq!(files.argument_index, Some(1));
}

#[test]
fn explicit_startup_applies_on_first_visit_and_failed_open_retains_the_active_file() {
    use crate::startup::InitialPosition;

    let root = tempfile::tempdir().unwrap();
    let first = fixture(root.path(), "first.bin", &[1; 0x20]);
    let short = fixture(root.path(), "short.bin", &[2; 2]);
    let last = fixture(root.path(), "last.bin", &[3; 0x20]);
    let other = fixture(root.path(), "other.bin", &[4; 4]);
    let mut ui = open(&first, true);
    let startup = FileStartup {
        mode: Some(ViewMode::Code),
        position: InitialPosition::Offset("10".into()),
        raw: true,
        ..FileStartup::default()
    };
    startup.apply(&mut ui.editor).unwrap();
    let mut files = FileSession::new(
        &ui,
        Some(&first),
        vec![short.clone(), last.clone()],
        true,
        startup,
    );
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(FileOffset::new(0x15)));

    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(
        (active_path(&ui), files.argument_index),
        (first.as_path(), Some(0))
    );
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x15));
    assert!(ui.message.contains("Cannot open"));
    assert_eq!(files.recent.len(), 1);

    files.advance(&mut ui, FileNavigation::PreviousArgument);
    assert_eq!(
        (active_path(&ui), files.argument_index),
        (last.as_path(), Some(2))
    );
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x10));
    assert!(ui.editor.is_read_only());

    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(
        (active_path(&ui), files.argument_index),
        (first.as_path(), Some(0))
    );
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x15));

    files
        .open_source(&mut ui, FileSource::open(&other).unwrap())
        .unwrap();
    assert_eq!(
        (active_path(&ui), files.argument_index),
        (other.as_path(), None)
    );
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(fs::read(short).unwrap(), [2; 2]);
}

#[test]
fn first_argument_activation_applies_startup_after_a_files_visit() {
    use crate::startup::InitialPosition;

    let root = tempfile::tempdir().unwrap();
    let a = fixture(root.path(), "initial.bin", &[1; 0x20]);
    let b = fixture(root.path(), "argument.bin", &[2; 0x20]);
    let mut ui = open(&a, true);
    let startup = FileStartup {
        mode: Some(ViewMode::Code),
        position: InitialPosition::Offset("10".into()),
        ..FileStartup::default()
    };
    startup.apply(&mut ui.editor).unwrap();
    let mut files = FileSession::new(&ui, Some(&a), vec![b.clone()], true, startup);
    files
        .open_source(&mut ui, FileSource::open(&b).unwrap())
        .unwrap();
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(FileOffset::new(4)));
    files.recent[0].marked = true;

    files.advance(&mut ui, FileNavigation::PreviousArgument);
    assert_eq!(active_path(&ui), a);
    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), b);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x10));
    assert!(files.recent[0].marked);
    assert_eq!(files.recent.len(), 2);

    ui.dispatch(Command::Goto(FileOffset::new(0x18)));
    files.advance(&mut ui, FileNavigation::PreviousArgument);
    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x18));
    assert_eq!(fs::read(b).unwrap(), [2; 0x20]);
}

#[test]
fn legacy_text_argument_activation_reapplies_the_position_and_preserves_history_visits() {
    use crate::startup::InitialPosition;

    let root = tempfile::tempdir().unwrap();
    let source = b"01234567890123456789012345678901234567\r\n".repeat(10);
    let a = fixture(root.path(), "initial.txt", &source);
    let b = fixture(root.path(), "argument.txt", &source);
    let mut ui = open(&a, true);
    let startup = FileStartup {
        mode: Some(ViewMode::Text),
        position: InitialPosition::TextOffset("27".into()),
        legacy_open: true,
        ..FileStartup::default()
    };
    startup.apply(&mut ui.editor).unwrap();
    let area = ratatui::layout::Rect::new(0, 0, 80, 25);
    ui.apply_startup_viewport(&startup, area);
    let mut files = FileSession::new(&ui, Some(&a), vec![b.clone()], true, startup);

    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), b);
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    assert_eq!(ui.editor.cursor(), FileOffset::new(40));
    ui.dispatch(Command::Goto(FileOffset::new(48)));
    files.advance(&mut ui, FileNavigation::PreviousArgument);
    files.select_path(&mut ui, &b, true, None).unwrap();
    assert_eq!(ui.editor.cursor(), FileOffset::new(48));
    files.select_path(&mut ui, &b, true, Some(1)).unwrap();
    assert_eq!(ui.editor.cursor(), FileOffset::new(40));
    ui.dispatch(Command::Goto(FileOffset::new(48)));
    files.advance(&mut ui, FileNavigation::PreviousArgument);
    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(ui.editor.cursor(), FileOffset::new(40));
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(fs::read(b).unwrap(), source);
}

/// #1456: only the first file said why it opened its function descriptor.
#[test]
fn each_argument_that_opens_an_unusable_descriptor_shows_the_reason() {
    use crate::startup::InitialPosition;
    use crate::terminal::tests::descriptor_images::{CODE, DATA, DATA_AT, descriptor, pe};

    let root = tempfile::tempdir().unwrap();
    let good = pe(DATA, &descriptor(CODE + 0x10, false));
    let bad = pe(DATA, &descriptor(DATA, false));
    let a = fixture(root.path(), "good.exe", &good);
    let b = fixture(root.path(), "bad.exe", &bad);
    let mut ui = open(&a, true);
    // `--mode code --entry` and `/Oc=OEP`.
    for legacy_open in [false, true] {
        let startup = FileStartup {
            mode: Some(ViewMode::Code),
            position: InitialPosition::Entry,
            legacy_open,
            ..FileStartup::default()
        };
        startup.apply(&mut ui.editor).unwrap();
        let area = ratatui::layout::Rect::new(0, 0, 80, 25);
        ui.apply_startup_viewport(&startup, area);
        assert_eq!(startup.entry_problem(&ui.editor), None);
        let mut files = FileSession::new(&ui, Some(&a), vec![b.clone()], true, startup);

        files.advance(&mut ui, FileNavigation::NextArgument);
        assert_eq!(active_path(&ui), b);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        assert_eq!(ui.editor.cursor(), FileOffset::new(DATA_AT));
        assert_eq!(ui.top, DATA_AT);
        assert!(ui.show_hex_message);
        assert_eq!(
            ui.message,
            "the function descriptor of the entry point names data"
        );
        files.advance(&mut ui, FileNavigation::PreviousArgument);
        assert_eq!(active_path(&ui), a);
        assert!(!ui.message.contains("descriptor"));
    }
}

#[test]
fn duplicate_argument_activates_the_current_path_only_after_valid_startup() {
    use crate::startup::InitialPosition;

    let root = tempfile::tempdir().unwrap();
    let a = fixture(root.path(), "initial.bin", &[1; 0x20]);
    let b = fixture(root.path(), "short.bin", &[2; 4]);
    let mut ui = open(&a, true);
    let startup = FileStartup {
        mode: Some(ViewMode::Hex),
        position: InitialPosition::Offset("10".into()),
        ..FileStartup::default()
    };
    startup.apply(&mut ui.editor).unwrap();
    let mut files = FileSession::new(&ui, Some(&a), vec![b.clone(), b.clone()], true, startup);
    files
        .open_source(&mut ui, FileSource::open(&b).unwrap())
        .unwrap();
    ui.dispatch(Command::Goto(FileOffset::new(2)));

    files.advance(&mut ui, FileNavigation::NextArgument);
    assert!(ui.message.contains("invalid --offset"));
    assert_eq!(files.argument_index, Some(1));
    assert_eq!(active_path(&ui), b);
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    assert_eq!(ui.editor.cursor(), FileOffset::new(2));
    assert_eq!(fs::read(&b).unwrap(), [2; 4]);

    fs::write(&b, [3; 0x20]).unwrap();
    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(files.argument_index, Some(2));
    assert_eq!(active_path(&ui), b);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x10));
    ui.dispatch(Command::Goto(FileOffset::new(0x18)));
    files.advance(&mut ui, FileNavigation::PreviousArgument);
    assert_eq!(files.argument_index, Some(1));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x18));
    assert_eq!(fs::read(b).unwrap(), [3; 0x20]);
}

#[test]
fn file_switch_keeps_the_startup_layout_and_the_temporary_hex_row_limit() {
    let root = tempfile::tempdir().unwrap();
    let a = fixture(root.path(), "a.bin", b"first");
    let b = fixture(root.path(), "b.bin", b"second");
    for wide in [false, true] {
        let mut ui = open(&a, true);
        ui.profile_layout.wide = wide;
        ui.hex_rows.wide = !wide;
        let mut files =
            FileSession::new(&ui, Some(&a), vec![b.clone()], true, FileStartup::default());
        files.advance(&mut ui, FileNavigation::NextArgument);
        assert_eq!(active_path(&ui), b);
        assert_eq!(ui.profile_layout.wide, wide);
        assert_eq!(ui.hex_rows.wide, !wide);

        files.advance(&mut ui, FileNavigation::NextRecent);
        assert_eq!(active_path(&ui), a);
        assert_eq!(ui.profile_layout.wide, wide);
        assert_eq!(ui.hex_rows.wide, !wide);
    }
}

#[test]
fn tab_preserves_history_order_and_restores_the_document_position() {
    let root = tempfile::tempdir().unwrap();
    let a = fixture(root.path(), "a.bin", &[1; 0x300]);
    let b = fixture(root.path(), "b.bin", &[2; 0x300]);
    let c = fixture(root.path(), "c.bin", &[3; 0x300]);
    let mut ui = open(&a, true);
    for code in [KeyCode::F(8), KeyCode::End, KeyCode::F(6), KeyCode::Enter] {
        ui.key(KeyEvent::new(code, KeyModifiers::NONE));
    }
    let selected_encoding = ui.text.encoding.selection();
    assert_ne!(selected_encoding, EncodingSelection::default());
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(FileOffset::new(0x221)));
    ui.top = 0x200;
    let mut files = FileSession::new(
        &ui,
        Some(&a),
        vec![b.clone(), c.clone()],
        true,
        FileStartup::default(),
    );

    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), b);
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    assert_eq!(ui.editor.cursor().get(), 0);
    assert_eq!(ui.text.encoding.selection(), EncodingSelection::default());
    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), c);
    assert!(ui.editor.is_read_only());

    files.advance(&mut ui, FileNavigation::NextRecent);
    assert_eq!(active_path(&ui), b);
    files.advance(&mut ui, FileNavigation::NextRecent);
    assert_eq!(active_path(&ui), a);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor().get(), 0x221);
    assert_eq!(ui.top, 0x200);
    assert_eq!(ui.text.encoding.selection(), selected_encoding);
    assert_eq!(
        files
            .recent
            .iter()
            .map(|entry| entry.path.as_path())
            .collect::<Vec<_>>(),
        [c.as_path(), b.as_path(), a.as_path()]
    );
    let mut bytes = [0];
    ui.editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    assert_eq!(bytes, [1]);
    files.advance(&mut ui, FileNavigation::NextRecent);
    assert_eq!(active_path(&ui), c);
}

#[test]
fn revisiting_hex_preserves_a_shifted_view_and_a_still_valid_eof() {
    let root = tempfile::tempdir().unwrap();
    let a = fixture(root.path(), "a.bin", &[0xA1; 0x80]);
    let b = fixture(root.path(), "b.bin", b"other");
    let mut ui = open(&a, true);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    ui.key(KeyEvent::new(KeyCode::Right, KeyModifiers::CONTROL));
    ui.dispatch(Command::GotoHexEof);
    ui.dispatch(Command::SetDisplayBase(DisplayBaseRequest::Add(0x100)));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(ui.top, 1);
    let mut files = FileSession::new(&ui, Some(&a), vec![b], true, FileStartup::default());

    files.advance(&mut ui, FileNavigation::NextArgument);
    files.advance(&mut ui, FileNavigation::NextRecent);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(active_path(&ui), a);
    assert_eq!(ui.top, 1);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x80));
    assert_eq!(ui.editor.display_base().delta(), 0x100);

    fs::write(&a, [0xB2; 0x7f]).unwrap();
    files.refresh(&mut ui, true);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(ui.top, 1);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x7e));
    assert_eq!(fs::read(a).unwrap(), [0xB2; 0x7f]);
}

#[test]
fn revisiting_text_preserves_the_presentation_and_eof() {
    let root = tempfile::tempdir().unwrap();
    let original = b"01\t456789\r\nsecond row of text";
    let a = fixture(root.path(), "a.txt", original);
    let b = fixture(root.path(), "b.txt", b"other");
    let mut ui = open(&a, true);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    ui.toggle_text_tabs();
    ui.open_text_line_feed();
    ui.key(KeyEvent::new(KeyCode::F(4), KeyModifiers::NONE));
    ui.key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
    ui.key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let row = terminal.backend().buffer().content[81..160].to_vec();
    assert!(row.iter().any(|cell| cell.symbol() == "s"));
    assert_eq!(ui.text.horizontal(), Some(2));
    let mut files = FileSession::new(&ui, Some(&a), vec![b], true, FileStartup::default());

    files.advance(&mut ui, FileNavigation::NextArgument);
    files.advance(&mut ui, FileNavigation::NextRecent);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(active_path(&ui), a);
    assert_eq!(ui.text.horizontal(), Some(2));
    assert_eq!(terminal.backend().buffer().content[81..160], row);

    ui.toggle_text_wrap();
    ui.dispatch(Command::GotoTextEof);
    files.advance(&mut ui, FileNavigation::NextArgument);
    files.advance(&mut ui, FileNavigation::NextRecent);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(ui.editor.cursor(), FileOffset::new(original.len() as u64));
    assert_eq!(ui.text.horizontal(), None);
    assert_eq!(fs::read(a).unwrap(), original);
}

#[test]
fn h25_reopening_uses_the_native_path_and_only_escapes_its_display_label() {
    use std::ffi::OsString;

    let root = tempfile::tempdir().unwrap();
    let other = fixture(root.path(), "other.bin", b"second");
    let cases = [
        (OsString::from("ширина-界.bin"), "ширина-界.bin"),
        #[cfg(unix)]
        (OsString::from("test-\u{1b}.bin"), r"test-\x1B.bin"),
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use std::os::unix::ffi::OsStringExt;
            (
                OsString::from_vec(b"test-\xff.bin".to_vec()),
                r"test-\xFF.bin",
            )
        },
    ];
    for (name, label) in cases {
        let path = root.path().join(name);
        let source = b"abc\x80Z";
        fs::write(&path, source).unwrap();
        let before = fs::metadata(&path).unwrap().modified().unwrap();
        let mut ui = open(&path, true);
        let mut files = FileSession::new(
            &ui,
            Some(&path),
            vec![other.clone()],
            true,
            FileStartup::default(),
        );
        ui.dispatch(Command::SetMode(ViewMode::Text));
        assert_eq!(ui.short_label, label);
        ui.dispatch(Command::Goto(FileOffset::new(3)));
        files.advance(&mut ui, FileNavigation::NextArgument);
        assert_eq!(active_path(&ui), other);
        files.advance(&mut ui, FileNavigation::NextRecent);
        assert_eq!(active_path(&ui), path);
        assert_eq!(ui.short_label, label);
        assert_eq!(ui.editor.mode(), ViewMode::Text);
        assert_eq!(ui.editor.cursor().get(), 3);
        assert!(!ui.editor.document().is_dirty());
        assert_eq!(fs::read(&path).unwrap(), source);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before);
    }
}

#[test]
fn reopening_the_active_file_from_files_refreshes_the_source() {
    let root = tempfile::tempdir().unwrap();
    let path = fixture(root.path(), "active.bin", &[1, 2]);
    let replacement = fixture(root.path(), "replacement.bin", &[3, 4, 5]);
    let mut ui = open(&path, false);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(FileOffset::new(1)));
    let mut files = FileSession::new(&ui, Some(&path), vec![], false, FileStartup::default());

    fs::rename(replacement, &path).unwrap();
    files
        .open_source(&mut ui, FileSource::open(&path).unwrap())
        .unwrap();

    let mut data = [0; 3];
    ui.editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut data)
        .unwrap();
    assert_eq!(data, [3, 4, 5]);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor().get(), 1);
    assert_eq!(files.recent.len(), 1);
}

#[test]
fn reopening_plain_arguments_starts_text_at_zero_but_history_restores_the_visit() {
    let root = tempfile::tempdir().unwrap();
    let a = fixture(root.path(), "a.bin", b"first file");
    let b = fixture(root.path(), "b.bin", b"second file");
    let before = fs::metadata(&a).unwrap().modified().unwrap();
    let mut ui = open(&a, true);
    let mut files = FileSession::new(
        &ui,
        Some(&a),
        vec![b.clone(), a.clone()],
        true,
        FileStartup::default(),
    );

    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(FileOffset::new(4)));
    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), b);
    files.advance(&mut ui, FileNavigation::NextRecent);
    assert_eq!(active_path(&ui), a);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));

    files.advance(&mut ui, FileNavigation::PreviousArgument);
    assert_eq!(active_path(&ui), a);
    assert_eq!(files.argument_index, Some(2));
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));

    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(FileOffset::new(5)));
    files.select_path(&mut ui, &a, true, Some(0)).unwrap();
    assert_eq!(files.argument_index, Some(0));
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(fs::read(&a).unwrap(), b"first file");
    assert_eq!(fs::metadata(&a).unwrap().modified().unwrap(), before);
}

#[test]
fn opening_a_file_after_source_replacement_cannot_drop_pending_edits() {
    let root = tempfile::tempdir().unwrap();
    let a = fixture(root.path(), "a.bin", &[0x11, 0x22]);
    let b = fixture(root.path(), "b.bin", b"other");
    let original = root.path().join("original.bin");
    let original_mtime = fs::metadata(&a).unwrap().modified().unwrap();
    let other_mtime = fs::metadata(&b).unwrap().modified().unwrap();
    let mut ui = open(&a, false);
    let mut files = FileSession::new(
        &ui,
        Some(&a),
        vec![b.clone()],
        false,
        FileStartup::default(),
    );
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.key(KeyEvent::new(KeyCode::F(3), KeyModifiers::NONE));
    for digit in ['A', 'B', 'C'] {
        ui.key(KeyEvent::new(KeyCode::Char(digit), KeyModifiers::NONE));
    }
    assert_eq!(ui.pending_nibble, Some(0xc));
    let generation = ui.editor.document().generation();

    fs::rename(&a, &original).unwrap();
    fs::write(&a, b"replacement").unwrap();
    let replacement_mtime = fs::metadata(&a).unwrap().modified().unwrap();

    assert!(files.open_path(&mut ui, &b, true, Some(1)).is_err());
    assert!(
        files
            .open_source(&mut ui, FileSource::open(&b).unwrap())
            .is_err()
    );
    files.refresh(&mut ui, true);
    assert!(ui.message.contains("replacement file"));
    files.refresh(&mut ui, false);
    assert!(ui.message.contains("Save or discard"));
    assert_eq!(active_path(&ui), a);
    assert_eq!(files.argument_index, Some(0));
    assert_eq!(files.recent.len(), 1);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert_eq!(ui.pending_nibble, Some(0xc));
    assert_eq!(ui.editor.document().generation(), generation);
    assert!(ui.editor.is_editing());
    assert!(ui.editor.document().is_dirty());

    let patches = ui.editor.document().patches().unwrap();
    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0].offset, FileOffset::new(0));
    assert_eq!(patches[0].bytes, [0xab]);
    ui.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(!ui.editor.is_editing());
    assert_eq!(ui.pending_nibble, None);
    assert!(ui.editor.document().patches().unwrap().is_empty());
    assert_eq!(fs::read(&original).unwrap(), [0x11, 0x22]);
    assert_eq!(
        fs::metadata(original).unwrap().modified().unwrap(),
        original_mtime
    );
    assert_eq!(fs::read(&a).unwrap(), b"replacement");
    assert_eq!(
        fs::metadata(a).unwrap().modified().unwrap(),
        replacement_mtime
    );
    assert_eq!(fs::read(&b).unwrap(), b"other");
    assert_eq!(fs::metadata(b).unwrap().modified().unwrap(), other_mtime);
}

#[test]
fn argument_navigation_wraps_and_counts_duplicate_slots_independently() {
    let root = tempfile::tempdir().unwrap();
    let a = fixture(root.path(), "a.bin", &[1]);
    let b = fixture(root.path(), "b.bin", &[2]);
    let mut ui = open(&a, false);
    let mut files = FileSession::new(
        &ui,
        Some(&a),
        vec![b.clone(), a.clone()],
        false,
        FileStartup::default(),
    );

    for (navigation, path, index) in [
        (FileNavigation::PreviousArgument, &a, 2),
        (FileNavigation::NextArgument, &a, 0),
        (FileNavigation::NextArgument, &b, 1),
        (FileNavigation::NextArgument, &a, 2),
        (FileNavigation::PreviousArgument, &b, 1),
    ] {
        files.advance(&mut ui, navigation);
        assert_eq!(active_path(&ui), path);
        assert_eq!(files.argument_index, Some(index));
    }

    fs::remove_file(&a).unwrap();
    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), b);
    assert_eq!(files.argument_index, Some(1));
    assert!(ui.message.contains("Cannot open"));

    let mut arguments = List::new(ListKind::Arguments, 0);
    assert!(matches!(
        arguments.key(
            &mut files,
            &b,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)
        ),
        ListAction::Close
    ));
    assert_eq!(active_path(&ui), b);
    assert_eq!(files.argument_index, Some(0));
    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), b);
    assert_eq!(files.argument_index, Some(1));
}

#[test]
fn mark_filters_tab_and_deleting_history_leaves_files_untouched() {
    let root = tempfile::tempdir().unwrap();
    let a = fixture(root.path(), "a.bin", &[1]);
    let b = fixture(root.path(), "b.bin", &[2]);
    let mut ui = open(&a, false);
    let mut files = FileSession::new(
        &ui,
        Some(&a),
        vec![b.clone()],
        false,
        FileStartup::default(),
    );
    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), b);

    let mut list = List::new(ListKind::Recent, 1);
    list.key(
        &mut files,
        &b,
        KeyEvent::new(KeyCode::F(5), KeyModifiers::NONE),
    );
    assert!(files.recent[1].marked);
    files.advance(&mut ui, FileNavigation::NextRecent);
    assert_eq!(active_path(&ui), a);
    files.advance(&mut ui, FileNavigation::NextRecent);
    assert_eq!(active_path(&ui), a);

    list.key(
        &mut files,
        &a,
        KeyEvent::new(KeyCode::F(8), KeyModifiers::NONE),
    );
    assert_eq!(files.recent.len(), 2);
    list.selected = 0;
    list.key(
        &mut files,
        &a,
        KeyEvent::new(KeyCode::F(8), KeyModifiers::NONE),
    );
    assert_eq!(files.recent.len(), 1);
    assert_eq!(fs::read(b).unwrap(), [2]);
}

#[test]
fn history_help_preserves_protected_entries_and_runs_modified_commands() {
    let root = tempfile::tempdir().unwrap();
    let file = fixture(root.path(), "first.bin", b"first file");
    let other = fixture(root.path(), "second.bin", b"second file");
    let mut ui = open(&file, false);
    let mut files = FileSession::new(
        &ui,
        Some(&file),
        vec![other.clone()],
        false,
        FileStartup::default(),
    );
    files.advance(&mut ui, FileNavigation::NextArgument);
    let mut list = List::new(ListKind::Recent, 0);
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);

    list.key(&mut files, &other, key(KeyCode::F(1)));
    list.key(&mut files, &other, key(KeyCode::Down));
    list.key(&mut files, &other, key(KeyCode::Down));
    list.key(&mut files, &other, key(KeyCode::Down));
    assert!(matches!(
        list.key(&mut files, &other, key(KeyCode::Char(' '))),
        ListAction::Continue
    ));
    assert!(list.help.is_some());
    assert_eq!(files.recent.len(), 2);

    list.key(&mut files, &other, key(KeyCode::Down));
    list.key(&mut files, &other, key(KeyCode::Down));
    list.key(&mut files, &other, key(KeyCode::Char(' ')));
    assert!(list.help.is_none());
    assert!(files.recent.iter().all(|entry| entry.marked));

    list.key(
        &mut files,
        &other,
        KeyEvent::new(KeyCode::F(5), KeyModifiers::ALT),
    );
    assert!(files.recent.iter().all(|entry| !entry.marked));
    assert_eq!(list.selected, 0);
    assert_eq!(fs::read(file).unwrap(), b"first file");
    assert_eq!(fs::read(other).unwrap(), b"second file");
}

#[test]
fn history_and_arguments_have_their_own_reference_geometry() {
    let root = tempfile::tempdir().unwrap();
    let file = fixture(root.path(), "a.bin", &[1]);
    let ui = open(&file, false);
    let mut files = FileSession::new(
        &ui,
        Some(Path::new("a.bin")),
        vec!["b.bin".into()],
        false,
        FileStartup::default(),
    );
    files.full_paths = false;
    let mut history = List::new(ListKind::Recent, 0);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal
        .draw(|frame| {
            frame.render_widget(
                Paragraph::new("A").style(Style::new().fg(Color::LightCyan).bg(Color::Blue)),
                Rect::new(76, 5, 1, 1),
            );
            history.render(frame, &files, &file);
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(6, 3)].symbol(), "╔");
    assert_eq!(buffer[(73, 21)].symbol(), "╝");
    assert_eq!(buffer[(8, 4)].bg, Color::Black);
    // HIEW 8.63 dims the document glyphs under the History shadow (#920).
    assert_eq!(buffer[(76, 5)].symbol(), "A");
    assert_eq!(buffer[(76, 5)].fg, Color::Cyan);
    assert_eq!(buffer[(76, 5)].bg, Color::Black);
    let row_text = |buffer: &ratatui::buffer::Buffer, y| {
        (0..80).map(|x| buffer[(x, y)].symbol()).collect::<String>()
    };
    assert!(row_text(buffer, 3).contains("═ Mode  Offset ═"));
    assert!(row_text(buffer, 4).contains(" Text│00000000│a.bin"));
    assert!(row_text(buffer, 24).contains("4AltPth"));
    assert!(row_text(buffer, 24).contains("8Delete 9Files"));

    let mut arguments = List::new(ListKind::Arguments, 0);
    terminal
        .draw(|frame| arguments.render(frame, &files, &file))
        .unwrap();
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(32, 3)].symbol(), "╔");
    assert_eq!(buffer[(47, 21)].symbol(), "╝");
    assert_eq!(buffer[(34, 4)].bg, Color::Black);
    assert!(row_text(buffer, 4).contains("║ a.bin"));
    assert!(row_text(buffer, 21).contains("2 files"));
    assert!(!row_text(buffer, 24).contains("Help"));

    history.key(
        &mut files,
        &file,
        KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE),
    );
    terminal
        .draw(|frame| history.render(frame, &files, &file))
        .unwrap();
    let buffer = terminal.backend().buffer();
    assert!(row_text(buffer, 8).contains("[HistoryFiles]"));
    assert!(row_text(buffer, 10).contains("AltPth"));
    assert!(row_text(buffer, 10).contains("Ctrl-Enter"));
    assert_eq!(buffer[(8, 9)].bg, Color::Black);
}

#[test]
fn a_history_row_that_does_not_fit_ends_with_an_arrow() {
    // HIEW 8.63 (#920) cuts a long History path and puts an arrow in the last
    // cell of the row, one column before the frame.
    let root = tempfile::tempdir().unwrap();
    let long = format!("{}.bin", "n".repeat(80));
    for (name, cut) in [(long.as_str(), true), ("a.bin", false)] {
        let file = fixture(root.path(), name, &[1]);
        let ui = open(&file, false);
        let mut files = FileSession::new(
            &ui,
            Some(Path::new(name)),
            vec![],
            false,
            FileStartup::default(),
        );
        files.full_paths = false;
        let mut history = List::new(ListKind::Recent, 0);
        for (width, height, last) in [(80, 25, 71), (100, 35, 91)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|frame| history.render(frame, &files, &file))
                .unwrap();
            let buffer = terminal.backend().buffer();
            let row = (0..width)
                .map(|x| buffer[(x, 4)].symbol())
                .collect::<String>();
            assert_eq!(row.contains('→'), cut, "{name} {width}x{height}: {row}");
            if cut {
                assert_eq!(buffer[(last, 4)].symbol(), "→", "{width}x{height}");
                assert_eq!(buffer[(last - 1, 4)].symbol(), "n", "{width}x{height}");
                assert_eq!(buffer[(last + 1, 4)].symbol(), " ", "{width}x{height}");
                assert_eq!(buffer[(last + 2, 4)].symbol(), "║", "{width}x{height}");
            }
        }
    }
}

#[test]
fn file_navigation_keys_are_contextual() {
    let root = tempfile::tempdir().unwrap();
    let file = fixture(root.path(), "a.bin", &[1]);
    let mut ui = open(&file, false);
    // FilArg, PrvFil and NxtFil need another command-line file (FK-06, FK-08).
    ui.file_choices.other_argument = true;
    for (key, modifiers, operation) in [
        (KeyCode::Tab, KeyModifiers::NONE, FileNavigation::NextRecent),
        (
            KeyCode::Backspace,
            KeyModifiers::CONTROL,
            FileNavigation::History,
        ),
        (
            KeyCode::Char('h'),
            KeyModifiers::CONTROL,
            FileNavigation::History,
        ),
        (
            KeyCode::F(9),
            KeyModifiers::CONTROL,
            FileNavigation::Arguments,
        ),
        (
            KeyCode::F(11),
            KeyModifiers::CONTROL,
            FileNavigation::PreviousArgument,
        ),
        (
            KeyCode::F(12),
            KeyModifiers::CONTROL,
            FileNavigation::NextArgument,
        ),
    ] {
        assert_eq!(
            ui.key(KeyEvent::new(key, modifiers)),
            UiAction::NavigateFile(operation)
        );
    }
    ui.dispatch(Command::BeginEdit);
    assert_eq!(
        ui.key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
        UiAction::Continue
    );
    assert!(ui.editor.is_editing());
}

#[test]
fn mouse_arguments_close_preserves_selection_and_history_mouse_open_uses_the_list() {
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::*};

    let root = tempfile::tempdir().unwrap();
    let a = fixture(root.path(), "a.bin", b"first");
    let b = fixture(root.path(), "b.bin", b"second");
    let mut ui = open(&a, false);
    let mut files = FileSession::new(
        &ui,
        Some(&a),
        vec![b.clone()],
        false,
        FileStartup::default(),
    );
    files.full_paths = false;
    let mut args = List::new(ListKind::Arguments, 0);
    let width = 160;
    let mut terminal = Terminal::new(TestBackend::new(width, 25)).unwrap();
    terminal
        .draw(|frame| args.render(frame, &files, &a))
        .unwrap();

    let find = |terminal: &Terminal<TestBackend>, text: &str| {
        terminal
            .backend()
            .buffer()
            .content
            .chunks(usize::from(width))
            .enumerate()
            .find_map(|(y, cells)| {
                let row: String = cells.iter().map(|cell| cell.symbol()).collect();
                row.find(text)
                    .map(|n| (row[..n].chars().count() as u16, y as u16))
            })
            .unwrap_or_else(|| panic!("missing {text:?} in the list"))
    };
    let event = |kind, (column, row)| MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };
    let now = Instant::now();
    let second = find(&terminal, "b.bin");
    let close = find(&terminal, "[x]");
    assert!(matches!(
        args.mouse(&mut files, &a, event(Down(Left), second), now),
        Some(ListAction::Continue)
    ));
    assert!(
        args.mouse(&mut files, &a, event(Up(Left), second), now)
            .is_none()
    );
    assert!(
        args.mouse(&mut files, &a, event(Down(Left), close), now)
            .is_none()
    );
    assert!(matches!(
        args.mouse(&mut files, &a, event(Up(Left), close), now),
        Some(ListAction::Close)
    ));
    assert_eq!(files.argument_index, Some(1));
    assert_eq!(active_path(&ui), a);

    files
        .open_source(&mut ui, FileSource::open(&b).unwrap())
        .unwrap();
    let mut history = List::new(ListKind::Recent, 0);
    terminal
        .draw(|frame| history.render(frame, &files, &b))
        .unwrap();
    let previous = find(&terminal, "a.bin");
    for completed in [false, true] {
        assert!(matches!(
            history.mouse(&mut files, &b, event(Down(Left), previous), now),
            Some(ListAction::Continue)
        ));
        let selection = history.mouse(&mut files, &b, event(Up(Left), previous), now);
        if completed {
            assert!(matches!(selection, Some(ListAction::Open(1))));
        } else {
            assert!(selection.is_none());
        }
    }
    assert_eq!(files.row_path(ListKind::Recent, 1), a);
}

pub(in crate::terminal) fn record_inventory(output: &mut String) {
    use crate::terminal::tests::dialog_inventory::{
        help_binding_index, observe_frame, record_modified_help, resize, select_help_binding,
    };

    let root = tempfile::tempdir().unwrap();
    let first = fixture(root.path(), "first.bin", b"first");
    let second = fixture(root.path(), "second.bin", b"second");
    let mut ui = open(&first, true);
    let mut files = FileSession::new(
        &ui,
        Some(&first),
        vec![second.clone()],
        true,
        FileStartup::default(),
    );
    let plain = |code| KeyEvent::new(code, KeyModifiers::NONE);
    let help = KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL);
    let clear = KeyEvent::new(KeyCode::F(8), KeyModifiers::CONTROL);
    let mut history = List::new(ListKind::Recent, 0);
    history.key(&mut files, &first, help);
    let context = "File History Help shortcuts with one visit";
    resize::check(context, |frame| {
        ui.render(frame);
        history.render(frame, &files, &first);
    });
    let active = history.help.as_ref().unwrap();
    record_modified_help(output, context, "H15", active);
    let index = help_binding_index(active, clear);
    select_help_binding(index, |code| {
        history.key(&mut files, &first, plain(code));
    });
    assert!(
        history.help.is_some(),
        "clearing an empty History must stay unavailable"
    );
    assert_eq!(files.recent.len(), 1);

    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), second);
    let current_index = files.visit_index(&second).unwrap();
    let mut history = List::new(ListKind::Recent, current_index);

    observe_frame(
        output,
        "File History on the current file",
        "H15",
        1,
        |frame| {
            ui.render(frame);
            history.render(frame, &files, &second);
        },
    );
    history.key(&mut files, &second, help);
    let context = "File History Help shortcuts with two visits";
    resize::check(context, |frame| {
        ui.render(frame);
        history.render(frame, &files, &second);
    });
    let active = history.help.as_ref().unwrap();
    record_modified_help(output, context, "H15", active);
    let mark_all = KeyEvent::new(KeyCode::F(5), KeyModifiers::CONTROL);
    let index = help_binding_index(active, mark_all);
    select_help_binding(index, |code| {
        history.key(&mut files, &second, plain(code));
    });
    assert!(files.recent.iter().all(|entry| entry.marked));
    history.key(
        &mut files,
        &second,
        KeyEvent::new(KeyCode::F(5), KeyModifiers::ALT),
    );
    assert!(files.recent.iter().all(|entry| !entry.marked));

    let other_row = if current_index == 0 {
        KeyCode::Down
    } else {
        KeyCode::Up
    };
    history.key(
        &mut files,
        &second,
        KeyEvent::new(other_row, KeyModifiers::NONE),
    );
    assert_eq!(files.row_path(ListKind::Recent, history.selected), first);
    observe_frame(output, "File History on another file", "H15", 1, |frame| {
        ui.render(frame);
        history.render(frame, &files, &second);
    });

    history.key(
        &mut files,
        &second,
        KeyEvent::new(KeyCode::F(4), KeyModifiers::NONE),
    );
    assert!(history.alternate.is_some());
    observe_frame(output, "Open alternate path", "H10, H15", 1, |frame| {
        ui.render(frame);
        history.render(frame, &files, &second);
    });

    let mut arguments = List::new(ListKind::Arguments, current_index);
    assert!(
        observe_frame(output, "Argument file list", "H15", 0, |frame| {
            ui.render(frame);
            arguments.render(frame, &files, &second);
        })
        .contains("2 files")
    );
}

fn history_bar(
    list: &mut List,
    files: &FileSession,
    current: &Path,
    width: u16,
    height: u16,
) -> (String, String) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| list.render(frame, files, current))
        .unwrap();
    crate::terminal::file_picker::bar_row(terminal.backend().buffer(), height - 1, width)
}

/// FK-35: the Ctrl and Alt layers of HIEW 8.63's History bar, measured at
/// 80x25 and 100x35. DelAll acts only when another file is listed, and a
/// list opened with Ctrl still held shows the Ctrl layer at once.
#[test]
fn fk_35_held_ctrl_and_alt_show_hiew_history_layers_at_80x25_and_100x35() {
    use crate::terminal::file_picker::bar_slots;

    let root = tempfile::tempdir().unwrap();
    let first = fixture(root.path(), "first.bin", b"first");
    let second = fixture(root.path(), "second.bin", b"second");
    let mut ui = open(&first, true);
    let mut files = FileSession::new(
        &ui,
        Some(&first),
        vec![second.clone()],
        true,
        FileStartup::default(),
    );
    let ctrl = " 1       2       3       4       5MrkAll 6       7       8DelAll 9      10      ";
    let alt = " 1       2       3       4       5UnMark 6       7       8       9      10      ";
    let one_visit = "0-1:07 2-7:37 8-9:07 10-15:37 16-17:07 18-23:37 24-25:07 26-31:37 32-33:07 \
        34-39:30 40-41:07 42-47:37 48-49:07 50-55:37 56-57:07 58-63:37 64-65:07 66-71:37 \
        72-73:07 74-79:37";
    let two_visits = one_visit.replace("58-63:37", "58-63:30");
    let wide = |text: &str, runs: &str| {
        let mut slots = bar_slots(text, runs);
        slots.extend([("".into(), "37".into()), ("".into(), "37".into())]);
        slots
    };

    let mut held = HeldModifiers::default();
    held.hold(KeyModifiers::CONTROL);
    let mut list = List::new(ListKind::Recent, 0);
    list.held = held;
    assert_eq!(
        history_bar(&mut list, &files, &first, 80, 25),
        (ctrl.into(), one_visit.into())
    );
    let (text, runs) = history_bar(&mut list, &files, &first, 100, 35);
    assert_eq!(bar_slots(&text, &runs), wide(ctrl, one_visit));

    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(
        history_bar(&mut list, &files, &second, 80, 25),
        (ctrl.into(), two_visits.clone())
    );
    let (text, runs) = history_bar(&mut list, &files, &second, 100, 35);
    assert_eq!(bar_slots(&text, &runs), wide(ctrl, &two_visits));

    list.held.hold(KeyModifiers::ALT);
    let alt_runs = "0-1:07 2-7:37 8-9:07 10-15:37 16-17:07 18-23:37 24-25:07 26-31:37 32-33:07 \
        34-39:30 40-41:07 42-47:37 48-49:07 50-55:37 56-57:07 58-63:37 64-65:07 66-71:37 \
        72-73:07 74-79:37";
    assert_eq!(
        history_bar(&mut list, &files, &second, 80, 25),
        (alt.into(), alt_runs.into())
    );
    let (text, runs) = history_bar(&mut list, &files, &second, 100, 35);
    assert_eq!(bar_slots(&text, &runs), wide(alt, alt_runs));

    list.held.hold(KeyModifiers::NONE);
    let (plain, _) = history_bar(&mut list, &files, &second, 80, 25);
    assert_eq!(
        plain,
        " 1Help   2Path   3       4AltPth 5Mark   6       7       8Delete 9Files 10      "
    );
}

/// #920: in History HIEW 8.63 shows the Ctrl layer while Ctrl+Shift is
/// held and the Alt layer for Alt+Shift, and its Ctrl+Alt panel at 8,9 62x10
/// on 80x25 and 13,19 on 100x35. Hiewbie draws its own information panel.
#[test]
fn held_pairs_and_the_panel_follow_hiew_in_history() {
    let root = tempfile::tempdir().unwrap();
    let first = fixture(root.path(), "first.bin", b"first");
    let mut ui = open(&first, true);
    let files = FileSession::new(&ui, Some(&first), Vec::new(), true, FileStartup::default());
    let ctrl = " 1       2       3       4       5MrkAll 6       7       8DelAll 9      10      ";
    let alt = " 1       2       3       4       5UnMark 6       7       8       9      10      ";
    let mut list = List::new(ListKind::Recent, 0);
    list.held.hold(KeyModifiers::CONTROL | KeyModifiers::SHIFT);
    assert_eq!(history_bar(&mut list, &files, &first, 80, 25).0, ctrl);
    list.held.hold(KeyModifiers::ALT | KeyModifiers::SHIFT);
    assert_eq!(history_bar(&mut list, &files, &first, 80, 25).0, alt);

    let title = concat!(" hiewbie ", env!("CARGO_PKG_VERSION"), " ");
    for (width, height, top, left) in [(80, 25, 8, 9), (100, 35, 13, 19)] {
        for (held, shown) in [
            (KeyModifiers::CONTROL | KeyModifiers::ALT, true),
            (KeyModifiers::ALT, false),
        ] {
            list.held.hold(held);
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|frame| list.render_over(frame, &mut ui, &files, &first))
                .unwrap();
            let cells = terminal.backend().buffer();
            let row =
                |y: u16| -> String { (left..left + 62).map(|x| cells[(x, y)].symbol()).collect() };
            let top_row = row(top);
            assert_eq!(top_row.contains(title), shown, "{top_row}");
            if shown {
                assert!(top_row.starts_with('╔') && top_row.ends_with('╗'));
                let bottom = row(top + 9);
                assert!(bottom.starts_with('╚') && bottom.ends_with('╝'), "{bottom}");
            }
        }
    }
}

/// FK-58: after Ctrl+F4 ReRead and Alt+F4 ReLoad HIEW 8.63 keeps the held
/// Ctrl or Alt layer on the bar until the key is released. Reopening the
/// file keeps the held state, and the release restores the plain bar.
#[test]
fn fk_58_reread_and_reload_keep_the_held_layer_until_release() {
    let root = tempfile::tempdir().unwrap();
    let first = fixture(root.path(), "first.bin", b"first");
    let mut ui = open(&first, true);
    let mut files = FileSession::new(&ui, Some(&first), Vec::new(), true, FileStartup::default());
    let bar = |ui: &mut Ui<FileSource>| -> String {
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let cells = terminal.backend().buffer();
        (0..80).map(|x| cells[(x, 24)].symbol()).collect()
    };
    let plain = bar(&mut ui);
    for (modifiers, navigation, label) in [
        (KeyModifiers::CONTROL, FileNavigation::Reread, "4ReRead"),
        (KeyModifiers::ALT, FileNavigation::Reload, "4ReLoad"),
    ] {
        ui.update_held_modifiers(modifiers, true);
        assert!(bar(&mut ui).contains(label));
        let action = ui.key(KeyEvent::new(KeyCode::F(4), modifiers));
        assert_eq!(action, UiAction::NavigateFile(navigation));
        files.refresh(&mut ui, navigation == FileNavigation::Reread);
        assert_eq!(ui.held_function_layer(), modifiers, "{label}");
        assert!(bar(&mut ui).contains(label), "{label}: {}", bar(&mut ui));
        ui.update_held_modifiers(KeyModifiers::NONE, false);
        assert_eq!(bar(&mut ui), plain, "{label}");
    }
}

/// FK-35: Ctrl+F5 marks every file and Alt+F5 removes the marks. Ctrl+F8
/// asks nothing and deletes every entry but the current file, which keeps
/// its mark, as in HIEW. The saved History and the files follow.
#[test]
fn fk_35_delall_keeps_only_the_current_file_and_its_mark() {
    let root = tempfile::tempdir().unwrap();
    let a = fixture(root.path(), "a.bin", b"aaaa");
    let b = fixture(root.path(), "b.bin", b"bbbb");
    let c = fixture(root.path(), "c.bin", b"cccc");
    let state = root.path().join("state").join("visits.json");
    let mut ui = open(&a, true);
    let mut files = FileSession::new(
        &ui,
        Some(&a),
        vec![b.clone(), c.clone()],
        true,
        FileStartup::default(),
    );
    files.advance(&mut ui, FileNavigation::NextArgument);
    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), c);
    ui.dispatch(Command::Goto(FileOffset::new(2)));
    let mut list = List::new(ListKind::Recent, 0);
    let key = |code, modifiers| KeyEvent::new(code, modifiers);

    list.key(&mut files, &c, key(KeyCode::F(5), KeyModifiers::CONTROL));
    assert!(files.recent.iter().all(|entry| entry.marked));
    list.key(&mut files, &c, key(KeyCode::F(5), KeyModifiers::ALT));
    assert!(files.recent.iter().all(|entry| !entry.marked));
    list.key(&mut files, &c, key(KeyCode::F(5), KeyModifiers::NONE));
    list.key(&mut files, &c, key(KeyCode::Down, KeyModifiers::NONE));
    list.key(&mut files, &c, key(KeyCode::F(5), KeyModifiers::NONE));
    assert_eq!(files.recent.iter().filter(|entry| entry.marked).count(), 2);

    assert!(matches!(
        list.key(&mut files, &c, key(KeyCode::F(8), KeyModifiers::CONTROL)),
        ListAction::Continue
    ));
    assert!(list.alternate.is_none() && list.error.is_none());
    assert_eq!(list.selected, 0);
    assert_eq!(files.recent.len(), 1);
    assert_eq!(files.recent[0].path, c);
    assert!(files.recent[0].marked);
    assert!(matches!(
        modal_keys::action(
            &list.bindings(&files, &c),
            key(KeyCode::F(8), KeyModifiers::CONTROL)
        ),
        Some(Err("History has no other files"))
    ));

    files.update(&ui);
    files.save_state(&ui, &state).unwrap();
    let saved = crate::settings::state::read(&state).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].path, c);
    assert_eq!(saved[0].offset, 2);
    assert!(saved[0].marked);
    assert_eq!(files.arguments.len(), 3);
    for (path, bytes) in [(&a, b"aaaa"), (&b, b"bbbb"), (&c, b"cccc")] {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

/// FK-30: with Files Ctrl+F9 on, a file from Files or Ctrl+F12 opens in the
/// mode and at the offset of the file it replaces, or at its start when the
/// offset lies past its end. History keeps each file's own place, and with
/// Ctrl+F9 off a new file opens in Text at its start, as in HIEW.
#[test]
fn fk_30_sta_keeps_mode_and_offset_for_files_and_arguments_but_not_history() {
    let root = tempfile::tempdir().unwrap();
    let fixture_file = fixture(root.path(), "fixture.bin", &[1; 1024]);
    let other = fixture(root.path(), "other.bin", &[2; 768]);
    let short = fixture(root.path(), "short.bin", &[3; 256]);
    let late = fixture(root.path(), "late.bin", &[4; 1024]);
    let mut ui = open(&fixture_file, true);
    let mut files = FileSession::new(
        &ui,
        Some(&fixture_file),
        vec![other.clone(), short.clone()],
        true,
        FileStartup::default(),
    );
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(FileOffset::new(0x200)));

    files.set_keep_state(true);
    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), other);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x200));

    ui.dispatch(Command::Goto(FileOffset::new(0x80)));
    files
        .open_source(&mut ui, FileSource::open(&short).unwrap())
        .unwrap();
    assert_eq!(active_path(&ui), short);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x80));

    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::Goto(FileOffset::new(0x40)));
    files
        .select_path(&mut ui, &fixture_file, true, None)
        .unwrap();
    assert_eq!(active_path(&ui), fixture_file);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x200));

    ui.dispatch(Command::Goto(FileOffset::new(0x3F0)));
    files
        .open_source(&mut ui, FileSource::open(&short).unwrap())
        .unwrap();
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));

    files.set_keep_state(false);
    ui.dispatch(Command::Goto(FileOffset::new(0x10)));
    files
        .open_source(&mut ui, FileSource::open(&late).unwrap())
        .unwrap();
    assert_eq!(active_path(&ui), late);
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    for (path, byte, length) in [
        (&fixture_file, 1, 1024),
        (&other, 2, 768),
        (&short, 3, 256),
        (&late, 4, 1024),
    ] {
        assert_eq!(fs::read(path).unwrap(), vec![byte; length]);
    }
}

/// What `apply_profile` makes of a command line, as the program calls it.
fn start_options(options: FileStartup) -> FileStartup {
    let mut startup = options;
    startup.apply_profile(&crate::settings::Profile::default());
    startup
}

/// FK-60: Files Alt+F9 opens each file as the command line says, also one that
/// is not an argument and one that has a saved view.
#[test]
fn files_reuse_the_start_options_only_while_the_switch_is_on() {
    use crate::startup::InitialPosition;

    let root = tempfile::tempdir().unwrap();
    let first = fixture(root.path(), "first.bin", &[1; 1024]);
    let second = fixture(root.path(), "second.bin", &[2; 1024]);
    let outside = fixture(root.path(), "outside.bin", &[3; 1024]);
    let short = fixture(root.path(), "short.bin", &[4; 16]);
    let late = fixture(root.path(), "late.bin", &[5; 1024]);
    let view = |ui: &Ui<FileSource>| (ui.editor.mode(), ui.editor.cursor().get());
    for legacy_open in [false, true] {
        let mut ui = open(&first, true);
        let mut files = FileSession::new(
            &ui,
            Some(&first),
            // The first argument stands twice on the command line.
            vec![second.clone(), first.clone()],
            true,
            start_options(FileStartup {
                mode: Some(ViewMode::Hex),
                position: InitialPosition::Offset("80".into()),
                legacy_open,
                ..FileStartup::default()
            }),
        );
        assert!(files.has_options());
        let pick = |files: &mut FileSession, ui: &mut Ui<FileSource>, path: &Path| {
            files.open_source(ui, FileSource::open(path).unwrap())
        };
        // Off: a file from the list starts in Text, as before.
        pick(&mut files, &mut ui, &outside).unwrap();
        assert_eq!(view(&ui), (ViewMode::Text, 0), "{legacy_open}");

        files.set_reuse_options(true);
        pick(&mut files, &mut ui, &second).unwrap();
        assert_eq!(view(&ui), (ViewMode::Hex, 0x80), "{legacy_open}");
        // The switch counts for each opening, not only for the first one.
        ui.dispatch(Command::SetMode(ViewMode::Code));
        ui.dispatch(Command::Goto(FileOffset::new(0x200)));
        pick(&mut files, &mut ui, &outside).unwrap();
        assert_eq!(view(&ui), (ViewMode::Hex, 0x80), "{legacy_open}");
        // History keeps the place of each file.
        files.select_path(&mut ui, &second, true, None).unwrap();
        assert_eq!(view(&ui), (ViewMode::Code, 0x200), "{legacy_open}");
        assert_eq!(files.argument_index, Some(1), "{legacy_open}");
        pick(&mut files, &mut ui, &second).unwrap();
        assert_eq!(view(&ui), (ViewMode::Hex, 0x80), "{legacy_open}");

        // An offset past the end of a file leaves the open file as it is.
        ui.dispatch(Command::Goto(FileOffset::new(0x123)));
        let refused = pick(&mut files, &mut ui, &short).unwrap_err();
        assert!(refused.contains("invalid --offset"), "{refused}");
        assert_eq!(active_path(&ui), second);
        assert_eq!(view(&ui), (ViewMode::Hex, 0x123), "{legacy_open}");
        assert_eq!(files.argument_index, Some(1), "{legacy_open}");

        // Ctrl+F9 has the last word on the mode and the offset.
        files.set_keep_state(true);
        pick(&mut files, &mut ui, &first).unwrap();
        assert_eq!(view(&ui), (ViewMode::Hex, 0x123), "{legacy_open}");
        files.set_keep_state(false);

        // Off again: a known file returns to its place, a new one starts in Text.
        files.set_reuse_options(false);
        pick(&mut files, &mut ui, &second).unwrap();
        assert_eq!(view(&ui), (ViewMode::Hex, 0x123), "{legacy_open}");
        pick(&mut files, &mut ui, &late).unwrap();
        assert_eq!(view(&ui), (ViewMode::Text, 0), "{legacy_open}");
    }
}

/// FK-60: the switch does not discard an edit, and a profile is no option of
/// the command line.
#[test]
fn reused_start_options_keep_an_edit_and_need_an_option() {
    let root = tempfile::tempdir().unwrap();
    let first = fixture(root.path(), "first.bin", &[1; 64]);
    let second = fixture(root.path(), "second.bin", &[2; 64]);
    let mut ui = open(&first, false);
    let session = |ui: &Ui<FileSource>, options: FileStartup| {
        FileSession::new(ui, Some(&first), Vec::new(), false, start_options(options))
    };
    let mut plain = session(&ui, FileStartup::default());
    assert!(!plain.has_options());
    plain.set_reuse_options(true);
    plain
        .open_source(&mut ui, FileSource::open(&second).unwrap())
        .unwrap();
    assert_eq!(ui.editor.mode(), ViewMode::Text);

    let mut ui = open(&first, false);
    let mut files = session(
        &ui,
        FileStartup {
            mode: Some(ViewMode::Code),
            ..FileStartup::default()
        },
    );
    files.set_reuse_options(true);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::BeginEdit);
    for digit in ['F', 'F'] {
        ui.key(KeyEvent::new(KeyCode::Char(digit), KeyModifiers::NONE));
    }
    let refused = files
        .open_source(&mut ui, FileSource::open(&second).unwrap())
        .unwrap_err();
    assert!(!refused.is_empty());
    assert_eq!(active_path(&ui), first);
    assert!(ui.editor.is_editing());
    assert!(ui.editor.document().is_dirty());
    assert_eq!(fs::read(&first).unwrap(), [1; 64]);
}

#[test]
fn file_choices_follow_the_command_line_and_the_visits() {
    let root = tempfile::tempdir().unwrap();
    let first = fixture(root.path(), "first.bin", b"first");
    let second = fixture(root.path(), "second.bin", b"second");
    let ui = open(&first, true);
    let single = FileSession::new(&ui, Some(&first), Vec::new(), true, FileStartup::default());
    // One file: FilArg, PrvFil, NxtFil and Leave have nowhere to go.
    assert_eq!(single.choices(&ui), FileChoices::default());

    let mut ui = open(&first, true);
    let mut files = FileSession::new(
        &ui,
        Some(&first),
        vec![second.clone()],
        true,
        FileStartup::default(),
    );
    assert_eq!(
        files.choices(&ui),
        FileChoices {
            other_argument: true,
            other_visit: false,
        }
    );
    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), second);
    assert_eq!(
        files.choices(&ui),
        FileChoices {
            other_argument: true,
            other_visit: true,
        }
    );
    files.close(&mut ui);
    assert_eq!(active_path(&ui), first);
    assert!(!files.choices(&ui).other_visit);
}

#[test]
fn repeated_file_and_encoding_dialog_visits_keep_only_the_recent_window() {
    // One more file than the history limit forces eviction on every visit
    // of the second lap. Use a single editor session and terminal throughout.
    let root = tempfile::tempdir().unwrap();
    let paths: Vec<_> = (0..=MAX_RECENT)
        .map(|index| {
            let name = format!("{index:03}.txt");
            fixture(root.path(), &name, name.as_bytes())
        })
        .collect();
    let mut ui = open(&paths[0], true);
    let mut files = FileSession::new(&ui, Some(&paths[0]), vec![], true, FileStartup::default());
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    let press = |ui: &mut Ui<FileSource>, code| {
        ui.key(KeyEvent::new(code, KeyModifiers::NONE));
    };

    for step in 0..2 * paths.len() {
        let path = &paths[step % paths.len()];
        if step != 0 {
            files
                .open_source(&mut ui, FileSource::open(path).unwrap())
                .unwrap();
        }
        assert_eq!(files.recent.len(), (step + 1).min(MAX_RECENT));
        for (age, entry) in files.recent.iter().enumerate() {
            assert_eq!(entry.path, paths[(step - age) % paths.len()]);
        }

        ui.dispatch(Command::SetMode(ViewMode::Text));
        ui.dispatch(Command::Goto(FileOffset::new(2)));
        let original = ui.text.encoding.selection();
        press(&mut ui, KeyCode::F(8));
        press(&mut ui, KeyCode::F(2));
        for c in "1251".chars() {
            press(&mut ui, KeyCode::Char(c));
        }
        terminal.draw(|frame| ui.render(frame)).unwrap();
        press(&mut ui, KeyCode::F(1));
        assert!(ui.active_help().is_some());
        terminal.draw(|frame| ui.render(frame)).unwrap();
        press(&mut ui, KeyCode::Esc);
        assert!(ui.active_help().is_none());
        assert!(matches!(ui.dialog, Some(Dialog::TextEncoding(_))));
        press(&mut ui, KeyCode::Esc);
        assert!(ui.dialog.is_none());
        assert_eq!(ui.text.encoding.selection(), original);
        assert_eq!(active_path(&ui), *path);
        assert_eq!(ui.editor.cursor(), FileOffset::new(2));
        assert!(!ui.editor.document().is_dirty());
        let mut prefix = [0; 3];
        ui.editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut prefix)
            .unwrap();
        assert_eq!(
            prefix.as_slice(),
            format!("{:03}", step % paths.len()).as_bytes()
        );
    }
}

/// Two running copies read one state file at the start and write it at the exit.
#[test]
fn a_second_copy_keeps_the_history_of_the_first() {
    let root = tempfile::tempdir().unwrap();
    let state = root.path().join("state.json");
    let [old, removed, first_only, second_only] =
        ["old", "removed", "first", "second"].map(|name| fixture(root.path(), name, &[7; 64]));
    let start = |path: &PathBuf| {
        let mut ui = open(path, false);
        let mut files = FileSession::new(&ui, None, Vec::new(), false, FileStartup::default());
        files.load_state(&mut ui, &state).unwrap();
        (ui, files)
    };
    let visit = |ui: &mut Ui<FileSource>, files: &mut FileSession, path: &PathBuf, offset| {
        files
            .open_source(ui, FileSource::open(path).unwrap())
            .unwrap();
        ui.dispatch(Command::Goto(FileOffset::new(offset)));
    };
    let saved = || -> Vec<(PathBuf, u64)> {
        let saved = crate::settings::state::read(&state).unwrap();
        saved.into_iter().map(|v| (v.path, v.offset)).collect()
    };
    let (mut ui, mut files) = start(&old);
    visit(&mut ui, &mut files, &removed, 3);
    files.save_state(&ui, &state).unwrap();
    assert_eq!(saved(), [(removed.clone(), 3), (old.clone(), 0)]);

    let (mut first_ui, mut first) = start(&first_only);
    let (mut second_ui, mut second) = start(&second_only);
    // The first copy moves in an old file, and the second one removes another from
    // its list.
    visit(&mut first_ui, &mut first, &old, 9);
    second_ui.dispatch(Command::Goto(FileOffset::new(5)));
    second.recent.retain(|entry| entry.path != removed);
    first.save_state(&first_ui, &state).unwrap();
    second.save_state(&second_ui, &state).unwrap();
    let expected = [
        (second_only.clone(), 5),
        (old.clone(), 9),
        (first_only.clone(), 0),
    ];
    assert_eq!(saved(), expected);
    // A checkpoint and the exit after it give the same list.
    second.save_state(&second_ui, &state).unwrap();
    assert_eq!(saved(), expected);

    // The first copy is still open. The removed file does not come back with it.
    first_ui.dispatch(Command::Goto(FileOffset::new(11)));
    first.save_state(&first_ui, &state).unwrap();
    assert_eq!(
        saved(),
        [(old.clone(), 11), (first_only.clone(), 0), (second_only, 5)]
    );

    // Another file name takes the list of one copy.
    let other = root.path().join("other.json");
    first.save_state(&first_ui, &other).unwrap();
    let names = |path| {
        let saved = crate::settings::state::read(path).unwrap();
        saved.into_iter().map(|v| v.path).collect::<Vec<_>>()
    };
    assert!(names(&other).starts_with(&[old, first_only]));
}
