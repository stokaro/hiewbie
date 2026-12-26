//! The interrupted-save commands: `--recovery`, `--recover-copy`,
//! `--restore-original` and `--clear-recovery`.

use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::path::Path;

use hiewbie::file::{
    InPlaceReport, OriginalPlace, RangeState, Recovery, RecoveryState, ReservedOriginal, SaveError,
};

use crate::{RecoveryAction, terminal};

const NEXT: &str =
    "Use --recover-copy OUTPUT to save the bytes or --clear-recovery to discard the record.";
const RESTORE_FIRST: &str = "Use --restore-original to move it back, then --recover-copy OUTPUT to save the bytes or --clear-recovery to discard the record.";
const TAKE_BACK_FIRST: &str = "Use --restore-original to put the original bytes back or --recover-copy OUTPUT to save the new file. --clear-recovery works after the original bytes are back.";
const DISCARD: &str = "Use --clear-recovery to discard the record.";
/// A record can have thousands of ranges.
const MAX_LISTED_RANGES: usize = 64;
/// A longer answer than this is not a yes.
const MAX_ANSWER_BYTES: u64 = 64;

fn shown(path: &Path) -> String {
    terminal::escaped_text(&path.to_string_lossy())
}

/// The reserved original, if `source` is empty because an interrupted
/// fallback save moved it aside. Any problem reading the record means no.
pub(crate) fn restorable_original(source: &Path) -> Option<ReservedOriginal> {
    Recovery::open(source)
        .ok()?
        .reserved_original()
        .ok()
        .flatten()
        .filter(|original| original.place == OriginalPlace::Reserved)
}

pub(crate) fn run(action: RecoveryAction, source: &Path) -> Result<(), String> {
    let run = || -> Result<(), SaveError> {
        let recovery = Recovery::open(source)?;
        let mut output = io::stdout().lock();
        let (original, staged) = recovery.lengths();
        let in_place = recovery.in_place_report()?;
        let write_state = |output: &mut io::StdoutLock<'_>, state| match &in_place {
            Some(report) => write_in_place(output, state, report, original),
            None => write_state(output, state, original, staged),
        };
        match action {
            RecoveryAction::Inspect => {
                let state = recovery.state()?;
                write_state(&mut output, state)?;
                if in_place.is_some() && state == RecoveryState::SourceChanged {
                    writeln!(output, "{DISCARD}")?;
                } else {
                    inspect_reservation(&mut output, &recovery, state, source)?;
                }
            }
            RecoveryAction::Copy(ref destination) => {
                let state = recovery.copy(destination)?;
                write_state(&mut output, state)?;
                writeln!(output, "Recovery copy published.")?;
            }
            RecoveryAction::Restore => {
                recovery.restore_original()?;
                let done = if in_place.is_some() {
                    "The original bytes are back in"
                } else {
                    "The original file is back at"
                };
                writeln!(output, "{done} {}.", shown(source))?;
                writeln!(output, "Use --recovery to review the interrupted save.")?;
            }
            RecoveryAction::Clear => {
                // Clear removes the reservation, so describe it first.
                let reserved = recovery.reserved_original()?;
                let state = recovery.clear()?;
                write_state(&mut output, state)?;
                writeln!(output, "Recovery record cleared.")?;
                match reserved {
                    Some(reserved) if state == RecoveryState::Committed => writeln!(
                        output,
                        "The previous file in {} was removed, as the completed save would have done.",
                        shown(&reserved.path)
                    )?,
                    Some(reserved) if reserved.place == OriginalPlace::ReservedPathInUse => {
                        writeln!(
                            output,
                            "The original file stays in {}.",
                            shown(&reserved.path)
                        )?;
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    };
    run().map_err(|error| {
        format!(
            "recovery unavailable: {}",
            terminal::escaped_text(&error.to_string())
        )
    })
}

fn write_state(
    output: &mut impl Write,
    state: RecoveryState,
    original: u64,
    staged: u64,
) -> io::Result<()> {
    match state {
        RecoveryState::Prepared => writeln!(
            output,
            "Original revision verified. Replacement had not reached the source path."
        )?,
        RecoveryState::Committed => writeln!(
            output,
            "Replacement verified at the source path. Written range [0, {staged})."
        )?,
        RecoveryState::SourceChanged => writeln!(
            output,
            "Source path changed or became unavailable. Its replacement state is uncertain."
        )?,
        RecoveryState::CheckpointReady => writeln!(
            output,
            "The saved edit checkpoint can reconstruct the intended file. Replacement had not started."
        )?,
        RecoveryState::CheckpointSourceChanged => writeln!(
            output,
            "The source revision changed. The checkpoint holds verified edit bytes, but a complete recovery copy requires the original revision."
        )?,
        RecoveryState::PartlyWritten => writeln!(
            output,
            "The save stopped while it wrote the changed bytes into the file. The record holds the original and the new bytes."
        )?,
    }
    if state == RecoveryState::CheckpointSourceChanged {
        writeln!(
            output,
            "Original length {original}. Planned target length {staged}."
        )
    } else {
        writeln!(
            output,
            "Original length {original}. Verified recovery bytes [0, {staged})."
        )
    }
}

/// Report an in-place save. Only the bytes of its ranges are compared.
fn write_in_place(
    output: &mut impl Write,
    state: RecoveryState,
    report: &InPlaceReport,
    length: u64,
) -> io::Result<()> {
    let Some(ranges) = &report.ranges else {
        return writeln!(
            output,
            "The path names another file, or the length is no longer {length}. The state of the save is unknown."
        );
    };
    let summary = match state {
        RecoveryState::Prepared => "The save wrote nothing. The file has the original bytes.",
        RecoveryState::Committed => "The save wrote all changed bytes into the file.",
        RecoveryState::PartlyWritten => {
            "The save stopped while it wrote the changed bytes into the file. The record holds the original and the new bytes."
        }
        _ => "Another program changed bytes that the save had to write.",
    };
    writeln!(output, "{summary}")?;
    for &(start, end, state) in ranges.iter().take(MAX_LISTED_RANGES) {
        let state = match state {
            RangeState::Original => "original bytes",
            RangeState::New => "new bytes",
            RangeState::Mixed => "partly original and partly new bytes",
            RangeState::Foreign => "changed by another program",
        };
        writeln!(output, "  [{start}, {end}): {state}")?;
    }
    if let Some(more) = ranges.len().checked_sub(MAX_LISTED_RANGES + 1) {
        writeln!(output, "  and {} more", more + 1)?;
    }
    if report.original_revision {
        writeln!(output, "The complete file is the original revision.")
    } else {
        writeln!(
            output,
            "The other bytes of the file were not compared. Another program can have changed them."
        )
    }
}

/// Report what an interrupted fallback publication left, and offer to move
/// a reserved original back to its empty path.
fn inspect_reservation(
    output: &mut impl Write,
    recovery: &Recovery,
    state: RecoveryState,
    source: &Path,
) -> Result<(), SaveError> {
    if state == RecoveryState::CheckpointSourceChanged {
        writeln!(output, "{DISCARD}")?;
        return Ok(());
    }
    if state == RecoveryState::PartlyWritten {
        if confirm(output, "Put the original bytes back into", source)? {
            recovery.restore_original()?;
            writeln!(output, "The original bytes are back in {}.", shown(source))?;
            writeln!(output, "{NEXT}")?;
        } else {
            writeln!(output, "{TAKE_BACK_FIRST}")?;
        }
        return Ok(());
    }
    let reserved = match recovery.reserved_original() {
        Ok(Some(reserved)) => reserved,
        Ok(None) => {
            writeln!(output, "{NEXT}")?;
            return Ok(());
        }
        Err(error) => {
            writeln!(
                output,
                "The reservation of the interrupted save needs inspection: {}",
                terminal::escaped_text(&error.to_string())
            )?;
            return Ok(());
        }
    };
    let path = shown(&reserved.path);
    match reserved.place {
        OriginalPlace::Reserved => {
            writeln!(
                output,
                "The source path is empty. The original file is in {path}."
            )?;
            if confirm(output, "Move it back to", source)? {
                recovery.restore_original()?;
                writeln!(output, "The original file is back at {}.", shown(source))?;
                writeln!(output, "{NEXT}")?;
            } else {
                writeln!(output, "{RESTORE_FIRST}")?;
            }
        }
        OriginalPlace::ReservedPathInUse if state == RecoveryState::Committed => {
            writeln!(
                output,
                "The previous file is still in {path}. Clearing the record removes it, as the completed save would have done."
            )?;
            writeln!(output, "{NEXT}")?;
        }
        OriginalPlace::ReservedPathInUse => {
            writeln!(
                output,
                "The original file is in {path}. Another file uses the source path, so it stays there."
            )?;
            writeln!(output, "{NEXT}")?;
        }
        OriginalPlace::Restored => {
            writeln!(
                output,
                "The original file is back at the source path. A second name for it remains in {path}."
            )?;
            writeln!(output, "{NEXT}")?;
        }
    }
    Ok(())
}

/// Ask on a terminal. Without one, the answer is no and the report names
/// the command that does it.
fn confirm(output: &mut impl Write, question: &str, source: &Path) -> io::Result<bool> {
    let input = io::stdin();
    if !input.is_terminal() || !io::stdout().is_terminal() {
        return Ok(false);
    }
    write!(output, "{question} {}? (Y/N) ", shown(source))?;
    output.flush()?;
    let mut answer = String::new();
    match input.lock().take(MAX_ANSWER_BYTES).read_line(&mut answer) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::InvalidData => return Ok(false),
        Err(error) => return Err(error),
    }
    Ok(matches!(answer.trim(), "y" | "Y" | "yes" | "Yes" | "YES"))
}
