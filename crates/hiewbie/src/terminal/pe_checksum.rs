use hiewbie_core::{ByteSource, PeChecksumProgress, PeChecksumProposal, PeChecksumRun};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent},
    layout::Rect,
    text::Line,
    widgets::{Paragraph, Wrap},
};

use super::{
    AnalysisDialog, Dialog, EntryColumn, FileAccess, Ui, is_control_char,
    mouse::ListPointer,
    render::{PANEL, dialog_surface_layout},
};

pub(super) struct ChecksumDialog {
    origin: Option<AnalysisDialog>,
    phase: PeChecksumProgress,
    pub(super) pointer: ListPointer,
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_checksum(&mut self, origin: Option<AnalysisDialog>) {
        match self.editor.begin_pe_checksum() {
            Ok(run) => {
                self.dialog = Some(Dialog::PeChecksum(Box::new(ChecksumDialog {
                    origin,
                    phase: PeChecksumProgress::Pending(run),
                    pointer: ListPointer::default(),
                })));
            }
            Err(error) => {
                self.dialog = origin.map(Dialog::Analysis);
                self.notice(error.to_string());
            }
        }
    }

    pub(super) fn checksum_scanning(&self) -> bool {
        matches!(&self.dialog, Some(Dialog::PeChecksum(dialog)) if matches!(dialog.phase, PeChecksumProgress::Pending(_)))
    }

    pub(super) fn advance_checksum(&mut self) {
        if !self.checksum_scanning() {
            return;
        }
        let Some(Dialog::PeChecksum(mut dialog)) = self.dialog.take() else {
            return;
        };
        let PeChecksumProgress::Pending(run) = dialog.phase else {
            return;
        };
        match self.editor.step_pe_checksum(run) {
            Ok(phase) => {
                dialog.phase = phase;
                self.dialog = Some(Dialog::PeChecksum(dialog));
            }
            Err(error) => {
                self.dialog = dialog.origin.map(Dialog::Analysis);
                self.notice(error.to_string());
            }
        }
    }

    pub(super) fn checksum_key(&mut self, dialog: Box<ChecksumDialog>, key: KeyEvent) {
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            self.dialog = dialog.origin.map(Dialog::Analysis);
            self.hint("PE checksum review canceled");
            return;
        }
        if key.code == KeyCode::Enter
            && key.modifiers.is_empty()
            && let PeChecksumProgress::Ready(proposal) = &dialog.phase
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

impl ChecksumDialog {
    pub(super) fn render(&mut self, frame: &mut Frame<'_>, area: Rect, read_only: bool) {
        let lines = match &self.phase {
            PeChecksumProgress::Pending(run) => progress_lines(run),
            PeChecksumProgress::Ready(proposal) => review_lines(proposal, read_only),
        };
        let surface = dialog_surface_layout(frame, area, 68, 11, " PE CheckSum ", PANEL);
        self.pointer.frame(Rect::default(), 0, 0, surface.close);
        frame.render_widget(
            Paragraph::new(lines)
                .style(PANEL)
                .wrap(Wrap { trim: false }),
            surface.content,
        );
    }
}

fn progress_lines(run: &PeChecksumRun) -> Vec<Line<'static>> {
    let (done, total) = run.position();
    vec![
        Line::raw("Calculating checksum of the logical PE file"),
        Line::raw(format!("Scanned {done} / {total} bytes")),
        Line::raw("Esc cancels"),
    ]
}

fn review_lines(proposal: &PeChecksumProposal, read_only: bool) -> Vec<Line<'static>> {
    let old = proposal.stored();
    let new = proposal.proposed();
    let signature = if proposal.has_certificate() {
        "PE certificate table declared. Authenticode excludes CheckSum."
    } else {
        "CheckSum is excluded from the Authenticode image hash."
    };
    let action = if read_only {
        "Read-only | Esc closes"
    } else if old == new {
        "Checksum already current | Esc closes"
    } else {
        "Enter stages the four-byte field | F9 saves | Esc cancels"
    };
    vec![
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
        Line::raw(signature),
        Line::raw(action),
    ]
}
