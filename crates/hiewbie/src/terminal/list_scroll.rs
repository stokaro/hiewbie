//! The scrolling of a HIEW 8.63 list, such as a HEM Window or the PE imports.
//!
//! HIEW highlights the current line and scrolls only when it leaves the window.
//! PgDn and PgUp turn a page and put it on the last or first visible line. The
//! renderer measures the page and keeps the first line in range.

use std::cell::Cell;

use super::KeyCode;

/// The current line of a list and its first visible line.
#[derive(Debug, Default)]
pub(super) struct ListScroll {
    pub(super) current: usize,
    top: Cell<usize>,
    page: Cell<usize>,
}

impl ListScroll {
    /// Moves for a movement key; `false` for any other key.
    pub(super) fn key(&mut self, code: KeyCode, lines: usize) -> bool {
        let last = lines.saturating_sub(1);
        let page = self.page.get().max(1);
        let last_top = lines.saturating_sub(page);
        let top = self.top.get();
        match code {
            KeyCode::Down => {
                self.current = (self.current + 1).min(last);
                if self.current >= top + page {
                    self.top.set(self.current + 1 - page);
                }
            }
            KeyCode::Up => {
                self.current = self.current.saturating_sub(1);
                if self.current < top {
                    self.top.set(self.current);
                }
            }
            KeyCode::PageDown => {
                let top = (top + page).min(last_top);
                self.top.set(top);
                self.current = (top + page - 1).min(last);
            }
            KeyCode::PageUp => {
                let top = top.saturating_sub(page);
                self.top.set(top);
                self.current = top;
            }
            KeyCode::Home => {
                self.top.set(0);
                self.current = 0;
            }
            KeyCode::End => {
                self.top.set(last_top);
                self.current = last;
            }
            _ => return false,
        }
        true
    }

    /// `key` for a list that keeps the current line itself.
    pub(super) fn step(&mut self, code: KeyCode, current: &mut usize, lines: usize) -> bool {
        self.current = *current;
        let moved = self.key(code, lines);
        *current = self.current;
        moved
    }

    /// Records the page the renderer has and returns the first visible line.
    pub(super) fn fit(&self, page: usize, lines: usize) -> usize {
        self.show(self.current, page, lines)
    }

    /// `fit` for a list that keeps the current line itself.
    pub(super) fn show(&self, current: usize, page: usize, lines: usize) -> usize {
        let page = page.max(1);
        self.page.set(page);
        let top = self
            .top
            .get()
            .min(lines.saturating_sub(page))
            .max((current + 1).saturating_sub(page))
            .min(current);
        self.top.set(top);
        top
    }
}
