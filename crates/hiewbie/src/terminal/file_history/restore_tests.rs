//! The Recovery offer for a History path that an interrupted save emptied.

use std::fs;
use std::os::unix::fs::MetadataExt;

use ratatui::backend::TestBackend;

use super::*;
use crate::terminal::restore_offer::fixture::{
    self, ORIGINAL, RESERVATION, entries, reserved_entries, restored_entries,
};

const OTHER: &[u8] = b"other";

/// `source.bin` was visited in this session, then another process's save
/// of it stopped before its link. The session is back on `other.bin`.
struct Case {
    root: tempfile::TempDir,
    source: PathBuf,
    other: PathBuf,
    ui: Ui<FileSource>,
    files: FileSession,
}

impl Case {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let other = root.path().join("other.bin");
        fs::write(&other, OTHER).unwrap();
        let source = fixture::refused_save(root.path());
        let mut ui = ui_for_picked_file(FileSource::open(&other).unwrap(), false);
        let mut files =
            FileSession::new(&ui, Some(&other), Vec::new(), false, FileStartup::default());
        files.full_paths = false;
        files.select_path(&mut ui, &source, true, None).unwrap();
        files.select_path(&mut ui, &other, true, None).unwrap();
        fixture::reserve(root.path());
        assert_eq!(entries(root.path()), reserved_entries(&["other.bin"]));
        assert!(!source.exists());
        Self {
            root,
            source,
            other,
            ui,
            files,
        }
    }

    fn reservation(&self) -> PathBuf {
        self.root.path().join(RESERVATION)
    }

    fn history(&self) -> List {
        List::new(
            ListKind::Recent,
            self.files.visit_index(&self.source).unwrap(),
        )
    }

    /// Choose `source.bin` in `dialog` and answer the offer with `answer`.
    fn choose(
        &mut self,
        dialog: &mut List,
        answer: impl FnOnce(&FileSession, &mut Ui<FileSource>, &mut List, &ReservedPath) -> bool,
    ) -> bool {
        let source = self.source.clone();
        self.files
            .open_listed(
                &mut self.ui,
                dialog,
                &source,
                None,
                false,
                |files, ui, dialog, reserved| Ok(answer(files, ui, dialog, reserved)),
            )
            .unwrap()
    }

    /// The current document is still `other.bin`, unchanged.
    fn assert_current_unchanged(&self) {
        assert_eq!(active_path(&self.ui), self.other);
        assert!(!self.ui.editor.document().is_dirty());
        assert!(!self.ui.editor.is_editing());
        assert_eq!(self.ui.editor.cursor(), FileOffset::new(0));
        assert_eq!(fs::read(&self.other).unwrap(), OTHER);
    }
}

fn screen(width: u16, height: u16, draw: impl FnOnce(&mut ratatui::Frame<'_>)) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let frame = terminal.draw(draw).unwrap();
    frame
        .buffer
        .content
        .chunks(usize::from(width))
        .map(|row| row.iter().map(|cell| cell.symbol()).collect())
        .collect()
}

fn assert_offer(rows: &[String]) {
    let text = rows.join("\n");
    for expected in [
        "╔ Recovery ═",
        "║source.bin is missing.",
        "║An interrupted save left the original file in",
        "║.hiewbie-reserve-Ab12Cd/original",
        "║Y moves it back | Esc cancels",
    ] {
        assert!(text.contains(expected), "{expected}:\n{text}");
    }
    // History stays visible around the window, and the function bar is
    // blank as under the window at startup.
    assert!(rows[3].contains("═ Mode  Offset ═"), "{text}");
    assert!(rows[4].contains("│00000000│other.bin"), "{text}");
    assert!(rows[5].contains("│00000000│source.bin"), "{text}");
    let bar = rows.last().unwrap();
    assert!(bar.starts_with(" 1 "), "{bar}");
    assert!(bar.chars().all(|c| c == ' ' || c.is_ascii_digit()), "{bar}");
}

#[test]
fn history_offers_a_reserved_original_and_esc_returns_to_the_list() {
    let mut case = Case::new();
    let reserved_inode = fs::metadata(case.reservation().join("original"))
        .unwrap()
        .ino();
    let mut history = case.history();
    let mut screens = Vec::new();
    let opened = case.choose(&mut history, |files, ui, dialog, reserved| {
        for (width, height) in [(80, 25), (100, 35)] {
            screens.push(screen(width, height, |frame| {
                ui.render(frame);
                dialog.render(frame, files, active_path(ui));
                reserved.render(frame);
            }));
        }
        false
    });
    assert!(!opened);
    for rows in &screens {
        assert_offer(rows);
    }
    if std::env::var_os("HIEWBIE_PRINT_RESTORE_OFFER").is_some() {
        println!("{}", screens[0].join("\n"));
    }

    // Esc changed nothing and the list names the reservation.
    case.assert_current_unchanged();
    assert_eq!(entries(case.root.path()), reserved_entries(&["other.bin"]));
    assert_eq!(
        fs::read(case.reservation().join("original")).unwrap(),
        ORIGINAL
    );
    assert!(!case.source.exists());
    for (width, height) in [(80, 25), (100, 35)] {
        let rows = screen(width, height, |frame| {
            case.ui.render(frame);
            history.render(frame, &case.files, &case.other);
        });
        let text = rows.join("\n");
        if width == 80 && std::env::var_os("HIEWBIE_PRINT_RESTORE_OFFER").is_some() {
            println!("{text}");
        }
        assert!(
            text.contains("source.bin is missing. The original file"),
            "{text}"
        );
        assert!(text.contains(".hiewbie-reserve-Ab12Cd/original."), "{text}");
        assert!(!text.contains("Recovery"), "{text}");
    }
    // Any key dismisses the message and keeps the row.
    assert!(matches!(
        history.key(
            &mut case.files,
            &case.other,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)
        ),
        ListAction::Continue
    ));
    assert!(history.error.is_none());
    assert_eq!(
        history.selected,
        case.files.visit_index(&case.source).unwrap()
    );

    // Y moves the same file back and opens it with the record still there.
    assert!(case.choose(&mut history, |_, _, _, _| true));
    assert_eq!(active_path(&case.ui), case.source);
    assert_eq!(case.ui.message, RESTORED_NOTICE);
    assert!(case.ui.editor.is_read_only());
    assert_eq!(entries(case.root.path()), restored_entries(&["other.bin"]));
    assert_eq!(fs::read(&case.source).unwrap(), ORIGINAL);
    assert_eq!(fs::metadata(&case.source).unwrap().ino(), reserved_inode);
    assert_eq!(fs::read(&case.other).unwrap(), OTHER);
    assert_eq!(case.files.recent[0].path, case.source);
}

#[test]
fn the_alternate_history_path_offers_the_reserved_original() {
    let mut case = Case::new();
    let mut history = case.history();
    history.alternate = Some(alternate::AlternateOpen::new(case.source.clone()));
    let source = case.source.clone();
    let opened = case
        .files
        .open_listed(
            &mut case.ui,
            &mut history,
            &source,
            None,
            true,
            |_, _, dialog, reserved| {
                assert!(dialog.alternate.is_some());
                assert!(reserved.kept().contains(RESERVATION));
                Ok(false)
            },
        )
        .unwrap();
    assert!(!opened);
    assert!(
        matches!(&history.error, Some(ListAlert::Message(message)) if message.contains(RESERVATION))
    );
    // The draft stays for another try after the message.
    assert!(history.alternate.is_some());
    case.assert_current_unchanged();
    assert_eq!(entries(case.root.path()), reserved_entries(&["other.bin"]));

    let opened = case
        .files
        .open_listed(
            &mut case.ui,
            &mut history,
            &source,
            None,
            true,
            |_, _, _, _| Ok(true),
        )
        .unwrap();
    assert!(opened);
    assert_eq!(active_path(&case.ui), case.source);
    assert_eq!(entries(case.root.path()), restored_entries(&["other.bin"]));
}

#[test]
fn refused_reservations_report_the_missing_file_as_on_the_command_line() {
    type Change = fn(&Path, &Path);
    let changes: [(&str, Change); 4] = [
        ("changed original", |_, reservation| {
            fs::write(reservation.join("original"), b"ABCDE").unwrap();
        }),
        ("foreign ready", |_, reservation| {
            fs::remove_file(reservation.join("ready")).unwrap();
            fs::write(reservation.join("ready"), b"foreign").unwrap();
        }),
        ("extra entry", |_, reservation| {
            fs::write(reservation.join("note"), b"left by someone").unwrap();
        }),
        ("two reservations", |root, reservation| {
            let second = root.join(".hiewbie-reserve-Zz99Yy");
            fs::create_dir(&second).unwrap();
            fs::hard_link(reservation.join("ready"), second.join("ready")).unwrap();
        }),
    ];
    for (name, change) in changes {
        let mut case = Case::new();
        change(case.root.path(), &case.reservation());
        let before = entries(case.root.path());
        assert!(
            crate::recovery_output::restorable_original(&case.source).is_none(),
            "{name}: the command line would offer it"
        );
        let mut history = case.history();
        let opened = case.choose(&mut history, |_, _, _, _| panic!("{name}: offered"));
        assert!(!opened);
        assert!(
            matches!(history.error, Some(ListAlert::MissingFile)),
            "{name}"
        );
        case.assert_current_unchanged();
        assert_eq!(entries(case.root.path()), before, "{name}");
    }
}

#[test]
fn yes_keeps_a_file_that_took_the_path_after_the_offer() {
    let mut case = Case::new();
    let mut history = case.history();
    let source = case.source.clone();
    let opened = case.choose(&mut history, |_, _, _, _| {
        fs::write(&source, b"newcomer").unwrap();
        true
    });
    assert!(!opened);
    let Some(ListAlert::Message(message)) = &history.error else {
        panic!("no message: {:?}", history.error.is_some());
    };
    assert!(
        message.contains("Cannot move the original back"),
        "{message}"
    );
    assert!(
        message.contains("exists, so the original stays in"),
        "{message}"
    );
    case.assert_current_unchanged();
    assert_eq!(fs::read(&case.source).unwrap(), b"newcomer");
    assert_eq!(
        entries(case.root.path()),
        reserved_entries(&["other.bin", "source.bin"])
    );
    assert_eq!(
        fs::read(case.reservation().join("original")).unwrap(),
        ORIGINAL
    );
}

#[test]
fn edits_in_the_current_document_refuse_before_the_offer() {
    let mut case = Case::new();
    case.ui.dispatch(Command::BeginEdit);
    case.ui.dispatch(Command::WriteByte(b'X'));
    assert!(case.ui.editor.document().is_dirty());
    let mut history = case.history();
    let opened = case.choose(&mut history, |_, _, _, _| panic!("offered while editing"));
    assert!(!opened);
    assert!(
        matches!(&history.error, Some(ListAlert::Message(message)) if message == EDITS_BLOCK_SWITCH)
    );
    assert_eq!(active_path(&case.ui), case.other);
    assert!(case.ui.editor.document().is_dirty());
    assert_eq!(entries(case.root.path()), reserved_entries(&["other.bin"]));
}

#[test]
fn other_navigation_names_the_reservation_without_the_window() {
    let root = tempfile::tempdir().unwrap();
    let other = root.path().join("other.bin");
    fs::write(&other, OTHER).unwrap();
    let source = fixture::refused_save(root.path());
    fixture::reserve(root.path());
    let mut ui = ui_for_picked_file(FileSource::open(&other).unwrap(), false);
    let mut files = FileSession::new(
        &ui,
        Some(&other),
        vec![source.clone()],
        false,
        FileStartup::default(),
    );
    // Ctrl+F12 to the second argument, and the argument list.
    files.advance(&mut ui, FileNavigation::NextArgument);
    assert_eq!(active_path(&ui), other);
    assert!(
        ui.message.contains("source.bin is missing."),
        "{}",
        ui.message
    );
    assert!(ui.message.contains(RESERVATION), "{}", ui.message);
    let mut arguments = List::new(ListKind::Arguments, 1);
    let opened = files
        .open_listed(
            &mut ui,
            &mut arguments,
            &source,
            Some(1),
            false,
            |_, _, _, _| panic!("the argument list offered the original"),
        )
        .unwrap();
    assert!(!opened);
    assert!(
        matches!(&arguments.error, Some(ListAlert::Message(message)) if message.contains(RESERVATION))
    );
    assert_eq!(active_path(&ui), other);
    assert_eq!(entries(root.path()), reserved_entries(&["other.bin"]));
}
