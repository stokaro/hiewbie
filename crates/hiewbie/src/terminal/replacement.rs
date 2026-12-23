use std::{cell::Cell, io};

use hiewbie::file::{
    FileSource, Publication, SaveCommit,
    multi_search::SourceStamp,
    replacement::{MAX_REPLACEMENT_BYTES, Outcome, ReplacementBatch, Target},
};
use hiewbie_core::ByteSource;
use ratatui::{
    Frame,
    crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    layout::Rect,
    text::Line,
    widgets::Paragraph,
};

use super::{
    Dialog, Field, Help, HelpTopic, Ui, UiAction, escaped_text, is_control_char,
    modal_keys::{self, Bar, Binding},
    multi_search,
    render::{PANEL, dialog_surface, render_edit_field, row},
};
use crate::settings::cursor::CaretMode;

const INPUT_LIMIT: usize = 3 * MAX_REPLACEMENT_BYTES;

#[derive(Clone, Copy)]
enum Shortcut {
    Help,
    Encoding,
    ToggleFile,
    Apply,
}

const HELP: Binding<Shortcut> = Binding::help_key(Shortcut::Help);
const INPUT_BINDINGS: &[Binding<Shortcut>] = &[
    HELP,
    Binding::new(3, "Encode", Shortcut::Encoding).documented("Switch between Hex and UTF-8"),
];

pub(super) struct Panel {
    origin: Box<multi_search::Panel>,
    input: Field<char>,
    text: bool,
    batch: Option<ReplacementBatch>,
    file: usize,
    hit: usize,
    confirm: bool,
    must_reopen: bool,
    pub(super) working: Option<usize>,
    pub(super) help: Option<Help>,
    message: String,
}

impl Panel {
    pub(super) fn new(origin: Box<multi_search::Panel>) -> Self {
        Self {
            origin,
            input: Field::default(),
            text: false,
            batch: None,
            file: 0,
            hit: 0,
            confirm: false,
            must_reopen: false,
            working: None,
            help: None,
            message: String::new(),
        }
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.input.caret_mode()
    }

    pub(super) fn has_caret(&self) -> bool {
        self.batch.is_none() && self.help.is_none()
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.has_caret().then_some(INPUT_LIMIT)
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.has_caret() {
            self.message = data
                .and_then(|value| {
                    super::field::check_paste(value, INPUT_LIMIT)?;
                    self.input.put_text(value, INPUT_LIMIT)
                })
                .err()
                .unwrap_or_default()
                .into();
        }
    }

    pub(super) fn prepare(
        &self,
        active: Option<&SourceStamp>,
        read_only: bool,
    ) -> Result<ReplacementBatch, hiewbie::file::SaveError> {
        let bytes = replacement_bytes(&self.input.text(), self.text)?;
        let scan = self
            .origin
            .scan()
            .ok_or(hiewbie::file::SaveError::Unsupported(
                "A completed search is required",
            ))?;
        ReplacementBatch::review(scan, bytes, active, read_only)
    }

    pub(super) fn reviewed(&mut self, result: Result<ReplacementBatch, hiewbie::file::SaveError>) {
        match result {
            Ok(batch) => {
                self.batch = Some(batch);
                self.message.clear();
            }
            Err(error) => self.message = error.to_string(),
        }
    }

    fn with_bindings<T>(&self, use_bindings: impl FnOnce(&[Binding<Shortcut>]) -> T) -> T {
        if self.working.is_some() {
            use_bindings(&[])
        } else if self.confirm {
            use_bindings(&[HELP])
        } else if let Some(batch) = &self.batch {
            let file = &batch.files[self.file];
            use_bindings(&[
                HELP,
                Binding::new(4, "File", Shortcut::ToggleFile)
                    .documented("Toggle inclusion of the selected file")
                    .disabled_if(
                        !file.can_change_inclusion(),
                        "This file is unavailable for another replacement",
                    ),
                Binding::new(9, "Apply", Shortcut::Apply)
                    .documented("Review the final confirmation before writing")
                    .disabled_if(
                        batch.next_file(0).is_none(),
                        "No writable matches are included",
                    ),
            ])
        } else {
            use_bindings(INPUT_BINDINGS)
        }
    }

    pub(super) fn render_functions(&self, frame: &mut Frame<'_>, area: Rect, held: KeyModifiers) {
        let modifiers =
            held.intersection(KeyModifiers::SHIFT | KeyModifiers::CONTROL | KeyModifiers::ALT);
        self.with_bindings(|bindings| {
            modal_keys::render_layer(frame, area, bindings, Bar::TwelveSlots, modifiers);
        });
    }

    fn key(&mut self, key: KeyEvent) -> Option<UiAction> {
        let Some(key) = Help::route_key(&mut self.help, key) else {
            return Some(UiAction::Continue);
        };
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            if self.confirm {
                self.confirm = false;
                return Some(UiAction::Continue);
            }
            return None;
        }
        if let Some(shortcut) = self.with_bindings(|bindings| modal_keys::action(bindings, key)) {
            match shortcut {
                Ok(Shortcut::Help) => {
                    let topic = if self.confirm
                        && self
                            .batch
                            .as_ref()
                            .and_then(ReplacementBatch::metadata_risk)
                            .is_some()
                    {
                        HelpTopic::ReplacementMetadata
                    } else if self.confirm {
                        HelpTopic::ReplacementConfirm
                    } else if self.batch.is_some() {
                        HelpTopic::ReplacementReview
                    } else {
                        HelpTopic::ReplacementInput
                    };
                    self.help = Some(
                        self.with_bindings(|bindings| Help::new(topic).with_bindings(bindings)),
                    );
                }
                Ok(Shortcut::Encoding) => self.text = !self.text,
                Ok(Shortcut::ToggleFile) => {
                    if let Some(batch) = &mut self.batch {
                        batch.files[self.file].toggle_file();
                    }
                }
                Ok(Shortcut::Apply) => self.confirm = true,
                Err(_) => {}
            }
            return Some(UiAction::Continue);
        }
        let plain = key.modifiers == KeyModifiers::NONE;
        if let Some(batch) = &mut self.batch {
            if self.confirm {
                if confirms_replacement(key, batch.metadata_risk()) {
                    self.confirm = false;
                    self.working = batch.next_file(0);
                    self.message.clear();
                }
            } else if plain {
                let hits = &batch.files[self.file].hits;
                match key.code {
                    KeyCode::Down => self.hit = (self.hit + 1).min(hits.len() - 1),
                    KeyCode::Up => self.hit = self.hit.saturating_sub(1),
                    KeyCode::PageUp | KeyCode::Left => {
                        self.file = self.file.saturating_sub(1);
                        self.hit = 0;
                    }
                    KeyCode::PageDown | KeyCode::Right => {
                        self.file = (self.file + 1).min(batch.files.len() - 1);
                        self.hit = 0;
                    }
                    KeyCode::Char(' ') => batch.files[self.file].set_included(self.hit),
                    _ => {}
                }
            }
        } else if key.code == KeyCode::Enter && plain {
            return Some(UiAction::ReviewReplacement);
        } else if !self.input.edits(key)
            && let KeyCode::Char(ch) = key.code
            && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
            && !super::unsafe_terminal_character(ch)
        {
            self.input
                .put_text(ch.encode_utf8(&mut [0; 4]), INPUT_LIMIT)
                .unwrap_or_else(|error| self.message = error.into());
        }
        Some(UiAction::Continue)
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let body = dialog_surface(frame, area, 76, 15, " Review replacements ", PANEL);
        let mut lines = Vec::new();
        if let Some(batch) = &self.batch {
            let file = &batch.files[self.file];
            let risk = self.confirm.then(|| batch.metadata_risk()).flatten();
            if let Some(risk) = risk {
                lines.push(Line::raw(risk.warning()));
                lines.push(Line::raw("Y applies with backups | Esc cancels"));
                lines.push(Line::raw("For Alt+S, edit each file separately."));
            }
            lines.push(Line::raw(format!(
                "File {}/{} · {}",
                self.file + 1,
                batch.files.len(),
                escaped_text(&file.path.to_string_lossy()),
            )));
            lines.push(Line::raw(outcome(file)));
            if let Some(path) = file.backup() {
                let name = path.file_name().unwrap_or(path.as_os_str());
                lines.push(Line::raw(format!(
                    "Backup: {}",
                    super::escaped_native_name(name)
                )));
            }
            lines.push(Line::raw(format!(
                "Replacement: {} bytes  {}",
                batch.replacement.len(),
                format_bytes(&batch.replacement),
            )));
            let first = self.hit.saturating_sub(4);
            for (index, hit) in file.hits.iter().enumerate().skip(first).take(5) {
                let selected = if index == self.hit { ">" } else { " " };
                let checked = if hit.included { "x" } else { " " };
                let overlap = if hit.overlaps {
                    " · overlaps earlier hit"
                } else {
                    ""
                };
                lines.push(Line::raw(format!(
                    "{selected}[{checked}] {:016X} · {} bytes · {}{overlap}",
                    hit.offset.get(),
                    hit.original.len(),
                    format_bytes(&hit.original),
                )));
            }
            let progress = format!(
                "Applied {} of {} files",
                batch
                    .files
                    .iter()
                    .filter(|file| file.outcome == Outcome::Applied)
                    .count(),
                batch.files.len()
            );
            lines.push(Line::raw(if let Some(index) = self.working {
                format!("{progress} · working on file {} · Esc stops", index + 1)
            } else if risk.is_some() {
                progress
            } else if self.confirm {
                "Enter applies the selected ranges and saves recovery copies · Esc cancels".into()
            } else {
                "↑↓ Hit · ←→ File · Space Toggle hit".into()
            }));
        } else {
            let encoding = if self.text { "UTF-8" } else { "Hex" };
            lines.push(Line::raw(format!("Encoding: {encoding} · Enter Review")));
            lines.push(Line::default());
            lines.push(Line::raw(
                "An empty replacement deletes each included match.",
            ));
        }
        if !self.message.is_empty() {
            lines.push(Line::raw(escaped_text(&self.message)));
        }
        frame.render_widget(Paragraph::new(lines).style(PANEL), body);
        if self.has_caret() && body.height > 1 {
            render_edit_field(
                frame,
                row(body, 1),
                &self.input.text(),
                Some(self.input.caret()),
                PANEL,
                true,
            );
        }
    }
}

fn confirms_replacement(key: KeyEvent, risk: Option<hiewbie::file::UnverifiedMetadata>) -> bool {
    match risk {
        Some(_) => super::save::confirms_with_y(key),
        None => key.modifiers == KeyModifiers::NONE && key.code == KeyCode::Enter,
    }
}

#[test]
fn replacing_a_file_set_requires_a_fresh_y_only_for_unverified_metadata() {
    use hiewbie::file::UnverifiedMetadata::{FreeBsdSystemAttributes, WindowsAudit};
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    let yes = KeyEvent::new(KeyCode::Char('Y'), KeyModifiers::SHIFT);
    let repeat =
        KeyEvent::new_with_kind(KeyCode::Char('y'), KeyModifiers::NONE, KeyEventKind::Repeat);
    assert!(confirms_replacement(enter, None));
    assert!(!confirms_replacement(yes, None));
    for risk in [Some(FreeBsdSystemAttributes), Some(WindowsAudit)] {
        assert!(!confirms_replacement(enter, risk));
        assert!(!confirms_replacement(repeat, risk));
        assert!(confirms_replacement(yes, risk));
    }
}

fn outcome(file: &Target) -> String {
    if let Some(reason) = &file.blocked {
        return format!("Blocked: {}", escaped_text(reason));
    }
    match &file.outcome {
        Outcome::Pending if file.hits.iter().any(|hit| hit.included) => "Not started".into(),
        Outcome::Pending => "Excluded".into(),
        Outcome::Unchanged => "Unchanged".into(),
        Outcome::Applied => "Applied".into(),
        Outcome::Failed(error) => format!("Failed: {}", escaped_text(error)),
        Outcome::PublishedWithWarning(error) => format!("Published: {}", escaped_text(error)),
    }
}

fn format_bytes(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut result = String::new();
    for byte in bytes.iter().take(7) {
        write!(result, "{byte:02X} ").expect("write to string");
    }
    if bytes.len() > 7 {
        result.push('…');
    }
    result
}

fn replacement_bytes(text: &str, utf8: bool) -> Result<Vec<u8>, hiewbie::file::SaveError> {
    use hiewbie::file::SaveError;
    if utf8 {
        if text.len() > MAX_REPLACEMENT_BYTES {
            return Err(SaveError::Unsupported("Replacement exceeds 4096 bytes"));
        }
        return Ok(text.as_bytes().to_vec());
    }
    let digits: Vec<_> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if digits.len() % 2 != 0 || !digits.iter().all(u8::is_ascii_hexdigit) {
        return Err(SaveError::Unsupported(
            "Enter complete hexadecimal byte pairs",
        ));
    }
    if digits.len() / 2 > MAX_REPLACEMENT_BYTES {
        return Err(SaveError::Unsupported("Replacement exceeds 4096 bytes"));
    }
    Ok(digits
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let nibble = |digit: u8| (digit as char).to_digit(16).expect("checked hex") as u8;
            (nibble(pair[0]) << 4) | nibble(pair[1])
        })
        .collect())
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_replacement_from_results(&mut self) {
        if let Some(Dialog::MultiSearch(origin)) = self.dialog.take() {
            self.dialog = Some(Dialog::Replacement(Box::new(Panel::new(origin))));
        }
    }

    /// Continues Ctrl+F3 after the scan of the current file. Returns true
    /// when the replacement from HIEW's window is ready for review.
    pub(super) fn continue_current_replacement(&mut self) -> bool {
        let scan = match &mut self.dialog {
            Some(Dialog::MultiSearch(panel)) => panel.start_current_replacement(),
            _ => None,
        };
        if scan.is_some() {
            // The file-set preparation notice no longer applies.
            self.message.clear();
        }
        match scan {
            Some(multi_search::CurrentScan::Review(bytes)) => {
                if let Some(Dialog::MultiSearch(origin)) = self.dialog.take() {
                    let mut panel = Panel::new(origin);
                    let hex = bytes
                        .iter()
                        .map(|byte| format!("{byte:02X}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    panel.input = Field::new(hex.chars().collect());
                    self.dialog = Some(Dialog::Replacement(Box::new(panel)));
                }
                true
            }
            Some(multi_search::CurrentScan::NotFound) => {
                self.dialog = Some(Dialog::SearchMiss(None));
                false
            }
            None => false,
        }
    }

    pub(super) fn replacement_key(&mut self, mut panel: Panel, key: KeyEvent) -> UiAction {
        if let Some(action) = panel.key(key) {
            self.dialog = Some(Dialog::Replacement(Box::new(panel)));
            action
        } else {
            if panel.must_reopen {
                self.reopen_required = true;
            } else {
                self.dialog = Some(Dialog::MultiSearch(panel.origin));
            }
            UiAction::Continue
        }
    }
}

/// Builds the review of the current replacement draft against the scan.
pub(super) fn review(
    ui: &mut Ui<FileSource>,
    terminal: &mut ratatui::Terminal<super::EditorBackend<impl io::Write>>,
    guard: &mut super::TerminalGuard,
) -> io::Result<()> {
    let Some(Dialog::Replacement(panel)) = &ui.dialog else {
        return Ok(());
    };
    let result = super::prepare_file(
        terminal,
        guard,
        super::render::FilePreparation::Replacements,
        None,
        || {
            let active = if ui.editor.is_editing() || ui.editor.document().is_dirty() {
                Some(SourceStamp::capture(ui.editor.document().source())?)
            } else {
                None
            };
            panel.prepare(active.as_ref(), ui.editor.is_read_only())
        },
    )?;
    if let Some(Dialog::Replacement(panel)) = &mut ui.dialog {
        panel.reviewed(result);
    }
    Ok(())
}

pub(super) fn advance(
    ui: &mut Ui<FileSource>,
    terminal: &mut ratatui::Terminal<super::EditorBackend<impl io::Write>>,
    guard: &mut super::TerminalGuard,
) -> io::Result<()> {
    let source_stamp = SourceStamp::capture(ui.editor.document().source()).ok();
    guard.set_input_caret(None)?;
    terminal.draw(|frame| ui.render(frame))?;
    let Some(Dialog::Replacement(panel)) = &mut ui.dialog else {
        return Ok(());
    };
    let (Some(index), Some(batch)) = (panel.working, &mut panel.batch) else {
        return Ok(());
    };
    let publication = Publication::default();
    let canceled = Cell::new(false);
    let resumed = Cell::new(false);
    let result = super::save::file_write_with_events(
        || Ok::<_, io::Error>(batch.apply_file(index, &publication)),
        |timeout| guard.poll_worker_event(timeout, &resumed),
        |event, _| {
            if let Some(Event::Key(key)) = event
                && key.kind != KeyEventKind::Release
                && (key.code == KeyCode::Esc || is_control_char(key, 'c'))
            {
                canceled.set(true);
                publication.cancel();
            }
            Ok(())
        },
    )??;
    finish_file(ui, index, source_stamp.as_ref(), result, canceled.get());
    super::redraw_after_worker_resume(terminal, &resumed)
}

/// Applies the working file without the terminal event loop.
#[cfg(test)]
pub(super) fn apply_working_file(ui: &mut Ui<FileSource>) {
    let source_stamp = SourceStamp::capture(ui.editor.document().source()).ok();
    let Some(Dialog::Replacement(panel)) = &mut ui.dialog else {
        return;
    };
    let (Some(index), Some(batch)) = (panel.working, &mut panel.batch) else {
        return;
    };
    let result = batch.apply_file(index, &Publication::default());
    finish_file(ui, index, source_stamp.as_ref(), result, false);
}

fn finish_file(
    ui: &mut Ui<FileSource>,
    index: usize,
    source_stamp: Option<&SourceStamp>,
    result: Option<hiewbie::file::replacement::Applied>,
    canceled: bool,
) {
    let Some(Dialog::Replacement(panel)) = &mut ui.dialog else {
        return;
    };
    let Some(batch) = &panel.batch else {
        return;
    };
    let active = source_stamp.is_some_and(|stamp| batch.files[index].matches_source(stamp));
    panel.file = index;
    panel.hit = 0;
    let failure = matches!(
        batch.files[index].outcome,
        Outcome::Failed(_) | Outcome::PublishedWithWarning(_)
    );
    if failure || canceled {
        panel.working = None;
        panel.message = if canceled {
            "Stopped. Applied files have recovery copies.".into()
        } else {
            "Paused after a file outcome that needs review".into()
        };
    } else {
        panel.working = batch.next_file(index + 1);
        if panel.working.is_none() {
            panel.message = "Selected files finished. Applied files have recovery copies.".into();
        }
    }
    if active {
        if let Some(applied) = result {
            *ui.editor.document_mut() = applied.staged;
            ui.finish_save(Ok(SaveCommit::Replacement(applied.saved)));
        } else if matches!(batch.files[index].outcome, Outcome::PublishedWithWarning(_)) {
            panel.must_reopen = true;
            ui.notice("The active file was published. Review the recovery record and reopen it.");
        }
    }
}
