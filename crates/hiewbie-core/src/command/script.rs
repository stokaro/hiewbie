//! Bounded command sequences and the initial state of a recording.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    ByteSource, COMMAND_SCHEMA_VERSION, Command, CommandExecution, CommandRequest, Editor,
    FileOffset, ViewMode, command_info,
};

pub const MAX_SCRIPT_BYTES: usize = 512 * 1024;
const MAX_STEPS: usize = 256;
const MAX_INSPECT_BYTES: usize = 4096;
const SAMPLE_BYTES: usize = 64;

/// Shared on-disk representation for a saved recording and headless replay.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandScript {
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub read_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial: Option<InitialState>,
    pub commands: Vec<CommandRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspect: Option<ScriptInspection>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptInspection {
    pub offset: u64,
    pub length: usize,
}

/// The recorded cursor, view and a bounded fingerprint of the source.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitialState {
    length: String,
    offset: String,
    mode: CommandRequest,
    fingerprint: [u8; 32],
}

impl InitialState {
    fn capture<S: ByteSource>(editor: &mut Editor<S>) -> Result<Self, String> {
        let length = editor.document().len();
        let offset = editor.cursor();
        let mode = Command::SetMode(editor.mode())
            .request()
            .ok_or("The initial view has no command schema")?;
        Ok(Self {
            length: length.to_string(),
            offset: offset.get().to_string(),
            fingerprint: fingerprint(editor, length, offset.get())?,
            mode,
        })
    }

    /// Validate the target without moving its cursor or applying any command.
    pub fn validate<S: ByteSource>(
        &self,
        editor: &mut Editor<S>,
    ) -> Result<(ViewMode, FileOffset), String> {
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
        if editor.is_editing()
            || editor.document().is_dirty()
            || editor.block_selection().is_some()
            || editor.is_inserting()
        {
            return Err("Finish the current edit before replaying the recording".into());
        }
        if length != editor.document().len()
            || offset >= length.max(1)
            || self.fingerprint != fingerprint(editor, length, offset)?
        {
            return Err(
                "The input does not match the recorded file length and sampled bytes".into(),
            );
        }
        Ok((mode, FileOffset::new(offset)))
    }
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
        }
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
                editor.step_search(64 * 1024).map(|_| ())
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
        if self.is_editing()
            || self.document().is_dirty()
            || self.block_selection().is_some()
            || self.is_inserting()
            || self.is_searching()
            || self.block_fill_position().is_some()
            || self.block_transfer_position().is_some()
        {
            return Err("Start recording in a clean view without a marked block".into());
        }
        self.recording = Some(Recording {
            script: CommandScript {
                schema_version: COMMAND_SCHEMA_VERSION,
                name: None,
                read_only: self.is_read_only(),
                initial: Some(InitialState::capture(self)?),
                commands: Vec::new(),
                inspect: None,
            },
            interrupted: None,
        });
        Ok(())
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
    use crate::{BlockPattern, Document, MemorySource};

    fn editor(bytes: &[u8]) -> Editor<MemorySource> {
        Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false)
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
                .validate(&mut stale)
                .is_err()
        );
        assert_eq!(stale.cursor(), FileOffset::new(0));
        assert!(!stale.document().is_dirty());
        let mut replay = editor(b"abcd");
        script
            .initial
            .as_ref()
            .unwrap()
            .validate(&mut replay)
            .unwrap();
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
