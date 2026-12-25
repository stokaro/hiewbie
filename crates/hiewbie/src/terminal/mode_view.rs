use hiewbie_core::{ByteSource, Command, FileOffset, ViewMode};

use super::{Ui, hex_view::centered_hex_origin};

#[derive(Clone, Copy)]
struct BinaryViewport {
    cursor: FileOffset,
    top: u64,
    unaligned: bool,
}

#[derive(Default)]
pub(super) struct ModeViewports {
    hex: Option<BinaryViewport>,
    code: Option<BinaryViewport>,
    text_entry: Option<FileOffset>,
    pub(super) reference_cursor: Option<FileOffset>,
}

impl ModeViewports {
    fn binary(&mut self, mode: ViewMode) -> &mut Option<BinaryViewport> {
        match mode {
            ViewMode::Hex => &mut self.hex,
            ViewMode::Code => &mut self.code,
            ViewMode::Text => unreachable!("Text uses its line viewport"),
        }
    }

    pub(super) fn set_text_entry(&mut self, offset: FileOffset) {
        self.text_entry = Some(offset);
    }

    pub(super) fn forget_text_entry(&mut self) {
        if self.text_entry.is_some() {
            *self = Self::default();
        }
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn switch_viewport(&mut self, previous: ViewMode, cursor: FileOffset) {
        if previous != ViewMode::Text {
            *self.mode_viewports.binary(previous) = Some(BinaryViewport {
                cursor,
                top: self.top,
                unaligned: self.hex_unaligned,
            });
        }
        self.hex_unaligned = false;
        let mode = self.editor.mode();
        if mode == ViewMode::Text {
            self.prepare_text(self.viewport_area);
            self.align_text_entry(cursor);
            return;
        }
        let entry = self.mode_viewports.text_entry.take();
        if let Some(offset) = entry.filter(|&offset| offset != self.editor.cursor()) {
            let navigation =
                if mode == ViewMode::Hex && offset.get() == self.editor.document().len() {
                    Command::GotoHexEof
                } else {
                    Command::Goto(offset)
                };
            // The change of the view implies the way back too.
            let recording = self.editor.pause_recording();
            let _ = self.editor.dispatch(navigation);
            self.editor.resume_recording(recording, &[]);
        }
        let cursor = self.editor.cursor();
        let reference_cursor = self.mode_viewports.reference_cursor.take();
        if mode == ViewMode::Hex && reference_cursor == Some(cursor) {
            let stride = self.hex_layout(self.viewport_area.width).bytes_per_row as u64;
            let rows = u64::from(self.viewport_area.height.saturating_sub(2).max(1));
            self.top = centered_hex_origin(cursor, stride, rows);
        } else if entry.is_some()
            && let Some(saved) = self
                .mode_viewports
                .binary(mode)
                .filter(|saved| saved.cursor == cursor)
        {
            self.top = saved.top;
            self.hex_unaligned = saved.unaligned;
        } else if mode == ViewMode::Code {
            // Start with the first Decode page. The renderer reanchors at the
            // selected byte if that page does not contain it.
            self.top = 0;
        } else if previous == ViewMode::Text {
            self.top = if entry.is_some() {
                self.initial_hex_top(cursor)
            } else {
                self.text.top(cursor.get())
            };
        }
    }

    fn initial_hex_top(&self, cursor: FileOffset) -> u64 {
        let stride = self.hex_layout(self.viewport_area.width).bytes_per_row as u64;
        let rows = u64::from(self.viewport_area.height.saturating_sub(2).max(1));
        if cursor.get() < stride * rows {
            0
        } else if let Some(saved) = self
            .mode_viewports
            .code
            .filter(|saved| saved.cursor == cursor)
        {
            saved.top / stride * stride
        } else {
            cursor.get() / stride * stride
        }
    }
}
