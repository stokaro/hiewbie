//! Shift+F5 and Shift+F6 in Hex edit: paste a hex dump, or numbers wider than a
//! byte. Both show what they read before they write. The ordinary paste takes
//! only a list of bytes (CLIP-01).

use std::fmt::Write as _;

use hiewbie_core::formats::Endian;
use hiewbie_core::hex_dump::{HEX_DUMP_LIMIT, parse_hex_dump};
use hiewbie_core::hex_text::has_control_data;
use hiewbie_core::number_text::{NUMBER_TEXT_LIMIT, NumberFormat, number_bytes, parse_numbers};
use hiewbie_core::{ByteSource, FileOffset};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::help::{Help, HelpTopic};
use super::modal_keys::{self, Binding};
use super::render::{PANEL, dialog_surface_layout};
use super::{Dialog, Ui, UiAction, is_control_char};

const WIDTH: u16 = 70;
/// Bytes of a dump that the window shows.
const SHOWN_BYTES: usize = 16;
/// Numbers that the window shows.
const SHOWN_NUMBERS: usize = 3;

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
    pub(super) help: Option<Help>,
}

/// What the text says, and the bytes to write.
struct Read {
    lines: Vec<String>,
    bytes: Vec<u8>,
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
    let mut first = String::new();
    for byte in dump.bytes.iter().take(SHOWN_BYTES) {
        let _ = write!(first, " {byte:02X}");
    }
    if dump.bytes.len() > SHOWN_BYTES {
        first.push_str(" …");
    }
    Ok(Read {
        lines: vec![
            format!("Layout   {}", dump.layout),
            format!("Rows     {} from address {:08X}", dump.rows, dump.address),
            format!("Bytes   {first}"),
        ],
        bytes: dump.bytes,
    })
}

fn read_numbers(text: &str, format: NumberFormat) -> Result<Read, String> {
    let numbers = parse_numbers(text, format).map_err(|error| error.to_string())?;
    let digits = 2 * usize::from(format.size);
    let mut lines = vec![format!("Numbers  {}", numbers.len())];
    for &number in numbers.iter().take(SHOWN_NUMBERS) {
        let mut line = format!("         {number:0digits$X} ->");
        for byte in number_bytes(number, format) {
            let _ = write!(line, " {byte:02X}");
        }
        lines.push(line);
    }
    if numbers.len() > SHOWN_NUMBERS {
        lines.push("         …".into());
    }
    let bytes = numbers
        .into_iter()
        .flat_map(|number| number_bytes(number, format))
        .collect();
    Ok(Read { lines, bytes })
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

    /// Draw the window, and return the place of its close mark.
    pub(super) fn render_paste_review(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        review: &PasteReview,
    ) -> Rect {
        let mut lines = Vec::new();
        if review.numbers {
            let format = self.number_format;
            let order = match format.endian {
                Endian::Little => "low byte first",
                Endian::Big => "high byte first",
            };
            lines.push(match format.size {
                1 => "Size     1 byte".to_owned(),
                size => format!("Size     {size} bytes, {order}"),
            });
            lines.push(format!(
                "Digits   {} without 0x",
                if format.decimal {
                    "decimal"
                } else {
                    "hexadecimal"
                }
            ));
        }
        match &review.read {
            Ok(read) => {
                lines.extend(read.lines.iter().cloned());
                lines.push(self.place_of_paste(&read.bytes));
                lines.push(String::new());
                lines.push("Enter writes the bytes, Esc cancels".into());
            }
            Err(error) => {
                lines.push("Nothing to paste:".into());
                lines.extend(super::symbol_info::wrap(error, usize::from(WIDTH) - 6));
            }
        }
        let title = if review.numbers {
            " Paste numbers "
        } else {
            " Paste hex dump "
        };
        let height = lines.len() as u16 + 4;
        let surface = dialog_surface_layout(frame, area, WIDTH, height, title, PANEL);
        let lines: Vec<Line<'_>> = lines
            .into_iter()
            .map(|line| Line::raw(format!(" {line}")))
            .collect();
        frame.render_widget(Paragraph::new(lines).style(PANEL), surface.content);
        surface.close
    }

    /// Where the bytes go, and whether the file grows.
    fn place_of_paste(&self, bytes: &[u8]) -> String {
        let start = self.editor.cursor();
        let count = bytes.len() as u64;
        let length = self.editor.document().len();
        let end = FileOffset::new(start.get() + count - 1);
        let added = if self.editor.is_inserting() {
            count
        } else {
            (start.get() + count).saturating_sub(length)
        };
        let mut place = format!(
            "Place    {count} bytes at {:08X} to {:08X}",
            start.get(),
            end.get()
        );
        if added > 0 {
            let _ = write!(place, ", the file grows by {added}");
        }
        place
    }
}
