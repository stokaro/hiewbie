//! Shift+F5 and Shift+F6 in Hex edit: paste a hex dump, or numbers wider than a
//! byte. Both show what they read before they write. The ordinary paste takes
//! only a list of bytes (CLIP-01).

use std::cell::Cell;
use std::fmt::Write as _;

use hiewbie_core::formats::Endian;
use hiewbie_core::hex_dump::{HEX_DUMP_LIMIT, parse_hex_dump};
use hiewbie_core::hex_text::has_control_data;
use hiewbie_core::number_text::{NUMBER_TEXT_LIMIT, NumberFormat, number_bytes, parse_numbers};
use hiewbie_core::{ByteSource, FileOffset};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::help::{Help, HelpTopic};
use super::modal_keys::{self, Binding};
use super::render::{ERROR_PANEL, HEADER, popup, two_title_surface};
use super::{Dialog, Ui, UiAction, is_control_char};

/// The narrowest and the widest text in the frame.
const MIN_TEXT: usize = 50;
const MAX_TEXT: usize = 68;
/// The blank column under a label such as `Place`.
const NO_LABEL: &str = "         ";
/// Bytes of a dump in one row.
const ROW_BYTES: usize = 16;

pub(super) const DEFAULT_FORMAT: NumberFormat = NumberFormat {
    size: 4,
    endian: Endian::Little,
    decimal: false,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Action {
    Help,
    Size,
    Order,
    Digits,
}

pub(super) struct PasteReview {
    numbers: bool,
    /// The text, or why there is none.
    text: Result<String, String>,
    read: Result<Read, String>,
    /// The first row on the screen, and how many the last drawing had.
    first: usize,
    visible: Cell<usize>,
    pub(super) help: Option<Help>,
}

/// What the text says, and the bytes to write.
struct Read {
    /// The labeled lines above the rows.
    facts: Vec<String>,
    /// The label of the first row on the screen.
    label: &'static str,
    /// The number or the address in front of the bytes of a row.
    rows: Vec<(String, std::ops::Range<usize>)>,
    bytes: Vec<u8>,
}

impl Read {
    fn row(&self, index: usize) -> String {
        let Some((name, range)) = self.rows.get(index) else {
            return String::new();
        };
        let mut row = name.clone();
        for byte in &self.bytes[range.clone()] {
            let _ = write!(row, " {byte:02X}");
        }
        row
    }
}

impl PasteReview {
    pub(super) fn limit(&self) -> usize {
        if self.numbers {
            NUMBER_TEXT_LIMIT
        } else {
            HEX_DUMP_LIMIT
        }
    }

    pub(super) fn functions(&self) -> Vec<Binding<Action>> {
        if self.help.is_some() {
            return Vec::new();
        }
        let mut keys = vec![Binding::help_key(Action::Help)];
        if self.numbers {
            keys.extend([
                Binding::new(2, "Size", Action::Size)
                    .documented("Choose 1, 2, 4 or 8 bytes for each number"),
                Binding::new(3, "Order", Action::Order)
                    .documented("Put the low or the high byte first"),
                Binding::new(4, "Digits", Action::Digits)
                    .documented("Read numbers without 0x as hexadecimal or decimal"),
            ]);
        }
        keys
    }

    fn read_again(&mut self, format: NumberFormat) {
        self.read = self.text.as_ref().map_err(Clone::clone).and_then(|text| {
            if has_control_data(text) {
                Err("the text has control characters".into())
            } else if self.numbers {
                read_numbers(text, format)
            } else {
                read_dump(text)
            }
        });
    }
}

fn read_dump(text: &str) -> Result<Read, String> {
    let dump = parse_hex_dump(text).map_err(|error| error.to_string())?;
    let rows = (0..dump.bytes.len()).step_by(ROW_BYTES).map(|start| {
        let end = (start + ROW_BYTES).min(dump.bytes.len());
        (format!("{:08X} ", dump.address + start as u64), start..end)
    });
    Ok(Read {
        facts: vec![
            format!("Layout   {}", dump.layout),
            format!("Rows     {} from address {:08X}", dump.rows, dump.address),
        ],
        label: "Bytes    ",
        rows: rows.collect(),
        bytes: dump.bytes,
    })
}

fn read_numbers(text: &str, format: NumberFormat) -> Result<Read, String> {
    let numbers = parse_numbers(text, format).map_err(|error| error.to_string())?;
    let size = usize::from(format.size);
    let digits = 2 * size;
    let rows = numbers.iter().enumerate().map(|(index, number)| {
        let bytes = index * size..(index + 1) * size;
        (format!("{number:0digits$X} ->"), bytes)
    });
    Ok(Read {
        facts: vec![format!("Numbers  {}", numbers.len())],
        label: NO_LABEL,
        rows: rows.collect(),
        bytes: numbers
            .iter()
            .flat_map(|&number| number_bytes(number, format))
            .collect(),
    })
}

/// The choices of the function keys.
fn described(format: NumberFormat) -> [String; 2] {
    let order = match format.endian {
        Endian::Little => "low byte first",
        Endian::Big => "high byte first",
    };
    let digits = if format.decimal {
        "decimal"
    } else {
        "hexadecimal"
    };
    [
        match format.size {
            1 => "Size     1 byte".to_owned(),
            size => format!("Size     {size} bytes, {order}"),
        },
        format!("Digits   {digits} without 0x"),
    ]
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_paste_review(
        &mut self,
        numbers: bool,
        read: impl FnOnce(usize) -> Result<String, String>,
    ) {
        let mut review = PasteReview {
            numbers,
            text: Err(String::new()),
            read: Err(String::new()),
            first: 0,
            visible: Cell::new(1),
            help: None,
        };
        review.text = read(review.limit())
            .map_err(|error| format!("{error}. Paste the text into this window"));
        review.read_again(self.number_format);
        self.dialog = Some(Dialog::PasteReview(Box::new(review)));
    }

    pub(super) fn paste_into_review(&mut self, data: Result<&str, &'static str>) {
        let format = self.number_format;
        if let Some(Dialog::PasteReview(review)) = &mut self.dialog {
            review.text = match data {
                Ok(text) if text.len() > review.limit() => Err("the text is too long".into()),
                data => data.map(str::to_owned).map_err(str::to_owned),
            };
            review.read_again(format);
        }
    }

    pub(super) fn paste_review_key(
        &mut self,
        mut review: Box<PasteReview>,
        key: KeyEvent,
    ) -> UiAction {
        let Some(key) = Help::route_key(&mut review.help, key) else {
            self.dialog = Some(Dialog::PasteReview(review));
            return UiAction::Continue;
        };
        if is_control_char(key, 'c')
            || (key.code, key.modifiers) == (KeyCode::Esc, KeyModifiers::NONE)
        {
            self.hint("Nothing pasted");
            return UiAction::Continue;
        }
        if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE)
            && let Ok(read) = &review.read
        {
            self.write_pasted(self.editor.cursor(), &read.bytes);
            return UiAction::Continue;
        }
        let visible = review.visible.get();
        let last = match &review.read {
            Ok(read) => read.rows.len().saturating_sub(visible),
            Err(_) => 0,
        };
        review.first = match (key.code, key.modifiers) {
            (KeyCode::Up, KeyModifiers::NONE) => review.first.saturating_sub(1),
            (KeyCode::Down, KeyModifiers::NONE) => review.first + 1,
            (KeyCode::PageUp, KeyModifiers::NONE) => review.first.saturating_sub(visible),
            (KeyCode::PageDown, KeyModifiers::NONE) => review.first + visible,
            (KeyCode::Home, KeyModifiers::NONE) => 0,
            (KeyCode::End, KeyModifiers::NONE) => last,
            _ => review.first,
        }
        .min(last);
        let functions = review.functions();
        if let Some(Ok(action)) = modal_keys::action(&functions, key) {
            let format = &mut self.number_format;
            match action {
                Action::Help => {
                    review.help = Some(Help::new(HelpTopic::PasteReview).with_bindings(&functions));
                }
                Action::Size => {
                    format.size = match format.size {
                        1 => 2,
                        2 => 4,
                        4 => 8,
                        _ => 1,
                    };
                }
                Action::Order => {
                    format.endian = match format.endian {
                        Endian::Little => Endian::Big,
                        Endian::Big => Endian::Little,
                    };
                }
                Action::Digits => format.decimal = !format.decimal,
            }
            review.read_again(self.number_format);
        }
        self.dialog = Some(Dialog::PasteReview(review));
        UiAction::Continue
    }

    /// Draw the window, and return the place of its close mark. It is red when
    /// there is nothing to paste.
    pub(super) fn render_paste_review(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        review: &PasteReview,
    ) -> Rect {
        let title = if review.numbers {
            " Paste numbers "
        } else {
            " Paste hex dump "
        };
        let mut lines = Vec::new();
        if review.numbers {
            lines.extend(described(self.number_format));
        }
        let (keys, style, text) = match &review.read {
            Ok(read) => {
                lines.extend(read.facts.iter().cloned());
                let place = self.place_of_paste(&read.bytes);
                // Both frames and margins, the function bar and some of the file.
                let room = usize::from(area.height)
                    .saturating_sub(8 + lines.len() + place.len())
                    .max(1);
                let visible = if read.rows.len() > room {
                    room.saturating_sub(1).max(1)
                } else {
                    read.rows.len().max(1)
                };
                review.visible.set(visible);
                let last = read.rows.len().saturating_sub(visible);
                let first = review.first.min(last);
                for index in first..(first + visible).min(read.rows.len()) {
                    let label = if index == first { read.label } else { NO_LABEL };
                    lines.push(format!("{label}{}", read.row(index)));
                }
                if last > 0 {
                    let more = if first < last { "…" } else { "" };
                    lines.push(format!("{NO_LABEL}{more}"));
                }
                lines.extend(place);
                let keys = " Enter writes the bytes, Esc cancels ";
                (keys, HEADER, HEADER.fg(Color::Blue))
            }
            Err(error) => {
                lines.push("Nothing to paste:".into());
                lines.extend(super::symbol_info::wrap(error, MAX_TEXT));
                (" Esc cancels ", ERROR_PANEL, ERROR_PANEL)
            }
        };
        let widest = lines.iter().map(|line| line.chars().count()).max();
        // The frame, a blank on each side, and the margin of the window.
        let width = widest.unwrap_or(0).clamp(MIN_TEXT, MAX_TEXT) as u16 + 10;
        let surface = two_title_surface(
            frame,
            area,
            popup(area, width, lines.len() as u16 + 4),
            Line::from(title).centered(),
            Line::from(keys).centered(),
            style,
        );
        let lines: Vec<_> = lines.into_iter().map(Line::raw).collect();
        frame.render_widget(Paragraph::new(lines).style(text), surface.content);
        surface.close
    }

    /// Where the bytes go, and whether the file grows.
    fn place_of_paste(&self, bytes: &[u8]) -> Vec<String> {
        let start = self.editor.cursor();
        let count = bytes.len() as u64;
        let length = self.editor.document().len();
        let end = FileOffset::new(start.get() + count - 1);
        let added = if self.editor.is_inserting() {
            count
        } else {
            (start.get() + count).saturating_sub(length)
        };
        let place = format!(
            "Place    {count} bytes at {:08X} to {:08X}",
            start.get(),
            end.get()
        );
        if added == 0 {
            return vec![place];
        }
        let grows = format!("the file grows by {added}");
        let line = format!("{place}, {grows}");
        if line.chars().count() <= MAX_TEXT {
            vec![line]
        } else {
            vec![place + ",", format!("{NO_LABEL}{grows}")]
        }
    }
}
