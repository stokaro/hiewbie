//! An earlier edit that never reached the file: what it changed, and whether
//! to go on with it. A save leaves such an edit in files beside the document,
//! an interrupted visit leaves a draft.

use std::io;
use std::path::{Path, PathBuf};

use hiewbie::file::{
    FileSource, Recovery, SaveError, UnfinishedState, recovery_pending, set_record_aside,
    unfinished_files,
};
use hiewbie_core::codepage::pc_glyph;
use hiewbie_core::formats::FileRange;
use hiewbie_core::patch::PatchPlan;
use hiewbie_core::{
    ByteSource, Command, Document, Editor, Error, FileOffset, LiteralReplacement, MAX_READ_BYTES,
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Paragraph},
};

use super::file_history::FileSession;
use super::modal_keys::{self, HELP_KEYS};
use super::pending::Choice;
use super::render::{self, BASE, ERROR_PANEL};
use super::save::confirms_with_y;
use super::{Help, HelpTopic, KeyCode, KeyEvent, KeyModifiers, SaveDisplay, Ui};
use super::{is_control_char, symbol_info::wrap};

pub(super) const NOTICE: &str = "An earlier edit was not saved. F3 shows it";
pub(super) const READ_ONLY_NOTICE: &str =
    "An earlier edit was not saved. Reopen without --read-only to review it";
const NOTHING_KEPT: &str = "The earlier edit is erased. The file is as it was";

const REMOVED: Style = Style::new().fg(Color::LightRed).bg(Color::Blue);
const ADDED: Style = Style::new().fg(Color::LightYellow).bg(Color::Blue);
const OFFSET: Style = Style::new().fg(Color::Cyan).bg(Color::Blue);
const BYTES: Style = Style::new().fg(Color::LightCyan).bg(Color::Blue);

/// A narrow and a wide Hex row.
const WIDTHS: [usize; 2] = [8, 16];
const MAX_PAIRS: usize = 512;
/// The longest line of the question.
const MIN_WIDTH: u16 = 48;
/// A Help row that an 80-column screen shows completely.
const HELP_WIDTH: usize = 62;

/// A byte of a row, and whether the edit changed it.
type Cell = (u8, bool);

/// One Hex row before and after the edit.
struct Pair {
    offset: u64,
    /// What moved the bytes after it, for a change of the length.
    note: Option<String>,
    was: Vec<Cell>,
    now: Vec<Cell>,
}

impl Pair {
    const fn height(&self) -> usize {
        2 + self.note.is_some() as usize
    }
}

/// The changes of an edit, as rows for both widths.
pub(super) struct ChangeList {
    pairs: [Vec<Pair>; 2],
    /// Rows above [`MAX_PAIRS`].
    left_out: [u64; 2],
    changed: u64,
    lengths: [u64; 2],
    first: usize,
    /// Rows that the last frame showed completely.
    page: usize,
}

/// The form of a Windows path that the Explorer opens. The system answers with
/// `\\?\C:\folder` or `\\?\UNC\server\share`.
pub(super) fn explorer_path(path: &str) -> String {
    match path.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.to_owned(),
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(share) => format!(r"\\{share}"),
            None => path.to_owned(),
        },
        None => path.to_owned(),
    }
}

/// `path` as a shell argument, short below the home directory.
pub(super) fn shell_path(path: &Path, home: Option<&Path>) -> String {
    let quoted = |text: String| {
        let plain = |character: char| character.is_alphanumeric() || "/._-+,@".contains(character);
        if text.chars().all(plain) {
            text
        } else {
            format!("'{}'", text.replace('\'', r"'\''"))
        }
    };
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", quoted(rest.display().to_string())),
        None => quoted(path.display().to_string()),
    }
}

fn plural(count: u64, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

fn read_row<S: ByteSource>(
    document: &mut Document<S>,
    original: bool,
    offset: u64,
    width: usize,
) -> Result<Vec<u8>, Error> {
    let mut row = vec![0; width];
    let at = FileOffset::new(offset);
    let length = if original {
        document.read_source_at(at, &mut row)?
    } else {
        document.read_at(at, &mut row)?
    };
    row.truncate(length);
    Ok(row)
}

impl ChangeList {
    /// Read the changed rows of an edited document. `originals` replaces the
    /// bytes of a source that already holds a part of the edit.
    pub(super) fn read<S: ByteSource>(
        document: &mut Document<S>,
        originals: &[(u64, Vec<u8>)],
    ) -> Result<Self, Error> {
        let plan = PatchPlan::new(document)?;
        // A source that has a part of the edit does not differ there.
        let ranges: Vec<_> = if originals.is_empty() {
            let place = |range: FileRange| (range.offset.get(), range.len);
            plan.ranges()
                .iter()
                .map(|range| (place(range.original), place(range.current)))
                .collect()
        } else {
            originals
                .iter()
                .map(|(offset, bytes)| (*offset, bytes.len() as u64))
                .map(|place| (place, place))
                .collect()
        };
        let mut list = Self {
            pairs: [Vec::new(), Vec::new()],
            left_out: [0; 2],
            changed: 0,
            lengths: [plan.source_len(), plan.target_len()],
            first: 0,
            page: 1,
        };
        for (old, new) in &ranges {
            list.changed = list.changed.saturating_add(old.1.max(new.1));
        }
        for (index, width) in WIDTHS.into_iter().enumerate() {
            for &(old, new) in &ranges {
                list.add(document, index, width, old, new, originals)?;
            }
        }
        Ok(list)
    }

    fn add<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        index: usize,
        width: usize,
        (start, removed): (u64, u64),
        (target, inserted): (u64, u64),
        originals: &[(u64, Vec<u8>)],
    ) -> Result<(), Error> {
        let lead = (start % width as u64).min(target);
        let mut row = 0;
        // Bytes that keep their length take every row. A change of the length
        // shows its first row, since all later bytes move.
        while row == 0 || removed == inserted && row * width as u64 - lead < removed {
            let offset = start - lead + row * width as u64;
            let edited = target - lead + row * width as u64;
            row += 1;
            let pairs = &mut self.pairs[index];
            if removed == inserted
                && pairs
                    .last()
                    .is_some_and(|pair| pair.note.is_none() && pair.offset == offset)
            {
                continue;
            }
            if pairs.len() == MAX_PAIRS {
                self.left_out[index] += 1;
                continue;
            }
            let mut was = read_row(document, true, offset, width)?;
            for (at, bytes) in originals {
                for (byte, position) in was.iter_mut().zip(offset..) {
                    if let Some(old) = position
                        .checked_sub(*at)
                        .and_then(|index| bytes.get(index as usize))
                    {
                        *byte = *old;
                    }
                }
            }
            let now = read_row(document, false, edited, width)?;
            let pair = if removed == inserted {
                let differs = |index: usize| was.get(index) != now.get(index);
                if (0..was.len().max(now.len())).all(|index| !differs(index)) {
                    continue;
                }
                let marked = |row: &[u8]| {
                    row.iter()
                        .enumerate()
                        .map(|(index, &byte)| (byte, differs(index)))
                        .collect()
                };
                Pair {
                    offset,
                    note: None,
                    was: marked(&was),
                    now: marked(&now),
                }
            } else {
                let marked = |row: &[u8], length: u64| {
                    row.iter()
                        .zip(0..)
                        .map(|(&byte, index)| (byte, (lead..lead + length).contains(&index)))
                        .collect()
                };
                Pair {
                    offset,
                    note: Some(match (removed, inserted) {
                        (0, count) => format!("{} inserted at {start:08X}", plural(count, "byte")),
                        (count, 0) => format!("{} deleted at {start:08X}", plural(count, "byte")),
                        (old, new) => {
                            format!("{} replaced with {new} at {start:08X}", plural(old, "byte"))
                        }
                    }),
                    was: marked(&was, removed),
                    now: marked(&now, inserted),
                }
            };
            pairs.push(pair);
        }
        Ok(())
    }

    fn summary(&self) -> String {
        let changed = plural(self.changed, "byte");
        let [old, new] = self.lengths;
        if old == new {
            format!("It changed {changed}:")
        } else {
            format!("It changed {changed}, length {old:X} \u{2192} {new:X}h:")
        }
    }

    /// The rows that the complete list needs.
    fn height(&self, index: usize) -> usize {
        let pairs = &self.pairs[index];
        pairs.iter().map(Pair::height).sum::<usize>() + pairs.len().saturating_sub(1)
    }

    /// The first pair of the last page.
    fn last_first(&self, index: usize, room: usize) -> usize {
        let mut used = 0;
        let pairs = &self.pairs[index];
        for (first, pair) in pairs.iter().enumerate().rev() {
            used += pair.height() + usize::from(first + 1 < pairs.len());
            if used > room {
                return (first + 1).min(pairs.len() - 1);
            }
        }
        0
    }

    fn scroll(&mut self, code: KeyCode) {
        self.first = match code {
            KeyCode::Up => self.first.saturating_sub(1),
            KeyCode::Down => self.first + 1,
            KeyCode::PageUp => self.first.saturating_sub(self.page),
            KeyCode::PageDown => self.first + self.page,
            KeyCode::Home => 0,
            // The next frame stops at the last page.
            KeyCode::End => usize::MAX,
            _ => return,
        };
    }

    /// Draw the pairs that fit and return their place in the list.
    fn render(&mut self, frame: &mut Frame<'_>, area: Rect, wide: bool) -> Option<String> {
        let index = usize::from(wide);
        let width = WIDTHS[index];
        self.first = self
            .first
            .min(self.last_first(index, usize::from(area.height)));
        let pairs = &self.pairs[index];
        let digits = pairs
            .last()
            .map_or(8, |pair| format!("{:08X}", pair.offset).len());
        let gap = if usize::from(area.width) >= digits + 4 * width + 11 {
            "  "
        } else {
            " "
        };
        frame.render_widget(Block::default().style(BASE), area);
        let mut y = area.y;
        let mut shown = 0;
        for pair in &pairs[self.first.min(pairs.len())..] {
            let height = pair.height() as u16;
            if y + height > area.bottom() {
                break;
            }
            let rows = [
                (
                    format!("{:0digits$X}", pair.offset),
                    "was",
                    &pair.was,
                    REMOVED,
                ),
                (" ".repeat(digits), "now", &pair.now, ADDED),
            ];
            for (offset, label, cells, marked) in rows {
                let mut line = vec![
                    Span::styled(offset, OFFSET),
                    Span::raw(gap),
                    Span::styled(label, BASE),
                    Span::raw(gap),
                ];
                hex_spans(&mut line, cells, width, marked);
                line.push(Span::raw(gap));
                line.extend(cells.iter().map(|&(byte, changed)| {
                    Span::styled(
                        pc_glyph(byte).to_string(),
                        if changed { marked } else { BYTES },
                    )
                }));
                frame.render_widget(
                    Paragraph::new(Line::from(line)).style(BASE),
                    Rect::new(area.x, y, area.width, 1),
                );
                y += 1;
            }
            if let Some(note) = &pair.note {
                let indent = " ".repeat(digits + gap.len());
                frame.render_widget(
                    Paragraph::new(format!("{indent}{note}")).style(BASE),
                    Rect::new(area.x, y, area.width, 1),
                );
                y += 1;
            }
            shown += 1;
            y += 1;
        }
        self.page = shown.max(1);
        let total = pairs.len() as u64 + self.left_out[index];
        (shown as u64 != total).then(|| {
            format!(
                "\u{2191}\u{2193} {}-{} of {total}",
                self.first + 1,
                self.first + shown
            )
        })
    }
}

/// `4D 5A 90 00-03 00`, as in Hex.
fn hex_spans(line: &mut Vec<Span<'_>>, cells: &[Cell], width: usize, marked: Style) {
    for index in 0..width {
        let next = cells.get(index);
        if index > 0 {
            line.push(Span::styled(
                if index % 4 == 0 && next.is_some() {
                    "-"
                } else {
                    " "
                },
                BYTES,
            ));
        }
        line.push(match next {
            Some(&(byte, changed)) => {
                Span::styled(format!("{byte:02X}"), if changed { marked } else { BYTES })
            }
            None => Span::raw("  "),
        });
    }
}

/// Whether two edits of one file lead to the same bytes.
pub(super) fn is_same_edit<S: ByteSource, T: ByteSource>(
    first: &mut Document<S>,
    second: &mut Document<T>,
) -> bool {
    same_edit(first, second).unwrap_or(false)
}

fn same_edit<S: ByteSource, T: ByteSource>(
    first: &mut Document<S>,
    second: &mut Document<T>,
) -> Result<bool, Error> {
    let plans = [PatchPlan::new(first)?, PatchPlan::new(second)?];
    let in_place = |plan: &PatchPlan| {
        plan.ranges()
            .iter()
            .all(|range| range.original.len == range.current.len)
    };
    if first.len() != second.len()
        || plans[0].ranges() != plans[1].ranges() && !plans.iter().all(in_place)
    {
        return Ok(false);
    }
    let mut left = vec![0; MAX_READ_BYTES];
    let mut right = vec![0; MAX_READ_BYTES];
    for range in plans.iter().flat_map(PatchPlan::ranges) {
        let mut offset = range.current.offset.get();
        let end = offset + range.current.len;
        while offset < end {
            let count = (end - offset).min(MAX_READ_BYTES as u64) as usize;
            let at = FileOffset::new(offset);
            if first.read_at(at, &mut left[..count])? != count
                || second.read_at(at, &mut right[..count])? != count
                || left[..count] != right[..count]
            {
                return Ok(false);
            }
            offset += count as u64;
        }
    }
    Ok(true)
}

/// The words of the keys, the dialogs and the core for a read-only document.
pub(super) fn is_read_only_refusal(text: &str) -> bool {
    [
        "The document is open read-only",
        "The document is read-only",
    ]
    .iter()
    .any(|refusal| refusal.eq_ignore_ascii_case(text))
}

/// What the user did when the question came up.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Attempt {
    /// F3, which `N` goes on with.
    Edit,
    /// Another command that changes bytes. It can be repeated after `N`.
    Command,
}

enum Kind {
    /// The draft of an interrupted visit. The question comes with the file.
    Draft,
    /// A save that left its files beside the document.
    Save(UnfinishedState),
    /// The files of the save cannot be used.
    Unreadable(String),
}

pub(super) struct Review {
    kind: Kind,
    changes: Option<ChangeList>,
    /// The user started an edit, so `N` goes on with it.
    edit: bool,
    /// Why F9 stopped, when that happened in this visit.
    stopped: Option<String>,
    files: Vec<PathBuf>,
    pub(super) help: Option<Help>,
    /// Whether the last frame showed the complete question.
    pub(super) shown: bool,
}

impl Review {
    pub(super) fn draft(changes: Option<ChangeList>, files: Vec<PathBuf>) -> Self {
        Self {
            kind: Kind::Draft,
            changes,
            edit: false,
            stopped: None,
            files,
            help: None,
            shown: false,
        }
    }

    pub(super) const fn is_draft(&self) -> bool {
        matches!(self.kind, Kind::Draft)
    }

    /// Whether the changes can be opened again.
    const fn resumes(&self) -> bool {
        match self.kind {
            Kind::Draft => true,
            Kind::Save(UnfinishedState::Ready | UnfinishedState::PartlyWritten) => {
                self.changes.is_some()
            }
            Kind::Save(_) | Kind::Unreadable(_) => false,
        }
    }

    pub(super) fn key(&mut self, key: KeyEvent) -> Option<Choice> {
        use ratatui::crossterm::event::KeyEventKind;

        if key.kind != KeyEventKind::Press {
            return None;
        }
        let key = Help::route_key(&mut self.help, key)?;
        let plain = matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Esc => Some(Choice::Skip),
            _ if is_control_char(key, 'c') => Some(Choice::Skip),
            _ if !self.shown => None,
            _ if modal_keys::action(HELP_KEYS, key).is_some() => {
                self.help = Some(self.files_help());
                None
            }
            _ if !plain => None,
            KeyCode::Char('c' | 'C') => Some(Choice::Skip),
            KeyCode::Char('n' | 'N') => Some(Choice::Discard),
            _ if confirms_with_y(key) => self.resumes().then_some(Choice::Resume),
            code => {
                if let Some(changes) = &mut self.changes {
                    changes.scroll(code);
                }
                None
            }
        }
    }

    /// Where the files of the earlier edit are, and how to see them.
    fn files_help(&self) -> Help {
        let mut lines = Vec::new();
        if let Some(folder) = self.files.first().and_then(|file| file.parent()) {
            let home = std::env::var_os("HOME").filter(|_| cfg!(unix));
            let mut add = |title: &str, texts: &mut dyn Iterator<Item = String>| {
                lines.push(title.to_owned());
                for text in texts {
                    let wrapped = wrap(&text, HELP_WIDTH - 2);
                    lines.extend(wrapped.iter().map(|line| format!("  {line}")));
                }
                lines.push(String::new());
            };
            let names = self.files.iter().filter_map(|file| file.file_name());
            let mut shown = folder.display().to_string();
            if cfg!(windows) {
                shown = explorer_path(&shown);
            }
            add("Folder", &mut std::iter::once(shown));
            add(
                "Files",
                &mut names.map(|name| name.to_string_lossy().into_owned()),
            );
            if cfg!(unix) {
                let mut ways = vec![
                    "Their names start with a dot, so most programs hide them.".to_owned(),
                    format!(
                        "Terminal: ls -la {}",
                        shell_path(folder, home.as_deref().map(Path::new))
                    ),
                ];
                if cfg!(target_os = "macos") {
                    ways.push("Finder: open the folder and press Cmd+Shift+. (period)".into());
                }
                add("How to see them", &mut ways.into_iter());
            }
            lines.push("The answer No erases them.".into());
            lines.push(String::new());
        }
        Help::new(HelpTopic::UnfinishedEdit).with_notes("Files of the earlier edit".into(), &lines)
    }

    fn heading(&self, width: usize) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(reason) = &self.stopped {
            lines.push("F9 did not save the file:".into());
            lines.extend(wrap(reason, width).into_iter().take(3));
        } else {
            lines.push(match self.kind {
                Kind::Save(UnfinishedState::PartlyWritten) => {
                    "The last save stopped while it wrote the file.".into()
                }
                _ => "An earlier edit of this file was not saved.".into(),
            });
        }
        match (&self.kind, &self.changes) {
            (Kind::Unreadable(reason), _) => {
                lines.push("Its files cannot be read:".into());
                lines.extend(wrap(reason, width).into_iter().take(3));
            }
            (Kind::Save(UnfinishedState::SourceChanged), _) => {
                lines.push("The file changed after it, so it does not fit.".into());
                lines.push("To write the whole edited file to OUT:".into());
                lines.push("hiewbie --recover-copy OUT FILE".into());
            }
            (Kind::Draft, None) => lines.push("It is too large to show here.".into()),
            (_, None) => {
                lines.push("It is too large to open here. To write it to OUT:".into());
                lines.push("hiewbie --recover-copy OUT FILE".into());
            }
            (_, Some(changes)) => lines.push(changes.summary()),
        }
        lines
    }

    fn answers(&self) -> Vec<&'static str> {
        let mut lines = Vec::new();
        if self.resumes() {
            lines.push("Yes     go on with these changes; F9 saves them");
        }
        lines.push(match self.kind {
            Kind::Unreadable(_) => "No      put its files aside and start over",
            Kind::Save(UnfinishedState::PartlyWritten) => {
                "No      put the old bytes back and start over"
            }
            _ => "No      start over; the earlier edit is erased",
        });
        lines.push(if self.is_draft() {
            "Cancel  keep it; no crash recovery in this visit"
        } else {
            "Cancel  do not edit; the earlier edit is kept"
        });
        lines
    }

    /// Draw the window and return its close box.
    pub(super) fn render(&mut self, frame: &mut Frame<'_>, area: Rect) -> Rect {
        const MARGINS: u16 = 6;
        // The title, the borders with their margins and the key bar.
        const OTHER_ROWS: u16 = 6;
        let wide = area.width >= 96;
        let hex = 4 * WIDTHS[usize::from(wide)] as u16 + 19;
        let width = hex.min(area.width.saturating_sub(MARGINS)).max(MIN_WIDTH);
        let heading = self.heading(usize::from(width));
        let answers = self.answers();
        let fixed = (heading.len() + answers.len()) as u16;
        // At least one changed row, before and after.
        let least = OTHER_ROWS + fixed + 2 * self.changes.is_some() as u16;
        self.shown = area.width >= MIN_WIDTH + MARGINS && area.height >= least;
        if !self.shown {
            let size = format!("Resize to {}x{least}", MIN_WIDTH + MARGINS);
            return render::render_answers(frame, area, &[&size], "Esc keeps the earlier edit");
        }
        let room = area.height - OTHER_ROWS - fixed;
        let list = self
            .changes
            .as_ref()
            .map_or(0, |changes| changes.height(usize::from(wide)));
        let most = if room < 4 { room } else { room - 1 };
        let list = match u16::try_from(list) {
            Ok(list) if list <= most => list,
            // Whole rows with a blank line between them.
            _ => (most + 1) / 3 * 3 - 1,
        };
        let blank = (room > list) as u16;
        let title = if self.resumes() {
            " (Y)es, (N)o or (C)ancel ? "
        } else {
            " (N)o or (C)ancel ? "
        };
        let surface = render::bottom_title_surface(
            frame,
            area,
            width + MARGINS,
            fixed + list + blank + 4,
            Line::from(title).centered(),
            ERROR_PANEL,
        );
        let body = surface.content;
        let mut y = body.y;
        let text = |frame: &mut Frame<'_>, line: &str, y: u16| {
            frame.render_widget(
                Paragraph::new(line.to_owned()).style(ERROR_PANEL),
                Rect::new(body.x, y, body.width, 1),
            );
        };
        for line in &heading {
            text(frame, line, y);
            y += 1;
        }
        let place = self.changes.as_mut().and_then(|changes| {
            changes.render(frame, Rect::new(body.x, y, body.width, list), wide)
        });
        y += list;
        if let Some(place) = place.filter(|_| blank > 0) {
            frame.render_widget(
                Paragraph::new(Line::from(place).right_aligned()).style(ERROR_PANEL),
                Rect::new(body.x, y, body.width, 1),
            );
        }
        y += blank;
        for line in answers {
            text(frame, line, y);
            y += 1;
        }
        surface.close
    }
}

/// The document with the edits of a save, apart from the open one.
fn edited(path: &Path, edits: &[LiteralReplacement]) -> io::Result<Editor<FileSource>> {
    let mut editor = Editor::new(Document::new(FileSource::open(path)?), false);
    editor.resume_edits(edits).map_err(io::Error::other)?;
    Ok(editor)
}

fn is_missing(error: &SaveError) -> bool {
    matches!(error, SaveError::Io(error) if error.kind() == io::ErrorKind::NotFound)
}

impl Ui<FileSource> {
    /// Ask about an earlier edit when its turn has come: a draft with the
    /// file, a save at the first attempt to edit or after it stopped.
    pub(super) fn open_reviews(&mut self, files: &FileSession) {
        if self.stopped_save.is_some() && self.save_display.is_none() {
            self.review_stopped_save();
        }
        if let Some(attempt) = self.review_requested.take() {
            self.review_unfinished(files, attempt == Attempt::Edit);
        }
        if self.save_display.is_none() {
            self.open_pending();
        }
    }

    fn path(&self) -> PathBuf {
        self.editor.document().source().path().to_path_buf()
    }

    /// Ask about the earlier edit before a new one starts.
    fn review_unfinished(&mut self, files: &FileSession, edit: bool) {
        let path = self.path();
        // Someone can have removed the files since the document was opened.
        if matches!(recovery_pending(&path), Ok(false)) {
            self.start_over(files, None, edit);
            return;
        }
        let review = match self.read_unfinished(&path) {
            Ok(None) => {
                self.start_over(files, None, edit);
                return;
            }
            Ok(Some((state, changes))) => (Kind::Save(state), changes),
            Err(SaveError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {
                self.notice("Another hiewbie is still saving this file");
                return;
            }
            Err(error) => (Kind::Unreadable(error.to_string()), None),
        };
        self.show_unfinished(&path, review, edit, None);
    }

    fn show_unfinished(
        &mut self,
        path: &Path,
        (kind, changes): (Kind, Option<ChangeList>),
        edit: bool,
        stopped: Option<String>,
    ) {
        self.cancel_macro();
        self.save_display = Some(SaveDisplay::Unfinished(Box::new(Review {
            kind,
            changes,
            edit,
            stopped,
            files: unfinished_files(path).unwrap_or_default(),
            help: None,
            shown: false,
        })));
    }

    /// The state of the save and its changes. A save that reached the file
    /// needs no question: only its record is removed.
    fn read_unfinished(
        &self,
        path: &Path,
    ) -> Result<Option<(UnfinishedState, Option<ChangeList>)>, SaveError> {
        let recovery = Recovery::open(path)?;
        let edit = recovery.review()?;
        if edit.state == UnfinishedState::Saved {
            recovery.clear()?;
            return Ok(None);
        }
        let changes = match &edit.edits {
            Some(edits) => {
                let mut editor = edited(path, edits)?;
                Some(ChangeList::read(editor.document_mut(), &edit.originals)?)
            }
            None => None,
        };
        Ok(Some((edit.state, changes)))
    }

    /// F9 stopped and left the edit in its files. Leave the edit of the old
    /// revision and offer the same changes for the file as it is now.
    fn review_stopped_save(&mut self) {
        let Some(reason) = self.stopped_save.take() else {
            return;
        };
        let path = self.path();
        let Ok(Some((state, changes))) = self.read_unfinished(&path) else {
            return;
        };
        let Ok(source) = FileSource::open(&path) else {
            return;
        };
        self.cancel_or_exit();
        if self.editor.is_editing() {
            return;
        }
        // The draft of this edit goes with it, as after any discarded edit.
        self.record_pending();
        self.pending_journal = None;
        self.editor.complete_save(source);
        self.editor.set_read_only(true);
        self.recovery_on_open = true;
        self.hint(NOTICE);
        let review = (Kind::Save(state), changes);
        self.show_unfinished(&path, review, false, Some(reason));
    }

    pub(super) fn settle_review(&mut self, choice: Choice, files: &FileSession) {
        let Some(SaveDisplay::Unfinished(review)) = &self.save_display else {
            return;
        };
        if review.is_draft() {
            self.review_pending(choice);
            return;
        }
        let edit = review.edit;
        let unreadable = matches!(review.kind, Kind::Unreadable(_));
        self.save_display = None;
        let result = match choice {
            Choice::Skip => {
                self.notice("Not editing. The earlier edit is kept; F3 shows it again");
                return;
            }
            Choice::Resume => self.resume_unfinished(files),
            Choice::Discard if unreadable => self.set_unfinished_aside(files, edit),
            Choice::Discard => self.erase_unfinished(files, edit),
        };
        if let Err(error) = result {
            self.notice(format!("The earlier edit is kept: {error}"));
        }
    }

    /// Put the original bytes back where the save already wrote new ones.
    fn restore_unfinished(
        &mut self,
        path: &Path,
        recovery: &Recovery,
        state: UnfinishedState,
    ) -> Result<(), SaveError> {
        if state == UnfinishedState::PartlyWritten {
            recovery.restore_original()?;
            self.editor.complete_save(FileSource::open(path)?);
        }
        Ok(())
    }

    fn resume_unfinished(&mut self, files: &FileSession) -> Result<(), SaveError> {
        let path = self.path();
        let recovery = Recovery::open(&path)?;
        let edit = recovery.review()?;
        recovery.verify_edit()?;
        let edits = edit.edits.ok_or(SaveError::Unsupported(
            "its changes do not fit this file any more",
        ))?;
        self.restore_unfinished(&path, &recovery, edit.state)?;
        let length = self.editor.document().len();
        let format = self.editor.executable().map(|image| image.format);
        self.editor.set_read_only(false);
        if let Err(error) = self.editor.resume_edits(&edits) {
            self.editor.set_read_only(true);
            return Err(error.into());
        }
        self.recovery_on_open = false;
        // A window can have asked for the edit, but the changes open in Hex.
        self.dialog = None;
        files.attach_records(self);
        let kept = self.replace_draft();
        self.accept_structural_edit(length, true, format);
        if let Some(first) = edits.first() {
            self.dispatch(Command::Goto(first.offset));
        }
        self.notice(kept.unwrap_or("Earlier edit is open again | F9 saves | Esc discards"));
        // The draft has the changes before their first files go.
        self.record_pending();
        recovery.erase()
    }

    fn erase_unfinished(&mut self, files: &FileSession, edit: bool) -> Result<(), SaveError> {
        let path = self.path();
        let recovery = match Recovery::open(&path) {
            Err(error) if is_missing(&error) => {
                self.start_over(files, None, edit);
                return Ok(());
            }
            recovery => recovery?,
        };
        let mut erased = None;
        if let Ok(unfinished) = recovery.review() {
            self.restore_unfinished(&path, &recovery, unfinished.state)?;
            erased = unfinished
                .edits
                .and_then(|edits| edited(&path, &edits).ok());
        }
        recovery.erase()?;
        self.start_over(files, erased, edit);
        Ok(())
    }

    fn set_unfinished_aside(&mut self, files: &FileSession, edit: bool) -> Result<(), SaveError> {
        let path = self.path();
        // A readable record can still lack its edited copy. Then nothing is
        // left to keep.
        if let Ok(recovery) = Recovery::open(&path) {
            recovery.erase()?;
            self.start_over(files, None, edit);
            return Ok(());
        }
        let aside = set_record_aside(&path)?;
        self.start_over(files, None, edit);
        self.notice(format!("Put aside: {}", aside.display()));
        Ok(())
    }

    /// The file has no earlier edit any more. Its draft goes too, unless it
    /// holds something else; that is a question of its own.
    fn start_over(
        &mut self,
        files: &FileSession,
        mut erased: Option<Editor<FileSource>>,
        edit: bool,
    ) {
        self.recovery_on_open = false;
        self.editor.set_read_only(false);
        self.hint(NOTHING_KEPT);
        files.attach_records(self);
        self.offer_draft(erased.as_mut().map(Editor::document_mut));
        if edit && self.save_display.is_none() {
            self.begin_edit_or_text_patch();
        }
    }
}
