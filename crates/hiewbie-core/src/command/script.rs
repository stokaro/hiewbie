//! Bounded command sequences and the initial state of a recording.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    ByteSource, COMMAND_SCHEMA_VERSION, Command, CommandExecution, CommandRequest, DecodeMode,
    Editor, Error, FileOffset, ViewMode, command_info,
};

pub const MAX_SCRIPT_BYTES: usize = 512 * 1024;
const MAX_STEPS: usize = 256;
const MAX_INSPECT_BYTES: usize = 4096;
const SAMPLE_BYTES: usize = 64;

/// Shared on-disk representation for a saved recording and headless replay.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandScript {
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub read_only: bool,
    /// Where the recording started. `slot_only` recordings and scripts
    /// written by hand have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial: Option<InitialState>,
    /// Why no playback can start where the recording did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_only: Option<SlotOnly>,
    pub commands: Vec<CommandRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspect: Option<ScriptInspection>,
    /// How the native macro list plays the recording. Files written before
    /// the list have none and play once without a delay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playback: Option<PlaybackOptions>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// The state at the start of a recording that commands cannot set up again.
/// Such a recording plays only from a slot, at the cursor.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SlotOnly {
    /// An edit with its pending bytes.
    Edit,
    /// A block with only its first end marked.
    OpenBlock,
    /// A decoder that needs a file from the user.
    DecoderFile,
}

impl SlotOnly {
    fn reason(self) -> &'static str {
        match self {
            Self::Edit => {
                "This recording started in an edit. Load it into a slot and play it there"
            }
            Self::OpenBlock => {
                "This recording started while a block was being marked. Load it into a slot and play it there"
            }
            Self::DecoderFile => {
                "This recording started with a decoder that needs a file. Load it into a slot and play it there"
            }
        }
    }
}

/// The delay, Loop and FailSr columns of a macro slot.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaybackOptions {
    /// Milliseconds between two commands.
    #[serde(default)]
    pub delay_ms: u32,
    /// Start again after the last command until canceled or stopped.
    #[serde(default, skip_serializing_if = "is_false")]
    pub repeat: bool,
    /// Stop when a search in the recording finds nothing.
    #[serde(default, skip_serializing_if = "is_false")]
    pub stop_on_search_miss: bool,
}

/// Where a playback starts. The recording keeps its initial state for every
/// start, so the same file plays in both ways (MAC-05).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlaybackStart {
    /// The recorded context, mode and offset after the file check, as a
    /// recording given on the command line or to headless replay plays. A
    /// given mode or file offset replaces the recorded one.
    Recorded {
        mode: Option<ViewMode>,
        offset: Option<FileOffset>,
    },
    /// The current context, mode and cursor, also in an edit, as HIEW 8.63
    /// plays a macro slot.
    Current,
}

impl Default for PlaybackStart {
    fn default() -> Self {
        Self::Recorded {
            mode: None,
            offset: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptInspection {
    pub offset: u64,
    pub length: usize,
}

/// The recorded cursor, view and a bounded fingerprint of the source.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitialState {
    length: String,
    offset: String,
    mode: CommandRequest,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    setup: Vec<CommandRequest>,
    fingerprint: [u8; 32],
}

impl InitialState {
    fn capture<S: ByteSource>(editor: &mut Editor<S>) -> Result<Self, String> {
        editor.refresh_analysis();
        if editor.analysis.symbol_mode.is_some()
            || editor.analysis.interpretation.dos_code_segment.is_some()
        {
            return Err(
                "Return from the transient symbol or DOS branch context before recording".into(),
            );
        }
        let length = editor.document().len();
        let offset = editor.cursor();
        let mode = Command::SetMode(editor.mode())
            .request()
            .ok_or("The initial view has no command schema")?;
        let mut setup = Vec::new();
        let mut push = |command: Command| -> Result<(), String> {
            setup.push(
                command
                    .request()
                    .ok_or("The initial context has no command schema")?,
            );
            Ok(())
        };
        let interpretation = editor.analysis.interpretation;
        if let Some(slice) = interpretation.slice {
            push(Command::SelectSlice(slice))?;
        }
        if interpretation.dos_com {
            push(Command::SetDosCom(true))?;
        } else if interpretation.raw {
            if let Some(base) = interpretation.base {
                push(Command::SetRawBase(base))?;
            } else {
                push(Command::SetRaw(true))?;
            }
        }
        if let Some(mode) = interpretation.mode {
            push(Command::SetDecodeMode(Some(mode)))?;
        }
        if let Some(revision) = interpretation.arm_revision {
            push(Command::SetArmRevision(Some(revision)))?;
        }
        if let Some(cpu) = interpretation.cpu {
            push(Command::SetCpuProfile(Some(cpu)))?;
        }
        if let Some(endian) = interpretation.endian {
            push(Command::SetEndian(Some(endian)))?;
        }
        let display_base_active = editor.display_base.delta() != 0;
        if display_base_active {
            push(Command::SetDisplayBase(
                editor.display_base.absolute_request(),
            ))?;
        }
        if editor.executable().is_some() && editor.show_file_offsets != display_base_active {
            push(Command::ToggleFileOffsets)?;
        }
        if let Some(block) = editor.block_selection() {
            push(Command::SelectFileBlock(block.range))?;
        }
        if editor.is_inserting() {
            push(Command::ToggleInsert)?;
        }
        Ok(Self {
            length: length.to_string(),
            offset: offset.get().to_string(),
            setup,
            fingerprint: fingerprint(editor, length, offset.get())?,
            mode,
        })
    }

    /// Validate the target and return its complete portable initial context,
    /// with the given mode or offset instead of the recorded one.
    /// No command is applied by this method.
    fn validate<S: ByteSource>(
        &self,
        editor: &mut Editor<S>,
        given_mode: Option<ViewMode>,
        given_offset: Option<FileOffset>,
    ) -> Result<Vec<Command>, String> {
        let length: u64 = self
            .length
            .parse()
            .map_err(|_| "Invalid recording length")?;
        let offset: u64 = self
            .offset
            .parse()
            .map_err(|_| "Invalid recording offset")?;
        let Command::SetMode(mode) = self.mode.resolve().map_err(|error| error.to_string())? else {
            return Err("The recording needs an initial view mode".into());
        };
        check_idle(editor)?;
        // Insert mode has a cell after the last byte.
        let inserting = self
            .setup
            .last()
            .is_some_and(|request| request.id == Command::ToggleInsert.id());
        if length != editor.document().len()
            || offset.saturating_sub(inserting.into()) >= length.max(1)
            || self.fingerprint != fingerprint(editor, length, offset)?
        {
            return Err(
                "The input does not match the recorded file length and sampled bytes".into(),
            );
        }
        let mode = given_mode.unwrap_or(mode);
        let offset = given_offset.unwrap_or(FileOffset::new(offset));
        let mut commands = Vec::with_capacity(self.setup.len() + 3);
        let mut previous_rank = None;
        for (index, request) in self.setup.iter().enumerate() {
            let command = request.resolve().map_err(|error| {
                format!(
                    "initial context command {} ({}): {error}",
                    index + 1,
                    request.id
                )
            })?;
            let rank = match command {
                Command::SelectSlice(_) => 0,
                Command::SetRawBase(_) | Command::SetDosCom(true) | Command::SetRaw(true) => 1,
                Command::SetDecodeMode(Some(_)) => 2,
                Command::SetArmRevision(Some(_)) => 3,
                Command::SetCpuProfile(Some(_)) => 4,
                Command::SetEndian(Some(_)) => 5,
                Command::SetDisplayBase(_) => 6,
                Command::ToggleFileOffsets => 7,
                Command::SelectFileBlock(_) => {
                    commands.push(Command::SetMode(ViewMode::Hex));
                    8
                }
                Command::ToggleInsert => 9,
                _ => {
                    return Err(format!(
                        "initial context command {} ({}) is not a setup command",
                        index + 1,
                        request.id
                    ));
                }
            };
            if previous_rank.is_some_and(|previous| rank <= previous) {
                return Err(format!(
                    "initial context command {} ({}) is out of canonical order",
                    index + 1,
                    request.id
                ));
            }
            previous_rank = Some(rank);
            if command != Command::ToggleInsert {
                commands.push(command);
            }
        }
        commands.push(Command::SetMode(mode));
        // A change of the view ends insert mode, and Text inserts only in an
        // edit.
        if inserting && mode != ViewMode::Text {
            commands.push(Command::ToggleInsert);
        }
        commands.push(Command::Goto(offset));
        Ok(commands)
    }
}

/// A playback from a recorded start needs a view with nothing pending.
fn check_idle<S: ByteSource>(editor: &Editor<S>) -> Result<(), String> {
    if editor.is_editing()
        || editor.document().is_dirty()
        || editor.block_selection().is_some()
        || editor.is_inserting()
    {
        return Err("Finish the current edit before replaying the recording".into());
    }
    Ok(())
}

fn fingerprint<S: ByteSource>(
    editor: &mut Editor<S>,
    length: u64,
    offset: u64,
) -> Result<[u8; 32], String> {
    let mut hash = Sha256::new();
    hash.update(length.to_le_bytes());
    for start in [0, offset.saturating_sub((SAMPLE_BYTES / 2) as u64)] {
        let mut bytes = [0; SAMPLE_BYTES];
        let size = (length - start).min(SAMPLE_BYTES as u64) as usize;
        let count = editor
            .document_mut()
            .read_at(FileOffset::new(start), &mut bytes[..size])
            .map_err(|error| error.to_string())?;
        if count != size {
            return Err("Cannot sample the recording's input document".into());
        }
        hash.update(start.to_le_bytes());
        hash.update(&bytes[..count]);
    }
    Ok(hash.finalize().into())
}

impl CommandScript {
    pub const MAX_NAME_BYTES: usize = 128;

    /// Check the target and return the commands that put the editor where
    /// a playback from `start` begins. No command is applied by this method.
    pub fn start_commands<S: ByteSource>(
        &self,
        editor: &mut Editor<S>,
        start: PlaybackStart,
    ) -> Result<Vec<Command>, String> {
        let PlaybackStart::Recorded { mode, offset } = start else {
            if self.slot_only == Some(SlotOnly::DecoderFile)
                && let Some(mode) = editor.decode_context().mode
            {
                editor.check_decoder_file(mode)?;
            }
            return Ok(Vec::new());
        };
        if let Some(slot_only) = self.slot_only {
            return Err(slot_only.reason().into());
        }
        if let Some(offset) = offset
            && offset.get() >= editor.document().len().max(1)
        {
            return Err("The replay offset is outside the file".into());
        }
        let Some(initial) = &self.initial else {
            return Ok(mode
                .map(Command::SetMode)
                .into_iter()
                .chain(offset.map(Command::Goto))
                .collect());
        };
        let commands = initial.validate(editor, mode, offset)?;
        for command in &commands {
            if let Command::SetDecodeMode(Some(mode)) = command {
                editor.check_decoder_file(*mode)?;
            }
        }
        Ok(commands)
    }

    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Set a display name. An empty name clears the optional label.
    pub fn rename(&mut self, name: &str) -> Result<(), String> {
        Self::validate_name(name)?;
        let name = name.trim();
        self.name = (!name.is_empty()).then(|| name.to_owned());
        Ok(())
    }

    fn validate_name(name: &str) -> Result<(), String> {
        if name.len() > Self::MAX_NAME_BYTES || name.chars().any(char::is_control) {
            return Err(
                "Macro names must fit in 128 UTF-8 bytes without control characters".into(),
            );
        }
        Ok(())
    }

    /// Validate command count, version, IDs and arguments before execution.
    pub fn prepare(&self) -> Result<Vec<Command>, String> {
        if self.schema_version != COMMAND_SCHEMA_VERSION {
            return Err(format!(
                "unsupported command script schema {}",
                self.schema_version
            ));
        }
        if self.commands.len() > MAX_STEPS {
            return Err("command script exceeds 256 commands".into());
        }
        if let Some(name) = self.name() {
            Self::validate_name(name)?;
        }
        if self
            .inspect
            .as_ref()
            .is_some_and(|inspect| inspect.length > MAX_INSPECT_BYTES)
        {
            return Err("command script inspection exceeds 4096 bytes".into());
        }
        self.commands
            .iter()
            .enumerate()
            .map(|(index, request)| {
                let at = index + 1;
                let info = command_info(&request.id)
                    .ok_or_else(|| format!("command {at}: unknown command ID"))?;
                if info.execution == CommandExecution::Frontend {
                    return Err(format!("command {at}: {} requires a frontend", info.id));
                }
                request
                    .resolve()
                    .map_err(|error| format!("command {at} ({}): {error}", info.id))
            })
            .collect()
    }

    pub fn decode(input: &[u8]) -> Result<Self, String> {
        if input.len() > MAX_SCRIPT_BYTES {
            return Err("command script exceeds 512 KiB".into());
        }
        if input.starts_with(b"HiewMacro\0") {
            return Err(
                "This is a legacy HIEW macro. Use a portable hiewbie JSON recording.".into(),
            );
        }
        serde_json::from_slice(input).map_err(|error| format!("invalid command script: {error}"))
    }
}

/// A bounded replay cursor. The frontend applies each command through its
/// regular dispatcher and yields between calls when it has an event loop.
pub struct ScriptPlayback {
    commands: std::vec::IntoIter<Command>,
    active: Option<Command>,
    executed: usize,
    remaining_background: usize,
    search_missed: bool,
}

pub enum ScriptStep {
    Advance(Command),
    Pending,
    Finished,
}

impl ScriptPlayback {
    #[must_use]
    pub fn new(commands: Vec<Command>) -> Self {
        Self {
            commands: commands.into_iter(),
            active: None,
            executed: 0,
            remaining_background: 256,
            search_missed: false,
        }
    }

    /// Whether a search started by the script has finished without a match
    /// since the last call.
    pub fn take_search_miss(&mut self) -> bool {
        std::mem::take(&mut self.search_missed)
    }

    #[must_use]
    pub const fn executed(&self) -> usize {
        self.executed
    }

    /// Advance a pending search, fill, or transfer one bounded step.
    /// Otherwise yield the next command to the owning frontend.
    pub fn step<S: ByteSource>(&mut self, editor: &mut Editor<S>) -> Result<ScriptStep, String> {
        let collecting_references = editor
            .reference_list()
            .is_some_and(|list| list.progress() == crate::ReferenceListProgress::Scanning);
        if editor.is_searching()
            || collecting_references
            || editor.block_fill_position().is_some()
            || editor.block_transfer_position().is_some()
        {
            self.remaining_background = self
                .remaining_background
                .checked_sub(1)
                .ok_or_else(|| self.error("command script background limit exceeded"))?;
            let result = if editor.is_searching() {
                editor.step_search(64 * 1024).map(|progress| {
                    if matches!(
                        progress,
                        Some(
                            crate::SearchProgress::NotFound
                                | crate::SearchProgress::DifferentByteMiss { .. }
                        )
                    ) {
                        self.search_missed = true;
                    }
                })
            } else if collecting_references {
                editor.step_reference_list(4096).map(|_| ())
            } else if editor.block_fill_position().is_some() {
                editor.advance_block_fill().map(|_| ())
            } else {
                editor.advance_block_transfer().map(|_| ())
            };
            result.map_err(|error| self.error(error))?;
            return Ok(ScriptStep::Pending);
        }
        let Some(command) = self.commands.next() else {
            return Ok(ScriptStep::Finished);
        };
        self.active = Some(command);
        self.executed += 1;
        if let Command::SetDecodeMode(Some(mode)) = command {
            editor
                .check_decoder_file(mode)
                .map_err(|error| self.error(error))?;
        }
        Ok(ScriptStep::Advance(command))
    }

    pub fn error(&self, error: impl std::fmt::Display) -> String {
        match self.active {
            Some(command) => format!("command {} ({}): {error}", self.executed, command.id()),
            None => error.to_string(),
        }
    }

    pub fn cancel<S: ByteSource>(self, editor: &mut Editor<S>) {
        if editor.is_searching() {
            editor.cancel_search();
        }
        if editor
            .reference_list()
            .is_some_and(|list| list.progress() == crate::ReferenceListProgress::Scanning)
        {
            editor.reference_list = None;
        }
        if editor.block_fill_position().is_some() {
            editor.cancel_block_fill();
        }
        if editor.block_transfer_position().is_some() {
            editor.cancel_block_transfer();
        }
    }
}

/// The byte that Hex or Decode had before a change to Text. Text selects the
/// start of a line, and without a movement there the other view gets its byte
/// back. A recording holds only the change of the view, so a playback without
/// the terminal's window follows its commands with this.
#[derive(Debug, Default)]
pub struct TextEntry(Option<(FileOffset, u64)>);

impl TextEntry {
    /// Complete a command that ran in the view `before`. `row_start` finds the
    /// line of a byte.
    pub fn follow<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        before: (ViewMode, FileOffset),
        command: Command,
        row_start: impl FnOnce(&mut Editor<S>, FileOffset) -> Result<FileOffset, Error>,
    ) -> Result<(), Error> {
        let (mode, cursor) = before;
        let generation = editor.document().generation();
        match (mode, editor.mode()) {
            (ViewMode::Text, ViewMode::Text) => {
                let moves = matches!(
                    command,
                    Command::Goto(_)
                        | Command::GotoTextEof
                        | Command::GotoFileTarget(_)
                        | Command::Move(_)
                        | Command::MoveTextRows(_)
                );
                if moves || editor.cursor() != cursor {
                    self.0 = None;
                }
            }
            (ViewMode::Text, _) => {
                if let Some((entry, unchanged)) = self.0.take()
                    && unchanged == generation
                    && !editor.is_editing()
                {
                    let entry = if editor.mode() == ViewMode::Hex {
                        entry
                    } else {
                        editor.clamp(entry.get())
                    };
                    editor.go_to_cell(entry.get());
                }
            }
            (_, ViewMode::Text) if !editor.is_editing() => {
                let row = row_start(editor, cursor)?;
                editor.place_text_row(row);
                self.0 = Some((cursor, generation));
            }
            _ => {}
        }
        Ok(())
    }
}

#[derive(Debug)]
pub(super) struct Recording {
    script: CommandScript,
    interrupted: Option<&'static str>,
}

impl Recording {
    pub(super) fn accept(&mut self, command: Command) {
        let Some(info) = command_info(command.id()) else {
            self.interrupt("The command has no recording schema");
            return;
        };
        // Prompts describe subsequent editor commands. Record the accepted
        // action, not the key that opened a prompt or requested an export.
        if info.execution == CommandExecution::Frontend {
            return;
        }
        if self.script.commands.len() == MAX_STEPS {
            self.interrupt("The recording exceeds 256 commands");
            return;
        }
        if let Some(request) = command.request() {
            self.script.commands.push(request);
        } else {
            self.interrupt("The command cannot be represented in the recording schema");
        }
    }

    fn interrupt(&mut self, reason: &'static str) {
        self.interrupted.get_or_insert(reason);
    }
}

impl<S: ByteSource> Editor<S> {
    pub fn begin_recording(&mut self) -> Result<(), String> {
        if self.is_recording() {
            return Err("A recording is already active".into());
        }
        if self.is_searching()
            || self.block_fill_position().is_some()
            || self.block_transfer_position().is_some()
        {
            return Err("Finish the search or the block operation before recording".into());
        }
        let slot_only = self.slot_only();
        let initial = match slot_only {
            None => Some(InitialState::capture(self)?),
            Some(_) => None,
        };
        self.recording = Some(Recording {
            script: CommandScript {
                schema_version: COMMAND_SCHEMA_VERSION,
                name: None,
                read_only: self.is_read_only(),
                initial,
                slot_only,
                commands: Vec::new(),
                inspect: None,
                playback: None,
            },
            interrupted: None,
        });
        Ok(())
    }

    fn slot_only(&mut self) -> Option<SlotOnly> {
        if self.is_editing() || self.document().is_dirty() {
            return Some(SlotOnly::Edit);
        }
        if self.block_selection().is_some_and(|block| block.is_marking) {
            return Some(SlotOnly::OpenBlock);
        }
        self.refresh_analysis();
        match self.decode_context().mode {
            Some(DecodeMode::Contributed(name)) if self.decoder_takes_file(name) => {
                Some(SlotOnly::DecoderFile)
            }
            _ => None,
        }
    }

    /// Refuse a decoder that needs a file from the user and has none. It would
    /// show each byte as data, and a playback would edit other bytes.
    fn check_decoder_file(&self, mode: DecodeMode) -> Result<(), String> {
        match mode {
            DecodeMode::Contributed(name)
                if self.decoder_takes_file(name) && self.decoder_setup(name).is_none() =>
            {
                Err(format!(
                    "The decoder {name} needs a file. Select the decoder and give it the file first"
                ))
            }
            _ => Ok(()),
        }
    }

    #[must_use]
    pub const fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    pub fn finish_recording(&mut self) -> Result<CommandScript, String> {
        let recording = self.recording.take().ok_or("No recording is active")?;
        if let Some(reason) = recording.interrupted {
            return Err(reason.into());
        }
        if recording.script.commands.is_empty() {
            return Err("No commands were recorded".into());
        }
        recording.script.prepare()?;
        Ok(recording.script)
    }

    pub(super) fn record_completed(&mut self, command: Command) {
        if let Some(recording) = &mut self.recording {
            recording.accept(command);
        }
    }

    pub(super) fn interrupt_recording(&mut self, reason: &'static str) {
        if let Some(recording) = &mut self.recording {
            recording.interrupt(reason);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::{Endian, FileRange, VirtualAddress};
    use crate::instructions::{ArmRevision, DecodeMode};
    use crate::{BlockPattern, DisplayBaseRequest, Document, MemorySource, ViewMode};

    fn editor(bytes: &[u8]) -> Editor<MemorySource> {
        Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false)
    }

    #[test]
    fn hex_word_commands_record_the_alignment_and_replay_one_cell_at_a_time() {
        let source = b"_A\x04B\x04C";
        let mut writer = editor(source);
        writer.begin_recording().unwrap();
        let steps = [
            Command::Goto(FileOffset::new(2)),
            Command::BeginEdit,
            Command::WriteHexWord {
                odd: true,
                value: 0x0058,
            },
            Command::WriteHexWord {
                odd: true,
                value: 0x0059,
            },
            Command::RestoreHexWord {
                odd: true,
                previous: true,
            },
            Command::RestoreHexWord {
                odd: true,
                previous: false,
            },
            Command::WriteHexWord {
                odd: true,
                value: 0x005a,
            },
        ];
        for step in steps {
            writer.dispatch(step).unwrap();
        }
        let encoded = serde_json::to_vec(&writer.finish_recording().unwrap()).unwrap();
        let replay = CommandScript::decode(&encoded).unwrap().prepare().unwrap();
        assert_eq!(replay, steps);
        let mut reader = editor(source);
        for command in replay {
            reader.dispatch(command).unwrap();
        }
        for editor in [&mut writer, &mut reader] {
            let mut actual = [0; 6];
            assert_eq!(editor.cursor(), FileOffset::new(6));
            assert_eq!(editor.document().len(), 6);
            assert_eq!(
                editor
                    .document_mut()
                    .read_at(FileOffset::new(0), &mut actual)
                    .unwrap(),
                6
            );
            assert_eq!(&actual, b"_X\0B\x04Z");
        }
    }

    #[test]
    fn records_outer_commands_and_rejects_a_changed_input_before_replay() {
        let mut writer = editor(b"abcd");
        writer.begin_recording().unwrap();
        writer
            .dispatch(Command::GotoFileTarget(FileOffset::new(1)))
            .unwrap();
        writer.dispatch(Command::BeginEdit).unwrap();
        writer.dispatch(Command::WriteByte(0xfe)).unwrap();
        assert!(writer.dispatch(Command::Save).is_err());
        let original = writer.finish_recording().unwrap();
        let encoded = serde_json::to_vec(&original).unwrap();
        let script = CommandScript::decode(&encoded).unwrap();
        let commands = script.prepare().unwrap();
        assert_eq!(
            commands,
            [
                Command::GotoFileTarget(FileOffset::new(1)),
                Command::BeginEdit,
                Command::WriteByte(0xfe),
            ]
        );
        let mut stale = editor(b"abce");
        assert!(
            script
                .initial
                .as_ref()
                .unwrap()
                .validate(&mut stale, None, None)
                .is_err()
        );
        assert_eq!(stale.cursor(), FileOffset::new(0));
        assert!(!stale.document().is_dirty());
        let mut replay = editor(b"abcd");
        let initial = script
            .initial
            .as_ref()
            .unwrap()
            .validate(&mut replay, None, None)
            .unwrap();
        for command in initial {
            replay.dispatch(command).unwrap();
        }
        for command in commands {
            replay.dispatch(command).unwrap();
        }
        let mut observed = [0; 4];
        replay
            .document_mut()
            .read_at(FileOffset::new(0), &mut observed)
            .unwrap();
        assert_eq!(&observed, b"a\xfecd");
        assert_eq!(
            replay.document().generation(),
            writer.document().generation()
        );
    }

    #[test]
    fn a_playback_starts_where_its_policy_says_and_keeps_the_recording() {
        // MAC-05: a slot plays at the cursor, and a command-line replay keeps
        // the recorded start unless it is given a mode or an offset.
        let mut writer = editor(b"abcdefgh");
        writer.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        writer
            .dispatch(Command::GotoFileTarget(FileOffset::new(2)))
            .unwrap();
        writer.begin_recording().unwrap();
        writer
            .dispatch(Command::GotoFileTarget(FileOffset::new(3)))
            .unwrap();
        let script = writer.finish_recording().unwrap();
        let encoded = serde_json::to_vec(&script).unwrap();

        let mut target = editor(b"abcdefgh");
        let current = script
            .start_commands(&mut target, PlaybackStart::Current)
            .unwrap();
        assert!(current.is_empty());
        let recorded = script
            .start_commands(&mut target, PlaybackStart::default())
            .unwrap();
        let setup = recorded.len() - 2;
        assert_eq!(
            recorded[setup..],
            [
                Command::SetMode(ViewMode::Hex),
                Command::Goto(FileOffset::new(2))
            ]
        );
        let given = script
            .start_commands(
                &mut target,
                PlaybackStart::Recorded {
                    mode: Some(ViewMode::Text),
                    offset: Some(FileOffset::new(5)),
                },
            )
            .unwrap();
        assert_eq!(given[..setup], recorded[..setup]);
        assert_eq!(
            given[setup..],
            [
                Command::SetMode(ViewMode::Text),
                Command::Goto(FileOffset::new(5))
            ]
        );
        let outside = PlaybackStart::Recorded {
            mode: None,
            offset: Some(FileOffset::new(8)),
        };
        assert!(script.start_commands(&mut target, outside).is_err());
        assert_eq!(target.cursor(), FileOffset::new(0));

        // A given start still checks the file; the cursor start does not.
        let mut other = editor(b"abcdefgX");
        let moved = PlaybackStart::Recorded {
            mode: None,
            offset: Some(FileOffset::new(1)),
        };
        assert!(script.start_commands(&mut other, moved).is_err());
        assert!(
            script
                .start_commands(&mut other, PlaybackStart::Current)
                .unwrap()
                .is_empty()
        );
        // A slot plays in an edit too. The recorded start needs a clean view.
        target.dispatch(Command::BeginEdit).unwrap();
        target.dispatch(Command::WriteByte(0x20)).unwrap();
        assert!(
            script
                .start_commands(&mut target, PlaybackStart::Current)
                .unwrap()
                .is_empty()
        );
        assert!(
            script
                .start_commands(&mut target, PlaybackStart::default())
                .is_err()
        );
        target.dispatch(Command::DiscardEdit).unwrap();
        // The recording is the same whatever the start.
        assert_eq!(serde_json::to_vec(&script).unwrap(), encoded);

        // A script without a recorded start takes a given mode and offset.
        let bare = CommandScript::decode(br#"{"schema_version":1,"commands":[]}"#).unwrap();
        assert_eq!(
            bare.start_commands(
                &mut target,
                PlaybackStart::Recorded {
                    mode: Some(ViewMode::Code),
                    offset: Some(FileOffset::new(1)),
                },
            )
            .unwrap(),
            [
                Command::SetMode(ViewMode::Code),
                Command::Goto(FileOffset::new(1))
            ]
        );
        assert!(
            bare.start_commands(&mut target, PlaybackStart::default())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn validates_optional_script_names_without_changing_commands() {
        let unnamed = br#"{"schema_version":1,"commands":[]}"#;
        let mut script = CommandScript::decode(unnamed).unwrap();
        assert_eq!(script.name(), None);
        script.rename("  Example patch  ").unwrap();
        assert!(script.rename("bad\nname").is_err());
        assert!(script.rename(&"é".repeat(65)).is_err());
        assert_eq!(script.name(), Some("Example patch"));
        let mut decoded = CommandScript::decode(&serde_json::to_vec(&script).unwrap()).unwrap();
        assert_eq!(decoded.name(), script.name());
        assert!(decoded.prepare().unwrap().is_empty());
        decoded.rename("").unwrap();
        assert_eq!(serde_json::to_vec(&decoded).unwrap(), unnamed);

        let invalid = br#"{"schema_version":1,"name":"bad\u001b","commands":[]}"#;
        assert!(CommandScript::decode(invalid).unwrap().prepare().is_err());
    }

    #[test]
    fn records_and_validates_the_complete_portable_initial_context() {
        let mut writer = editor(b"abcd");
        for command in [
            Command::SetRawBase(VirtualAddress::new(0x1000)),
            Command::SetDecodeMode(Some(DecodeMode::Arm)),
            Command::SetArmRevision(Some(ArmRevision::V6T2)),
            // A signature outside the picker survives the recording.
            Command::SetCpuProfile(Some("amd-f17-m31-s0".parse().unwrap())),
            Command::SetEndian(Some(Endian::Big)),
            Command::SetDisplayBase(DisplayBaseRequest::Subtract(0x10)),
            Command::SetMode(ViewMode::Code),
            Command::Goto(FileOffset::new(2)),
        ] {
            writer.dispatch(command).unwrap();
        }
        writer.begin_recording().unwrap();
        writer.dispatch(Command::Move(1)).unwrap();
        let script = writer.finish_recording().unwrap();
        let encoded = serde_json::to_vec(&script).unwrap();
        let script = CommandScript::decode(&encoded).unwrap();

        let mut replay = editor(b"abcd");
        let initial = script
            .initial
            .as_ref()
            .unwrap()
            .validate(&mut replay, None, None)
            .unwrap();
        assert_eq!(
            initial.iter().map(Command::id).collect::<Vec<_>>(),
            [
                "analysis.set-raw-base",
                "analysis.set-architecture",
                "analysis.set-arm-revision",
                "analysis.set-cpu-profile",
                "analysis.set-endian",
                "view.set-display-base",
                "view.set-mode",
                "navigate.goto",
            ]
        );
        for command in initial {
            replay.dispatch(command).unwrap();
        }
        replay.refresh_analysis();
        assert_eq!(replay.mode(), ViewMode::Code);
        assert_eq!(replay.cursor(), FileOffset::new(2));
        assert_eq!(replay.decode_mode_override(), Some(DecodeMode::Arm));
        assert_eq!(replay.arm_revision_override(), Some(ArmRevision::V6T2));
        assert_eq!(
            replay.cpu_profile_override().map(|cpu| cpu.to_string()),
            Some("amd-830f10".to_owned())
        );
        assert!(String::from_utf8_lossy(&encoded).contains(r#""profile":"amd-830f10""#));
        assert_eq!(replay.decode_context().cpu, None);
        assert_eq!(replay.endian_override(), Some(Endian::Big));
        assert_eq!(replay.decode_context().base, VirtualAddress::new(0x1000));
        assert!(replay.decode_context().raw);
        assert_eq!(replay.display_base().delta(), -0x10);
        for command in script.prepare().unwrap() {
            replay.dispatch(command).unwrap();
        }
        assert_eq!(replay.cursor(), FileOffset::new(3));
    }

    #[test]
    fn rejects_mutating_commands_in_the_initial_context_before_dispatch() {
        let mut writer = editor(b"abcd");
        writer.begin_recording().unwrap();
        writer.dispatch(Command::Move(1)).unwrap();
        let mut value = serde_json::to_value(writer.finish_recording().unwrap()).unwrap();
        value["initial"]["setup"] = serde_json::json!([{"id":"edit.begin"}]);
        let script = CommandScript::decode(&serde_json::to_vec(&value).unwrap()).unwrap();
        let mut replay = editor(b"abcd");
        let error = script
            .initial
            .as_ref()
            .unwrap()
            .validate(&mut replay, None, None)
            .unwrap_err();
        assert!(error.contains("edit.begin") && error.contains("not a setup command"));
        assert_eq!(replay.cursor(), FileOffset::new(0));
        assert!(!replay.is_editing());
        assert!(!replay.document().is_dirty());
    }

    #[test]
    fn refuses_transient_decoder_state_at_recording_start() {
        let mut writer = editor(b"abcd");
        writer.refresh_analysis();
        writer.analysis.symbol_mode = Some(DecodeMode::Thumb);
        assert!(writer.begin_recording().unwrap_err().contains("transient"));
        assert!(!writer.is_recording());

        writer.analysis.symbol_mode = None;
        writer.analysis.interpretation.dos_code_segment = Some((0x1234, 1));
        assert!(writer.begin_recording().unwrap_err().contains("DOS branch"));
        assert!(!writer.is_recording());
    }

    #[test]
    fn a_marked_block_and_insert_mode_belong_to_the_recorded_start() {
        // #1478: such a recording played at offset 0 of any file.
        let block = FileRange {
            offset: FileOffset::new(4),
            len: 4,
        };
        for insert in [false, true] {
            let mut writer = editor(b"0123456789abcdef");
            writer.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
            writer.dispatch(Command::SelectFileBlock(block)).unwrap();
            if insert {
                writer.dispatch(Command::ToggleInsert).unwrap();
            }
            writer.dispatch(Command::Goto(FileOffset::new(9))).unwrap();
            writer.begin_recording().unwrap();
            writer.dispatch(Command::BeginEdit).unwrap();
            writer.dispatch(Command::WriteByte(b'!')).unwrap();
            let script = writer.finish_recording().unwrap();
            assert_eq!(script.slot_only, None);
            let encoded = serde_json::to_vec(&script).unwrap();
            let script = CommandScript::decode(&encoded).unwrap();

            let mut other = editor(b"another file");
            let error = script
                .start_commands(&mut other, PlaybackStart::default())
                .unwrap_err();
            assert!(error.contains("does not match"), "{error}");

            let mut reader = editor(b"0123456789abcdef");
            let start = script
                .start_commands(&mut reader, PlaybackStart::default())
                .unwrap();
            for command in start.into_iter().chain(script.prepare().unwrap()) {
                reader.dispatch(command).unwrap();
            }
            let marked = reader.block_selection().map(|block| block.range);
            assert_eq!(marked, writer.block_selection().map(|block| block.range));
            assert_eq!(reader.is_inserting(), insert);
            assert_eq!(reader.cursor(), writer.cursor());
            let mut bytes = [0; 17];
            let count = reader
                .document_mut()
                .read_at(FileOffset::new(0), &mut bytes)
                .unwrap();
            let expected: &[u8] = if insert {
                b"012345678!9abcdef"
            } else {
                b"012345678!abcdef"
            };
            assert_eq!(&bytes[..count], expected);
        }
    }

    #[test]
    fn a_recording_inside_an_edit_or_a_mark_plays_only_from_a_slot() {
        for (start, reason) in [
            (Command::BeginEdit, "started in an edit"),
            (Command::ToggleBlock, "while a block was being marked"),
        ] {
            let mut writer = editor(b"0123456789abcdef");
            writer.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
            writer.dispatch(start).unwrap();
            writer.begin_recording().unwrap();
            writer.dispatch(Command::Move(1)).unwrap();
            let script = writer.finish_recording().unwrap();
            assert!(script.initial.is_none() && script.slot_only.is_some());
            let encoded = serde_json::to_vec(&script).unwrap();
            let script = CommandScript::decode(&encoded).unwrap();
            let mut reader = editor(b"0123456789abcdef");
            for start in [
                PlaybackStart::default(),
                PlaybackStart::Recorded {
                    mode: Some(ViewMode::Hex),
                    offset: Some(FileOffset::new(2)),
                },
            ] {
                let error = script.start_commands(&mut reader, start).unwrap_err();
                assert!(error.contains(reason), "{error}");
            }
            let slot = script.start_commands(&mut reader, PlaybackStart::Current);
            assert_eq!(slot.unwrap(), []);
        }
    }

    #[test]
    fn identifies_legacy_hiew_files_before_json_decoding() {
        assert_eq!(
            CommandScript::decode(b"HiewMacro\0").unwrap_err(),
            "This is a legacy HIEW macro. Use a portable hiewbie JSON recording."
        );
    }

    #[test]
    fn bounds_the_recording_and_keeps_a_canceled_fill_out() {
        let mut writer = editor(b"abcd");
        writer.begin_recording().unwrap();
        writer.dispatch(Command::SelectWholeBlock).unwrap();
        writer
            .dispatch(Command::FillBlock(BlockPattern::new(b"Z").unwrap()))
            .unwrap();
        writer.cancel_block_fill();
        let script = writer.finish_recording().unwrap();
        assert_eq!(script.prepare().unwrap(), [Command::SelectWholeBlock]);

        let mut writer = editor(b"abcd");
        writer.begin_recording().unwrap();
        for _ in 0..=MAX_STEPS {
            writer.dispatch(Command::Move(1)).unwrap();
        }
        assert_eq!(
            writer.finish_recording().unwrap_err(),
            "The recording exceeds 256 commands"
        );
    }
}
