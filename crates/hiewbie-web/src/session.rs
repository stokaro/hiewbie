use hiewbie_core::codepage::pc_glyph;
use hiewbie_core::extensions::Catalog;
use hiewbie_core::screen::encode_body;
use hiewbie_core::{
    AssemblyPadding, AssemblySpan, BRANCH_LABELS, BookmarkViewport, ByteSource, Command, Document,
    Editor, Effect, FileOffset, MAX_READ_BYTES, SearchCase, SearchDirection, SearchProgress,
    SearchRequest, ViewMode, resolve_command,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::command_catalog::{Support, support};

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub(crate) enum Request {
    Named {
        id: String,
        #[serde(default)]
        arguments: Map<String, Value>,
    },
    Resize {
        columns: u16,
        rows: u16,
    },
    Mode {
        mode: String,
    },
    Move {
        direction: i8,
        row: bool,
        page: bool,
    },
    Cycle,
    Goto {
        input: String,
    },
    Begin,
    Discard,
    Undo,
    Redo,
    Restore,
    RestorePrevious,
    InputColumn,
    Key {
        input: char,
    },
    Follow {
        label: char,
    },
    ReturnBranch,
    Assembly {
        input: String,
    },
    Search {
        input: String,
        hex: bool,
        backward: bool,
    },
    SearchStep,
    SearchCancel,
    MarkBlock,
    RegisterExtension {
        input: String,
    },
    RunExtension {
        index: usize,
    },
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum Style {
    Plain,
    Edge,
    Selected,
    Changed,
    Marked,
    Caret,
}

#[derive(Debug, Serialize)]
struct Cell {
    text: String,
    style: Style,
}

fn cell(text: impl Into<String>, style: Style) -> Cell {
    Cell {
        text: text.into(),
        style,
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct Frame {
    mode: &'static str,
    cursor: String,
    profile: String,
    editing: bool,
    dirty: bool,
    generation: String,
    ascii_input: bool,
    searching: bool,
    status: String,
    extensions: Vec<String>,
    block_marked: bool,
    columns: usize,
    lines: Vec<Vec<Cell>>,
}

impl Frame {
    pub(crate) fn export_screen(&self) -> Result<Vec<u8>, &'static str> {
        let rows = self
            .lines
            .iter()
            .map(|cells| cells.iter().skip(1).flat_map(|cell| cell.text.chars()));
        encode_body(self.columns - 1, rows)
    }
}

pub(crate) struct Session<S: ByteSource> {
    editor: Editor<S>,
    top: u64,
    columns: usize,
    rows: usize,
    nibble: Option<u8>,
    ascii_input: bool,
    status: String,
    extensions: Catalog,
}

impl<S: ByteSource> Session<S> {
    pub(crate) fn new(source: S) -> Self {
        Self {
            editor: Editor::new(Document::new(source), false).with_hiew_x86_decode(),
            top: 0,
            columns: 80,
            rows: 22,
            nibble: None,
            ascii_input: false,
            status: String::new(),
            extensions: Catalog::default(),
        }
    }

    pub(crate) fn error(&mut self, error: impl std::fmt::Display) {
        self.status = error.to_string();
    }

    pub(crate) fn dirty(&self) -> bool {
        self.editor.document().is_dirty()
    }

    pub(crate) fn request_screen(&mut self) -> bool {
        matches!(
            self.editor.dispatch(Command::ExportScreen),
            Ok(Effect::ExportScreen)
        )
    }

    /// A packed list of the shared document's sorted overwrite ranges.
    pub(crate) fn export(&mut self) -> Result<Vec<u8>, hiewbie_core::Error> {
        if self.nibble.is_some() {
            return Err(hiewbie_core::Error::Analysis(
                "Complete the pending hex byte or press Backspace".into(),
            ));
        }
        self.editor.dispatch(Command::Save)?;
        let patches = self.editor.document().patches();
        let mut bytes = Vec::new();
        for patch in patches {
            bytes.extend_from_slice(&patch.offset.get().to_le_bytes());
            // The shared overlay's total payload is bounded at 1 MiB.
            bytes.extend_from_slice(&(patch.bytes.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&patch.bytes);
        }
        Ok(bytes)
    }

    pub(crate) fn request(&mut self, request: Request) {
        if !matches!(request, Request::SearchStep | Request::Resize { .. }) {
            self.status.clear();
        }
        if let Err(error) = self.apply(request) {
            self.error(error);
        }
    }

    fn apply(&mut self, request: Request) -> Result<(), hiewbie_core::Error> {
        let command = match request {
            Request::Named { id, arguments } => {
                let command = resolve_command(&id, &arguments)
                    .map_err(|error| hiewbie_core::Error::Analysis(error.to_string()))?;
                match support(command.id()) {
                    Support::Editor => {}
                    Support::Unsupported(reason) => {
                        return Err(hiewbie_core::Error::Analysis(reason.into()));
                    }
                    _ => {
                        return Err(hiewbie_core::Error::Analysis(
                            "Run this command through the browser dialog or download control."
                                .into(),
                        ));
                    }
                }
                if self.nibble.is_some()
                    && !matches!(command, Command::RestorePreviousByte | Command::DiscardEdit)
                {
                    return Err(hiewbie_core::Error::Analysis(
                        "Complete the pending hex byte or press Backspace".into(),
                    ));
                }
                command
            }
            Request::Resize { columns, rows } => {
                self.columns = usize::from(columns).clamp(28, 180);
                self.rows = usize::from(rows).clamp(1, 80);
                return Ok(());
            }
            Request::Mode { mode } => Command::SetMode(match mode.as_str() {
                "text" => ViewMode::Text,
                "hex" => ViewMode::Hex,
                "decode" => ViewMode::Code,
                _ => return Err(hiewbie_core::Error::Analysis("invalid view mode".into())),
            }),
            Request::Cycle => Command::CycleMode,
            Request::MarkBlock => Command::ToggleBlock,
            Request::RegisterExtension { input } => {
                self.editor.dispatch(Command::OpenExtensions)?;
                self.extensions.register(&input)?;
                self.status = "Extension registered".into();
                return Ok(());
            }
            Request::RunExtension { index } => {
                let (_, operation) = self.extensions.entry(index).ok_or_else(|| {
                    hiewbie_core::Error::Analysis("Extension is no longer available".into())
                })?;
                Command::RunExtension(operation)
            }
            Request::Goto { input } => {
                self.capture_viewport();
                self.editor.goto_expression(&input)?;
                self.nibble = None;
                return Ok(());
            }
            Request::Move {
                direction,
                row,
                page,
            } => {
                let direction = i64::from(direction.signum());
                if self.editor.mode() == ViewMode::Code {
                    let count = if page { self.rows as i32 } else { 1 };
                    Command::MoveCode(direction as i32 * count)
                } else {
                    let count = if page {
                        self.rows * self.bytes_per_row()
                    } else if row {
                        self.bytes_per_row()
                    } else {
                        1
                    };
                    Command::Move(direction * count as i64)
                }
            }
            Request::Begin if self.editor.is_editing() => Command::RestoreByte,
            Request::Begin => Command::BeginEdit,
            Request::Discard => Command::DiscardEdit,
            Request::Undo => Command::Undo,
            Request::Redo => Command::Redo,
            Request::Restore => Command::RestoreByte,
            Request::RestorePrevious => Command::RestorePreviousByte,
            Request::InputColumn => {
                self.nibble = None;
                self.ascii_input = !self.ascii_input;
                return Ok(());
            }
            Request::Key { input }
                if self.editor.is_editing() && self.editor.mode() == ViewMode::Hex =>
            {
                if self.ascii_input {
                    if !matches!(input, ' '..='~') {
                        return Ok(());
                    }
                    Command::WriteByte(input as u8)
                } else {
                    let Some(digit) = input.to_digit(16) else {
                        return Ok(());
                    };
                    let Some(high) = self.nibble else {
                        if !self.editor.document().is_empty() {
                            self.nibble = Some(digit as u8);
                        }
                        return Ok(());
                    };
                    Command::WriteByte(high << 4 | digit as u8)
                }
            }
            Request::Key { .. } => return Ok(()),
            Request::Follow { label } => {
                let Some(index) = BRANCH_LABELS
                    .iter()
                    .position(|&byte| char::from(byte) == label)
                else {
                    return Ok(());
                };
                Command::FollowBranch(index + 1)
            }
            Request::ReturnBranch => Command::ReturnBranch,
            Request::Assembly { input } => {
                self.editor.dispatch(Command::OpenAssembly)?;
                let patch = self.editor.preview_assembly_patch(
                    &input,
                    0,
                    AssemblySpan::CurrentInstruction,
                    AssemblyPadding::Preserve,
                )?;
                self.editor.apply_assembly_patch(&patch)?;
                return Ok(());
            }
            Request::Search {
                input,
                hex,
                backward,
            } => {
                let mut request = if hex {
                    SearchRequest::bytes(hex_pattern(&input)?)?
                } else {
                    SearchRequest::utf8(input, SearchCase::Exact)?
                };
                if backward {
                    request.direction = SearchDirection::Backward;
                }
                self.editor.start_search(request);
                self.status = "Searching · Esc cancels".into();
                return Ok(());
            }
            Request::SearchStep => {
                self.status = match self.editor.step_search(MAX_READ_BYTES)? {
                    Some(SearchProgress::Pending { next }) => {
                        format!("Searching {:016X} · Esc cancels", next.get())
                    }
                    Some(SearchProgress::Found(hit)) => format!("Match at {:016X}", hit.get()),
                    Some(SearchProgress::NotFound) => "Target not found".into(),
                    None => return Ok(()),
                };
                return Ok(());
            }
            Request::SearchCancel => {
                self.editor.cancel_search();
                self.status = "Search canceled".into();
                return Ok(());
            }
        };
        self.dispatch(command)
    }

    fn capture_viewport(&mut self) {
        let cursor = self.editor.cursor().get();
        self.editor.set_navigation_viewport(BookmarkViewport {
            top: FileOffset::new(self.top.min(cursor)),
            column: 0,
        });
    }

    fn dispatch(&mut self, command: Command) -> Result<(), hiewbie_core::Error> {
        if self.editor.is_searching() {
            return Err(hiewbie_core::Error::Analysis(
                "Finish or cancel the active search first".into(),
            ));
        }
        if command == Command::BeginEdit && self.editor.mode() == ViewMode::Text {
            return Err(hiewbie_core::Error::Analysis(
                "Switch to Hex or Decode to edit bytes".into(),
            ));
        }
        if matches!(command, Command::RestorePreviousByte) && self.nibble.take().is_some() {
            return Ok(());
        }
        if command == Command::CycleMode && self.editor.is_editing() {
            return Ok(());
        }
        if matches!(command, Command::SetMode(_)) && self.editor.is_editing() {
            return Err(hiewbie_core::Error::Analysis(
                "Finish or discard the edit before switching modes".into(),
            ));
        }
        self.capture_viewport();
        match self.editor.dispatch(command)? {
            Effect::None => {}
            Effect::RestoreBookmark(viewport) | Effect::RestoreNavigation(viewport) => {
                self.top = viewport.top.get();
            }
            Effect::PositionViewport(offset) => self.top = offset.get(),
            _ => {
                return Err(hiewbie_core::Error::Analysis(
                    "This command returned an unsupported browser effect".into(),
                ));
            }
        }
        self.nibble = None;
        if command == Command::ToggleBlock {
            self.status = match self.editor.block_selection() {
                Some(block) if block.is_marking => "Move to the last byte and press *",
                Some(_) => "Block marked",
                None => "Block cleared",
            }
            .into();
        } else if matches!(command, Command::RunExtension(_)) && self.editor.is_editing() {
            self.ascii_input = false;
            self.status = "Block staged · F9 prepares a download · Esc discards".into();
        } else if self.editor.is_searching() {
            self.status = "Searching · Esc cancels".into();
        }
        Ok(())
    }

    fn bytes_per_row(&self) -> usize {
        if self.editor.mode() == ViewMode::Text {
            self.columns.saturating_sub(2)
        } else if self.columns >= 78 {
            16
        } else if self.columns >= 46 {
            8
        } else {
            4
        }
    }

    pub(crate) fn frame(&mut self) -> Frame {
        let mode = self.editor.mode();
        let cursor = self.editor.cursor().get();
        let result = if mode == ViewMode::Code {
            self.code_lines()
        } else {
            self.byte_lines()
        };
        let lines = match result {
            Ok(lines) => lines,
            Err(error) => {
                self.error(error);
                Vec::new()
            }
        };
        let mut frame = Frame {
            mode: match mode {
                ViewMode::Text => "Text",
                ViewMode::Hex => "Hex",
                ViewMode::Code => "Decode",
            },
            cursor: format!("{cursor:016X}"),
            profile: self
                .editor
                .decode_context()
                .mode
                .map_or(String::new(), |mode| mode.to_string()),
            editing: self.editor.is_editing(),
            dirty: self.dirty(),
            generation: self.editor.document().generation().to_string(),
            ascii_input: self.ascii_input,
            searching: self.editor.is_searching(),
            status: self.status.clone(),
            extensions: (0..self.extensions.len())
                .filter_map(|index| self.extensions.entry(index))
                .map(|(name, _)| name.into())
                .collect(),
            block_marked: self
                .editor
                .block_selection()
                .is_some_and(|block| !block.is_marking),
            columns: self.columns,
            lines,
        };
        frame.lines.resize_with(self.rows, Vec::new);
        for (index, line) in frame.lines.iter_mut().enumerate() {
            let indicator = if index == 0 {
                "↑"
            } else if index + 1 == self.rows {
                "↓"
            } else {
                "░"
            };
            line.insert(0, cell(indicator, Style::Edge));
        }
        frame
    }

    fn byte_lines(&mut self) -> Result<Vec<Vec<Cell>>, hiewbie_core::Error> {
        let width = self.bytes_per_row() as u64;
        let cursor = self.editor.cursor().get();
        let row = cursor / width;
        let current_top = self.top / width;
        let first_row = if row < current_top {
            row
        } else if row - current_top >= self.rows as u64 {
            row - (self.rows as u64 - 1)
        } else {
            current_top
        };
        self.top = first_row * width;
        let mut bytes = vec![0; self.rows * width as usize];
        let count = self
            .editor
            .document_mut()
            .read_at(FileOffset::new(self.top), &mut bytes)?;
        Ok(bytes[..count]
            .chunks(width as usize)
            .enumerate()
            .map(|(row, bytes)| {
                let offset = self.top + row as u64 * width;
                if self.editor.mode() == ViewMode::Text {
                    return bytes
                        .iter()
                        .enumerate()
                        .map(|(index, &byte)| {
                            let at = offset + index as u64;
                            cell(
                                pc_glyph(byte),
                                if at == cursor {
                                    Style::Selected
                                } else {
                                    Style::Plain
                                },
                            )
                        })
                        .collect();
                }
                let address_width = if self.editor.document().len() > u64::from(u32::MAX) {
                    16
                } else {
                    8
                };
                let mut cells = vec![cell(format!(" {offset:0address_width$X}:  "), Style::Plain)];
                for index in 0..width as usize {
                    let style = self.byte_style(offset + index as u64, false);
                    if let Some(&byte) = bytes.get(index) {
                        if matches!(style, Style::Caret) {
                            if let Some(nibble) = self.nibble {
                                cells.push(cell(format!("{nibble:X}"), Style::Changed));
                                cells.push(cell(format!("{:X}", byte & 15), Style::Caret));
                            } else {
                                cells.push(cell(format!("{:X}", byte >> 4), Style::Caret));
                                cells.push(cell(format!("{:X}", byte & 15), Style::Plain));
                            }
                        } else {
                            cells.push(cell(format!("{byte:02X}"), style));
                        }
                    } else {
                        cells.push(cell("  ", Style::Plain));
                    }
                    cells.push(cell(
                        if (index + 1) % 4 == 0 && index + 1 < width as usize {
                            "-"
                        } else {
                            " "
                        },
                        Style::Plain,
                    ));
                }
                cells.push(cell(" ", Style::Plain));
                for (index, &byte) in bytes.iter().enumerate() {
                    cells.push(cell(
                        pc_glyph(byte),
                        self.byte_style(offset + index as u64, true),
                    ));
                }
                cells
            })
            .collect())
    }

    fn byte_style(&self, offset: u64, ascii: bool) -> Style {
        if offset == self.editor.cursor().get() {
            if !self.editor.is_editing() {
                return Style::Selected;
            }
            if ascii == self.ascii_input {
                return Style::Caret;
            }
        }
        if !self.editor.is_editing()
            && self.editor.block_selection().is_some_and(|block| {
                offset
                    .checked_sub(block.range.offset.get())
                    .is_some_and(|delta| delta < block.range.len)
            })
        {
            return Style::Marked;
        }
        if self
            .editor
            .document()
            .is_byte_modified(FileOffset::new(offset))
        {
            Style::Changed
        } else {
            Style::Plain
        }
    }

    fn code_lines(&mut self) -> Result<Vec<Vec<Cell>>, hiewbie_core::Error> {
        let current = self.editor.cursor();
        let rows = self.editor.code_viewport(current, self.rows)?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let instruction = &row.instruction;
                let address = instruction.address.get();
                let label = row
                    .branch_number
                    .and_then(|index| index.checked_sub(1).and_then(|i| BRANCH_LABELS.get(i)))
                    .map_or(' ', |&byte| char::from(byte));
                let bytes = instruction
                    .bytes()
                    .iter()
                    .take(8)
                    .map(|byte| format!("{byte:02X}"))
                    .collect::<String>();
                let style = if row.offset == current {
                    Style::Selected
                } else {
                    Style::Plain
                };
                vec![cell(
                    format!(" {address:08X}: {bytes:<16} {label}  {}", instruction.text),
                    style,
                )]
            })
            .collect())
    }
}

fn hex_pattern(input: &str) -> Result<Vec<u8>, hiewbie_core::Error> {
    let digits: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    let invalid = hiewbie_core::Error::InvalidPattern;
    if !digits.len().is_multiple_of(2) {
        return Err(invalid("Hex search requires complete byte pairs"));
    }
    digits
        .chunks_exact(2)
        .map(|pair| {
            let high = char::from(pair[0]).to_digit(16);
            let low = char::from(pair[1]).to_digit(16);
            match (high, low) {
                (Some(high), Some(low)) => Ok((high << 4 | low) as u8),
                _ => Err(invalid("Hex search accepts digits and spaces")),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::MemorySource;

    fn request(session: &mut Session<MemorySource>, json: &str) {
        session.request(serde_json::from_str(json).unwrap());
    }

    #[test]
    fn screen_download_encodes_the_saved_frame_without_touching_the_editor() {
        let source = [0x90, 0x03, 0x7f, b'A'];
        let mut session = Session::new(MemorySource::new(source.to_vec()));
        request(&mut session, r#"{"action":"resize","columns":28,"rows":2}"#);
        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        let before = session.frame();
        let generation = session.editor.document().generation();
        assert!(session.request_screen());
        request(&mut session, r#"{"action":"resize","columns":80,"rows":8}"#);

        let mut expected = b"\x90 \x7fA".to_vec();
        expected.extend([b' '; 23]);
        expected.extend_from_slice(b"\r\n");
        expected.extend([b' '; 27]);
        expected.extend_from_slice(b"\r\n");
        assert_eq!(before.export_screen().unwrap(), expected);
        assert_eq!(session.editor.document().generation(), generation);
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
        assert!(!session.dirty());
    }

    #[test]
    fn shared_edit_snapshot_and_cancel_preserve_the_source() {
        let original = vec![0xeb, 3, 0x90, 0x90, 0x90, 0xc3, b'A', b'B', 0, 0x80];
        let mut session = Session::new(MemorySource::new(original.clone()));
        request(
            &mut session,
            r#"{"action":"resize","columns":80,"rows":22}"#,
        );
        let frame = session.frame();
        assert_eq!(frame.mode, "Hex");
        assert_eq!(frame.cursor, "0000000000000000");
        assert_eq!(frame.lines.len(), 22);
        assert!(frame.lines[0].iter().any(|cell| cell.text == "Ç"));

        assert!(session.export().is_err());
        request(&mut session, r#"{"action":"goto","input":"07"}"#);
        request(&mut session, r#"{"action":"begin"}"#);
        request(&mut session, r#"{"action":"key","input":"5"}"#);
        assert!(!session.frame().dirty);
        assert!(session.export().is_err());
        request(&mut session, r#"{"action":"key","input":"A"}"#);
        assert!(session.frame().dirty);

        request(&mut session, r#"{"action":"mode","mode":"text"}"#);
        assert!(session.frame().dirty);
        assert_eq!(session.frame().mode, "Hex");

        request(&mut session, r#"{"action":"undo"}"#);
        assert!(session.export().unwrap().is_empty());
        request(&mut session, r#"{"action":"redo"}"#);
        let packed = session.export().unwrap();
        let mut expected = 7_u64.to_le_bytes().to_vec();
        expected.extend(1_u32.to_le_bytes());
        expected.push(b'Z');
        assert_eq!(packed, expected);
        assert!(session.frame().editing);
        request(&mut session, r#"{"action":"discard"}"#);
        let frame = session.frame();
        assert!(!frame.editing && !frame.dirty);
        let mut bytes = [0; 10];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes.as_slice(), original.as_slice());
    }

    #[test]
    fn named_browser_commands_validate_before_changing_the_transaction() {
        let mut session = Session::new(MemorySource::new(b"ABCD".to_vec()));
        request(&mut session, r#"{"action":"named","id":"edit.begin"}"#);
        request(&mut session, r#"{"action":"key","input":"A"}"#);
        let generation = session.editor.document().generation();

        for (input, expected) in [
            (
                r#"{"action":"named","id":"navigate.goto","arguments":{"offset":1}}"#,
                "pending hex byte",
            ),
            (
                r#"{"action":"named","id":"edit.insert-fill","arguments":{"length":1,"byte":0}}"#,
                "fixed-length",
            ),
            (r#"{"action":"named","id":"file.save"}"#, "download control"),
            (
                r#"{"action":"named","id":"edit.write-byte","arguments":{"byte":256}}"#,
                "expected u8",
            ),
        ] {
            request(&mut session, input);
            assert!(session.frame().status.contains(expected));
            assert_eq!(session.nibble, Some(10));
            assert_eq!(session.editor.cursor(), FileOffset::new(0));
            assert_eq!(session.editor.document().generation(), generation);
            assert!(!session.dirty());
        }

        request(
            &mut session,
            r#"{"action":"named","id":"edit.restore-previous-byte"}"#,
        );
        request(
            &mut session,
            r#"{"action":"named","id":"navigate.goto","arguments":{"offset":"0x1"}}"#,
        );
        request(
            &mut session,
            r#"{"action":"named","id":"edit.write-byte","arguments":{"byte":"0xFE"}}"#,
        );
        let mut patch = 1_u64.to_le_bytes().to_vec();
        patch.extend(1_u32.to_le_bytes());
        patch.push(0xfe);
        assert_eq!(session.export().unwrap(), patch);
        request(&mut session, r#"{"action":"undo"}"#);
        assert!(!session.dirty());
        request(&mut session, r#"{"action":"named","id":"edit.redo"}"#);
        assert_eq!(session.export().unwrap(), patch);
        assert_eq!(session.editor.document().source().as_slice(), b"ABCD");
    }

    #[test]
    fn browser_assembly_uses_the_shared_instruction_span() {
        let mut session = Session::new(MemorySource::new(vec![0xeb, 0x03, 0x90, 0x90, 0x90, 0xc3]));
        request(&mut session, r#"{"action":"mode","mode":"decode"}"#);
        assert_eq!(session.frame().mode, "Decode");
        request(&mut session, r#"{"action":"begin"}"#);
        request(&mut session, r#"{"action":"assembly","input":"nop"}"#);
        let mut bytes = [0; 6];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, [0x90, 0x03, 0x90, 0x90, 0x90, 0xc3]);
        request(&mut session, r#"{"action":"undo"}"#);
        assert!(!session.frame().dirty);
    }
}
