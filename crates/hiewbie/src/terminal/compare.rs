//! Two files one above the other, with their differences (#257). The upper one is
//! the open document with its pending edits. Nothing here changes a file.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hiewbie::file::{FileSource, SaveError};
use hiewbie_core::codepage::pc_glyph;
use hiewbie_core::compare::{
    AlignProgress, Aligned, Alignment, Anchor, AnchorSearch, Difference, DifferenceProgress,
    DifferenceScan, PartKind, Side,
};
use hiewbie_core::{ByteSource, Command, Document, FileOffset, MAX_READ_BYTES, parse_goto};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use super::field::TextField;
use super::help::{Help, HelpTopic};
use super::hex_view::BYTE_BODY;
use super::modal_keys::{self, Bar, Binding};
use super::render::{HEADER, MARK, PANEL, SELECTED, dialog_surface, row};
use super::{Dialog, Ui, UiAction, escaped_native_name, escaped_text, is_control_char};
use crate::compare_output::Report;
use crate::settings::cursor::CaretMode;

const ROW: u64 = 16;
/// A byte with another value in the other file.
const CHANGED: Style = Style::new().fg(Color::White).bg(Color::Red);
const CHANGED_CURSOR: Style = Style::new().fg(Color::Red).bg(Color::White);
/// A byte that the other file does not have.
const ALONE: Style = MARK;
/// One slice of a search, so that keys still arrive.
const SLICE: Duration = Duration::from_millis(20);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Action {
    Help,
    Export,
    Link,
    Anchor,
    Goto,
    Previous,
    Next,
    Forget,
    Refresh,
    Align,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Asking {
    Goto,
    Export,
}

struct Search {
    scan: DifferenceScan,
    backward: bool,
    side: Side,
    /// The offset of the cursor at the start.
    from: u64,
}

/// The work of F10: find the anchors, and then count the differences that they
/// leave. The comparison keeps its anchors until both are done.
enum Align {
    Anchors(Box<AnchorSearch>),
    Count {
        found: Aligned,
        alignment: Alignment,
        scan: DifferenceScan,
        /// Bytes that were changed, removed and inserted.
        bytes: [u64; 3],
    },
}

pub(super) struct Panel {
    pub(super) path: PathBuf,
    right: Document<FileSource>,
    alignment: Alignment,
    /// The offsets in the left and the right file.
    cursor: [u64; 2],
    active: Side,
    /// Both cursors move together.
    linked: bool,
    /// The row of the cursor in each half of the screen, and the rows of a half.
    line: u64,
    lines: u64,
    search: Option<Search>,
    align: Option<Align>,
    /// The difference at the cursor, until the cursor moves.
    shown: Option<Difference>,
    prompt: Option<(Asking, TextField)>,
    message: Option<String>,
    /// A file that changed or went away, until F9 reads it again.
    unread: Option<String>,
    pub(super) help: Option<Help>,
}

const fn index(side: Side) -> usize {
    match side {
        Side::Left => 0,
        Side::Right => 1,
    }
}

/// The key first: the reason can be longer than the row.
fn unread(error: &dyn std::fmt::Display) -> String {
    escaped_text(&format!("F9 reads both files again: {error}"))
}

const fn other(side: Side) -> Side {
    match side {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    }
}

impl Panel {
    fn new(path: PathBuf, right: FileSource, left: u64, cursor: u64) -> Self {
        let right = Document::new(right);
        let alignment = Alignment::new(left, right.len());
        let mut panel = Self {
            path,
            right,
            alignment,
            cursor: [0, 0],
            active: Side::Left,
            linked: true,
            line: 0,
            lines: 1,
            search: None,
            align: None,
            shown: None,
            prompt: None,
            message: None,
            unread: None,
            help: None,
        };
        panel.go(cursor);
        panel
    }

    fn functions(&self) -> Vec<Binding<Action>> {
        if self.help.is_some() || self.searching() {
            return Vec::new();
        }
        let help = Binding::help_key(Action::Help);
        if self.prompt.is_some() {
            return vec![help];
        }
        vec![
            help,
            Binding::new(2, "Export", Action::Export)
                .documented("Write all differences to a JSON file"),
            Binding::new(3, if self.linked { "Unlink" } else { "Link" }, Action::Link)
                .documented("Move both files together, or only the one with the cursor"),
            Binding::new(4, "Anchor", Action::Anchor)
                .documented("Say that the bytes at both cursors belong together"),
            Binding::new(5, "Goto", Action::Goto)
                .documented("Go to an offset of the file with the cursor"),
            Binding::new(6, "PrevDf", Action::Previous)
                .documented("Go to the difference before the cursor"),
            Binding::new(7, "NextDf", Action::Next).documented("Go to the next difference"),
            Binding::new(8, "Forget", Action::Forget)
                .documented("Forget the anchors")
                .disabled_if(self.alignment.anchors().is_empty(), "There are no anchors"),
            Binding::new(9, "Reread", Action::Refresh)
                .documented("Read both files again and keep the place and the anchors"),
            Binding::new(10, "Align", Action::Align)
                .documented("Find inserted and removed bytes, and set anchors behind them"),
        ]
    }

    fn at(&self, side: Side) -> u64 {
        self.cursor[index(side)]
    }

    /// Put the cursor on an offset of the active file. The other file follows
    /// while both are linked.
    fn go(&mut self, offset: u64) {
        self.shown = None;
        let side = self.active;
        let last = |side| self.alignment.length(side).saturating_sub(1);
        let offset = offset.min(last(side));
        let partner = self.alignment.partner(side, offset).min(last(other(side)));
        self.cursor[index(side)] = offset;
        if self.linked {
            self.cursor[index(other(side))] = partner;
        }
    }

    /// Move by rows and keep the place on the screen where it can.
    fn step(&mut self, rows: i64) {
        let here = self.at(self.active);
        let distance = rows.unsigned_abs() * ROW;
        let next = if rows < 0 {
            here.checked_sub(distance)
        } else {
            let end = self.alignment.length(self.active);
            here.checked_add(distance).filter(|next| *next < end)
        };
        if let Some(next) = next {
            self.go(next);
            let line = self.line.saturating_add_signed(rows);
            self.line = line.min(self.lines - 1);
        }
    }

    fn column(&self, side: Side) -> u64 {
        // Linked files show partners above each other.
        let side = if self.linked { Side::Left } else { side };
        self.at(side) % ROW
    }

    /// The first offset of the first row, which can be before the file.
    fn top(&self, side: Side) -> i128 {
        i128::from(self.at(side)) - i128::from(self.column(side)) - i128::from(self.line * ROW)
    }

    fn find(&mut self, backward: bool) {
        let side = self.active;
        let place = self.at(side);
        self.search = Some(Search {
            scan: DifferenceScan::from(&self.alignment, side, place, backward),
            backward,
            side,
            from: place,
        });
        self.message = None;
    }

    /// Show a difference that the search found.
    fn show(&mut self, difference: &Difference) {
        let last = |side| self.alignment.length(side).saturating_sub(1);
        self.cursor = [
            difference.left.min(last(Side::Left)),
            difference.right.min(last(Side::Right)),
        ];
        self.line = self.lines / 2;
        self.shown = Some(*difference);
        let bytes = if difference.length == 1 {
            "byte"
        } else {
            "bytes"
        };
        let what = match difference.kind {
            // After an insertion everything behind it differs, until an anchor
            // pairs the bytes again.
            PartKind::Paired if self.alignment.anchors().is_empty() => {
                let differ = if difference.length == 1 {
                    "differs"
                } else {
                    "differ"
                };
                format!("{} {bytes} {differ} at equal offsets", difference.length)
            }
            PartKind::Paired => format!("{} {bytes} changed", difference.length),
            PartKind::LeftOnly => format!("{} {bytes} only above", difference.length),
            PartKind::RightOnly => format!("{} {bytes} only below", difference.length),
        };
        self.message = Some(what);
    }

    pub(super) fn has_caret(&self) -> bool {
        self.help.is_none() && self.prompt.is_some()
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.prompt
            .as_ref()
            .map_or(CaretMode::Overwrite, |(_, field)| field.caret_mode())
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.prompt
            .as_ref()
            .filter(|_| self.help.is_none())
            .map(|(_, field)| field.limit())
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if let Some((_, field)) = &mut self.prompt {
            self.message = field.paste(data).err().map(str::to_owned);
        }
    }

    /// Whether the search needs time.
    pub(super) const fn searching(&self) -> bool {
        self.search.is_some() || self.align.is_some()
    }
}

/// What F10 did, in one row.
fn aligned_text(found: Aligned, [changed, removed, inserted]: [u64; 3]) -> String {
    let anchors = match found.anchors {
        0 => "No new anchor".to_owned(),
        1 => "1 new anchor".to_owned(),
        count => format!("{count} new anchors"),
    };
    let places = match found.unclear {
        0 => String::new(),
        1 => ", 1 place not clear".to_owned(),
        count => format!(", {count} places not clear"),
    };
    format!("{anchors}: {inserted} bytes inserted, {removed} removed, {changed} changed{places}")
}

impl<S: ByteSource> Ui<S> {
    /// Show the last comparison of this document again, or ask for the other file. The
    /// next file of the command line is the first choice.
    pub(super) fn open_compare_prompt(&mut self, proposal: Option<&Path>) {
        if let Some(panel) = self.compare_return.take() {
            self.resume_compare(panel);
            return;
        }
        let folder = self
            .source_path
            .parent()
            .filter(|folder| !folder.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok());
        let previous = proposal.and_then(Path::to_str);
        self.dialog = Some(Dialog::FileName(Box::new(
            super::file_prompt::FilePrompt::for_compare(previous, folder),
        )));
    }

    /// Open the other file, or say in the prompt why not.
    pub(super) fn open_compare(
        &mut self,
        path: PathBuf,
        prompt: Box<super::file_prompt::FilePrompt>,
    ) {
        match FileSource::open(&path) {
            Ok(right) => {
                let (length, cursor) = (self.editor.document().len(), self.editor.cursor().get());
                let mut panel = Panel::new(path, right, length, cursor);
                panel.message = Some("F7 finds the next difference".into());
                self.dialog = Some(Dialog::Compare(Box::new(panel)));
            }
            Err(error) => {
                let mut prompt = prompt;
                prompt.refuse(&error.to_string());
                self.dialog = Some(Dialog::FileName(prompt));
            }
        }
    }

    /// Show the comparison again after the files were read again.
    pub(super) fn resume_compare(&mut self, mut panel: Box<Panel>) {
        let right = match FileSource::open(&panel.path) {
            Ok(right) => Document::new(right),
            Err(error) => {
                panel.unread = Some(unread(&format!("the lower file: {error}")));
                self.dialog = Some(Dialog::Compare(panel));
                return;
            }
        };
        panel.right = right;
        panel.unread = None;
        let lost = panel
            .alignment
            .resize(self.editor.document().len(), panel.right.len());
        let place = panel.at(panel.active);
        panel.go(place);
        panel.message = Some(match lost {
            0 => "Both files were read again".into(),
            1 => "Read again. 1 anchor has no place any more".into(),
            lost => format!("Read again. {lost} anchors have no place any more"),
        });
        if self.editor.document().is_dirty() {
            panel.message = Some("The lower file was read again. The upper one has edits".into());
        }
        self.dialog = Some(Dialog::Compare(panel));
    }

    pub(super) fn compare_pending(&self) -> bool {
        matches!(&self.dialog, Some(Dialog::Compare(panel)) if panel.searching())
    }

    /// Search for a short time. Returns whether to draw again.
    pub(super) fn step_compare(&mut self) -> bool {
        let Some(Dialog::Compare(panel)) = &mut self.dialog else {
            return false;
        };
        if panel.align.is_some() {
            return self.step_align();
        }
        let Some(mut search) = panel.search.take() else {
            return false;
        };
        let started = Instant::now();
        loop {
            let progress =
                search
                    .scan
                    .step(self.editor.document_mut(), &mut panel.right, MAX_READ_BYTES);
            match progress {
                Ok(DifferenceProgress::Found(difference)) => {
                    let start = match search.side {
                        Side::Left => difference.left,
                        Side::Right => difference.right,
                    };
                    // The cursor is in this difference already.
                    let here = match panel.shown {
                        Some(shown) => shown == difference,
                        None => !search.backward && start == search.from,
                    };
                    if here {
                        continue;
                    }
                    panel.show(&difference);
                    return true;
                }
                Ok(DifferenceProgress::Finished) => {
                    panel.message = Some(
                        if search.backward {
                            "No difference before the cursor"
                        } else {
                            "No difference behind the cursor"
                        }
                        .into(),
                    );
                    return true;
                }
                Ok(DifferenceProgress::Pending(at)) => {
                    if started.elapsed() >= SLICE {
                        panel.message = Some(format!("Comparing at {at:08X}; Esc stops"));
                        panel.search = Some(search);
                        return true;
                    }
                }
                Err(error) => {
                    panel.unread = Some(unread(&error));
                    return true;
                }
            }
        }
    }

    /// Find anchors for a short time. Returns whether to draw again.
    fn step_align(&mut self) -> bool {
        let Some(Dialog::Compare(panel)) = &mut self.dialog else {
            return false;
        };
        let Some(mut align) = panel.align.take() else {
            return false;
        };
        let started = Instant::now();
        let left = self.editor.document_mut();
        while started.elapsed() < SLICE {
            let step =
                match &mut align {
                    Align::Anchors(search) => search
                        .step(left, &mut panel.right, MAX_READ_BYTES)
                        .map(|progress| match progress {
                            AlignProgress::Pending { done, total } => {
                                let percent = u128::from(done) * 100 / u128::from(total.max(1));
                                panel.message =
                                    Some(format!("Looking for insertions: {percent}%; Esc stops"));
                                None
                            }
                            AlignProgress::Finished(found) => Some(found),
                        }),
                    Align::Count {
                        found,
                        alignment,
                        scan,
                        bytes,
                    } => match scan.step(left, &mut panel.right, MAX_READ_BYTES) {
                        Ok(DifferenceProgress::Found(difference)) => {
                            bytes[match difference.kind {
                                PartKind::Paired => 0,
                                PartKind::LeftOnly => 1,
                                PartKind::RightOnly => 2,
                            }] += difference.length;
                            Ok(None)
                        }
                        Ok(DifferenceProgress::Pending(at)) => {
                            panel.message = Some(format!("Comparing at {at:08X}; Esc stops"));
                            Ok(None)
                        }
                        Ok(DifferenceProgress::Finished) => {
                            panel.message = Some(aligned_text(*found, *bytes));
                            panel.alignment = alignment.clone();
                            let place = panel.at(panel.active);
                            panel.go(place);
                            return true;
                        }
                        Err(error) => Err(error),
                    },
                };
            match step {
                Ok(None) => {}
                Ok(Some(found)) => {
                    let Align::Anchors(search) = align else {
                        return true;
                    };
                    let alignment = search.into_alignment();
                    align = Align::Count {
                        found,
                        scan: DifferenceScan::all(&alignment),
                        alignment,
                        bytes: [0; 3],
                    };
                }
                Err(error) => {
                    panel.unread = Some(unread(&error));
                    return true;
                }
            }
        }
        panel.align = Some(align);
        true
    }

    pub(super) fn compare_key(&mut self, mut panel: Box<Panel>, key: KeyEvent) -> UiAction {
        let Some(key) = Help::route_key(&mut panel.help, key) else {
            self.dialog = Some(Dialog::Compare(panel));
            return UiAction::Continue;
        };
        let escape = key.code == KeyCode::Esc || is_control_char(key, 'c');
        if panel.searching() {
            if escape {
                panel.search = None;
                panel.align = None;
                panel.message = Some("The search was stopped".into());
            }
            self.dialog = Some(Dialog::Compare(panel));
            return UiAction::Continue;
        }
        let functions = panel.functions();
        if escape {
            if panel.prompt.take().is_none() {
                self.hint("Alt+D opens the comparison again");
                self.compare_return = Some(panel);
                return UiAction::Continue;
            }
            panel.message = None;
        } else if let Some(result) = modal_keys::action(&functions, key) {
            match result {
                Ok(Action::Refresh) => {
                    self.dialog = Some(Dialog::Compare(panel));
                    return UiAction::RefreshCompare;
                }
                Ok(action) => self.compare_action(&mut panel, action, &functions),
                Err(reason) => panel.message = Some(reason.into()),
            }
        } else if let Some((asking, field)) = &mut panel.prompt {
            if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
                let (asking, text) = (*asking, field.text());
                if let Some(action) = self.accept_compare_text(&mut panel, asking, &text) {
                    self.dialog = Some(Dialog::Compare(panel));
                    return action;
                }
            } else {
                panel.message = field.edit(key).err().map(str::to_owned);
            }
        } else if key.modifiers.is_empty() {
            let here = panel.at(panel.active);
            let length = panel.alignment.length(panel.active);
            let page = panel.lines as i64;
            match key.code {
                KeyCode::Left => panel.go(here.saturating_sub(1)),
                KeyCode::Right => panel.go(here.saturating_add(1)),
                KeyCode::Up => panel.step(-1),
                KeyCode::Down => panel.step(1),
                KeyCode::PageUp => panel.step(-page),
                KeyCode::PageDown => panel.step(page),
                KeyCode::Home => {
                    panel.go(0);
                    panel.line = 0;
                }
                KeyCode::End => {
                    panel.go(length.saturating_sub(1));
                    panel.line = panel.lines - 1;
                }
                KeyCode::Tab => panel.active = other(panel.active),
                KeyCode::Enter => {
                    let place = FileOffset::new(panel.at(Side::Left));
                    if let Ok(action) = self.dispatch_checked(Command::GotoFileTarget(place)) {
                        self.top = place.get();
                        self.notice("Alt+D opens the comparison again");
                        self.compare_return = Some(panel);
                        return action;
                    }
                }
                _ => {}
            }
            panel.message = None;
        }
        self.dialog = Some(Dialog::Compare(panel));
        UiAction::Continue
    }

    fn compare_action(&mut self, panel: &mut Panel, action: Action, functions: &[Binding<Action>]) {
        match action {
            Action::Help => {
                let topic = if panel.prompt.is_some() {
                    HelpTopic::StringInput
                } else {
                    HelpTopic::Compare
                };
                panel.help = Some(Help::new(topic).with_bindings(functions));
            }
            Action::Export => panel.prompt = Some((Asking::Export, TextField::path())),
            Action::Goto => panel.prompt = Some((Asking::Goto, TextField::number())),
            Action::Link => {
                panel.linked = !panel.linked;
                panel.message = Some(if panel.linked {
                    let place = panel.at(panel.active);
                    panel.go(place);
                    "Both files move together".into()
                } else {
                    "Only the file with the cursor moves. F4 pairs the bytes at both cursors".into()
                });
            }
            Action::Anchor => {
                let anchor = Anchor {
                    left: panel.at(Side::Left),
                    right: panel.at(Side::Right),
                };
                let before = panel.alignment.anchors().len();
                panel.message = Some(match panel.alignment.set(anchor) {
                    Ok(()) => {
                        panel.linked = true;
                        let gone = (before + 1).saturating_sub(panel.alignment.anchors().len());
                        let mut text = format!("{:X} belongs to {:X}", anchor.left, anchor.right);
                        if gone > 0 {
                            text.push_str(&format!(
                                ". {gone} other anchors crossed it and are gone"
                            ));
                        }
                        text
                    }
                    Err(error) => error.to_string(),
                });
            }
            Action::Forget => {
                panel.alignment.clear();
                let place = panel.at(panel.active);
                panel.go(place);
                panel.message = Some("Both files begin together again".into());
            }
            Action::Align => {
                panel.align = Some(Align::Anchors(Box::new(AnchorSearch::new(
                    &panel.alignment,
                ))));
                panel.message = None;
            }
            Action::Previous => panel.find(true),
            Action::Next => panel.find(false),
            Action::Refresh => {}
        }
    }

    /// Returns the work of the main loop, if there is some.
    fn accept_compare_text(
        &mut self,
        panel: &mut Panel,
        asking: Asking,
        text: &str,
    ) -> Option<UiAction> {
        match asking {
            Asking::Goto => {
                let here = FileOffset::new(panel.at(panel.active));
                match parse_goto(text, here, panel.alignment.length(panel.active)) {
                    Ok(offset) => {
                        panel.go(offset.get());
                        panel.prompt = None;
                        panel.message = None;
                    }
                    Err(error) => panel.message = Some(escaped_text(&error.to_string())),
                }
                None
            }
            Asking::Export if text.is_empty() => {
                panel.message = Some("Enter the name of a new file".into());
                None
            }
            Asking::Export => Some(UiAction::ExportCompare(PathBuf::from(text))),
        }
    }

    fn finish_compare_export(&mut self, result: Result<(), String>) {
        if let Some(Dialog::Compare(panel)) = &mut self.dialog {
            panel.message = Some(match result {
                Ok(()) => {
                    panel.prompt = None;
                    "The differences are in the file".into()
                }
                Err(error) => escaped_text(&error),
            });
        }
    }

    pub(super) fn render_compare(&mut self, frame: &mut Frame<'_>, area: Rect, panel: &mut Panel) {
        if area.height < 6 || area.width < 20 {
            dialog_surface(frame, area, 18, 3, "Too small", PANEL);
            return;
        }
        // The rows are shorter than the screen, which still has the editor.
        frame.render_widget(Clear, area);
        // Two titles, the message and the bar.
        panel.lines = u64::from((area.height - 4) / 2);
        panel.line = panel.line.min(panel.lines - 1);
        let first =
            (panel.at(panel.active) - panel.column(panel.active).min(panel.at(panel.active))) / ROW;
        panel.line = panel.line.min(first);
        let half = panel.lines as u16;
        let edited = if self.editor.document().is_dirty() {
            " with edits"
        } else {
            ""
        };
        let names = [
            escaped_native_name(self.source_path.file_name().unwrap_or_default()) + edited,
            escaped_native_name(panel.path.file_name().unwrap_or_default()),
        ];
        for (side, name) in [Side::Left, Side::Right].into_iter().zip(names) {
            let at = index(side) as u16 * (half + 1);
            let title = format!(
                " {} {:<40} {:08X} of {:08X}  {}",
                if side == panel.active { '►' } else { ' ' },
                name,
                panel.at(side),
                panel.alignment.length(side),
                match (side, panel.linked, panel.alignment.anchors().len()) {
                    (Side::Left, ..) => String::new(),
                    (_, false, _) => "not linked".into(),
                    (_, _, 0) => "by offset".into(),
                    (_, _, 1) => "1 anchor".into(),
                    (_, _, count) => format!("{count} anchors"),
                }
            );
            let style = if side == panel.active {
                SELECTED
            } else {
                HEADER
            };
            frame.render_widget(Paragraph::new(title).style(style), row(area, at));
            let lines = self.compared_lines(panel, side);
            let body = Rect::new(area.x, area.y + at + 1, area.width, half);
            frame.render_widget(Paragraph::new(lines).style(BYTE_BODY), body);
        }
        let status = Rect::new(
            area.x,
            area.y + 2 * (half + 1),
            area.width,
            area.height - 1 - 2 * (half + 1),
        );
        let message = panel.unread.as_deref().or(panel.message.as_deref());
        let text = message
            .unwrap_or("Red bytes differ, marked bytes are in one file only. Tab changes the file");
        frame.render_widget(Paragraph::new(format!(" {text}")).style(PANEL), status);
        if let Some((asking, field)) = &panel.prompt {
            let label = match asking {
                Asking::Goto => " Offset: ",
                Asking::Export => " New file: ",
            };
            let line = row(status, status.height - 1);
            frame.render_widget(Paragraph::new(label).style(PANEL), line);
            let label = label.len() as u16;
            let place = Rect::new(line.x + label, line.y, line.width - label, 1);
            field.render(frame, place, panel.help.is_none(), true);
        }
        modal_keys::render(
            frame,
            row(area, area.height - 1),
            &panel.functions(),
            Bar::Wide,
        );
    }

    fn read_compared(
        &mut self,
        panel: &mut Panel,
        side: Side,
        offset: u64,
        length: u64,
    ) -> Vec<u8> {
        let mut bytes = vec![0; length as usize];
        let mut done = 0;
        for part in bytes.chunks_mut(MAX_READ_BYTES) {
            let at = FileOffset::new(offset + done as u64);
            let count = match side {
                Side::Left => self.editor.document_mut().read_at(at, part),
                Side::Right => panel.right.read_at(at, part),
            };
            let count = count.unwrap_or_else(|error| {
                panel.unread.get_or_insert_with(|| unread(&error));
                0
            });
            done += count;
            if count < part.len() {
                break;
            }
        }
        bytes.truncate(done);
        bytes
    }

    /// The hex rows of one half of the screen.
    fn compared_lines(&mut self, panel: &mut Panel, side: Side) -> Vec<Line<'static>> {
        let top = panel.top(side);
        let length = panel.alignment.length(side);
        let start = u64::try_from(top).unwrap_or(0).min(length);
        let end = u64::try_from(top + i128::from(panel.lines * ROW))
            .unwrap_or(0)
            .min(length);
        let bytes = self.read_compared(panel, side, start, end.saturating_sub(start));
        let mut styles = vec![ALONE; bytes.len()];
        for part in panel.alignment.parts() {
            if part.kind != PartKind::Paired {
                continue;
            }
            let (here, there) = match side {
                Side::Left => (part.left, part.right),
                Side::Right => (part.right, part.left),
            };
            let first = here.max(start);
            let last = (here + part.length).min(start + bytes.len() as u64);
            if first >= last {
                continue;
            }
            let partner =
                self.read_compared(panel, other(side), there + (first - here), last - first);
            for (at, other) in partner.into_iter().enumerate() {
                let at = (first - start) as usize + at;
                styles[at] = if bytes[at] == other {
                    Style::default()
                } else {
                    CHANGED
                };
            }
        }
        let cursor = panel.at(side);
        (0..panel.lines)
            .map(|line| {
                let row = top + i128::from(line * ROW);
                let shown = |column: u64| {
                    let offset = u64::try_from(row + i128::from(column)).ok()?;
                    let at = usize::try_from(offset.checked_sub(start)?).ok()?;
                    Some((offset, *bytes.get(at)?, styles[at]))
                };
                let Some(first) = (0..ROW).find_map(|column| shown(column).map(|cell| cell.0))
                else {
                    return Line::raw("");
                };
                let mut spans = vec![Span::raw(format!(" {first:08X}:  "))];
                let mut text = Vec::with_capacity(ROW as usize);
                for column in 0..ROW {
                    let gap = match column {
                        15 => "",
                        3 | 7 | 11 => "-",
                        _ => " ",
                    };
                    match shown(column) {
                        Some((offset, byte, style)) => {
                            let style = match offset == cursor {
                                true if style == CHANGED => CHANGED_CURSOR,
                                true => SELECTED,
                                false => style,
                            };
                            spans.push(Span::styled(format!("{byte:02X}"), style));
                            spans.push(Span::raw(gap));
                            text.push(Span::styled(pc_glyph(byte).to_string(), style));
                        }
                        None => {
                            spans.push(Span::raw("  "));
                            spans.push(Span::raw(gap));
                            text.push(Span::raw(" "));
                        }
                    }
                }
                spans.push(Span::raw("  "));
                spans.extend(text);
                Line::from(spans)
            })
            .collect()
    }
}

/// Write the report of the comparison to a new file.
pub(super) fn export(
    ui: &mut Ui<FileSource>,
    terminal: &mut ratatui::Terminal<super::EditorBackend<impl io::Write>>,
    guard: &mut super::TerminalGuard,
    deferred: &mut super::save::DeferredInputs,
    path: &Path,
) -> io::Result<()> {
    use super::render::{FilePreparation, render_file_preparation};

    let Some(Dialog::Compare(panel)) = &mut ui.dialog else {
        return Ok(());
    };
    let (left, left_path) = (ui.editor.document_mut(), &ui.source_path);
    let mut work = |canceled: &dyn Fn() -> bool| -> Result<(), SaveError> {
        let report = Report::new(
            (left_path, left),
            (&panel.path, &mut panel.right),
            &panel.alignment,
            canceled,
        )?
        .json()?;
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        io::Write::write_all(&mut file, &report)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(path)
            .map_err(|error| SaveError::from(error.error))?;
        Ok(())
    };
    let resumed = std::cell::Cell::new(false);
    let preparation = FilePreparation::Compare;
    let result = super::save::prepare_cancellable_with_events(
        |canceled| work(&|| canceled.load(std::sync::atomic::Ordering::Acquire)),
        |timeout| guard.poll_worker_input(timeout, &resumed),
        |canceled| {
            super::redraw_after_worker_resume(terminal, &resumed)?;
            terminal.draw(|frame| render_file_preparation(frame, None, preparation, canceled))?;
            Ok(())
        },
        deferred,
    )?;
    super::redraw_after_worker_resume(terminal, &resumed)?;
    ui.finish_compare_export(match result {
        Some(Ok(())) => Ok(()),
        Some(Err(SaveError::Canceled)) | None => Err("The file was not written".into()),
        Some(Err(error)) => Err(error.to_string()),
    });
    Ok(())
}
