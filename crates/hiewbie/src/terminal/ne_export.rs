//! The native list of named NE entry points.

use hiewbie_core::FileOffset;
use hiewbie_core::formats::{Executable, NeExport, StructureRef};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::field::History;
use super::render::{FOCUSED_ROW, HEADER, nested_table_surface, popup};
use super::wildcard_filter::{self, FilterInput};
use super::{KeyCode, KeyEvent, escaped_text, is_control_char};

#[derive(Clone, Copy)]
pub(super) enum Sort {
    Ordinal,
    Offset,
    Name,
}

pub(super) struct ExportList {
    origin: StructureRef,
    rows: Vec<usize>,
    selected: usize,
    sort: Sort,
    mask: String,
    input: Option<FilterInput>,
    history: History<String>,
}

impl ExportList {
    pub(super) fn new(image: &Executable, cursor: FileOffset) -> Option<Self> {
        if image.ne_exports().is_empty() {
            return None;
        }
        let origin = image.structure_ref(0)?;
        let mut list = Self {
            origin,
            rows: (0..image.ne_exports().len()).collect(),
            selected: 0,
            sort: Sort::Ordinal,
            mask: "*".to_owned(),
            input: None,
            history: History::default(),
        };
        list.sort(image, Sort::Ordinal);
        list.selected = list
            .rows
            .iter()
            .position(|&index| target(image, &image.ne_exports()[index]) == Some(cursor))
            .unwrap_or(0);
        Some(list)
    }

    pub(super) fn is_current(&self, image: &Executable) -> bool {
        image.structure_ref(0) == Some(self.origin)
    }

    pub(super) fn selection(&self, image: &Executable) -> Option<StructureRef> {
        let row = image.ne_exports().get(*self.rows.get(self.selected)?)?;
        image.structure_ref(row.record_index)
    }

    pub(super) fn sort(&mut self, image: &Executable, sort: Sort) {
        self.sort = sort;
        self.update(image);
    }

    fn update(&mut self, image: &Executable) {
        let selected = self.rows.get(self.selected).copied();
        let names = image.ne_exports();
        self.rows.clear();
        self.rows
            .extend(names.iter().enumerate().filter_map(|(index, item)| {
                wildcard_filter::matches(&self.mask, &item.name).then_some(index)
            }));
        self.rows.sort_by(|&left, &right| {
            let (left, right) = (&names[left], &names[right]);
            let key = match self.sort {
                Sort::Ordinal => left.ordinal.cmp(&right.ordinal),
                Sort::Offset => match (target(image, left), target(image, right)) {
                    (Some(a), Some(b)) => a.cmp(&b),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                },
                Sort::Name => {
                    let fold = |byte: u8| byte.to_ascii_lowercase();
                    left.name
                        .bytes()
                        .map(fold)
                        .cmp(right.name.bytes().map(fold))
                }
            };
            key.then(left.ordinal.cmp(&right.ordinal))
                .then(left.record_index.cmp(&right.record_index))
        });
        self.selected = selected
            .and_then(|selected| self.rows.iter().position(|&index| index == selected))
            .unwrap_or(0);
    }

    pub(super) fn filter_open(&self) -> bool {
        self.input.is_some()
    }

    pub(super) fn open_filter(&mut self) {
        let mut input = FilterInput::new(&self.mask);
        input.replace_on_next_input();
        self.input = Some(input);
    }

    pub(super) fn clipboard_key(&mut self, key: KeyEvent) -> bool {
        self.input
            .as_mut()
            .is_some_and(|input| input.clipboard_key(key))
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if let Some(input) = &mut self.input {
            input.paste(data);
        }
    }

    pub(super) fn filter_key(&mut self, image: &Executable, key: KeyEvent) {
        let Some(mut input) = self.input.take() else {
            return;
        };
        if input.has_caret() && (key.code == KeyCode::Esc || is_control_char(key, 'c')) {
            return;
        }
        if input.has_caret() && key.code == KeyCode::Enter && key.modifiers.is_empty() {
            self.mask = input.finish();
            self.history.remember(self.mask.clone());
            self.update(image);
        } else {
            input.edit(key, &self.history);
            self.input = Some(input);
        }
    }

    pub(super) fn move_key(&mut self, key: KeyEvent, page_rows: usize) {
        if !key.modifiers.is_empty() {
            return;
        }
        let last = self.rows.len().saturating_sub(1);
        self.selected = match key.code {
            KeyCode::Up => self.selected.saturating_sub(1),
            KeyCode::Down => self.selected.saturating_add(1).min(last),
            KeyCode::PageUp => self.selected.saturating_sub(page_rows),
            KeyCode::PageDown => self.selected.saturating_add(page_rows).min(last),
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => self.selected,
        };
    }

    pub(super) fn render(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        image: &Executable,
        logical: bool,
    ) {
        let outer = popup(
            area,
            area.width.saturating_sub(8),
            area.height.saturating_sub(4),
        );
        let body = nested_table_surface(
            frame,
            area,
            outer,
            Line::default(),
            Line::from(self.mask.as_str()).centered(),
        );
        let visible = usize::from(body.height);
        let first = self.selected.saturating_sub(visible.saturating_sub(1));
        for (row, &index) in self.rows.iter().skip(first).take(visible).enumerate() {
            let Some(item) = image.ne_exports().get(index) else {
                break;
            };
            let offset = target(image, item).and_then(|offset| {
                if logical {
                    image.file_to_va(offset).ok().map(|address| address.get())
                } else {
                    Some(offset.get())
                }
            });
            let address =
                offset.map_or_else(|| " --------".to_owned(), |value| format!(".{value:08X}"));
            let kind = if item.resident { 'r' } else { 'n' };
            let name = escaped_text(&item.name);
            let text = format!("{:>5}{kind} {address} {name}", item.ordinal);
            let y = body.y + row as u16;
            if first + row == self.selected {
                frame.render_widget(
                    Paragraph::new(text).style(FOCUSED_ROW),
                    Rect::new(body.x.saturating_add(1), y, body.width.saturating_sub(2), 1),
                );
            } else {
                let content = text.trim_start();
                let start = (text.len() - content.len() + 1) as u16;
                frame.render_widget(
                    Paragraph::new(content).style(HEADER.fg(Color::Blue)),
                    Rect::new(
                        body.x.saturating_add(start),
                        y,
                        body.width.saturating_sub(start),
                        1,
                    ),
                );
            }
        }
        if let Some(input) = &self.input {
            input.render(frame, area, true, &self.history);
        }
    }
}

fn target(image: &Executable, item: &NeExport) -> Option<FileOffset> {
    image
        .records
        .get(item.record_index)?
        .target
        .map(|span| span.offset)
}
