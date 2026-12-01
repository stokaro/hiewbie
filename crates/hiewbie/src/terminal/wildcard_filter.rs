use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use crate::terminal::field::{Field, History, HistoryMenu, check_paste};
use crate::terminal::render::{PANEL, dialog_surface_layout, render_edit_field};

const MAX_PATTERN: usize = 40;
const FIELD: Style = Style::new().fg(Color::White).bg(Color::Cyan);

pub(super) struct FilterInput {
    pattern: Field<char>,
    menu: Option<HistoryMenu>,
    error: Option<&'static str>,
}

impl FilterInput {
    pub(super) fn new(pattern: &str) -> Self {
        Self {
            pattern: Field::new(pattern.chars().collect()),
            menu: None,
            error: None,
        }
    }

    pub(super) fn replace_on_next_input(&mut self) {
        self.pattern.replace_on_next_input();
    }

    pub(super) fn finish(self) -> String {
        if self.pattern.values().is_empty() {
            "*".into()
        } else {
            self.pattern.text()
        }
    }

    pub(super) fn has_caret(&self) -> bool {
        self.menu.is_none()
    }

    pub(super) fn edit(&mut self, key: KeyEvent, history: &History<String>) {
        if self.menu.is_some() {
            if let Some(value) = history.pick(&mut self.menu, key) {
                self.pattern.set(value.chars().collect());
                self.error = None;
            }
            return;
        }
        match (key.code, key.modifiers) {
            (KeyCode::PageDown, KeyModifiers::NONE) => self.menu = history.menu(),
            (KeyCode::Char(character), KeyModifiers::NONE | KeyModifiers::SHIFT)
                if mask_character(character) =>
            {
                self.error = self.pattern.type_char(character, MAX_PATTERN).err();
            }
            _ if self.pattern.edits(key) => self.error = None,
            _ => {}
        }
    }

    pub(super) fn clipboard_key(&mut self, key: KeyEvent) -> bool {
        use crate::terminal::clipboard;

        let limit = self.has_caret().then_some(MAX_PATTERN);
        let Some(result) = clipboard::request(key, limit, clipboard::read) else {
            return false;
        };
        self.paste(result.as_deref().map_err(|&error| error));
        true
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        self.error = data
            .and_then(|text| {
                check_paste(text, MAX_PATTERN)?;
                if !text.chars().all(mask_character) {
                    return Err("Paste requires an ASCII wildcard mask");
                }
                self.pattern.put_text(text, MAX_PATTERN)
            })
            .err();
    }

    pub(super) fn render(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        show_caret: bool,
        history: &History<String>,
    ) -> Rect {
        let center = Rect::new(
            area.x,
            area.y.saturating_add(1),
            area.width,
            area.height.saturating_sub(1),
        );
        let surface = dialog_surface_layout(
            frame,
            center,
            48,
            5 + u16::from(self.error.is_some()),
            Line::raw("Enter filter").centered(),
            PANEL,
        );
        let body = surface.content.inner(Margin::new(1, 0));
        if body.is_empty() {
            return surface.close;
        }
        let text = self.pattern.text();
        let caret = (show_caret && self.has_caret()).then_some(self.pattern.caret());
        let field = Rect::new(body.x, body.y, body.width, 1);
        render_edit_field(frame, field, &text, caret, FIELD, true);
        if let Some(error) = self.error {
            let row = Rect::new(body.x, body.y + 1, body.width, 1);
            if row.bottom() <= body.bottom() {
                frame.render_widget(Paragraph::new(error).style(PANEL), row);
            }
        }
        if let Some(menu) = &self.menu {
            history.render(menu, frame, area, Clone::clone);
        }
        surface.close
    }
}

fn mask_character(character: char) -> bool {
    character.is_ascii_graphic() || character == ' '
}

pub(super) fn matches(pattern: &str, name: &str) -> bool {
    let pattern = pattern.as_bytes();
    let mut index = 0;
    let mut star = None;
    let mut remaining = name.chars();
    while let Some(character) = remaining.next() {
        while pattern.get(index) == Some(&b'*') {
            index += 1;
            // Retry this character from immediately after the last star if needed.
            star = Some((index, remaining.clone()));
        }
        match pattern.get(index) {
            Some(b'?') => index += 1,
            Some(byte) if char::from(*byte).eq_ignore_ascii_case(&character) => index += 1,
            _ => match &mut star {
                Some((retry_index, retry)) => {
                    index = *retry_index;
                    remaining = retry.clone();
                    retry.next();
                }
                None => return false,
            },
        }
    }
    pattern[index..].iter().all(|&byte| byte == b'*')
}
