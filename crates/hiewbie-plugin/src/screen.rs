//! The screens of the format-view point of ADR 0015 over the plugin runtime.
//!
//! F8 calls `hiewbie_screen(document length)` on the module's instance for
//! this document, which stays while the document is open. Each key then goes
//! to `hiewbie_event(value, key)`, and every reply describes the whole
//! screen, one record per line:
//!
//! ```text
//! W <form> <columns> <rows>[ <title>]             a window over the ones before it
//! B <text>                                        the text in its lower border
//! T <role>[ <text>]                               its next line
//! R <item> <role>[ <text>]                        its next line, which shows a list item
//! S <start> <end> <role>                          the role of a part of that line
//! C <start> <end> <rrggbb>|- <rrggbb>|-           text and background colors of a part
//! K <slot> <label>|<description>                  a function key
//! U <slot> <label>|<reason>                       a function key that does nothing now
//! M <message>                                     a line over the status row
//! X <message>                                     a red window that the next key closes
//! I <id> <kind> <columns> <title>|<label>|<value> a prompt
//! E <offset> <hexadecimal bytes>                  bytes to write, after a review
//! Q <text>                                        what the review says about them
//! A close                                         what the editor does
//! A header
//! A offset <offset> <mode>
//! A address <address> <mode>
//! A mark <offset> <length>
//! A bank <slot> <bank>
//! N <notice>                                      what the editor says after the action
//! ```
//!
//! Numbers are decimal. Each call has [`crate::MAX_SCREEN_FUEL`] and
//! [`crate::MAX_SCREEN_TIME`]. A reply that breaks a rule stops the view.

use hiewbie_core::FileOffset;
use hiewbie_core::extension_screen::{
    JumpMode, LinePart, LineRole, MAX_KEY_LABEL_CHARS, MAX_LINE_CHARS, MAX_PROMPT_CHARS,
    MAX_PROMPT_FILE_BYTES, MAX_REVIEW_LINES, MAX_SCREEN_ITEM, MAX_SCREEN_MESSAGE_CHARS,
    MAX_SCREEN_PARTS, MAX_SCREEN_WINDOWS, MAX_WINDOW_LINES, MAX_WINDOW_SIZE, PartStyle, PromptKind,
    Screen, ScreenAction, ScreenKey, ScreenLine, ScreenPrompt, ScreenWindow, WindowForm,
    is_plain_file_name, is_screen_char,
};
use hiewbie_core::extensions::OutputKind;
use hiewbie_core::formats::{FileRange, VirtualAddress};

use crate::format_view::{Patches, canonical};
use crate::{Analysis, MAX_MAP_SLOTS, Phase, Rejection, Report, abi2};

/// What the user did on a screen.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScreenKeyPress {
    /// The document, the bank selection or the size of the screen changed, or
    /// the user discarded a proposal: show the screen again.
    Redraw,
    Enter,
    Tab,
    Escape,
    /// A printable ASCII character.
    Char(char),
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    /// An available function key of the last screen, by slot.
    Function(u8),
    /// A click on the line of a list item.
    Select(usize),
    /// A double click on the line of a list item.
    Open(usize),
    /// The data of the prompt with this number is in its new file.
    Stored(u16),
}

impl ScreenKeyPress {
    /// The keys that a script or a page names by a word.
    const NAMED: [(&str, Self); 11] = [
        ("Enter", Self::Enter),
        ("Tab", Self::Tab),
        ("Esc", Self::Escape),
        ("Up", Self::Up),
        ("Down", Self::Down),
        ("Left", Self::Left),
        ("Right", Self::Right),
        ("PgUp", Self::PageUp),
        ("PgDn", Self::PageDown),
        ("Home", Self::Home),
        ("End", Self::End),
    ];

    /// The key with this name: a word in any case, `F2` to `F12`, or one
    /// printable ASCII character.
    #[must_use]
    pub fn named(text: &str) -> Option<Self> {
        let mut words = Self::NAMED.iter();
        if let Some((_, key)) = words.find(|(name, _)| name.eq_ignore_ascii_case(text)) {
            return Some(*key);
        }
        let mut characters = text.chars();
        if let (Some(character @ ' '..='~'), None) = (characters.next(), characters.next()) {
            return Some(Self::Char(character));
        }
        text.strip_prefix(['F', 'f'])
            .filter(|slot| slot.bytes().all(|digit| digit.is_ascii_digit()))
            .filter(|slot| !slot.starts_with('0'))
            .and_then(|slot| slot.parse::<u8>().ok())
            .filter(|slot| (2..=12).contains(slot))
            .map(Self::Function)
    }

    /// The name of a key of the keyboard, empty for what has none.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::Function(slot) => format!("F{slot}"),
            Self::Char(character) => character.to_string(),
            key => Self::NAMED
                .iter()
                .find(|(_, named)| *named == key)
                .map_or_else(String::new, |(name, _)| (*name).to_owned()),
        }
    }

    /// The arguments of `hiewbie_event`.
    const fn arguments(self) -> (i32, i32) {
        match self {
            Self::Redraw => (0, 0),
            Self::Tab => (0, 9),
            Self::Enter => (0, 13),
            Self::Escape => (0, 27),
            Self::Char(character) => (0, character as i32),
            // As `ActionKey::code` of an unmodified key.
            Self::Function(slot) => (0, 256 + slot as i32),
            Self::Up => (0, abi2::KEY_UP),
            Self::Down => (0, abi2::KEY_DOWN),
            Self::Left => (0, abi2::KEY_LEFT),
            Self::Right => (0, abi2::KEY_RIGHT),
            Self::PageUp => (0, abi2::KEY_PAGE_UP),
            Self::PageDown => (0, abi2::KEY_PAGE_DOWN),
            Self::Home => (0, abi2::KEY_HOME),
            Self::End => (0, abi2::KEY_END),
            // Items have at most 65,535 as their number.
            Self::Select(item) => (item as i32, abi2::KEY_SELECT),
            Self::Open(item) => (item as i32, abi2::KEY_OPEN),
            Self::Stored(id) => (id as i32, abi2::KEY_STORED),
        }
    }
}

impl Analysis {
    /// Say which bank the user selected in each slot of the plugin's address
    /// map, for `hiewbie.context(abi2::CONTEXT_BANK + slot)`.
    pub fn set_banks(&mut self, banks: &hiewbie_core::address_map::BankSelection) {
        self.store.data_mut().banks = banks.map(|bank| bank.map_or(-1, i64::from));
    }

    /// Follow a document that changed since the last call.
    pub fn set_document(&mut self, document: crate::DocumentInfo) {
        self.extent = document.len;
        let host = self.store.data_mut();
        host.document = document;
        host.context.document = document;
    }

    /// Pass a key to the screens. Returns false unless the last call of a
    /// format view succeeded.
    pub fn screen_key(&mut self, key: ScreenKeyPress) -> bool {
        if !self.draws || !matches!(self.phase, Phase::Finished) {
            return false;
        }
        if let ScreenKeyPress::Char(character) = key
            && !(' '..='~').contains(&character)
        {
            return false;
        }
        self.restart();
        let (value, key) = key.arguments();
        self.phase = Phase::ScreenKey(value, key);
        true
    }

    /// Pass the answer of prompt `id` to the module: a line of text or the
    /// bytes of a file.
    pub fn screen_answer(&mut self, id: u16, answer: Vec<u8>) -> bool {
        if !self.draws
            || !matches!(self.phase, Phase::Finished)
            || answer.len() > MAX_PROMPT_FILE_BYTES
        {
            return false;
        }
        self.restart();
        self.answer = Some(answer);
        self.phase = Phase::AnswerInput(id);
        true
    }
}

fn refuse<T>(message: &'static str) -> Result<T, Rejection> {
    Err(Rejection::Output(message))
}

/// Text that every frontend draws in one cell per character.
fn text(value: &str, limit: usize) -> Result<String, Rejection> {
    if value.chars().count() > limit || !value.chars().all(is_screen_char) {
        return refuse(
            "the text of a screen must be printable, one cell wide and within its length limit",
        );
    }
    Ok(value.to_owned())
}

fn message(value: &str) -> Result<String, Rejection> {
    if value.trim().is_empty() {
        return refuse("a message of a screen is empty");
    }
    text(value, MAX_SCREEN_MESSAGE_CHARS)
}

fn number<T: TryFrom<u64>>(value: &str) -> Option<T> {
    canonical(value).and_then(|value| T::try_from(value).ok())
}

/// The first word of a record and the rest, which may be missing.
fn word(value: &str) -> (&str, &str) {
    value.split_once(' ').unwrap_or((value, ""))
}

fn role(name: &str) -> Result<LineRole, Rejection> {
    LineRole::ALL
        .into_iter()
        .find(|role| role.name() == name)
        .ok_or(Rejection::Output("a role is plain, heading or selected"))
}

fn color(value: &str) -> Result<Option<[u8; 3]>, Rejection> {
    if value == "-" {
        return Ok(None);
    }
    let digits = value.len() == 6 && value.bytes().all(|digit| digit.is_ascii_hexdigit());
    u32::from_str_radix(value, 16)
        .ok()
        .filter(|_| digits)
        .map(|color| {
            let [_, red, green, blue] = color.to_be_bytes();
            Some([red, green, blue])
        })
        .ok_or(Rejection::Output(
            "a color has six hexadecimal digits, or is -",
        ))
}

fn mode(name: &str) -> Result<JumpMode, Rejection> {
    JumpMode::ALL
        .into_iter()
        .find(|mode| mode.name() == name)
        .ok_or(Rejection::Output("a mode is keep, hex or code"))
}

/// What the module may ask for.
#[derive(Clone, Copy)]
pub(crate) struct ScreenRights {
    /// `capability=edit`.
    pub(crate) edits: bool,
    pub(crate) output: Option<OutputKind>,
    pub(crate) document_len: u64,
}

struct Parser {
    screen: Screen,
    patches: Patches,
    proposes: bool,
    parts: usize,
    rights: ScreenRights,
}

impl Parser {
    fn window(&mut self) -> Result<&mut ScreenWindow, Rejection> {
        self.screen
            .windows
            .last_mut()
            .ok_or(Rejection::Output("a line needs a window before it"))
    }

    fn open_window(&mut self, fields: &str) -> Result<(), Rejection> {
        const FORM: &str = "expected W <form> <columns> <rows>[ <title>]";
        let (form, rest) = word(fields);
        let (columns, rest) = word(rest);
        let (rows, title) = word(rest);
        let form = WindowForm::ALL
            .into_iter()
            .find(|known| known.name() == form)
            .ok_or(Rejection::Output(
                "a window form is dialog, fields, table or list",
            ))?;
        let size = |value| {
            number::<u16>(value)
                .filter(|size| (1..=MAX_WINDOW_SIZE).contains(size))
                .ok_or(Rejection::Output(FORM))
        };
        if self.screen.windows.len() == MAX_SCREEN_WINDOWS {
            return refuse("a screen has at most 8 windows");
        }
        self.screen.windows.push(ScreenWindow {
            form,
            columns: size(columns)?,
            rows: size(rows)?,
            title: text(title, MAX_LINE_CHARS)?,
            bottom: String::new(),
            lines: Vec::new(),
        });
        Ok(())
    }

    fn line(&mut self, fields: &str, item: Option<usize>) -> Result<(), Rejection> {
        let (name, value) = word(fields);
        let line = ScreenLine {
            text: text(value, MAX_LINE_CHARS)?,
            role: role(name)?,
            item,
            parts: Vec::new(),
        };
        let window = self.window()?;
        if window.lines.len() == MAX_WINDOW_LINES {
            return refuse("a window has at most 256 lines");
        }
        window.lines.push(line);
        Ok(())
    }

    fn part(&mut self, fields: &str, colors: bool) -> Result<(), Rejection> {
        const FORM: &str =
            "expected S <start> <end> <role> or C <start> <end> <rrggbb>|- <rrggbb>|-";
        let (start, rest) = word(fields);
        let (end, rest) = word(rest);
        let (Some(start), Some(end)) = (number::<usize>(start), number::<usize>(end)) else {
            return refuse(FORM);
        };
        let style = if colors {
            let (front, background) = rest.split_once(' ').ok_or(Rejection::Output(FORM))?;
            PartStyle::Colors {
                text: color(front)?,
                background: color(background)?,
            }
        } else {
            PartStyle::Role(role(rest)?)
        };
        if self.parts == MAX_SCREEN_PARTS {
            return refuse("a screen has at most 8,192 styled parts");
        }
        self.parts += 1;
        let line = self
            .window()?
            .lines
            .last_mut()
            .ok_or(Rejection::Output("a styled part needs a line before it"))?;
        let after = line.parts.last().map_or(0, |part| part.end);
        if start < after || start >= end || end > line.text.chars().count() {
            return refuse("the styled parts of a line lie inside it, in order and apart");
        }
        line.parts.push(LinePart { start, end, style });
        Ok(())
    }

    fn key(&mut self, fields: &str, available: bool) -> Result<(), Rejection> {
        const FORM: &str = "expected K <slot> <label>|<description>, with a slot from 2 to 12";
        let (slot, rest) = word(fields);
        let slot = number::<u8>(slot)
            .filter(|slot| (2..=12).contains(slot))
            .ok_or(Rejection::Output(FORM))?;
        let (label, description) = rest.split_once('|').ok_or(Rejection::Output(FORM))?;
        if self
            .screen
            .keys
            .last()
            .is_some_and(|last| last.slot >= slot)
        {
            return refuse("function keys come in order, each once");
        }
        self.screen.keys.push(ScreenKey {
            slot,
            label: text(label, MAX_KEY_LABEL_CHARS)?,
            description: message(description)?,
            available,
        });
        Ok(())
    }

    fn prompt(&mut self, fields: &str) -> Result<(), Rejection> {
        const FORM: &str = "expected I <id> <kind> <columns> <title>|<label>|<value>";
        let (id, rest) = word(fields);
        let (kind, rest) = word(rest);
        let (columns, rest) = word(rest);
        let mut texts = rest.splitn(3, '|');
        let (Some(title), Some(label), Some(value)) = (texts.next(), texts.next(), texts.next())
        else {
            return refuse(FORM);
        };
        let kind = PromptKind::ALL
            .into_iter()
            .find(|known| known.name() == kind)
            .ok_or(Rejection::Output("a prompt asks for text, file or store"))?;
        if self.screen.prompt.is_some() {
            return refuse("a screen has at most one prompt");
        }
        match kind {
            PromptKind::Store if self.rights.output.is_none() => {
                return refuse("a store prompt needs an output= line in the manifest");
            }
            PromptKind::Store | PromptKind::File
                if !value.is_empty() && !is_plain_file_name(value) =>
            {
                return refuse(
                    "a suggested file name has only letters, digits, underscores, hyphens and dots",
                );
            }
            _ => {}
        }
        self.screen.prompt = Some(ScreenPrompt {
            id: number(id).ok_or(Rejection::Output(FORM))?,
            kind,
            columns: number::<u16>(columns)
                .filter(|columns| (1..=MAX_WINDOW_SIZE).contains(columns))
                .ok_or(Rejection::Output(FORM))?,
            title: text(title, MAX_LINE_CHARS)?,
            label: text(label, MAX_LINE_CHARS)?,
            value: text(value, MAX_PROMPT_CHARS)?,
        });
        Ok(())
    }

    fn action(&mut self, fields: &str) -> Result<(), Rejection> {
        const FORM: &str = "expected A close, A header, A offset <offset> <mode>, A address <address> <mode>, A mark <offset> <length> or A bank <slot> <bank>";
        let parts: Vec<&str> = fields.split(' ').collect();
        let len = self.rights.document_len;
        let form = || Rejection::Output(FORM);
        let action = match parts[..] {
            ["close"] => ScreenAction::Close,
            ["header"] => ScreenAction::Header,
            ["offset", offset, name] => {
                let offset: u64 = number(offset).ok_or_else(form)?;
                if offset >= len {
                    return refuse("the target of a screen lies outside the document");
                }
                ScreenAction::Offset(FileOffset::new(offset), mode(name)?)
            }
            ["address", address, name] => ScreenAction::Address(
                VirtualAddress::new(number(address).ok_or_else(form)?),
                mode(name)?,
            ),
            ["mark", offset, length] => {
                let offset: u64 = number(offset).ok_or_else(form)?;
                let length: u64 = number(length).ok_or_else(form)?;
                if length == 0 || offset.checked_add(length).is_none_or(|end| end > len) {
                    return refuse("the target of a screen lies outside the document");
                }
                ScreenAction::Mark(FileRange {
                    offset: FileOffset::new(offset),
                    len: length,
                })
            }
            ["bank", slot, bank] => ScreenAction::Bank {
                slot: number(slot)
                    .filter(|slot| *slot < MAX_MAP_SLOTS)
                    .ok_or_else(form)?,
                bank: number::<u16>(bank).map(usize::from).ok_or_else(form)?,
            },
            _ => return refuse(FORM),
        };
        if self.screen.action.replace(action).is_some() {
            return refuse("a reply has at most one A record");
        }
        Ok(())
    }

    fn record(&mut self, line: &str) -> Result<(), Rejection> {
        let (kind, fields) = word(line);
        let screen = &mut self.screen;
        let once = |slot: &mut Option<String>| {
            if slot.replace(message(fields)?).is_some() {
                return refuse("a reply has at most one M, X and N record");
            }
            Ok(())
        };
        match kind {
            "W" => self.open_window(fields),
            "B" => {
                let bottom = text(fields, MAX_LINE_CHARS)?;
                let window = self.window()?;
                if window.form != WindowForm::Table || !window.bottom.is_empty() {
                    return refuse("only a table has a B record, at most one");
                }
                window.bottom = bottom;
                Ok(())
            }
            "T" => self.line(fields, None),
            "R" => {
                let (item, rest) = word(fields);
                let item = number(item)
                    .filter(|item| *item <= MAX_SCREEN_ITEM)
                    .ok_or(Rejection::Output("expected R <item> <role>[ <text>]"))?;
                self.line(rest, Some(item))
            }
            "S" => self.part(fields, false),
            "C" => self.part(fields, true),
            "K" => self.key(fields, true),
            "U" => self.key(fields, false),
            "M" => once(&mut screen.message),
            "X" => once(&mut screen.alert),
            "N" => once(&mut screen.notice),
            "I" => self.prompt(fields),
            "Q" => {
                if screen.review.len() == MAX_REVIEW_LINES {
                    return refuse("a review has at most two lines of the plugin");
                }
                screen.review.push(message(fields)?);
                Ok(())
            }
            "E" => {
                if !self.rights.edits {
                    return refuse("proposing bytes needs capability=edit in the manifest");
                }
                self.proposes = true;
                self.patches.record(fields, self.rights.document_len)
            }
            "A" => self.action(fields),
            _ => refuse("a record of a screen is one of W B T R S C K U M X I E Q A N"),
        }
    }
}

/// Read and check a reply. The report has the screen and the proposed bytes.
pub(crate) fn parse_screen_reply(reply: &[u8], rights: ScreenRights) -> Result<Report, Rejection> {
    let reply =
        std::str::from_utf8(reply).map_err(|_| Rejection::Output("the reply is not UTF-8"))?;
    let mut parser = Parser {
        screen: Screen::default(),
        patches: Patches::new("a screen proposes at most 16 ranges"),
        proposes: false,
        parts: 0,
        rights,
    };
    for line in reply.lines().filter(|line| !line.is_empty()) {
        parser.record(line)?;
    }
    let screen = &parser.screen;
    if !parser.proposes && !screen.review.is_empty() {
        return refuse("a Q record explains the E records of the same reply");
    }
    if parser.proposes && screen.prompt.is_some() {
        return refuse("a reply has either a prompt or proposed bytes");
    }
    let marks = matches!(
        screen.action,
        Some(ScreenAction::Bank { .. } | ScreenAction::Mark(_))
    );
    if parser.proposes && marks {
        return refuse("a reply with proposed bytes cannot mark a block or select a bank");
    }
    // A reply that closes the screen needs none; every other one draws it.
    let closes = !parser.proposes
        && screen
            .action
            .is_some_and(|action| !matches!(action, ScreenAction::Bank { .. }));
    if screen.windows.is_empty() && !closes {
        return refuse("a screen has no window");
    }
    let edited = parser.patches.finish();
    Ok(Report {
        edited,
        screen: Some(parser.screen),
        ..Report::default()
    })
}
