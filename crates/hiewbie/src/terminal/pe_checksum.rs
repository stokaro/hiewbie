use std::{
    cell::{Cell, RefCell},
    io::{self, Write},
    time::{Duration, Instant},
};

use hiewbie::file::{FileSource, SaveError};
use hiewbie_core::{ByteSource, Editor, PeChecksumProgress, PeChecksumProposal};

use ratatui::{
    Frame, Terminal,
    crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
    text::Line,
    widgets::{Block, Paragraph, Wrap},
};

use super::EditorBackend;
use super::{
    AnalysisDialog, Dialog, EntryColumn, FileAccess, Help, HelpTopic, TerminalGuard, Ui,
    hex_view::BYTE_BODY,
    is_control_char,
    modal_keys::{self, Binding, HELP_KEYS},
    mouse::{ListGesture, ListPointer},
    redraw_after_worker_resume,
    render::{PANEL, dialog_surface_layout},
    staging,
};

pub(super) struct ChecksumDialog {
    origin: Option<AnalysisDialog>,
    /// The PE header list asked for the value; return it there.
    into_list: bool,
    proposal: Option<PeChecksumProposal>,
    pub(super) pointer: ListPointer,
    pub(super) help: Option<Help>,
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_checksum(&mut self, origin: Option<AnalysisDialog>) {
        self.dialog = Some(Dialog::PeChecksum(Box::new(ChecksumDialog {
            origin,
            into_list: false,
            proposal: None,
            pointer: ListPointer::default(),
            help: None,
        })));
    }

    /// Calculate the checksum for the PE header list and return to it.
    pub(super) fn open_list_checksum(&mut self, origin: AnalysisDialog) {
        self.dialog = Some(Dialog::PeChecksum(Box::new(ChecksumDialog {
            origin: Some(origin),
            into_list: true,
            proposal: None,
            pointer: ListPointer::default(),
            help: None,
        })));
    }

    pub(super) fn checksum_scanning(&self) -> bool {
        matches!(&self.dialog, Some(Dialog::PeChecksum(dialog)) if dialog.proposal.is_none())
    }

    pub(super) fn complete_checksum(&mut self, result: Result<PeChecksumProposal, SaveError>) {
        let Some(Dialog::PeChecksum(mut dialog)) = self.dialog.take() else {
            return;
        };
        match result {
            Ok(proposal) if dialog.into_list => {
                if let Some(mut origin) = dialog.origin {
                    origin.set_pe_checksum(proposal.proposed());
                    self.dialog = Some(Dialog::Analysis(origin));
                }
            }
            Ok(proposal) => {
                dialog.proposal = Some(proposal);
                self.dialog = Some(Dialog::PeChecksum(dialog));
            }
            Err(SaveError::Canceled) => {
                self.dialog = dialog.origin.map(Dialog::Analysis);
                self.hint("PE checksum review canceled");
            }
            Err(error) => {
                self.dialog = dialog.origin.map(Dialog::Analysis);
                self.notice(error.to_string());
            }
        }
    }

    pub(super) fn checksum_key(&mut self, mut dialog: Box<ChecksumDialog>, key: KeyEvent) {
        let Some(key) = Help::route_key(&mut dialog.help, key) else {
            self.dialog = Some(Dialog::PeChecksum(dialog));
            return;
        };
        if modal_keys::action(dialog.functions(), key).is_some() {
            dialog.help = Some(Help::new(HelpTopic::PeChecksum));
            self.dialog = Some(Dialog::PeChecksum(dialog));
            return;
        }
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            self.dialog = dialog.origin.map(Dialog::Analysis);
            self.hint("PE checksum review canceled");
            return;
        }
        if key.code == KeyCode::Enter
            && key.modifiers.is_empty()
            && let Some(proposal) = &dialog.proposal
        {
            if self.editor.is_read_only() {
                self.dialog = Some(Dialog::PeChecksum(dialog));
                return;
            }
            let was_editing = self.editor.is_editing();
            match self.editor.apply_pe_checksum(proposal) {
                Ok(true) => {
                    if !was_editing {
                        self.edit_format = Some(proposal.format());
                    }
                    self.clear_hex_entry();
                    self.entry_column = EntryColumn::Hex;
                    self.file_access = FileAccess::Write;
                    self.notice("PE checksum staged | F9 saves");
                }
                Ok(false) => {
                    self.dialog = dialog.origin.map(Dialog::Analysis);
                    self.notice("PE checksum is already current");
                }
                Err(error) => {
                    self.dialog = dialog.origin.map(Dialog::Analysis);
                    self.notice(error.to_string());
                }
            }
            return;
        }
        self.dialog = Some(Dialog::PeChecksum(dialog));
    }
}

pub(super) fn scan(
    ui: &mut Ui<FileSource>,
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
) -> io::Result<()> {
    guard.set_input_caret(false)?;
    let background = terminal.draw(|frame| ui.render(frame))?.buffer.clone();
    let Some(Dialog::PeChecksum(dialog)) = &mut ui.dialog else {
        return Ok(());
    };
    let pointer = RefCell::new(std::mem::take(&mut dialog.pointer));
    let resumed = Cell::new(false);
    let result = calculate(
        &mut ui.editor,
        |timeout| {
            let event = guard.poll_worker_event(timeout, &resumed)?;
            if let Some(Event::Mouse(mouse)) = event
                && guard.mouse_enabled
                && matches!(
                    pointer.borrow_mut().gesture(mouse, Instant::now()),
                    Some(ListGesture::Close)
                )
            {
                return Ok(Some(Event::Key(KeyEvent::new(
                    KeyCode::Esc,
                    KeyModifiers::NONE,
                ))));
            }
            if matches!(event, Some(Event::Resize(..))) {
                pointer.borrow_mut().reset();
            }
            Ok(event)
        },
        |(done, total), canceled| {
            redraw_after_worker_resume(terminal, &resumed)?;
            terminal.draw(|frame| {
                let area = frame.area();
                if area == background.area {
                    frame.buffer_mut().clone_from(&background);
                } else {
                    frame.render_widget(Block::default().style(BYTE_BODY), area);
                }
                let close = draw_checksum(frame, area, progress_lines(done, total, canceled));
                pointer.borrow_mut().frame(Rect::default(), 0, 0, close);
            })?;
            Ok(())
        },
    )?;
    redraw_after_worker_resume(terminal, &resumed)?;
    ui.complete_checksum(result);
    Ok(())
}

pub(super) fn calculate<S: ByteSource + Send>(
    editor: &mut Editor<S>,
    next_event: impl FnMut(Duration) -> io::Result<Option<Event>>,
    redraw: impl FnMut((u64, u64), bool) -> io::Result<()>,
) -> io::Result<Result<PeChecksumProposal, SaveError>> {
    let mut run = None;
    let mut proposal = None;
    let outcome = staging::with_events(
        (0, editor.document().len()),
        || {
            let current = match run.take() {
                Some(run) => run,
                None => editor.begin_pe_checksum()?,
            };
            match editor.step_pe_checksum(current)? {
                PeChecksumProgress::Pending(next) => {
                    let position = next.position();
                    run = Some(next);
                    Ok(Some(position))
                }
                PeChecksumProgress::Ready(ready) => {
                    proposal = Some(ready);
                    Ok(None)
                }
            }
        },
        next_event,
        redraw,
        None,
    )?;
    Ok(outcome.map(|()| proposal.expect("completed checksum scan returns a proposal")))
}

impl ChecksumDialog {
    pub(super) fn functions(&self) -> &'static [Binding<()>] {
        if self.proposal.is_some() {
            HELP_KEYS
        } else {
            &[]
        }
    }

    pub(super) fn render(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        read_only: bool,
        length: u64,
    ) {
        let lines = match &self.proposal {
            Some(proposal) => review_lines(proposal, read_only),
            None => progress_lines(0, length, false),
        };
        let close = draw_checksum(frame, area, lines);
        self.pointer.frame(Rect::default(), 0, 0, close);
    }
}

fn draw_checksum(frame: &mut Frame<'_>, area: Rect, lines: Vec<Line<'static>>) -> Rect {
    let surface = dialog_surface_layout(frame, area, 68, 11, " PE CheckSum ", PANEL);
    frame.render_widget(
        Paragraph::new(lines)
            .style(PANEL)
            .wrap(Wrap { trim: false }),
        surface.content,
    );
    surface.close
}

fn progress_lines(done: u64, total: u64, canceled: bool) -> Vec<Line<'static>> {
    vec![
        Line::raw(if canceled {
            "Canceling checksum. Waiting for pending file I/O."
        } else {
            "Calculating checksum of the logical PE file"
        }),
        Line::raw(format!("Scanned {done} / {total} bytes")),
        Line::raw(if canceled { "" } else { "Esc cancels" }),
    ]
}

fn review_lines(proposal: &PeChecksumProposal, read_only: bool) -> Vec<Line<'static>> {
    let old = proposal.stored();
    let new = proposal.proposed();
    let action = if read_only {
        "Read-only | Esc closes"
    } else if old == new {
        "Checksum already current | Esc closes"
    } else {
        "Enter stages the four-byte field | Esc cancels"
    };
    let mut lines = vec![
        Line::raw(format!(
            "{} | folded LE words plus file length",
            proposal.format()
        )),
        Line::raw(format!(
            "FO 0x{:X}  {old:08X} -> {new:08X}",
            proposal.range().offset.get()
        )),
        Line::raw(format!(
            "{:02X?} -> {:02X?}",
            old.to_le_bytes(),
            new.to_le_bytes()
        )),
        Line::raw(format!(
            "Coverage: {} bytes, CheckSum treated as zero",
            proposal.length()
        )),
        Line::raw("CheckSum is outside the Authenticode image hash."),
    ];
    if proposal.has_certificate() {
        lines.push(Line::raw(
            "Certificate present. Other edits may invalidate its signature.",
        ));
    }
    lines.push(Line::raw(action));
    lines
}
