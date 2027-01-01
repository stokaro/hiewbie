//! Alt+L in Decode: show every place on the screen that has the same text.

use hiewbie_core::ByteSource;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Margin, Rect};
use ratatui::style::Color;
use ratatui::text::Span;

use super::field::TextField;
use super::render::{PANEL, dialog_surface_with_dimmed_shadow};
use super::{Dialog, Ui, UiAction, is_control_char};
use crate::settings::cursor::CaretMode;

/// HIEW 8.63 has the same window. An empty text removes the highlight.
pub(super) struct HighlightPrompt {
    field: TextField,
}

impl HighlightPrompt {
    pub(super) fn limit(&self) -> usize {
        self.field.limit()
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.field.caret_mode()
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) -> Result<(), &'static str> {
        self.field.paste(data)
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let title = "═Enter highlight code═";
        let content = dialog_surface_with_dimmed_shadow(frame, area, 28, 5, title, PANEL);
        self.field
            .render(frame, content.inner(Margin::new(1, 0)), true, true);
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_highlight(&mut self) {
        self.dialog = Some(Dialog::Highlight(HighlightPrompt {
            field: TextField::highlight(&self.code_highlight),
        }));
    }

    pub(super) fn highlight_key(&mut self, mut prompt: HighlightPrompt, key: KeyEvent) -> UiAction {
        if is_control_char(key, 'c')
            || (key.code, key.modifiers) == (KeyCode::Esc, KeyModifiers::NONE)
        {
            return UiAction::Continue;
        }
        if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
            self.code_highlight = prompt.field.text();
            return UiAction::Continue;
        }
        if let Err(error) = prompt.field.edit(key) {
            self.notice(error);
        }
        self.dialog = Some(Dialog::Highlight(prompt));
        UiAction::Continue
    }
}

/// Put a gray background behind each `text` in a row of Decode. The letter case
/// makes no difference, and a part of a word counts too, as in HIEW 8.63.
pub(super) fn mark(spans: Vec<Span<'static>>, text: &str) -> Vec<Span<'static>> {
    if text.is_empty() {
        return spans;
    }
    let row: String = spans.iter().map(|span| span.content.as_ref()).collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at + text.len() <= row.len() {
        if row.as_bytes()[at..at + text.len()].eq_ignore_ascii_case(text.as_bytes()) {
            found.push(at..at + text.len());
            at += text.len();
        } else {
            at += 1;
        }
    }
    if found.is_empty() {
        return spans;
    }
    let mut marked = Vec::with_capacity(spans.len() + 2 * found.len());
    let mut start = 0;
    for span in spans {
        let end = start + span.content.len();
        let mut at = start;
        for hit in &found {
            let (first, last) = (hit.start.clamp(at, end), hit.end.clamp(at, end));
            if first == last {
                continue;
            }
            for (range, style) in [
                (at..first, span.style),
                (first..last, span.style.bg(Color::DarkGray)),
            ] {
                if !range.is_empty() {
                    marked.push(Span::styled(row[range].to_owned(), style));
                }
            }
            at = last;
        }
        if at < end {
            marked.push(Span::styled(row[at..end].to_owned(), span.style));
        }
        start = end;
    }
    marked
}

#[cfg(test)]
mod tests {
    use ratatui::style::{Color, Style};
    use ratatui::text::Span;

    use super::mark;

    #[test]
    fn a_highlight_crosses_the_colors_of_a_row_and_keeps_its_text() {
        let blue = Style::new().fg(Color::Blue);
        let row = || {
            vec![
                Span::raw("mov "),
                Span::styled("EAX", blue),
                Span::raw(",[eax] ;é"),
            ]
        };
        let shown = |text: &str| {
            let marked = mark(row(), text);
            let joined: String = marked.iter().map(|span| span.content.as_ref()).collect();
            assert_eq!(joined, "mov EAX,[eax] ;é");
            marked
                .into_iter()
                .filter(|span| span.style.bg == Some(Color::DarkGray))
                .map(|span| (span.content.into_owned(), span.style.fg))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            shown("eax"),
            [
                ("EAX".to_owned(), Some(Color::Blue)),
                ("eax".to_owned(), None)
            ]
        );
        assert_eq!(
            shown("X,["),
            [("X".to_owned(), Some(Color::Blue)), (",[".to_owned(), None)]
        );
        assert_eq!(shown("é"), [("é".to_owned(), None)]);
        assert_eq!(shown("ebx"), []);
        assert_eq!(shown(""), []);
        assert_eq!(shown("a row that is longer than this one"), []);
    }
}
