use std::collections::HashMap;

use hiewbie_core::annotations::{AnnotationDialog, TextAnnotation};
use hiewbie_core::{
    BlockTransfer, ByteSource, Command, CursorOffsetMenu, FileNavigation, IntegerEditor,
    ViewControl, ViewMode,
};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::render::{FOCUSED_ROW, FunctionSlots, PANEL, render_function_slots_with_key, row};
use super::{
    AnalysisPage, Dialog, Help, HelpTopic, ModeChoice, ModePicker, PromptKind, Ui, UiAction,
    is_control_char,
};

const HEM_SLOT: u8 = 11;

const ALIAS_MODIFIERS: KeyModifiers = KeyModifiers::ALT.union(KeyModifiers::SHIFT);
const CONTROL_SHIFT: KeyModifiers = KeyModifiers::CONTROL.union(KeyModifiers::SHIFT);

fn macos_hem_caption(slot: u8, modifiers: KeyModifiers) -> Option<&'static str> {
    (cfg!(target_os = "macos") && slot == HEM_SLOT && modifiers.is_empty()).then_some("C-n")
}

pub(super) fn function_key_label(slot: u8, modifiers: KeyModifiers) -> String {
    if let Some(caption) = macos_hem_caption(slot, modifiers) {
        return caption.into();
    }
    let prefix = match modifiers {
        modifiers if modifiers == ALIAS_MODIFIERS => "Alt-Shift-",
        KeyModifiers::CONTROL => "Ctrl-",
        KeyModifiers::ALT => "Alt-",
        KeyModifiers::SHIFT => "Shift-",
        _ => "",
    };
    format!("{prefix}F{slot}")
}

#[derive(Clone, Copy, Debug)]
enum Layer {
    Plain,
    Shift,
    Control,
    Alt,
}

impl Layer {
    const ALL: [Self; 4] = [Self::Plain, Self::Shift, Self::Control, Self::Alt];

    const fn modifiers(self) -> KeyModifiers {
        match self {
            Self::Plain => KeyModifiers::NONE,
            Self::Shift => KeyModifiers::SHIFT,
            Self::Control => KeyModifiers::CONTROL,
            Self::Alt => KeyModifiers::ALT,
        }
    }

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
            (Self::Plain, true) | (Self::Control, false) => Self::Shift,
            (Self::Alt, true) | (Self::Shift, false) => Self::Plain,
            (Self::Shift, true) | (Self::Alt, false) => Self::Control,
            (Self::Control, true) | (Self::Plain, false) => Self::Alt,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Plain => "Plain",
            Self::Shift => "Shift",
            Self::Control => "Ctrl",
            Self::Alt => "Alt",
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Dispatch(Command),
    BeginEdit,
    RestoreByte,
    Update,
    Truncate,
    DeleteBlock,
    Transfer(BlockTransfer),
    FillBlock,
    XorPattern { configure: bool },
    BinaryTable,
}

#[derive(Clone, Copy)]
struct Binding {
    label: &'static str,
    description: &'static str,
    action: Action,
    unavailable: Option<&'static str>,
    /// The command never applies in this view or edit state, so the bar
    /// and Help leave its slot blank as HIEW 8.63 does. The key still
    /// reports the reason.
    blank: bool,
}

impl Binding {
    const fn new(label: &'static str, description: &'static str, action: Action) -> Self {
        Self {
            label,
            description,
            action,
            unavailable: None,
            blank: false,
        }
    }

    const fn command(label: &'static str, command: Command) -> Self {
        Self::new(label, "", Action::Dispatch(command))
    }

    fn info(self) -> Option<&'static hiewbie_core::CommandInfo> {
        let command = match self.action {
            Action::Dispatch(command) => command,
            Action::BeginEdit => Command::BeginEdit,
            Action::RestoreByte => Command::RestoreByte,
            Action::Update => Command::Save,
            Action::Truncate => Command::Truncate,
            Action::DeleteBlock => Command::DeleteBlock,
            _ => return None,
        };
        hiewbie_core::command_info(command.id())
    }

    /// The portable command, also when a prompt comes before it.
    fn command_id(self) -> Option<&'static str> {
        match self.action {
            Action::Transfer(BlockTransfer::Copy) => Some("block.copy"),
            Action::Transfer(BlockTransfer::Move) => Some("block.move"),
            Action::FillBlock => Some("block.fill"),
            Action::XorPattern { configure: false } => Some("edit.xor-pattern"),
            _ => self.info().map(|info| info.id),
        }
    }

    fn description(self) -> &'static str {
        self.unavailable.unwrap_or_else(|| {
            if self.description.is_empty() {
                self.info().map_or("", |info| info.description)
            } else {
                self.description
            }
        })
    }

    const fn disabled(mut self, reason: &'static str) -> Self {
        self.unavailable = Some(reason);
        self
    }
}

pub(super) struct KeyHints {
    help: Help,
    layer: Layer,
    selected: usize,
}

/// Where the F1 → I information panel returns.
pub(super) enum LicenseReturn {
    Help(Help),
    KeyHints(KeyHints),
    /// A Text ruler command opened it, counting the screen columns or not.
    View {
        screen_ruler: bool,
    },
}

impl LicenseReturn {
    pub(super) fn restore(self) -> Option<Dialog> {
        match self {
            Self::Help(help) => Some(Dialog::Help(help)),
            Self::KeyHints(hints) => Some(Dialog::KeyHints(hints)),
            Self::View { .. } => None,
        }
    }
}

impl<S: ByteSource> Ui<S> {
    #[cfg(any(unix, windows, test))]
    pub(super) fn update_held_modifiers(&mut self, held: KeyModifiers, pressed: bool) {
        // Completing Ctrl+Alt shows the information panel again after I.
        if pressed && super::license::holds_panel(held) {
            self.license_hidden = false;
        }
        self.held_modifiers = held;
    }

    /// The Shift, Ctrl and Alt keys held alone, for a dialog bar that shows
    /// the plain layer only while none of them is held.
    pub(super) fn held_function_layer(&self) -> KeyModifiers {
        self.held_modifiers & (KeyModifiers::SHIFT | KeyModifiers::CONTROL | KeyModifiers::ALT)
    }

    pub(super) fn clear_held_modifiers(&mut self) {
        self.held_modifiers = KeyModifiers::empty();
        #[cfg(unix)]
        self.modifier_keys.clear();
    }

    /// Hand the modifiers still held to a list that opens from the view, so
    /// that Files or History shows their layer until the release.
    pub(super) fn take_held_modifiers(&mut self) -> super::input::HeldModifiers {
        #[cfg(unix)]
        let held = super::input::HeldModifiers::new(self.held_modifiers, self.modifier_keys);
        #[cfg(windows)]
        let held = super::input::HeldModifiers::new(self.held_modifiers);
        self.clear_held_modifiers();
        held
    }

    /// Take back the modifiers that a list read while it was open.
    pub(super) fn restore_held_modifiers(&mut self, held: super::input::HeldModifiers) {
        self.held_modifiers = held.get();
        #[cfg(unix)]
        {
            self.modifier_keys = held.keys();
        }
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
        if let Some(layer) = self.document_modifier_layer(self.held_modifiers)
            && self.editor_modifiers_available()
        {
            self.render_layer(frame, area, layer, self.held_modifiers == ALIAS_MODIFIERS);
            return true;
        }
        false
    }

    pub(super) fn render_document_functions(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let (slots, labeled) = self.render_layer(frame, area, Layer::Plain, false);
        if self.editor_modifiers_available() {
            self.mouse_map.set_function_bar(area, slots, labeled);
        }
    }

    fn render_layer(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        layer: Layer,
        show_aliases: bool,
    ) -> (FunctionSlots, [bool; 12]) {
        let mut labels = [""; 12];
        let mut disabled = [0; 12];
        let mut disabled_count = 0;
        for (slot, binding) in self.layer_bindings(layer, show_aliases) {
            if matches!(layer, Layer::Plain) && slot > 10 && self.editor.is_editing() {
                continue;
            }
            labels[usize::from(slot - 1)] = binding.label;
            if binding.unavailable.is_some() {
                disabled[disabled_count] = usize::from(slot);
                disabled_count += 1;
            }
        }
        let disabled = &disabled[..disabled_count];
        let count = if matches!(layer, Layer::Plain)
            && self.editor.mode() == ViewMode::Text
            && self.editor.is_editing()
        {
            10
        } else {
            labels.len()
        };
        let caption = macos_hem_caption(HEM_SLOT, layer.modifiers())
            .filter(|_| !labels[usize::from(HEM_SLOT - 1)].is_empty())
            .map(|caption| (usize::from(HEM_SLOT), caption));
        render_function_slots_with_key(frame, area, &labels[..count], disabled, caption);
        (
            FunctionSlots::new(area.width, count),
            labels.map(|label| !label.is_empty()),
        )
    }

    fn view_binding(&self, label: &'static str, control: ViewControl) -> Binding {
        let mut binding = Binding::command(label, Command::ViewControl(control));
        binding.unavailable = self.editor.view_control_unavailable(control);
        binding
    }

    fn integer_binding(&self, label: &'static str, editor: IntegerEditor) -> Binding {
        let mut binding = Binding::command(label, Command::OpenIntegerEdit(editor));
        binding.unavailable = self.integer_edit_unavailable(editor);
        binding
    }

    fn analysis_binding(&self, label: &'static str, command: Command) -> Binding {
        let mut binding = Binding::command(label, command);
        binding.unavailable = self.editor.analysis_command_unavailable(command);
        binding
    }

    fn document_binding(&self, slot: u8) -> Option<Binding> {
        use Action::*;

        let mode = self.editor.mode();
        if slot == 1 {
            return Some(self.view_binding("Help", ViewControl::Help));
        }
        if slot == HEM_SLOT && !self.editor.is_editing() {
            return Some(Binding::new(
                "Hem",
                "Open portable extensions (Ctrl+N)",
                Dispatch(Command::OpenExtensions),
            ));
        }
        if self.editor.is_editing() {
            return self.edit_binding(slot, mode);
        }

        let text = mode == ViewMode::Text;
        Some(match slot {
            2 if text => self.view_binding(self.text_wrap_label(), ViewControl::TextWrap),
            2 => {
                let binding = Binding::command("PutBlk", Command::ExportBlock);
                if self
                    .editor
                    .block_selection()
                    .is_some_and(|block| !block.is_marking)
                {
                    binding
                } else {
                    binding.disabled("Finish marking a block with * before exporting")
                }
            }
            3 if !text => {
                let binding = Binding::new("Edit", "Start editing bytes", BeginEdit);
                if self.editor.is_read_only() && !self.recovery_on_open {
                    binding.disabled("the document is open read-only")
                } else {
                    binding
                }
            }
            4 => self.view_binding("Mode", ViewControl::Mode),
            5 => self.view_binding("Goto", ViewControl::Goto),
            6 if text => self.view_binding("LnFeed", ViewControl::TextLineFeed),
            6 => {
                let label = if mode == ViewMode::Code {
                    "Refer"
                } else {
                    "DatRef"
                };
                self.analysis_binding(label, Command::FindReferences)
            }
            7 => self.view_binding("Search", ViewControl::Search),
            8 if text => self.view_binding("Table", ViewControl::TextTables),
            8 => self.view_binding("Header", ViewControl::Header),
            9 => Binding::command("Files", Command::BrowseFiles),
            10 => self.view_binding("Quit", ViewControl::Quit),
            12 if !text => {
                Binding::command("Names", Command::OpenAnnotations(AnnotationDialog::List))
            }
            _ => return None,
        })
    }

    fn edit_binding(&self, slot: u8, mode: ViewMode) -> Option<Binding> {
        use Action::*;

        Some(match slot {
            2 if mode == ViewMode::Code => self.analysis_binding("Asm", Command::OpenAssembly),
            3 => Binding::new(
                if mode == ViewMode::Text {
                    "Rest"
                } else {
                    "Undo"
                },
                "Restore the source byte at the cursor",
                RestoreByte,
            ),
            4..=6 if mode != ViewMode::Text => {
                let (label, editor) = match slot {
                    4 => ("Byte", IntegerEditor::ByteBits),
                    5 => ("Word", IntegerEditor::WordBits),
                    _ => ("Dword", IntegerEditor::DwordBits),
                };
                self.integer_binding(label, editor)
            }
            7 if mode != ViewMode::Text => self.view_binding(
                "Crypt",
                ViewControl::Crypt(hiewbie_core::TransformAction::Value),
            ),
            8 if mode != ViewMode::Text => Binding::new(
                "Xor",
                "Apply the XOR pattern at the cursor or enter the first pattern",
                XorPattern { configure: false },
            ),
            9 => Binding::new(
                if mode == ViewMode::Text {
                    "Save"
                } else {
                    "Update"
                },
                "Save the current edit transaction",
                Update,
            ),
            10 if mode != ViewMode::Text => {
                Binding::new("Trunc", "Review truncation at the cursor", Truncate)
            }
            _ => return None,
        })
    }

    pub(super) fn plain_function(&mut self, code: KeyCode) -> Option<UiAction> {
        let KeyCode::F(slot) = code else {
            return None;
        };
        self.document_binding(slot)
            .map(|binding| self.run_binding(binding))
            .or((slot == HEM_SLOT).then_some(UiAction::Continue))
    }

    fn modifier_binding(&self, layer: Layer, slot: u8) -> Option<Binding> {
        use Action::*;
        use Layer::*;
        let editing = self.editor.is_editing();
        let mode = self.editor.mode();
        let non_text = mode != ViewMode::Text;
        let mut binding = match (layer, slot) {
            // HIEW 8.63 labels Shift+F1 only in Decode and leaves it blank
            // in Hex and Text. Ctrl+A opens the decoder list in every mode.
            (Shift, 1) if !editing && mode == ViewMode::Code => {
                self.view_binding("DisAsm", ViewControl::ToggleDisassembler)
            }
            (Shift, 2) if !editing && non_text => {
                Binding::new("DelBlk", "Delete the marked block", DeleteBlock)
            }
            (Shift, 3) if non_text => self.view_binding("Insert", ViewControl::Insert),
            (Shift, 4) if !editing && non_text => Binding::command("PrtBlk", Command::PrintBlock),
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
            (Shift, 5) if mode == ViewMode::Hex => {
                self.view_binding("PstDmp", ViewControl::PasteDump)
            }
            (Shift, 6) if mode == ViewMode::Hex => {
                self.view_binding("PstNum", ViewControl::PasteNumbers)
            }
            (Shift, 7) if !editing => self.view_binding("NextSr", ViewControl::RepeatSearch),
            // HIEW 8.63 leaves Shift+F8 unbound; MAP-01 uses it only while
            // an extension's address map applies.
            (Shift, 8) if !editing && non_text && self.editor.address_map().is_some() => {
                self.view_binding("Banks", ViewControl::AddressMap)
            }
            (Shift, 8)
                if self
                    .editor
                    .analysis_command_unavailable(Command::OpenInstructionRelocations)
                    .is_none() =>
            {
                Binding::command("Reloc", Command::OpenInstructionRelocations)
            }
            (Shift, 9) if !editing && non_text => Binding::command(
                "OffTbl",
                Command::OpenCursorOffsets(CursorOffsetMenu::Table),
            ),
            (Shift, 10) if !editing && non_text => Binding::command(
                "GoCurs",
                Command::OpenCursorOffsets(CursorOffsetMenu::Absolute),
            ),
            // The offset jump stays in Commands as navigate.offset-relative.
            (Shift, 11) if !editing && mode == ViewMode::Hex && self.later_keys => Binding::new(
                "Width",
                "Adaptive or fixed row width; Commands has the offset Jump",
                Dispatch(Command::ViewControl(ViewControl::HexRowWidth)),
            ),
            (Shift, 11) if !editing && mode == ViewMode::Hex => Binding::command(
                "Jump",
                Command::OpenCursorOffsets(CursorOffsetMenu::Relative),
            ),
            (Shift, 12) if !editing && non_text => Binding::command(
                "AddNam",
                Command::OpenAnnotations(AnnotationDialog::Text(TextAnnotation::Name)),
            ),
            // HIEW 8.63 shows Alt+F12 AddNam unavailable and does nothing
            // (FK-11).
            (Alt, 12) if !editing && non_text => Binding::command(
                "AddNam",
                Command::OpenAnnotations(AnnotationDialog::Text(TextAnnotation::Name)),
            )
            .disabled("Shift+F12 adds a name"),
            (Control, 1) if !editing => self.view_binding("OpSize", ViewControl::Bitness),
            (Control, 2) => Binding::command("GetBlk", Command::OpenBlockImport),
            (Control, 3) if !editing => self.view_binding("Replac", ViewControl::ReplaceCurrent),
            (Control, 4) => {
                Binding::command("ReRead", Command::FileNavigation(FileNavigation::Reread))
            }
            (Control, 5) => Binding::command("Base", Command::OpenDisplayBase),
            (Control, 6) if self.text_navigation() => {
                self.view_binding(self.text_tabs_label(), ViewControl::TextTabs)
            }
            (Control, 6)
                if self.code_navigation()
                    || (!editing
                        && mode == ViewMode::Hex
                        && self.editor.reference_relocation().is_some()) =>
            {
                let mut binding = self.analysis_binding("NextRf", Command::NextReference);
                // HIEW 8.63 keeps NextRf available before the first F6 and
                // answers with "No target" (FK-17).
                if binding.unavailable == Some(hiewbie_core::NO_REFERENCE_SEARCH) {
                    binding.unavailable = None;
                }
                binding
            }
            (Control, 7) if !editing => self.view_binding("Other", ViewControl::FindDifferentByte),
            (Control, 7) if non_text => self.view_binding(
                "CrySet",
                ViewControl::Crypt(hiewbie_core::TransformAction::Settings),
            ),
            (Control, 8) if self.text_navigation() => {
                self.view_binding("Encode", ViewControl::TextEncoding)
            }
            (Control, 8) if editing && non_text => Binding::new(
                "XorSet",
                "Enter or replace the XOR pattern",
                XorPattern { configure: true },
            ),
            (Control, 8) if self.code_navigation() => {
                self.view_binding("Row", ViewControl::CodeRow)
            }
            (Control, 9) if !editing => {
                Binding::command("FilArg", Command::FileNavigation(FileNavigation::Arguments))
            }
            (Control, 10) if !editing => {
                Binding::command("SavSta", Command::FileNavigation(FileNavigation::SaveState))
            }
            (Control, 11) if !editing => Binding::command(
                "PrvFil",
                Command::FileNavigation(FileNavigation::PreviousArgument),
            ),
            (Control, 12) if !editing => Binding::command(
                "NxtFil",
                Command::FileNavigation(FileNavigation::NextArgument),
            ),
            (Alt, 1) if !editing && non_text => {
                let binding = Binding::command("Global", Command::ToggleFileOffsets);
                if self.editor.lacks_address_mapping() {
                    binding.disabled("Available for images with virtual addresses")
                } else {
                    binding
                }
            }
            (Alt, 2) if editing && mode == ViewMode::Code => {
                self.analysis_binding("NOPs", Command::NopInstruction)
            }
            (Alt, 2) if !editing && non_text => {
                Binding::new("FilBlk", "Fill the marked block", FillBlock)
            }
            (Alt, 3) if !editing && non_text => self.view_binding(
                "CryBlk",
                ViewControl::Crypt(hiewbie_core::TransformAction::Block),
            ),
            (Alt, 3 | 4) if editing && mode == ViewMode::Hex => {
                let (label, editor) = if slot == 3 {
                    ("Dword", IntegerEditor::DwordValue)
                } else {
                    ("Qword", IntegerEditor::QwordValue)
                };
                self.integer_binding(label, editor)
            }
            (Alt, 4) => Binding::command("ReLoad", Command::FileNavigation(FileNavigation::Reload)),
            (Alt, 5) if self.code_navigation() => {
                self.view_binding(self.ne_ordinals.label(), ViewControl::ToggleNeOrdinalNames)
            }
            (Alt, 6) if !editing => Binding::command("String", Command::OpenStrings),
            (Alt, 7) if !editing => self.view_binding("Direct", ViewControl::ReverseSearch),
            (Alt, 8) if self.text_navigation() => {
                self.view_binding("Table", ViewControl::TextTables)
            }
            (Alt, 8) if non_text => {
                Binding::new("Table", "Choose a display translation table", BinaryTable)
            }
            // HIEW 8.63 names the scan step that Alt+F9 selects next.
            (Alt, 9) if self.code_navigation() => Binding::command(
                if self.editor.reference_bytewise() {
                    "Comand"
                } else {
                    "1byte"
                },
                Command::ToggleReferenceAlignment,
            ),
            (Alt, 10) => Binding::command("Leave", Command::FileNavigation(FileNavigation::Close)),
            (Alt, 11) if self.code_navigation() => {
                self.view_binding("Naked", ViewControl::ToggleCodeImportNames)
            }
            _ => return None,
        };
        binding.unavailable = binding.unavailable.or(match binding.action {
            FillBlock | DeleteBlock | Transfer(_) if self.editor.is_read_only() => {
                Some("The document is read-only")
            }
            FillBlock | DeleteBlock | Transfer(_) | Dispatch(Command::PrintBlock)
                if self
                    .editor
                    .block_selection()
                    .is_none_or(|block| block.is_marking) =>
            {
                Some("Finish marking a block first")
            }
            Dispatch(Command::FileNavigation(_)) if editing => {
                Some("Save with F9 or discard with Esc before changing files")
            }
            Dispatch(Command::FileNavigation(
                FileNavigation::Arguments
                | FileNavigation::PreviousArgument
                | FileNavigation::NextArgument,
            )) if !self.file_choices.other_argument => Some("The command line names no other file"),
            Dispatch(Command::FileNavigation(FileNavigation::Close))
                if !self.file_choices.other_visit =>
            {
                Some("No other file is open")
            }
            Dispatch(Command::OpenDisplayBase) if !non_text || editing => {
                Some("Available in Hex or Code view")
            }
            Dispatch(Command::OpenBlockImport) if !non_text => Some("Available in Hex or Code"),
            Dispatch(Command::OpenBlockImport) if editing => {
                Some("Save with F9 or discard with Esc before reading a block")
            }
            Dispatch(Command::OpenBlockImport) if self.editor.is_read_only() => {
                Some("The document is read-only")
            }
            // HIEW 8.63 reads a file into a marked block, or into the block
            // marked in the previous file (FK-09).
            Dispatch(Command::OpenBlockImport)
                if self.previous_block.is_none()
                    && self
                        .editor
                        .block_selection()
                        .is_none_or(|block| block.is_marking) =>
            {
                Some("Mark a block first")
            }
            _ => None,
        });

        // HIEW 8.63 leaves the slot of a command that never applies in this
        // view or edit state blank instead of graying its caption (FK-02).
        binding.blank = binding.unavailable.is_some()
            && match binding.action {
                Dispatch(Command::ViewControl(ViewControl::Bitness)) => mode != ViewMode::Code,
                Dispatch(Command::OpenBlockImport | Command::OpenDisplayBase) => {
                    !non_text || editing
                }
                Dispatch(Command::FileNavigation(_)) => editing,
                _ => false,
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
        let layer = self.document_modifier_layer(modifiers)?;
        if matches!(layer, Layer::Alt)
            && slot == 1
            && (self.editor.is_editing() || self.editor.mode() == ViewMode::Text)
        {
            return Some(UiAction::Continue);
        }
        let binding = self.modifier_binding(layer, slot)?;
        Some(self.run_binding(binding))
    }

    fn document_modifier_layer(&self, modifiers: KeyModifiers) -> Option<Layer> {
        // HIEW 8.63 treats held Ctrl+Shift as Ctrl and Alt+Shift as Alt in
        // view and edit alike, for the bar and for the function keys (#920).
        let held = self.held_modifiers == modifiers;
        match modifiers {
            CONTROL_SHIFT if held => Some(Layer::Control),
            ALIAS_MODIFIERS if held => Some(Layer::Alt),
            _ => Layer::from_modifiers(modifiers),
        }
    }

    fn run_binding(&mut self, binding: Binding) -> UiAction {
        if let Some(reason) = binding.unavailable {
            self.notice(reason);
            return UiAction::Continue;
        }
        match binding.action {
            Action::Dispatch(command) => self.dispatch(command),
            Action::BeginEdit => self.begin_edit(),
            Action::RestoreByte => self.restore_edit_byte(false),
            Action::Update => self.save(),
            Action::Truncate => self.confirm_truncate(),
            Action::DeleteBlock => self.confirm_delete_block(),
            Action::Transfer(kind) => self.confirm_block_transfer(kind),
            Action::FillBlock => self.open_fill(),
            Action::XorPattern { configure } => self.xor_pattern_action(configure),
            Action::BinaryTable => {
                self.open_binary_table();
                UiAction::Continue
            }
        }
    }

    pub(super) fn aliased_command(&self, key: KeyEvent) -> Option<Command> {
        let KeyCode::F(slot) = key.code else {
            return None;
        };
        if key.modifiers != ALIAS_MODIFIERS {
            return None;
        }
        self.alias_for_slot(slot)
    }

    fn alias_for_slot(&self, slot: u8) -> Option<Command> {
        let context =
            crate::settings::Context::for_editor(self.editor.mode(), self.editor.is_editing());
        self.aliases
            .iter()
            .find(|alias| alias.slot == slot && alias.context == context)
            .map(|alias| alias.command)
    }

    pub(super) fn run_view_control(&mut self, control: ViewControl) -> UiAction {
        use ViewControl::*;

        match control {
            FileInformation => {
                return super::UiAction::FileInformation;
            }
            RecordMacro => self.toggle_recording(),
            AddressMap => self.open_address_map(),
            ForgetSavedEdits => self.ask_to_forget_saved_edits(),
            AlertSound => {
                let on = self.alert_sound.switch();
                self.notice(if on { "Sound on" } else { "Sound off" });
            }
            Macros => self.open_macro_list(),
            ViewControl::ReplaceCurrent => self.open_replace_prompt(),
            ViewControl::SearchFiles => {
                self.dialog = Some(super::Dialog::MultiSearch(Box::new(
                    super::multi_search::Panel::new(),
                )));
            }
            Differences => {
                self.dialog = Some(super::Dialog::Help(super::Help::differences(None)));
            }
            Help => {
                if self.text_navigation() {
                    self.prepare_text_options();
                }
                let topic = if self.editor.is_editing() {
                    HelpTopic::Edit(self.editor.mode())
                } else {
                    HelpTopic::View(self.editor.mode())
                };
                let bindings = Layer::ALL.into_iter().flat_map(|layer| {
                    self.layer_bindings(layer, false)
                        .map(move |(slot, binding)| super::modal_keys::HelpBinding {
                            key: KeyEvent::new(KeyCode::F(slot), layer.modifiers()),
                            label: binding.label,
                            description: binding.description(),
                            available: binding.unavailable.is_none(),
                        })
                });
                let context = crate::settings::Context::for_editor(
                    self.editor.mode(),
                    self.editor.is_editing(),
                );
                let aliases = self
                    .aliases
                    .iter()
                    .filter(|alias| alias.context == context)
                    .filter_map(|alias| {
                        let request = alias.command.request()?;
                        let info = hiewbie_core::command_info(&request.id)?;
                        Some(super::modal_keys::HelpBinding {
                            key: KeyEvent::new(KeyCode::F(alias.slot), ALIAS_MODIFIERS),
                            label: "Alias",
                            description: info.description,
                            available: true,
                        })
                    });
                let later = (self.later_keys && matches!(topic, HelpTopic::View(ViewMode::Hex)))
                    .then_some([
                        (
                            KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE),
                            "Start a row at the current byte, or restore the rows",
                        ),
                        (
                            KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT),
                            "Move the finished block mark one row back",
                        ),
                        (
                            KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT),
                            "Move the finished block mark one row forward",
                        ),
                    ])
                    .into_iter()
                    .flatten()
                    .map(|(key, description)| super::modal_keys::HelpBinding {
                        key,
                        label: "",
                        description,
                        available: true,
                    });
                let help = super::Help::new(topic)
                    .with_hex_rows(self.hex_rows)
                    .with_inspector(self.profile_layout.wide, self.inspector_enabled)
                    .with_jump_table(self.editor.jump_table())
                    .with_function_rows(bindings)
                    .with_extra_commands(aliases)
                    .with_extra_commands(later);
                self.dialog = Some(Dialog::Help(help));
            }
            Mode => {
                let selected = match self.editor.mode() {
                    ViewMode::Text => ModeChoice::Text,
                    ViewMode::Hex => ModeChoice::Hex,
                    ViewMode::Code => ModeChoice::Code,
                };
                self.dialog = Some(Dialog::Mode(ModePicker {
                    selected,
                    pointer: super::mouse::ListPointer::default(),
                }));
            }
            Goto => self.open_prompt(PromptKind::Goto),
            CopyAddress => self.copy_address_with(crate::clipboard::write),
            CopyBlockBytes | CopyBlockText => {
                self.copy_block_with(control == CopyBlockText, crate::clipboard::write);
            }
            PasteDump | PasteNumbers => {
                self.open_paste_review(control == PasteNumbers, crate::clipboard::read);
            }
            Search => self.open_search_prompt(),
            SearchBytes(seed) => self.open_search_with_bytes(seed),
            Crypt(action) => self.open_transform(action),
            RepeatSearch => self.repeat_search(),
            CountMatches => self.count_last_pattern(),
            ReverseSearch => self.reverse_search(),
            FindDifferentByte => self.find_different_byte(),
            Header => self.open_header(),
            Profiles => self.open_analysis(AnalysisPage::Profiles),
            Bitness => return self.cycle_bitness(),
            ToggleDisassembler => return self.toggle_disassembler(),
            NarrowOpcodeColumn => self.step_opcode_column(false),
            WidenOpcodeColumn => self.step_opcode_column(true),
            CodeRow => self.open_code_row(),
            CompareFile => return UiAction::OpenCompare,
            HighlightCode => self.open_highlight(),
            ToggleCodeImportNames => self.symbolic_operands = !self.symbolic_operands,
            ToggleNeOrdinalNames => {
                if let Err(error) = self.ne_ordinals.toggle() {
                    self.notice(error);
                }
            }
            Insert => self.open_prompt(PromptKind::Insert),
            Quit => return self.request_exit(UiAction::ExitKeepTimestamp),
            TextWrap => return self.toggle_text_wrap(),
            TextLineFeed => return self.open_text_line_feed(),
            TextTables => self.open_text_encoding(false),
            TextEncoding => self.open_text_encoding(true),
            TextTabs => return self.toggle_text_tabs(),
            TextRuler | TextScreenRuler => {
                let screen_ruler = control == TextScreenRuler;
                self.dialog = Some(Dialog::License(LicenseReturn::View { screen_ruler }));
            }
            HexRowWidth => self.toggle_hex_row_width(),
            AlignHexRow => self.align_hex_row(),
            ShiftBlockBack | ShiftBlockForward => {
                let row = self.bytes_per_row as i64;
                let delta = if control == ShiftBlockBack { -row } else { row };
                return self.dispatch(Command::ShiftBlock(delta));
            }
        }
        UiAction::Continue
    }

    pub(super) fn copy_address_with(
        &mut self,
        write: impl FnOnce(&str) -> std::io::Result<crate::clipboard::Copied>,
    ) {
        match self.editor.address_for_copy() {
            Ok(address) => match write(&address) {
                Ok(crate::clipboard::Copied::Clipboard) => {
                    self.notice(format!("Address copied: {address}"));
                }
                Ok(crate::clipboard::Copied::Terminal) => {
                    self.notice(format!("Address sent to the terminal clipboard: {address}"));
                }
                Err(error) => {
                    self.notice(format!(
                        "Clipboard unavailable ({error}); address: {address}"
                    ));
                }
            },
            Err(error) => self.notice(error.to_string()),
        }
    }

    pub(super) fn open_key_hints(&mut self, help: Help) {
        self.dialog = Some(Dialog::KeyHints(KeyHints {
            help,
            layer: Layer::Shift,
            selected: 0,
        }));
    }

    /// The function key of each command in this view, the plain one first.
    pub(super) fn command_keys(&self) -> HashMap<&'static str, String> {
        let mut keys = HashMap::new();
        for layer in Layer::ALL {
            for (slot, binding) in self.layer_bindings(layer, false) {
                if let Some(id) = binding.command_id() {
                    keys.entry(id)
                        .or_insert_with(|| function_key_label(slot, layer.modifiers()));
                }
            }
        }
        keys
    }

    /// The bindings the bar, Help and the layer menu show. A blank binding
    /// still answers its key with the reason, but none of them lists it.
    fn layer_bindings(
        &self,
        layer: Layer,
        show_aliases: bool,
    ) -> impl Iterator<Item = (u8, Binding)> + Clone {
        self.slot_bindings(layer, show_aliases)
            .filter(|(_, binding)| !binding.blank)
    }

    fn slot_bindings(
        &self,
        layer: Layer,
        show_aliases: bool,
    ) -> impl Iterator<Item = (u8, Binding)> + Clone {
        (1..=12).filter_map(move |slot| {
            if show_aliases && let Some(alias) = self.alias_for_slot(slot) {
                return Some((slot, Binding::command("Alias", alias)));
            }
            let binding = match layer {
                Layer::Plain => self.document_binding(slot),
                _ => self.modifier_binding(layer, slot),
            };
            binding.map(|binding| (slot, binding))
        })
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
                let last = self
                    .layer_bindings(hints.layer, false)
                    .count()
                    .saturating_sub(1);
                hints.selected = (hints.selected + 1).min(last);
            }
            KeyCode::Enter => {
                let binding = self
                    .layer_bindings(hints.layer, false)
                    .nth(hints.selected)
                    .map(|(_, binding)| binding);
                if let Some(binding) = binding.filter(|binding| binding.unavailable.is_none()) {
                    return self.run_binding(binding);
                }
            }
            KeyCode::Char('/') => {
                // Installed version 3 commands must be present at their normal
                // entry point even when the user has never opened F11.
                self.dialog = Some(Dialog::CommandIndex(Box::new(
                    super::command_index::CommandIndex::new(
                        self,
                        super::command_index::IndexReturn::Layers(hints),
                    ),
                )));
                return UiAction::Continue;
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
        let surface = super::render::two_title_dialog(
            frame,
            area,
            64,
            16,
            Line::from(title).centered(),
            Line::from(" '/' = commands, 'I' = license ").centered(),
        );
        let body = surface.content;
        let entries = self.layer_bindings(hints.layer, false);
        self.render_layer(frame, row(area, area.height - 1), hints.layer, false);
        let rows = usize::from(body.height.saturating_sub(1));
        let selected_info = entries
            .clone()
            .nth(hints.selected)
            .and_then(|(_, binding)| binding.info());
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
            let description = binding.description();
            let key = if matches!(hints.layer, Layer::Plain) {
                function_key_label(slot, KeyModifiers::NONE)
            } else {
                format!("F{slot}")
            };
            let text = format!("{key:<3} {:<7}  {description}", binding.label);
            frame.render_widget(Paragraph::new(text).style(style), row(body, visible as u16));
        }
        if body.height > 1
            && let Some(info) = selected_info
        {
            frame.render_widget(
                Paragraph::new(info.id).style(PANEL),
                row(body, body.height - 1),
            );
        }
        surface.close
    }
}

#[cfg(test)]
mod inventory;
