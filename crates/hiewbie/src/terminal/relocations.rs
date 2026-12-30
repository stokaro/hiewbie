use hiewbie_core::{InstructionRelocation, InstructionRelocations, formats::StructureRef};
use ratatui::{Frame, layout::Rect, widgets::Paragraph};

use super::KeyCode;
use super::list_scroll::ListScroll;
use super::mouse::ListFrame;
use super::render::{FOCUSED_ROW, HEADER, dialog_surface_layout, row};

pub(super) struct Panel {
    query: InstructionRelocations,
    rows: Vec<InstructionRelocation>,
    scroll: ListScroll,
}

impl Panel {
    pub(super) fn new(query: InstructionRelocations, rows: Vec<InstructionRelocation>) -> Self {
        Self {
            query,
            rows,
            scroll: ListScroll::default(),
        }
    }

    pub(super) fn move_selection(&mut self, code: KeyCode) {
        self.scroll.key(code, self.rows.len());
    }

    pub(super) fn select(&mut self, row: usize) {
        self.scroll.current = row;
    }

    pub(super) fn selection(&self) -> Option<StructureRef> {
        self.rows.get(self.scroll.current).map(|row| row.selection)
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect) -> ListFrame {
        let status = self.query.warning().or_else(|| {
            self.rows
                .is_empty()
                .then_some("No relocations write to this instruction")
        });
        let lines = self.rows.len() + usize::from(status.is_some());
        let title = format!(
            " Instruction relocations @ {:08X} ",
            self.query.instruction.offset.get()
        );
        let surface = dialog_surface_layout(
            frame,
            area,
            70,
            u16::try_from(lines).unwrap_or(u16::MAX).saturating_add(4),
            title,
            HEADER,
        );
        let mut content = surface.content;
        if let Some(status) = status
            && content.height > 0
        {
            frame.render_widget(Paragraph::new(status).style(HEADER), row(content, 0));
            content.y += 1;
            content.height -= 1;
        }
        let count = usize::from(content.height);
        let first = self.scroll.fit(count, self.rows.len());
        let end = (first + count).min(self.rows.len());
        for (line, entry) in self.rows[first..end].iter().enumerate() {
            let style = if first + line == self.scroll.current {
                FOCUSED_ROW
            } else {
                HEADER
            };
            frame.render_widget(
                Paragraph::new(entry.label()).style(style),
                row(content, line as u16),
            );
        }
        ListFrame::list(surface.close, content, first..end)
    }
}
