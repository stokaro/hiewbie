//! Screens that extensions describe for F8 (ADR 0015).
//!
//! A plugin that declares `contributes=format-view@2` answers each key with a
//! whole screen: windows from back to front, the function keys, a message, a
//! prompt and what the editor should do. The plugin names a window form of
//! HIEW and the role of each part of a line; the host owns the frames, the
//! colors, the key bar, the prompts, the files and the review of every byte.
//! Nothing here runs guest code.

use crate::FileOffset;
use crate::formats::{FileRange, VirtualAddress};

/// The most windows of a screen.
pub const MAX_SCREEN_WINDOWS: usize = 8;
/// The most columns or rows a window asks for.
pub const MAX_WINDOW_SIZE: u16 = 256;
/// The most lines of a window.
pub const MAX_WINDOW_LINES: usize = 256;
/// The most characters of a line, a title or a frame text.
pub const MAX_LINE_CHARS: usize = 256;
/// The most styled parts of a screen.
pub const MAX_SCREEN_PARTS: usize = 8192;
/// The highest item number of a line.
pub const MAX_SCREEN_ITEM: usize = 65_535;
/// The most characters of the label of a function key.
pub const MAX_KEY_LABEL_CHARS: usize = 8;
/// The most characters of a message, a description or a notice.
pub const MAX_SCREEN_MESSAGE_CHARS: usize = 240;
/// The most lines that explain a proposed change.
pub const MAX_REVIEW_LINES: usize = 2;
/// The most characters of the value a prompt starts with, or of its answer.
pub const MAX_PROMPT_CHARS: usize = 256;
/// The most bytes of a file that a prompt reads for the plugin.
pub const MAX_PROMPT_FILE_BYTES: usize = 1024 * 1024;

/// The windows of HIEW 8.63 that a plugin can ask for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowForm {
    /// The gray window of a PE header.
    Dialog,
    /// The magenta window of the header field editor.
    Fields,
    /// The cyan table: column names in its upper border, a summary in the
    /// lower one.
    Table,
    /// The cyan list of values to choose from.
    List,
}

impl WindowForm {
    pub const ALL: [Self; 4] = [Self::Dialog, Self::Fields, Self::Table, Self::List];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Dialog => "dialog",
            Self::Fields => "fields",
            Self::Table => "table",
            Self::List => "list",
        }
    }

    /// Columns of a window that its frame and margins take.
    #[must_use]
    pub const fn frame_columns(self) -> u16 {
        match self {
            Self::Dialog => 6,
            Self::Fields | Self::Table | Self::List => 8,
        }
    }
}

/// What a line, or a part of it, is. The host chooses the colors.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LineRole {
    #[default]
    Plain,
    Heading,
    /// The row or the value under the plugin's cursor.
    Selected,
}

impl LineRole {
    pub const ALL: [Self; 3] = [Self::Plain, Self::Heading, Self::Selected];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Heading => "heading",
            Self::Selected => "selected",
        }
    }
}

/// How a part of a line is drawn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PartStyle {
    Role(LineRole),
    /// The colors of the image itself, such as a palette. `None` keeps the
    /// color of the line.
    Colors {
        text: Option<[u8; 3]>,
        background: Option<[u8; 3]>,
    },
}

/// The characters `start..end` of a line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LinePart {
    pub start: usize,
    pub end: usize,
    pub style: PartStyle,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ScreenLine {
    pub text: String,
    pub role: LineRole,
    /// The item of a list that the line shows, which a click selects.
    pub item: Option<usize>,
    /// In order, without overlap, inside the text.
    pub parts: Vec<LinePart>,
}

impl ScreenLine {
    /// The text cut where the style changes.
    #[must_use]
    pub fn segments(&self) -> Vec<(String, Option<PartStyle>)> {
        let characters: Vec<char> = self.text.chars().collect();
        let mut segments = Vec::with_capacity(self.parts.len() * 2 + 1);
        let mut at = 0;
        for part in &self.parts {
            if at < part.start {
                segments.push((characters[at..part.start].iter().collect(), None));
            }
            segments.push((
                characters[part.start..part.end].iter().collect(),
                Some(part.style),
            ));
            at = part.end;
        }
        if at < characters.len() {
            segments.push((characters[at..].iter().collect(), None));
        }
        segments
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScreenWindow {
    pub form: WindowForm,
    /// The size of the whole window, which the host cuts to the screen.
    pub columns: u16,
    pub rows: u16,
    pub title: String,
    /// The text in the lower border of a table.
    pub bottom: String,
    pub lines: Vec<ScreenLine>,
}

/// A function key of the screen, F2 to F12.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScreenKey {
    pub slot: u8,
    /// Empty for a key that works without a label on the bar.
    pub label: String,
    /// What it does, or why it does nothing now.
    pub description: String,
    pub available: bool,
}

/// What a prompt asks for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PromptKind {
    /// A line of text, which goes to the plugin.
    Text,
    /// The name of a file, whose bytes go to the plugin.
    File,
    /// The name of a new file for the data that the plugin derived.
    Store,
}

impl PromptKind {
    pub const ALL: [Self; 3] = [Self::Text, Self::File, Self::Store];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::File => "file",
            Self::Store => "store",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScreenPrompt {
    /// The plugin's number for the prompt, which comes back with the answer.
    pub id: u16,
    pub kind: PromptKind,
    pub columns: u16,
    pub title: String,
    pub label: String,
    /// What the input starts with. A file name never has a directory.
    pub value: String,
}

/// The mode of the editor after a jump.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JumpMode {
    Keep,
    Hex,
    Code,
}

impl JumpMode {
    pub const ALL: [Self; 3] = [Self::Keep, Self::Hex, Self::Code];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Hex => "hex",
            Self::Code => "code",
        }
    }
}

/// What the editor does for the plugin after a reply. Each of them moves the
/// view only; bytes change through [`Screen::windows`]' review alone.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScreenAction {
    /// Close the screen.
    Close,
    /// Show the editor's own header page of the file instead.
    Header,
    /// Go to a file offset and close the screen.
    Offset(FileOffset, JumpMode),
    /// Go to an address of the plugin's address map and close the screen.
    Address(VirtualAddress, JumpMode),
    /// Select a range as the block in Hex and close the screen.
    Mark(FileRange),
    /// Show a bank of the plugin's address map. The screen stays and is drawn
    /// again.
    Bank { slot: usize, bank: usize },
}

/// A checked reply of a format view.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Screen {
    /// From back to front.
    pub windows: Vec<ScreenWindow>,
    /// In slot order, each slot once.
    pub keys: Vec<ScreenKey>,
    /// A line over the status row.
    pub message: Option<String>,
    /// A red window that the next key closes.
    pub alert: Option<String>,
    pub prompt: Option<ScreenPrompt>,
    /// What the plugin says about the bytes it proposes with this reply. The
    /// host shows the bytes themselves.
    pub review: Vec<String>,
    /// Done at once, or after the user applied the proposed bytes.
    pub action: Option<ScreenAction>,
    /// Shown in the editor after the action.
    pub notice: Option<String>,
}

/// Whether a character takes one cell in every frontend: printable ASCII,
/// Latin-1, Greek, Cyrillic, and the box, block and shade characters.
#[must_use]
pub const fn is_screen_char(character: char) -> bool {
    matches!(
        character,
        ' '..='~'
            | '\u{a1}'..='\u{ac}'
            | '\u{ae}'..='\u{2ff}'
            | '\u{370}'..='\u{377}'
            | '\u{37a}'..='\u{37f}'
            | '\u{384}'..='\u{38a}'
            | '\u{38e}'..='\u{3a1}'
            | '\u{3a3}'..='\u{482}'
            | '\u{48a}'..='\u{52f}'
            | '\u{2010}'..='\u{2027}'
            | '\u{2190}'..='\u{21ff}'
            | '\u{2500}'..='\u{25fc}'
    )
}

/// Whether a file name that a prompt suggests names a file in the current
/// directory: a plugin never chooses the place of a file.
#[must_use]
pub fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_cut_where_its_style_changes() {
        let line = ScreenLine {
            text: "ab▀de".into(),
            parts: vec![
                LinePart {
                    start: 1,
                    end: 2,
                    style: PartStyle::Role(LineRole::Selected),
                },
                LinePart {
                    start: 2,
                    end: 3,
                    style: PartStyle::Colors {
                        text: Some([1, 2, 3]),
                        background: None,
                    },
                },
            ],
            ..ScreenLine::default()
        };
        let segments = line.segments();
        let texts: Vec<&str> = segments.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(texts, ["a", "b", "▀", "de"]);
        assert_eq!(segments[0].1, None);
        assert_eq!(segments[1].1, Some(PartStyle::Role(LineRole::Selected)));
        assert_eq!(segments[3].1, None);
    }

    #[test]
    fn a_screen_has_only_characters_of_one_cell() {
        for character in [' ', '~', 'é', 'Ж', '│', '▀', '░', '█', '→', '╭'] {
            assert!(is_screen_char(character), "{character}");
        }
        for character in ['\n', '\u{7f}', '\u{ad}', '\u{301}', '\u{202e}', '漢', '🎮'] {
            assert!(!is_screen_char(character), "{character:?}");
        }
    }

    #[test]
    fn a_suggested_file_name_has_no_directory() {
        assert!(is_plain_file_name("DATA_00004510.bin"));
        for name in ["", ".profile", "../x", "a/b", "a\\b", "C:x", "a b"] {
            assert!(!is_plain_file_name(name), "{name}");
        }
    }
}
