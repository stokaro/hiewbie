//! Headless presentation of the same commands used by the interactive editor.

use std::io::{self, Write};
use std::path::Path;

use hiewbie::file::FileSource;
use hiewbie_core::{
    COMMAND_SCHEMA_VERSION, COMMANDS, Command, CommandInfo, CommandScript, Document, Editor,
    Effect, FileOffset, MAX_READ_BYTES, MAX_SCRIPT_BYTES,
};
use serde::Serialize;

const BACKGROUND_STEP_BYTES: usize = 64 * 1024;
const MAX_BACKGROUND_STEPS: usize = 256;

#[derive(Serialize)]
struct Catalog {
    schema_version: u32,
    commands: &'static [CommandInfo],
}

pub(super) fn write_catalog(json: bool, output: &mut impl Write) -> io::Result<()> {
    if json {
        serde_json::to_writer_pretty(
            &mut *output,
            &Catalog {
                schema_version: COMMAND_SCHEMA_VERSION,
                commands: COMMANDS,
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
        writeln!(output, "{}  {}", command.id, command.description)?;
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
struct ReplayReport {
    schema_version: u32,
    commands_run: usize,
    mode: String,
    cursor: String,
    length: String,
    generation: String,
    editing: bool,
    dirty: bool,
    bytes: Option<Vec<u8>>,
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

fn advance_background(
    editor: &mut Editor<FileSource>,
    remaining: &mut usize,
) -> Result<(), String> {
    while editor.is_searching()
        || editor.block_fill_position().is_some()
        || editor.block_transfer_position().is_some()
    {
        *remaining = remaining
            .checked_sub(1)
            .ok_or("command script background limit exceeded")?;
        let progress = if editor.is_searching() {
            editor.step_search(BACKGROUND_STEP_BYTES).map(|_| ())
        } else if editor.block_fill_position().is_some() {
            editor.advance_block_fill().map(|_| ())
        } else {
            editor.advance_block_transfer().map(|_| ())
        };
        progress.map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub(super) fn replay(
    script_path: &Path,
    source_path: &Path,
    output: &mut impl Write,
) -> Result<(), String> {
    let script = read_script(script_path)?;
    let commands = script.prepare()?;

    let source = FileSource::open(source_path)
        .map_err(|error| format!("cannot open input document: {error}"))?;
    let mut editor = Editor::new(Document::new(source), script.read_only);
    if let Some(initial) = &script.initial {
        editor = editor.with_hiew_x86_decode();
        let (mode, offset) = initial.validate(&mut editor)?;
        for command in [
            hiewbie_core::Command::SetMode(mode),
            hiewbie_core::Command::Goto(offset),
        ] {
            editor
                .dispatch(command)
                .map_err(|error| error.to_string())?;
        }
    }
    let mut remaining = MAX_BACKGROUND_STEPS;
    for (index, &command) in commands.iter().enumerate() {
        let at = index + 1;
        let effect = match command {
            Command::TransferBlock {
                transfer,
                placement,
            } => editor
                .start_block_transfer(transfer, placement)
                .map(|()| Effect::None),
            _ => editor.dispatch(command),
        };
        match effect {
            Ok(
                Effect::None
                | Effect::RestoreBookmark(_)
                | Effect::RestoreNavigation(_)
                | Effect::PositionViewport(_),
            ) => {}
            Ok(_) => {
                return Err(format!(
                    "command {at} ({}): requires a frontend effect",
                    command.id()
                ));
            }
            Err(error) => return Err(format!("command {at} ({}): {error}", command.id())),
        }
        advance_background(&mut editor, &mut remaining)
            .map_err(|error| format!("command {at} ({}): {error}", command.id()))?;
    }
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
        commands_run: commands.len(),
        mode: editor.mode().to_string(),
        cursor: editor.cursor().get().to_string(),
        length: editor.document().len().to_string(),
        generation: editor.document().generation().to_string(),
        editing: editor.is_editing(),
        dirty: editor.document().is_dirty(),
        bytes,
    };
    serde_json::to_writer_pretty(&mut *output, &report).map_err(|error| error.to_string())?;
    writeln!(output).map_err(|error| error.to_string())
}
