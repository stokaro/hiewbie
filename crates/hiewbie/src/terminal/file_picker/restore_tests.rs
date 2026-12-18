//! The Recovery offer for a Files entry that an interrupted save emptied
//! while the list was open.

use std::fs;
use std::os::unix::fs::MetadataExt;

use ratatui::backend::TestBackend;
use ratatui::crossterm::event::KeyModifiers;

use super::*;
use crate::terminal::restore_offer::fixture::{
    self, ORIGINAL, RESERVATION, entries, reserved_entries, restored_entries,
};

const OTHER: &[u8] = b"other";

/// Files lists `source.bin`, selected. Then another process's save of it
/// stops before its link, and Enter opens the selected entry.
struct Case {
    root: tempfile::TempDir,
    source: PathBuf,
    other: PathBuf,
    picker: FilePicker,
}

impl Case {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let other = root.path().join("other.bin");
        fs::write(&other, OTHER).unwrap();
        let source = fixture::refused_save(root.path());
        let mut picker = FilePicker::new(root.path().to_path_buf(), Some(&source));
        picker.reload();
        fixture::reserve(root.path());
        assert_eq!(entries(root.path()), reserved_entries(&["other.bin"]));
        let Action::Open(chosen) = picker.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
        else {
            panic!("Enter did not open the selected entry");
        };
        assert_eq!(chosen, source);
        Self {
            root,
            source,
            other,
            picker,
        }
    }

    fn editor(&self) -> Ui<FileSource> {
        super::super::ui_for_picked_file(FileSource::open(&self.other).unwrap(), false)
    }

    fn reservation(&self) -> PathBuf {
        self.root.path().join(RESERVATION)
    }
}

fn screen(width: u16, height: u16, draw: impl FnOnce(&mut Frame<'_>)) -> Vec<String> {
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
    // The list stays visible around the window, and the function bar is
    // blank as under the window at startup.
    assert!(rows[4].contains(">UP---DIR<"), "{text}");
    assert!(rows.iter().any(|row| row.contains("other.bin")), "{text}");
    let bar = rows.last().unwrap();
    assert!(bar.starts_with(" 1 "), "{bar}");
    assert!(bar.chars().all(|c| c == ' ' || c.is_ascii_digit()), "{bar}");
}

#[test]
fn files_offers_a_reserved_original_over_the_document_and_esc_keeps_the_list() {
    let mut case = Case::new();
    let mut ui = case.editor();
    let reserved_inode = fs::metadata(case.reservation().join("original"))
        .unwrap()
        .ino();
    let source = case.source.clone();
    let mut screens = Vec::new();
    let outcome = case
        .picker
        .open(Some(&mut ui), &source, |picker, editor, reserved| {
            for (width, height) in [(80, 25), (100, 35)] {
                screens.push(screen(width, height, |frame| {
                    picker.render_over(frame, editor.as_deref_mut());
                    reserved.render(frame);
                }));
            }
            Ok(false)
        })
        .unwrap();
    assert!(outcome.is_none());
    for rows in &screens {
        assert_offer(rows);
        // The document stays behind the list.
        assert!(rows[0].contains("other.bin"), "{}", rows[0]);
    }
    if std::env::var_os("HIEWBIE_PRINT_RESTORE_OFFER").is_some() {
        println!("{}", screens[0].join("\n"));
    }

    // Esc changed nothing and the list names the reservation.
    assert_eq!(entries(case.root.path()), reserved_entries(&["other.bin"]));
    assert_eq!(
        fs::read(case.reservation().join("original")).unwrap(),
        ORIGINAL
    );
    assert_eq!(ui.editor.document().source().path(), case.other);
    assert!(!ui.editor.document().is_dirty());
    for (width, height) in [(80, 25), (100, 35)] {
        let rows = screen(width, height, |frame| {
            case.picker.render_over(frame, Some(&mut ui))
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
    // Any key dismisses the message and keeps the selected entry.
    assert!(matches!(
        case.picker
            .key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
        Action::Continue
    ));
    assert!(case.picker.error.is_none());
    assert_eq!(case.picker.selected_name(), source.file_name());

    // Y moves the same file back; the session opens it with the notice.
    let outcome = case
        .picker
        .open(Some(&mut ui), &source, |_, _, _| Ok(true))
        .unwrap();
    let Some(BrowseOutcome::Open {
        source: opened,
        restored: true,
    }) = outcome
    else {
        panic!("Y did not open the restored original");
    };
    assert_eq!(opened.path(), case.source);
    assert_eq!(entries(case.root.path()), restored_entries(&["other.bin"]));
    assert_eq!(fs::read(&case.source).unwrap(), ORIGINAL);
    assert_eq!(fs::metadata(&case.source).unwrap().ino(), reserved_inode);
    assert_eq!(fs::read(&case.other).unwrap(), OTHER);
}

#[test]
fn files_at_startup_offers_the_original_over_an_empty_screen() {
    let mut case = Case::new();
    let source = case.source.clone();
    let mut screens = Vec::new();
    let outcome = case
        .picker
        .open(None, &source, |picker, editor, reserved| {
            assert!(editor.is_none());
            for (width, height) in [(80, 25), (100, 35)] {
                screens.push(screen(width, height, |frame| {
                    picker.render_over(frame, None);
                    reserved.render(frame);
                }));
            }
            Ok(false)
        })
        .unwrap();
    assert!(outcome.is_none());
    for rows in &screens {
        assert_offer(rows);
    }
    assert!(
        case.picker
            .error
            .as_deref()
            .is_some_and(|error| error.contains(RESERVATION))
    );
    assert_eq!(entries(case.root.path()), reserved_entries(&["other.bin"]));

    let outcome = case.picker.open(None, &source, |_, _, _| Ok(true)).unwrap();
    assert!(matches!(
        outcome,
        Some(BrowseOutcome::Open { restored: true, .. })
    ));
    assert_eq!(entries(case.root.path()), restored_entries(&["other.bin"]));
}

#[test]
fn files_refuses_a_changed_reservation_with_the_ordinary_error() {
    let mut case = Case::new();
    fs::write(case.reservation().join("note"), b"left by someone").unwrap();
    let before = entries(case.root.path());
    let source = case.source.clone();
    let outcome = case
        .picker
        .open(None, &source, |_, _, _| {
            panic!("offered a refused reservation")
        })
        .unwrap();
    assert!(outcome.is_none());
    let error = case.picker.error.clone().unwrap();
    assert!(error.contains("source.bin: "), "{error}");
    assert!(!error.contains(RESERVATION), "{error}");
    assert_eq!(entries(case.root.path()), before);
}

#[test]
fn files_refuses_before_the_offer_while_the_document_has_edits() {
    let mut case = Case::new();
    let mut ui = case.editor();
    ui.dispatch(hiewbie_core::Command::BeginEdit);
    ui.dispatch(hiewbie_core::Command::WriteByte(b'X'));
    let source = case.source.clone();
    let outcome = case
        .picker
        .open(Some(&mut ui), &source, |_, _, _| {
            panic!("offered while editing")
        })
        .unwrap();
    assert!(outcome.is_none());
    assert!(
        case.picker
            .error
            .as_deref()
            .is_some_and(|error| error.starts_with("Save or discard the current edits"))
    );
    assert!(ui.editor.document().is_dirty());
    assert_eq!(entries(case.root.path()), reserved_entries(&["other.bin"]));
}
