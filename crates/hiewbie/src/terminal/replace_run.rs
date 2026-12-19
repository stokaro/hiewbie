//! HIEW 8.63's Ctrl+F3 run (FK-52). After the second Enter the editor asks
//! at each match, overwrites the match in place with the replacement bytes
//! and writes the file once, when the run ends.

use hiewbie_core::{
    ByteSource, Document, FileOffset, LiteralReplacement, MAX_EDIT_BYTES, SearchDirection,
    SearchRequest, ViewMode, formats::FileRange,
};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
    style::Color,
};

use super::{Command, Dialog, FileAccess, Ui, UiAction, is_control_char, render};

/// A run between the second Enter and its last match.
pub(super) struct Run {
    request: SearchRequest,
    replacement: Vec<u8>,
    replaced: u64,
    /// A answers Yes for this and every later match.
    all: bool,
    /// Overwrites since the edit history was last folded into one entry.
    unfolded: usize,
    start: StartView,
}

/// The run keeps its replacements as document edits outside edit mode, so the
/// search sees the bytes it already replaced. It folds them into one history
/// entry this often to stay within the document's history limits.
const FOLD_EVERY: usize = 1024;

/// The view before the run. HIEW returns to it when the run reaches the end
/// without a replacement.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct StartView {
    cursor: FileOffset,
    top: u64,
}

/// The window the run shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Prompt {
    /// `(Y)es, (N)o, (A)ll ?` about the match at the cursor.
    Ask,
    /// `Aborted by hacker`, then the count when something was replaced.
    Aborted {
        replaced: u64,
    },
    Total(u64),
    /// `Target not found`; closing it returns to the view before the run.
    NotFound(StartView),
}

#[derive(Clone, Copy)]
enum Ending {
    /// Esc at the question or during the scan.
    Abort,
    /// Enter at the question.
    Stop,
    /// No further match.
    End,
}

impl<S: ByteSource> Ui<S> {
    /// Start the run after the second Enter. The search starts at the first
    /// visible byte, or at the last one for a backward search.
    pub(super) fn start_replace_run(&mut self, request: SearchRequest, replacement: Vec<u8>) {
        let start = StartView {
            cursor: self.editor.cursor(),
            top: self.view_top(),
        };
        let origin = match request.direction {
            SearchDirection::Forward => Some(FileOffset::new(start.top)),
            SearchDirection::Backward => self.view_end().checked_sub(1).map(FileOffset::new),
        };
        self.replace_run = Some(Box::new(Run {
            request,
            replacement,
            replaced: 0,
            all: false,
            unfolded: 0,
            start,
        }));
        self.search_replace_from(origin);
    }

    pub(super) fn replacing_matches(&self) -> bool {
        self.replace_run.is_some()
    }

    /// The first offset in the view.
    fn view_top(&self) -> u64 {
        match self.editor.mode() {
            ViewMode::Text => self.text.rendered.start,
            _ => self.top,
        }
    }

    /// The offset after the last byte in the view.
    fn view_end(&self) -> u64 {
        let len = self.editor.document().len();
        match self.editor.mode() {
            ViewMode::Text => self.text.rendered.end,
            ViewMode::Hex => {
                let page = self.visible_rows as u64 * self.bytes_per_row as u64;
                self.top.saturating_add(page)
            }
            ViewMode::Code => self.code_viewport.end,
        }
        .min(len)
    }

    fn search_replace_from(&mut self, origin: Option<FileOffset>) {
        let Some(run) = &self.replace_run else {
            return;
        };
        match origin.filter(|origin| origin.get() < self.editor.document().len()) {
            Some(origin) => {
                self.editor.start_search_at(run.request.clone(), origin);
                self.scan_position = None;
                self.hint("Searching; Esc cancels");
            }
            None => self.end_replace_run(Ending::End),
        }
    }

    /// The search found the next match and placed the view on it.
    pub(super) fn replace_run_found(&mut self) {
        let Some(range) = self.editor.last_search_match() else {
            self.end_replace_run(Ending::End);
            return;
        };
        if self.replace_run.as_ref().is_some_and(|run| run.all) {
            self.replace_match(range);
        } else {
            self.dialog = Some(Dialog::ReplaceRun(Prompt::Ask));
        }
    }

    /// The search reached the end of the file or block.
    pub(super) fn replace_run_exhausted(&mut self) {
        self.end_replace_run(Ending::End);
    }

    /// Esc while the scan runs.
    pub(super) fn abort_replace_run(&mut self) {
        self.editor.cancel_search();
        self.scan_position = None;
        self.end_replace_run(Ending::Abort);
    }

    pub(super) fn replace_run_key(&mut self, prompt: Prompt, key: KeyEvent) -> UiAction {
        let plain = key.modifiers - KeyModifiers::SHIFT == KeyModifiers::NONE;
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        let enter = (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE);
        match prompt {
            Prompt::Ask => {
                let Some(range) = self.editor.last_search_match() else {
                    self.end_replace_run(Ending::End);
                    return UiAction::Continue;
                };
                match key.code {
                    _ if cancel => self.end_replace_run(Ending::Abort),
                    _ if enter => self.end_replace_run(Ending::Stop),
                    KeyCode::Char('y' | 'Y') if plain => self.replace_match(range),
                    KeyCode::Char('n' | 'N') if plain => self.skip_match(range),
                    KeyCode::Char('a' | 'A') if plain => {
                        if let Some(run) = &mut self.replace_run {
                            run.all = true;
                        }
                        self.replace_match(range);
                    }
                    _ => self.dialog = Some(Dialog::ReplaceRun(prompt)),
                }
            }
            _ if !cancel && !enter => self.dialog = Some(Dialog::ReplaceRun(prompt)),
            Prompt::Aborted { replaced } if replaced > 0 => {
                self.dialog = Some(Dialog::ReplaceRun(Prompt::Total(replaced)));
            }
            Prompt::NotFound(start) => self.restore_start_view(start),
            Prompt::Aborted { .. } | Prompt::Total(_) => {}
        }
        UiAction::Continue
    }

    /// HIEW overwrites only as many bytes as the replacement has, and never
    /// past the end of the file, so the file length stays the same.
    fn replace_match(&mut self, range: FileRange) {
        let Some(run) = &self.replace_run else {
            return;
        };
        let available = self
            .editor
            .document()
            .len()
            .saturating_sub(range.offset.get());
        let length = usize::try_from(available).map_or(run.replacement.len(), |available| {
            available.min(run.replacement.len())
        });
        let bytes = run.replacement[..length].to_vec();
        let fold = run.unfolded + 1 >= FOLD_EVERY;
        let document = self.editor.document_mut();
        let result = document.overwrite(range.offset, &bytes).and_then(|()| {
            if fold {
                fold_edits(document)?;
            }
            Ok(())
        });
        match result {
            Ok(()) => {
                if let Some(run) = &mut self.replace_run {
                    run.replaced += 1;
                    run.unfolded = if fold { 0 } else { run.unfolded + 1 };
                }
                self.file_access = FileAccess::Write;
                self.skip_match(range);
            }
            // The pending edit limit stops the run as Esc does.
            Err(error) => {
                self.end_replace_run(Ending::Abort);
                self.notice(format!("Replacement stopped: {error}"));
            }
        }
    }

    /// The next search starts after the whole match, or before it for a
    /// backward search, whether or not the match was replaced.
    fn skip_match(&mut self, range: FileRange) {
        let backward = self
            .replace_run
            .as_ref()
            .is_some_and(|run| run.request.direction == SearchDirection::Backward);
        let origin = if backward {
            range.offset.get().checked_sub(1)
        } else {
            range.offset.get().checked_add(range.len.max(1))
        };
        self.search_replace_from(origin.map(FileOffset::new));
    }

    /// Show the result and write the replacements, once, through the safe
    /// save path.
    fn end_replace_run(&mut self, ending: Ending) {
        let Some(run) = self.replace_run.take() else {
            return;
        };
        let replaced = run.replaced;
        if replaced > 0 {
            match self.stage_replacements() {
                Ok(()) => self.replace_save = true,
                Err(error) => {
                    self.editor.document_mut().discard();
                    self.file_access = FileAccess::Read;
                    self.notice(format!("Replacements not written: {error}"));
                    self.dialog = None;
                    return;
                }
            }
        }
        self.dialog = match ending {
            Ending::Abort => Some(Dialog::ReplaceRun(Prompt::Aborted { replaced })),
            _ if replaced > 0 => Some(Dialog::ReplaceRun(Prompt::Total(replaced))),
            Ending::Stop => None,
            Ending::End => Some(Dialog::ReplaceRun(Prompt::NotFound(run.start))),
        };
    }

    /// Move the replacements into an edit transaction for the save. A failed
    /// save then leaves them pending in edit mode, where F9 retries and Esc
    /// discards them.
    fn stage_replacements(&mut self) -> Result<(), hiewbie_core::Error> {
        let replacements = literal_patches(self.editor.document());
        self.editor.dispatch(Command::BeginEdit)?;
        if let Err(error) = self.editor.replace_many_literal(&replacements) {
            let _ = self.editor.dispatch(Command::DiscardEdit);
            return Err(error);
        }
        Ok(())
    }

    fn restore_start_view(&mut self, start: StartView) {
        self.dispatch(Command::Goto(start.cursor));
        match self.editor.mode() {
            ViewMode::Text => self.text.place(start.cursor.get(), start.top),
            _ => self.top = start.top,
        }
    }

    /// The save the run asked for, once.
    pub(super) fn take_replace_save(&mut self) -> Option<UiAction> {
        std::mem::take(&mut self.replace_save).then_some(UiAction::Save)
    }

    /// The match range a view highlights. While the run shows a window, Hex
    /// and Decode mark only the first byte of the match, as HIEW 8.63 does.
    pub(super) fn view_search_match(&self) -> Option<FileRange> {
        let range = self.editor.highlighted_search_match()?;
        if matches!(self.dialog, Some(Dialog::ReplaceRun(_)))
            && self.editor.mode() != ViewMode::Text
        {
            return Some(FileRange {
                offset: range.offset,
                len: 1,
            });
        }
        Some(range)
    }
}

/// The pending bytes as same-length replacements within the edit size limit.
fn literal_patches<S: ByteSource>(document: &Document<S>) -> Vec<LiteralReplacement> {
    document
        .patches()
        .into_iter()
        .flat_map(|patch| {
            let mut offset = patch.offset;
            patch
                .bytes
                .chunks(MAX_EDIT_BYTES)
                .map(|bytes| {
                    let replacement = LiteralReplacement {
                        offset,
                        removed: bytes.len() as u64,
                        bytes: bytes.to_vec(),
                    };
                    offset = FileOffset::new(offset.get() + bytes.len() as u64);
                    replacement
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Replace the run's history with one entry that holds the same bytes.
fn fold_edits<S: ByteSource>(document: &mut Document<S>) -> Result<(), hiewbie_core::Error> {
    let replacements = literal_patches(document);
    document.discard();
    document.replace_many_literal(&replacements).map(|_| ())
}

pub(super) fn render_prompt(frame: &mut Frame<'_>, area: Rect, prompt: Prompt) {
    match prompt {
        Prompt::Ask => {
            let row = match_row(frame, area);
            render::render_replace_question(frame, area, row);
        }
        Prompt::Aborted { .. } => render::render_search_notice(frame, area, "Aborted by hacker"),
        Prompt::Total(replaced) => {
            render::render_search_notice(frame, area, &format!("Total replaces: {replaced}"));
        }
        Prompt::NotFound(_) => render::render_search_notice(frame, area, "Target not found"),
    }
}

/// The screen row of the match: the first row below the title with the
/// match colors.
fn match_row(frame: &mut Frame<'_>, area: Rect) -> Option<u16> {
    let buffer = frame.buffer_mut();
    let body = area.y.saturating_add(1)..area.bottom().saturating_sub(1);
    body.into_iter().find(|&y| {
        (area.x..area.right()).any(|x| {
            let cell = &buffer[(x, y)];
            cell.fg == Color::Blue && cell.bg == Color::Gray
        })
    })
}
