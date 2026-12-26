//! Checked interpretation, view, and position for explicit command-line files.

use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{ArmRevision, CpuProfile, DecodeMode};
use hiewbie_core::raw_detection::RawDetection;
use hiewbie_core::{ByteSource, Command, Editor, FileOffset, ViewMode};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct FileStartup {
    pub(crate) mode: Option<ViewMode>,
    pub(crate) position: InitialPosition,
    pub(crate) legacy_open: bool,
    pub(crate) architecture: Option<DecodeMode>,
    pub(crate) architecture_requested: bool,
    pub(crate) raw_decode_default: Option<DecodeMode>,
    pub(crate) raw_detection: RawDetection,
    pub(crate) restore_from_state: bool,
    pub(crate) repeat_defaults: bool,
    pub(crate) cpu: Option<CpuProfile>,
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
    /// Whether the command line says how to open a file. A profile alone does not.
    pub(crate) fn has_options(&self) -> bool {
        self != &Self::default() && !self.repeat_defaults
    }

    /// Apply profile defaults below explicit CLI mode and decoder requests.
    pub(crate) fn apply_profile(&mut self, profile: &crate::settings::Profile) {
        let default_launch = *self
            == Self {
                architecture_requested: self.architecture_requested,
                ..Self::default()
            };
        self.repeat_defaults = default_launch;
        self.restore_from_state = self.mode.is_none() && self.position == InitialPosition::Default;
        if self.mode.is_none() {
            self.mode = profile
                .startup
                .map(ViewMode::from)
                .or(default_launch.then_some(ViewMode::Text));
        }
        if !self.architecture_requested {
            self.raw_decode_default = profile.raw_decoder.mode();
            self.raw_detection = RawDetection {
                hiew_arm: profile.arm_code_detection,
                detectors: profile.raw_code_detection,
            };
        }
    }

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
        editor.set_raw_decode_default(self.raw_decode_default);
        editor
            .set_raw_detection(self.raw_detection)
            .map_err(|error| error.to_string())?;
        for command in [
            self.raw.then_some(Command::SetRaw(true)),
            self.base.map(Command::SetRawBase),
            self.dos_com.then_some(Command::SetDosCom(true)),
            self.architecture
                .map(|mode| Command::SetDecodeMode(Some(mode))),
            self.cpu.map(|cpu| Command::SetCpuProfile(Some(cpu))),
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

    /// Why the file opens on the function descriptor of its entry point and not
    /// on the code that these options ask for.
    pub(crate) fn entry_problem<S: ByteSource>(&self, editor: &Editor<S>) -> Option<&'static str> {
        (self.position == InitialPosition::Entry && self.mode == Some(ViewMode::Code))
            .then(|| editor.entry_problem())
            .flatten()
    }

    fn apply_position_and_mode<S: ByteSource>(&self, editor: &mut Editor<S>) -> Result<(), String> {
        match &self.position {
            InitialPosition::Default | InitialPosition::TextEnd => {}
            InitialPosition::Entry => {
                // Entry in Code leads to the code behind a function descriptor.
                if let Some(mode) = self.mode {
                    editor
                        .dispatch(Command::SetMode(mode))
                        .map_err(|error| error.to_string())?;
                }
                editor
                    .dispatch(Command::GotoEntry)
                    .map_err(|error| format!("invalid --entry: {error}"))?;
                return Ok(());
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
