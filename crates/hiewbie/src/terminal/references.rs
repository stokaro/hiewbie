use hiewbie_core::{
    ByteSource, Command, FileOffset, ReferenceDomain, ReferenceList, ReferenceListProgress,
    ReferenceScope, ViewMode,
};
use ratatui::{
    Frame,
    layout::Rect,
    text::Line,
    widgets::{Paragraph, Wrap},
};

use super::modal_keys::{self, Bar, HELP_KEYS};
use super::render::{FOCUSED_ROW, HEADER, dialog_surface, row};
use super::{
    Dialog, Help, HelpTopic, KeyCode, KeyEvent, Ui, UiAction, escaped_text, is_control_char,
};

pub(super) const STEP_BYTES: usize = 4096;

#[derive(Default)]
pub(super) struct ReferenceBrowser {
    selected: usize,
    first: usize,
    error: Option<String>,
    pub(super) help: Option<Help>,
}

pub(super) struct ReferenceReturn {
    browser: Box<ReferenceBrowser>,
    mode: ViewMode,
    cursor: FileOffset,
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn scanning_reference_list(&self) -> bool {
        matches!(&self.dialog, Some(Dialog::References(browser))
            if browser.error.is_none() && browser.help.is_none())
            && self
                .editor
                .reference_list()
                .is_some_and(|list| list.progress() == ReferenceListProgress::Scanning)
    }

    pub(super) fn report_reference_list_error(&mut self, error: impl std::fmt::Display) {
        if let Some(Dialog::References(browser)) = &mut self.dialog {
            browser.error = Some(escaped_text(&error.to_string()));
        }
    }

    pub(super) fn reopen_reference_list_at_origin(&mut self) {
        if self.editor.reference_list().is_none() {
            self.reference_return = None;
            return;
        }
        if self.reference_return.as_ref().is_some_and(|origin| {
            self.editor.mode() == origin.mode && self.editor.cursor() == origin.cursor
        }) && let Some(origin) = self.reference_return.take()
        {
            self.dialog = Some(Dialog::References(origin.browser));
        }
    }

    pub(super) fn reference_list_key(
        &mut self,
        mut browser: Box<ReferenceBrowser>,
        key: KeyEvent,
    ) -> UiAction {
        let Some(key) = Help::route_key(&mut browser.help, key) else {
            self.dialog = Some(Dialog::References(browser));
            return UiAction::Continue;
        };
        if modal_keys::action(HELP_KEYS, key).is_some() {
            browser.help = Some(Help::new(HelpTopic::ReferenceResults));
        } else if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            self.reference_return = None;
            return self.dispatch(Command::CloseReferenceList);
        }
        if browser.help.is_some() || !key.modifiers.is_empty() {
            self.dialog = Some(Dialog::References(browser));
            return UiAction::Continue;
        }
        let count = self
            .editor
            .reference_list()
            .map_or(0, |list| list.hits().len());
        match key.code {
            KeyCode::Up => browser.selected = browser.selected.saturating_sub(1),
            KeyCode::Down => browser.selected = (browser.selected + 1).min(count.saturating_sub(1)),
            KeyCode::Home => browser.selected = 0,
            KeyCode::End => browser.selected = count.saturating_sub(1),
            KeyCode::PageUp | KeyCode::PageDown
                if self.editor.reference_list().is_some_and(|list| {
                    if key.code == KeyCode::PageUp {
                        list.has_previous_page()
                    } else {
                        list.progress() == ReferenceListProgress::More
                    }
                }) =>
            {
                match self
                    .editor
                    .dispatch(Command::ChangeReferencePage(key.code == KeyCode::PageUp))
                {
                    Ok(_) => *browser = ReferenceBrowser::default(),
                    Err(error) => browser.error = Some(escaped_text(&error.to_string())),
                }
            }
            KeyCode::Enter if browser.selected < count => {
                let mode = self.editor.mode();
                let cursor = self.editor.cursor();
                match self.dispatch_checked(Command::FollowReferenceHit(browser.selected)) {
                    Ok(action) => {
                        self.reference_return = Some(ReferenceReturn {
                            browser,
                            mode,
                            cursor,
                        });
                        return action;
                    }
                    Err(error) => browser.error = Some(escaped_text(&error.to_string())),
                }
            }
            _ => {}
        }
        self.dialog = Some(Dialog::References(browser));
        UiAction::Continue
    }
}

impl ReferenceBrowser {
    pub(super) fn render_functions(&self, frame: &mut Frame<'_>, area: Rect) {
        let bindings = if self.help.is_some() { &[] } else { HELP_KEYS };
        modal_keys::render(frame, area, bindings, Bar::Wide);
    }

    pub(super) fn render(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        list: Option<&ReferenceList>,
        metadata_bytes: Option<usize>,
    ) {
        let content = dialog_surface(
            frame,
            area,
            area.width.saturating_sub(2),
            area.height.saturating_sub(4),
            Line::from(list.map_or_else(
                || " References ".to_owned(),
                |list| format!(" References to {} ", list.query().destination_label()),
            ))
            .centered(),
            HEADER,
        );
        let Some(list) = list else {
            frame.render_widget(
                Paragraph::new("Reference list is unavailable or stale").style(HEADER),
                row(content, 0),
            );
            return;
        };
        let query = list.query();
        let scope = match query.scope {
            ReferenceScope::Image if query.domain == ReferenceDomain::Raw => "File",
            ReferenceScope::Image => "Image",
            ReferenceScope::Selection => "Selection",
            ReferenceScope::Region => "Region",
        };
        let stride = if query.bytewise { "1b" } else { "Cmd" };
        let endian = match query.endian {
            hiewbie_core::formats::Endian::Little => "LE",
            hiewbie_core::formats::Endian::Big => "BE",
        };
        let mut profile = query.source_profile_label();
        if let Some(cpu) = query.cpu {
            profile.push_str(&format!(" {cpu}"));
        }
        if let Some(revision) = query
            .arm_revision
            .filter(|_| !query.source_modes().is_empty())
        {
            profile.push_str(&format!(" {revision}"));
        }
        let end = query.range.offset.get() + query.range.len;
        let policy = if query.mode.is_x86() && query.hiew_x86 {
            " HIEW"
        } else {
            ""
        };
        let summary = format!(
            "{scope} {:X}..{end:X}  {profile}{policy} {endian} {stride}",
            query.range.offset.get(),
        );
        let boundary = query.instruction_starts();
        let kinds = query.classes();
        let progress = match list.progress() {
            ReferenceListProgress::Scanning => metadata_bytes.map_or_else(
                || format!("Scanning {:X}", list.position().get()),
                |bytes| format!("Preparing metadata  {bytes} B read"),
            ),
            ReferenceListProgress::More => format!("{} hits  PgDn more", list.hits().len()),
            ReferenceListProgress::Complete if list.hits().is_empty() => "No references".to_owned(),
            ReferenceListProgress::Complete => format!("{} hits  end", list.hits().len()),
            ReferenceListProgress::Incomplete => format!(
                "{} hits  {}",
                list.hits().len(),
                list.incomplete_reason()
                    .unwrap_or("Incomplete reference metadata"),
            ),
        };
        let back = if list.has_previous_page() {
            "  PgUp back"
        } else {
            ""
        };
        let mut status = format!(
            "Page {}  {}{back}",
            list.page(),
            self.error.as_deref().unwrap_or(&progress)
        );
        // The reason of an extension can be longer than the line. Then it
        // goes below the hits, where the list has free rows.
        let below = list
            .incomplete_reason()
            .filter(|_| self.error.is_none() && status.len() > usize::from(content.width))
            .and_then(|reason| {
                let used = u16::try_from(list.hits().len()).ok()?.checked_add(5)?;
                let height = content.height.checked_sub(used).filter(|rows| *rows >= 3)?;
                let area = Rect {
                    y: content.y + used,
                    height,
                    ..content
                };
                Some((area, reason))
            });
        if let Some((area, reason)) = below {
            status = format!(
                "Page {}  {} hits  incomplete{back}",
                list.page(),
                list.hits().len()
            );
            frame.render_widget(
                Paragraph::new(escaped_text(reason))
                    .style(HEADER)
                    .wrap(Wrap { trim: true }),
                area,
            );
        }
        for (index, line) in [summary.as_str(), boundary, kinds, status.as_str()]
            .into_iter()
            .enumerate()
        {
            if index < usize::from(content.height) {
                frame.render_widget(
                    Paragraph::new(line).style(HEADER),
                    row(content, index as u16),
                );
            }
        }
        let rows = usize::from(content.height.saturating_sub(4));
        if rows == 0 {
            return;
        }
        self.selected = self.selected.min(list.hits().len().saturating_sub(1));
        self.first = self
            .first
            .clamp(self.selected.saturating_sub(rows - 1), self.selected);
        for (line, hit) in list.hits().iter().skip(self.first).take(rows).enumerate() {
            let code = hit
                .bytes()
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<String>();
            let mut kind = if let Some(record) = hit.kind.relocation_record() {
                format!("{} ({:X})", hit.kind, record.offset.get())
            } else {
                hit.kind.to_string()
            };
            if let Some(mode) = hit
                .instruction_mode
                .filter(|_| query.source_modes().len() > 1)
            {
                kind.push_str(&format!(" ({mode})"));
            }
            let label = format!("{:016X}  {kind:<24}  {code}", hit.source.offset.get());
            let style = if self.first + line == self.selected {
                FOCUSED_ROW
            } else {
                HEADER
            };
            frame.render_widget(
                Paragraph::new(label).style(style),
                row(content, 4 + line as u16),
            );
        }
    }
}
