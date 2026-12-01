//! Checked interpretation, view, and position for explicit command-line files.

use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{ArmRevision, DecodeMode};
use hiewbie_core::{ByteSource, Command, Editor, FileOffset, ViewMode};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct FileStartup {
    pub(crate) mode: Option<ViewMode>,
    pub(crate) position: InitialPosition,
    pub(crate) legacy_open: bool,
    pub(crate) architecture: Option<DecodeMode>,
    pub(crate) arm_revision: Option<ArmRevision>,
    pub(crate) endian: Option<Endian>,
    pub(crate) base: Option<VirtualAddress>,
    pub(crate) raw: bool,
    pub(crate) dos_com: bool,
    pub(crate) slice: Option<usize>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) enum InitialPosition {
    #[default]
    Default,
    Offset(String),
    Entry,
    End,
    TextEnd,
    TextOffset(String),
}

impl InitialPosition {
    pub(crate) fn from_legacy(mode: ViewMode, value: &str) -> Self {
        if value.eq_ignore_ascii_case("OEP") {
            Self::Entry
        } else if value.eq_ignore_ascii_case("END") {
            match mode {
                ViewMode::Text => Self::TextEnd,
                _ => Self::End,
            }
        } else if mode == ViewMode::Text {
            Self::TextOffset(value.into())
        } else {
            Self::Offset(value.into())
        }
    }
}

impl FileStartup {
    pub(crate) fn apply_interactive<S: ByteSource>(
        &self,
        editor: &mut Editor<S>,
    ) -> Result<(), String> {
        if self == &Self::default() {
            editor
                .dispatch(Command::SetMode(ViewMode::Text))
                .map_err(|error| error.to_string())?;
        }
        self.apply(editor)
    }

    pub(crate) fn apply<S: ByteSource>(&self, editor: &mut Editor<S>) -> Result<(), String> {
        self.apply_interpretation(editor)?;
        self.apply_position_and_mode(editor)?;
        editor.clear_navigation_history();
        Ok(())
    }

    pub(crate) fn apply_interpretation<S: ByteSource>(
        &self,
        editor: &mut Editor<S>,
    ) -> Result<(), String> {
        for command in [
            self.raw.then_some(Command::SetRaw(true)),
            self.base.map(Command::SetRawBase),
            self.dos_com.then_some(Command::SetDosCom(true)),
            self.architecture
                .map(|mode| Command::SetDecodeMode(Some(mode))),
            self.arm_revision
                .map(|revision| Command::SetArmRevision(Some(revision))),
            self.endian.map(|endian| Command::SetEndian(Some(endian))),
        ]
        .into_iter()
        .flatten()
        {
            editor
                .dispatch(command)
                .map_err(|error| error.to_string())?;
        }
        if let Some(slice) = self.slice {
            editor
                .dispatch(Command::SelectSlice(slice))
                .map_err(|error| format!("invalid --slice: {error}"))?;
        }
        Ok(())
    }

    fn apply_position_and_mode<S: ByteSource>(&self, editor: &mut Editor<S>) -> Result<(), String> {
        match &self.position {
            InitialPosition::Default | InitialPosition::TextEnd => {}
            InitialPosition::Entry => {
                editor
                    .dispatch(Command::GotoEntry)
                    .map_err(|error| format!("invalid --entry: {error}"))?;
            }
            InitialPosition::Offset(expression) | InitialPosition::TextOffset(expression) => {
                editor
                    .goto_expression(expression)
                    .map_err(|error| format!("invalid --offset: {error}"))?;
            }
            InitialPosition::End => {
                let last = FileOffset::new(editor.document().len().saturating_sub(1));
                editor
                    .dispatch(Command::GotoFileTarget(last))
                    .map_err(|error| format!("invalid --end: {error}"))?;
            }
        }
        if let Some(mode) = self.mode {
            editor
                .dispatch(Command::SetMode(mode))
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}
