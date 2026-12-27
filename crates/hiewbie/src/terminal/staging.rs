//! Poll terminal input while a scoped worker prepares a private file.

use std::io;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use hiewbie::file::{
    BlockExport, BlockImport, ExportProgress, FileSource, PatchExport, PatchImport, SaveError,
    SaveJob,
};
use hiewbie_core::Editor;
use hiewbie_core::encoding::DecoderIndexPosition;
use hiewbie_core::patch::{PatchProgress, PatchStage};
use ratatui::crossterm::event::{Event, KeyCode, KeyEventKind};

use super::is_control_char;
use super::print::ViewPrinter;
use super::save::file_write_with_events;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Progress {
    Checkpoint(u64, u64),
    Save(u64, u64),
    Block(u64, u64),
    BlockIndex(DecoderIndexPosition),
    Patch(Option<PatchStage>, u128, u128),
    PatchCheck(u128, u128),
    Import(u64, u64),
}

pub(super) enum Job<'a> {
    Save(&'a mut SaveJob),
    Block(&'a mut BlockExport, ViewPrinter<'a>),
    Patch(&'a mut PatchExport),
    PatchCheck(&'a mut PatchImport),
    Import(&'a mut BlockImport),
}

impl Job<'_> {
    pub(super) fn progress(&self) -> Progress {
        match self {
            Self::Save(job) => match job.checkpoint_progress() {
                Some((copied, total)) => Progress::Checkpoint(copied, total),
                None => {
                    let (copied, total) = job.progress();
                    Progress::Save(copied, total)
                }
            },
            Self::Block(job, _) => match job.decoder_index_position() {
                Some(position) => Progress::BlockIndex(position),
                None => {
                    let (copied, total) = job.progress();
                    Progress::Block(copied, total)
                }
            },
            Self::Patch(job) => {
                let (processed, total) = job.work_progress();
                Progress::Patch(None, processed, total)
            }
            Self::PatchCheck(job) => {
                let (compared, total) = job.progress();
                Progress::PatchCheck(compared, total)
            }
            Self::Import(job) => Progress::Import(job.copied(), job.source_range().len),
        }
    }

    pub(super) fn step(
        &mut self,
        editor: &mut Editor<FileSource>,
    ) -> Result<Option<Progress>, SaveError> {
        match self {
            Self::Save(job) if job.is_staged() || job.checkpoint_needs_sync() => Ok(None),
            Self::Save(job) => {
                job.stage_step(editor.document_mut())?;
                Ok(Some(self.progress()))
            }
            Self::Block(job, _) if job.is_staged() => Ok(None),
            Self::Block(job, printer) => match job.step_with_printer(editor, printer)? {
                ExportProgress::Indexing(position) => Ok(Some(Progress::BlockIndex(position))),
                ExportProgress::Staging { done, total } => Ok(Some(Progress::Block(done, total))),
                ExportProgress::Complete { .. } => unreachable!("already checked staged export"),
            },
            Self::Patch(job) if job.is_staged() => Ok(None),
            Self::Patch(job) => match job.step(editor.document_mut())? {
                PatchProgress::Progress { stage, .. } => {
                    let (processed, total) = job.work_progress();
                    Ok(Some(Progress::Patch(Some(stage), processed, total)))
                }
                PatchProgress::Complete => unreachable!("already checked staged export"),
            },
            Self::PatchCheck(job) if job.is_checked() => Ok(None),
            Self::PatchCheck(job) => {
                job.step(editor.document_mut())?;
                Ok(Some(self.progress()))
            }
            Self::Import(job) if job.is_staged() => Ok(None),
            Self::Import(job) => {
                job.stage_step(editor)?;
                Ok(Some(self.progress()))
            }
        }
    }
}

/// No staged output can publish here. Even cancellation in the final event
/// drain suppresses the separate commit or import apply.
pub(super) fn with_events<P: Copy + Eq + Send>(
    initial: P,
    mut step: impl FnMut() -> Result<Option<P>, SaveError> + Send,
    mut next_event: impl FnMut(Duration) -> io::Result<Option<Event>>,
    mut redraw: impl FnMut(P, bool) -> io::Result<()>,
    show_at: Option<Instant>,
) -> io::Result<Result<(), SaveError>> {
    let canceled = AtomicBool::new(false);
    let progress = Mutex::new(initial);
    let mut displayed = show_at.is_none().then_some(initial);
    let mut last_frame = Instant::now();
    let mut acknowledged = false;
    let result = file_write_with_events(
        || {
            while !canceled.load(Ordering::Acquire) {
                let Some(update) = step()? else {
                    break;
                };
                *progress.lock().expect("staging progress lock") = update;
            }
            Ok(())
        },
        |timeout| next_event(timeout).inspect_err(|_| canceled.store(true, Ordering::Release)),
        |event, active| {
            let resize = matches!(event, Some(Event::Resize(_, _)));
            let cancel = matches!(event, Some(Event::Key(key))
                if key.kind != KeyEventKind::Release &&
                    (key.code == KeyCode::Esc || is_control_char(key, 'c')));
            if cancel {
                canceled.store(true, Ordering::Release);
            }
            let current = *progress.lock().expect("staging progress lock");
            let ready = show_at.is_none_or(|deadline| active && Instant::now() >= deadline);
            if resize
                || (cancel && !acknowledged)
                || (ready
                    && !acknowledged
                    && displayed != Some(current)
                    && last_frame.elapsed() >= Duration::from_millis(50))
            {
                acknowledged |= cancel;
                displayed = Some(current);
                last_frame = Instant::now();
                redraw(current, acknowledged)
                    .inspect_err(|_| canceled.store(true, Ordering::Release))?;
            }
            Ok(())
        },
    )?;
    if canceled.load(Ordering::Acquire) {
        Ok(Err(SaveError::Canceled))
    } else {
        Ok(result)
    }
}

pub(super) fn failure(error: SaveError, canceled: &'static str) -> String {
    match error {
        SaveError::Canceled => canceled.to_owned(),
        error => error.to_string(),
    }
}
