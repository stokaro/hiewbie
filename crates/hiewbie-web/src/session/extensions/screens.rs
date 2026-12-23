//! The screens of a format view (ADR 0015) in the browser session.
//!
//! F8 opens the screen that the module describes, and each key is one call of
//! the module, whose reply replaces the screen. The page draws the windows and
//! owns the text fields, the files and the review of proposed bytes; the rules
//! are those of the native editor. The instance stays while the file is open,
//! so a module keeps what it learned when the user closes the screen.

use std::time::Duration;

use hiewbie_core::extension_screen::{
    JumpMode, MAX_PROMPT_FILE_BYTES, PartStyle, PromptKind, Screen, ScreenAction, ScreenPrompt,
    ScreenWindow, is_screen_char,
};
use hiewbie_core::extensions::{
    AnalysisManifest, Decision, Edited, Entry, Permission, ProposedEdit,
};
use hiewbie_core::{ByteSource, Command, DocumentRevision, Error, FileOffset, ViewMode};
use hiewbie_plugin::{
    Analysis, DocumentInfo, Given, Rejection, Report, ScreenKeyPress, ViewSize, abi2,
    context as plugin_context,
};
use serde::{Deserialize, Serialize};

use super::{DecisionScope, ExtensionRun, Requests, Session, decoder_clock};

const STOPPED: &str = "Press F8 to open the view again";
/// Esc closes a screen that answers it this many times in a row with yet
/// another screen, so that no module can keep the user in its view.
const MAX_ESCAPES: u8 = 16;
/// The rows of the terminal around the bytes: the title, the status and the
/// function keys. A module draws for a whole screen.
const EDITOR_ROWS: usize = 3;
/// A call that takes longer goes on between the requests of the page, so that
/// Escape can stop it.
const QUICK: Duration = Duration::from_millis(60);
/// The columns of the changed bytes in a review, as in the native editor.
const REVIEW_COLUMNS: usize = 56;

/// The instance of a module whose screen is closed.
pub(in crate::session) struct KeptScreen {
    plugin: String,
    guest: Box<Analysis>,
}

/// What the current call of the module is for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Call {
    /// The first screen, a key or an answer. The whole reply counts.
    Event,
    Escape,
    /// The page needs the windows again. Only they and the keys count, so a
    /// module cannot act without the user.
    Redraw,
}

/// What follows a reply, or the review of the bytes it proposes.
#[derive(Default)]
struct After {
    action: Option<ScreenAction>,
    notice: Option<String>,
}

pub(in crate::session) struct ScreenPanel {
    manifest: AnalysisManifest,
    /// Changes with everything the page shows, so that a late click or answer
    /// never acts on another screen.
    ticket: u32,
    /// `None` while a call runs, and after a failed one.
    guest: Option<Box<Analysis>>,
    call: Call,
    escapes: u8,
    screen: Screen,
    size: ViewSize,
    prompt: Option<ScreenPrompt>,
    /// The data for a store prompt.
    derived: Vec<u8>,
    proposal: Option<ProposedEdit>,
    after: After,
    message: Option<String>,
    /// What the module or the session says while the screen is open.
    status: Option<String>,
    alert: Option<String>,
}

/// What the user did on a screen.
#[derive(Debug, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub(crate) enum ScreenEvent {
    /// A key by its name, such as `F5`, `PgDn` or `x`.
    Key { key: String },
    /// A click on the line of an item, or a double click with `open`.
    Item {
        item: usize,
        #[serde(default)]
        open: bool,
    },
    /// The text of the open prompt.
    Answer { text: String },
    /// The page offered the data of the open prompt as a download.
    Stored,
    /// Close the alert or the prompt.
    Dismiss,
}

#[derive(Debug, Serialize)]
pub(in crate::session) struct ScreenFrame {
    pub(in crate::session) ticket: u32,
    pub(in crate::session) name: String,
    pub(in crate::session) version: String,
    pub(in crate::session) help: Vec<String>,
    /// From back to front.
    pub(in crate::session) windows: Vec<WindowFrame>,
    pub(in crate::session) keys: Vec<KeyFrame>,
    pub(in crate::session) message: Option<String>,
    pub(in crate::session) status: Option<String>,
    /// A red window over the screen, until the page dismisses it.
    pub(in crate::session) alert: Option<String>,
    pub(in crate::session) prompt: Option<PromptFrame>,
    /// What the user reviews: the lines of the module, then the bytes.
    pub(in crate::session) review: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
pub(in crate::session) struct WindowFrame {
    form: &'static str,
    /// The cells of a line inside the frame.
    columns: u16,
    pub(in crate::session) title: String,
    bottom: String,
    pub(in crate::session) lines: Vec<LineFrame>,
}

#[derive(Debug, Serialize)]
pub(in crate::session) struct LineFrame {
    pub(in crate::session) role: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::session) item: Option<usize>,
    segments: Vec<SegmentFrame>,
}

impl LineFrame {
    #[cfg(test)]
    pub(in crate::session) fn text(&self) -> String {
        self.segments
            .iter()
            .map(|segment| segment.text.as_str())
            .collect()
    }
}

/// A part of a line, with a role or the colors of an image if it has them.
#[derive(Debug, Serialize)]
struct SegmentFrame {
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    background: Option<String>,
}

#[derive(Debug, Serialize)]
pub(in crate::session) struct KeyFrame {
    pub(in crate::session) slot: u8,
    pub(in crate::session) label: String,
    description: String,
    pub(in crate::session) available: bool,
}

#[derive(Debug, Serialize)]
pub(in crate::session) struct PromptFrame {
    /// `text`, `file` or `store`.
    pub(in crate::session) kind: &'static str,
    pub(in crate::session) title: String,
    label: String,
    pub(in crate::session) value: String,
    /// The most bytes of a file, or the bytes of the data to store.
    pub(in crate::session) length: usize,
}

impl From<&ScreenWindow> for WindowFrame {
    fn from(window: &ScreenWindow) -> Self {
        let css = |color: Option<[u8; 3]>| {
            color.map(|[red, green, blue]| format!("#{red:02x}{green:02x}{blue:02x}"))
        };
        let segment = |(text, style): (String, Option<PartStyle>)| {
            let (role, color, background) = match style {
                None => (None, None, None),
                Some(PartStyle::Role(role)) => (Some(role.name()), None, None),
                Some(PartStyle::Colors { text, background }) => (None, css(text), css(background)),
            };
            SegmentFrame {
                text,
                role,
                color,
                background,
            }
        };
        Self {
            form: window.form.name(),
            columns: window.columns.saturating_sub(window.form.frame_columns()),
            title: window.title.clone(),
            bottom: window.bottom.clone(),
            lines: window
                .lines
                .iter()
                .map(|line| LineFrame {
                    role: line.role.name(),
                    item: line.item,
                    segments: line.segments().into_iter().map(segment).collect(),
                })
                .collect(),
        }
    }
}

impl ScreenPanel {
    fn frame(&self) -> ScreenFrame {
        ScreenFrame {
            ticket: self.ticket,
            name: self.manifest.name.clone(),
            version: self.manifest.version.clone(),
            help: self.manifest.help.clone(),
            windows: self.screen.windows.iter().map(WindowFrame::from).collect(),
            keys: self
                .screen
                .keys
                .iter()
                .map(|key| KeyFrame {
                    slot: key.slot,
                    label: key.label.clone(),
                    description: key.description.clone(),
                    available: key.available,
                })
                .collect(),
            message: self.message.clone(),
            status: self.status.clone(),
            alert: self.alert.clone(),
            prompt: self.prompt.as_ref().map(|prompt| PromptFrame {
                kind: prompt.kind.name(),
                title: prompt.title.clone(),
                label: prompt.label.clone(),
                value: prompt.value.clone(),
                length: match prompt.kind {
                    PromptKind::Text => 0,
                    PromptKind::File => MAX_PROMPT_FILE_BYTES,
                    PromptKind::Store => self.derived.len(),
                },
            }),
            review: self.proposal.as_ref().map(|proposal| {
                let mut lines = self.screen.review.clone();
                if lines.is_empty() {
                    lines.push(format!("{} proposes a change", self.manifest.name));
                }
                lines.push(proposal.changed_runs(REVIEW_COLUMNS));
                lines
            }),
        }
    }

    /// The module stopped, so no key can reach it.
    fn stopped(&self, running: bool) -> bool {
        self.guest.is_none() && !running
    }

    /// Whether something of the page is open over the windows.
    fn covered(&self) -> bool {
        self.alert.is_some() || self.prompt.is_some() || self.proposal.is_some()
    }
}

impl<S: ByteSource> Session<S> {
    pub(in crate::session) fn screen_frame(&self) -> Option<ScreenFrame> {
        self.extension_screen.as_ref().map(|panel| panel.frame())
    }

    /// Whether F8 shows the screens of an extension, or why it cannot.
    pub(in crate::session) fn format_view(&mut self) -> bool {
        !matches!(self.editor.format_view(), Ok(None))
    }

    /// Show the first screen of the format view, in the instance that this
    /// file already has or in a new one.
    pub(in crate::session) fn open_format_view(&mut self) -> Result<(), Error> {
        let view =
            self.editor
                .format_view()
                .map_err(Error::Analysis)?
                .ok_or(Error::Unavailable(
                    "No extension shows the format of this file",
                ))?;
        if self.extension_run.is_some() {
            return Err(Error::Analysis("An extension is already running".into()));
        }
        let manifest = (0..self.extensions.len())
            .find_map(|index| match self.extensions.entry(index) {
                Some(Entry::Analysis(manifest)) if manifest.id == view.plugin.as_str() => {
                    Some(manifest.clone())
                }
                _ => None,
            })
            .ok_or(Error::Unavailable("The extension is no longer loaded"))?;
        let mut panel = Box::new(ScreenPanel {
            manifest,
            ticket: 0,
            guest: None,
            call: Call::Event,
            escapes: 0,
            screen: Screen::default(),
            size: self.screen_size(),
            prompt: None,
            derived: Vec::new(),
            proposal: None,
            after: After::default(),
            message: None,
            status: None,
            alert: None,
        });
        let kept = self
            .extension_screen_kept
            .take()
            .filter(|kept| kept.plugin == panel.manifest.id);
        self.extension_results = None;
        match kept {
            Some(kept) => {
                panel.guest = Some(kept.guest);
                self.call_screen(&mut panel, Call::Event, Analysis::first_screen)?;
            }
            None => self.start_screen(&panel)?,
        }
        self.show_panel(panel);
        self.step_screen_call()
    }

    /// Start an instance of the module with the budget of a screen.
    fn start_screen(&mut self, panel: &ScreenPanel) -> Result<(), Error> {
        let manifest = &panel.manifest;
        let given = Given {
            view: panel.size,
            screen: true,
            context: Some(plugin_context(
                &self.editor,
                0,
                abi2::FOCUS_EDITOR,
                panel.size,
            )),
            ..Given::default()
        };
        // A screen reads the file by itself, so it has no input to keep.
        let started = self.start_module(manifest, given)?;
        self.run_screen(&panel.manifest, started.analysis, started.revision);
        Ok(())
    }

    fn run_screen(
        &mut self,
        manifest: &AnalysisManifest,
        analysis: Analysis,
        revision: DocumentRevision,
    ) {
        self.extension_ticket = self.extension_ticket.wrapping_add(1);
        self.extension_run = Some(ExtensionRun {
            ticket: self.extension_ticket,
            manifest: manifest.clone(),
            revision,
            source: None,
            resident: None,
            screen: true,
            analysis,
            requests: Requests::default(),
        });
    }

    fn screen_size(&self) -> ViewSize {
        let cells = |count: usize| u16::try_from(count).unwrap_or(u16::MAX);
        ViewSize {
            columns: cells(self.columns),
            rows: cells(self.rows.saturating_add(EDITOR_ROWS)),
        }
    }

    /// Keep the screen under a new ticket, which tells the page to draw it.
    fn show_panel(&mut self, mut panel: Box<ScreenPanel>) {
        self.extension_ticket = self.extension_ticket.wrapping_add(1);
        panel.ticket = self.extension_ticket;
        self.extension_screen = Some(panel);
    }

    /// Prepare one call of the module on the document as it is now.
    fn call_screen(
        &mut self,
        panel: &mut ScreenPanel,
        kind: Call,
        call: impl FnOnce(&mut Analysis) -> bool,
    ) -> Result<(), Error> {
        self.editor.refresh_analysis();
        let revision = self.editor.document().revision()?;
        let guest = panel.guest.as_mut().ok_or(Error::Unavailable(STOPPED))?;
        guest.set_document(DocumentInfo {
            len: self.editor.document().len(),
            cursor: self.editor.cursor().get(),
        });
        guest.set_context(plugin_context(
            &self.editor,
            0,
            abi2::FOCUS_EDITOR,
            panel.size,
        ));
        guest.set_banks(&self.editor.selected_banks(&panel.manifest.id));
        if !call(guest) {
            return Err(Error::Unavailable("The extension cannot take this now"));
        }
        panel.call = kind;
        if let Some(analysis) = panel.guest.take() {
            self.run_screen(&panel.manifest, *analysis, revision);
        }
        Ok(())
    }

    /// Run the calls of the open screen for a moment. Most of them end here,
    /// so the page gets the new screen with the answer to its request.
    fn step_screen_call(&mut self) -> Result<(), Error> {
        let started = decoder_clock();
        while let Some(run) = &self.extension_run {
            if !run.screen || run.analysis.wanted().is_some() {
                break;
            }
            let elapsed = decoder_clock().saturating_sub(started);
            if elapsed > QUICK {
                self.status = self.running_status();
                break;
            }
            let ticket = run.ticket;
            self.step_extension(ticket, elapsed.as_millis() as u32)?;
        }
        Ok(())
    }

    fn redraw_screen(&mut self, panel: &mut ScreenPanel) {
        let redraw = |guest: &mut Analysis| guest.screen_key(ScreenKeyPress::Redraw);
        if let Err(error) = self.call_screen(panel, Call::Redraw, redraw) {
            panel.alert.get_or_insert(error.to_string());
        }
    }

    /// Ask for the windows again when the page has another size.
    pub(in crate::session) fn fit_extension_screen(&mut self) {
        let size = self.screen_size();
        if self.extension_run.is_some() {
            return;
        }
        let Some(mut panel) = self
            .extension_screen
            .take_if(|panel| panel.guest.is_some() && panel.size != size)
        else {
            return;
        };
        panel.size = size;
        self.redraw_screen(&mut panel);
        self.show_panel(panel);
        if let Err(error) = self.step_screen_call() {
            self.error(error);
        }
    }

    /// Show what the module answered, or why it did not.
    pub(super) fn finish_screen_run(
        &mut self,
        analysis: Analysis,
        revision: DocumentRevision,
        result: Result<Report, Rejection>,
    ) -> Result<(), Error> {
        if self.status.ends_with("· Esc cancels") {
            self.status.clear();
        }
        let Some(mut panel) = self.extension_screen.take() else {
            return Ok(());
        };
        match result {
            Ok(report) => {
                panel.guest = Some(Box::new(analysis));
                self.show_screen(panel, report, revision);
            }
            Err(error) => self.stop_screen(panel, format!("Extension: {error}. {STOPPED}")),
        }
        Ok(())
    }

    /// The user stopped a call of the open screen.
    pub(super) fn cancel_screen_run(&mut self) {
        if let Some(panel) = self.extension_screen.take() {
            self.stop_screen(panel, format!("Canceled. {STOPPED}"));
        }
    }

    fn stop_screen(&mut self, mut panel: Box<ScreenPanel>, alert: String) {
        panel.alert = Some(alert);
        panel.prompt = None;
        panel.proposal = None;
        self.show_panel(panel);
    }

    /// Close the screen and keep the instance for the next F8.
    fn close_screen(&mut self, panel: ScreenPanel) {
        let plugin = panel.manifest.id;
        self.extension_screen_kept = panel.guest.map(|guest| KeptScreen { plugin, guest });
    }

    fn show_screen(
        &mut self,
        mut panel: Box<ScreenPanel>,
        report: Report,
        revision: DocumentRevision,
    ) {
        let mut screen = report.screen.unwrap_or_default();
        let alert = screen.alert.take().or(report.problem);
        if panel.call == Call::Redraw {
            if panel.alert.is_none() {
                panel.alert = alert;
            }
            if !screen.windows.is_empty() {
                panel.screen.windows = screen.windows;
                panel.screen.keys = screen.keys;
            }
            self.show_panel(panel);
            return;
        }
        let unchanged =
            screen.windows == panel.screen.windows && report.edited.is_none() && alert.is_none();
        // Escape leads out of a view whatever its module answers.
        if panel.call == Call::Escape
            && (panel.escapes >= MAX_ESCAPES
                || unchanged && screen.action.is_none() && screen.prompt.is_none())
        {
            self.close_screen(*panel);
            return;
        }
        panel.alert = alert;
        panel.message = screen.message.take();
        panel.after = After {
            action: screen.action.take(),
            notice: screen.notice.take(),
        };
        panel.derived = report.derived.unwrap_or_default();
        panel.prompt = screen.prompt.take();
        // A reply that leaves the view has no windows of its own.
        if !screen.windows.is_empty() {
            panel.screen = screen;
        }
        match report.edited {
            Some(edited) => self.review_screen_edit(panel, edited, revision),
            None => self.finish_screen_action(panel, None),
        }
    }

    /// Check proposed bytes like every other extension edit: by the user's
    /// decision about this module, or in a review.
    fn review_screen_edit(
        &mut self,
        mut panel: Box<ScreenPanel>,
        edited: Edited,
        revision: DocumentRevision,
    ) {
        let discarded = |reason: &str| Some(format!("Proposed changes discarded: {reason}"));
        let proposal = match self.editor.extension_edit_blocker(&panel.manifest) {
            Some(reason) => Err(discarded(reason)),
            None => ProposedEdit::new(
                self.editor.document_mut(),
                FileOffset::new(0),
                revision,
                Vec::new(),
                edited,
            )
            .map_err(|error| discarded(&error.to_string())),
        };
        let decision = self
            .extension_grants
            .decision(&panel.manifest, Permission::Edits);
        match (proposal, decision) {
            (Ok(Some(proposal)), Some(Decision::Allow)) => {
                self.apply_screen_edit(panel, &proposal);
                return;
            }
            (Ok(Some(_)), Some(Decision::Deny)) => {
                panel.alert = discarded("edits denied");
                self.redraw_screen(&mut panel);
            }
            (Ok(Some(proposal)), None) => panel.proposal = Some(proposal),
            (Ok(None), _) => panel.message = Some("No byte changed".into()),
            (Err(alert), _) => {
                panel.alert = alert;
                self.redraw_screen(&mut panel);
            }
        }
        self.show_panel(panel);
    }

    fn apply_screen_edit(&mut self, mut panel: Box<ScreenPanel>, proposal: &ProposedEdit) {
        self.capture_viewport();
        if let Err(error) = self.editor.apply_extension_field_edit(proposal) {
            panel.alert = Some(error.to_string());
            self.redraw_screen(&mut panel);
            self.show_panel(panel);
            return;
        }
        self.low_nibble = false;
        self.ascii_input = false;
        let staged = panel
            .after
            .notice
            .take()
            .unwrap_or_else(|| format!("{} · F9 saves · Undo reverts", proposal.staged()));
        self.finish_screen_action(panel, Some(staged));
    }

    /// Do what the module asked for after its reply. `staged` is what to say
    /// about bytes that just changed; the document keeps them whether or not
    /// the action succeeds.
    fn finish_screen_action(&mut self, mut panel: Box<ScreenPanel>, staged: Option<String>) {
        let After { action, notice } = std::mem::take(&mut panel.after);
        let Some(action) = action else {
            if staged.is_some() {
                panel.status = staged;
                self.redraw_screen(&mut panel);
            } else {
                panel.status = notice;
            }
            self.show_panel(panel);
            return;
        };
        let done = self
            .editor
            .check_screen_action(&panel.manifest.id, action)
            .and_then(|()| self.screen_action(action));
        match (done, staged) {
            (Ok(()), staged) if matches!(action, ScreenAction::Bank { .. }) => {
                panel.status = staged.or(notice);
                self.redraw_screen(&mut panel);
                self.show_panel(panel);
            }
            (Ok(()), staged) => {
                self.close_screen(*panel);
                if action == ScreenAction::Header {
                    self.own_header = true;
                }
                if let Some(text) = staged.or(notice) {
                    self.status = text;
                }
            }
            (Err(error), Some(staged)) => {
                self.close_screen(*panel);
                self.status = format!("{staged}. {error}");
            }
            (Err(error), None) => {
                panel.alert = Some(error.to_string());
                self.redraw_screen(&mut panel);
                self.show_panel(panel);
            }
        }
    }

    fn screen_action(&mut self, action: ScreenAction) -> Result<(), Error> {
        let mode = match action {
            ScreenAction::Close | ScreenAction::Header => return Ok(()),
            ScreenAction::Bank { slot, bank } => {
                return self.dispatch(Command::SelectBank { slot, bank });
            }
            ScreenAction::Mark(range) => {
                self.dispatch(Command::SetMode(ViewMode::Hex))?;
                self.dispatch(Command::SelectFileBlock(range))?;
                self.top = range.offset.get();
                return Ok(());
            }
            ScreenAction::Offset(offset, mode) => {
                self.dispatch(Command::GotoFileTarget(offset))?;
                mode
            }
            ScreenAction::Address(address, mode) => {
                self.dispatch(Command::GotoVirtual(address))?;
                mode
            }
        };
        match mode {
            JumpMode::Keep => {}
            JumpMode::Hex => self.dispatch(Command::SetMode(ViewMode::Hex))?,
            JumpMode::Code => self.dispatch(Command::SetMode(ViewMode::Code))?,
        }
        self.top = self.editor.cursor().get();
        self.low_nibble = false;
        Ok(())
    }

    /// Take the open screen if the page still shows it.
    fn take_screen(&mut self, ticket: Option<u32>) -> Result<Box<ScreenPanel>, Error> {
        self.extension_screen
            .take_if(|panel| ticket.is_none_or(|ticket| panel.ticket == ticket))
            .ok_or(Error::Unavailable("The view changed; try again"))
    }

    pub(in crate::session) fn screen_event(
        &mut self,
        ticket: u32,
        event: ScreenEvent,
    ) -> Result<(), Error> {
        // Keys go to the screen in the order they were typed, whatever the
        // page showed when each of them was sent. The rest names something
        // that only one screen has.
        let ticket = (!matches!(event, ScreenEvent::Key { .. })).then_some(ticket);
        let mut panel = self.take_screen(ticket)?;
        let result = match event {
            ScreenEvent::Key { key } => self.screen_key(&mut panel, &key),
            ScreenEvent::Item { item, open } => {
                let press = if open {
                    ScreenKeyPress::Open(item)
                } else {
                    ScreenKeyPress::Select(item)
                };
                self.press_screen(&mut panel, Call::Event, press)
            }
            ScreenEvent::Answer { text } => self.answer_prompt(&mut panel, &text),
            ScreenEvent::Stored => match panel.prompt.take() {
                Some(prompt) if prompt.kind == PromptKind::Store => {
                    panel.derived = Vec::new();
                    let stored = ScreenKeyPress::Stored(prompt.id);
                    self.press_screen(&mut panel, Call::Event, stored)
                }
                prompt => {
                    panel.prompt = prompt;
                    Err(Error::Unavailable("The view stores no data now"))
                }
            },
            ScreenEvent::Dismiss => {
                if panel.alert.take().is_none() {
                    panel.prompt = None;
                    panel.derived = Vec::new();
                } else if panel.stopped(self.extension_run.is_some()) {
                    // The module is gone, and the view with it.
                    return Ok(());
                }
                Ok(())
            }
        };
        self.show_panel(panel);
        result?;
        self.step_screen_call()
    }

    fn screen_key(&mut self, panel: &mut ScreenPanel, key: &str) -> Result<(), Error> {
        if panel.covered() {
            return Ok(());
        }
        let key = ScreenKeyPress::named(key)
            .ok_or(Error::Unavailable("Extension views do not take this key"))?;
        if let ScreenKeyPress::Function(slot) = key {
            let mut keys = panel.screen.keys.iter();
            match keys.find(|declared| declared.slot == slot) {
                Some(declared) if declared.available => {}
                Some(declared) => {
                    panel.alert = Some(declared.description.clone());
                    return Ok(());
                }
                None => return Ok(()),
            }
        }
        let kind = if key == ScreenKeyPress::Escape {
            Call::Escape
        } else {
            Call::Event
        };
        self.press_screen(panel, kind, key)
    }

    fn press_screen(
        &mut self,
        panel: &mut ScreenPanel,
        kind: Call,
        press: ScreenKeyPress,
    ) -> Result<(), Error> {
        panel.message = None;
        panel.escapes = match kind {
            Call::Escape => panel.escapes.saturating_add(1),
            Call::Event | Call::Redraw => 0,
        };
        self.call_screen(panel, kind, |guest| guest.screen_key(press))
    }

    fn answer_prompt(&mut self, panel: &mut ScreenPanel, text: &str) -> Result<(), Error> {
        if !text.chars().all(is_screen_char) {
            return Err(Error::Unavailable(
                "The value has a character that no key types",
            ));
        }
        self.pass_answer(panel, PromptKind::Text, text.as_bytes().to_vec())
    }

    fn pass_answer(
        &mut self,
        panel: &mut ScreenPanel,
        kind: PromptKind,
        answer: Vec<u8>,
    ) -> Result<(), Error> {
        let id = panel
            .prompt
            .as_ref()
            .filter(|prompt| prompt.kind == kind)
            .map(|prompt| prompt.id)
            .ok_or(Error::Unavailable("The view asks for something else now"))?;
        self.call_screen(panel, Call::Event, |guest| guest.screen_answer(id, answer))?;
        panel.prompt = None;
        panel.message = None;
        panel.escapes = 0;
        Ok(())
    }

    /// Pass the bytes of a file that the user chose for the open prompt.
    pub(crate) fn answer_screen_file(&mut self, ticket: u32, bytes: Vec<u8>) {
        self.status.clear();
        self.request_failed = false;
        let answered = self.take_screen(Some(ticket)).and_then(|mut panel| {
            let passed = if bytes.len() > MAX_PROMPT_FILE_BYTES {
                Err(Error::Unavailable("The file has more than 1 MiB"))
            } else {
                self.pass_answer(&mut panel, PromptKind::File, bytes)
            };
            self.show_panel(panel);
            passed?;
            self.step_screen_call()
        });
        if let Err(error) = answered {
            self.error(error);
        }
    }

    /// The data that a store prompt offers as a new file.
    pub(super) fn screen_output(&self, ticket: u32) -> Option<&[u8]> {
        self.extension_screen
            .as_ref()
            .filter(|panel| panel.ticket == ticket)
            .filter(|panel| {
                let prompt = panel.prompt.as_ref();
                prompt.is_some_and(|prompt| prompt.kind == PromptKind::Store)
            })
            .map(|panel| panel.derived.as_slice())
    }

    /// Whether this ticket is of a screen whose proposal the user reviews.
    pub(super) fn reviews_screen(&self, ticket: u32) -> bool {
        self.extension_screen
            .as_ref()
            .is_some_and(|panel| panel.ticket == ticket && panel.proposal.is_some())
    }

    /// Apply or discard the reviewed bytes, and record the decision for later
    /// proposals of the module if it has a wider scope.
    pub(super) fn decide_screen_edit(
        &mut self,
        ticket: u32,
        decision: Decision,
        scope: DecisionScope,
    ) -> Result<(), Error> {
        let mut panel = self.take_screen(Some(ticket))?;
        let manifest = panel.manifest.clone();
        if let Err(error) = self.record_decision(&manifest, Permission::Edits, decision, scope) {
            self.extension_screen = Some(panel);
            return Err(error);
        }
        let Some(proposal) = panel.proposal.take() else {
            self.extension_screen = Some(panel);
            return Ok(());
        };
        if decision == Decision::Allow {
            self.apply_screen_edit(panel, &proposal);
        } else {
            panel.after = After::default();
            if scope != DecisionScope::Once {
                panel.message = Some("Changes discarded; edits denied".into());
            }
            self.redraw_screen(&mut panel);
            self.show_panel(panel);
        }
        self.step_screen_call()
    }
}

#[cfg(test)]
mod tests;
