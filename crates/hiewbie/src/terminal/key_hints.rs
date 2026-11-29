use hiewbie_core::{BlockTransfer, ByteSource, Command, FileNavigation, IntegerEditor, ViewMode};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::render::{FOCUSED_ROW, PANEL, dialog_surface_layout, render_full_function_bar, row};
use super::{AnalysisPage, Dialog, Help, PromptKind, Ui, UiAction, is_control_char};

#[derive(Clone, Copy, Debug)]
enum Layer {
    Shift,
    Control,
    Alt,
}

impl Layer {
    fn from_modifiers(modifiers: KeyModifiers) -> Option<Self> {
        match modifiers {
            KeyModifiers::SHIFT => Some(Self::Shift),
            KeyModifiers::CONTROL => Some(Self::Control),
            KeyModifiers::ALT => Some(Self::Alt),
            _ => None,
        }
    }

    fn adjacent(self, forward: bool) -> Self {
        match (self, forward) {
            (Self::Shift, true) | (Self::Alt, false) => Self::Control,
            (Self::Control, true) | (Self::Shift, false) => Self::Alt,
            (Self::Alt, true) | (Self::Control, false) => Self::Shift,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Shift => "Shift",
            Self::Control => "Ctrl",
            Self::Alt => "Alt",
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Dispatch(Command),
    Profiles,
    Bitness,
    Insert,
    DeleteBlock,
    Transfer(BlockTransfer),
    FillBlock,
    RepeatSearch,
    TextEncoding,
    TextTabs,
}

#[derive(Clone, Copy)]
struct Binding {
    label: &'static str,
    description: &'static str,
    action: Action,
    unavailable: Option<&'static str>,
}

impl Binding {
    fn new(label: &'static str, description: &'static str, action: Action) -> Self {
        Self {
            label,
            description,
            action,
            unavailable: None,
        }
    }
}

pub(super) struct KeyHints {
    help: Help,
    layer: Layer,
    selected: usize,
}

pub(super) enum LicenseReturn {
    #[cfg(any(unix, windows, test))]
    Editor,
    Help(Help),
    KeyHints(KeyHints),
}

impl LicenseReturn {
    pub(super) fn restore(self) -> Option<Dialog> {
        match self {
            #[cfg(any(unix, windows, test))]
            Self::Editor => None,
            Self::Help(help) => Some(Dialog::Help(help)),
            Self::KeyHints(hints) => Some(Dialog::KeyHints(hints)),
        }
    }
}

impl<S: ByteSource> Ui<S> {
    #[cfg(any(unix, windows, test))]
    pub(super) fn update_held_modifiers(&mut self, held: KeyModifiers, pressed: bool) {
        let previous = std::mem::replace(&mut self.held_modifiers, held);
        let license = KeyModifiers::CONTROL | KeyModifiers::ALT;
        if pressed && held == license && previous != license && self.editor_modifiers_available() {
            self.dialog = Some(Dialog::License(LicenseReturn::Editor));
        }
    }

    pub(super) fn clear_held_modifiers(&mut self) {
        self.held_modifiers = KeyModifiers::empty();
        #[cfg(unix)]
        self.modifier_keys.clear();
    }

    fn editor_modifiers_available(&self) -> bool {
        self.dialog.is_none()
            && self.screen_export.is_none()
            && self.save_display.is_none()
            && !self.reopen_required
            && !self.editor.is_searching()
            && self.editor.block_transfer_position().is_none()
            && self.editor.block_fill_position().is_none()
            && !self.export_in_progress
            && !self.import_in_progress
            && !self.patch_export_in_progress
    }

    pub(super) fn render_held_modifiers(&self, frame: &mut Frame<'_>, area: Rect) -> bool {
        if let Some(layer) = Layer::from_modifiers(self.held_modifiers)
            && self.editor_modifiers_available()
        {
            self.render_modifier_layer(frame, area, layer);
            return true;
        }
        false
    }

    fn render_modifier_layer(&self, frame: &mut Frame<'_>, area: Rect, layer: Layer) {
        let mut labels = [""; 12];
        let mut disabled = [0; 12];
        let mut disabled_count = 0;
        for (slot, binding) in self.layer_bindings(layer) {
            labels[usize::from(slot - 1)] = binding.label;
            if binding.unavailable.is_some() {
                disabled[disabled_count] = usize::from(slot);
                disabled_count += 1;
            }
        }
        render_full_function_bar(frame, area, &labels, &disabled[..disabled_count]);
    }

    fn modifier_binding(&self, layer: Layer, slot: u8) -> Option<Binding> {
        use Action::*;
        use Layer::*;
        let editing = self.editor.is_editing();
        let mode = self.editor.mode();
        let non_text = mode != ViewMode::Text;
        let mut binding = match (layer, slot) {
            (Shift, 1) if !editing => Binding::new("Profil", "Choose a decoder profile", Profiles),
            (Shift, 2) if !editing && non_text => {
                Binding::new("DelBlk", "Delete the marked block", DeleteBlock)
            }
            (Shift, 3) if non_text => Binding::new("Insert", "Insert bytes at the cursor", Insert),
            (Shift, 5) if !editing && non_text => Binding::new(
                "CpyBlk",
                "Copy the marked block",
                Transfer(BlockTransfer::Copy),
            ),
            (Shift, 6) if !editing && non_text => Binding::new(
                "MovBlk",
                "Move the marked block",
                Transfer(BlockTransfer::Move),
            ),
            (Shift, 7) if !editing => {
                Binding::new("NextSr", "Repeat the last search", RepeatSearch)
            }
            (Control, 1) if !editing => Binding::new("OpSize", "Cycle x86 decoding width", Bitness),
            (Control, 2) => Binding::new(
                "GetBlk",
                "Import a file range",
                Dispatch(Command::OpenBlockImport),
            ),
            (Control, 5) => Binding::new(
                "Base",
                "Adjust displayed addresses",
                Dispatch(Command::OpenDisplayBase),
            ),
            (Control, 6) if self.text_navigation() => {
                Binding::new("Tab", "Toggle tab expansion", TextTabs)
            }
            (Control, 6) if self.code_navigation() => Binding::new(
                "NextRf",
                "Find the next reference",
                Dispatch(Command::NextReference),
            ),
            (Control, 8) if self.text_navigation() => {
                Binding::new("Encode", "Choose the Text encoding", TextEncoding)
            }
            (Control, 9) if !editing => Binding::new(
                "FilArg",
                "List command-line files",
                Dispatch(Command::FileNavigation(FileNavigation::Arguments)),
            ),
            (Control, 11) if !editing => Binding::new(
                "PrvFil",
                "Previous command-line file",
                Dispatch(Command::FileNavigation(FileNavigation::PreviousArgument)),
            ),
            (Control, 12) if !editing => Binding::new(
                "NxtFil",
                "Next command-line file",
                Dispatch(Command::FileNavigation(FileNavigation::NextArgument)),
            ),
            (Alt, 2) if editing && mode == ViewMode::Code => Binding::new(
                "Nop",
                "Replace the current instruction with NOPs",
                Dispatch(Command::NopInstruction),
            ),
            (Alt, 2) if !editing && non_text => {
                Binding::new("FilBlk", "Fill the marked block", FillBlock)
            }
            (Alt, 3 | 4) if editing && mode == ViewMode::Hex => {
                let (label, editor) = if slot == 3 {
                    ("Dword", IntegerEditor::DwordValue)
                } else {
                    ("Qword", IntegerEditor::QwordValue)
                };
                Binding::new(
                    label,
                    "Enter an integer value",
                    Dispatch(Command::OpenIntegerEdit(editor)),
                )
            }
            (Alt, 6) if !editing => Binding::new(
                "String",
                "List readable strings",
                Dispatch(Command::OpenStrings),
            ),
            (Alt, 9) if self.code_navigation() => Binding::new(
                "Cmd/1b",
                "Toggle instruction and byte scanning",
                Dispatch(Command::ToggleReferenceAlignment),
            ),
            _ => return None,
        };
        binding.unavailable = match binding.action {
            Bitness if mode != ViewMode::Code => Some("Available in Code view"),
            Bitness
                if !self
                    .editor
                    .decode_context()
                    .mode
                    .is_some_and(|mode| mode.is_x86()) =>
            {
                Some("Available for x86")
            }
            Insert | FillBlock | DeleteBlock | Transfer(_) if self.editor.is_read_only() => {
                Some("The document is read-only")
            }
            FillBlock | DeleteBlock | Transfer(_)
                if self
                    .editor
                    .block_selection()
                    .is_none_or(|block| block.is_marking) =>
            {
                Some("Finish marking a block first")
            }
            Dispatch(Command::OpenDisplayBase) if !non_text || editing => {
                Some("Available in Hex or Code view")
            }
            Dispatch(Command::OpenBlockImport) if !non_text => Some("Available in Hex or Code"),
            Dispatch(Command::OpenBlockImport) if self.editor.is_read_only() => {
                Some("The document is read-only")
            }
            _ => None,
        };
        Some(binding)
    }

    pub(super) fn modified_function(
        &mut self,
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> Option<UiAction> {
        let KeyCode::F(slot) = code else {
            return None;
        };
        let binding = self.modifier_binding(Layer::from_modifiers(modifiers)?, slot)?;
        Some(self.run_modifier_binding(binding))
    }

    fn run_modifier_binding(&mut self, binding: Binding) -> UiAction {
        match binding.action {
            Action::Dispatch(command) => self.dispatch(command),
            Action::Profiles => {
                self.open_analysis(AnalysisPage::Profiles);
                UiAction::Continue
            }
            Action::Bitness => self.cycle_bitness(),
            Action::Insert => {
                if self.editor.is_read_only() {
                    self.notice("The document is open read-only");
                } else {
                    self.open_prompt(PromptKind::Insert);
                }
                UiAction::Continue
            }
            Action::DeleteBlock => self.confirm_delete_block(),
            Action::Transfer(kind) => self.confirm_block_transfer(kind),
            Action::FillBlock => self.open_fill(),
            Action::RepeatSearch => {
                self.repeat_search();
                UiAction::Continue
            }
            Action::TextEncoding => {
                self.open_text_encoding(true);
                UiAction::Continue
            }
            Action::TextTabs => self.toggle_text_tabs(),
        }
    }

    pub(super) fn open_key_hints(&mut self, help: Help) {
        self.dialog = Some(Dialog::KeyHints(KeyHints {
            help,
            layer: Layer::Shift,
            selected: 0,
        }));
    }

    fn layer_bindings(&self, layer: Layer) -> impl Iterator<Item = (u8, Binding)> + Clone {
        (1..=12).filter_map(move |slot| self.modifier_binding(layer, slot).map(|item| (slot, item)))
    }

    pub(super) fn key_hints_key(&mut self, mut hints: KeyHints, key: KeyEvent) -> UiAction {
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            self.dialog = Some(Dialog::Help(hints.help));
            return UiAction::Continue;
        }
        if !key.modifiers.is_empty() {
            self.dialog = Some(Dialog::KeyHints(hints));
            return UiAction::Continue;
        }
        match key.code {
            KeyCode::Left | KeyCode::Right | KeyCode::Tab => {
                hints.layer = hints.layer.adjacent(key.code != KeyCode::Left);
                hints.selected = 0;
            }
            KeyCode::Up => hints.selected = hints.selected.saturating_sub(1),
            KeyCode::Down => {
                let last = self.layer_bindings(hints.layer).count().saturating_sub(1);
                hints.selected = (hints.selected + 1).min(last);
            }
            KeyCode::Enter => {
                let binding = self
                    .layer_bindings(hints.layer)
                    .nth(hints.selected)
                    .map(|(_, binding)| binding);
                if let Some(binding) = binding.filter(|binding| binding.unavailable.is_none()) {
                    return self.run_modifier_binding(binding);
                }
            }
            KeyCode::Char('i' | 'I') => {
                self.dialog = Some(Dialog::License(LicenseReturn::KeyHints(hints)));
                return UiAction::Continue;
            }
            _ => {}
        }
        self.dialog = Some(Dialog::KeyHints(hints));
        UiAction::Continue
    }

    pub(super) fn render_key_hints(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        hints: &KeyHints,
    ) -> Rect {
        let title = format!(" {} function keys ", hints.layer.name());
        let surface = dialog_surface_layout(frame, area, 64, 17, title, PANEL);
        let body = surface.content;
        let entries = self.layer_bindings(hints.layer);
        self.render_modifier_layer(frame, row(area, area.height - 1), hints.layer);
        let rows = usize::from(body.height.saturating_sub(1));
        let first = (hints.selected + 1).saturating_sub(rows);
        if rows > 0 && entries.clone().next().is_none() {
            frame.render_widget(
                Paragraph::new("No bindings in this view").style(PANEL),
                row(body, 0),
            );
        }
        for (visible, (slot, binding)) in entries.skip(first).take(rows).enumerate() {
            let selected = first + visible == hints.selected;
            let style = if selected { FOCUSED_ROW } else { PANEL };
            let description = binding.unavailable.unwrap_or(binding.description);
            let text = format!("F{slot:<2} {:<7}  {description}", binding.label);
            frame.render_widget(Paragraph::new(text).style(style), row(body, visible as u16));
        }
        if body.height > 0 {
            frame.render_widget(
                Paragraph::new("←/→ Layer  ↑/↓ Select  Enter Run  I License  Esc Close")
                    .style(PANEL),
                row(body, body.height - 1),
            );
        }
        surface.close
    }
}

pub(super) fn render_license(frame: &mut Frame<'_>, area: Rect) -> Rect {
    let surface = dialog_surface_layout(frame, area, 42, 9, " License ", PANEL);
    frame.render_widget(
        Paragraph::new(vec![
            Line::raw(concat!("hiewbie ", env!("CARGO_PKG_VERSION"))),
            Line::raw(concat!("License: ", env!("CARGO_PKG_LICENSE"))),
            Line::raw("Copyright (c) 2026 Stokaro"),
            Line::raw("See LICENSE for the full terms"),
            Line::raw("Enter / Esc closes"),
        ])
        .centered()
        .style(PANEL),
        surface.content,
    );
    surface.close
}
