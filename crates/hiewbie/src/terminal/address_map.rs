//! The slots, banks and vectors of an extension's address map (ADR 0015).
//!
//! Shift+F8 opens the list while a map applies. Enter on a bank shows it in
//! its slot through `analysis.select-bank`; Enter on a vector goes to its
//! address. HIEW 8.63 has no such list; see MAP-01 in the UX register.

use hiewbie_core::formats::VirtualAddress;
use hiewbie_core::{ByteSource, Command, Editor};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use ratatui::layout::{Margin, Rect};
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::mouse::{ListGesture, ListPointer};
use super::render::{FOCUSED_ROW, HEADER, dialog_surface_layout, row};
use super::{Dialog, Ui, UiAction};

/// The widest list, in cells, before the frame.
const WIDTH: u16 = 58;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Choice {
    Heading,
    Bank { slot: usize, bank: usize },
    Vector(u64),
}

pub(super) struct MapPicker {
    title: String,
    rows: Vec<(Choice, String)>,
    selected: usize,
    top: usize,
    pub(super) pointer: ListPointer,
}

impl MapPicker {
    /// The list of the map that applies, or `None` without one.
    pub(super) fn new<S: ByteSource>(editor: &Editor<S>) -> Option<Self> {
        let (space, map) = editor.address_map()?;
        let digits = usize::from(space.address_bits).div_ceil(4);
        let mut rows = Vec::new();
        let mut selected = None;
        for slot in &map.slots {
            rows.push((
                Choice::Heading,
                format!("Slot {}  {}", slot.slot, slot.name),
            ));
            let current = map.current_bank(slot.slot);
            let mut banks: Vec<_> = map.banks_of(slot.slot).collect();
            banks.sort_by_key(|bank| bank.bank);
            for bank in banks {
                let shown = current == Some(bank.bank);
                if shown && selected.is_none() {
                    selected = Some(rows.len());
                }
                rows.push((
                    Choice::Bank {
                        slot: slot.slot,
                        bank: bank.bank,
                    },
                    format!(
                        " {} {:>4}  {:<24} {:X}+{:X}",
                        if shown { '*' } else { ' ' },
                        bank.bank,
                        bank.name,
                        bank.file.get(),
                        bank.length
                    ),
                ));
            }
        }
        if !map.vectors.is_empty() {
            rows.push((Choice::Heading, "Vectors".into()));
            for vector in &map.vectors {
                rows.push((
                    Choice::Vector(vector.address),
                    format!(
                        "   .{:0digits$X}  {:<16}{}",
                        vector.address,
                        vector.name,
                        if vector.entry { " entry" } else { "" }
                    ),
                ));
            }
        }
        let first = rows
            .iter()
            .position(|(choice, _)| *choice != Choice::Heading)?;
        Some(Self {
            title: format!(" {} ", space.label()),
            rows,
            selected: selected.unwrap_or(first),
            top: 0,
            pointer: ListPointer::default(),
        })
    }

    /// Move to the next selectable row in `direction`, `steps` times.
    fn step(&mut self, forward: bool, steps: usize) {
        for _ in 0..steps {
            let next = if forward {
                (self.selected + 1..self.rows.len()).find(|&index| self.selectable(index))
            } else {
                (0..self.selected)
                    .rev()
                    .find(|&index| self.selectable(index))
            };
            match next {
                Some(index) => self.selected = index,
                None => break,
            }
        }
    }

    fn selectable(&self, index: usize) -> bool {
        self.rows
            .get(index)
            .is_some_and(|(choice, _)| *choice != Choice::Heading)
    }

    pub(super) fn render(&mut self, frame: &mut Frame<'_>, area: Rect) {
        // A blank row and the border above and below the list.
        let height = u16::try_from(self.rows.len())
            .unwrap_or(u16::MAX)
            .saturating_add(4)
            .min(area.height.saturating_sub(2));
        let surface = dialog_surface_layout(
            frame,
            area,
            WIDTH.min(area.width),
            height,
            Line::from(self.title.as_str()).centered(),
            HEADER,
        );
        let content = surface.content.inner(Margin::new(1, 0));
        let visible = usize::from(content.height).max(1);
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + visible {
            self.top = self.selected + 1 - visible;
        }
        self.pointer
            .frame(content, self.top, self.rows.len(), surface.close);
        for (line, (choice, text)) in self.rows.iter().enumerate().skip(self.top).take(visible) {
            let style = if line == self.selected {
                FOCUSED_ROW
            } else if *choice == Choice::Heading {
                HEADER
            } else {
                HEADER.fg(Color::Blue)
            };
            frame.render_widget(
                Paragraph::new(text.as_str()).style(style),
                row(content, (line - self.top) as u16),
            );
        }
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_address_map(&mut self) {
        self.editor.refresh_analysis();
        match MapPicker::new(&self.editor) {
            Some(picker) => self.dialog = Some(Dialog::AddressMap(picker)),
            None => {
                let reason = self
                    .editor
                    .address_map_problem()
                    .unwrap_or("No extension address map applies to this document")
                    .to_owned();
                self.notice(reason);
            }
        }
    }

    pub(super) fn address_map_key(&mut self, mut picker: MapPicker, key: KeyEvent) -> UiAction {
        picker.pointer.reset();
        if key.modifiers != KeyModifiers::NONE {
            self.dialog = Some(Dialog::AddressMap(picker));
            return UiAction::Continue;
        }
        let page = self.visible_rows.max(1);
        match key.code {
            KeyCode::Up => picker.step(false, 1),
            KeyCode::Down => picker.step(true, 1),
            KeyCode::PageUp => picker.step(false, page),
            KeyCode::PageDown => picker.step(true, page),
            KeyCode::Home => picker.step(false, usize::MAX),
            KeyCode::End => picker.step(true, usize::MAX),
            KeyCode::Enter => {
                return match picker.rows[picker.selected].0 {
                    Choice::Bank { slot, bank } => {
                        let action = self.dispatch(Command::SelectBank { slot, bank });
                        if self.editor.selected_bank(slot) == Some(bank) {
                            self.hint(format!("Slot {slot} shows bank {bank}"));
                        }
                        action
                    }
                    Choice::Vector(address) => {
                        self.dispatch(Command::GotoVirtual(VirtualAddress::new(address)))
                    }
                    Choice::Heading => UiAction::Continue,
                };
            }
            _ => {}
        }
        self.dialog = Some(Dialog::AddressMap(picker));
        UiAction::Continue
    }

    pub(super) fn address_map_mouse(
        &mut self,
        event: MouseEvent,
        now: std::time::Instant,
    ) -> Option<UiAction> {
        let Some(Dialog::AddressMap(picker)) = &mut self.dialog else {
            return None;
        };
        let code = match picker.pointer.gesture(event, now)? {
            ListGesture::Select(row) => {
                if picker.selectable(row) {
                    picker.selected = row;
                }
                return Some(UiAction::Continue);
            }
            ListGesture::Activate(row) => {
                if !picker.selectable(row) {
                    return Some(UiAction::Continue);
                }
                picker.selected = row;
                KeyCode::Enter
            }
            ListGesture::Scroll(true) => KeyCode::Down,
            ListGesture::Scroll(false) => KeyCode::Up,
            ListGesture::Close => KeyCode::Esc,
        };
        Some(self.key(KeyEvent::new(code, KeyModifiers::NONE)))
    }
}
