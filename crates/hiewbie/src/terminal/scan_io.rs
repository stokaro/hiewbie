use std::{
    cell::Cell,
    collections::VecDeque,
    io::{self, Write},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use hiewbie::file::{FileSource, SaveError};
use hiewbie_core::encoding::{DecoderIndexProgress, EncodingId, index_decoder_step};
use hiewbie_core::{
    ByteSource, Editor, Error, FileOffset, ReferenceListProgress, SearchProgress, ViewMode,
    strings::StringProgress,
};
use ratatui::{
    Frame, Terminal,
    buffer::Buffer,
    crossterm::event::{Event, KeyCode, KeyEventKind},
    text::Line,
    widgets::Block,
};

use crate::logical_output::Kind;

use super::EditorBackend;
use super::logical_section::{LogicalBytes, LogicalJob};
use super::{
    TerminalGuard, Ui, hex_view::BYTE_BODY, is_control_char, redraw_after_worker_resume,
    render::render_write_notice, save::file_write_with_events, search::SEARCH_STEP_BYTES, strings,
};

// Return often enough to expose partial rows and handle commands in the editor.
// A read already in progress may take longer. The terminal keeps polling it.
const SLICE: Duration = Duration::from_millis(40);
const INPUT_LIMIT: usize = 32;

#[derive(Clone, Copy)]
pub(super) enum Scan {
    Search {
        references: bool,
        different_byte: bool,
        mode: ViewMode,
    },
    Strings,
    TextIndex {
        encoding: EncodingId,
        target: FileOffset,
    },
    References,
    Fill,
    Crypt,
    Transfer,
    LogicalSection {
        kind: Kind,
    },
}

#[derive(Debug)]
enum ReadResult {
    Pending,
    Search(SearchProgress),
    TextIndex { indexed_until: u64, ready: bool },
    BlockReady,
    SectionReady(LogicalBytes),
}

impl Scan {
    pub(super) fn active(ui: &Ui<FileSource>) -> Option<Self> {
        if ui.editor.is_searching() {
            Some(Self::Search {
                references: ui.editor.is_searching_references(),
                different_byte: ui.editor.is_searching_different_byte(),
                mode: ui.editor.mode(),
            })
        } else if let Some((encoding, target)) = ui.text_index_seek() {
            Some(Self::TextIndex { encoding, target })
        } else if ui.editor.block_fill_position().is_some() {
            Some(Self::Fill)
        } else if ui
            .editor
            .transform_progress()
            .is_some_and(|(done, total)| done < total)
        {
            Some(Self::Crypt)
        } else if ui.editor.block_transfer_position().is_some() {
            Some(Self::Transfer)
        } else if ui.scanning_reference_list() {
            Some(Self::References)
        } else if ui.scan_string_list() {
            Some(Self::Strings)
        } else {
            ui.logical_section_decoding()
                .map(|kind| Self::LogicalSection { kind })
        }
    }

    pub(super) fn advance(
        self,
        ui: &mut Ui<FileSource>,
        terminal: &mut Terminal<EditorBackend<impl Write>>,
        guard: &mut TerminalGuard,
        events: &mut VecDeque<Event>,
        background: &mut Option<Buffer>,
    ) -> io::Result<()> {
        guard.set_input_caret(false)?;
        let background = match background {
            Some(background) => {
                terminal.draw(|frame| ui.render_scan_frame(frame, background))?;
                background
            }
            None => background.insert(terminal.draw(|frame| ui.render(frame))?.buffer.clone()),
        };
        if matches!(self, Self::Strings) {
            // A wait overlay or a resize consumed by the worker can cover the
            // last list frame. A later release must not complete its press.
            ui.clear_dialog_pointer();
        }
        let section_job = match &mut ui.dialog {
            Some(super::Dialog::LogicalSection(section)) => section.decode_job(),
            _ => None,
        };
        let resumed = Cell::new(false);
        let result = self.read(
            &mut ui.editor,
            section_job,
            events,
            |timeout| guard.poll_worker_event(timeout, &resumed),
            |canceled| {
                redraw_after_worker_resume(terminal, &resumed)?;
                terminal.draw(|frame| self.render_wait(frame, background, canceled))?;
                Ok(())
            },
        )?;
        redraw_after_worker_resume(terminal, &resumed)?;
        if events.front().is_some_and(cancel_key) {
            events.pop_front();
            match self {
                Self::Search { references, .. } => ui.cancel_active_search(references),
                Self::TextIndex { .. } => {
                    ui.leave_text_index("Text indexing canceled · Showing raw bytes")
                }
                Self::Strings => {
                    ui.editor.cancel_strings();
                    ui.dialog = None;
                }
                Self::References => {
                    let _ = ui
                        .editor
                        .dispatch(hiewbie_core::Command::CloseReferenceList);
                    ui.dialog = None;
                }
                Self::Fill => ui.cancel_fill(),
                Self::Crypt => ui.report_transform_progress(Err(SaveError::Canceled)),
                Self::Transfer => ui.cancel_transfer(),
                Self::LogicalSection { .. } => ui.cancel_logical_section(),
            }
            return Ok(());
        }
        match self {
            Self::Search {
                references,
                different_byte,
                mode,
            } => {
                let result = match result {
                    Ok(ReadResult::Search(SearchProgress::Found(_) | SearchProgress::NotFound))
                        if events.is_empty() =>
                    {
                        ui.editor.accept_search_result().map_err(Into::into)
                    }
                    // Escape in the buffered input can still discard a ready result.
                    Ok(ReadResult::Search(SearchProgress::Found(_) | SearchProgress::NotFound)) => {
                        return Ok(());
                    }
                    Ok(ReadResult::Search(progress)) => Ok(Some(progress)),
                    Ok(_) => Ok(None),
                    Err(error) => Err(error),
                };
                ui.report_search_progress(references, different_byte, mode, result);
            }
            Self::Strings => {
                if let Err(error) = result {
                    ui.report_strings_error(error);
                }
            }
            Self::TextIndex { .. } => match result {
                Ok(ReadResult::TextIndex {
                    indexed_until,
                    ready,
                }) => {
                    if events.is_empty() || !ready {
                        ui.report_text_index(indexed_until, ready);
                    }
                }
                Err(error) => ui.leave_text_index(error.to_string()),
                Ok(_) => {}
            },
            Self::References => {
                if let Err(error) = result {
                    ui.report_reference_list_error(error);
                }
            }
            Self::Fill => match result {
                Ok(ReadResult::BlockReady) if events.is_empty() => ui.publish_fill(),
                Err(error) => {
                    ui.fail_fill(error.to_string());
                }
                Ok(_) => {}
            },
            Self::Crypt => {
                ui.report_transform_progress(
                    result.map(|result| matches!(result, ReadResult::BlockReady)),
                );
            }
            Self::Transfer => match result {
                Ok(ReadResult::BlockReady) if events.is_empty() => ui.publish_transfer(),
                Err(error) => {
                    ui.editor.cancel_block_transfer();
                    ui.notice(error.to_string());
                }
                Ok(_) => {}
            },
            Self::LogicalSection { .. } => match result {
                Ok(ReadResult::SectionReady(decoded)) => ui.report_logical_section(Ok(decoded)),
                Err(error) => ui.report_logical_section(Err(error.to_string())),
                Ok(_) => {}
            },
        }
        Ok(())
    }

    fn read<S: ByteSource + Send>(
        self,
        editor: &mut Editor<S>,
        mut section_job: Option<&mut LogicalJob>,
        events: &mut VecDeque<Event>,
        mut next_event: impl FnMut(Duration) -> io::Result<Option<Event>>,
        mut show_wait: impl FnMut(bool) -> io::Result<()>,
    ) -> io::Result<Result<ReadResult, SaveError>> {
        let stop = AtomicBool::new(false);
        let queued = Cell::new(events.len());
        file_write_with_events(
            || {
                if stop.load(Ordering::Acquire) {
                    return Ok(ReadResult::Pending);
                }
                let started = Instant::now();
                if matches!(self, Self::Fill | Self::Transfer) && !editor.is_editing() {
                    editor.refresh_analysis();
                    if stop.load(Ordering::Acquire) {
                        return Ok(ReadResult::Pending);
                    }
                }
                loop {
                    let (progress, finished) = match self {
                        Self::Search { .. } => match editor.scan_search(SEARCH_STEP_BYTES)? {
                            Some(progress) => (
                                ReadResult::Search(progress),
                                !matches!(progress, SearchProgress::Pending { .. }),
                            ),
                            None => (ReadResult::Pending, true),
                        },
                        Self::Strings => (
                            ReadResult::Pending,
                            editor.step_strings(strings::STEP_BYTES)? != StringProgress::Scanning,
                        ),
                        Self::TextIndex { encoding, target } => {
                            let result = index_decoder_step(
                                editor.document_mut(),
                                encoding,
                                target.get(),
                                16 * 1024,
                                || stop.load(Ordering::Acquire),
                            );
                            let (indexed_until, ready) = match result {
                                Ok(DecoderIndexProgress::Pending { indexed_until }) => {
                                    (indexed_until, false)
                                }
                                Ok(DecoderIndexProgress::Ready(_)) => (target.get(), true),
                                Err(Error::Canceled(_)) => return Ok(ReadResult::Pending),
                                Err(error) => return Err(error.into()),
                            };
                            (
                                ReadResult::TextIndex {
                                    indexed_until,
                                    ready,
                                },
                                ready,
                            )
                        }
                        Self::References => (
                            ReadResult::Pending,
                            editor.step_reference_list(super::references::STEP_BYTES)?
                                != ReferenceListProgress::Scanning,
                        ),
                        Self::Fill => block_read_result(editor.check_block_fill()?),
                        Self::Crypt => block_read_result(editor.advance_transform()?),
                        Self::Transfer => block_read_result(editor.check_block_transfer()?),
                        Self::LogicalSection { .. } => {
                            let job = section_job.as_deref_mut().ok_or_else(|| {
                                io::Error::other("missing logical section decoder")
                            })?;
                            match job.step(editor).map_err(io::Error::other)? {
                                Some(decoded) => (ReadResult::SectionReady(decoded), true),
                                None => (ReadResult::Pending, false),
                            }
                        }
                    };
                    if finished || stop.load(Ordering::Acquire) || started.elapsed() >= SLICE {
                        return Ok(progress);
                    }
                }
            },
            |timeout| {
                if queued.get() >= INPUT_LIMIT {
                    if !timeout.is_zero() {
                        thread::sleep(timeout);
                    }
                    return Ok(None);
                }
                next_event(timeout).inspect_err(|_| stop.store(true, Ordering::Release))
            },
            |event, _| {
                let render = match event {
                    Some(Event::Resize(..)) => true,
                    Some(Event::Key(key)) if key.kind == KeyEventKind::Release => false,
                    Some(event) => {
                        stop.store(true, Ordering::Release);
                        let first_cancel = events.is_empty() && cancel_key(&event);
                        events.push_back(event);
                        queued.set(events.len());
                        first_cancel
                    }
                    None => false,
                };
                if render {
                    show_wait(events.front().is_some_and(cancel_key))
                        .inspect_err(|_| stop.store(true, Ordering::Release))?;
                }
                Ok(())
            },
        )
    }

    fn render_wait(self, frame: &mut Frame<'_>, background: &Buffer, canceled: bool) {
        let area = frame.area();
        if area == background.area {
            frame.buffer_mut().clone_from(background);
        } else {
            frame.render_widget(Block::default().style(BYTE_BODY), area);
        }
        let (title, status) = match (self, canceled) {
            (Self::Search { .. }, true) => (" Search ", "Canceling search"),
            (Self::Search { .. }, false) => (" Search ", "Processing..."),
            (Self::Strings, true) => (" Strings ", "Canceling string collection"),
            (Self::Strings, false) => (" Strings ", "Collecting strings"),
            (Self::TextIndex { .. }, true) => (" Text indexing ", "Canceling Text indexing"),
            (Self::TextIndex { .. }, false) => (" Text indexing ", "Reading decoder context"),
            (Self::References, true) => (" References ", "Canceling references"),
            (Self::References, false) => (" References ", "Collecting references"),
            (Self::Crypt, true) => (" Crypt ", "Canceling Crypt preview"),
            (Self::Crypt, false) => (" Crypt ", "Computing preview"),
            (Self::Fill, true) => (" Block fill ", "Canceling block fill"),
            (Self::Fill, false) => (" Block fill ", "Checking selected bytes"),
            (Self::Transfer, true) => (" Block transfer ", "Canceling block transfer"),
            (Self::Transfer, false) => (" Block transfer ", "Checking selected bytes"),
            (
                Self::LogicalSection {
                    kind: Kind::ElfSection,
                },
                true,
            ) => (" ELF logical section ", "Canceling section decode"),
            (
                Self::LogicalSection {
                    kind: Kind::ElfSection,
                },
                false,
            ) => (" ELF logical section ", "Decoding section"),
            (Self::LogicalSection { kind: Kind::LePage }, true) => {
                (" LE logical page ", "Canceling page decode")
            }
            (Self::LogicalSection { kind: Kind::LePage }, false) => {
                (" LE logical page ", "Decoding page")
            }
            (Self::LogicalSection { kind: Kind::LxPage }, true) => {
                (" LX logical page ", "Canceling page decode")
            }
            (Self::LogicalSection { kind: Kind::LxPage }, false) => {
                (" LX logical page ", "Decoding page")
            }
            (
                Self::LogicalSection {
                    kind: Kind::NeSegment,
                },
                true,
            ) => (" NE logical segment ", "Canceling segment decode"),
            (
                Self::LogicalSection {
                    kind: Kind::NeSegment,
                },
                false,
            ) => (" NE logical segment ", "Decoding segment"),
            (
                Self::LogicalSection {
                    kind: Kind::LinearRange { .. },
                },
                true,
            ) => (" LE/LX logical range ", "Canceling range decode"),
            (
                Self::LogicalSection {
                    kind: Kind::LinearRange { .. },
                },
                false,
            ) => (" LE/LX logical range ", "Decoding logical range"),
        };
        render_write_notice(
            frame,
            area,
            title,
            vec![
                Line::raw(status),
                Line::raw(if canceled {
                    "Waiting for pending file I/O"
                } else {
                    "Esc cancels"
                }),
            ],
        );
    }
}

fn block_read_result(ready: bool) -> (ReadResult, bool) {
    (
        if ready {
            ReadResult::BlockReady
        } else {
            ReadResult::Pending
        },
        ready,
    )
}

fn cancel_key(event: &Event) -> bool {
    matches!(event, Event::Key(key) if key.kind != KeyEventKind::Release
        && (key.code == KeyCode::Esc || is_control_char(*key, 'c')))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::linear_fixture;
    use hiewbie_core::{
        BlockPattern, BlockPlacement, BlockTransfer, Command, Document, FileOffset, MAX_READ_BYTES,
        MemorySource, SearchRequest,
    };
    use ratatui::crossterm::event::{KeyEvent, KeyModifiers};
    use std::sync::{Arc, mpsc};

    struct SlowRead {
        source: MemorySource,
        wait_at: Option<FileOffset>,
        gate: Option<Arc<AtomicBool>>,
        started: mpsc::Sender<()>,
        resume: mpsc::Receiver<()>,
    }

    impl ByteSource for SlowRead {
        fn len(&self) -> u64 {
            self.source.len()
        }

        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            let wait = if let Some(gate) = &self.gate {
                self.wait_at == Some(offset) && gate.swap(false, Ordering::AcqRel)
            } else {
                out.len() >= strings::STEP_BYTES && self.wait_at.is_none_or(|wait| wait == offset)
            };
            if wait {
                self.started.send(()).map_err(io::Error::other)?;
                self.resume
                    .recv_timeout(Duration::from_secs(2))
                    .map_err(io::Error::other)?;
            }
            self.source.read_at(offset, out)
        }
    }

    fn read_until_escape(
        scan: Scan,
        editor: &mut Editor<SlowRead>,
        section: Option<&mut LogicalJob>,
        in_read: &mpsc::Receiver<()>,
        resume: &mpsc::Sender<()>,
    ) -> ReadResult {
        let escape = Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        let mut pending = VecDeque::new();
        let mut sent_resize = false;
        let mut sent_escape = false;
        let queued = Event::Key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        let mut after_escape = Some(queued.clone());
        let mut redrew = false;
        let mut acknowledged = false;
        let result = scan
            .read(
                editor,
                section,
                &mut pending,
                |timeout| {
                    if !sent_resize {
                        if in_read.recv_timeout(timeout).is_ok() {
                            sent_resize = true;
                            return Ok(Some(Event::Resize(100, 30)));
                        }
                    } else if !sent_escape {
                        sent_escape = true;
                        return Ok(Some(escape.clone()));
                    } else {
                        return Ok(after_escape.take());
                    }
                    Ok(None)
                },
                |canceled| {
                    if canceled {
                        acknowledged = true;
                        resume.send(()).unwrap();
                    } else {
                        redrew = true;
                    }
                    Ok(())
                },
            )
            .unwrap()
            .unwrap();
        assert!(redrew && acknowledged);
        assert_eq!(pending.pop_front(), Some(escape));
        assert_eq!(pending.pop_front(), Some(queued));
        assert!(pending.is_empty());
        result
    }

    #[test]
    fn stalled_text_index_acknowledges_escape_without_publishing_a_partial_step() {
        let encoding = hiewbie_core::encoding::resolve("iso-2022-jp").unwrap();
        let target = FileOffset::new(0x20_000);
        let mut bytes = b"\x1b$B".to_vec();
        bytes.extend(b"$\x22".repeat(target.get() as usize));
        let (started, in_read) = mpsc::channel();
        let (resume, wait) = mpsc::channel();
        let mut editor = Editor::new(
            Document::new(SlowRead {
                source: MemorySource::new(bytes),
                wait_at: Some(FileOffset::new(0)),
                gate: Some(Arc::new(AtomicBool::new(true))),
                started,
                resume: wait,
            }),
            false,
        );

        assert!(matches!(
            read_until_escape(
                Scan::TextIndex { encoding, target },
                &mut editor,
                None,
                &in_read,
                &resume,
            ),
            ReadResult::Pending
        ));
        let resumed = index_decoder_step(
            editor.document_mut(),
            encoding,
            target.get(),
            16 * 1024,
            || false,
        )
        .unwrap();
        assert!(matches!(
            resumed,
            DecoderIndexProgress::Pending {
                indexed_until: 0x4000
            }
        ));
        assert_eq!(editor.document().generation(), 0);
        assert!(!editor.document().is_dirty());
    }

    #[test]
    fn crypt_cancel_after_input_capture_does_not_publish() {
        use hiewbie_core::{
            TransformAction,
            formats::FileRange,
            transform::{TransformDirection, TransformProgram, TransformWidth},
        };

        let (started, in_read) = mpsc::channel();
        let (resume, resume_read) = mpsc::channel();
        let original = vec![0x10; MAX_READ_BYTES];
        let mut editor = Editor::new(
            Document::new(SlowRead {
                source: MemorySource::new(original.clone()),
                wait_at: Some(FileOffset::new(0)),
                gate: Some(Arc::new(AtomicBool::new(true))),
                started,
                resume: resume_read,
            }),
            false,
        );
        let range = FileRange {
            offset: FileOffset::new(0),
            len: original.len() as u64,
        };
        editor.dispatch(Command::SelectFileBlock(range)).unwrap();
        editor
            .start_transform(
                TransformAction::Block,
                range,
                TransformProgram::parse("XOR AL,55\nLOOP 1").unwrap(),
                TransformWidth::Byte,
                TransformDirection::Forward,
            )
            .unwrap();

        let result = read_until_escape(Scan::Crypt, &mut editor, None, &in_read, &resume);
        assert!(matches!(result, ReadResult::Pending));
        editor.cancel_transform();
        assert!(editor.transform_output().is_none());
        assert!(!editor.document().is_dirty());
        let mut bytes = vec![0; original.len()];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, original);
    }

    #[test]
    fn terminal_acknowledges_escape_while_each_scan_is_still_reading() {
        for scan in [
            Scan::Search {
                references: false,
                different_byte: false,
                mode: ViewMode::Hex,
            },
            Scan::Search {
                references: true,
                different_byte: false,
                mode: ViewMode::Hex,
            },
            Scan::Strings,
        ] {
            let (started, in_read) = mpsc::channel();
            let (resume, resume_read) = mpsc::channel();
            let mut bytes = vec![0x90; MAX_READ_BYTES * 2];
            // Hit at 5, including a relative branch targeting file offset 0.
            bytes[5..7].copy_from_slice(&[0xeb, 0xf9]);
            let mut editor = Editor::new(
                Document::new(SlowRead {
                    source: MemorySource::new(bytes),
                    wait_at: None,
                    gate: None,
                    started,
                    resume: resume_read,
                }),
                false,
            );
            match scan {
                Scan::Search {
                    references: false, ..
                } => editor.start_search(SearchRequest::bytes(vec![0xeb]).unwrap()),
                Scan::Search {
                    references: true, ..
                } => {
                    editor.dispatch(Command::FindReferences).unwrap();
                }
                Scan::Strings => editor.start_strings(&Default::default()).unwrap(),
                _ => unreachable!("non-editing scan"),
            }
            let result = read_until_escape(scan, &mut editor, None, &in_read, &resume);
            assert_eq!(editor.cursor(), FileOffset::new(0));
            assert_eq!(editor.mode(), ViewMode::Hex);
            assert_eq!(editor.last_search_hit(), None);
            match scan {
                Scan::Search { .. } => {
                    assert!(matches!(
                        result,
                        ReadResult::Search(SearchProgress::Found(offset)) if offset == FileOffset::new(5)
                    ));
                    editor.cancel_search();
                    assert_eq!(editor.accept_search_result().unwrap(), None);
                }
                Scan::Strings => editor.cancel_strings(),
                _ => unreachable!("non-editing scan"),
            }
            assert!(editor.strings().is_none());
            assert!(!editor.document().is_dirty());
        }
    }

    #[test]
    fn stalled_reference_scan_keeps_the_mark_and_history_for_an_exact_retry() {
        let (started, in_read) = mpsc::channel();
        let (resume, resume_read) = mpsc::channel();
        let mut original = vec![0x90; MAX_READ_BYTES * 2];
        original[5..7].copy_from_slice(&[0xeb, 0xf9]);
        let gate = Arc::new(AtomicBool::new(false));
        let mut editor = Editor::new(
            Document::new(SlowRead {
                source: MemorySource::new(original.clone()),
                wait_at: Some(FileOffset::new(0)),
                gate: Some(Arc::clone(&gate)),
                started,
                resume: resume_read,
            }),
            false,
        );
        let offset = FileOffset::new(32);
        editor.document_mut().overwrite(offset, &[0xcc]).unwrap();
        editor.document_mut().overwrite(offset, &[0x41]).unwrap();
        assert!(editor.document_mut().undo().unwrap());
        editor.dispatch(Command::SelectWholeBlock).unwrap();
        let mark = editor.block_selection().unwrap();
        let generation = editor.document().generation();
        editor.dispatch(Command::FindReferences).unwrap();
        gate.store(true, Ordering::Release);
        let scan = Scan::Search {
            references: true,
            different_byte: false,
            mode: ViewMode::Hex,
        };
        let result = read_until_escape(scan, &mut editor, None, &in_read, &resume);
        let hit = SearchProgress::Found(FileOffset::new(5));
        assert!(matches!(result, ReadResult::Search(found) if found == hit));
        editor.cancel_search();
        assert_eq!(editor.accept_search_result().unwrap(), None);
        assert!(editor.reference_hit().is_none());
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert_eq!(editor.block_selection(), Some(mark));
        assert_eq!(editor.document().generation(), generation);
        assert!(editor.document().is_dirty());
        let mut pending = original.clone();
        pending[32] = 0xcc;
        let mut actual = vec![0; MAX_READ_BYTES];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut actual)
            .unwrap();
        assert_eq!(actual, &pending[..MAX_READ_BYTES]);

        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(editor.step_search(MAX_READ_BYTES).unwrap(), Some(hit));
        assert_eq!(editor.cursor(), FileOffset::new(5));
        assert!(editor.document_mut().redo().unwrap());
        editor
            .document_mut()
            .read_at(offset, &mut actual[..1])
            .unwrap();
        assert_eq!(actual[0], 0x41);
        assert!(!editor.document_mut().redo().unwrap());
        assert!(editor.document_mut().undo().unwrap());
        assert!(editor.document_mut().undo().unwrap());
        assert!(!editor.document_mut().undo().unwrap());
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut actual)
            .unwrap();
        assert_eq!(actual, &original[..MAX_READ_BYTES]);
    }

    #[test]
    fn terminal_cancels_ready_block_work_without_consuming_redo() {
        for transfer in [None, Some(BlockTransfer::Copy), Some(BlockTransfer::Move)] {
            let chunk = MAX_READ_BYTES as u64;
            let destination = FileOffset::new(chunk);
            let scan = if transfer.is_some() {
                Scan::Transfer
            } else {
                Scan::Fill
            };
            let wait_at = if transfer == Some(BlockTransfer::Copy) {
                destination
            } else {
                FileOffset::new(0)
            };
            let (started, in_read) = mpsc::channel();
            let (resume, resume_read) = mpsc::channel();
            let mut bytes = vec![0x11; MAX_READ_BYTES * 2];
            bytes[MAX_READ_BYTES..].fill(0x22);
            let mut editor = Editor::new(
                Document::new(SlowRead {
                    source: MemorySource::new(bytes),
                    wait_at: Some(wait_at),
                    gate: None,
                    started,
                    resume: resume_read,
                }),
                false,
            );
            editor
                .document_mut()
                .overwrite(FileOffset::new(0), &[0xa5])
                .unwrap();
            assert!(editor.document_mut().undo().unwrap());
            editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
            editor.dispatch(Command::ToggleBlock).unwrap();
            editor
                .dispatch(Command::Goto(FileOffset::new(chunk - 1)))
                .unwrap();
            editor.dispatch(Command::ToggleBlock).unwrap();
            editor.dispatch(Command::Goto(destination)).unwrap();
            let selection = editor.block_selection();
            let revision = editor.document().revision().unwrap();
            if let Some(transfer) = transfer {
                editor
                    .start_block_transfer(transfer, BlockPlacement::Overwrite)
                    .unwrap();
            } else {
                editor
                    .dispatch(Command::FillBlock(BlockPattern::new(&[0x5a]).unwrap()))
                    .unwrap();
            }

            assert!(matches!(
                read_until_escape(scan, &mut editor, None, &in_read, &resume),
                ReadResult::BlockReady
            ));
            if transfer.is_some() {
                assert_eq!(editor.block_transfer_position(), Some((chunk, chunk)));
                editor.cancel_block_transfer();
                assert!(editor.publish_block_transfer().is_err());
            } else {
                assert_eq!(editor.block_fill_position(), Some((chunk, chunk)));
                editor.cancel_block_fill();
                assert!(editor.publish_block_fill().is_err());
            }
            assert!(revision.matches(editor.document()));
            assert_eq!(editor.block_selection(), selection);
            assert_eq!(editor.cursor(), destination);
            assert!(!editor.is_editing());
            assert!(!editor.document().is_dirty());
            assert!(editor.document_mut().redo().unwrap());
            let mut first = [0];
            editor
                .document_mut()
                .read_at(FileOffset::new(0), &mut first)
                .unwrap();
            assert_eq!(first, [0xa5]);
        }
    }

    #[test]
    fn compressed_section_read_keeps_its_preview_cancellable() {
        use crate::terminal::compression_fixture as fixture;

        for encoding in [
            fixture::Encoding::Zlib,
            fixture::Encoding::Zstd,
            fixture::Encoding::Gnu,
        ] {
            let (started, in_read) = mpsc::channel();
            let (resume, resume_read) = mpsc::channel();
            let gate = Arc::new(AtomicBool::new(false));
            let data = fixture::elf(64, false, encoding, true);
            let mut editor = Editor::new(
                Document::new(SlowRead {
                    source: MemorySource::new(data),
                    wait_at: Some(FileOffset::new(
                        (fixture::DATA + fixture::header_len(64, encoding)) as u64,
                    )),
                    gate: Some(Arc::clone(&gate)),
                    started,
                    resume: resume_read,
                }),
                false,
            );
            editor.refresh_analysis();
            let reference = editor
                .executable()
                .unwrap()
                .compressed_section_ref(1)
                .unwrap();
            let mut job = LogicalJob::Section(editor.start_compressed_section(reference).unwrap());
            let revision = editor.document().revision().unwrap();
            gate.store(true, Ordering::Release);
            let _ = read_until_escape(
                Scan::LogicalSection {
                    kind: Kind::ElfSection,
                },
                &mut editor,
                Some(&mut job),
                &in_read,
                &resume,
            );
            let LogicalJob::Section(job) = job else {
                unreachable!()
            };
            assert_ne!(job.progress().input_read, 0);
            assert!(revision.matches(editor.document()));
            assert_eq!(editor.cursor(), FileOffset::new(0));
            assert!(!editor.document().is_dirty());
            assert!(!editor.is_editing());
        }
    }

    #[test]
    fn linear_range_read_cancels_with_only_the_first_page_expanded() {
        let (started, in_read) = mpsc::channel();
        let (resume, resume_read) = mpsc::channel();
        let gate = Arc::new(AtomicBool::new(false));
        let data = linear_fixture::cross_page_ranges(true);
        let mut editor = Editor::new(
            Document::new(SlowRead {
                source: MemorySource::new(data),
                wait_at: Some(FileOffset::new(
                    (linear_fixture::SECOND_PAGE + 0x100) as u64,
                )),
                gate: Some(Arc::clone(&gate)),
                started,
                resume: resume_read,
            }),
            false,
        );
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        let index = image
            .records
            .iter()
            .position(|row| row.name == "LX.Resource[0] type 9 ID 1")
            .unwrap();
        let reference = image.linear_range_at_record(index, false).unwrap();
        let mut job = LogicalJob::Range(editor.start_linear_range(reference).unwrap());
        let revision = editor.document().revision().unwrap();
        gate.store(true, Ordering::Release);
        let result = read_until_escape(
            Scan::LogicalSection {
                kind: Kind::LinearRange { source: false },
            },
            &mut editor,
            Some(&mut job),
            &in_read,
            &resume,
        );
        assert!(matches!(result, ReadResult::Pending));
        let LogicalJob::Range(job) = job else {
            unreachable!()
        };
        assert_eq!(job.progress(), (4, 0x100c));
        assert!(revision.matches(editor.document()));
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert!(!editor.document().is_dirty());
    }
}
