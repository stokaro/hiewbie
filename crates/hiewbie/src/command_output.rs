//! Headless presentation of the same commands used by the interactive editor.

use std::io::{self, Write};
use std::path::Path;

use hiewbie::file::FileSource;
use hiewbie_core::{
    COMMAND_SCHEMA_VERSION, COMMANDS, Command, CommandExample, CommandInfo, CommandScript,
    Document, Editor, Effect, FileOffset, MAX_READ_BYTES, MAX_SCRIPT_BYTES, PlaybackStart,
    ReferenceList, ReferenceListProgress, ScriptPlayback, ScriptStep, TextEntry, command_example,
};
use serde::Serialize;

#[derive(Serialize)]
struct Catalog {
    schema_version: u32,
    commands: Vec<CatalogEntry>,
}

#[derive(Serialize)]
struct CatalogEntry {
    #[serde(flatten)]
    info: &'static CommandInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    example: Option<&'static CommandExample>,
}

pub(super) fn write_catalog(json: bool, output: &mut impl Write) -> io::Result<()> {
    if json {
        serde_json::to_writer_pretty(
            &mut *output,
            &Catalog {
                schema_version: COMMAND_SCHEMA_VERSION,
                commands: COMMANDS
                    .iter()
                    .map(|info| CatalogEntry {
                        info,
                        example: command_example(info.id),
                    })
                    .collect(),
            },
        )
        .map_err(io::Error::other)?;
        return writeln!(output);
    }
    writeln!(
        output,
        "hiewbie semantic commands (schema {COMMAND_SCHEMA_VERSION})\n"
    )?;
    for command in COMMANDS {
        writeln!(
            output,
            "{}  {}. {}",
            command.id, command.name, command.description
        )?;
        for argument in command.arguments {
            let optional = if argument.required { "" } else { " (optional)" };
            write!(output, "  {} {}{optional}", argument.name, argument.kind)?;
            if !argument.choices.is_empty() {
                write!(output, " [{}]", argument.choices.join(", "))?;
            }
            writeln!(output)?;
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct ReferenceReport<'a> {
    page: u64,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    incomplete_reason: Option<&'a str>,
    scope: &'static str,
    start: String,
    length: String,
    target: String,
    domain: &'static str,
    profile: String,
    source_profiles: Vec<String>,
    decoder_backend: &'static str,
    endian: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    cpu: Option<String>,
    arm_revision: Option<String>,
    hiew_x86: bool,
    bytewise: bool,
    instruction_starts: &'static str,
    classes: &'static str,
    scan_position: String,
    rows: Vec<ReferenceRow<'a>>,
}

#[derive(Serialize)]
struct ReferenceRow<'a> {
    offset: String,
    kind: String,
    bytes: &'a [u8],
    record: Option<String>,
    instruction_mode: Option<String>,
}

impl<'a> ReferenceReport<'a> {
    fn new(list: &'a ReferenceList) -> Self {
        use hiewbie_core::formats::Endian;
        use hiewbie_core::{ReferenceDomain, ReferenceScope};

        let query = list.query();
        Self {
            page: list.page(),
            state: match list.progress() {
                ReferenceListProgress::Scanning => "scanning",
                ReferenceListProgress::More => "more",
                ReferenceListProgress::Complete => "complete",
                ReferenceListProgress::Incomplete => "incomplete",
            },
            incomplete_reason: list.incomplete_reason(),
            scope: match query.scope {
                ReferenceScope::Image if query.domain == ReferenceDomain::Raw => "file",
                ReferenceScope::Image => "image",
                ReferenceScope::Selection => "selection",
                ReferenceScope::Region => "region",
            },
            start: query.range.offset.get().to_string(),
            length: query.range.len.to_string(),
            target: query.destination.get().to_string(),
            domain: match query.domain {
                ReferenceDomain::Raw => "raw",
                ReferenceDomain::Preferred => "preferred",
                ReferenceDomain::Object => "object_file",
                ReferenceDomain::Dos => "dos",
                ReferenceDomain::Com => "com",
                ReferenceDomain::Ne => "ne",
                ReferenceDomain::NetWareCode => "netware_code",
                ReferenceDomain::NetWareFile => "netware_file",
            },
            profile: query.mode.to_string(),
            source_profiles: query
                .source_modes()
                .iter()
                .map(ToString::to_string)
                .collect(),
            decoder_backend: query.mode.backend(),
            endian: match query.endian {
                Endian::Little => "little",
                Endian::Big => "big",
            },
            cpu: query.cpu.map(|cpu| cpu.to_string()),
            arm_revision: query.arm_revision.map(|revision| revision.to_string()),
            hiew_x86: query.hiew_x86,
            bytewise: query.bytewise,
            instruction_starts: query.instruction_starts(),
            classes: query.classes(),
            scan_position: list.position().get().to_string(),
            rows: list
                .hits()
                .iter()
                .map(|hit| ReferenceRow {
                    offset: hit.source.offset.get().to_string(),
                    kind: hit.kind.to_string(),
                    bytes: hit.bytes(),
                    record: hit
                        .kind
                        .relocation_record()
                        .map(|record| record.offset.get().to_string()),
                    instruction_mode: hit.instruction_mode.map(|mode| mode.to_string()),
                })
                .collect(),
        }
    }
}

#[derive(Serialize)]
struct ReplayReport<'a> {
    schema_version: u32,
    commands_run: usize,
    mode: String,
    cursor: String,
    length: String,
    generation: String,
    editing: bool,
    dirty: bool,
    bytes: Option<Vec<u8>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    references: Option<ReferenceReport<'a>>,
}

pub(super) fn read_script(path: &Path) -> Result<CommandScript, String> {
    let file =
        FileSource::open(path).map_err(|error| format!("cannot open command script: {error}"))?;
    let mut document = Document::new(file);
    let length = usize::try_from(document.len())
        .ok()
        .filter(|length| *length <= MAX_SCRIPT_BYTES)
        .ok_or("command script exceeds 512 KiB")?;
    let mut input = vec![0; length];
    for (index, chunk) in input.chunks_mut(MAX_READ_BYTES).enumerate() {
        let offset = FileOffset::new((index * MAX_READ_BYTES) as u64);
        let count = document
            .read_at(offset, chunk)
            .map_err(|error| format!("cannot read command script: {error}"))?;
        if count != chunk.len() {
            return Err("command script ended early".into());
        }
    }
    CommandScript::decode(&input)
}

pub(super) fn replay(
    script_path: &Path,
    source_path: &Path,
    start: PlaybackStart,
    output: &mut impl Write,
) -> Result<(), String> {
    replay_editor(script_path, source_path, start, output).map(drop)
}

/// What a jump past the end of the file does in a script.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum JumpPastEnd {
    /// Go to the last byte, as the editor does.
    Clamp,
    /// Stop. The next edit would change a byte that the script does not mean.
    Refuse,
}

/// Run the prepared commands of a script on a file, in memory.
pub(super) fn run_script(
    script: &CommandScript,
    commands: Vec<Command>,
    source: FileSource,
    start: PlaybackStart,
    past_end: JumpPastEnd,
) -> Result<(Editor<FileSource>, ScriptPlayback), String> {
    let mut editor = Editor::new(Document::new(source), script.read_only);
    if script.initial.is_some() {
        editor = editor.with_hiew_x86_decode();
    }
    for command in script.start_commands(&mut editor, start)? {
        editor
            .dispatch(command)
            .map_err(|error| error.to_string())?;
    }
    let mut playback = ScriptPlayback::new(commands);
    let mut text_entry = TextEntry::default();
    loop {
        let command = match playback.step(&mut editor)? {
            ScriptStep::Advance(command) => command,
            ScriptStep::Pending => continue,
            ScriptStep::Finished => break,
        };
        if past_end == JumpPastEnd::Refuse
            && let Command::Goto(offset) = command
            && offset.get() > editor.document().len()
        {
            return Err(playback.error("the offset is after the end of the file"));
        }
        let before = (editor.mode(), editor.cursor());
        let effect = match command {
            Command::TransferBlock {
                transfer,
                placement,
            } => editor
                .start_block_transfer(transfer, placement)
                .map(|()| Effect::None),
            _ => editor.dispatch(command),
        }
        .map_err(|error| playback.error(error))?;
        text_entry
            .follow(
                &mut editor,
                before,
                command,
                crate::terminal::text_row_start,
            )
            .map_err(|error| playback.error(error))?;
        if let Effect::MoveTextRows(rows) = effect {
            crate::terminal::move_text_rows(&mut editor, rows)
                .map_err(|error| playback.error(error))?;
            continue;
        }
        if !matches!(
            effect,
            Effect::None
                | Effect::RestoreBookmark(_)
                | Effect::RestoreNavigation(_)
                | Effect::PositionViewport(_)
                | Effect::OpenReferenceList
        ) {
            return Err(playback.error("requires a frontend effect"));
        }
    }
    Ok((editor, playback))
}

/// Replay a script from its recorded start, or from the mode and offset
/// that `start` gives instead.
pub(super) fn replay_editor(
    script_path: &Path,
    source_path: &Path,
    start: PlaybackStart,
    output: &mut impl Write,
) -> Result<Editor<FileSource>, String> {
    let script = read_script(script_path)?;
    let commands = script.prepare()?;
    let source = FileSource::open(source_path)
        .map_err(|error| format!("cannot open input document: {error}"))?;
    let (mut editor, playback) = run_script(&script, commands, source, start, JumpPastEnd::Clamp)?;
    let bytes = if let Some(inspect) = script.inspect {
        let mut bytes = vec![0; inspect.length];
        let count = editor
            .document_mut()
            .read_at(FileOffset::new(inspect.offset), &mut bytes)
            .map_err(|error| format!("cannot inspect logical bytes: {error}"))?;
        bytes.truncate(count);
        Some(bytes)
    } else {
        None
    };
    let report = ReplayReport {
        schema_version: COMMAND_SCHEMA_VERSION,
        commands_run: playback.executed(),
        mode: editor.mode().to_string(),
        cursor: editor.cursor().get().to_string(),
        length: editor.document().len().to_string(),
        generation: editor.document().generation().to_string(),
        editing: editor.is_editing(),
        dirty: editor.document().is_dirty(),
        bytes,
        references: editor.reference_list().map(ReferenceReport::new),
    };
    serde_json::to_writer_pretty(&mut *output, &report).map_err(|error| error.to_string())?;
    writeln!(output).map_err(|error| error.to_string())?;
    Ok(editor)
}
