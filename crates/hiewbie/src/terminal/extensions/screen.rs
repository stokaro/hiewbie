//! The screens of a format view (ADR 0015).
//!
//! F8 opens the screen that the module describes, and each key is one call of
//! the module, whose reply replaces the screen. The host draws the windows in
//! the forms of HIEW 8.63 and owns everything the module cannot decide: the
//! text fields, the files, the review of proposed bytes, Help and a way out.
//! The instance stays while the document is open, so a module keeps what it
//! learned, such as a loaded profile, when the user closes the screen.

use hiewbie_core::extension_screen::{
    JumpMode, LineRole, MAX_PROMPT_FILE_BYTES, PartStyle, PromptKind, Screen, ScreenAction,
    ScreenKey, ScreenLine, ScreenPrompt, ScreenWindow, WindowForm, is_screen_char,
};
use hiewbie_core::extensions::{AnalysisManifest, Decision, Edited, Permission, ProposedEdit};
use hiewbie_core::{ByteSource, Command, DocumentRevision, FileOffset, ViewMode};
use hiewbie_plugin::{Analysis, DocumentInfo, Given, News, Rejection, Report, ScreenKeyPress};
use hiewbie_plugin::{ViewSize, abi2, context as plugin_context};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::{Margin, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};

use std::path::PathBuf;
use std::time::Duration;

use super::super::analysis::AnalysisPage;
use super::super::field::TextField;
use super::super::help::{Help, HelpTopic};
use super::super::modal_keys::{self, Bar, NamedKey};
use super::super::mouse::{ListFrame, ListGesture};
use super::super::render::{
    BASE, DialogSurface, ERROR_PANEL, FOCUSED_ROW, HEADER, PANEL, centered_table,
    dimmed_dialog_layout, render_compact_alert, row,
};
use super::super::{Dialog, Ui, UiAction, escaped_text, is_control_char};
use super::{ExtensionAction, HELP_KEYS, REVIEW_KEYS};
use crate::extension_run::{Outside, PendingRun, RunError, read_argument_file};
use crate::settings::cursor::CaretMode;

/// The colors of HIEW's header editor and of its cyan lists.
const LIST_ROW: Style = HEADER.fg(Color::Blue);
const EDIT_FRAME: Style = Style::new().fg(Color::Black).bg(Color::Magenta);
const EDIT_ROW: Style = EDIT_FRAME.fg(Color::White);

const STOPPED: &str = "Press F8 to open the view again";
/// Esc closes a screen that answers it this many times in a row with yet
/// another screen, so that no module can keep the user in its view.
const MAX_ESCAPES: u8 = 16;
/// The columns of a review inside its frame, less a margin on each side.
const REVIEW_COLUMNS: usize = 56;

/// The instance of a module whose screen is closed.
pub(in crate::terminal) struct KeptScreen {
    pub(super) plugin: String,
    guest: Box<Analysis>,
}

/// What the current call of the module is for.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Call {
    /// The first screen, a key or an answer. The whole reply counts.
    #[default]
    Event,
    Escape,
    /// The host needs the windows again. Only they and the keys count, so a
    /// module cannot act without the user.
    Redraw,
}

/// What follows a reply, or the review of the bytes it proposes.
#[derive(Default)]
struct After {
    action: Option<ScreenAction>,
    notice: Option<String>,
}

pub(in crate::terminal) struct ScreenPanel {
    pub(super) manifest: AnalysisManifest,
    /// `None` while a call runs, and after a failed one.
    guest: Option<Box<Analysis>>,
    pub(super) pending: Option<Box<PendingRun>>,
    call: Call,
    escapes: u8,
    screen: Screen,
    size: ViewSize,
    prompt: Option<(ScreenPrompt, TextField)>,
    /// The data for a store prompt.
    derived: Vec<u8>,
    proposal: Option<ProposedEdit>,
    after: After,
    message: Option<String>,
    /// What the module or the host says on the status row while the screen is
    /// open.
    status: Option<String>,
    alert: Option<String>,
    /// The review, or the reason why the module stopped, was on the screen.
    seen: bool,
    pub(in crate::terminal) help: Option<Help>,
}

impl ScreenPanel {
    fn new(manifest: AnalysisManifest, size: ViewSize) -> Self {
        Self {
            manifest,
            guest: None,
            pending: None,
            call: Call::Event,
            escapes: 0,
            screen: Screen::default(),
            size,
            prompt: None,
            derived: Vec::new(),
            proposal: None,
            after: After::default(),
            message: None,
            status: None,
            alert: None,
            seen: false,
            help: None,
        }
    }

    /// The module stopped, so no key can reach it.
    fn stopped(&self) -> bool {
        self.guest.is_none() && self.pending.is_none()
    }

    pub(in crate::terminal) fn caret_mode(&self) -> CaretMode {
        self.prompt
            .as_ref()
            .map_or(CaretMode::Overwrite, |(_, field)| field.caret_mode())
    }

    pub(in crate::terminal) fn paste_limit(&self) -> Option<usize> {
        if self.help.is_some() || self.alert.is_some() {
            return None;
        }
        self.prompt.as_ref().map(|(_, field)| field.limit())
    }

    pub(in crate::terminal) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.alert.is_none()
            && let Some((_, field)) = &mut self.prompt
            && let Err(error) = field.paste(data)
        {
            self.alert = Some(error.into());
        }
    }

    /// The function keys of the module, which work while its windows have
    /// the keyboard.
    fn keys(&self) -> &[ScreenKey] {
        if self.alert.is_some() || self.prompt.is_some() || self.proposal.is_some() {
            &[]
        } else {
            &self.screen.keys
        }
    }

    fn named_keys(&self) -> Vec<NamedKey> {
        self.keys()
            .iter()
            .map(|key| NamedKey {
                key: KeyEvent::new(KeyCode::F(key.slot), KeyModifiers::NONE),
                label: key.label.clone(),
                description: key.description.clone(),
                available: key.available,
            })
            .collect()
    }

    pub(in crate::terminal) fn render_functions(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        modifiers: KeyModifiers,
    ) {
        if self.alert.is_none() && self.proposal.is_some() {
            modal_keys::render_layer(frame, area, REVIEW_KEYS, Bar::Wide, modifiers);
            return;
        }
        let bindings: &[_] = if self.alert.is_some() || self.prompt.is_some() {
            &[]
        } else {
            HELP_KEYS
        };
        modal_keys::render_named(
            frame,
            area,
            bindings,
            &self.named_keys(),
            Bar::Wide,
            modifiers,
        );
    }

    /// Draw the windows, and over them what the host asks or says.
    pub(in crate::terminal) fn render(&self, frame: &mut Frame<'_>, area: Rect) -> ListFrame {
        if let Some(status) = &self.status {
            render_status(frame, area, status);
        }
        let mut targets = ListFrame::default();
        for window in &self.screen.windows {
            targets = render_window(frame, area, window);
        }
        if let Some((prompt, field)) = &self.prompt {
            let active = self.help.is_none() && self.alert.is_none();
            targets = render_prompt(frame, area, prompt, field, active);
        } else if let Some(proposal) = &self.proposal {
            targets = self.render_review(frame, area, proposal);
        }
        if let Some(alert) = &self.alert {
            return render_alert(frame, area, alert);
        }
        if let Some(message) = &self.message {
            render_message(frame, area, message);
        }
        targets
    }

    /// What the module says about its change, and the bytes that change.
    fn render_review(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        proposal: &ProposedEdit,
    ) -> ListFrame {
        let mut lines = self.screen.review.clone();
        if lines.is_empty() {
            lines.push(format!(
                " {} proposes a change",
                escaped_text(&self.manifest.name)
            ));
        }
        lines.push(format!(" {}", proposal.changed_runs(REVIEW_COLUMNS)));
        let height = lines.len() as u16 + 4;
        let surface = dimmed_dialog_layout(frame, area, 64, height, "", PANEL);
        for (y, text) in lines.into_iter().enumerate() {
            draw_line(frame, surface.content, y, text.into(), PANEL);
        }
        ListFrame::close(surface.close)
    }
}

fn draw_line(frame: &mut Frame<'_>, area: Rect, y: usize, text: Line<'_>, style: Style) {
    if y < usize::from(area.height) && area.width != 0 {
        frame.render_widget(Paragraph::new(text).style(style), row(area, y as u16));
    }
}

/// The color of a line of a window of this form.
const fn role_style(form: WindowForm, role: LineRole) -> Style {
    match (role, form) {
        (LineRole::Selected, _) => FOCUSED_ROW,
        (_, WindowForm::Dialog) => PANEL,
        (LineRole::Plain, WindowForm::Fields) => EDIT_ROW,
        (LineRole::Heading, WindowForm::Fields) => EDIT_FRAME,
        (LineRole::Plain, WindowForm::Table | WindowForm::List) => LIST_ROW,
        (LineRole::Heading, WindowForm::Table | WindowForm::List) => HEADER,
    }
}

fn part_style(form: WindowForm, line: Style, part: PartStyle) -> Style {
    let rgb = |[red, green, blue]: [u8; 3]| Color::Rgb(red, green, blue);
    match part {
        PartStyle::Role(role) => role_style(form, role),
        PartStyle::Colors { text, background } => {
            let style = text.map_or(line, |color| line.fg(rgb(color)));
            background.map_or(style, |color| style.bg(rgb(color)))
        }
    }
}

fn styled_line(form: WindowForm, line: &ScreenLine) -> (Line<'static>, Style) {
    let style = role_style(form, line.role);
    let spans = line
        .segments()
        .into_iter()
        .map(|(text, part)| match part {
            Some(part) => Span::styled(text, part_style(form, style, part)),
            None => Span::raw(text),
        })
        .collect::<Vec<_>>();
    (Line::from(spans), style)
}

fn window_surface(frame: &mut Frame<'_>, area: Rect, window: &ScreenWindow) -> DialogSurface {
    let (width, height) = (window.columns, window.rows);
    let title = Line::from(window.title.as_str());
    match window.form {
        WindowForm::Dialog => {
            dimmed_dialog_layout(frame, area, width, height, title.centered(), PANEL)
        }
        WindowForm::Fields => {
            let mut surface =
                dimmed_dialog_layout(frame, area, width, height, title.centered(), EDIT_FRAME);
            surface.content = surface.content.inner(Margin::new(1, 0));
            surface
        }
        WindowForm::Table => centered_table(
            frame,
            area,
            width,
            height,
            title,
            window.bottom.as_str().into(),
        ),
        WindowForm::List => centered_table(
            frame,
            area,
            width,
            height,
            title.centered(),
            Line::default(),
        ),
    }
}

/// Draw a window. A click names one of its lines.
fn render_window(frame: &mut Frame<'_>, area: Rect, window: &ScreenWindow) -> ListFrame {
    let surface = window_surface(frame, area, window);
    let body = surface.content;
    for (y, line) in window.lines.iter().enumerate() {
        let (text, style) = styled_line(window.form, line);
        let cut = window.form == WindowForm::Fields && text.width() > usize::from(body.width);
        draw_line(frame, body, y, text, style);
        // HIEW's header list says when a row is longer than the screen shows.
        if cut && y < usize::from(body.height) && body.width != 0 {
            let last = Rect::new(body.right() - 1, body.y + y as u16, 1, 1);
            frame.render_widget(Paragraph::new("\u{2192}").style(style), last);
        }
    }
    ListFrame::list(surface.close, body, 0..window.lines.len())
}

fn render_prompt(
    frame: &mut Frame<'_>,
    area: Rect,
    prompt: &ScreenPrompt,
    field: &TextField,
    active: bool,
) -> ListFrame {
    let title = Line::from(prompt.title.as_str()).centered();
    let surface = dimmed_dialog_layout(frame, area, prompt.columns, 5, title, PANEL);
    let body = surface.content.inner(Margin::new(1, 0));
    let mut input = Rect {
        height: body.height.min(1),
        ..body
    };
    if !prompt.label.is_empty() {
        draw_line(frame, body, 0, format!("{}:", prompt.label).into(), PANEL);
        let label = u16::try_from(prompt.label.chars().count()).unwrap_or(u16::MAX);
        let skip = label.saturating_add(2).min(body.width.saturating_sub(2));
        input.x += skip;
        input.width -= skip;
    }
    if !input.is_empty() {
        field.render(frame, input, active, true);
    }
    ListFrame::close(surface.close)
}

fn render_alert(frame: &mut Frame<'_>, area: Rect, alert: &str) -> ListFrame {
    if alert.chars().count() <= 42 && area.width >= 48 {
        return ListFrame::close(render_compact_alert(frame, area, alert));
    }
    let surface = dimmed_dialog_layout(frame, area, 74, 7, "", ERROR_PANEL);
    frame.render_widget(
        Paragraph::new(alert)
            .centered()
            .style(ERROR_PANEL)
            .wrap(Wrap { trim: true }),
        surface.content,
    );
    ListFrame::close(surface.close)
}

/// The status row, as every header list has it.
fn render_status(frame: &mut Frame<'_>, area: Rect, status: &str) {
    if area.height < 2 || area.width < 2 {
        return;
    }
    let row = Rect::new(area.x + 1, area.bottom() - 2, area.width - 1, 1);
    frame.render_widget(Clear, row);
    let style = BASE.fg(Color::Yellow);
    frame.render_widget(Paragraph::new(status).style(style), row);
}

fn render_message(frame: &mut Frame<'_>, area: Rect, message: &str) {
    let width = u16::try_from(message.chars().count())
        .unwrap_or(u16::MAX)
        .saturating_add(2)
        .min(area.width);
    let bar = Rect {
        x: area.x + (area.width - width) / 2,
        width,
        height: area.height.saturating_sub(1),
        ..area
    };
    let line = usize::from(area.height.saturating_sub(2));
    draw_line(frame, bar, line, format!(" {message} ").into(), FOCUSED_ROW);
}

/// The key that the module gets, `None` for one that it does not.
fn pressed(key: KeyEvent) -> Option<ScreenKeyPress> {
    if !matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) {
        return None;
    }
    Some(match key.code {
        KeyCode::Enter => ScreenKeyPress::Enter,
        KeyCode::Tab => ScreenKeyPress::Tab,
        KeyCode::Up => ScreenKeyPress::Up,
        KeyCode::Down => ScreenKeyPress::Down,
        KeyCode::Left => ScreenKeyPress::Left,
        KeyCode::Right => ScreenKeyPress::Right,
        KeyCode::PageUp => ScreenKeyPress::PageUp,
        KeyCode::PageDown => ScreenKeyPress::PageDown,
        KeyCode::Home => ScreenKeyPress::Home,
        KeyCode::End => ScreenKeyPress::End,
        KeyCode::Char(character @ ' '..='~') => ScreenKeyPress::Char(character),
        _ => return None,
    })
}

fn is_escape(key: KeyEvent) -> bool {
    key.code == KeyCode::Esc || is_control_char(key, 'c')
}

impl<S: ByteSource> Ui<S> {
    /// Show the first screen of a module, in the instance that this document
    /// already has or in a new one.
    pub(super) fn open_screen(&mut self, manifest: &AnalysisManifest) {
        let mut panel = Box::new(ScreenPanel::new(
            manifest.clone(),
            self.extension_screen_size,
        ));
        let kept = self
            .extension_screen
            .take()
            .filter(|kept| kept.plugin == manifest.id);
        let opened = match kept {
            Some(kept) => {
                panel.guest = Some(kept.guest);
                self.call_screen(&mut panel, Call::Event, Analysis::first_screen)
            }
            None => self.start_screen(&mut panel),
        };
        if let Err(error) = opened {
            panel.alert = Some(error);
        }
        self.dialog = Some(Dialog::Screen(panel));
    }

    fn start_screen(&mut self, panel: &mut ScreenPanel) -> Result<(), String> {
        let given = Given {
            view: panel.size,
            screen: true,
            ..Given::default()
        };
        let mut run = self.prepare_run(&panel.manifest, given, None)?;
        // The panel has the manifest, and the progress window should appear
        // only when the module takes a moment.
        run.source = None;
        panel.pending = Some(Box::new(run));
        Ok(())
    }

    /// Make one call of the module on the document as it is now.
    fn call_screen(
        &mut self,
        panel: &mut ScreenPanel,
        kind: Call,
        call: impl FnOnce(&mut Analysis) -> bool,
    ) -> Result<(), String> {
        let revision = self.document_revision()?;
        let guest = panel.guest.as_mut().ok_or(STOPPED)?;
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
            return Err("The extension cannot take this now".into());
        }
        panel.call = kind;
        panel.pending = panel.guest.take().map(|analysis| {
            Box::new(PendingRun {
                analysis,
                revision,
                source: None,
                resident: None,
                outside: Outside::default(),
                spent: Duration::ZERO,
                news: News::default(),
            })
        });
        Ok(())
    }

    fn document_revision(&mut self) -> Result<DocumentRevision, String> {
        self.editor.refresh_analysis();
        self.editor
            .document()
            .revision()
            .map_err(|error| error.to_string())
    }

    fn redraw_screen(&mut self, panel: &mut ScreenPanel) {
        let redraw = |guest: &mut Analysis| guest.screen_key(ScreenKeyPress::Redraw);
        if let Err(error) = self.call_screen(panel, Call::Redraw, redraw) {
            panel.alert.get_or_insert(error);
        }
    }

    /// Ask for the windows again when the terminal has another size.
    pub(super) fn fit_screen(&mut self, area: Rect) {
        let size = ViewSize {
            columns: area.width,
            rows: area.height,
        };
        self.extension_screen_size = size;
        let Some(Dialog::Screen(mut panel)) = self
            .dialog
            .take_if(|dialog| matches!(dialog, Dialog::Screen(_)))
        else {
            return;
        };
        if panel.pending.is_none() && panel.guest.is_some() && panel.size != size {
            panel.size = size;
            self.redraw_screen(&mut panel);
        }
        self.dialog = Some(Dialog::Screen(panel));
    }

    /// Close the screen and keep the instance for the next F8.
    fn close_screen(&mut self, panel: ScreenPanel) {
        let plugin = panel.manifest.id;
        self.extension_screen = panel.guest.map(|guest| KeptScreen { plugin, guest });
    }

    /// Show what the module answered.
    pub(super) fn finish_screen_run(
        &mut self,
        run: PendingRun,
        result: Option<Result<Report, RunError>>,
    ) {
        let Some(Dialog::Screen(mut panel)) = self
            .dialog
            .take_if(|dialog| matches!(dialog, Dialog::Screen(_)))
        else {
            return;
        };
        let PendingRun {
            analysis, revision, ..
        } = run;
        match result {
            Some(Ok(report)) => {
                panel.guest = Some(analysis);
                self.show_screen(panel, report, revision);
                return;
            }
            None | Some(Err(RunError::Plugin(Rejection::Canceled))) => {
                panel.alert = Some(format!("Canceled. {STOPPED}"));
            }
            Some(Err(failure)) => panel.alert = Some(format!("{failure}. {STOPPED}")),
        }
        panel.prompt = None;
        panel.proposal = None;
        panel.seen = false;
        self.dialog = Some(Dialog::Screen(panel));
    }

    /// Whether a review, or the reason why the module stopped, goes on the
    /// screen now. Keys typed before it must not answer it, and must not reach
    /// the file behind a view that is gone.
    pub(in crate::terminal) fn screen_asks(&mut self) -> bool {
        let Some(Dialog::Screen(panel)) = &mut self.dialog else {
            return false;
        };
        (panel.proposal.is_some() || panel.stopped()) && !std::mem::replace(&mut panel.seen, true)
    }

    fn show_screen(
        &mut self,
        mut panel: Box<ScreenPanel>,
        report: Report,
        revision: DocumentRevision,
    ) {
        let mut screen = report.screen.unwrap_or_default();
        let alert = screen
            .alert
            .take()
            .or_else(|| report.problem.as_deref().map(escaped_text));
        if panel.call == Call::Redraw {
            if panel.alert.is_none() {
                panel.alert = alert;
            }
            if !screen.windows.is_empty() {
                panel.screen.windows = screen.windows;
                panel.screen.keys = screen.keys;
            }
            self.dialog = Some(Dialog::Screen(panel));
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
        panel.prompt = screen.prompt.take().map(|prompt| {
            let field = prompt_field(&prompt);
            (prompt, field)
        });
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
                panel.alert = discarded("edits denied until unload");
                self.redraw_screen(&mut panel);
            }
            (Ok(Some(proposal)), None) => {
                panel.proposal = Some(proposal);
                panel.seen = false;
            }
            (Ok(None), _) => panel.message = Some("No byte changed".into()),
            (Err(alert), _) => {
                panel.alert = alert;
                self.redraw_screen(&mut panel);
            }
        }
        self.dialog = Some(Dialog::Screen(panel));
    }

    fn apply_screen_edit(&mut self, mut panel: Box<ScreenPanel>, proposal: &ProposedEdit) {
        if let Err(error) = self.stage_edit(|editor| editor.apply_extension_field_edit(proposal)) {
            panel.alert = Some(error);
            self.redraw_screen(&mut panel);
            self.dialog = Some(Dialog::Screen(panel));
            return;
        }
        let staged = panel
            .after
            .notice
            .take()
            .unwrap_or_else(|| format!("{}; F9 saves, Ctrl+Z undoes", proposal.staged()));
        self.finish_screen_action(panel, Some(staged));
    }

    /// Do what the module asked for after its reply. `staged` is what to say
    /// about bytes that just changed; the document keeps them whether or not
    /// the action succeeds.
    fn finish_screen_action(&mut self, mut panel: Box<ScreenPanel>, staged: Option<String>) {
        let After { action, notice } = std::mem::take(&mut panel.after);
        let Some(action) = action else {
            if let Some(staged) = staged {
                panel.status = Some(staged);
                self.redraw_screen(&mut panel);
            } else {
                panel.status = notice;
            }
            self.dialog = Some(Dialog::Screen(panel));
            return;
        };
        let done = self
            .editor
            .check_screen_action(&panel.manifest.id, action)
            .map_err(|error| error.to_string())
            .and_then(|()| self.screen_action(action));
        match (done, staged) {
            (Ok(()), staged) => {
                if let ScreenAction::Bank { .. } = action {
                    panel.status = staged.or(notice);
                    self.redraw_screen(&mut panel);
                    self.dialog = Some(Dialog::Screen(panel));
                    return;
                }
                self.close_screen(*panel);
                if action == ScreenAction::Header {
                    self.open_analysis(AnalysisPage::Overview);
                }
                match staged.or(notice) {
                    Some(text) => self.notice(text),
                    None if action == ScreenAction::Close => self.hint("Dialog canceled"),
                    None => {}
                }
            }
            (Err(error), Some(staged)) => {
                self.close_screen(*panel);
                self.notice(format!("{staged}. {error}"));
            }
            (Err(error), None) => {
                panel.alert = Some(error);
                self.redraw_screen(&mut panel);
                self.dialog = Some(Dialog::Screen(panel));
            }
        }
    }

    fn screen_action(&mut self, action: ScreenAction) -> Result<(), String> {
        let mut dispatch = |command| {
            self.dispatch_checked(command)
                .map(|_| ())
                .map_err(|error| error.to_string())
        };
        let mode = match action {
            ScreenAction::Close | ScreenAction::Header => return Ok(()),
            ScreenAction::Bank { slot, bank } => {
                return dispatch(Command::SelectBank { slot, bank });
            }
            ScreenAction::Mark(range) => {
                dispatch(Command::SetMode(ViewMode::Hex))?;
                dispatch(Command::SelectFileBlock(range))?;
                self.top = range.offset.get();
                return Ok(());
            }
            ScreenAction::Offset(offset, mode) => {
                dispatch(Command::GotoFileTarget(offset))?;
                mode
            }
            ScreenAction::Address(address, mode) => {
                dispatch(Command::GotoVirtual(address))?;
                mode
            }
        };
        match mode {
            JumpMode::Keep => {}
            JumpMode::Hex => dispatch(Command::SetMode(ViewMode::Hex))?,
            JumpMode::Code => dispatch(Command::SetMode(ViewMode::Code))?,
        }
        self.top = self.editor.cursor().get();
        self.hex_unaligned = false;
        self.show_hex_message = false;
        Ok(())
    }

    /// The item that a line of the front window shows.
    fn clicked_item(&self, line: usize) -> Option<usize> {
        match &self.dialog {
            Some(Dialog::Screen(panel)) => panel.screen.windows.last()?.lines.get(line)?.item,
            _ => None,
        }
    }

    pub(in crate::terminal) fn screen_mouse(&mut self, gesture: ListGesture) -> Option<UiAction> {
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let press = match gesture {
            ListGesture::Select(line) => match self.clicked_item(line) {
                Some(item) => ScreenKeyPress::Select(item),
                None => return Some(UiAction::Continue),
            },
            ListGesture::Activate(line) => match self.clicked_item(line) {
                Some(item) => ScreenKeyPress::Open(item),
                None => return Some(UiAction::Continue),
            },
            ListGesture::Scroll(down) => {
                let code = if down { KeyCode::Down } else { KeyCode::Up };
                return Some(self.key(key(code)));
            }
            ListGesture::Close => return Some(self.key(key(KeyCode::Esc))),
        };
        let Some(Dialog::Screen(mut panel)) = self
            .dialog
            .take_if(|dialog| matches!(dialog, Dialog::Screen(_)))
        else {
            return None;
        };
        self.press_screen_key(&mut panel, Call::Event, press);
        self.dialog = Some(Dialog::Screen(panel));
        Some(UiAction::Continue)
    }

    fn press_screen_key(&mut self, panel: &mut ScreenPanel, kind: Call, press: ScreenKeyPress) {
        panel.message = None;
        panel.escapes = match kind {
            Call::Escape => panel.escapes.saturating_add(1),
            Call::Event | Call::Redraw => 0,
        };
        if let Err(error) = self.call_screen(panel, kind, |guest| guest.screen_key(press)) {
            panel.alert = Some(error);
        }
    }

    pub(in crate::terminal) fn screen_key(
        &mut self,
        mut panel: Box<ScreenPanel>,
        key: KeyEvent,
    ) -> UiAction {
        if panel.alert.take().is_some() {
            // The key only closes the alert, and the view with it when the
            // module is gone.
            if !panel.stopped() {
                self.dialog = Some(Dialog::Screen(panel));
            }
            return UiAction::Continue;
        }
        let Some(key) = Help::route_key(&mut panel.help, key) else {
            self.dialog = Some(Dialog::Screen(panel));
            return UiAction::Continue;
        };
        if let Some(proposal) = panel.proposal.take() {
            self.screen_review_key(panel, proposal, key);
            return UiAction::Continue;
        }
        if let Some((prompt, field)) = panel.prompt.take() {
            return self.screen_prompt_key(panel, prompt, field, key);
        }
        if modal_keys::action(HELP_KEYS, key).is_some() {
            let heading = format!("{} {}", panel.manifest.name, panel.manifest.version);
            panel.help = Some(
                Help::new(HelpTopic::ExtensionScreen)
                    .with_notes(escaped_text(&heading), &panel.manifest.help)
                    .with_named_keys(panel.named_keys()),
            );
        } else if is_escape(key) {
            if panel.stopped() {
                return UiAction::Continue;
            }
            self.press_screen_key(&mut panel, Call::Escape, ScreenKeyPress::Escape);
        } else if let KeyCode::F(slot) = key.code {
            let declared = panel.keys().iter().find(|declared| declared.slot == slot);
            match declared.filter(|_| key.modifiers.is_empty()) {
                Some(key) if key.available => {
                    let press = ScreenKeyPress::Function(slot);
                    self.press_screen_key(&mut panel, Call::Event, press);
                }
                Some(key) => panel.alert = Some(key.description.clone()),
                None => {}
            }
        } else if let Some(press) = pressed(key) {
            self.press_screen_key(&mut panel, Call::Event, press);
        }
        self.dialog = Some(Dialog::Screen(panel));
        UiAction::Continue
    }

    fn screen_review_key(
        &mut self,
        mut panel: Box<ScreenPanel>,
        proposal: ProposedEdit,
        key: KeyEvent,
    ) {
        let action = match modal_keys::action(REVIEW_KEYS, key) {
            Some(Ok(action)) => Some(action),
            _ => None,
        };
        let (decision, saved) = match action {
            Some(ExtensionAction::Help) => {
                panel.help = Some(Help::new(HelpTopic::ExtensionScreen).with_bindings(REVIEW_KEYS));
                (None, false)
            }
            Some(ExtensionAction::Allow) => (Some(Decision::Allow), false),
            Some(ExtensionAction::Always) => (Some(Decision::Allow), true),
            Some(ExtensionAction::Deny) => (Some(Decision::Deny), false),
            Some(ExtensionAction::Never) => (Some(Decision::Deny), true),
            _ => (None, false),
        };
        let recorded = match decision {
            None => Ok(()),
            Some(decision) if saved => {
                self.save_decision(&panel.manifest, Permission::Edits, decision)
            }
            Some(decision) => self
                .extension_grants
                .set(&panel.manifest, Permission::Edits, decision)
                .map_err(|error| error.to_string()),
        };
        if let Err(error) = recorded {
            panel.alert = Some(error);
            panel.proposal = Some(proposal);
        } else if decision == Some(Decision::Allow)
            || (key.code == KeyCode::Enter && key.modifiers.is_empty())
        {
            self.apply_screen_edit(panel, &proposal);
            return;
        } else if decision == Some(Decision::Deny) || is_escape(key) {
            panel.after = After::default();
            if decision.is_some() {
                panel.message = Some("Changes discarded; edits denied".into());
            }
            self.redraw_screen(&mut panel);
        } else {
            panel.proposal = Some(proposal);
        }
        self.dialog = Some(Dialog::Screen(panel));
    }

    fn screen_prompt_key(
        &mut self,
        mut panel: Box<ScreenPanel>,
        prompt: ScreenPrompt,
        mut field: TextField,
        key: KeyEvent,
    ) -> UiAction {
        if is_escape(key) {
            panel.derived = Vec::new();
        } else if key.code != KeyCode::Enter {
            if let Err(error) = field.edit(key) {
                panel.alert = Some(error.into());
            }
            panel.prompt = Some((prompt, field));
        } else {
            let text = field.text();
            let answer = match prompt.kind {
                PromptKind::Store => {
                    let path = PathBuf::from(text);
                    panel.prompt = Some((prompt, field));
                    self.dialog = Some(Dialog::Screen(panel));
                    return UiAction::SaveExtensionOutput {
                        path,
                        append: false,
                    };
                }
                PromptKind::File => read_argument_file(&text, MAX_PROMPT_FILE_BYTES)
                    .map_err(|error| format!("{}: {error}", prompt.label)),
                PromptKind::Text if text.chars().all(is_screen_char) => Ok(text.into_bytes()),
                PromptKind::Text => Err("The value has a character that no key types".into()),
            };
            panel.message = None;
            panel.escapes = 0;
            let answered = answer.and_then(|answer| {
                self.call_screen(&mut panel, Call::Event, |guest| {
                    guest.screen_answer(prompt.id, answer)
                })
            });
            if let Err(error) = answered {
                panel.alert = Some(error);
            }
        }
        self.dialog = Some(Dialog::Screen(panel));
        UiAction::Continue
    }

    /// The data that a store prompt writes to a new file.
    pub(super) fn screen_output(&self) -> Option<&[u8]> {
        match &self.dialog {
            Some(Dialog::Screen(panel)) => panel.prompt.is_some().then_some(&panel.derived),
            _ => None,
        }
    }

    /// The prompt wrote its file, or `saved` says why not and the prompt
    /// stays.
    pub(super) fn finish_screen_output(&mut self, saved: Result<(), String>) {
        let Some(Dialog::Screen(mut panel)) = self
            .dialog
            .take_if(|dialog| matches!(dialog, Dialog::Screen(_)))
        else {
            return;
        };
        match (saved, panel.prompt.take()) {
            (Ok(()), Some((prompt, _))) => {
                panel.derived = Vec::new();
                let stored = ScreenKeyPress::Stored(prompt.id);
                self.press_screen_key(&mut panel, Call::Event, stored);
            }
            (Err(error), prompt) => {
                panel.prompt = prompt;
                panel.alert = Some(escaped_text(&error));
            }
            (Ok(()), None) => {}
        }
        self.dialog = Some(Dialog::Screen(panel));
    }
}

fn prompt_field(prompt: &ScreenPrompt) -> TextField {
    match prompt.kind {
        PromptKind::Text => TextField::extension_argument(&prompt.value),
        PromptKind::File | PromptKind::Store if prompt.value.is_empty() => TextField::path(),
        // The reply was checked: the value is short and plain.
        PromptKind::File | PromptKind::Store => {
            TextField::prefilled_path(&prompt.value).unwrap_or_else(|_| TextField::path())
        }
    }
}
