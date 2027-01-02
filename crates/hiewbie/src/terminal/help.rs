use hiewbie_core::{ByteSource, JumpTable, ViewMode};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::differences;
use super::hex_view::HexRows;
use super::modal_keys::{Binding, HelpBinding, NamedKey, help_row};
use super::mouse::{ListGesture, ListPointer};
use super::render::{dialog_surface_layout, dialog_surface_with_tinted_shadow};
use super::{AnalysisPage, Dialog, Ui, is_control_char};

const PANEL: Style = Style::new().fg(Color::Black).bg(Color::Green);
const BODY: Style = PANEL.fg(Color::LightYellow);
const SELECTED: Style = Style::new().fg(Color::White).bg(Color::Black);

impl<S: ByteSource> Ui<S> {
    pub(super) fn active_help(&mut self) -> Option<&mut Help> {
        if let Some(save) = &mut self.save_display {
            return match save {
                super::SaveDisplay::CopyPath(prompt) => prompt.help.as_mut(),
                super::SaveDisplay::Unfinished(review) => review.help.as_mut(),
                _ => None,
            };
        }
        match self.dialog.as_mut()? {
            Dialog::Help(help) => Some(help),
            Dialog::Analysis(dialog) => dialog.help.as_mut(),
            Dialog::PeChecksum(dialog) => dialog.help.as_mut(),
            Dialog::LogicalSection(section) => section.help.as_mut(),
            Dialog::Search(search) => search.help.as_mut(),
            Dialog::MultiSearch(panel) => panel.help.as_mut(),
            Dialog::Replacement(panel) => panel.help.as_mut(),
            Dialog::CommandIndex(index) => index.help.as_mut(),
            Dialog::CursorOffsets(offsets) => offsets.help.as_mut(),
            Dialog::IntegerChoice(choice) => choice.help.as_mut(),
            Dialog::Input(input) => input.help.as_mut(),
            Dialog::Base(base) => base.help.as_mut(),
            Dialog::TextEncoding(picker) => picker.help(),
            Dialog::Strings(browser) => browser.help.as_mut(),
            Dialog::References(browser) => browser.help.as_mut(),
            Dialog::Patches(browser) => browser.help.as_mut(),
            Dialog::Compare(panel) => panel.help.as_mut(),
            Dialog::PatchGroups(panel) => panel.help.as_mut(),
            Dialog::Live(window) => window.help.as_mut(),
            Dialog::BlockTransfer(confirmation) => confirmation.help.as_mut(),
            Dialog::BlockRead(form) => form.help.as_mut(),
            Dialog::BlockWrite(form) => form.help.as_mut(),
            Dialog::Annotations(panel) => panel.help()?.as_mut(),
            Dialog::NameTransfer(panel) => panel.help.as_mut(),
            Dialog::Crypt(panel) => panel.help.as_mut(),
            Dialog::Macro(panel) => panel.help().as_mut(),
            Dialog::Extensions(picker) => picker.help.as_mut(),
            Dialog::Screen(panel) => panel.help.as_mut(),
            Dialog::Calculator => self.calculator.help.as_mut(),
            Dialog::Assembly(input) => input.help.as_mut(),
            Dialog::BytePattern(input) => input.help.as_mut(),
            Dialog::Integer(input) => input.help.as_mut(),
            Dialog::PasteReview(review) => review.help.as_mut(),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum HelpTopic {
    /// The differences from HIEW 8.63. Typed letters filter them.
    Differences,
    Files {
        more: bool,
    },
    HistoryFiles,
    HistoryAlternate,
    FileFilter,
    ArchivePassword,
    DevicePath,
    DeviceReview,
    StringInput,
    StringsGoto,
    GotoInput,
    RawBaseInput,
    HeaderFieldInput,
    DisplayBase,
    Names,
    NamesFilter,
    MarkColor,
    NamesTransferReview,
    CodePage,
    CommandFilter,
    CommandArguments,
    View(ViewMode),
    Edit(ViewMode),
    Search,
    FileSetSetup,
    FileSetReview,
    FileSetResults,
    ReplacementInput,
    ReplacementReview,
    ReplacementConfirm,
    ReplacementMetadata,
    UnicodeSearch,
    Replace,
    TextChart,
    TextTable {
        text_mode: bool,
    },
    TextEncoding {
        catalog: bool,
    },
    Assembly,
    Fill,
    FillAssembly,
    XorPattern,
    XorAssembly,
    CryptDraft,
    CryptSettings,
    CryptInstruction,
    CryptPreview,
    CryptPath,
    SearchAssembly,
    ExecutableMetadata(AnalysisPage),
    ExtensionScreen,
    PeHeader,
    PeHeaderEdit,
    PeDirectories,
    PeMetadata(AnalysisPage),
    CoffAuxiliaries,
    PeImports,
    PeImportPicker,
    PeExports,
    SymbolFilter,
    PeSections,
    PeResources,
    PeExceptions,
    PeRawImports,
    PeResourceStrings,
    PeResourceFilter,
    PeChecksum,
    LogicalSection,
    LeLogicalPage,
    LogicalPage,
    LogicalSegment,
    LogicalRange,
    DosHeader,
    /// HIEW's MZ window on a file without an executable header (FK-19).
    RawDosHeader,
    /// Hiewbie's window for the explicit DOS COM interpretation (COM-01).
    DosCom,
    LinearHeader,
    LinearObjects,
    LinearExports,
    NeHeader,
    NeSegments,
    NeExports,
    NeSelfLoader,
    NetwareHeader,
    LegacyFlags,
    LegacyModules {
        raw_record: bool,
    },
    Decoder,
    OffsetTable,
    OffsetChoices,
    IntegerChoice,
    PasteReview,
    BitsEdit,
    Strings,
    StringsStore {
        confirming: bool,
    },
    ReferenceResults,
    Patches,
    PatchReplace,
    Compare,
    Live,
    PatchGroups,
    BlockTransfer,
    BlockRead,
    BlockReadReview,
    BlockWrite,
    BlockWriteFormat,
    BlockWriteReplace,
    Extensions,
    ResidentView,
    ScreenExport,
    ScreenReplace,
    Calculator,
    MacroList,
    UnfinishedEdit,
    MacroSteps,
}

impl HelpTopic {
    fn title(self) -> &'static str {
        match self {
            Self::Differences => "[Differences from HIEW 8.63]",
            Self::Files { .. } => "[FileList]",
            Self::HistoryFiles => "[HistoryFiles]",
            Self::HistoryAlternate => "[History path]",
            Self::FileFilter => "[GetStringPattern]",
            Self::ArchivePassword => "[Password]",
            Self::DevicePath => "[Device path]",
            Self::DeviceReview => "[Device review]",
            Self::StringInput
            | Self::StringsGoto
            | Self::GotoInput
            | Self::RawBaseInput
            | Self::CodePage => "[StringEdit]",
            Self::HeaderFieldInput => "[Header field]",
            Self::DisplayBase => "[Base]",
            Self::Names => "[Names]",
            Self::NamesFilter => "[Names filter]",
            Self::MarkColor => "[Color mark]",
            Self::NamesTransferReview => "[Names review]",
            Self::CommandFilter => "[Command filter]",
            Self::CommandArguments => "[Command arguments]",
            Self::View(ViewMode::Text) => "[Text]",
            Self::View(ViewMode::Hex) => "[Hex]",
            Self::View(ViewMode::Code) => "[Code]",
            Self::Edit(ViewMode::Text) => "[TextEdit]",
            Self::Edit(ViewMode::Hex) => "[HexEdit]",
            Self::Edit(ViewMode::Code) => "[CodeEdit]",
            Self::Search | Self::UnicodeSearch | Self::Replace => "[FindEdit]",
            Self::FileSetSetup => "[File-set search setup]",
            Self::FileSetReview => "[File-set review]",
            Self::FileSetResults => "[File-set results]",
            Self::ReplacementInput => "[Replacement input]",
            Self::ReplacementReview => "[Replacement review]",
            Self::ReplacementConfirm | Self::ReplacementMetadata => "[Confirm replacement]",
            Self::TextChart => "[XlatChart]",
            Self::TextTable { .. } => "[XlatTable]",
            Self::TextEncoding { .. } => "[Encoding]",
            Self::Assembly => "[Assembler]",
            Self::Fill => "[Fill block]",
            Self::FillAssembly => "[Fill assembler]",
            Self::XorPattern => "[XOR string]",
            Self::XorAssembly => "[XOR assembler]",
            Self::CryptDraft => "[Crypt program]",
            Self::CryptSettings => "[Crypt settings]",
            Self::CryptInstruction => "[Crypt instruction]",
            Self::CryptPreview => "[Crypt preview]",
            Self::CryptPath => "[Crypt file]",
            Self::SearchAssembly => "[Search assembler]",
            Self::ExecutableMetadata(_) => "[Executable metadata]",
            Self::ExtensionScreen => "[Extension view]",
            Self::PeHeader => "[HeaderPE]",
            Self::PeHeaderEdit => "[HeaderEdit]",
            Self::PeDirectories => "[PE directories]",
            Self::PeMetadata(_) => "[PE metadata]",
            Self::CoffAuxiliaries => "[COFF auxiliary records]",
            Self::PeImports => "[PE imports]",
            Self::PeImportPicker => "[PE import DLL picker]",
            Self::PeExports => "[PE exports]",
            Self::SymbolFilter => "[Symbol mask]",
            Self::PeSections => "[PE Object]",
            Self::PeResources => "[PE resources]",
            Self::PeExceptions => "[PE exceptions]",
            Self::PeRawImports => "[PE raw imports]",
            Self::PeResourceStrings => "[PE resource strings]",
            Self::PeResourceFilter => "[Resource filter]",
            Self::PeChecksum => "[PE checksum review]",
            Self::LogicalSection => "[ELF logical section]",
            Self::LeLogicalPage => "[LE logical page]",
            Self::LogicalPage => "[LX logical page]",
            Self::LogicalSegment => "[NE logical segment]",
            Self::LogicalRange => "[LE/LX logical range]",
            Self::DosHeader | Self::RawDosHeader => "[DOS header]",
            Self::DosCom => "[DOS COM]",
            Self::LinearHeader => "[HeaderLX]",
            Self::LinearObjects => "[Linear objects]",
            Self::LinearExports => "[Linear exports]",
            Self::NeHeader => "[NE header]",
            Self::NeSegments => "[NE segments]",
            Self::NeExports => "[NE exports]",
            Self::NeSelfLoader => "[NE self-loader]",
            Self::LegacyFlags => "[Header flags]",
            Self::LegacyModules { .. } => "[Module list]",
            Self::NetwareHeader => "[NetWare header]",
            Self::Decoder => "[Decoder]",
            Self::OffsetTable => "[Offset table]",
            Self::OffsetChoices => "[Go to cursor offset]",
            Self::IntegerChoice => "[Integer edit]",
            Self::PasteReview => "[Paste]",
            Self::BitsEdit => "[BitsEdit]",
            Self::Strings => "[Strings]",
            Self::StringsStore { confirming: false } => "[Strings Store]",
            Self::StringsStore { confirming: true } => "[Replace Strings output]",
            Self::ReferenceResults => "[Reference results]",
            Self::Patches => "[Patches]",
            Self::PatchReplace => "[Replace patch file]",
            Self::Compare => "[Compare]",
            Self::Live => "[Share session]",
            Self::PatchGroups => "[Patch groups]",
            Self::BlockTransfer => "[Block transfer]",
            Self::BlockRead => "[Read block]",
            Self::BlockReadReview => "[Review block import]",
            Self::BlockWrite => "[Write block]",
            Self::BlockWriteFormat => "[Block output format]",
            Self::BlockWriteReplace => "[Update export file]",
            Self::Extensions => "[Extensions]",
            Self::ResidentView => "[Extension view]",
            Self::ScreenExport => "[Save screen]",
            Self::ScreenReplace => "[Replace screen file]",
            Self::Calculator => "[Calculator]",
            Self::MacroList => "[Macro list]",
            Self::UnfinishedEdit => "[Earlier edit]",
            Self::MacroSteps => "[Macro steps]",
        }
    }

    fn sections(self) -> [&'static [Entry]; 3] {
        match self {
            Self::Differences => [&[], &[], &[]],
            Self::Files { more: true } => [FILE_PICKER, FILE_PICKER_MORE, &[]],
            Self::Files { more: false } => [FILE_PICKER, &[], &[]],
            Self::HistoryFiles => [&[], &[], &[]],
            Self::HistoryAlternate => [HISTORY_ALTERNATE, FIELD_EDITING, &[]],
            Self::FileFilter => [FILE_FILTER, &[], &[]],
            Self::ArchivePassword => [ARCHIVE_PASSWORD, FIELD_EDITING, &[]],
            Self::DevicePath => [DEVICE_PATH, FIELD_EDITING, &[]],
            Self::DeviceReview => [DEVICE_REVIEW, &[], &[]],
            Self::StringInput => [FIELD_KEYS, FIELD_HISTORY, FIELD_EDITING],
            Self::StringsGoto => [STRINGS_GOTO, NUMERIC_FIELD_EDITING, &[]],
            Self::GotoInput => [GOTO_INPUT, FIELD_HISTORY, NUMERIC_FIELD_EDITING],
            Self::RawBaseInput => [RAW_BASE_INPUT, FIELD_HISTORY, NUMERIC_FIELD_EDITING],
            Self::HeaderFieldInput => [HEADER_FIELD_INPUT, NUMERIC_FIELD_EDITING, &[]],
            Self::DisplayBase => [DISPLAY_BASE, FIELD_EDITING, &[]],
            Self::Names => [NAMES_LIST, &[], &[]],
            Self::NamesFilter => [NAMES_FILTER, FIELD_EDITING, &[]],
            Self::MarkColor => [MARK_COLOR, &[], &[]],
            Self::NamesTransferReview => [NAMES_TRANSFER_REVIEW, &[], &[]],
            Self::CodePage => [FIELD_KEYS, &[], FIELD_EDITING],
            Self::CommandFilter => [COMMAND_FILTER_KEYS, COMMAND_FIELD_EDITING, &[]],
            Self::CommandArguments => [COMMAND_ARGUMENT_KEYS, COMMAND_FIELD_EDITING, &[]],
            Self::View(ViewMode::Text) => [TEXT, TEXT_MORE, VIEW_FALLBACKS],
            Self::View(ViewMode::Hex) => [HEX, HEX_MORE, VIEW_FALLBACKS],
            Self::View(ViewMode::Code) => [CODE, CODE_MORE, VIEW_FALLBACKS],
            Self::Edit(ViewMode::Text) => [TEXT_EDIT, MODIFIER_FALLBACKS, &[]],
            Self::Edit(ViewMode::Hex) => [HEX_EDIT, MODIFIER_FALLBACKS, &[]],
            Self::Edit(ViewMode::Code) => [CODE_EDIT, MODIFIER_FALLBACKS, &[]],
            Self::Search => [FIND, FIND_EDIT_KEYS, NATIVE_FIND_NOTE],
            Self::FileSetSetup => [FILE_SET_SETUP, &[], &[]],
            Self::FileSetReview => [FILE_SET_REVIEW, &[], &[]],
            Self::FileSetResults => [FILE_SET_RESULTS, &[], &[]],
            Self::ReplacementInput => [REPLACEMENT_INPUT, &[], &[]],
            Self::ReplacementReview => [REPLACEMENT_REVIEW, &[], &[]],
            Self::ReplacementConfirm => [REPLACEMENT_CONFIRM, &[], &[]],
            Self::ReplacementMetadata => [REPLACEMENT_METADATA, &[], &[]],
            Self::UnicodeSearch => [UNICODE_FIND, FIND_EDIT_KEYS, &[]],
            Self::Replace => [REPLACE_FIND, REPLACE_EDIT_KEYS, NATIVE_FIND_NOTE],
            Self::TextChart => [TEXT_CHART, &[], &[]],
            Self::TextTable { .. } => [TEXT_TABLE, &[], &[]],
            Self::TextEncoding { catalog } => [
                if catalog { TEXT_CATALOG } else { TEXT_EXTENDED },
                TEXT_ENCODING,
                &[],
            ],
            Self::Assembly => [ASSEMBLY, &[], &[]],
            Self::Fill => [FILL_PATTERN, &[], &[]],
            Self::FillAssembly => [FILL_ASSEMBLY, &[], &[]],
            Self::XorPattern => [XOR_PATTERN, &[], &[]],
            Self::XorAssembly => [XOR_ASSEMBLY, FIELD_HISTORY, FIELD_EDITING],
            Self::CryptDraft => [CRYPT_PROGRAM, CRYPT_RANGE, &[]],
            Self::CryptSettings => [CRYPT_PROGRAM, &[], &[]],
            Self::CryptInstruction => [CRYPT_INSTRUCTION, FIELD_EDITING, &[]],
            Self::CryptPreview => [CRYPT_PREVIEW, &[], &[]],
            Self::CryptPath => [CRYPT_PATH, FIELD_EDITING, &[]],
            Self::SearchAssembly => [SEARCH_ASSEMBLY, FIELD_EDITING, &[]],
            Self::ExtensionScreen => [EXTENSION_SCREEN, &[], &[]],
            Self::ExecutableMetadata(page) | Self::PeMetadata(page) => {
                let selection = match page {
                    AnalysisPage::Fields => METADATA_FIELDS,
                    AnalysisPage::Regions => METADATA_REGIONS,
                    AnalysisPage::FileLayout => METADATA_RANGES,
                    AnalysisPage::Slices if matches!(self, Self::ExecutableMetadata(_)) => {
                        METADATA_SLICES
                    }
                    AnalysisPage::Structures | AnalysisPage::LoadCommands => METADATA_RECORDS,
                    AnalysisPage::ElfPrograms => METADATA_PROGRAMS,
                    AnalysisPage::ElfSections | AnalysisPage::MachOSections => METADATA_SECTIONS,
                    AnalysisPage::MachOSegments => METADATA_SEGMENTS,
                    AnalysisPage::ElfLibraries => METADATA_LIBRARIES,
                    AnalysisPage::SymbolTable => METADATA_SYMBOL_TABLE,
                    page if page.is_symbols() => METADATA_SYMBOLS,
                    _ => &[],
                };
                match self {
                    Self::PeMetadata(AnalysisPage::Symbols) => {
                        [selection, PE_METADATA_NAVIGATION, PE_AUXILIARY_SHORTCUT]
                    }
                    Self::PeMetadata(_) => [selection, PE_METADATA_NAVIGATION, &[]],
                    _ => [selection, METADATA_NAVIGATION, METADATA_NOTES],
                }
            }
            Self::PeHeader => [PE_HEADER, FAILED_HEADER_NOTES, &[]],
            Self::PeHeaderEdit => [PE_HEADER_EDIT, &[], &[]],
            Self::PeDirectories => [PE_DIRECTORIES, &[], &[]],
            Self::CoffAuxiliaries => [COFF_AUXILIARIES, &[], &[]],
            Self::PeImports => [PE_IMPORTS, &[], &[]],
            Self::PeImportPicker => [PE_IMPORT_PICKER, &[], &[]],
            Self::PeExports => [PE_EXPORTS, &[], &[]],
            Self::SymbolFilter => [SYMBOL_FILTER, FIELD_HISTORY, FIELD_EDITING],
            Self::PeSections => [PE_SECTIONS, &[], &[]],
            Self::PeResources => [PE_RESOURCES, &[], &[]],
            Self::PeExceptions => [PE_EXCEPTIONS, &[], &[]],
            Self::PeRawImports => [PE_RAW_IMPORTS, &[], &[]],
            Self::PeResourceStrings => [PE_RESOURCE_STRINGS, &[], &[]],
            Self::PeResourceFilter => [PE_RESOURCE_FILTER, FIELD_HISTORY, FIELD_EDITING],
            Self::PeChecksum => [PE_CHECKSUM, &[], &[]],
            Self::LogicalSection
            | Self::LeLogicalPage
            | Self::LogicalPage
            | Self::LogicalSegment
            | Self::LogicalRange => [LOGICAL_SECTION, &[], &[]],
            // The MZ window adds its own header notes (HDR-05).
            Self::DosHeader => [LEGACY_HEADER, &[], &[]],
            Self::LinearHeader | Self::NetwareHeader => [LEGACY_HEADER, FAILED_HEADER_NOTES, &[]],
            Self::RawDosHeader => [RAW_DOS_HEADER, &[], &[]],
            Self::DosCom => [DOS_COM, &[], &[]],
            Self::LinearObjects => [LINEAR_OBJECTS, &[], &[]],
            Self::LinearExports => [LINEAR_EXPORTS, &[], &[]],
            Self::NeHeader => [NE_HEADER, FAILED_HEADER_NOTES, &[]],
            Self::NeSegments => [NE_SEGMENTS, &[], &[]],
            Self::NeExports => [NE_EXPORTS, &[], &[]],
            Self::NeSelfLoader | Self::LegacyFlags => [LEGACY_NESTED_RETURN, &[], &[]],
            Self::LegacyModules { raw_record } => [
                LEGACY_MODULE_NAVIGATION,
                if raw_record {
                    LINEAR_IMPORT_RECORD
                } else {
                    &[]
                },
                LEGACY_NESTED_RETURN,
            ],
            Self::Decoder => [DECODER, &[], &[]],
            Self::OffsetTable => [OFFSET_KEYS, OFFSET_TABLE_KEYS, &[]],
            Self::OffsetChoices => [OFFSET_KEYS, &[], &[]],
            Self::IntegerChoice => [INTEGER_CHOICE_KEYS, &[], &[]],
            Self::PasteReview => [PASTE_REVIEW_KEYS, &[], &[]],
            Self::BitsEdit => [BITS_EDIT, &[], &[]],
            Self::Strings => [STRING_BROWSER, &[], &[]],
            Self::StringsStore { confirming: false } => [STRING_STORE, FIELD_EDITING, &[]],
            Self::StringsStore { confirming: true } => [STRING_STORE_REPLACE, &[], &[]],
            Self::ReferenceResults => [REFERENCE_RESULTS, &[], &[]],
            Self::Patches => [PATCH_REVIEW, &[], &[]],
            Self::PatchReplace => [PATCH_REPLACE, &[], &[]],
            Self::Compare => [COMPARE, &[], &[]],
            Self::Live => [LIVE, &[], &[]],
            Self::PatchGroups => [PATCH_GROUPS, &[], &[]],
            Self::BlockTransfer => [BLOCK_TRANSFER, &[], &[]],
            Self::BlockRead => [BLOCK_READ, &[], &[]],
            Self::BlockReadReview => [BLOCK_READ_REVIEW, &[], &[]],
            Self::BlockWrite => [BLOCK_WRITE, &[], &[]],
            Self::BlockWriteFormat => [BLOCK_WRITE_FORMAT, &[], &[]],
            Self::BlockWriteReplace => [BLOCK_WRITE_REPLACE, &[], &[]],
            Self::Extensions => [EXTENSION_LIST, &[], &[]],
            Self::ResidentView => [RESIDENT_VIEW, &[], &[]],
            Self::ScreenExport => [SCREEN_EXPORT, &[], &[]],
            Self::ScreenReplace => [SCREEN_REPLACE, &[], &[]],
            Self::Calculator => [CALCULATOR_HELP, &[], &[]],
            Self::MacroList => [MACRO_LIST, &[], &[]],
            Self::UnfinishedEdit => [UNFINISHED_EDIT, &[], &[]],
            Self::MacroSteps => [MACRO_STEPS, &[], &[]],
        }
    }
}

#[derive(Debug)]
pub(super) struct Help {
    topic: HelpTopic,
    /// The words that the listed differences have.
    filter: Option<String>,
    /// The Help that Esc shows again.
    below: Option<Box<Help>>,
    /// What an extension says about itself, above everything else.
    notes: Vec<String>,
    commands: Vec<HelpBinding>,
    /// The keys of an extension, after its notes.
    named: Vec<NamedKey>,
    function_rows: Vec<HelpBinding>,
    hex_rows: Option<HexRows>,
    inspector: Option<bool>,
    jump_table: JumpTable,
    pointer: ListPointer,
    selected: usize,
    first: usize,
    rows: usize,
}

pub(super) enum HelpAction {
    Continue,
    Close,
    Run(KeyEvent),
    ToggleHexRows,
    ToggleInspector,
}

impl Help {
    pub(super) fn new(topic: HelpTopic) -> Self {
        Self {
            topic,
            filter: None,
            below: None,
            notes: Vec::new(),
            commands: Vec::new(),
            named: Vec::new(),
            function_rows: Vec::new(),
            hex_rows: None,
            inspector: None,
            jump_table: JumpTable::default(),
            pointer: ListPointer::default(),
            selected: 0,
            first: 0,
            rows: 1,
        }
    }

    /// The list of the differences from HIEW 8.63.
    pub(super) fn differences(below: Option<Self>) -> Self {
        Self {
            filter: Some(String::new()),
            below: below.map(Box::new),
            notes: differences::rows("").0,
            ..Self::new(HelpTopic::Differences)
        }
    }

    /// Whether typed letters belong to the filter and are no commands of Help.
    pub(super) const fn filters(&self) -> bool {
        self.filter.is_some()
    }

    pub(super) fn into_below(self) -> Option<Self> {
        self.below.map(|below| *below)
    }

    fn filter_key(&mut self, key: KeyEvent) -> bool {
        const LONGEST: usize = 24;
        let Some(filter) = &mut self.filter else {
            return false;
        };
        match (key.code, key.modifiers) {
            (KeyCode::Char(letter), KeyModifiers::NONE | KeyModifiers::SHIFT) => {
                if filter.chars().count() < LONGEST && !(filter.is_empty() && letter == ' ') {
                    filter.push(letter);
                }
            }
            (KeyCode::Backspace, KeyModifiers::NONE) => {
                filter.pop();
            }
            _ => return false,
        }
        self.notes = differences::rows(filter).0;
        self.selected = 0;
        self.first = 0;
        true
    }

    /// Show `text` first, under a heading, and then the usual rows.
    pub(super) fn with_notes(mut self, heading: String, text: &[String]) -> Self {
        if !text.is_empty() {
            self.notes = [&[heading, String::new()], text].concat();
        }
        self
    }

    /// Show the keys of an extension, which run from here as well.
    pub(super) fn with_named_keys(mut self, keys: Vec<NamedKey>) -> Self {
        self.named = keys;
        self
    }

    pub(super) fn with_jump_table(mut self, jump_table: JumpTable) -> Self {
        self.jump_table = jump_table;
        self
    }

    /// Only top-level Hex Help can change the layout of the current session.
    pub(super) fn with_hex_rows(mut self, rows: HexRows) -> Self {
        if matches!(
            self.topic,
            HelpTopic::View(ViewMode::Hex) | HelpTopic::Edit(ViewMode::Hex)
        ) {
            self.hex_rows = Some(rows);
        }
        self
    }

    pub(super) fn with_inspector(mut self, wide: bool, enabled: bool) -> Self {
        if wide
            && matches!(
                self.topic,
                HelpTopic::View(ViewMode::Hex | ViewMode::Code)
                    | HelpTopic::Edit(ViewMode::Hex | ViewMode::Code)
            )
        {
            self.inspector = Some(enabled);
        }
        self
    }

    fn layout_settings(&self) -> Option<[Entry; 3]> {
        self.hex_rows.map(|rows| {
            [
                section(25, "Settings"),
                Entry::Text("Profile layout.wide or --wide-layout / --hiew-layout"),
                Entry::HexRows(rows),
            ]
        })
    }

    pub(super) fn with_bindings<Action>(mut self, bindings: &[Binding<Action>]) -> Self {
        self.commands = bindings.iter().filter_map(Binding::help).collect();
        self
    }

    pub(super) fn with_function_rows(
        mut self,
        bindings: impl IntoIterator<Item = HelpBinding>,
    ) -> Self {
        self.function_rows = bindings.into_iter().collect();
        self
    }

    pub(super) fn with_extra_commands(
        mut self,
        bindings: impl IntoIterator<Item = HelpBinding>,
    ) -> Self {
        self.commands.extend(bindings);
        self
    }

    fn entries(&self) -> impl Iterator<Item = Entry> + '_ {
        let notes = (0..self.notes.len()).map(Entry::Note);
        let end = self.has_keys_heading().then_some(section(2, "Keys"));
        let named = (0..self.named.len()).map(Entry::Named);
        let commands = self.commands.iter().copied().map(Entry::Binding);
        notes
            .chain(end)
            .chain(named)
            .chain(commands)
            .chain(
                self.topic
                    .sections()
                    .into_iter()
                    .flatten()
                    .map(|entry| entry.with_function_binding(&self.function_rows)),
            )
            .chain(self.inspector.map(|on| {
                Entry::Key(
                    "V",
                    if on {
                        "Inspector on - hide cursor or branch details"
                    } else {
                        "Inspector off - show details in spare columns"
                    },
                )
            }))
            .chain(self.layout_settings().into_iter().flatten())
    }

    #[cfg(test)]
    pub(super) fn binding_rows(&self) -> impl Iterator<Item = (usize, HelpBinding)> + '_ {
        self.entries().enumerate().filter_map(|(index, entry)| {
            if let Entry::Binding(binding) = entry {
                Some((index, binding))
            } else {
                None
            }
        })
    }

    fn has_keys_heading(&self) -> bool {
        !self.notes.is_empty() && self.filter.is_none()
    }

    fn reference_len(&self) -> usize {
        self.notes.len()
            + usize::from(self.has_keys_heading())
            + self.named.len()
            + self.commands.len()
            + self
                .topic
                .sections()
                .iter()
                .map(|section| section.len())
                .sum::<usize>()
    }

    fn len(&self) -> usize {
        self.reference_len()
            + usize::from(self.inspector.is_some())
            + self.layout_settings().map_or(0, |rows| rows.len())
    }

    /// An active Help consumes input unless the user runs a documented binding.
    pub(super) fn route_key(help: &mut Option<Self>, key: KeyEvent) -> Option<KeyEvent> {
        let Some(active) = help else { return Some(key) };
        match active.action(key) {
            HelpAction::Continue | HelpAction::ToggleHexRows | HelpAction::ToggleInspector => None,
            HelpAction::Close => {
                *help = None;
                None
            }
            HelpAction::Run(command) => {
                *help = None;
                Some(command)
            }
        }
    }

    pub(super) fn action(&mut self, key: KeyEvent) -> HelpAction {
        if self.filter_key(key) {
            return HelpAction::Continue;
        }
        if self.inspector.is_some()
            && key.modifiers.is_empty()
            && key.kind == KeyEventKind::Press
            && (matches!(key.code, KeyCode::Char('v' | 'V'))
                || (key.code == KeyCode::Char(' ') && self.selected == self.reference_len()))
        {
            return HelpAction::ToggleInspector;
        }
        if key.code == KeyCode::Char(' ')
            && key.modifiers.is_empty()
            && let Some((command, available)) = match self.entries().nth(self.selected) {
                Some(Entry::HexRows(_)) if key.kind == KeyEventKind::Press => {
                    return HelpAction::ToggleHexRows;
                }
                Some(Entry::Binding(binding)) => Some((binding.key, binding.available)),
                Some(Entry::Named(index)) => {
                    let named = &self.named[index];
                    Some((named.key, named.available))
                }
                _ => None,
            }
        {
            return if available && key.kind == KeyEventKind::Press {
                HelpAction::Run(command)
            } else {
                HelpAction::Continue
            };
        }
        if self.closes(key) {
            HelpAction::Close
        } else {
            HelpAction::Continue
        }
    }

    // Static reference rows keep their ordinary dismissal behavior.
    pub(super) fn closes(&mut self, key: KeyEvent) -> bool {
        self.pointer.reset();
        if is_control_char(key, 'c') {
            return true;
        }
        if !key.modifiers.is_empty() {
            return false;
        }
        let last = self.len() - 1;
        match key.code {
            KeyCode::Esc | KeyCode::Enter => return true,
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(last),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = last,
            KeyCode::PageUp => self.selected = self.first.saturating_sub(self.rows),
            KeyCode::PageDown => self.selected = (self.first + 2 * self.rows - 1).min(last),
            _ => {}
        }
        self.keep_selection_visible(last + 1);
        false
    }

    pub(super) fn mouse(
        &mut self,
        event: ratatui::crossterm::event::MouseEvent,
        now: std::time::Instant,
    ) -> Option<bool> {
        match self.pointer.gesture(event, now)? {
            ListGesture::Close => {
                Some(self.closes(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)))
            }
            ListGesture::Scroll(forward) => {
                let code = if forward { KeyCode::Down } else { KeyCode::Up };
                Some(self.closes(KeyEvent::new(code, KeyModifiers::NONE)))
            }
            ListGesture::Select(index) | ListGesture::Activate(index) => {
                self.selected = index;
                Some(false)
            }
        }
    }

    pub(super) fn clear_pointer(&mut self) {
        self.pointer = ListPointer::default();
    }

    fn keep_selection_visible(&mut self, len: usize) {
        let first_visible = self.selected.saturating_sub(self.rows - 1);
        self.first = self.first.clamp(first_visible, self.selected);
        self.first = self.first.min(len.saturating_sub(self.rows));
    }

    fn row_text(&self, entry: Entry) -> String {
        match entry {
            Entry::Note(index) => self.notes[index].clone(),
            Entry::Named(index) => self.named[index].help_row(),
            entry => entry.text(self.jump_table),
        }
    }

    fn surface_width(&self, columns: u16, layout: crate::settings::Layout) -> u16 {
        let available = columns.saturating_sub(8);
        if !layout.wide || columns <= 100 {
            return available;
        }
        // Keep the 100-column frame unless a row would be clipped. Measure
        // all rows, including a possible focus stripe, so scrolling never
        // changes the width. The surface adds two margins, two borders,
        // two selection insets and (except in Calc) one leading space.
        let padding = 8 + u16::from(!matches!(self.topic, HelpTopic::Calculator));
        let longest = self
            .entries()
            .map(|entry| Line::from(self.row_text(entry)).width())
            .max()
            .unwrap_or(0);
        let width = u16::try_from(longest)
            .unwrap_or(u16::MAX)
            .saturating_add(padding);
        // A long row can use half of each side margin. The two cells left on
        // the right hold the shadow.
        width.max(92).min(columns - 4)
    }

    pub(super) fn render(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        layout: crate::settings::Layout,
    ) {
        let len = self.len();
        // HIEW 8.63 sizes these frames by its own Help text: 15 rows in
        // CodeEdit and FindEdit, 18 in HexEdit and at least 27 in FileList.
        // Additional commands scroll within that frame.
        let preferred_height = match self.topic {
            // FK-38: Search and Unicode Search use the CodeEdit frame.
            HelpTopic::Edit(ViewMode::Code) | HelpTopic::Search | HelpTopic::UnicodeSearch => 19,
            HelpTopic::Edit(ViewMode::Hex) => 22,
            HelpTopic::Files { .. } => 31,
            // Keep the four reference rows (FK-45) unless both Text-only
            // commands fit below them in the wide layout.
            HelpTopic::TextTable { text_mode: true }
                if layout.wide && area.width > 100 && area.height >= 14 =>
            {
                10
            }
            HelpTopic::TextTable { .. } => 8,
            // HIEW 8.63 opens the macro list Help in a 13-row frame (#920);
            // the further rows scroll.
            HelpTopic::MacroList => 15,
            // The window keeps its size while the filter changes.
            HelpTopic::Differences => u16::MAX,
            _ => self.reference_len() as u16 + 4,
        };
        let height = preferred_height.min(area.height.saturating_sub(4));
        // Center on the lower middle row for an even console height.
        let center = Rect::new(
            area.x,
            area.y.saturating_add(1),
            area.width,
            area.height.saturating_sub(1),
        );
        let width = self.surface_width(area.width, layout);
        let height = height.max(5).min(center.height);
        let title = match self.filter.as_deref() {
            Some("") => Line::from(" Differences from HIEW 8.63, type to search "),
            Some(filter) => {
                let count = differences::rows(filter).1;
                Line::from(format!(" Differences from HIEW 8.63: {filter}_ ({count}) "))
            }
            None => Line::from(self.topic.title()),
        }
        .centered();
        let surface = if matches!(self.topic, HelpTopic::HistoryFiles) {
            dialog_surface_with_tinted_shadow(frame, center, width, height, title, PANEL)
        } else {
            dialog_surface_layout(frame, center, width, height, title, PANEL)
        };
        let content = surface.content;
        self.rows = usize::from(content.height).max(1);
        self.keep_selection_visible(len);

        let highlight = content.inner(Margin::new(1, 0));
        self.pointer
            .frame(highlight, self.first, len, surface.close);
        let calculator = matches!(self.topic, HelpTopic::Calculator);
        for (index, entry) in self
            .entries()
            .enumerate()
            .skip(self.first)
            .take(usize::from(content.height))
        {
            let y = content.y + (index - self.first) as u16;
            let selected = index == self.selected;
            if selected {
                frame.render_widget(
                    Paragraph::new("").style(SELECTED),
                    Rect::new(highlight.x, y, highlight.width, 1),
                );
            }
            let x = highlight
                .x
                .saturating_add(u16::from(!calculator))
                .min(content.right());
            let edge = if selected {
                highlight.right()
            } else {
                content.right()
            };
            let width = edge.saturating_sub(x);
            if width == 0 {
                continue;
            }
            let style = if selected { SELECTED } else { BODY };
            let text = self.row_text(entry);
            // The extension limit counts characters. A row is clipped in
            // terminal cells, with the last cell reserved for the marker.
            let line = Line::styled(text, style);
            let clipped = line.width() > usize::from(width);
            let row = Rect::new(x, y, width - u16::from(clipped), 1);
            frame.render_widget(Paragraph::new(line).style(style), row);
            if clipped {
                frame.render_widget(
                    Span::styled("►", if selected { SELECTED } else { PANEL }),
                    Rect::new(row.right(), y, 1, 1),
                );
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Entry {
    HexRows(HexRows),
    Key(&'static str, &'static str),
    JumpTargets,
    JumpReturn,
    Function(&'static str, &'static str, &'static str),
    Binding(HelpBinding),
    Section(usize, &'static str),
    Text(&'static str),
    /// A line of [`Help::notes`].
    Note(usize),
    /// One of [`Help::named`].
    Named(usize),
}

/// The keys without a function number that Help of a view lists, with the
/// chords of a keyboard that has all of them.
#[cfg(test)]
pub(super) fn view_keys(mode: ViewMode) -> Vec<&'static str> {
    HelpTopic::View(mode)
        .sections()
        .into_iter()
        .flatten()
        .filter_map(|entry| match *entry {
            Entry::Key(binding, _) => Some(binding),
            Entry::JumpTargets => Some("1..9, A..Z"),
            Entry::JumpReturn => Some("0"),
            _ => None,
        })
        // A mark of a row is not a key.
        .filter(|binding| !binding.is_empty() && !binding.starts_with("--"))
        .map(|binding| match binding {
            FIRST_FILE_KEY => "Ctrl-Home",
            LAST_FILE_KEY => "Ctrl-End",
            _ => binding,
        })
        .collect()
}

const fn key(binding: &'static str, description: &'static str) -> Entry {
    Entry::Key(binding, description)
}

const fn function(binding: &'static str, label: &'static str, description: &'static str) -> Entry {
    Entry::Function(binding, label, description)
}

const fn section(lead: usize, title: &'static str) -> Entry {
    Entry::Section(lead, title)
}

impl Entry {
    fn with_function_binding(self, bindings: &[HelpBinding]) -> Self {
        let Self::Function(chord, label, _) = self else {
            return self;
        };
        if bindings.is_empty() {
            return self;
        }
        let Some(key) = function_key(chord) else {
            return self;
        };
        if let Some(&binding) = bindings.iter().find(|binding| binding.key == key) {
            Self::Binding(HelpBinding {
                label: if binding.label.is_empty() {
                    label
                } else {
                    binding.label
                },
                ..binding
            })
        } else {
            Self::Function(chord, label, "Unavailable in this context")
        }
    }

    fn text(self, jump_table: JumpTable) -> String {
        match self {
            Self::HexRows(rows) => {
                let mode = match rows {
                    HexRows {
                        fixed: true, line, ..
                    } => &format!("Fixed ({} bytes)", line.bytes()) as &str,
                    HexRows { wide: true, .. } => "Wide (up to 32)",
                    _ => "HIEW (up to 16)",
                };
                format!("Hex rows          - {mode}   Space to switch")
            }
            Self::Key(binding, description) => format!("{binding:<17} - {description}"),
            Self::JumpTargets => {
                let keys = if jump_table == JumpTable::default() {
                    "1..9, A..Z".to_owned()
                } else {
                    jump_table
                        .target_keys()
                        .iter()
                        .copied()
                        .map(char::from)
                        .collect()
                };
                if keys.is_empty() {
                    "JumpTable         - No destination labels configured".into()
                } else {
                    format!("{keys:<17} - Follow a displayed destination label")
                }
            }
            Self::JumpReturn => format!(
                "{:<17} - Return from a reference or branch",
                jump_table.return_key()
            ),
            Self::Function(binding, label, description) => {
                format!("{binding:<8} - {label:<6} - {description}")
            }
            Self::Binding(binding) => help_row(binding.key, binding.label, binding.description),
            Self::Text(text) => text.to_owned(),
            Self::Note(_) | Self::Named(_) => String::new(),
            Self::Section(lead, title) => {
                let tail = 60 - lead - title.len();
                format!("{} {title} {}", "─".repeat(lead), "─".repeat(tail))
            }
        }
    }
}

fn function_key(chord: &str) -> Option<KeyEvent> {
    let (modifier, function) = chord.split_once('-').unwrap_or(("", chord));
    let modifiers = match modifier {
        "" => KeyModifiers::NONE,
        "Shift" => KeyModifiers::SHIFT,
        "Ctrl" => KeyModifiers::CONTROL,
        "Alt" => KeyModifiers::ALT,
        _ => return None,
    };
    let slot = function.strip_prefix('F')?.parse().ok()?;
    Some(KeyEvent::new(KeyCode::F(slot), modifiers))
}

const OFFSET_KEYS: &[Entry] = &[
    key("Enter", "Follow the selected target"),
    key("Up / Down", "Select the previous or next row"),
    key("PgUp / PgDn", "Move one page"),
    key("Home / End", "Select the first or last row"),
    key("Esc", "Return to the editor at its previous position"),
];

const OFFSET_TABLE_KEYS: &[Entry] = &[key(
    "Backspace",
    "Go to the location of the selected pointer",
)];

const INTEGER_CHOICE_KEYS: &[Entry] = &[
    key("Up / Down", "Select an integer editor"),
    key("Enter", "Open the selected editor"),
    key("1 to 5", "Open that numbered editor directly"),
    key("Esc", "Return to Hex editing"),
];

const PASTE_REVIEW_KEYS: &[Entry] = &[
    key(
        "Enter",
        "Write the bytes at the cursor; Ctrl-Z takes them back",
    ),
    key("Esc", "Return to Hex edit without a change"),
    key("Ctrl-V", "Read the clipboard again, or another pasted text"),
    Entry::Text("The first part that does not fit refuses the whole text."),
];

const PE_CHECKSUM: &[Entry] = &[
    key(
        "Enter",
        "Stage the changed checksum when the file is writable",
    ),
    key("Esc / Ctrl-C", "Cancel the checksum review"),
    Entry::Text("After staging, F9 saves the edit transaction."),
];

const NE_HEADER: &[Entry] = &[
    key("H", "Browse header fields and their backing bytes"),
    key("T", "Browse all NE structure records"),
    key("G", "Browse checked file and virtual ranges"),
    key("Escape", "Return to the document"),
];

const NE_SEGMENTS: &[Entry] = &[
    key("Up / Down", "Select a segment"),
    key("Enter", "Follow the selected segment's stored file bytes"),
    key("R", "Go to the exact segment-table record"),
    key("Esc", "Return to the NE header"),
];

const LINEAR_EXPORTS: &[Entry] = &[
    key("Up / Down", "Select an export"),
    key("Enter", "Follow a checked local entry"),
    key("D", "Open a packed target read-only"),
    key("R", "Go to the exact entry-table record"),
    key("Esc", "Return to the linear header"),
];

const NE_EXPORTS: &[Entry] = &[
    key("Up / Down", "Select a named export"),
    key("Enter", "Follow the checked export in Decode"),
    key("Esc", "Return to the NE header"),
];

const LINEAR_OBJECTS: &[Entry] = &[
    key("Up / Down", "Select a checked object"),
    key(
        "Enter",
        "Follow the first stored page of the selected object",
    ),
    key("R", "Go to the exact object-table record"),
    key("Esc", "Return to the linear header"),
];

const LOGICAL_SECTION: &[Entry] = &[
    key("Up / Down", "Scroll by one row of decoded bytes"),
    key("PgUp / PgDn", "Scroll by eight rows of decoded bytes"),
    key("Home / End", "Move to the first or last row"),
    key("Esc / Ctrl-C", "Return to the selected structure or symbol"),
    Entry::Text("Offsets in this read-only view are relative to the decoded data."),
];

const TEXT_TABLE: &[Entry] = &[
    function("F4", "CodePg", "Edit the Unicode output code page"),
    function("F6", "Even/Odd", "Set Unicode byte alignment"),
    function("F8", "Next", "Apply the table after the current one"),
    function("F9", "Table", "Inspect a single-byte table"),
    function(
        "F2",
        "Native",
        "Browse the searchable native encoding catalog",
    ),
    function(
        "F7",
        "Detect",
        "Detect the encoding of the marked block or file prefix",
    ),
];

const TEXT_CATALOG: &[Entry] = &[
    key(
        "Type / Ctrl-U",
        "Find name, alias, family, code page / clear",
    ),
    function("F2", "Star", "Toggle a favorite in this session"),
    function("F3", "Stars", "Filter favorites"),
    function("F4", "CodePg", "Edit the Unicode output code page"),
    function("F5", "Recent", "Filter recent native encodings"),
    Entry::Text("Preview leaves bytes and undo intact. Encoding is strict."),
];

const TEXT_EXTENDED: &[Entry] = &[function(
    "F2",
    "Native",
    "Browse the native encoding catalog",
)];

const TEXT_ENCODING: &[Entry] = &[
    key("Enter", "Apply the highlighted encoding"),
    function("F6", "Even/Odd", "Set UTF-16 byte alignment"),
    function("F7", "Detect", "Detect encoding in block or file prefix"),
    function("F8", "Next", "Apply the encoding after the current one"),
    function("F9", "Table", "Inspect a single-byte profile"),
];

const TEXT_CHART: &[Entry] = &[
    key("Up/Down", "Change the background color"),
    key("Left/Right", "Change the foreground color"),
    key("PgUp/PgDn", "Show the previous or next byte table"),
    key("Esc", "Return to the table chooser"),
];

const ESCAPE: Entry = key("Escape", "Quit and restore the original modification time");
const FORWARD: Entry = key(
    "Alt-Backspace",
    "Go forward to the place that Backspace left",
);
const FILE_HISTORY: Entry = key("Ctrl-Backspace", "Browse file history");
const NEXT_FILE: Entry = key("Tab", "Switch to the next recent file");
const SCREEN: Entry = key("Alt-P, Ctrl-P", "Save the current screen to a file");
const CALCULATOR: Entry = key("Alt-=", "Open the calculator");
const INFORMATION: Entry = key(
    "Ctrl-Alt",
    "Hold or I: license; Tab lists modifier keys; / Commands",
);
const MODIFIER_FALLBACKS: &[Entry] = &[
    key("Tab", "Browse the Shift, Ctrl, and Alt function keys"),
    key("I", "License panel; F2 or I: file information"),
];
const REPEAT: Entry = key("Ctrl-Enter", "Repeat the last search");
const COMMENT: Entry = key("Semicolon", "Add or edit a comment at the current byte");
const FUNCTIONS: Entry = section(20, "Functions keys");
const CURSORS: Entry = section(21, "Cursors movement");
const WRITE_BLOCK: Entry = function("F2", "PutBlk", "Export the marked range");
const EDIT: Entry = function("F3", "Edit", "Start a byte edit");
const MODE: Entry = function("F4", "Mode", "Choose a view");
const GOTO: Entry = function("F5", "Goto", "Open the address prompt");
const SEARCH: Entry = function("F7", "Search", "Open the pattern prompt");
const HEADER: Entry = function("F8", "Header", "Inspect the executable");
const FILES: Entry = function("F9", "Files", "Browse files");
const QUIT: Entry = function("F10", "Quit", "Quit with the current modification time");
const MODULES: Entry = function("F11", "Hem", "Open portable extensions (also Ctrl-N)");
const NAMES: Entry = function("F12", "Names", "Browse names, comments, and color ranges");
const GLOBAL: Entry = function(
    "Alt-F1",
    "Global",
    "Toggle virtual addresses and file offsets",
);
const FILL: Entry = function(
    "Alt-F2",
    "FilBlk",
    "Fill the marked range with a repeating pattern",
);
const RELOAD: Entry = function("Alt-F4", "ReLoad", "Reopen the current path");
const STRINGS: Entry = function("Alt-F6", "String", "List readable strings (also Ctrl-W)");
const DIRECTION: Entry = function("Alt-F7", "Direct", "Reverse search direction");
const TABLE: Entry = function("Alt-F8", "Table", "Choose a display translation table");
const LEAVE: Entry = function(
    "Alt-F10",
    "Leave",
    "Close the file and return to the last visit",
);
const ADD_NAME: Entry = function(
    "Alt-F12",
    "AddNam",
    "Add or edit a name at the current byte",
);
const SHIFT_ADD_NAME: Entry = function(
    "Shift-F12",
    "AddNam",
    "Add or edit a name at the current byte",
);
const IMPORT: Entry = function(
    "Ctrl-F2",
    "GetBlk",
    "Review and stage bytes from another file",
);
const REPLACE: Entry = function(
    "Ctrl-F3",
    "Replac",
    "Search and replace in the current file",
);
const REREAD: Entry = function("Ctrl-F4", "ReRead", "Read the same file again");
const BASE: Entry = function("Ctrl-F5", "Base", "Adjust displayed addresses");
const OTHER: Entry = function("Ctrl-F7", "Other", "Find a different byte");
const ARGUMENTS: Entry = function("Ctrl-F9", "FilArg", "List the command-line files");
const SAVE_STATE: Entry = function(
    "Ctrl-F10",
    "SavSta",
    "Save staged annotations and session positions",
);
const PREV_FILE: Entry = function("Ctrl-F11", "PrvFil", "Open the previous command-line file");
const FOLLOWING_FILE: Entry = function("Ctrl-F12", "NxtFil", "Open the next command-line file");
const NEXT_SEARCH: Entry = function("Shift-F7", "NextSr", "Repeat in the same direction");
const FIRST_FILE_KEY: &str = if cfg!(target_os = "macos") {
    "Cmd-Up"
} else {
    "Ctrl-Home"
};
const LAST_FILE_KEY: &str = if cfg!(target_os = "macos") {
    "Cmd-Down"
} else {
    "Ctrl-End"
};
// A Mac keyboard has no Insert key, so its Help starts with the other chord.
const INSERT_IN_FIELD_KEY: &str = if cfg!(target_os = "macos") {
    "Ctrl-T / Insert"
} else {
    "Insert / Ctrl-T"
};
const INSERT_IN_FILE_KEY: &str = if cfg!(target_os = "macos") {
    "Ctrl-B / Insert"
} else {
    "Insert / Ctrl-B"
};
const FIRST_BYTE: Entry = key(FIRST_FILE_KEY, "Go to the first file byte");
const LAST_BYTE: Entry = key(LAST_FILE_KEY, "Go to the last file byte");
const BITNESS: Entry = function("Ctrl-F1", "OpSize", "Cycle x86 decoding width");

const HEX: &[Entry] = &[
    key("Enter", "Switch to Code"),
    ESCAPE,
    NEXT_FILE,
    SCREEN,
    CALCULATOR,
    INFORMATION,
    FILE_HISTORY,
    REPEAT,
    COMMENT,
    FUNCTIONS,
    WRITE_BLOCK,
    EDIT,
    MODE,
    GOTO,
    function("F6", "DatRef", "Find a reference to this address"),
    SEARCH,
    HEADER,
    FILES,
    QUIT,
    MODULES,
    NAMES,
    GLOBAL,
    FILL,
    function("Alt-F3", "CryBlk", "Open Crypt for the marked block"),
    RELOAD,
    STRINGS,
    DIRECTION,
    TABLE,
    LEAVE,
    ADD_NAME,
    IMPORT,
    REPLACE,
    REREAD,
    BASE,
    OTHER,
    ARGUMENTS,
    SAVE_STATE,
    PREV_FILE,
    FOLLOWING_FILE,
    function("Shift-F2", "DelBlk", "Stage removal of the marked range"),
    function("Shift-F3", "Insert", "Insert a run of bytes at the cursor"),
    function(
        "Shift-F4",
        "PrtBlk",
        "Export the marked block as a text dump",
    ),
];

const COPY_BLOCK: Entry = function("Shift-F5", "CpyBlk", "Copy the fixed block at the cursor");
const MOVE_BLOCK: Entry = function("Shift-F6", "MovBlk", "Move the fixed block to the cursor");

const OFFSET_TABLE: Entry = function(
    "Shift-F9",
    "OffTbl",
    "Browse offsets stored near the cursor",
);
const GO_UNDER_CURSOR: Entry = function(
    "Shift-F10",
    "GoCurs",
    "Choose an offset width and destination view",
);

const HEX_MORE: &[Entry] = &[
    COPY_BLOCK,
    MOVE_BLOCK,
    NEXT_SEARCH,
    OFFSET_TABLE,
    GO_UNDER_CURSOR,
    function(
        "Shift-F11",
        "Jump",
        "Follow an unsigned displacement at the cursor",
    ),
    SHIFT_ADD_NAME,
    key("Alt-M", "Color the completed block or current byte"),
    key("Alt-N", "Go to the next active color mark"),
    CURSORS,
    key("Ctrl-Right", "Shift the screen right by one byte"),
    key("Ctrl-Left", "Shift the screen left by one byte"),
    FIRST_BYTE,
    LAST_BYTE,
    key("Ctrl-PgDn", "Scroll forward by one row"),
    key("Ctrl-PgUp", "Scroll backward by one row"),
    section(26, "Block"),
    key("*", "Start, finish, or clear the mark"),
    key("Ctrl-* / Ctrl-K", "Mark every byte"),
    key("Alt-*", "Adjust the marked range"),
    key("[ / ]", "Go to the start or end of the block"),
    key("Ctrl-X", "Open Base without the function-key chord"),
];

const TEXT: &[Entry] = &[
    key("Enter", "Switch to Hex"),
    NEXT_FILE,
    ESCAPE,
    SCREEN,
    CALCULATOR,
    INFORMATION,
    FILE_HISTORY,
    REPEAT,
    section(20, "Function  keys"),
    function("F2", "Wrap", "Toggle line wrapping"),
    MODE,
    GOTO,
    function("F6", "LnFeed", "Choose the line delimiter"),
    SEARCH,
    function("F8", "Table", "Choose a display translation table"),
    function("Ctrl-F8", "", "Choose Auto, CP866, or direct UTF-16"),
    FILES,
    QUIT,
    MODULES,
    RELOAD,
    STRINGS,
    DIRECTION,
    TABLE,
    LEAVE,
    REPLACE,
    REREAD,
    function("Ctrl-F6", "TabOff", "Toggle tab expansion"),
    OTHER,
    ARGUMENTS,
    SAVE_STATE,
    PREV_FILE,
    FOLLOWING_FILE,
    NEXT_SEARCH,
];

const TEXT_MORE: &[Entry] = &[
    CURSORS,
    key("Ctrl-Right", "Scroll right 20 columns when wrap is off"),
    key("", "With wrap on, move the origin one byte backward"),
    key("Ctrl-Left", "Scroll left 20 columns when wrap is off"),
    key("", "With wrap on, move the origin one byte forward"),
    FIRST_BYTE,
    key(LAST_FILE_KEY, "Show the last full page"),
    key("Ctrl-PgDn", "Scroll forward by one row"),
    key("Ctrl-PgUp", "Scroll backward by one row"),
    section(26, "Mouse"),
    key("Wheel click", "Return to the former position"),
];

const CODE: &[Entry] = &[
    key("Enter", "Switch to Text"),
    ESCAPE,
    FILE_HISTORY,
    NEXT_FILE,
    SCREEN,
    CALCULATOR,
    INFORMATION,
    key("Ctrl-Left", "Shorten the opcode column by one byte"),
    key("Ctrl-Right", "Widen the opcode column by one byte"),
    REPEAT,
    key("/", "Redecode from the current byte"),
    COMMENT,
    FUNCTIONS,
    WRITE_BLOCK,
    EDIT,
    MODE,
    GOTO,
    function("F6", "Refer", "Find references to the current address"),
    SEARCH,
    HEADER,
    FILES,
    QUIT,
    MODULES,
    NAMES,
    GLOBAL,
    FILL,
    RELOAD,
    function("Alt-F5", "OrdLdr", "Load or show NE ordinal names"),
    STRINGS,
    DIRECTION,
    TABLE,
    function("Alt-F9", "1byte", "Toggle instruction and byte scanning"),
    LEAVE,
    function(
        "Alt-F11",
        "Naked",
        "Show or hide import names and ARM targets",
    ),
    ADD_NAME,
    BITNESS,
    IMPORT,
    REPLACE,
    REREAD,
    BASE,
    function("Ctrl-F6", "NextRf", "Find the next reference"),
    OTHER,
    function("Ctrl-F8", "Row", "Show the complete row, also Space"),
];

const CODE_MORE: &[Entry] = &[
    NEXT_SEARCH,
    OFFSET_TABLE,
    GO_UNDER_CURSOR,
    CURSORS,
    FIRST_BYTE,
    LAST_BYTE,
    Entry::JumpTargets,
    key("Backspace", "Return after navigation or search"),
    FORWARD,
    Entry::JumpReturn,
    key("--↓1*", "This key opens the cell with the address"),
    key("Ctrl-D / Ctrl-T", "Find the first or next reference"),
    key("Alt-L", "Highlight a text in every row, such as a register"),
    key("Up / Down", "Move by decoded instructions"),
    key("Left / Right", "Move by bytes"),
    key("PgUp / PgDn", "Move by decoded pages"),
    key("Home / End", "First or last instruction on the screen"),
    key("Shift-F1 / Ctrl-A", "Choose decoder, endian, or raw base"),
    key("Ctrl-X", "Open Base without the function-key chord"),
    COPY_BLOCK,
    MOVE_BLOCK,
    SHIFT_ADD_NAME,
];

const VIEW_FALLBACKS: &[Entry] = &[
    key("D in Help", "List the differences from HIEW 8.63"),
    key("Alt-A", "Show offset, address, RVA and section together"),
    key("Alt-D", "Compare this file with another one"),
    key("Ctrl-., . in Help", "Start or stop macro recording"),
    key("Ctrl--, - in Help", "Open the nine macro slots"),
    key("Alt-B", "Switch the sound of red windows"),
    key(
        "Ctrl-0 ... Ctrl-8",
        "Play a slot at the cursor; Ctrl-7 is Help on legacy VT",
    ),
    section(20, "Bookmarks"),
    key("+", "Save the current screen"),
    key("-", "Restore the active bookmark"),
    key("Alt-1 to Alt-8", "Restore a numbered bookmark in this view"),
    key("Alt-Minus", "Remove the active bookmark"),
    key("Alt-0", "Clear bookmarks in every view"),
    key("Backspace", "Return after Goto, Search, or a reference"),
    FORWARD,
    section(20, "hiewbie keys"),
    key(
        "Ctrl-E",
        "Start character entry or review an ISO-2022-JP edit",
    ),
    key("Ctrl-G", "Open the address prompt"),
    key("Ctrl-F", "Open the pattern prompt"),
    key("Ctrl-R", "Repeat the last search"),
    key("Ctrl-O", "Inspect the executable"),
    key("Ctrl-U / Alt-J", "Review or export pending patches"),
    SAVE_COPY,
    key("Ctrl-C", "Exit this view"),
];

const DISCARD: Entry = key("Escape", "Discard the pending edits");
const RESTORE: Entry = function("F3", "Undo", "Restore this byte (Ctrl-Z/Y for undo/redo)");
const CRYPT: Entry = function(
    "F7",
    "Crypt",
    "Open Crypt, or run its program at the cursor",
);
const XOR_AT_CURSOR: Entry = function(
    "F8",
    "Xor",
    "Apply the XOR pattern at the cursor or enter the first pattern",
);
const EDIT_XOR_PATTERN: Entry = function("Ctrl-F8", "XorSet", "Enter or replace the XOR pattern");
const UPDATE: Entry = function("F9", "Update", "Commit pending bytes (also Ctrl-S)");
const SAVE_COPY: Entry = key(
    "Alt-S",
    if cfg!(windows) {
        "New copy. F9 can lose hidden audit entries"
    } else if cfg!(target_os = "freebsd") {
        "New copy. F9 can lose hidden system xattrs"
    } else {
        "Save a recovery copy to a new path"
    },
);
const TRUNCATE: Entry = function("F10", "Trunc", "Stage shortening the file at the cursor");
const CRYPT_SETTINGS: Entry = function(
    "Ctrl-F7",
    "CrySet",
    "Configure the Crypt program and parameters",
);
const RESTORE_PREVIOUS: Entry = key("Backspace", "Restore prior byte or cancel a pending digit");
const PATCHES: Entry = key(
    "Ctrl-U / Alt-J",
    "Review or export pending patches without saving",
);

const TEXT_EDIT: &[Entry] = &[
    key("Tab", "Switch between raw Hex and encoded character entry"),
    key("Ctrl-E", "Review another checked edit in ISO-2022-JP"),
    key(
        INSERT_IN_FILE_KEY,
        "Switch between character insertion and overwrite",
    ),
    DISCARD,
    FUNCTIONS,
    RESTORE,
    UPDATE,
    SAVE_COPY,
    PATCHES,
    RESTORE_PREVIOUS,
];

const HEX_EDIT: &[Entry] = &[
    key("Tab", "Switch between Hex and ASCII input"),
    key(INSERT_IN_FILE_KEY, "Toggle Hex insertion and overwrite"),
    DISCARD,
    FUNCTIONS,
    RESTORE,
    function("F4", "Byte", "Edit the bits in the current byte"),
    function("F5", "Word", "Edit the bits in the current word"),
    function("F6", "Dword", "Edit the bits in the current doubleword"),
    CRYPT,
    XOR_AT_CURSOR,
    UPDATE,
    SAVE_COPY,
    TRUNCATE,
    CRYPT_SETTINGS,
    EDIT_XOR_PATTERN,
    function("Alt-F3", "Dword", "Enter a doubleword value"),
    function("Alt-F4", "Qword", "Enter a quadword value"),
    key("Ctrl-T", "Choose a bit or value editor"),
    TABLE,
    SCREEN,
    CURSORS,
    FIRST_BYTE,
    LAST_BYTE,
    key("Shift-F3", "Stage a run of bytes at the cursor"),
    key("Delete", "Remove the cursor byte in Insert mode"),
    PATCHES,
    key(
        "Backspace",
        "Restore the prior byte and keep the typed high digit in overwrite",
    ),
];

const BITS_EDIT: &[Entry] = &[
    key("Escape", "Cancel this edit"),
    FUNCTIONS,
    function("F2", "Not", "Invert the selected bit and advance"),
    function("F3", "Undo", "Restore the selected bit and advance"),
    function("F9", "Update", "Apply the bits to the pending edit"),
    key("Backspace", "Restore and select the previous bit"),
    key("0 or 1", "Set the selected bit and advance"),
    key("Enter, Ctrl-S", "Apply the bits to the pending edit"),
];

const CODE_EDIT: &[Entry] = &[
    DISCARD,
    key(
        "Tab / Enter",
        "Edit the selected instruction in the assembler",
    ),
    FUNCTIONS,
    function("F2", "Asm", "Open the assembler"),
    RESTORE,
    CRYPT,
    XOR_AT_CURSOR,
    UPDATE,
    SAVE_COPY,
    TRUNCATE,
    CRYPT_SETTINGS,
    EDIT_XOR_PATTERN,
    function(
        "Alt-F2",
        "NOPs",
        "Replace the current instruction with NOPs when no block is marked",
    ),
    TABLE,
    SCREEN,
    CURSORS,
    FIRST_BYTE,
    LAST_BYTE,
    key(
        "Backspace",
        "Restore the prior byte and keep the typed high digit",
    ),
    key("Shift-F3", "Stage a run of bytes at the cursor"),
    PATCHES,
];

const PATCH_REVIEW: &[Entry] = &[
    key("Up / Down", "Select an original/current byte range"),
    key("PgUp / PgDn", "Move through the bounded range list"),
    key("Home / End", "Select the first or last range"),
    key("Enter / G", "Visit the changed range in the document"),
    key("Ctrl-U", "Return from the document to this review"),
    key("E", "Export a versioned SHA-256 checked patch"),
    key("Escape", "Cancel the active prompt or close the review"),
    key("Export", "Source bytes and pending edits remain unchanged"),
    key(
        "Deletion at EOF",
        "Navigation visits the preceding surviving byte",
    ),
    key("Empty result", "Navigation visits position zero"),
];

const LIVE: &[Entry] = &[
    key("Escape", "Close this window; the session stays shared"),
    Entry::Text(
        "An MCP client, such as an AI assistant, starts hiewbie --mcp and then reads bytes,",
    ),
    Entry::Text("disassembles, searches and moves the cursor here. You see each move. A change of"),
    Entry::Text(
        "the bytes asks you first and is an edit that Ctrl-Z undoes. Only you save the file.",
    ),
    Entry::Text("The program has to run as your user on this computer."),
];

const COMPARE: &[Entry] = &[
    key(
        "Arrows, PgUp / PgDn",
        "Move in both files, or in one after F3",
    ),
    key("Home / End", "Go to the start or the end of the file"),
    key("Tab", "Put the cursor into the other file"),
    key("Enter", "Go to this place in the editor"),
    key(
        "Escape",
        "Return to the editor; Alt-D opens the comparison again",
    ),
    Entry::Text("F10 finds inserted and removed bytes and sets the anchors itself."),
    Entry::Text("To pair bytes at other offsets, press F3, move each file, and press F4."),
];

const PATCH_GROUPS: &[Entry] = &[
    key(
        "Space",
        "Switch the group on or off; Ctrl-Z in the edit takes it back",
    ),
    key("Enter", "Go to the next place that the group changes"),
    key("Escape", "Return to the pending changes"),
    Entry::Text("The groups are in a file beside this one. F9 in the view saves the bytes."),
];

const PATCH_REPLACE: &[Entry] = &[
    key("Y", "Replace the existing patch file"),
    key("N", "Return to the destination field"),
    key("Escape", "Cancel export and return to the patch review"),
];

const INSTRUCTION_ADDRESS: Entry = key("$", "Use the current instruction address as an operand");
const BOOKMARK_ADDRESS: Entry = key("$1-$8", "Use the address of a bookmark as an operand");

const ASSEMBLY: &[Entry] = &[
    key(
        "Type",
        "Replace the instruction. Move the caret first to edit it",
    ),
    key(
        "Del",
        "Clear the initial line or delete at the caret after moving",
    ),
    key(
        "Enter",
        "Write it. Ask first if it is longer (not in hiew-8.63)",
    ),
    key("Escape", "Return without applying the current source"),
    key(
        "Ctrl-P",
        "Preview the affected bytes and explicitly change the span or padding",
    ),
    key("Ctrl-U", "Clear the source input"),
    INSTRUCTION_ADDRESS,
    BOOKMARK_ADDRESS,
    key(".", "Mark the number after it as a virtual address"),
    FUNCTIONS,
    function("F4", "Select", "Toggle the encoding-choice list"),
    INSERT_MODE,
];

const HISTORY_ALTERNATE: &[Entry] = &[
    key("Enter", "Open the entered path"),
    key("Escape", "Return to the same History row"),
    key(
        "Relative path",
        "Resolve from the selected file's directory",
    ),
    key("Left / Right", "Move one character"),
    key("Home / End", "Move to the start or end"),
    key("Ctrl-U / PgUp", "Clear the path"),
];

const FILE_PICKER: &[Entry] = &[
    function("Alt-F1", "Drive", "Choose a filesystem root"),
    function("Alt-F2", "Drive", "Choose a filesystem root"),
    function("Alt-F3", "Device", "Select an explicit native device"),
    function("Alt-F4", "ReRead", "Reload the current directory"),
    function("Alt-F5", "Info", "Say what the selected file is"),
    function("Alt-F6", "SizeKb", "Show sizes in bytes or in K, M and G"),
    function(
        "Alt-F7",
        "Archiv",
        "List the members of the selected archive",
    ),
    function("Alt-F8", "Bytes", "Open the bytes of the selected file"),
    function(
        "Alt-F9",
        "ArgOn",
        "Open files with the options of the command line",
    ),
    function("Ctrl-F1", "Store", "Store the directory in slot 0"),
    function("Ctrl-F2", "recal0", "Return to the directory of slot 0"),
    function("Ctrl-F3", "Store", "Store the directory in slot 1"),
    function("Ctrl-F4", "recal1", "Return to the directory of slot 1"),
    function("Ctrl-F5", "Store", "Store the directory in slot 2"),
    function("Ctrl-F6", "recal2", "Return to the directory of slot 2"),
    function("Ctrl-F7", "Store", "Store the directory in slot 3"),
    function("Ctrl-F8", "recal3", "Return to the directory of slot 3"),
    function(
        "Ctrl-F9",
        "StaOn",
        "Keep this mode and offset for the next file",
    ),
    function("Ctrl-F10", "Home", "Return to the working directory"),
    key("Enter", "Open the selected file, directory or archive"),
    key("Escape", "Leave the file list"),
    key("Up / Down", "Move one row"),
    key("PgUp / PgDn", "Move by a page"),
    key("Home / End", "Select the first or last row"),
];
const FILE_PICKER_MORE: &[Entry] = &[key("PgDn", "Read the next batch from the last row")];

const ARCHIVE_PASSWORD: &[Entry] = &[
    key("Enter", "Read the archive with this password"),
    key("Escape", "Leave the archive closed"),
    function("F2", "Show", "Show the password, or hide it again"),
    Entry::Text("The password is in no history, settings file or log."),
];

const DEVICE_PATH: &[Entry] = &[
    key("Enter", "Check read access and show the review"),
    key("Escape", "Return to the file list"),
];
const DEVICE_REVIEW: &[Entry] = &[
    key("Enter", "Open the reviewed device"),
    key("Backspace", "Return to the entered path"),
    key("Escape", "Cancel the device selection"),
];

#[cfg(windows)]
const CLIPBOARD_HELP: Entry = Entry::Text("Paste text with Ctrl-V, Shift-Insert, or Alt-V.");
#[cfg(not(windows))]
const CLIPBOARD_HELP: Entry = Entry::Text("Use terminal paste to insert text without submitting.");

const BLOCK_READ: &[Entry] = &[
    key("Tab / Shift-Tab", "Move among the path, offset, and length"),
    key("Enter", "Advance or review the requested source range"),
    key("Escape", "Cancel the import"),
    key(
        INSERT_IN_FILE_KEY,
        "Change the block placement in the document",
    ),
    key(
        "Ctrl-T / Ctrl-Ins",
        "Switch insertion and overwrite in this field",
    ),
    key("Ctrl-U / PgUp", "Clear the active field"),
    key("Ctrl-End / Alt-X", "Erase from the caret to the end"),
    key("PgDn", "Recall a successful field value"),
    CLIPBOARD_HELP,
];

const DISPLAY_BASE: &[Entry] = &[
    key("Enter", "Apply the selected preset or the edited value"),
    key("Ctrl-X", "Display the current byte at address zero"),
    key("$", "Enter the last Calculator result"),
    key("Escape", "Discard the draft or close the preset list"),
];

const CRYPT_PROGRAM: &[Entry] = &[
    key("Enter", "Edit the selected instruction"),
    key(
        INSERT_IN_FILE_KEY,
        "Insert an empty line after the selected one",
    ),
    key("Delete", "Delete the selected instruction"),
    key("Up / Down", "Select an instruction"),
    key("Plus / Minus", "Move the start line down or up"),
    key("Escape", "Keep the program and close the window"),
];
const CRYPT_RANGE: &[Entry] = &[
    Entry::Text("Crypt reads the unit at the cursor and CryBlk the marked block."),
    Entry::Text("For another range, mark it as a block and press Alt-F3."),
];
const CRYPT_INSTRUCTION: &[Entry] = &[
    key("Enter", "Check and store the line, then edit the next one"),
    key("Escape", "Close the field and keep the program"),
    Entry::Text("In a line just inserted, Enter stores it and closes the field."),
    Entry::Text("Comment and blank lines have no instruction number."),
];
const CRYPT_PREVIEW: &[Entry] = &[
    key("Enter", "Apply the preview in a writable session"),
    key("Esc", "Close Help and keep the preview"),
];
const CRYPT_PATH: &[Entry] = &[
    key("Enter", "Confirm the path after closing Help"),
    key("Esc", "Close Help and keep the path"),
];

const NAMES_LIST: &[Entry] = &[
    key("Enter", "Go to the selected entry and close Names"),
    key("Delete", "Remove the selected entry"),
    key("Letters", "Select the first entry that starts with them"),
    key("Backspace", "Remove the last typed letter"),
    key("Escape", "Close Names"),
];

const NAMES_FILTER: &[Entry] = &[
    key(
        "Enter",
        "Show the entries that match; * and ? are wildcards",
    ),
    key("Escape", "Keep the current filter"),
];

const MARK_COLOR: &[Entry] = &[
    key("Up / Down", "Change the background color"),
    key("Left / Right", "Change the foreground color"),
    key(
        "Enter / PgUp",
        "Color the completed block or the current byte",
    ),
    key("", "1E 30 1A 1D also open in old hiewbie"),
    key("Escape", "Close the palette and keep the block"),
];

const NAMES_TRANSFER_REVIEW: &[Entry] = &[
    key("Up / Down", "Scroll through the reviewed entries"),
    key(
        "Space",
        "Toggle the flagged alias at the first displayed row",
    ),
    key("Escape", "Cancel the transfer"),
];

const BLOCK_READ_REVIEW: &[Entry] = &[
    key("Enter", "Stage the reviewed bytes as a pending edit"),
    key("Escape", "Cancel the import"),
];

const BLOCK_WRITE: &[Entry] = &[
    key("Tab / Shift-Tab", "Move among the path, offset, and format"),
    key("Enter", "Validate the field and move to the next step"),
    key("Escape", "Cancel the export"),
    key("Ctrl-U / PgUp", "Clear the active field"),
    key("PgDn", "Recall a successful field value"),
    INSERT_MODE,
    key("Ctrl-End / Alt-X", "Erase from the caret to the end"),
    CLIPBOARD_HELP,
];

const BLOCK_WRITE_FORMAT: &[Entry] = &[
    key("Arrow keys", "Select raw bytes or a translation table"),
    key(
        "Utf-8",
        "Convert Text or keep the selected Hex and Decode bytes",
    ),
    key("Enter", "Export the marked block in the selected format"),
    key("Tab", "Return to the destination path"),
    key("Escape", "Return to the output offset"),
];

const BLOCK_WRITE_REPLACE: &[Entry] = &[
    key("Enter", "Confirm the update to the existing destination"),
    key("Escape", "Cancel the block export"),
];

const RESIDENT_VIEW: &[Entry] = &[
    key("Enter", "Go to the bytes of the selected row or cell"),
    key("Tab, Escape", "Return to the editor; Tab comes back here"),
    key("Left / Right", "Select a part of the row, or scroll it"),
    key("Letters", "Keys of the extension itself"),
    key("Escape in the editor", "Close this view"),
];

const EXTENSION_LIST: &[Entry] = &[
    key(
        "Up / Down",
        "Select an extension, or a row or finding in results",
    ),
    key(
        "Enter",
        "Run the selected extension, or go to the selected finding",
    ),
    key("Enter", "Go to the address of the selected view row"),
    key(
        "Space / letters",
        "Pass the key to an extension whose view accepts keys",
    ),
    key("Tab", "Switch between an extension's view and its findings"),
    key("Left / Right", "Scroll the rows of an extension's view"),
    key(
        "Enter",
        "Apply bytes an edit extension proposes, after review",
    ),
    key(
        "Y",
        "In Info, after F8, forget the saved decisions and data; another key keeps them",
    ),
    key(
        "Escape",
        "Close Info or the extension list, or return from results",
    ),
    key("Escape", "Discard bytes an edit extension proposes"),
];

const FILE_SET_SETUP: &[Entry] = &[
    key(
        "Tab",
        "Move between query, root, and mask in Directory scope",
    ),
    key("Enter", "Review the file set without starting the search"),
    key("Escape", "Close the file-set search"),
    INSERT_MODE,
    CLIPBOARD_HELP,
];

const FILE_SET_REVIEW: &[Entry] = &[
    key("Enter", "Scan the reviewed file set"),
    key("Escape", "Return to the search draft"),
];

const FILE_SET_RESULTS: &[Entry] = &[
    key("Enter", "Open the selected hit as read-only"),
    key("Escape", "Return to the original document"),
];

const REPLACEMENT_INPUT: &[Entry] = &[
    key("Enter", "Review the replacement bytes and target ranges"),
    key("Escape", "Return to the search results"),
    INSERT_MODE,
    CLIPBOARD_HELP,
];

const REPLACEMENT_REVIEW: &[Entry] = &[
    key("Arrow keys", "Select a file or hit"),
    key("Space", "Toggle the selected hit"),
    key("Escape", "Return to the search results"),
];

const REPLACEMENT_METADATA: &[Entry] = &[
    key("Y", "Replace despite possible hidden metadata loss"),
    key("Escape", "Return to review without replacing any files"),
];

const REPLACEMENT_CONFIRM: &[Entry] = &[
    key(
        "Enter",
        "Apply the included changes and retain recovery copies",
    ),
    key("Escape", "Return to the replacement review"),
];

const SCREEN_EXPORT: &[Entry] = &[
    key("Enter", "Save the captured frame to the entered path"),
    #[cfg(windows)]
    key(
        "* then Enter",
        "Copy the captured frame to the Windows clipboard",
    ),
    key("Escape", "Discard the capture and return to the editor"),
    key("PgDn", "Recall a successful export path"),
    key("Ctrl-U / PgUp", "Clear the path"),
    INSERT_MODE,
    key("Ctrl-End / Alt-X", "Erase from the caret to the end"),
    CLIPBOARD_HELP,
];

const SCREEN_REPLACE: &[Entry] = &[
    key("Y", "Replace the existing destination"),
    key("N", "Return to the destination field"),
    key("Escape", "Cancel the screen export"),
];

const INSERT_MODE: Entry = key(
    INSERT_IN_FIELD_KEY,
    "Toggle overwrite or insert in this field",
);

const FILL_PATTERN: &[Entry] = &[
    key("Tab", "Switch between Hex and ASCII fields"),
    key("Enter", "Repeat the pattern over the marked block"),
    key("Escape", "Discard the draft pattern"),
    key("Ctrl-U / PgUp", "Clear the pattern"),
    key("PgDn", "Recall an accepted pattern"),
    INSERT_MODE,
    key("Ctrl-End / Alt-X", "Erase from the caret to the end"),
    CLIPBOARD_HELP,
];

const XOR_PATTERN: &[Entry] = &[
    key("Tab", "Switch between ASCII and Hex fields"),
    key("Enter", "Accept the pattern for subsequent F8 presses"),
    key("Escape", "Keep the previous pattern and close this dialog"),
    key(
        "Ctrl-U / PgUp",
        "Clear the draft. Enter removes the previous pattern",
    ),
    INSERT_MODE,
    key("Ctrl-End / Alt-X", "Erase from the caret to the end"),
    CLIPBOARD_HELP,
];

const XOR_ASSEMBLY: &[Entry] = &[
    key(
        "Enter",
        "Assemble and append instruction bytes to the draft",
    ),
    key("Escape", "Return to the XOR pattern"),
    BOOKMARK_ADDRESS,
];

const SEARCH_ASSEMBLY: &[Entry] = &[
    key("Enter", "Append bytes or run a Decode mask such as *ret*"),
    key("Ctrl+Enter", "Force assembly of a scaled operand"),
    key("Escape", "Return to Search without changing the query"),
    key("Ctrl-U / PgUp", "Clear the instruction"),
    key("PgDn", "Recall a search instruction"),
    INSTRUCTION_ADDRESS,
    BOOKMARK_ADDRESS,
];

const FILL_ASSEMBLY: &[Entry] = &[
    key("Enter", "Assemble and append the instruction to the draft"),
    key("Escape", "Return to the fill pattern"),
    key("Ctrl-U / PgUp", "Clear the instruction"),
    key("PgDn", "Recall an accepted instruction"),
    BOOKMARK_ADDRESS,
    INSERT_MODE,
    key("Ctrl-End / Alt-X", "Erase from the caret to the end"),
    CLIPBOARD_HELP,
];

const COMMAND_FILTER_KEYS: &[Entry] = &[
    key(
        "Enter",
        "Open the selected argument form or run the command",
    ),
    key("Up / Down", "Select a command"),
    key("Escape", "Return to the previous Help or modifier menu"),
];

const COMMAND_ARGUMENT_KEYS: &[Entry] = &[
    key(
        "Enter",
        "Validate the JSON argument object and run the command",
    ),
    key("Escape", "Return to the command list"),
];

const COMMAND_FIELD_EDITING: &[Entry] = &[
    key("PgDn", "Recall a previous value into the field"),
    key("Ctrl-U / PgUp", "Clear the field"),
    INSERT_MODE,
    key("Ctrl-End / Alt-X", "Erase from the caret to the end"),
    CLIPBOARD_HELP,
];

const FIELD_KEYS: &[Entry] = &[
    key("Enter", "Apply the field"),
    key("Escape", "Cancel the field"),
    key("Left / Right", "Move one character"),
    key("Home / End", "Move to the start or end"),
    key("Ctrl-U / PgUp", "Clear the field"),
];

const FIELD_HISTORY: &[Entry] = &[key("PgDn", "Recall a previous input")];

const STRINGS_GOTO: &[Entry] = &[
    key("Enter", "Go to the address and leave the list"),
    key("$", "Enter the last Calculator result"),
    key("Escape", "Return to the list"),
];

const GOTO_INPUT: &[Entry] = &[
    key("Enter", "Resolve the address and move the cursor"),
    key("$", "Enter the last Calculator result"),
    key(
        "50%",
        "Go to this share of the file. + and - count from the cursor",
    ),
    key("Name", "Go to a name. Quote one like \"Add\" or \"$LN3\""),
    key("Escape", "Keep the current position"),
    key("rva 1020", "Go to an RVA of a PE or TE file"),
];

const RAW_BASE_INPUT: &[Entry] = &[
    key("Enter", "Set the raw base address"),
    key(
        "Escape",
        "Keep the current base and return to the decoder settings",
    ),
];

const HEADER_FIELD_INPUT: &[Entry] = &[
    key(
        "Enter",
        "Preview the new value. Press Enter again to stage it.",
    ),
    key("Escape", "Return to the header without applying the draft"),
    key("Hex / decimal", "Use hexadecimal or append t for decimal"),
    key("Minus", "Enter a signed value within the selected width"),
];

const NUMERIC_FIELD_EDITING: &[Entry] = &[
    key("Left / Right", "Move one character"),
    key("Home / End", "Move to the start or end"),
    key("Ctrl-U / PgUp", "Clear the field"),
    INSERT_MODE,
    key("Ctrl-End / Alt-X", "Erase from the caret to the end"),
    CLIPBOARD_HELP,
];

const SYMBOL_FILTER: &[Entry] = &[
    key("Enter", "Apply the mask"),
    key("Escape", "Keep the current mask and selection"),
    key("* / ?", "Match any sequence or a single character"),
    key("Letters", "Type a name as the list shows it"),
    key("A-Z", "Match both cases. Other letters match exactly."),
    key("Left / Right", "Move one character"),
    key("Home / End", "Move to the start or end"),
    key("Ctrl-U / PgUp", "Clear the field"),
];

const FIELD_EDITING: &[Entry] = &[
    INSERT_MODE,
    key("Ctrl-End / Alt-X", "Erase from the caret to the end"),
    CLIPBOARD_HELP,
];

const PE_RESOURCE_FILTER: &[Entry] = &[
    key("Enter", "Apply the mask to the complete resource string"),
    key("Escape", "Keep the current mask and selection"),
    key("PgUp", "Clear the field"),
    key("?", "Match one UTF-16 code unit"),
    key("*", "Match zero or more UTF-16 code units"),
    key("{ABC} / {A-C}", "Match a member of the set or range"),
    key("{!ABC}", "Match a unit outside the set"),
    key("!", "Exclude strings that match the mask"),
];

const FILE_FILTER: &[Entry] = &[
    key("Enter", "Apply the filename mask"),
    key("Escape", "Cancel the mask change"),
    key("PgUp", "Clear the field"),
    key("PgDn", "Recall an accepted filename mask"),
    INSERT_MODE,
    key("Ctrl-End, Alt-X", "Erase from the caret to the end"),
    CLIPBOARD_HELP,
    section(14, "Wildcard symbols"),
    key("?", "Match one character"),
    key("*", "Match any number of characters"),
    key("{ABC}", "Match one member of a set"),
    key("{A-C}", "Match one member of a range"),
    key("{!ABC}", "Match one character outside the set"),
    key("! at start", "Exclude files matching the rest of the mask"),
];

const FIND: &[Entry] = &[
    key("Alt-? or ??", "Match any byte in Hex. ? matches one digit"),
    key("Alt-S", "Take 16 bytes at the cursor (Shift: 48)"),
    key("Tab, Up, Down", "Switch between Text and Hex"),
    key("Enter", "Text uses the active encoding. Hex uses raw bytes"),
];

const NATIVE_FIND_NOTE: &[Entry] = &[Entry::Text(
    "Native ASCII case folds A-Z only; multibyte native search uses exact case.",
)];

const UNICODE_FIND: &[Entry] = &[
    key("Tab, Up, Down", "Toggle Unicode case comparison"),
    key("Enter", "Search for Unicode text at the selected alignment"),
];

const REPLACE_FIND: &[Entry] = &[
    key("Alt-? or ??", "Match any byte in the search Hex field"),
    key(
        "Tab, Up, Down",
        "Switch between Text and Hex in the active part",
    ),
    key(
        "Enter",
        "Move to the replacement, then answer Y, N or A at each match",
    ),
    key(
        "Esc at a match",
        "Stop; the replacements so far are written",
    ),
];

const REPLACE_EDIT_KEYS: &[Entry] = &[
    key("Escape", "Close the replace window"),
    key("Ctrl-U", "Clear the active field"),
    key("PgDn", "Browse recent search patterns"),
    INSERT_MODE,
    key("Ctrl-End, Alt-X", "Trim the rest of the field"),
    CLIPBOARD_HELP,
    SCREEN,
];

const FIND_EDIT_KEYS: &[Entry] = &[
    key("Escape", "Close the search prompt"),
    key("Ctrl-U", "Clear the active field"),
    key("PgDn", "Browse recent patterns"),
    INSERT_MODE,
    key("Ctrl-End, Alt-X", "Trim the rest of the field"),
    CLIPBOARD_HELP,
    key("F10", "Review an explicit set of files to search"),
    SCREEN,
];

const BLOCK_TRANSFER: &[Entry] = &[
    key(INSERT_IN_FILE_KEY, "Switch between insert and overwrite"),
    key("Y", "Stage the displayed copy or move"),
    key("N / Escape", "Cancel the transfer"),
];

const MACRO_LIST: &[Entry] = &[
    key("Up / Down", "Select the previous or next slot"),
    key("Home / End", "Select slot 0 or slot 8"),
    key("Page Up / Down", "Select slot 0 or slot 8"),
    key("Enter", "Play the selected slot at the cursor"),
    key("Ctrl-.", "Start or stop recording into slot 0"),
    key("I", "Show and reorder the commands of the slot"),
    key("Escape", "Return to the editor"),
];

const UNFINISHED_EDIT: &[Entry] = &[
    key("Y", "Go on with the changes; F9 saves them"),
    key("N", "Start over; the earlier edit is erased"),
    key("C / Escape", "Do not edit; the earlier edit is kept"),
    key("Up / Down", "Scroll the changes by a row"),
    key("Page Up / Down", "Scroll the changes by a page"),
    key("Home / End", "Show the first or last changes"),
];

const MACRO_STEPS: &[Entry] = &[
    key("Up / Down", "Select the previous or next step"),
    key("Home / End", "Select the first or last step"),
    key("Space", "Run the selected available command"),
    key("Escape", "Return to the macro list"),
];

const REFERENCE_RESULTS: &[Entry] = &[
    key("Up / Down", "Select the previous or next result"),
    key("Home / End", "Select the first or last result on this page"),
    key(
        "Page Up / Down",
        "Change pages when another page is available",
    ),
    key("Enter", "Follow the selected source to Decode or Hex"),
    key("Escape", "Close the results and return to the document"),
];

const EXTENSION_SCREEN: &[Entry] = &[
    key(
        "Enter",
        "Open the selected item, or apply reviewed bytes once",
    ),
    key(
        "Escape",
        "Discard a review, close a window or leave the view",
    ),
];

const METADATA_NAVIGATION: &[Entry] = &[
    key("G", "Browse checked file and virtual ranges"),
    key("N", "Browse all parsed symbols"),
    key("S", "Browse universal Mach-O slices when present"),
    key("T", "Browse parsed structure records"),
    key("Escape", "Return to the document"),
];

/// The notes that the executable header windows leave out of their bodies.
const METADATA_NOTES: &[Entry] = &[
    Entry::Text(""),
    Entry::Text("Import, export and symbol tables are read on request, within fixed limits."),
    Entry::Text("Byte edits do not rebuild headers, checksums, or signatures."),
    Entry::Text("--structures prints every structure record and coverage note."),
    Entry::Text(""),
    FAILED_HEADER_NOTES[1],
    FAILED_HEADER_NOTES[2],
    FAILED_HEADER_NOTES[3],
];

/// How a header window shows a header that fails its checks (HDR-05).
const FAILED_HEADER_NOTES: &[Entry] = &[
    Entry::Text(""),
    Entry::Text("When a header fails its checks, the window shows the stored bytes:"),
    Entry::Text("?? marks a byte past the end of the file, red marks a value that"),
    Entry::Text("fails its check, and the status row gives the parser's message."),
];

const PE_METADATA_NAVIGATION: &[Entry] = &[
    key("G", "Browse checked file and virtual ranges"),
    key("H", "Browse numeric fields and their source bytes"),
    key("N", "Browse all parsed symbols"),
    key("T", "Browse parsed structure records"),
    key("Escape", "Return to the PE summary"),
];

const PE_AUXILIARY_SHORTCUT: &[Entry] = &[
    key(
        "A",
        "Inspect the selected symbol's COFF auxiliary records when present",
    ),
    key("I", "Show the selected symbol's stored details, as F2 does"),
];

const COFF_AUXILIARIES: &[Entry] = &[
    key("Up / Down", "Select the previous or next auxiliary record"),
    key("Page Up / Down", "Move by one page"),
    key("Home / End", "Select the first or last auxiliary record"),
    key("I", "Show the selected record's details, as F2 does"),
    key("Enter", "Follow the selected auxiliary record's bytes"),
    key("Escape", "Return to the selected symbol"),
];

const METADATA_FIELDS: &[Entry] = &[
    key("Enter", "Follow the selected field's backing bytes"),
    Entry::Text("Rows: file offset, field name, value as hex/decimal."),
];
const METADATA_REGIONS: &[Entry] = &[key("Enter", "Follow the selected file-backed region")];
const METADATA_RANGES: &[Entry] = &[
    key("Enter", "Follow the selected backed range"),
    key("B", "Mark the selected file range for export, as F2 does"),
    Entry::Text("Start: FO file offset, VA zero-fill address,"),
    Entry::Text("LM DOS load module offset, DS NetWare data offset."),
];
const METADATA_SLICES: &[Entry] = &[key("Enter", "Select the current Mach-O slice")];
const METADATA_PROGRAMS: &[Entry] = &[
    key("Enter", "Follow the selected program header's stored bytes"),
    key("Escape", "Return to the header"),
];
const METADATA_SECTIONS: &[Entry] = &[
    key("Enter", "Follow the selected section's stored bytes"),
    key("Escape", "Return to the header"),
];
const METADATA_SEGMENTS: &[Entry] = &[
    key("Enter", "Follow the selected segment's stored bytes"),
    key("Escape", "Return to the header"),
];
const METADATA_LIBRARIES: &[Entry] = &[
    key("Up / Down", "Browse the interpreter and required libraries"),
    key(
        "Enter / Escape",
        "Return to the header without moving the cursor",
    ),
];
const METADATA_SYMBOL_TABLE: &[Entry] = &[
    key("Enter", "Follow the selected symbol to its checked bytes"),
    key("F9", "Filter the entries with a wildcard name mask"),
    key("Escape", "Return to the header"),
];
const METADATA_RECORDS: &[Entry] = &[
    key("Enter", "Follow the selected record's checked target"),
    key("R", "Follow the record's backing bytes"),
    key(
        "D / Shift+D",
        "Open logical bytes or their source when available",
    ),
];
const METADATA_SYMBOLS: &[Entry] = &[
    key("Enter", "Follow the selected symbol's checked target"),
    key("R", "Follow the symbol record's backing bytes"),
    key(
        "D / Shift+D",
        "Open logical bytes or their source when available",
    ),
];

const PE_HEADER: &[Entry] = &[
    key("Escape", "Return to the document"),
    key("H", "Browse numeric fields and their source bytes"),
    key("C / Alt-K", "Preview and stage a PE checksum repair"),
];

const PE_HEADER_EDIT: &[Entry] = &[
    key("Escape", "Close the list without keeping its changes"),
    key("F3 on Checksum", "Calculate the image checksum"),
    key(
        "F3 on a DOS size",
        "Set both size words from the file length",
    ),
    key(
        "F3 on a named value",
        "Pick the value from its list of names",
    ),
    key("Alt-F3", "Edit the row as a hexadecimal number"),
];

const PE_DIRECTORIES: &[Entry] = &[
    key("Enter", "Go to the bytes of the directory, as F5 does"),
    key("R", "Go to the RVA and the size in the header"),
    key("Escape", "Return to the PE summary"),
    Entry::Text("A change joins the edit. Close the header, then F9 saves."),
];

const PE_IMPORTS: &[Entry] = &[
    key("Enter", "Find the first reference to the selected import"),
    key(
        "I",
        "Show the stored details of the selected import, as F2 does",
    ),
    key("J", "Go to the checked import pointer slot"),
    key("R", "Go to the selected symbol's file bytes"),
    key("N", "Show all parsed symbols"),
    key("Escape", "Return to the PE summary"),
];

const PE_IMPORT_PICKER: &[Entry] = &[
    key("Up / Down", "Move between DLL descriptors"),
    key("Page Up / Page Down", "Move by a page of descriptors"),
    key("Home / End", "Select the first or last DLL"),
    key("Enter", "Select the highlighted DLL and filter Imports"),
    key(
        "I",
        "Show the selected DLL descriptor's details, as F2 does",
    ),
    key("R", "Go to the selected DLL descriptor's file bytes"),
    key("Escape", "Return to Imports without changing the filter"),
];

const PE_EXPORTS: &[Entry] = &[
    key(
        "Enter",
        "Follow a checked definition or a stored forwarder string",
    ),
    key(
        "I",
        "Show the stored details of the selected export, as F6 does",
    ),
    key("R", "Go to the export address-table entry"),
    key("Escape", "Close the name mask or return to the PE summary"),
];

const PE_RESOURCES: &[Entry] = &[
    key("Enter", "Follow the selected resource's checked payload"),
    key("*", "Mark the payload as a block"),
    key("Tab", "Show or hide the addresses of the payloads"),
    key("R", "Go to the selected resource data entry"),
    key("Escape", "Return to the PE summary"),
];

const PE_RAW_IMPORTS: &[Entry] = &[
    key("Enter", "Go to the import address table entry"),
    key("R", "Go to the descriptor or the lookup entry"),
    key("Escape", "Return to the same import list row"),
];

const PE_EXCEPTIONS: &[Entry] = &[
    key("Enter", "Go to the function, or to the x86 handler"),
    key("R", "Go to the selected table entry"),
    key("Escape", "Return to the PE summary"),
];

const PE_RESOURCE_STRINGS: &[Entry] = &[
    key("Ctrl+Enter", "Find code that passes the string's ID"),
    key("J", "Go to the selected UTF-16 resource value"),
    key("R", "Go to the selected value's length field"),
    key("Escape", "Return to the PE summary"),
];

const PE_SECTIONS: &[Entry] = &[
    key("Enter", "Follow the selected section's file bytes"),
    key(
        "Escape",
        "Return to the PE summary; a changed table asks first",
    ),
    Entry::Text("Update stages the changed table; F9 in the view saves it."),
];

const LEGACY_HEADER: &[Entry] = &[
    key("H", "Browse header fields and their backing bytes"),
    key("T", "Browse structure records"),
    key("G", "Browse checked file and virtual ranges"),
    key("F7 / F9", "Browse imports or exports"),
    key("N", "Browse the available symbols"),
    key("Escape", "Return to the document"),
];

/// The raw MZ window binds only its function keys, as in HIEW 8.63.
const RAW_DOS_HEADER: &[Entry] = &[key("Escape", "Return to the document")];

/// The COM window shows the program mapping that DOS would load at PSP:0100.
const DOS_COM: &[Entry] = &[
    key("", "Addresses are relative to the program segment prefix"),
    key("Escape", "Return to the document"),
];

const LEGACY_NESTED_RETURN: &[Entry] = &[key("Enter / Esc", "Return to the executable header")];

const LEGACY_MODULE_NAVIGATION: &[Entry] = &[
    key("Up / Down", "Select a module"),
    key("PgUp / PgDn", "Move one page"),
    key("Home / End", "Select the first or last module"),
];

const LINEAR_IMPORT_RECORD: &[Entry] = &[key("R", "Go to the exact module record")];

const DECODER: &[Entry] = &[
    key("0–9 / Arrows", "Select a decoder"),
    key("Enter", "Apply the decoder and open Code"),
    key("L / B / E", "Little, big or inferred byte order"),
    key("R / V", "Raw addressing and its base, as F3 / F4"),
    key("A / C", "ARM revision and CPU notes, as F5 / F6"),
    key("", "An extension decoder has its own profiles"),
    key("", "Auto also uses an extension for its machines"),
    key("Escape", "Close the decoder chooser"),
];

const STRING_STORE: &[Entry] = &[
    key("Enter", "Store matching rows at the entered path"),
    key("PgDn", "Recall a path from a completed Store"),
    key("Esc", "Cancel Store and return to the result list"),
];

const STRING_STORE_REPLACE: &[Entry] = &[
    key("Y", "Replace the reviewed output"),
    key("N / Esc", "Return to the same output path"),
];

const STRING_BROWSER: &[Entry] = &[
    key(
        "Enter",
        "Go to the string in Text/Hex or find its references in Code",
    ),
    key("G", "Go directly to the file bytes"),
    key("R", "Find references to the string address"),
    key("Escape", "Close the list or cancel collection"),
    key("Backspace", "Return to the list from the destination view"),
    key("+ / -", "Adjust the minimum length"),
    key("Page Down", "Continue to the next result page"),
    FUNCTIONS,
];

const CALCULATOR_HELP: &[Entry] = &[
    Entry::Text("64-bit integer expressions with grouping by parentheses."),
    Entry::Text(""),
    Entry::Text("+   Add                 ~   Bitwise complement"),
    Entry::Text("-   Subtract            &   Bitwise AND"),
    Entry::Text("*   Multiply            ^   Bitwise XOR"),
    Entry::Text("/   Divide (signed)     |   Bitwise OR"),
    Entry::Text("%   Remainder"),
    Entry::Text(""),
    Entry::Text("!   Logical NOT         <   Less than"),
    Entry::Text("&&  Logical AND         >   Greater than"),
    Entry::Text("||  Logical OR          <=  At most"),
    Entry::Text("                        >=  At least"),
    Entry::Text("<<  Shift left          ==  Equal"),
    Entry::Text(">>  Shift right         !=  Not equal"),
    Entry::Text(""),
    Entry::Text("Bare integers use hexadecimal notation."),
    Entry::Text("An expression can mix bases with these prefixes and suffixes."),
    Entry::Text(""),
    Entry::Text("0x10 or 10h             Hexadecimal"),
    Entry::Text("10i / 10o / 10t         Binary / octal / decimal"),
    Entry::Text("\"AB\"                    Eight ASCII bytes at most, high byte first"),
    Entry::Text(""),
    Entry::Text("@b @w @d @q             Signed reads of 1, 2, 4, or 8 bytes"),
    Entry::Text("@B @W @D @Q             Unsigned reads in the same widths"),
    Entry::Text("#b #w #d #q             Big-endian signed reads (later HIEW)"),
    Entry::Text("@o / @O                 Local address / file offset"),
    Entry::Text("$                       Last result, 0 before the first one"),
    Entry::Text(""),
    Entry::Text("Bare value tags read little-endian bytes at the cursor."),
    Entry::Text("@W:le / @W:be           Explicit little / big endian (hiewbie)"),
    Entry::Text("Suffixes work with all value widths, including signed tags."),
    Entry::Text(""),
    Entry::Text("Enter wraps at 64 bits. Ctrl-E checks signed overflow (hiewbie)."),
    Entry::Text("Checked shifts require 0..63; both modes shift bit patterns."),
    Entry::Text("Comparisons/division are signed; right shift fills with zero."),
    Entry::Text("Logical operators evaluate both operands, including reads."),
    Entry::Text("Page Up clears input. Page Down recalls a calculation."),
    Entry::Text("Ctrl-End or Alt-X trims the suffix. Esc returns to the editor."),
    CLIPBOARD_HELP,
    INSERT_MODE,
];
