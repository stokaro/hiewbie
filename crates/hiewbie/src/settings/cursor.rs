//! The shape of the text cursor in edit fields and in byte editing.

use ratatui::crossterm::cursor::SetCursorStyle;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// What the cursor stands in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CaretMode {
    /// The bytes of the file, which typing always overwrites.
    Edit,
    /// A field where a typed character replaces the one under the cursor.
    Overwrite,
    /// A field, or the bytes of the file, where typing inserts.
    Insert,
}

impl CaretMode {
    pub(crate) const fn field(inserts: bool) -> Self {
        if inserts {
            Self::Insert
        } else {
            Self::Overwrite
        }
    }
}

/// The mode in which an edit field opens: HIEW's `LineEditMode`.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum LineEditMode {
    #[default]
    Overwrite,
    Insert,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CursorShape {
    /// The height of the Windows console cursor in percent of the cell. Other
    /// terminals have no height: up to 50 gives an underline, more a block.
    Percent(u8),
    Underline,
    Bar,
    Block,
}

impl CursorShape {
    const NAMES: [(&str, Self); 3] = [
        ("underline", Self::Underline),
        ("bar", Self::Bar),
        ("block", Self::Block),
    ];

    /// The cursor style that every terminal gets.
    pub(crate) const fn style(self) -> SetCursorStyle {
        match self {
            Self::Percent(..=50) | Self::Underline => SetCursorStyle::SteadyUnderScore,
            Self::Percent(_) | Self::Block => SetCursorStyle::SteadyBlock,
            Self::Bar => SetCursorStyle::SteadyBar,
        }
    }

    /// The height for the Windows console, which it takes in place of a style.
    #[cfg(any(windows, test))]
    pub(crate) const fn console_height(self) -> Option<u8> {
        match self {
            Self::Percent(height) => Some(height),
            Self::Underline | Self::Bar | Self::Block => None,
        }
    }
}

impl Serialize for CursorShape {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Percent(height) => serializer.serialize_u8(*height),
            Self::Underline => serializer.serialize_str("underline"),
            Self::Bar => serializer.serialize_str("bar"),
            Self::Block => serializer.serialize_str("block"),
        }
    }
}

impl<'de> Deserialize<'de> for CursorShape {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Value {
            Height(u64),
            Name(String),
        }
        let invalid = || {
            serde::de::Error::custom(
                "a cursor needs underline, bar, block, or a height from 1 to 100 percent",
            )
        };
        match Value::deserialize(deserializer).map_err(|_| invalid())? {
            Value::Height(height @ 1..=100) => Ok(Self::Percent(height as u8)),
            Value::Height(_) => Err(invalid()),
            Value::Name(name) => Self::NAMES
                .into_iter()
                .find_map(|(known, shape)| (known == name).then_some(shape))
                .ok_or_else(invalid),
        }
    }
}

/// When the terminal keeps the cursor shape that the user gave it.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum KeepCursor {
    #[default]
    Never,
    /// In Windows Terminal, which sets `WT_SESSION` for its programs.
    WindowsTerminal,
    Always,
}

/// The cursor of the native editor. The default is the one of HIEW 8.63.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Cursor {
    pub(crate) overwrite: CursorShape,
    pub(crate) insert: CursorShape,
    pub(crate) edit: CursorShape,
    pub(crate) keep: KeepCursor,
}

impl Default for Cursor {
    fn default() -> Self {
        Self {
            overwrite: CursorShape::Percent(12),
            insert: CursorShape::Percent(90),
            edit: CursorShape::Percent(12),
            keep: KeepCursor::Never,
        }
    }
}

impl Cursor {
    /// `CursorShapeInvert=On` of `hiew8.ini` exchanges the two field shapes.
    pub(crate) fn from_invert(invert: bool) -> Self {
        let normal = Self::default();
        if invert {
            Self {
                overwrite: normal.insert,
                insert: normal.overwrite,
                ..normal
            }
        } else {
            normal
        }
    }

    /// The shape to set for `mode`, or `None` to leave the cursor alone.
    pub(crate) fn shape(&self, mode: CaretMode, windows_terminal: bool) -> Option<CursorShape> {
        let kept = match self.keep {
            KeepCursor::Never => false,
            KeepCursor::WindowsTerminal => windows_terminal,
            KeepCursor::Always => true,
        };
        (!kept).then_some(match mode {
            CaretMode::Edit => self.edit,
            CaretMode::Overwrite => self.overwrite,
            CaretMode::Insert => self.insert,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_shape_is_a_name_or_a_height() {
        let parse = serde_json::from_str::<Cursor>;
        assert_eq!(parse("{}").unwrap(), Cursor::default());
        let text =
            r#"{"overwrite":"bar","insert":100,"edit":"underline","keep":"windows-terminal"}"#;
        let cursor = parse(text).unwrap();
        assert_eq!(cursor.overwrite, CursorShape::Bar);
        assert_eq!(cursor.insert, CursorShape::Percent(100));
        assert_eq!(cursor.edit, CursorShape::Underline);
        assert_eq!(serde_json::to_string(&cursor).unwrap(), text);
        for wrong in [
            r#"{"insert":0}"#,
            r#"{"insert":101}"#,
            r#"{"insert":-1}"#,
            r#"{"insert":"tall"}"#,
            r#"{"insert":true}"#,
            r#"{"keep":"sometimes"}"#,
            r#"{"size":5}"#,
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_height_gets_the_nearest_style_and_a_name_has_no_height() {
        for (shape, style, height) in [
            (
                CursorShape::Percent(1),
                SetCursorStyle::SteadyUnderScore,
                Some(1),
            ),
            (
                CursorShape::Percent(50),
                SetCursorStyle::SteadyUnderScore,
                Some(50),
            ),
            (
                CursorShape::Percent(51),
                SetCursorStyle::SteadyBlock,
                Some(51),
            ),
            (
                CursorShape::Percent(100),
                SetCursorStyle::SteadyBlock,
                Some(100),
            ),
            (
                CursorShape::Underline,
                SetCursorStyle::SteadyUnderScore,
                None,
            ),
            (CursorShape::Bar, SetCursorStyle::SteadyBar, None),
            (CursorShape::Block, SetCursorStyle::SteadyBlock, None),
        ] {
            assert_eq!(shape.style(), style, "{shape:?}");
            assert_eq!(shape.console_height(), height, "{shape:?}");
        }
    }

    #[test]
    fn the_terminal_keeps_its_cursor_only_where_the_setting_says_so() {
        let shape = |keep, windows_terminal| {
            let cursor = Cursor {
                keep,
                ..Cursor::default()
            };
            cursor.shape(CaretMode::Insert, windows_terminal)
        };
        let insert = Some(CursorShape::Percent(90));
        assert_eq!(shape(KeepCursor::Never, true), insert);
        assert_eq!(shape(KeepCursor::WindowsTerminal, false), insert);
        assert_eq!(shape(KeepCursor::WindowsTerminal, true), None);
        assert_eq!(shape(KeepCursor::Always, false), None);
        let inverted = Cursor::from_invert(true);
        let shapes = [CaretMode::Edit, CaretMode::Overwrite, CaretMode::Insert]
            .map(|mode| inverted.shape(mode, false));
        assert_eq!(
            shapes,
            [12, 90, 12].map(|size| Some(CursorShape::Percent(size)))
        );
    }
}
