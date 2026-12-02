//! Read-only decoded byte positions with stored-byte provenance.

use crate::logical_output::Kind;
use hiewbie_core::formats::compressed::{DecodeSection, DecodedSection, LogicalOffset};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use std::fmt::Write as _;

use super::analysis::AnalysisDialog;
use super::render::{PANEL, dialog_surface};
use super::{ByteSource, Dialog, Help, HelpTopic, Ui, escaped_text, is_control_char};

const ROW_BYTES: usize = 16;
const PAGE_ROWS: usize = 8;

enum State {
    Decoding(DecodeSection),
    Ready(DecodedSection),
    Failed(String),
}

pub(super) struct LogicalSectionDialog {
    origin: AnalysisDialog,
    kind: Kind,
    state: State,
    top: usize,
    pub(super) help: Option<Help>,
}

impl LogicalSectionDialog {
    pub(super) fn decode_job(&mut self) -> Option<&mut DecodeSection> {
        match &mut self.state {
            State::Decoding(job) => Some(job),
            _ => None,
        }
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_logical_section(&mut self, origin: AnalysisDialog, source: bool) {
        let Some((reference, offset, kind)) = self.editor.executable().and_then(|image| {
            let kind = Kind::for_format(image.format)?;
            if origin.page.is_symbols() {
                let index = self.symbol_index(origin.page, origin.selected)?;
                let table = self.editor.symbols()?;
                let location = if source {
                    table
                        .logical_record(index)
                        .or_else(|| table.logical_target(index))?
                } else {
                    table
                        .logical_target(index)
                        .or_else(|| table.logical_record(index))?
                };
                Some((
                    image.compressed_section_ref(location.section)?,
                    location.offset,
                    kind,
                ))
            } else {
                let (index, _) = origin.page.structure_rows(image).nth(origin.selected)?;
                let (reference, offset) = image.compressed_at_record(index, source)?;
                Some((reference, offset, kind))
            }
        }) else {
            self.dialog = Some(Dialog::Analysis(origin));
            return;
        };
        let state = match self.editor.start_compressed_section(reference) {
            Ok(job) => State::Decoding(job),
            Err(error) => State::Failed(error.to_string()),
        };
        self.dialog = Some(Dialog::LogicalSection(Box::new(LogicalSectionDialog {
            origin,
            kind,
            state,
            top: (offset.get() as usize) / ROW_BYTES,
            help: None,
        })));
    }

    pub(super) fn logical_section_decoding(&self) -> Option<Kind> {
        let Some(Dialog::LogicalSection(section)) = &self.dialog else {
            return None;
        };
        matches!(section.state, State::Decoding(_)).then_some(section.kind)
    }

    #[cfg(test)]
    pub(super) fn advance_logical_section(&mut self) {
        let Some(Dialog::LogicalSection(section)) = &mut self.dialog else {
            return;
        };
        let State::Decoding(job) = &mut section.state else {
            return;
        };
        match self.editor.step_compressed_section(job) {
            Ok(None) => {}
            Ok(Some(decoded)) => section.state = State::Ready(decoded),
            Err(error) => section.state = State::Failed(error.to_string()),
        }
    }

    pub(super) fn cancel_logical_section(&mut self) {
        self.dialog = match self.dialog.take() {
            Some(Dialog::LogicalSection(section)) => Some(Dialog::Analysis(section.origin)),
            other => other,
        };
    }

    pub(super) fn report_logical_section(&mut self, result: Result<DecodedSection, String>) {
        if let Some(Dialog::LogicalSection(section)) = &mut self.dialog {
            section.state = match result {
                Ok(decoded) => State::Ready(decoded),
                Err(error) => State::Failed(error),
            };
        }
    }

    pub(super) fn logical_section_key(
        &mut self,
        mut section: Box<LogicalSectionDialog>,
        key: KeyEvent,
    ) {
        let Some(key) = Help::route_key(&mut section.help, key) else {
            self.dialog = Some(Dialog::LogicalSection(section));
            return;
        };
        if key.code == KeyCode::F(1)
            && key.modifiers.is_empty()
            && !matches!(section.state, State::Decoding(_))
        {
            section.help = Some(Help::new(match section.kind {
                Kind::ElfSection => HelpTopic::LogicalSection,
                Kind::LxPage => HelpTopic::LogicalPage,
                Kind::NeSegment => HelpTopic::LogicalSegment,
            }));
            self.dialog = Some(Dialog::LogicalSection(section));
            return;
        }
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            self.dialog = Some(Dialog::Analysis(section.origin));
            return;
        }
        if let State::Ready(view) = &section.state {
            let last = view.len().saturating_sub(1) / ROW_BYTES;
            section.top = match key.code {
                KeyCode::Up => section.top.saturating_sub(1),
                KeyCode::Down => (section.top + 1).min(last),
                KeyCode::PageUp => section.top.saturating_sub(PAGE_ROWS),
                KeyCode::PageDown => (section.top + PAGE_ROWS).min(last),
                KeyCode::Home => 0,
                KeyCode::End => last,
                _ => section.top,
            };
        }
        self.dialog = Some(Dialog::LogicalSection(section));
    }

    pub(super) fn render_logical_section(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        section: &LogicalSectionDialog,
    ) {
        let (title, label) = match section.kind {
            Kind::ElfSection => (" ELF logical section (read-only) ", "Section"),
            Kind::LxPage => (" LX logical page (read-only) ", "Page"),
            Kind::NeSegment => (" NE logical segment (read-only) ", "Segment"),
        };
        let content = dialog_surface(frame, area, 100, 24, title, PANEL);
        let mut lines = vec![Line::raw(if matches!(section.state, State::Decoding(_)) {
            "Esc cancels"
        } else {
            "F1 Help | Up/Down / PgUp/PgDn / Home/End / Esc returns"
        })];
        match &section.state {
            State::Decoding(job) => {
                let progress = job.progress();
                lines.push(Line::raw(format!(
                    "Stored bytes {}/{}   decoded {}/{}",
                    progress.input_read,
                    progress.input_len,
                    progress.output_ready,
                    progress.output_len
                )));
                lines.push(Line::raw(format!(
                    "Decoding {}. Esc cancels.",
                    label.to_ascii_lowercase()
                )));
            }
            State::Failed(error) => lines.push(Line::raw(escaped_text(error))),
            State::Ready(view) => {
                if self.editor.executable().is_some_and(|image| {
                    view.is_current(self.editor.document().generation(), image)
                }) {
                    let source = view.source();
                    lines.push(Line::raw(format!(
                        "{label} [{}]  {}  {} logical bytes",
                        source.index,
                        source.encoding,
                        view.len()
                    )));
                    let provenance = if section.kind == Kind::NeSegment {
                        format!(
                            "Segment descriptor FO {:X}+{:X}",
                            source.section_header.offset.get(),
                            source.section_header.len
                        )
                    } else {
                        let (container, header) = if section.kind == Kind::LxPage {
                            ("Object record", "page map record")
                        } else {
                            ("Section header", "compression header")
                        };
                        format!(
                            "{container} FO {:X}+{:X} / {header} FO {:X}+{:X}",
                            source.section_header.offset.get(),
                            source.section_header.len,
                            source.compression_header.offset.get(),
                            source.compression_header.len
                        )
                    };
                    lines.push(Line::raw(provenance));
                    lines.push(Line::raw(format!(
                        "Stored payload FO {:X}+{:X}",
                        source.payload.offset.get(),
                        source.payload.len,
                    )));
                    for row in section.top..section.top + content.height.saturating_sub(4) as usize
                    {
                        let at = row * ROW_BYTES;
                        if at >= view.len() {
                            break;
                        }
                        let count = (view.len() - at).min(ROW_BYTES);
                        let Some(bytes) = view.read(LogicalOffset::new(at as u64), count) else {
                            break;
                        };
                        let mut line = format!("L +{at:08X}  ");
                        for byte in bytes {
                            let _ = write!(line, "{byte:02X} ");
                        }
                        lines.push(Line::raw(line));
                    }
                } else {
                    lines.push(Line::raw(format!(
                        "Logical {} is stale. Esc returns.",
                        label.to_ascii_lowercase()
                    )));
                }
            }
        }
        frame.render_widget(Paragraph::new(lines).style(PANEL), content);
    }
}
