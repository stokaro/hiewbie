use std::{
    cell::Cell,
    io::{self, Write},
    time::Duration,
};

use hiewbie::file::{FileSource, SaveError};
use hiewbie_core::{ByteSource, Editor, PeChecksumProgress, PeChecksumProposal};

use ratatui::{
    Frame, Terminal,
    crossterm::event::{Event, KeyEvent},
    layout::Rect,
    text::Line,
    widgets::{Block, Paragraph},
};

use super::EditorBackend;
use super::{
    AnalysisDialog, Dialog, EntryColumn, FileAccess, Help, HelpTopic, TerminalGuard, Ui,
    hex_view::BYTE_BODY,
    modal_keys::{self, Binding, HELP_KEYS},
    mouse::ListPointer,
    redraw_after_worker_resume,
    render::{PANEL, dialog_surface_layout, render_plain_question, render_progress},
    save, staging,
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
        let answer = save::agrees(key);
        if answer == Some(false) {
            self.dialog = dialog.origin.map(Dialog::Analysis);
            self.hint("PE checksum review canceled");
            return;
        }
        if answer == Some(true)
            && !self.editor.is_read_only()
            && let Some(proposal) = &dialog.proposal
            && proposal.stored() != proposal.proposed()
        {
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
    guard.set_input_caret(None)?;
    let background = terminal.draw(|frame| ui.render(frame))?.buffer.clone();
    if !matches!(ui.dialog, Some(Dialog::PeChecksum(_))) {
        return Ok(());
    }
    let resumed = Cell::new(false);
    let result = calculate(
        &mut ui.editor,
        |timeout| guard.poll_worker_event(timeout, &resumed),
        |(done, total), canceled| {
            redraw_after_worker_resume(terminal, &resumed)?;
            terminal.draw(|frame| {
                let area = frame.area();
                if area == background.area {
                    frame.buffer_mut().clone_from(&background);
                } else {
                    frame.render_widget(Block::default().style(BYTE_BODY), area);
                }
                let lines = progress_lines(done, total, canceled);
                render_progress(frame, area, lines, !canceled);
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
        let close = match &self.proposal {
            Some(proposal) => {
                let current = proposal.stored() == proposal.proposed();
                let mut lines = review_lines(proposal);
                if read_only || current {
                    lines.push(
                        if current {
                            "The checksum is already current"
                        } else {
                            "The file is open read-only"
                        }
                        .into(),
                    );
                    let lines = lines.into_iter().map(Line::raw).collect::<Vec<_>>();
                    let height = lines.len() as u16 + 4;
                    let surface =
                        dialog_surface_layout(frame, area, 70, height, " PE CheckSum ", PANEL);
                    frame.render_widget(Paragraph::new(lines).style(PANEL), surface.content);
                    surface.close
                } else {
                    lines.push("Write the new checksum".into());
                    let lines = lines.iter().map(String::as_str).collect::<Vec<_>>();
                    render_plain_question(frame, area, &lines)
                }
            }
            None => render_progress(frame, area, progress_lines(0, length, false), true),
        };
        self.pointer.frame(Rect::default(), 0, 0, close);
    }
}

fn progress_lines(done: u64, total: u64, canceled: bool) -> Vec<Line<'static>> {
    vec![
        Line::raw(if canceled {
            "Canceling, waiting for pending file I/O"
        } else {
            "Calculating the PE checksum"
        }),
        Line::raw(format!("{done} / {total} bytes")),
    ]
}

fn review_lines(proposal: &PeChecksumProposal) -> Vec<String> {
    let old = proposal.stored();
    let new = proposal.proposed();
    let mut lines = vec![
        format!("{} | folded LE words plus file length", proposal.format()),
        format!(
            "FO 0x{:X}  {old:08X} -> {new:08X}",
            proposal.range().offset.get()
        ),
        format!("{:02X?} -> {:02X?}", old.to_le_bytes(), new.to_le_bytes()),
        format!(
            "Coverage: {} bytes, CheckSum treated as zero",
            proposal.length()
        ),
        "CheckSum is outside the Authenticode image hash.".into(),
    ];
    if proposal.has_certificate() {
        lines.push("Certificate present. Other edits may invalidate its signature.".into());
    }
    lines
}
