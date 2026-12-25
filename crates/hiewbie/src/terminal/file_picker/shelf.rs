//! The list of a folder in an archive.

use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::iter::Peekable;
use std::path::PathBuf;

use hiewbie::archive::{Modified, PREFIX_BYTES, Row, RowKind, is_archive, system_time};
use hiewbie_core::FileOffset;
use ratatui::Terminal;

use super::*;

/// The packed size takes the place of the file attributes.
const DETAILS_WIDTH: usize = 10;
const HEADING: &str = "Packed";

/// The next rows of the archive, after the row that leaves the folder.
pub(super) fn page(rows: &mut Peekable<std::vec::IntoIter<Row>>) -> Vec<Entry> {
    std::iter::once(Entry::up(HEADING))
        .chain(rows.by_ref().take(MAX_ENTRIES).map(entry))
        .collect()
}

fn entry(row: Row) -> Entry {
    let name = OsString::from(row.name);
    Entry {
        size: row.size,
        modified: row.modified.and_then(system_time),
        clock_time: matches!(row.modified, Some(Modified::Clock(_))),
        details: row
            .packed
            .filter(|_| row.kind == RowKind::File)
            .map_or_else(String::new, |size| {
                format!("{:>DETAILS_WIDTH$}", size_cell(size, false))
            }),
        hidden: attributes::is_hidden_name(&name),
        ..Entry::new(
            name,
            match row.kind {
                RowKind::File => EntryKind::File,
                RowKind::Folder => EntryKind::Directory,
                RowKind::Other => EntryKind::Other,
            },
        )
    }
}

impl FilePicker {
    /// What Enter does with an archive, before the user answers.
    pub(super) fn purpose(&self) -> Purpose {
        self.archives.purpose()
    }

    /// The path in the caption. Ctrl+F1 to Ctrl+F7 store it.
    pub(super) fn location(&self) -> PathBuf {
        self.shelf
            .as_ref()
            .map_or_else(|| self.directory.clone(), Shelf::path)
    }

    pub(super) fn details_width(&self) -> usize {
        if self.shelf.is_some() {
            DETAILS_WIDTH
        } else {
            attributes::WIDTH
        }
    }

    pub(super) fn show_shelf(&mut self, shelf: Shelf, selection: Option<&OsStr>) {
        if let Some(directory) = shelf.file().parent() {
            self.directory = directory.to_owned();
        }
        let rows = Remaining::Archive(shelf.rows().into_iter().peekable());
        self.load_page(Place::Archive(shelf), rows, selection, false);
    }

    /// Go to a stored location, which can be in an archive.
    pub(super) fn visit(&mut self, location: PathBuf) -> Action {
        self.go_to(location, None)
    }

    /// Alt+F4 reads the directory or the archive again.
    pub(super) fn reread(&mut self) -> Action {
        if self.shelf.is_none() {
            self.reload();
            return Action::Continue;
        }
        let selection = self.selected_name().map(OsStr::to_owned);
        self.go_to(self.location(), selection)
    }

    fn go_to(&mut self, location: PathBuf, selection: Option<OsString>) -> Action {
        if !location.is_dir()
            && let Some(opening) = Opening::inside(&location, Purpose::List)
        {
            return Action::Follow {
                opening: Box::new(opening),
                selection,
            };
        }
        self.load_directory(location, selection.as_deref());
        Action::Continue
    }

    /// Enter in an archive.
    pub(super) fn open_row(&mut self) -> Action {
        let Some((entry, mut shelf)) = self
            .order
            .get(self.selected)
            .map(|index| &self.entries[*index])
            .zip(self.shelf.clone())
        else {
            return Action::Continue;
        };
        let name = entry.name.to_string_lossy().into_owned();
        match entry.kind {
            EntryKind::Up => match shelf.leave() {
                Some(name) => self.show_shelf(shelf, Some(OsStr::new(&name))),
                None => {
                    let archive = shelf.file().file_name().map(OsStr::to_owned);
                    self.load_directory(self.directory.clone(), archive.as_deref());
                }
            },
            EntryKind::Directory => {
                shelf.enter(&name);
                self.show_shelf(shelf, None);
            }
            EntryKind::File => {
                return Action::Follow {
                    opening: Box::new(shelf.open(&name, self.purpose())),
                    selection: None,
                };
            }
            EntryKind::Other => {
                self.error = Some(format!(
                    "{}: a link or a device has no bytes in the archive",
                    entry.display
                ));
            }
        }
        Action::Continue
    }

    /// Alt+F7 and Alt+F8 on the selected row.
    pub(super) fn open_selected_as(&mut self, purpose: Purpose) -> Action {
        let Some(entry) = self
            .order
            .get(self.selected)
            .map(|index| &self.entries[*index])
            .filter(|entry| entry.kind == EntryKind::File)
        else {
            self.error = Some("Select a file".into());
            return Action::Continue;
        };
        let opening = match &self.shelf {
            Some(shelf) => shelf.open(&entry.name.to_string_lossy(), purpose),
            None => Opening::file(self.directory.join(&entry.name), purpose),
        };
        Action::Follow {
            opening: Box::new(opening),
            selection: None,
        }
    }

    /// Follow a path over the list. `None` keeps the list open, in another
    /// place or with an error.
    pub(super) fn follow(
        &mut self,
        terminal: &mut Terminal<EditorBackend<impl Write>>,
        guard: &mut TerminalGuard,
        mut editor: Option<&mut Ui<FileSource>>,
        mut opening: Opening,
        selection: Option<&OsStr>,
    ) -> io::Result<Option<BrowseOutcome>> {
        // Another choice of the document that is open goes back to it. Only an
        // archive has two of them.
        let open = editor
            .as_deref_mut()
            .filter(|ui| ui.editor.document().source().path() == opening.path());
        let same = open.is_some();
        let asks = || {
            opening.purpose() == Purpose::Ask
                && open.is_some_and(|ui| {
                    let mut start = vec![0; PREFIX_BYTES];
                    let read = ui
                        .editor
                        .document_mut()
                        .read_at(FileOffset::new(0), &mut start);
                    read.is_ok_and(|count| is_archive(&start[..count]))
                })
        };
        if same && opening.purpose() != Purpose::List && !asks() {
            return Ok(Some(BrowseOutcome::Close));
        }
        let followed = archive_open::follow(terminal, guard, &mut opening, |frame| {
            self.render_over(frame, editor.as_deref_mut());
        })?;
        match followed {
            Followed::Canceled => Ok(None),
            Followed::Failed(message) => {
                self.error = Some(message);
                Ok(None)
            }
            Followed::Opened(Opened::Archive) => unreachable!("the user has answered"),
            Followed::Opened(Opened::Folder(shelf)) => {
                self.show_shelf(shelf, selection);
                Ok(None)
            }
            Followed::Opened(_) if same => Ok(Some(BrowseOutcome::Close)),
            Followed::Opened(Opened::Member(source)) => Ok(Some(BrowseOutcome::Open {
                source,
                restored: false,
            })),
            Followed::Opened(Opened::File(path)) => {
                self.open(editor, &path, |picker, editor, reserved| {
                    reserved.ask(terminal, guard, |frame| {
                        picker.render_over(frame, editor.as_deref_mut());
                    })
                })
            }
        }
    }
}
