use std::{
    cell::Cell,
    collections::VecDeque,
    io,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use hiewbie::file::{FileSource, SaveError};
use hiewbie_core::{ByteSource, Editor, SearchProgress, ViewMode, strings::StringProgress};
use ratatui::{
    Frame, Terminal,
    backend::CrosstermBackend,
    buffer::Buffer,
    crossterm::event::{self, Event, KeyCode, KeyEventKind},
    text::Line,
    widgets::Block,
};

use super::{
    TerminalGuard, Ui, hex_view::BYTE_BODY, is_control_char, render::render_write_notice,
    save::file_write_with_events, search::SEARCH_STEP_BYTES, strings,
};

// Return often enough to expose partial rows and handle commands in the editor.
// A read already in progress may take longer. The terminal keeps polling it.
const SLICE: Duration = Duration::from_millis(40);
const INPUT_LIMIT: usize = 32;

#[derive(Clone, Copy)]
pub(super) enum Scan {
    Search { references: bool, mode: ViewMode },
    Strings,
}

impl Scan {
    pub(super) fn active(ui: &Ui<FileSource>) -> Option<Self> {
        if ui.editor.is_searching() {
            Some(Self::Search {
                references: ui.editor.is_searching_references(),
                mode: ui.editor.mode(),
            })
        } else if ui.scan_string_list() {
            Some(Self::Strings)
        } else {
            None
        }
    }

    pub(super) fn advance(
        self,
        ui: &mut Ui<FileSource>,
        terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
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
        let result = self.read(
            &mut ui.editor,
            events,
            |timeout| event::poll(timeout)?.then(event::read).transpose(),
            |canceled| {
                terminal.draw(|frame| self.render_wait(frame, background, canceled))?;
                Ok(())
            },
        )?;
        if events.front().is_some_and(cancel_key) {
            events.pop_front();
            match self {
                Self::Search { references, .. } => ui.cancel_active_search(references),
                Self::Strings => {
                    ui.editor.cancel_strings();
                    ui.dialog = None;
                }
            }
            return Ok(());
        }
        match self {
            Self::Search { references, mode } => {
                let result = match result {
                    Ok(Some(SearchProgress::Found(_) | SearchProgress::NotFound))
                        if events.is_empty() =>
                    {
                        ui.editor.accept_search_result().map_err(Into::into)
                    }
                    // The editor dispatches buffered input before acknowledging
                    // a match. Escape can still discard it during that handoff.
                    Ok(Some(SearchProgress::Found(_) | SearchProgress::NotFound)) => return Ok(()),
                    other => other,
                };
                ui.report_search_progress(references, mode, result);
            }
            Self::Strings => {
                if let Err(error) = result {
                    ui.report_strings_error(error);
                }
            }
        }
        Ok(())
    }

    fn read<S: ByteSource + Send>(
        self,
        editor: &mut Editor<S>,
        events: &mut VecDeque<Event>,
        mut next_event: impl FnMut(Duration) -> io::Result<Option<Event>>,
        mut show_wait: impl FnMut(bool) -> io::Result<()>,
    ) -> io::Result<Result<Option<SearchProgress>, SaveError>> {
        let stop = AtomicBool::new(false);
        let queued = Cell::new(events.len());
        file_write_with_events(
            || {
                if stop.load(Ordering::Acquire) {
                    return Ok(None);
                }
                let started = Instant::now();
                loop {
                    let (progress, finished) = match self {
                        Self::Search { .. } => {
                            let progress = editor.scan_search(SEARCH_STEP_BYTES)?;
                            (
                                progress,
                                !matches!(progress, Some(SearchProgress::Pending { .. })),
                            )
                        }
                        Self::Strings => (
                            None,
                            editor.step_strings(strings::STEP_BYTES)? != StringProgress::Scanning,
                        ),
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

fn cancel_key(event: &Event) -> bool {
    matches!(event, Event::Key(key) if key.kind != KeyEventKind::Release
        && (key.code == KeyCode::Esc || is_control_char(*key, 'c')))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::{
        Command, Document, FileOffset, MAX_READ_BYTES, MemorySource, SearchRequest,
    };
    use ratatui::crossterm::event::{KeyEvent, KeyModifiers};
    use std::sync::mpsc;

    struct SlowRead {
        source: MemorySource,
        started: mpsc::Sender<()>,
        resume: mpsc::Receiver<()>,
    }

    impl ByteSource for SlowRead {
        fn len(&self) -> u64 {
            self.source.len()
        }

        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            if out.len() >= strings::STEP_BYTES {
                self.started.send(()).map_err(io::Error::other)?;
                self.resume
                    .recv_timeout(Duration::from_secs(2))
                    .map_err(io::Error::other)?;
            }
            self.source.read_at(offset, out)
        }
    }

    #[test]
    fn terminal_acknowledges_escape_while_each_scan_is_still_reading() {
        for scan in [
            Scan::Search {
                references: false,
                mode: ViewMode::Hex,
            },
            Scan::Search {
                references: true,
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
            }
            let escape = Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
            let mut pending = VecDeque::new();
            let mut sent_resize = false;
            let mut sent_escape = false;
            let mut redrew = false;
            let mut acknowledged = false;
            let result = scan
                .read(
                    &mut editor,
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
            assert_eq!(editor.cursor(), FileOffset::new(0));
            assert_eq!(editor.mode(), ViewMode::Hex);
            assert_eq!(editor.last_search_hit(), None);
            match scan {
                Scan::Search { .. } => {
                    assert_eq!(result, Some(SearchProgress::Found(FileOffset::new(5))));
                    editor.cancel_search();
                    assert_eq!(editor.accept_search_result().unwrap(), None);
                }
                Scan::Strings => editor.cancel_strings(),
            }
            assert!(editor.strings().is_none());
            assert!(!editor.document().is_dirty());
        }
    }
}
