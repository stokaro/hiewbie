//! The window of a message that needs more than a third of the screen (WIN-04).

use std::cell::Cell;
use std::time::Instant;

use hiewbie_core::ByteSource;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::mouse::ListGesture;
use super::render::{HEADER, list_surface_layout, popup};
use super::symbol_info::wrap;
use super::{Ui, UiAction};

pub(super) struct MessageWindow {
    text: String,
    first: usize,
    /// The text lines and the visible lines of the last drawing.
    drawn: Cell<(usize, usize)>,
}

impl MessageWindow {
    fn new(text: String) -> Self {
        Self {
            text,
            first: 0,
            drawn: Cell::new((0, 0)),
        }
    }

    /// The movement keys scroll, and any other key closes the window.
    fn key(mut self, key: KeyEvent) -> Option<Self> {
        let (lines, page) = self.drawn.get();
        let last = lines.saturating_sub(page);
        if !key.modifiers.is_empty() {
            return None;
        }
        self.first = match key.code {
            KeyCode::Up => self.first.saturating_sub(1),
            KeyCode::Down => self.first + 1,
            KeyCode::PageUp => self.first.saturating_sub(page),
            KeyCode::PageDown => self.first + page,
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => return None,
        }
        .min(last);
        Some(self)
    }

    /// Draw the window and return the place of its close button.
    fn render(&self, frame: &mut Frame<'_>, area: Rect) -> Rect {
        // Four columns of the screen stay free on each side.
        let width = usize::from(area.width).saturating_sub(16).max(1);
        let lines = wrap(&self.text, width);
        let height = (lines.len() + 4).min(usize::from(area.height).saturating_sub(4).max(5));
        let outer = popup(area, width as u16 + 8, height as u16);
        let page = usize::from(outer.height).saturating_sub(4);
        let first = self.first.min(lines.len().saturating_sub(page));
        let footer = if lines.len() > page {
            let end = first + page;
            Line::from(format!(" {}-{end} of {} ", first + 1, lines.len())).centered()
        } else {
            Line::default()
        };
        let title = Line::from(" Message ").centered();
        let surface = list_surface_layout(frame, area, outer, title, footer);
        let body = surface.content;
        self.drawn.set((lines.len(), usize::from(body.height)));
        for (line, y) in lines.into_iter().skip(first).zip(body.y..body.bottom()) {
            frame.render_widget(
                Paragraph::new(line).style(HEADER),
                Rect::new(body.x, y, body.width, 1),
            );
        }
        surface.close
    }
}

impl<S: ByteSource> Ui<S> {
    /// Show the message in a window while its rows would hide more than a third
    /// of the screen. A larger terminal brings the rows back.
    pub(super) fn place_message(&mut self, area: Rect) {
        let limit = usize::from(area.height / 3).max(1);
        // A smaller terminal shows no document and no message.
        let long = self.show_hex_message
            && self.screen_export.is_none()
            && area.width >= 23
            && area.height >= 5
            && self.message_rows(area.width) > limit;
        if !long {
            self.message_window = None;
        } else if self
            .message_window
            .as_ref()
            .is_none_or(|window| window.text != self.message)
        {
            self.message_window = Some(MessageWindow::new(self.message.clone()));
        }
    }

    pub(super) fn render_message_window(&mut self, frame: &mut Frame<'_>, area: Rect) {
        if let Some(window) = &self.message_window {
            let close = window.render(frame, area);
            self.shortcut_pointer.frame(Rect::default(), 0, 0, close);
        }
    }

    /// Whether the window took the key.
    pub(super) fn message_window_key(&mut self, key: KeyEvent) -> bool {
        let Some(window) = self.message_window.take() else {
            return false;
        };
        self.message_window = window.key(key);
        self.show_hex_message = self.message_window.is_some();
        true
    }

    pub(super) fn message_window_mouse(
        &mut self,
        event: MouseEvent,
        now: Instant,
    ) -> Option<UiAction> {
        let code = match self.shortcut_pointer.gesture(event, now)? {
            ListGesture::Close => KeyCode::Esc,
            ListGesture::Scroll(true) => KeyCode::Down,
            ListGesture::Scroll(false) => KeyCode::Up,
            ListGesture::Select(_) | ListGesture::Activate(_) => return None,
        };
        self.message_window_key(KeyEvent::new(code, KeyModifiers::NONE));
        Some(UiAction::Continue)
    }
}
