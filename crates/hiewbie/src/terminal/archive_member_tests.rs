//! An archive member as the document of a session.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use hiewbie::archive::{Opened, Opening, Purpose};
use ratatui::backend::TestBackend;

use super::*;

#[path = "../../../../tests/fixtures/archive_images.rs"]
pub(super) mod archive_images;
use archive_images::Archives;

fn member(archive: &str, name: &str) -> FileSource {
    // The bytes of a member do not need its archive any more.
    member_of(&Archives::new().path(archive), name)
}

fn member_of(archive: &Path, name: &str) -> FileSource {
    let path = archive.join(name);
    let mut opening = Opening::inside(&path, Purpose::Bytes).unwrap();
    match opening.run(&AtomicBool::new(false)) {
        Ok(Opened::Member(source)) => *source,
        other => panic!("{name} is no member: {other:?}"),
    }
}

fn screen(ui: &mut Ui<FileSource>, width: u16, height: u16) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .chunks(usize::from(width))
        .map(|row| row.iter().map(|cell| cell.symbol()).collect())
        .collect()
}

fn press(ui: &mut Ui<FileSource>, code: KeyCode, modifiers: KeyModifiers) -> UiAction {
    ui.key(KeyEvent::new(code, modifiers))
}

#[test]
fn the_title_names_the_archive_where_it_fits_and_always_says_archive() {
    // No title row has room for the whole path.
    let archives = Archives::new();
    let folder = archives.path("a folder with a name that is longer than a title row");
    std::fs::create_dir(&folder).unwrap();
    let archive = folder.join("tools.zip");
    std::fs::rename(archives.path("tools.zip"), &archive).unwrap();
    let mut ui = ui_for_picked_file(member_of(&archive, "HELLO.EXE"), false);
    let narrow = screen(&mut ui, 80, 25);
    assert!(narrow[0].contains("    HELLO.EXE        "), "{}", narrow[0]);
    assert!(narrow[0].ends_with("│Archive RO        "), "{}", narrow[0]);
    assert!(
        !narrow.iter().any(|row| row.contains("Archive member")),
        "{narrow:#?}"
    );
    let wide = screen(&mut ui, 100, 35);
    let name = Path::new("tools.zip").join("HELLO.EXE");
    assert!(
        wide[0].contains(&format!("    {} ", name.display())),
        "{}",
        wide[0]
    );
}

#[test]
fn a_member_has_headers_and_its_edits_stay_out_of_the_archive() {
    let mut ui = ui_for_picked_file(member("tools.zip", "HELLO.EXE"), false);
    ui.cooperative_analysis = false;
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    screen(&mut ui, 80, 25);
    press(&mut ui, KeyCode::F(8), KeyModifiers::NONE);
    let header = screen(&mut ui, 80, 25).join("\n");
    assert!(header.contains("Entry point"), "{header}");
    press(&mut ui, KeyCode::Esc, KeyModifiers::NONE);

    let directory = tempfile::tempdir().unwrap();
    press(&mut ui, KeyCode::F(3), KeyModifiers::NONE);
    press(&mut ui, KeyCode::Char('5'), KeyModifiers::NONE);
    press(&mut ui, KeyCode::Char('8'), KeyModifiers::NONE);
    assert!(ui.editor.document().is_dirty());
    let Err(refused) = hiewbie::file::SaveJob::begin(ui.editor.document(), false) else {
        panic!("the member can be written");
    };
    ui.save_failed(refused);
    let shown = screen(&mut ui, 80, 25).join("\n");
    assert!(
        shown.contains("Archive member. Alt-S saves a copy. F9 cannot replace this entry."),
        "{shown}"
    );
    let path = directory.path().join("EDITED.EXE");
    let mut job = hiewbie::file::SaveJob::begin_copy(ui.editor.document(), &path, false).unwrap();
    while !job.is_staged() {
        job.step(ui.editor.document_mut()).unwrap();
    }
    job.commit(ui.editor.document()).unwrap();
    let mut expected = include_bytes!("../../../../tests/fixtures/hiew_names/pe.bin").to_vec();
    expected[0] = b'X';
    assert_eq!(std::fs::read(&path).unwrap(), expected);
}

#[test]
fn file_information_shows_what_the_archive_records() {
    let mut ui = ui_for_picked_file(member("tools.zip", "HELLO.EXE"), false);
    press(&mut ui, KeyCode::F(1), KeyModifiers::NONE);
    press(&mut ui, KeyCode::Char('i'), KeyModifiers::NONE);
    ui.open_file_information(None);
    let shown = screen(&mut ui, 80, 25).join("\n");
    for line in [
        "File size  2560 bytes",
        "Modified   2026-04-17 12:20:30",
        "Archive    Member, saved only as a new file",
    ] {
        assert!(shown.contains(line), "{line} is missing in {shown}");
    }
}

#[test]
fn a_names_file_for_a_member_goes_beside_the_archive() {
    let archives = Archives::new();
    let archive = archives.path("tools.zip");
    let source = member_of(&archive, "HELLO.EXE");
    let prompt =
        name_transfer::Prompt::new(name_transfer::Transfer::Store, None, source.path(), None);
    assert_eq!(prompt.draft(), archive.with_file_name("HELLO.names"));
}
