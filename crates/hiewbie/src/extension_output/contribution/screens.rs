//! The format-view point without a terminal: the first screen of F8, the
//! `--extension-key` presses after it, and the bytes the module proposes.
//!
//! The keys follow the rules of the editor's own F8 host. A press that the
//! editor would not pass to the module ends the command, so a script never
//! goes on from a screen it did not expect.

use std::io::{self, Write};

use hiewbie::file;
use hiewbie_core::address_map::MapChoice;
use hiewbie_core::extension_screen::{
    LineRole, MAX_PROMPT_FILE_BYTES, PartStyle, PromptKind, Screen, ScreenAction, ScreenPrompt,
    ScreenWindow, is_screen_char,
};
use hiewbie_core::extensions::{ContributionPoint, ProposedEdit};
use hiewbie_core::{Command, Editor, FileOffset};
use hiewbie_plugin::{
    DocumentInfo, Given, Report, ScreenKeyPress, ViewSize, abi2, context as plugin_context,
};
use serde::Serialize;

use super::{
    Approval, Contribution, EditRow, FileSource, Module, PointRow, RangeRow, Request,
    allow_outside, write_copy,
};
use crate::extension_run::{PendingRun, read_argument_file};
use crate::startup::FileStartup;
use crate::terminal::escaped_text;

/// The most `--extension-key` options of one command.
pub(crate) const MAX_KEYS: usize = 256;
/// The screen that the module draws for, HIEW's 80 by 25.
const SIZE: ViewSize = ViewSize {
    columns: 80,
    rows: 25,
};

/// One `--extension-key`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Press {
    Key(ScreenKeyPress),
    /// `=TEXT`: the answer of the open prompt.
    Answer(String),
}

impl Press {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        if let Some(answer) = text.strip_prefix('=') {
            return Ok(Self::Answer(answer.to_owned()));
        }
        ScreenKeyPress::named(text)
            .map(Self::Key)
            .ok_or_else(|| {
                format!(
                    "--extension-key {} is not a key: use F2 to F12, Enter, Tab, Esc, Up, Down, Left, Right, PgUp, PgDn, Home, End, one character, or =TEXT for the answer of a prompt",
                    escaped_text(text)
                )
            })
    }

    fn name(&self) -> String {
        match self {
            Self::Answer(answer) => format!("={answer}"),
            Self::Key(key) => key.name(),
        }
    }
}

#[derive(Serialize)]
pub(super) struct ScreenRecords {
    contribution: PointRow,
    /// The keys that led to this screen.
    keys: Vec<String>,
    /// From back to front.
    windows: Vec<WindowRow>,
    function_keys: Vec<KeyRow>,
    message: Option<String>,
    /// The text of the red window that the next key would close.
    alert: Option<String>,
    prompt: Option<PromptRow>,
    /// What the editor would do now.
    action: Option<ActionRow>,
    notice: Option<String>,
    /// What the module says about the bytes it proposes.
    review: Vec<String>,
    proposed_edit: Option<EditRow>,
}

#[derive(Serialize)]
struct WindowRow {
    form: &'static str,
    title: String,
    bottom: String,
    lines: Vec<LineRow>,
}

#[derive(Serialize)]
struct LineRow {
    text: String,
    role: &'static str,
    item: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    parts: Vec<PartRow>,
}

/// The characters `start..end` of a line with a role or colors of their own.
#[derive(Serialize)]
struct PartRow {
    start: usize,
    end: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    background: Option<String>,
}

#[derive(Serialize)]
struct KeyRow {
    key: String,
    label: String,
    description: String,
    available: bool,
}

#[derive(Serialize)]
struct PromptRow {
    kind: &'static str,
    title: String,
    label: String,
    value: String,
    /// Bytes that a store prompt would write.
    #[serde(skip_serializing_if = "Option::is_none")]
    length: Option<usize>,
}

#[derive(Serialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
enum ActionRow {
    Close,
    Header,
    Offset { offset: String, mode: &'static str },
    Address { address: String, mode: &'static str },
    Mark(RangeRow),
}

impl From<&ScreenWindow> for WindowRow {
    fn from(window: &ScreenWindow) -> Self {
        let color = |color: Option<[u8; 3]>| {
            color.map(|[red, green, blue]| format!("{red:02x}{green:02x}{blue:02x}"))
        };
        Self {
            form: window.form.name(),
            title: window.title.clone(),
            bottom: window.bottom.clone(),
            lines: window
                .lines
                .iter()
                .map(|line| LineRow {
                    text: line.text.clone(),
                    role: line.role.name(),
                    item: line.item,
                    parts: line
                        .parts
                        .iter()
                        .map(|part| {
                            let (role, text_color, background) = match part.style {
                                PartStyle::Role(role) => (Some(role.name()), None, None),
                                PartStyle::Colors { text, background } => {
                                    (None, color(text), color(background))
                                }
                            };
                            PartRow {
                                start: part.start,
                                end: part.end,
                                role,
                                text_color,
                                background,
                            }
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

/// The view as the last reply left it.
#[derive(Default)]
struct Shown {
    screen: Screen,
    /// What a store prompt would write.
    derived: Vec<u8>,
}

impl Shown {
    /// Take a reply. One without windows leaves those of the last screen.
    fn update(&mut self, report: &mut Report) {
        let mut screen = report.screen.take().unwrap_or_default();
        if screen.windows.is_empty() {
            screen.windows = std::mem::take(&mut self.screen.windows);
            screen.keys = std::mem::take(&mut self.screen.keys);
        }
        self.screen = screen;
        self.derived = report.derived.take().unwrap_or_default();
    }
}

/// The module's instance for this command.
struct View<'a, 'b> {
    module: &'a Module<'b>,
    run: PendingRun,
    what: String,
    shown: Shown,
}

impl View<'_, '_> {
    /// Make one call on the document and the banks as they are now.
    fn call(
        &mut self,
        editor: &mut Editor<FileSource>,
        press: Option<ScreenKeyPress>,
        answer: Option<(u16, Vec<u8>)>,
    ) -> Result<Report, String> {
        editor.refresh_analysis();
        let guest = &mut self.run.analysis;
        guest.set_document(DocumentInfo {
            len: editor.document().len(),
            cursor: editor.cursor().get(),
        });
        guest.set_context(plugin_context(editor, 0, abi2::FOCUS_EDITOR, SIZE));
        guest.set_banks(&editor.selected_banks(&self.module.manifest.id));
        let taken = match (press, answer) {
            (Some(press), _) => guest.screen_key(press),
            (None, Some((id, answer))) => guest.screen_answer(id, answer),
            (None, None) => false,
        };
        if !taken {
            return Err(format!("{} cannot take this now", self.what));
        }
        self.module.finish(&mut self.run, editor, &self.what)
    }

    /// Show a bank that the module chose, and its screen again.
    fn select_bank(
        &mut self,
        editor: &mut Editor<FileSource>,
        slot: usize,
        bank: usize,
    ) -> Result<(), String> {
        editor
            .check_screen_action(&self.module.manifest.id, ScreenAction::Bank { slot, bank })
            .map_err(|error| error.to_string())?;
        editor
            .dispatch(Command::SelectBank { slot, bank })
            .map_err(|error| error.to_string())?;
        let mut report = self.call(editor, Some(ScreenKeyPress::Redraw), None)?;
        // Only the windows and the keys of a redraw count.
        if let Some(screen) = report.screen.take()
            && !screen.windows.is_empty()
        {
            self.shown.screen.windows = screen.windows;
            self.shown.screen.keys = screen.keys;
        }
        self.shown.screen.action = None;
        Ok(())
    }

    /// Press one key. Returns the reply, or `None` when only the editor
    /// itself would act on it.
    fn press(
        &mut self,
        editor: &mut Editor<FileSource>,
        press: &Press,
    ) -> Result<Option<Report>, String> {
        let screen = &self.shown.screen;
        if let Some(alert) = &screen.alert {
            return Err(format!("the screen says: {}", escaped_text(alert)));
        }
        if screen.action.is_some() {
            return Err("the view is closed".into());
        }
        let key = match (press, &screen.prompt) {
            (Press::Answer(text), Some(prompt)) => {
                let prompt = prompt.clone();
                return self.answer(editor, &prompt, text).map(Some);
            }
            (Press::Answer(_), None) => return Err("no prompt is open".into()),
            (Press::Key(ScreenKeyPress::Escape), Some(_)) => {
                self.shown.screen.prompt = None;
                self.shown.derived = Vec::new();
                return Ok(None);
            }
            (Press::Key(_), Some(prompt)) => {
                return Err(format!(
                    "the prompt {} is open; answer it with =TEXT or close it with Esc",
                    escaped_text(prompt.title.trim())
                ));
            }
            (Press::Key(key), None) => *key,
        };
        if let ScreenKeyPress::Function(slot) = key {
            match screen.keys.iter().find(|declared| declared.slot == slot) {
                Some(declared) if declared.available => {}
                Some(declared) => return Err(escaped_text(&declared.description)),
                None => return Err("the screen has no such key".into()),
            }
        }
        self.call(editor, Some(key), None).map(Some)
    }

    fn answer(
        &mut self,
        editor: &mut Editor<FileSource>,
        prompt: &ScreenPrompt,
        text: &str,
    ) -> Result<Report, String> {
        let answer = match prompt.kind {
            PromptKind::Text if text.chars().all(is_screen_char) => text.as_bytes().to_vec(),
            PromptKind::Text => {
                return Err("the answer has a character that no key types".into());
            }
            PromptKind::File => read_argument_file(text, MAX_PROMPT_FILE_BYTES)
                .map_err(|error| format!("{}: {error}", escaped_text(&prompt.label)))?,
            PromptKind::Store => {
                file::write_new_file(
                    editor.document().source(),
                    text.as_ref(),
                    &self.shown.derived,
                )
                .map_err(|error| format!("cannot write the data of the view: {error}"))?;
                return self.call(editor, Some(ScreenKeyPress::Stored(prompt.id)), None);
            }
        };
        self.call(editor, None, Some((prompt.id, answer)))
    }
}

/// The screen after the keys of `contribution`, and what the module proposes
/// with it.
pub(super) fn screens(
    editor: &mut Editor<FileSource>,
    module: &Module<'_>,
    request: &Request,
    contribution: &Contribution,
    startup: &FileStartup,
) -> Result<ScreenRecords, String> {
    let manifest = module.manifest;
    let view = module
        .plugin
        .format_view()
        .ok_or("the module declares contributes=format-view without a view")?
        .clone();
    let services = module.services(request)?;
    // The view shows and selects the banks of the module's own map.
    module.install_map(editor, |_| MapChoice::Auto, &contribution.banks)?;
    startup.apply(editor)?;
    let given = Given {
        view: SIZE,
        screen: true,
        ..Given::default()
    };
    let mut run = PendingRun::prepare(
        editor,
        manifest,
        module.plugin,
        services.iter(),
        given,
        module.data,
        None,
    )?;
    allow_outside(
        &mut run.outside,
        manifest,
        &request.allowed,
        module.decisions,
    )?;
    let what = format!("the format view of {}", view.plugin);
    let mut report = module.finish(&mut run, editor, &what)?;
    let mut open = View {
        module,
        run,
        what,
        shown: Shown::default(),
    };
    let mut records = ScreenRecords {
        contribution: PointRow::new(
            ContributionPoint::FormatView,
            view.plugin.to_string(),
            &view.title,
        ),
        keys: Vec::with_capacity(contribution.keys.len()),
        windows: Vec::new(),
        function_keys: Vec::new(),
        message: None,
        alert: None,
        prompt: None,
        action: None,
        notice: None,
        review: Vec::new(),
        proposed_edit: None,
    };
    let mut keys = contribution.keys.iter();
    let mut escaped = None;
    let proposal = loop {
        open.shown.update(&mut report);
        let edited = report.edited.take();
        if let Some(edited) = edited {
            let proposal = ProposedEdit::new(
                editor.document_mut(),
                FileOffset::new(0),
                open.run.revision.clone(),
                Vec::new(),
                edited,
            )
            .map_err(|error| error.to_string())?;
            if let Some(proposal) = proposal {
                if let Some(key) = keys.next() {
                    return Err(format!(
                        "--extension-key {}: the screen already proposes a change",
                        escaped_text(&key.name())
                    ));
                }
                break Some(proposal);
            }
            open.shown.screen.message = Some("No byte changed".into());
            open.shown.screen.action = None;
        }
        if let Some(ScreenAction::Bank { slot, bank }) = open.shown.screen.action {
            open.select_bank(editor, slot, bank)?;
        }
        // As in the editor, Esc closes a view whose module only shows the
        // same windows again.
        let shown = &open.shown.screen;
        let quiet = shown.action.is_none() && shown.prompt.is_none() && shown.alert.is_none();
        if let Some(before) = escaped.take()
            && quiet
            && before == open.shown.screen.windows
        {
            open.shown.screen.action = Some(ScreenAction::Close);
        }
        let next = loop {
            let Some(key) = keys.next() else {
                break None;
            };
            let named = |error| format!("--extension-key {}: {error}", escaped_text(&key.name()));
            if *key == Press::Key(ScreenKeyPress::Escape) && open.shown.screen.prompt.is_none() {
                escaped = Some(open.shown.screen.windows.clone());
            }
            records.keys.push(key.name());
            if let Some(reply) = open.press(editor, key).map_err(named)? {
                break Some(reply);
            }
        };
        match next {
            Some(next) => report = next,
            None => break None,
        }
    };
    let screen = open.shown.screen;
    records.proposed_edit = match (&proposal, &request.copy) {
        (None, None) => None,
        (None, Some(_)) => {
            let said = screen.alert.as_ref().or(screen.message.as_ref());
            return Err(format!(
                "{}; no copy written",
                said.map_or_else(
                    || "the extension proposed no change".into(),
                    |text| escaped_text(text)
                )
            ));
        }
        (Some(proposal), copy) => {
            // The decision can change while the module runs.
            let approval = Approval::of(manifest, module.decisions)?;
            if let Some(path) = copy {
                approval.check(manifest)?;
                editor
                    .apply_extension_field_edit(proposal)
                    .map_err(|error| error.to_string())?;
                write_copy(editor.document_mut(), path)
                    .map_err(|error| format!("cannot write the copy: {error}"))?;
            }
            Some(EditRow::new(proposal, approval, copy.is_some()))
        }
    };
    let derived = open.shown.derived.len();
    records.windows = screen.windows.iter().map(WindowRow::from).collect();
    records.function_keys = screen
        .keys
        .into_iter()
        .map(|key| KeyRow {
            key: format!("F{}", key.slot),
            label: key.label,
            description: key.description,
            available: key.available,
        })
        .collect();
    records.message = screen.message;
    records.alert = screen.alert;
    records.prompt = screen.prompt.map(|prompt| PromptRow {
        kind: prompt.kind.name(),
        title: prompt.title,
        label: prompt.label,
        value: prompt.value,
        length: (prompt.kind == PromptKind::Store).then_some(derived),
    });
    records.action = screen.action.and_then(|action| match action {
        ScreenAction::Close => Some(ActionRow::Close),
        ScreenAction::Header => Some(ActionRow::Header),
        ScreenAction::Offset(offset, mode) => Some(ActionRow::Offset {
            offset: offset.get().to_string(),
            mode: mode.name(),
        }),
        ScreenAction::Address(address, mode) => Some(ActionRow::Address {
            address: address.get().to_string(),
            mode: mode.name(),
        }),
        ScreenAction::Mark(range) => Some(ActionRow::Mark(RangeRow::new(
            range.offset.get(),
            range.len,
        ))),
        ScreenAction::Bank { .. } => None,
    });
    records.notice = screen.notice;
    records.review = screen.review;
    Ok(records)
}

impl ScreenRecords {
    pub(super) fn write(&self, output: &mut impl Write) -> io::Result<()> {
        writeln!(
            output,
            "Format view: {} ({})",
            escaped_text(&self.contribution.title),
            self.contribution.name
        )?;
        if !self.keys.is_empty() {
            writeln!(output, "Keys: {}", escaped_text(&self.keys.join(" ")))?;
        }
        for window in &self.windows {
            let name = match window.title.trim() {
                "" => window.form.to_owned(),
                title => format!("{} ({})", escaped_text(title), window.form),
            };
            writeln!(output, "Window: {name}")?;
            for line in &window.lines {
                let selected = line.role == LineRole::Selected.name();
                let line = format!(
                    "{} {}",
                    if selected { '>' } else { ' ' },
                    escaped_text(&line.text)
                );
                writeln!(output, "{}", line.trim_end())?;
            }
            if !window.bottom.trim().is_empty() {
                writeln!(output, "  [{}]", escaped_text(window.bottom.trim()))?;
            }
        }
        for key in &self.function_keys {
            writeln!(
                output,
                "{:<3} {:<8} {}{}",
                key.key,
                escaped_text(&key.label),
                if key.available { "" } else { "unavailable: " },
                escaped_text(&key.description)
            )?;
        }
        let texts = [
            ("Message", &self.message),
            ("Alert", &self.alert),
            ("Notice", &self.notice),
        ];
        for (name, text) in texts {
            if let Some(text) = text {
                writeln!(output, "{name}: {}", escaped_text(text))?;
            }
        }
        if let Some(prompt) = &self.prompt {
            write!(
                output,
                "Prompt: {}, {}: {}",
                escaped_text(prompt.title.trim()),
                escaped_text(&prompt.label),
                escaped_text(&prompt.value)
            )?;
            match prompt.length {
                Some(length) => writeln!(output, " ({length} bytes to a new file)")?,
                None => writeln!(output, " ({})", prompt.kind)?,
            }
        }
        match &self.action {
            Some(ActionRow::Close) => writeln!(output, "Closes the view")?,
            Some(ActionRow::Header) => writeln!(output, "Shows the editor's own header page")?,
            Some(ActionRow::Offset { offset, mode }) => {
                writeln!(output, "Goes to offset {offset} ({mode})")?;
            }
            Some(ActionRow::Address { address, mode }) => {
                writeln!(output, "Goes to address {address} ({mode})")?;
            }
            Some(ActionRow::Mark(range)) => writeln!(output, "Marks {range}")?,
            None => {}
        }
        for line in &self.review {
            writeln!(output, "Review: {}", escaped_text(line.trim()))?;
        }
        if let Some(edit) = &self.proposed_edit {
            edit.write(output)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_has_one_spelling_in_the_report() {
        for (text, name) in [
            ("Enter", "Enter"),
            ("enter", "Enter"),
            ("PGDN", "PgDn"),
            ("f3", "F3"),
            ("F12", "F12"),
            ("F", "F"),
            (" ", " "),
            ("=", "="),
            ("=a=b", "=a=b"),
        ] {
            assert_eq!(Press::parse(text).unwrap().name(), name, "{text}");
        }
        for text in ["", "F1", "F13", "F03", "Ctrl+C", "Ж", "ab"] {
            let error = Press::parse(text).unwrap_err();
            assert!(error.contains("is not a key"), "{text}: {error}");
        }
    }
}
